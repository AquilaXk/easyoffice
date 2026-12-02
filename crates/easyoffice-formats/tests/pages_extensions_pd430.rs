//! PD-430: `.pages` writer preserves Latin and East Asian font pairs by splitting runs along
//! script boundaries using verified `TSWP.CharacterStylePropertiesArchive.font_name` (field 5),
//! in both body text and section headers/footers, with Fail-Closed bounds on invalid font names.

use easyoffice_formats::{
    pages_write_loss, DecodedContent, DocumentFormat, RichBlock, RichDocument, RichPageFrame,
    RichParagraph, RichRun, UniversalFormatConverter,
};

fn decode_pages(bytes: &[u8]) -> RichDocument {
    match UniversalFormatConverter::decode_rich(bytes, Some("mixed.pages"))
        .expect("decode pages")
        .content
    {
        DecodedContent::Document(d) => d,
        other => panic!("expected document: {other:?}"),
    }
}

#[test]
fn mixed_latin_and_hangul_run_splits_to_matching_pages_fonts() {
    let doc = RichDocument {
        title: "한영 혼합".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun {
                text: "Hello 한글 World".to_string(),
                font: Some("Georgia".to_string()),
                font_east_asia: Some("맑은 고딕".to_string()),
                ..RichRun::default()
            }],
            ..RichParagraph::default()
        })],
        page_frame: RichPageFrame {
            header: vec![RichParagraph {
                runs: vec![RichRun {
                    text: "Header 머리말".to_string(),
                    font: Some("Helvetica".to_string()),
                    font_east_asia: Some("나눔고딕".to_string()),
                    ..RichRun::default()
                }],
                ..RichParagraph::default()
            }],
            ..RichPageFrame::default()
        },
        ..RichDocument::default()
    };

    assert_eq!(pages_write_loss(&doc).formats, 0);
    let bytes = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Pages, None)
        .expect("encode pages");
    let back = decode_pages(&bytes);
    let RichBlock::Paragraph(para) = &back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(para.plain_text(), "Hello 한글 World");
    let pairs: Vec<(&str, Option<&str>)> = para
        .runs
        .iter()
        .map(|r| (r.text.as_str(), r.font.as_deref()))
        .collect();
    assert_eq!(
        pairs,
        vec![
            ("Hello ", Some("Georgia")),
            ("한글", Some("맑은 고딕")),
            (" World", Some("Georgia")),
        ]
    );

    assert!(!back.page_frame.header.is_empty());
    let hdr_pairs: Vec<(&str, Option<&str>)> = back.page_frame.header[0]
        .runs
        .iter()
        .map(|r| (r.text.as_str(), r.font.as_deref()))
        .collect();
    assert_eq!(
        hdr_pairs,
        vec![("Header ", Some("Helvetica")), ("머리말", Some("나눔고딕"))]
    );
}

#[test]
fn oversized_or_blank_east_asian_font_is_rejected_and_flagged_in_loss() {
    let blank_ea = RichDocument {
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun {
                text: "한글".to_string(),
                font: Some("Arial".to_string()),
                font_east_asia: Some("   ".to_string()),
                ..RichRun::default()
            }],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    assert_eq!(pages_write_loss(&blank_ea).formats, 1);

    let too_long = "가".repeat(80); // 240 UTF-8 bytes > 128 byte cap
    let long_ea = RichDocument {
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun {
                text: "한글".to_string(),
                font: Some("Arial".to_string()),
                font_east_asia: Some(too_long),
                ..RichRun::default()
            }],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    assert_eq!(pages_write_loss(&long_ea).formats, 1);
    let bytes = UniversalFormatConverter::encode_rich(&long_ea, DocumentFormat::Pages, None)
        .expect("encode pages with fallback");
    let back = decode_pages(&bytes);
    let RichBlock::Paragraph(para) = &back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert_eq!(
        para.runs[0].font, None,
        "oversized East Asian font must not leak into protobuf"
    );
}
