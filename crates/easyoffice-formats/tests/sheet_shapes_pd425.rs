use easyoffice_formats::{
    encode_sheet_pdf, ChartAnchor, EasyOfficeError, OdsUnpacked, OoxmlCodec, SheetFloatingShape,
    SheetShapeKind, SheetStyling, MAX_SHAPE_TEXT_BYTES, MAX_SHEET_SHAPES_PER_SHEET,
};

fn sample_sheet() -> OdsUnpacked {
    (
        "Sheet1".to_string(),
        vec![(0, 0, "매출".to_string()), (0, 1, "100".to_string())],
    )
}

fn sample_shape(id: &str, kind: SheetShapeKind, text: &str) -> SheetFloatingShape {
    SheetFloatingShape {
        id: id.to_string(),
        name: format!("도형-{id}"),
        kind,
        text: text.to_string(),
        fill_rgb: if kind == SheetShapeKind::TextBox {
            None
        } else {
            Some(0xD9E1F2)
        },
        stroke_rgb: Some(0x4472C4),
        stroke_width_centipt: 150,
        text_rgb: 0x112233,
        font_size_pt: 13,
        bold: true,
        italic: kind == SheetShapeKind::Callout,
        anchor: ChartAnchor {
            from_col: 1,
            from_row: 2,
            to_col: 4,
            to_row: 7,
            left_px: 72,
            top_px: 44,
            width_px: 216,
            height_px: 110,
            ..ChartAnchor::default()
        },
        ..SheetFloatingShape::default()
    }
}

#[test]
fn sheet_shapes_and_text_boxes_roundtrip_through_xlsx_and_render_pdf() {
    let st = SheetStyling {
        shapes: vec![
            sample_shape("shape-1", SheetShapeKind::RoundRect, "분기 목표\n120% 달성"),
            sample_shape("shape-2", SheetShapeKind::RightArrow, "진행"),
            sample_shape("shape-3", SheetShapeKind::Callout, "주의 메모"),
            sample_shape("shape-4", SheetShapeKind::TextBox, "요약 텍스트 상자"),
        ],
        ..SheetStyling::default()
    };
    let sheets = vec![sample_sheet()];
    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[st]).expect("pack xlsx");
    let (decoded_sheets, styles) =
        OoxmlCodec::unpack_xlsx_with_styling(&xlsx).expect("unpack xlsx");
    assert_eq!(styles.len(), 1);
    let read_shapes = &styles[0].1.shapes;
    assert_eq!(read_shapes.len(), 4);
    assert_eq!(read_shapes[0].kind, SheetShapeKind::RoundRect);
    assert_eq!(read_shapes[0].text, "분기 목표\n120% 달성");
    assert_eq!(read_shapes[0].fill_rgb, Some(0xD9E1F2));
    assert_eq!(read_shapes[0].stroke_rgb, Some(0x4472C4));
    assert_eq!(read_shapes[0].stroke_width_centipt, 150);
    assert_eq!(read_shapes[0].text_rgb, 0x112233);
    assert_eq!(read_shapes[0].font_size_pt, 13);
    assert!(read_shapes[0].bold);
    assert_eq!(read_shapes[1].kind, SheetShapeKind::RightArrow);
    assert_eq!(read_shapes[2].kind, SheetShapeKind::Callout);
    assert!(read_shapes[2].italic);
    assert_eq!(read_shapes[3].kind, SheetShapeKind::TextBox);
    assert_eq!(read_shapes[3].fill_rgb, None);
    assert_eq!(read_shapes[3].text, "요약 텍스트 상자");

    let styling_vec: Vec<SheetStyling> = styles.into_iter().map(|(_, s)| s).collect();
    let pdf = encode_sheet_pdf("도형 PDF", &decoded_sheets, &styling_vec, &[]).expect("sheet pdf");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let pdf_text = String::from_utf8_lossy(&pdf);
    assert!(pdf_text.contains("B Q"), "expected filled+stroked shape op");
    assert!(pdf_text.contains("S Q"), "expected stroked textbox op");
}

#[test]
fn hostile_sheet_shape_count_and_text_overflow_fail_closed() {
    let sheets = vec![sample_sheet()];
    let mut too_many = SheetStyling::default();
    for i in 0..=MAX_SHEET_SHAPES_PER_SHEET {
        too_many
            .shapes
            .push(sample_shape(&format!("s-{i}"), SheetShapeKind::Rect, "ok"));
    }
    assert!(matches!(
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[too_many]),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));

    let mut huge_text = SheetStyling::default();
    huge_text.shapes.push(sample_shape(
        "big",
        SheetShapeKind::TextBox,
        &"A".repeat(MAX_SHAPE_TEXT_BYTES + 1),
    ));
    assert!(matches!(
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[huge_text]),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}
