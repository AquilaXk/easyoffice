//! Pages `RichDefaults` Body paragraph style preservation and bounds tests (`PD-423`).

use easyoffice_formats::{
    DecodedContent, DocumentFormat, RichAlignment, RichBlock, RichDefaults, RichDocument,
    RichLineSpacing, RichParagraph, RichRun, UniversalFormatConverter, MAX_PARA_SPACING_TWIPS,
};

#[test]
fn pages_write_preserves_rich_defaults_spacing_and_alignment_on_body_style() {
    let doc = RichDocument {
        title: "기본값 문서".to_string(),
        defaults: Some(RichDefaults {
            font: Some("AppleSDGothicNeo-Regular".to_string()),
            east_asian_font: None,
            size_half_points: 24,
            alignment: Some(RichAlignment::Justify),
            space_before_twips: 120,
            space_after_twips: 200,
            line_240ths: 360, // 150%
            tab_stop_twips: 720,
        }),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun::plain("기본 문단 본문")],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };

    let bytes = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Pages, None)
        .expect("pack_pages");
    let decoded =
        UniversalFormatConverter::decode_rich(&bytes, Some("defaults.pages")).expect("decode_rich");
    let DecodedContent::Document(back) = decoded.content else {
        panic!("expected document");
    };
    let RichBlock::Paragraph(p) = &back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(p.plain_text(), "기본 문단 본문");
    assert_eq!(p.alignment, Some(RichAlignment::Justify));
    assert_eq!(p.line_spacing, Some(RichLineSpacing::Multiple(150)));
    assert_eq!(p.space_before_twips, Some(120));
    assert_eq!(p.space_after_twips, Some(200));
}

#[test]
fn pages_write_clamps_extreme_defaults_and_keeps_none_clean() {
    let hostile = RichDocument {
        title: "경계값".to_string(),
        defaults: Some(RichDefaults {
            font: Some("Bad\u{7}Font".to_string()),
            east_asian_font: None,
            size_half_points: 9999,
            alignment: None,
            space_before_twips: MAX_PARA_SPACING_TWIPS + 5000,
            space_after_twips: MAX_PARA_SPACING_TWIPS + 5000,
            line_240ths: 99_999,
            tab_stop_twips: 999_999,
        }),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun::plain("경계 문단")],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    let bytes = UniversalFormatConverter::encode_rich(&hostile, DocumentFormat::Pages, None)
        .expect("clamped pack_pages");
    let decoded =
        UniversalFormatConverter::decode_rich(&bytes, Some("clamped.pages")).expect("decode_rich");
    let DecodedContent::Document(back) = decoded.content else {
        panic!("expected document");
    };
    let RichBlock::Paragraph(p) = &back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(p.space_before_twips, Some(MAX_PARA_SPACING_TWIPS));
    assert_eq!(p.space_after_twips, Some(MAX_PARA_SPACING_TWIPS));
    assert_eq!(p.line_spacing, Some(RichLineSpacing::Multiple(1000)));
}
