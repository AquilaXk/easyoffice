//! The Pages window takes the date and time, the bookmark, the watermark, the page break, the highlight and the capitals
//! from the word processor (PD-399). What `.pages` keeps is written; what it cannot hold is counted by the save warnings
//! (`doc_save_loss` for the Word-style items, `pages_write_loss` for the rest) instead of being dropped without a word.

#[allow(dead_code, reason = "the shared builders; this test uses one of them")]
mod image_fixture;

use easyoffice_formats::{
    doc_save_loss, pages_write_loss, CharAdvanced, DocumentFormat, RichBlock, RichDocument,
    RichImage, RichImageCrop, RichImageLayout, RichPageFrame, RichParagraph, RichRun,
    RichSectionBreak, TextFx, MAX_CROP_SIDE,
};
use image_fixture::make_png;

fn doc_with(paragraph: RichParagraph, watermark: Option<&str>) -> RichDocument {
    RichDocument {
        title: "표본".to_string(),
        blocks: vec![RichBlock::Paragraph(paragraph)],
        page_frame: RichPageFrame {
            watermark: watermark.map(str::to_string),
            ..RichPageFrame::default()
        },
        ..RichDocument::default()
    }
}

fn paragraph(runs: Vec<RichRun>) -> RichParagraph {
    RichParagraph {
        runs,
        ..RichParagraph::default()
    }
}

fn warnings(doc: &RichDocument) -> Vec<String> {
    let mut out = doc_save_loss(doc, DocumentFormat::Pages).warnings("PAGES");
    out.extend(pages_write_loss(doc).warnings());
    out
}

#[test]
fn a_plain_document_saves_to_pages_without_a_warning() {
    let doc = doc_with(paragraph(vec![RichRun::plain("본문")]), None);
    assert!(warnings(&doc).is_empty());
}

#[test]
fn a_date_field_a_bookmark_and_a_watermark_are_warned_about_in_a_pages_save() {
    let date = RichRun {
        field_code: Some("DATE \\@ \"yyyy-MM-dd\"".to_string()),
        ..RichRun::plain("2026-11-28")
    };
    let doc = doc_with(paragraph(vec![RichRun::plain("작성일 "), date]), None);
    let lines = warnings(&doc);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("PAGES 저장에서 빠진 필드·책갈피"),
        "{lines:?}"
    );

    let start = RichRun {
        bookmark_start: Some("결론".to_string()),
        ..RichRun::plain("끝")
    };
    let bookmarked = doc_with(paragraph(vec![start]), None);
    assert_eq!(
        warnings(&bookmarked).len(),
        1,
        "{:?}",
        warnings(&bookmarked)
    );

    let marked = doc_with(paragraph(vec![RichRun::plain("본문")]), Some("초안"));
    let lines = warnings(&marked);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("워터마크"), "{lines:?}");
}

#[test]
fn a_page_break_and_the_capitals_are_counted_as_formats_pages_does_not_write() {
    let mut broken = paragraph(vec![RichRun::plain("둘째 쪽")]);
    broken.page_break_before = true;
    let lines = warnings(&doc_with(broken, None));
    assert_eq!(lines, ["Pages 저장에서 빠진 서식 1곳"]);

    let capitals = RichRun {
        advanced: CharAdvanced {
            fx: TextFx {
                all_caps: true,
                ..TextFx::default()
            },
            ..CharAdvanced::default()
        },
        ..RichRun::plain("abc")
    };
    let lines = warnings(&doc_with(paragraph(vec![capitals]), None));
    assert_eq!(lines, ["Pages 저장에서 빠진 서식 1곳"]);
}

#[test]
fn the_highlight_is_written_to_pages_and_is_not_a_loss() {
    let highlighted = RichRun {
        highlight: Some("FFFF00".to_string()),
        ..RichRun::plain("강조")
    };
    assert!(warnings(&doc_with(paragraph(vec![highlighted]), None)).is_empty());
}

fn picture_doc(
    layout: RichImageLayout,
) -> Result<RichDocument, easyoffice_formats::EasyOfficeError> {
    let mut image = RichImage::new(make_png(32, 24, 2, 3), "표본")?;
    image.set_layout(layout)?;
    Ok(RichDocument {
        title: "표본".to_string(),
        blocks: vec![RichBlock::Image(image)],
        ..RichDocument::default()
    })
}

#[test]
fn a_masked_picture_and_a_section_break_are_warned_about_in_a_pages_save() {
    let masked = RichImageLayout {
        crop: RichImageCrop {
            left: 10_000,
            top: 0,
            right: 20_000,
            bottom: 5_000,
        },
        ..RichImageLayout::default()
    };
    let lines = warnings(&picture_doc(masked).unwrap());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("그림 배치 1곳"), "{lines:?}");
    assert!(warnings(&picture_doc(RichImageLayout::default()).unwrap()).is_empty());

    let mut broken = paragraph(vec![RichRun::plain("첫 섹션")]);
    broken.section_break = Some(RichSectionBreak::NextPage);
    let lines = warnings(&doc_with(broken, None));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("구역 나누기"), "{lines:?}");
}

#[test]
fn a_mask_past_the_limits_of_a_picture_is_refused() {
    for crop in [
        RichImageCrop {
            left: MAX_CROP_SIDE + 1,
            ..RichImageCrop::default()
        },
        RichImageCrop {
            left: MAX_CROP_SIDE,
            right: 1,
            ..RichImageCrop::default()
        },
        RichImageCrop {
            top: u32::MAX,
            bottom: u32::MAX,
            ..RichImageCrop::default()
        },
    ] {
        let layout = RichImageLayout {
            crop,
            ..RichImageLayout::default()
        };
        assert!(picture_doc(layout).is_err(), "{crop:?}");
    }
}
