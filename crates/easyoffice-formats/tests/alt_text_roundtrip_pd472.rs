use easyoffice_formats::rich_word_blocks::{RichBoxFormat, RichTextBox};
use easyoffice_formats::{
    ChartAnchor, ChartKind, ChartLegendPos, ChartSeriesRef, DeckSettings, DecodedContent,
    DocumentFormat, EasyOfficeError, ElementFx, OdfCodec, OdsUnpacked, OoxmlCodec, RichBlock,
    RichDocument, RichImageWrap, RichParagraph, RichRun, RichSlide, RichSlideDeck, SheetChart,
    SheetFloatingShape, SheetShapeKind, SheetStyling, SlideBox, SlideChartSeries, SlideElement,
    SlideExt, SlideShapeType, SlideTextAlign, UniversalFormatConverter, MAX_ALT_TEXT_BYTES,
};

fn sample_sheet() -> OdsUnpacked {
    (
        "실적".to_string(),
        vec![
            (0, 0, "월".to_string()),
            (0, 1, "매출".to_string()),
            (1, 0, "1월".to_string()),
            (1, 1, "120".to_string()),
        ],
    )
}

#[test]
fn sheet_shape_and_chart_alt_text_roundtrip_and_hostile_bounds_fail_closed() {
    let shape = SheetFloatingShape {
        id: "sh-1".to_string(),
        name: "강조 도형".to_string(),
        kind: SheetShapeKind::RoundRect,
        text: "목표 달성".to_string(),
        alt: "1분기 목표 달성 강조 도형".to_string(),
        anchor: ChartAnchor {
            from_col: 1,
            from_row: 1,
            to_col: 4,
            to_row: 5,
            left_px: 64,
            top_px: 24,
            width_px: 192,
            height_px: 96,
            ..ChartAnchor::default()
        },
        ..SheetFloatingShape::default()
    };
    let chart = SheetChart {
        id: "ch-1".to_string(),
        title: "월별 매출".to_string(),
        alt: "1월 매출 120을 나타내는 세로 막대 차트".to_string(),
        kind: ChartKind::Column,
        data_range: "실적!A1:B2".to_string(),
        series: vec![ChartSeriesRef {
            name: "매출".to_string(),
            name_ref: Some("실적!$B$1".to_string()),
            categories_ref: Some("실적!$A$2:$A$2".to_string()),
            values_ref: "실적!$B$2:$B$2".to_string(),
        }],
        anchor: ChartAnchor {
            from_col: 5,
            from_row: 1,
            to_col: 10,
            to_row: 12,
            left_px: 320,
            top_px: 24,
            width_px: 320,
            height_px: 220,
            ..ChartAnchor::default()
        },
        ..SheetChart::default()
    };
    let styling = SheetStyling {
        shapes: vec![shape.clone()],
        charts: vec![chart.clone()],
        ..SheetStyling::default()
    };
    let sheets = vec![sample_sheet()];
    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], std::slice::from_ref(&styling))
        .expect("pack xlsx");
    let (_, styles) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).expect("unpack xlsx");
    assert_eq!(styles[0].1.shapes.len(), 1);
    assert_eq!(styles[0].1.shapes[0].alt, "1분기 목표 달성 강조 도형");
    assert_eq!(styles[0].1.charts.len(), 1);
    assert_eq!(
        styles[0].1.charts[0].alt,
        "1월 매출 120을 나타내는 세로 막대 차트"
    );

    // ODS sheet shape round-trips alt text via <svg:desc>.
    let ods = OdfCodec::pack_ods_multi_styled(&sheets, &[styling]).expect("pack ods");
    let (_, ods_styles) = OdfCodec::unpack_ods_with_styling(&ods).expect("unpack ods");
    assert_eq!(ods_styles[0].1.shapes.len(), 1);
    assert_eq!(ods_styles[0].1.shapes[0].alt, "1분기 목표 달성 강조 도형");

    // Control characters in shape/chart alt fail closed.
    let mut ctrl_shape = shape.clone();
    ctrl_shape.alt = "bad\u{0007}alt".to_string();
    assert!(OoxmlCodec::pack_xlsx_multi_styled(
        &sheets,
        &[],
        &[SheetStyling {
            shapes: vec![ctrl_shape],
            ..SheetStyling::default()
        }],
    )
    .is_err());
    let mut ctrl_chart = chart.clone();
    ctrl_chart.alt = "bad\u{0007}chart".to_string();
    assert!(OoxmlCodec::pack_xlsx_multi_styled(
        &sheets,
        &[],
        &[SheetStyling {
            charts: vec![ctrl_chart],
            ..SheetStyling::default()
        }],
    )
    .is_err());

    let mut bad_shape = shape;
    bad_shape.alt = "가".repeat(MAX_ALT_TEXT_BYTES);
    let err = OoxmlCodec::pack_xlsx_multi_styled(
        &sheets,
        &[],
        &[SheetStyling {
            shapes: vec![bad_shape],
            ..SheetStyling::default()
        }],
    )
    .expect_err("oversized shape alt must fail closed");
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));

    let mut bad_chart = chart;
    bad_chart.alt = "A".repeat(MAX_ALT_TEXT_BYTES + 1);
    let err = OoxmlCodec::pack_xlsx_multi_styled(
        &sheets,
        &[],
        &[SheetStyling {
            charts: vec![bad_chart],
            ..SheetStyling::default()
        }],
    )
    .expect_err("oversized chart alt must fail closed");
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
}

