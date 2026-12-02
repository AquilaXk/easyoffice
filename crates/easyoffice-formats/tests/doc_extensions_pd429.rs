use easyoffice_formats::{
    CharAdvanced, DecodedContent, DocumentFormat, RichBlock, RichDocument, RichImage,
    RichImageCrop, RichImageLayout, RichImageWrap, RichParagraph, RichRun, RichTable,
    TableCellImage, TextFx, UniversalFormatConverter, MAX_IMAGE_POS_EMU, MAX_TEXT_OUTLINE_QPT,
};

fn round_trip_docx(doc: &RichDocument) -> RichDocument {
    let bytes = UniversalFormatConverter::encode_rich(doc, DocumentFormat::Docx, None)
        .expect("encode docx");
    match UniversalFormatConverter::decode_rich(&bytes, Some("test.docx"))
        .expect("decode docx")
        .content
    {
        DecodedContent::Document(d) => d,
        _ => panic!("expected document"),
    }
}

fn minimal_png() -> Vec<u8> {
    // 1x1 RGBA transparent PNG (minimal valid PNG signature + IHDR + IDAT + IEND)
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

#[test]
fn docx_w14_text_effects_roundtrip_fill_outline_shadow_glow_reflection() {
    let mut doc = RichDocument::default();
    let fx = TextFx {
        text_fill_color: Some(0x1E_88E5),
        text_outline_color: Some(0xD3_2F2F),
        text_outline_width_qpt: Some(6), // 1.5 pt
        text_shadow: true,
        text_glow_color: Some(0xFF_C107),
        text_reflection: true,
        ..TextFx::default()
    };
    let mut run = RichRun::plain("효과 테스트");
    run.advanced = CharAdvanced {
        fx,
        ..CharAdvanced::default()
    };
    doc.blocks.push(RichBlock::Paragraph(RichParagraph {
        runs: vec![run],
        ..RichParagraph::default()
    }));

    let decoded = round_trip_docx(&doc);
    let RichBlock::Paragraph(p) = &decoded.blocks[0] else {
        panic!("expected paragraph");
    };
    let got = p.runs[0].advanced.fx;
    assert_eq!(got.text_fill_color, Some(0x1E_88E5));
    assert_eq!(got.text_outline_color, Some(0xD3_2F2F));
    assert_eq!(got.text_outline_width_qpt, Some(6));
    assert!(got.text_shadow);
    assert_eq!(got.text_glow_color, Some(0xFF_C107));
    assert!(got.text_reflection);
}

#[test]
fn docx_floating_image_offsets_and_table_cell_image_layout_roundtrip() {
    let mut doc = RichDocument::default();
    let mut body_img = RichImage::new(minimal_png(), "floating").expect("png");
    let body_layout = RichImageLayout {
        wrap: RichImageWrap::InFront,
        crop: RichImageCrop {
            left: 10_000,
            top: 5_000,
            right: 10_000,
            bottom: 5_000,
        },
        rotation_degrees: 90,
        pos_x_emu: Some(914_400),  // 1 inch right
        pos_y_emu: Some(-228_600), // 0.25 inch up
    };
    body_img.set_layout(body_layout).expect("valid layout");
    doc.blocks.push(RichBlock::Image(body_img));

    let mut cell_img = RichImage::new(minimal_png(), "in-cell").expect("png");
    let cell_layout = RichImageLayout {
        wrap: RichImageWrap::Square,
        crop: RichImageCrop {
            left: 5_000,
            top: 0,
            right: 5_000,
            bottom: 0,
        },
        rotation_degrees: 180,
        pos_x_emu: Some(457_200),
        pos_y_emu: Some(114_300),
    };
    cell_img.set_layout(cell_layout).expect("valid cell layout");
    let mut tbl = RichTable::new(vec![vec!["셀".to_string()]]);
    tbl.cell_images.push(TableCellImage {
        row: 0,
        col: 0,
        image: cell_img,
    });
    doc.blocks.push(RichBlock::Table(tbl));

    let decoded = round_trip_docx(&doc);
    let RichBlock::Image(got_body) = &decoded.blocks[0] else {
        panic!("expected body image");
    };
    assert_eq!(got_body.layout(), body_layout);

    let RichBlock::Table(got_tbl) = &decoded.blocks[1] else {
        panic!("expected table");
    };
    let got_cell = &got_tbl.validated_cell_images()[0].image;
    assert_eq!(got_cell.layout(), cell_layout);

    // Out-of-bounds offset is rejected Fail-Closed.
    assert!(RichImageLayout {
        wrap: RichImageWrap::InFront,
        pos_x_emu: Some(MAX_IMAGE_POS_EMU + 1),
        ..RichImageLayout::default()
    }
    .checked()
    .is_none());

    // Out-of-bounds outline thickness is clamped to MAX_TEXT_OUTLINE_QPT on DOCX roundtrip.
    let mut big_outline = RichDocument::default();
    let mut r = RichRun::plain("clamp");
    r.advanced.fx.text_outline_color = Some(0x11_2233);
    r.advanced.fx.text_outline_width_qpt = Some(u16::MAX);
    big_outline.blocks.push(RichBlock::Paragraph(RichParagraph {
        runs: vec![r],
        ..RichParagraph::default()
    }));
    let dec = round_trip_docx(&big_outline);
    let RichBlock::Paragraph(p) = &dec.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(
        p.runs[0].advanced.fx.text_outline_width_qpt,
        Some(MAX_TEXT_OUTLINE_QPT)
    );
}
