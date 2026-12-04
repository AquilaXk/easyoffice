//! `파일 > 템플릿으로 별도 저장` of the Pages window saves the whole document as a `.dotx` (PD-453): the main part has the
//! template content type, and everything the DOCX writer keeps (run formats, tables, pictures with their mask) is in it and
//! reads back the way the same document does from a `.docx`. A template file that is not a template, or one with a hostile
//! part, is refused by the same reader limits as a document.

#[allow(dead_code, reason = "the shared builders; this test uses one of them")]
mod image_fixture;

use easyoffice_formats::{
    docx_bytes_to_dotx, pack_dotx_rich, DecodedContent, DocumentFormat, RichBlock, RichDocument,
    RichImage, RichImageCrop, RichImageLayout, RichParagraph, RichRun, RichTable,
    UniversalFormatConverter, ZipArchiveCodec, ZipSecurityPolicy,
};
use image_fixture::make_png;

const TEMPLATE_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";
const DOCUMENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";

fn sample() -> RichDocument {
    let mut image = RichImage::new(make_png(32, 24, 2, 3), "표본").unwrap();
    image
        .set_layout(RichImageLayout {
            crop: RichImageCrop {
                left: 10_000,
                top: 0,
                right: 20_000,
                bottom: 5_000,
            },
            ..RichImageLayout::default()
        })
        .unwrap();
    RichDocument {
        title: "서식".to_string(),
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![
                    RichRun {
                        bold: true,
                        ..RichRun::plain("굵은 제목")
                    },
                    RichRun::plain(" 본문"),
                ],
                ..RichParagraph::default()
            }),
            RichBlock::Table(RichTable::new(vec![
                vec!["가".into(), "나".into()],
                vec!["다".into(), "라".into()],
            ])),
            RichBlock::Image(image),
        ],
        ..RichDocument::default()
    }
}

fn content_types(bytes: &[u8]) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let part = entries
        .iter()
        .find(|entry| entry.path == "[Content_Types].xml")
        .expect("content types part");
    String::from_utf8(part.data.clone()).expect("utf-8")
}

#[test]
fn a_template_has_the_template_content_type_and_reads_back_like_the_document() {
    let doc = sample();
    let template = pack_dotx_rich(&doc).expect("pack template");
    let types = content_types(&template);
    assert!(types.contains(TEMPLATE_TYPE), "{types}");
    assert!(!types.contains(DOCUMENT_TYPE), "{types}");

    let docx = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None).unwrap();
    assert!(content_types(&docx).contains(DOCUMENT_TYPE));
    let from_template = UniversalFormatConverter::decode_rich(&template, Some("dotx")).unwrap();
    let from_document = UniversalFormatConverter::decode_rich(&docx, Some("docx")).unwrap();
    assert_eq!(
        from_template.content, from_document.content,
        "nothing but the content type differs"
    );
    let DecodedContent::Document(back) = from_template.content else {
        panic!("a document");
    };
    assert_eq!(back.blocks.len(), 3);
    let RichBlock::Image(image) = &back.blocks[2] else {
        panic!("the picture is kept");
    };
    assert_eq!(image.layout().crop.left, 10_000, "the mask is kept");
}

#[test]
fn a_bytes_to_template_conversion_refuses_what_is_not_a_package() {
    assert!(docx_bytes_to_dotx(b"").is_err());
    assert!(docx_bytes_to_dotx(b"not a zip").is_err());
    assert!(docx_bytes_to_dotx(&[0u8; 4096]).is_err());
}

#[test]
fn a_template_that_lost_a_part_does_not_open() {
    let template = pack_dotx_rich(&sample()).unwrap();
    for cut in [1usize, template.len() / 2, template.len() - 1] {
        assert!(
            UniversalFormatConverter::decode_rich(&template[..cut], Some("dotx")).is_err(),
            "cut at {cut}"
        );
    }
}