#[test]
fn slide_shape_and_chart_alt_text_roundtrip_through_pptx_and_odp_with_bounds() {
    let shape_el = SlideElement::Shape {
        id: "sh-1".to_string(),
        rect: SlideBox {
            x: 80.0,
            y: 120.0,
            w: 240.0,
            h: 100.0,
        },
        shape_type: SlideShapeType::RoundRect,
        text: "핵심 요약".to_string(),
        fill: Some("2563EB".to_string()),
        stroke: Some("1D4ED8".to_string()),
        stroke_width_pt: 1.0,
        color: Some("FFFFFF".to_string()),
        font_size_pt: 16.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Center,
    };
    let chart_el = SlideElement::Chart {
        id: "ch-1".to_string(),
        rect: SlideBox {
            x: 360.0,
            y: 120.0,
            w: 320.0,
            h: 220.0,
        },
        chart_type: ChartKind::Bar,
        title: "분기별 성장".to_string(),
        categories: vec!["1분기".to_string(), "2분기".to_string()],
        series: vec![SlideChartSeries {
            name: "실적".to_string(),
            values: vec![10.0, 20.0],
        }],
        legend: ChartLegendPos::default(),
    };
    let mut fx_shape = ElementFx::new("sh-1");
    fx_shape.alt = Some("분기 핵심 요약 도형".to_string());
    let mut fx_chart = ElementFx::new("ch-1");
    fx_chart.alt = Some("1분기 10에서 2분기 20으로 성장한 막대 차트".to_string());

    let deck = RichSlideDeck {
        title: "분기 보고".to_string(),
        slides: vec![RichSlide {
            title: "분기 보고".to_string(),
            elements: vec![shape_el, chart_el],
            ext: SlideExt {
                fx: vec![fx_shape, fx_chart],
                ..SlideExt::default()
            },
            ..RichSlide::default()
        }],
        settings: DeckSettings::default(),
        ..RichSlideDeck::default()
    };

    let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack pptx");
    let back_pptx = OoxmlCodec::unpack_pptx_rich(&pptx).expect("unpack pptx");
    let pptx_alts: Vec<Option<&str>> = back_pptx.slides[0]
        .ext
        .fx
        .iter()
        .map(|f| f.alt.as_deref())
        .collect();
    assert!(
        pptx_alts.contains(&Some("분기 핵심 요약 도형")),
        "{pptx_alts:?}"
    );
    assert!(
        pptx_alts.contains(&Some("1분기 10에서 2분기 20으로 성장한 막대 차트")),
        "{pptx_alts:?}"
    );

    let odp = OdfCodec::pack_odp_rich(&deck).expect("pack odp");
    let back_odp = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
    let odp_alts: Vec<Option<&str>> = back_odp.slides[0]
        .ext
        .fx
        .iter()
        .map(|f| f.alt.as_deref())
        .collect();
    assert!(
        odp_alts.contains(&Some("분기 핵심 요약 도형")),
        "{odp_alts:?}"
    );
    assert!(
        odp_alts.contains(&Some("1분기 10에서 2분기 20으로 성장한 막대 차트")),
        "{odp_alts:?}"
    );

    let mut bad_deck = deck;
    bad_deck.slides[0].ext.fx[0].alt = Some("X".repeat(MAX_ALT_TEXT_BYTES + 1));
    assert!(matches!(
        OoxmlCodec::pack_pptx_rich(&bad_deck, false),
        Err(EasyOfficeError::InvalidArgument(_)) | Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    bad_deck.slides[0].ext.fx[0].alt = Some("bad\u{0007}ctrl".to_string());
    assert!(matches!(
        OoxmlCodec::pack_pptx_rich(&bad_deck, false),
        Err(EasyOfficeError::InvalidArgument(_)) | Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn document_textbox_alt_text_roundtrips_through_docx_and_enforces_bounds() {
    let mut para = RichParagraph::default();
    para.runs.push(RichRun::plain("본문"));
    para.word.text_boxes.push(RichTextBox {
        paragraphs: vec![RichParagraph {
            runs: vec![RichRun::plain("도형 안 글자")],
            ..RichParagraph::default()
        }],
        width_emu: 2_143_125,
        height_emu: 714_375,
        wrap: RichImageWrap::Square,
        fill: Some("D9E1F2".to_string()),
        border: true,
        format: RichBoxFormat {
            alt: Some("조직도 요약 도형".to_string()),
            ..RichBoxFormat::default()
        },
    });
    let doc = RichDocument {
        blocks: vec![RichBlock::Paragraph(para)],
        ..RichDocument::default()
    };
    let docx =
        UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None).expect("encode");
    let DecodedContent::Document(back) =
        UniversalFormatConverter::decode_rich(&docx, Some("alt.docx"))
            .expect("decode")
            .content
    else {
        panic!("expected document");
    };
    let RichBlock::Paragraph(p0) = &back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(p0.word.text_boxes.len(), 1);
    assert_eq!(
        p0.word.text_boxes[0].format.alt.as_deref(),
        Some("조직도 요약 도형")
    );

    let mut bad_doc = doc;
    if let RichBlock::Paragraph(p) = &mut bad_doc.blocks[0] {
        p.word.text_boxes[0].format.alt = Some("Z".repeat(MAX_ALT_TEXT_BYTES + 1));
    }
    assert!(matches!(
        UniversalFormatConverter::encode_rich(&bad_doc, DocumentFormat::Docx, None),
        Err(EasyOfficeError::InvalidArgument(_)) | Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}
