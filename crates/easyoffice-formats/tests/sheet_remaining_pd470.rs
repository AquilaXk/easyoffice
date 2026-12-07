use easyoffice_formats::{
    deflate_zlib, ChartAnchor, ChartKind, ChartLegendPos, DefaultFont, EasyOfficeError, IeeeCrc32,
    OdfCodec, OoxmlCodec, RichImage, SheetChart, SheetFloatingShape, SheetShapeKind, SheetStyling,
    SheetViewMode, ViewState, MAX_CHART_TEXT_BYTES, MAX_SHAPE_OMML_BYTES,
};

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = IeeeCrc32::update(IeeeCrc32::checksum(kind), data);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

fn tiny_png() -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&1u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    let idat = deflate_zlib(&[0, 12, 34, 56, 255]);
    out.extend_from_slice(&png_chunk(b"IDAT", &idat));
    out.extend_from_slice(&png_chunk(b"IEND", &[]));
    out
}

const SAMPLE_OMML: &str =
    "<m:oMath><m:r><m:t>E</m:t></m:r><m:r><m:t>=</m:t></m:r><m:r><m:t>mc</m:t></m:r></m:oMath>";

#[test]
fn xlsx_and_ods_round_trip_page_layout_and_page_break_view_modes() {
    let sheets = vec![
        ("Sheet1".to_string(), vec![(0, 0, "A".to_string())]),
        ("Sheet2".to_string(), vec![(0, 0, "B".to_string())]),
    ];
    let st1 = SheetStyling {
        view: ViewState {
            view_mode: SheetViewMode::PageLayout,
            ..ViewState::default()
        },
        ..SheetStyling::default()
    };
    let st2 = SheetStyling {
        view: ViewState {
            view_mode: SheetViewMode::PageBreakPreview,
            ..ViewState::default()
        },
        ..SheetStyling::default()
    };

    let xlsx =
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[st1.clone(), st2.clone()]).unwrap();
    let unpacked_xlsx = OoxmlCodec::unpack_xlsx_styling(&xlsx).unwrap();
    assert_eq!(unpacked_xlsx[0].1.view.view_mode, SheetViewMode::PageLayout);
    assert_eq!(
        unpacked_xlsx[1].1.view.view_mode,
        SheetViewMode::PageBreakPreview
    );

    let ods = OdfCodec::pack_ods_multi_styled(&sheets, &[st1, st2]).unwrap();
    let unpacked_ods = OdfCodec::unpack_ods_styling(&ods).unwrap();
    assert_eq!(unpacked_ods[0].1.view.view_mode, SheetViewMode::PageLayout);
    assert_eq!(
        unpacked_ods[1].1.view.view_mode,
        SheetViewMode::PageBreakPreview
    );
}

#[test]
fn xlsx_round_trips_sheet_background_with_and_without_drawings() {
    let bg = RichImage::new(tiny_png(), "").unwrap();
    let sheets = vec![("Sheet1".to_string(), vec![(0, 0, "10".to_string())])];

    // Background alone (no charts/images/shapes)
    let st_only_bg = SheetStyling {
        background: Some(bg.clone()),
        ..SheetStyling::default()
    };
    let xlsx_bg_only = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[st_only_bg]).unwrap();
    let back_only = OoxmlCodec::unpack_xlsx_styling(&xlsx_bg_only).unwrap();
    let back_bg = back_only[0].1.background.as_ref().expect("background kept");
    assert_eq!(back_bg.bytes(), bg.bytes());
    assert_eq!(back_only[0].1.images_rejected, 0);

    // Background alongside a floating equation shape and a pivot chart
    let mut st_full = SheetStyling {
        background: Some(bg.clone()),
        workbook_theme: Some([
            0xFFFFFF, 0x000000, 0xEBEBEB, 0x2C3C43, 0x90C226, 0x54A021, 0xE6B91E, 0xE76618,
            0xC42F1A, 0x918655, 0x99CA3C, 0xB9D181,
        ]),
        default_font: DefaultFont::new("나눔고딕", 11.0),
        ..SheetStyling::default()
    };
    st_full.charts.push(SheetChart {
        id: "chart-1".to_string(),
        kind: ChartKind::Column,
        title: "피벗 차트".to_string(),
        data_range: "A1:B3".to_string(),
        legend: ChartLegendPos::Right,
        anchor: ChartAnchor::default(),
        pivot_source: Some("Sheet1!PivotTable1".to_string()),
        ..SheetChart::default()
    });
    st_full.shapes.push(SheetFloatingShape {
        id: "shape-eq-1".to_string(),
        name: "수식 1".to_string(),
        kind: SheetShapeKind::TextBox,
        text: "E=mc".to_string(),
        math_omml: Some(SAMPLE_OMML.to_string()),
        ..SheetFloatingShape::default()
    });

    let cells = vec![(
        "Sheet1".to_string(),
        vec![
            (0, 0, "항목".into()),
            (0, 1, "합계".into()),
            (1, 0, "A".into()),
            (1, 1, "10".into()),
            (2, 0, "B".into()),
            (2, 1, "20".into()),
        ],
    )];
    let xlsx_full = OoxmlCodec::pack_xlsx_multi_styled(&cells, &[], &[st_full]).unwrap();
    let back_full = OoxmlCodec::unpack_xlsx_styling(&xlsx_full).unwrap();
    let st = &back_full[0].1;
    assert_eq!(st.background.as_ref().unwrap().bytes(), bg.bytes());
    assert_eq!(st.charts.len(), 1);
    assert_eq!(
        st.charts[0].pivot_source.as_deref(),
        Some("Sheet1!PivotTable1")
    );
    assert_eq!(st.shapes.len(), 1);
    assert!(st.shapes[0]
        .math_omml
        .as_deref()
        .is_some_and(|m| m.contains("<m:oMath")));
    assert_eq!(st.shapes[0].text, "E=mc");
    assert_eq!(st.workbook_theme.unwrap()[4], 0x90C226);
}

#[test]
fn hostile_pivot_source_and_omml_are_rejected_fail_closed() {
    let sheets = vec![("Sheet1".to_string(), vec![(0, 0, "1".to_string())])];

    let mut bad_chart_st = SheetStyling::default();
    bad_chart_st.charts.push(SheetChart {
        pivot_source: Some("p".repeat(MAX_CHART_TEXT_BYTES + 1)),
        ..SheetChart::default()
    });
    assert!(matches!(
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[bad_chart_st]),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));

    let mut bad_omml_st = SheetStyling::default();
    bad_omml_st.shapes.push(SheetFloatingShape {
        kind: SheetShapeKind::TextBox,
        math_omml: Some("<script>alert(1)</script>".to_string()),
        ..SheetFloatingShape::default()
    });
    assert!(matches!(
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[bad_omml_st]),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));

    let mut huge_omml_st = SheetStyling::default();
    huge_omml_st.shapes.push(SheetFloatingShape {
        kind: SheetShapeKind::TextBox,
        math_omml: Some(format!(
            "<m:oMath><m:r><m:t>{}</m:t></m:r></m:oMath>",
            "x".repeat(MAX_SHAPE_OMML_BYTES)
        )),
        ..SheetFloatingShape::default()
    });
    assert!(matches!(
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[huge_omml_st]),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}
