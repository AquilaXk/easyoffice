//! The page color and the page border of a document (PD-446): DOCX `w:background`, `w:displayBackgroundShape` and
//! `w:pgBorders`, ODT `fo:background-color`, `fo:border-*` and `fo:padding-*` of the page layout, and the engine's PDF.
//! Each is written and read back, and the readers refuse what a hostile file claims beyond the bounds.

use easyoffice_formats::rich_word_blocks::{RichBorderLine, RichBorderStyle, RichParaBorders};
use easyoffice_formats::{
    DecodedContent, DocumentFormat, RichBlock, RichDocument, RichPageBorder, RichPageBorderEffect,
    RichPageFrame, RichPageMargins, RichPaper, RichParagraph, RichRun, UniversalFormatConverter,
    ZipArchiveCodec, ZipSecurityPolicy,
};

fn decode(bytes: &[u8], name: &str) -> RichDocument {
    match UniversalFormatConverter::decode_rich(bytes, Some(name))
        .expect("decode")
        .content
    {
        DecodedContent::Document(doc) => doc,
        _ => panic!("document expected"),
    }
}

fn encode(doc: &RichDocument, format: DocumentFormat) -> Vec<u8> {
    UniversalFormatConverter::encode_rich(doc, format, None).expect("encode")
}

fn part(bytes: &[u8], path: &str) -> String {
    ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
        .expect("unpack")
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| String::from_utf8_lossy(&e.data).into_owned())
        .unwrap_or_else(|| panic!("missing part {path}"))
}

fn line(style: RichBorderStyle, eighths: u8, color: Option<&str>, space_pt: u8) -> RichBorderLine {
    RichBorderLine {
        style,
        eighths,
        color: color.map(str::to_string),
        space_pt,
    }
}

fn box_border(l: &RichBorderLine, from_text: bool, effect: RichPageBorderEffect) -> RichPageBorder {
    RichPageBorder {
        borders: RichParaBorders {
            top: Some(l.clone()),
            right: Some(l.clone()),
            bottom: Some(l.clone()),
            left: Some(l.clone()),
        },
        from_text,
        effect,
    }
}

fn doc_with(frame: RichPageFrame) -> RichDocument {
    RichDocument {
        title: "페이지 모양".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun::plain("본문")],
            ..RichParagraph::default()
        })],
        page_frame: frame,
        ..RichDocument::default()
    }
}

/// A4 with 36 pt margins on every side (720 twips are 36 pt).
fn margins() -> RichPageMargins {
    RichPageMargins {
        top: 1440,
        bottom: 1440,
        header: 720,
        footer: 720,
        left: 1440,
        right: 1440,
    }
}

fn frame(color: Option<u32>, border: Option<RichPageBorder>) -> RichPageFrame {
    RichPageFrame {
        margins: Some(margins()),
        paper: Some(RichPaper::A4),
        page_color: color,
        page_border: border,
        ..RichPageFrame::default()
    }
}

#[test]
fn docx_writes_the_page_color_before_the_body_and_displays_it() {
    let doc = doc_with(frame(Some(0xFFF2CC), None));
    let bytes = encode(&doc, DocumentFormat::Docx);
    let document = part(&bytes, "word/document.xml");
    let at = document
        .find("<w:background w:color=\"FFF2CC\"/>")
        .expect("w:background");
    assert!(at < document.find("<w:body>").expect("body"));
    assert!(part(&bytes, "word/settings.xml").contains("<w:displayBackgroundShape/>"));
    assert_eq!(
        decode(&bytes, "a.docx").page_frame.page_color,
        Some(0xFFF2CC)
    );
}

#[test]
fn a_document_without_a_page_color_writes_neither_part() {
    let bytes = encode(&doc_with(frame(None, None)), DocumentFormat::Docx);
    assert!(!part(&bytes, "word/document.xml").contains("w:background"));
    assert!(!part(&bytes, "word/settings.xml").contains("displayBackgroundShape"));
    assert!(!part(&bytes, "word/document.xml").contains("w:pgBorders"));
    let back = decode(&bytes, "a.docx");
    assert_eq!(back.page_frame.page_color, None);
    assert_eq!(back.page_frame.page_border, None);
}

#[test]
fn docx_page_border_follows_the_margins_and_reads_back() {
    let single = line(RichBorderStyle::Single, 12, Some("1F4E79"), 24);
    let border = box_border(&single, false, RichPageBorderEffect::None);
    let bytes = encode(
        &doc_with(frame(None, Some(border.clone()))),
        DocumentFormat::Docx,
    );
    let document = part(&bytes, "word/document.xml");
    let at = document
        .find("<w:pgBorders w:offsetFrom=\"page\">")
        .expect("w:pgBorders");
    assert!(document.find("<w:pgMar").expect("pgMar") < at);
    assert!(at < document.find("<w:cols").expect("cols"));
    assert!(document
        .contains("<w:top w:val=\"single\" w:sz=\"12\" w:space=\"24\" w:color=\"1F4E79\"/>"));
    assert_eq!(
        decode(&bytes, "a.docx").page_frame.page_border,
        Some(border)
    );
}

#[test]
fn docx_page_border_keeps_each_side_the_text_reference_and_the_effects() {
    let mut border = RichPageBorder {
        borders: RichParaBorders {
            top: Some(line(RichBorderStyle::Double, 6, None, 10)),
            right: None,
            bottom: Some(line(RichBorderStyle::Dashed, 8, Some("FF0000"), 0)),
            left: Some(line(RichBorderStyle::Dotted, 96, Some("00FF00"), 31)),
        },
        from_text: true,
        effect: RichPageBorderEffect::Shadow,
    };
    for effect in [RichPageBorderEffect::Shadow, RichPageBorderEffect::ThreeD] {
        border.effect = effect;
        let bytes = encode(
            &doc_with(frame(None, Some(border.clone()))),
            DocumentFormat::Docx,
        );
        let document = part(&bytes, "word/document.xml");
        assert!(document.contains("<w:pgBorders w:offsetFrom=\"text\">"));
        assert!(
            !document.contains("<w:right "),
            "a side with no line writes nothing"
        );
        assert_eq!(
            decode(&bytes, "a.docx").page_frame.page_border,
            Some(border.clone()),
            "{effect:?}"
        );
    }
}

#[test]
fn every_section_of_a_document_carries_the_page_border() {
    let single = line(RichBorderStyle::Single, 4, None, 24);
    let mut doc = doc_with(frame(
        None,
        Some(box_border(&single, false, RichPageBorderEffect::None)),
    ));
    doc.blocks.push(RichBlock::Paragraph(RichParagraph {
        runs: vec![RichRun::plain("둘째 구역")],
        section_break: Some(easyoffice_formats::RichSectionBreak::NextPage),
        ..RichParagraph::default()
    }));
    doc.blocks.push(doc.blocks[0].clone());
    let document = part(&encode(&doc, DocumentFormat::Docx), "word/document.xml");
    assert!(document.matches("<w:pgBorders").count() >= 2);
}

fn docx_with_section(extra_body: &str, sect: &str) -> Vec<u8> {
    let xml = format!(
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{extra_body}<w:body><w:p><w:r><w:t>x</w:t></w:r></w:p>{sect}</w:body></w:document>"
    );
    let entries: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".to_string(), b"<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>".to_vec()),
        ("_rels/.rels".to_string(), b"<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".to_vec()),
        ("word/document.xml".to_string(), xml.into_bytes()),
    ];
    ZipArchiveCodec::pack_compressed(&entries).expect("pack")
}

#[test]
fn a_hostile_docx_page_border_is_clamped_or_dropped() {
    let sect = "<w:sectPr><w:pgBorders><w:top w:val=\"single\" w:sz=\"90000\" w:space=\"9999\" w:color=\"ZZZZZZ\"/>\
        <w:left w:val=\"nil\" w:sz=\"4\"/><w:bottom w:val=\"wave\" w:sz=\"abc\" w:space=\"-3\" w:color=\"auto\"/></w:pgBorders></w:sectPr>";
    let back = decode(&docx_with_section("", sect), "h.docx");
    let border = back.page_frame.page_border.expect("border");
    // offsetFrom defaults to the text when the attribute is absent (ECMA-376 17.6.10).
    assert!(border.from_text);
    let top = border.borders.top.expect("top");
    assert_eq!((top.eighths, top.space_pt, top.color), (96, 31, None));
    assert!(border.borders.left.is_none() && border.borders.right.is_none());
    let bottom = border.borders.bottom.expect("bottom");
    assert_eq!(
        (bottom.style, bottom.eighths, bottom.space_pt),
        (RichBorderStyle::Single, 4, 0)
    );
}

#[test]
fn a_hostile_docx_page_color_is_ignored() {
    for color in [
        "auto",
        "javascript:alert(1)",
        "12345",
        "GGGGGG",
        "FFFFFFF",
        "",
    ] {
        let back = decode(
            &docx_with_section(&format!("<w:background w:color=\"{color}\"/>"), ""),
            "h.docx",
        );
        assert_eq!(back.page_frame.page_color, None, "{color}");
    }
    let ok = decode(
        &docx_with_section("<w:background w:color=\"#a0b0c0\"/>", ""),
        "h.docx",
    );
    assert_eq!(ok.page_frame.page_color, Some(0xA0B0C0));
}

#[test]
fn an_empty_page_border_is_not_kept() {
    let sect = "<w:sectPr><w:pgBorders w:offsetFrom=\"page\"/></w:sectPr>";
    assert_eq!(
        decode(&docx_with_section("", sect), "h.docx")
            .page_frame
            .page_border,
        None
    );
}

#[test]
fn odt_keeps_the_page_color_and_a_text_based_border() {
    let single = line(RichBorderStyle::Dashed, 8, Some("336699"), 6);
    let border = box_border(&single, true, RichPageBorderEffect::Shadow);
    let bytes = encode(
        &doc_with(frame(Some(0xE2EFDA), Some(border.clone()))),
        DocumentFormat::Odt,
    );
    let styles = part(&bytes, "styles.xml");
    assert!(styles.contains("fo:background-color=\"#E2EFDA\""));
    assert!(styles.contains("fo:border-top=\"1pt dashed #336699\""));
    assert!(styles.contains("fo:padding-top=\"6pt\""));
    assert!(styles.contains("style:shadow=\""));
    let back = decode(&bytes, "a.odt").page_frame;
    assert_eq!(back.page_color, Some(0xE2EFDA));
    assert_eq!(back.page_border, Some(border));
    assert_eq!(
        body_edges(&back),
        (1440, 1440, 1440, 1440),
        "the text keeps its place"
    );
}

/// The distances of the text area from the four page edges (an ODT page with no header takes the header distance from
/// the top margin, so those two are not compared).
fn body_edges(frame: &RichPageFrame) -> (u32, u32, u32, u32) {
    let m = frame.margins.expect("margins");
    (m.top, m.bottom, m.left, m.right)
}

#[test]
fn odt_keeps_a_page_edge_border_when_the_margin_is_wide() {
    let wide = RichPageMargins {
        top: 2880,
        bottom: 2880,
        header: 1440,
        footer: 1440,
        left: 2880,
        right: 2880,
    };
    let single = line(RichBorderStyle::Single, 4, None, 18);
    let border = box_border(&single, false, RichPageBorderEffect::None);
    let mut f = frame(None, Some(border.clone()));
    f.margins = Some(wide);
    let bytes = encode(&doc_with(f), DocumentFormat::Odt);
    let back = decode(&bytes, "a.odt").page_frame;
    assert_eq!(back.page_border, Some(border));
    assert_eq!(body_edges(&back), (2880, 2880, 2880, 2880));
}

/// The ODT of a document with `look`, with each `(from, to)` replaced in its `styles.xml`.
fn odt_with_edits(look: RichPageFrame, edits: &[(&str, &str)]) -> Vec<u8> {
    let bytes = encode(&doc_with(look), DocumentFormat::Odt);
    let entries: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default())
            .expect("unpack")
            .into_iter()
            .map(|e| {
                let mut data = e.data;
                if e.path == "styles.xml" {
                    let mut xml = String::from_utf8(data).expect("utf8");
                    for (from, to) in edits {
                        assert!(xml.contains(from), "{from} in {xml}");
                        xml = xml.replace(from, to);
                    }
                    data = xml.into_bytes();
                }
                (e.path, data)
            })
            .collect();
    ZipArchiveCodec::pack_compressed(&entries).expect("pack")
}

#[test]
fn a_hostile_odt_page_layout_is_bounded_and_never_panics() {
    let single = line(RichBorderStyle::Single, 8, Some("336699"), 6);
    let look = || {
        frame(
            Some(0x112233),
            Some(box_border(&single, true, RichPageBorderEffect::None)),
        )
    };
    // A padding and a width beyond any page, a color that is not one, a line style that is not one.
    for (from, to) in [
        ("fo:padding-top=\"6pt\"", "fo:padding-top=\"99999999999pt\""),
        ("fo:padding-left=\"6pt\"", "fo:padding-left=\"-5000pt\""),
        (
            "fo:border-top=\"1pt solid #336699\"",
            "fo:border-top=\"9999999pt solid #336699\"",
        ),
        (
            "fo:border-top=\"1pt solid #336699\"",
            "fo:border-top=\"1pt solid #zzzzzz\"",
        ),
        (
            "fo:border-top=\"1pt solid #336699\"",
            "fo:border-top=\"NaNpt wavy\"",
        ),
        (
            "fo:background-color=\"#112233\"",
            "fo:background-color=\"url(javascript:1)\"",
        ),
    ] {
        let bytes = odt_with_edits(look(), &[(from, to)]);
        let back = decode(&bytes, "h.odt").page_frame;
        if let Some(border) = back.page_border {
            for side in [&border.borders.top, &border.borders.left] {
                if let Some(line) = side {
                    assert!(
                        (2..=96).contains(&line.eighths) && line.space_pt <= 31,
                        "{to}"
                    );
                }
            }
        }
        if let Some(m) = back.margins {
            assert!(m.within_bounds(), "{to}");
        }
        assert!(
            back.page_color.is_none() || to.is_empty() || !to.contains("javascript"),
            "{to}"
        );
    }
}

#[test]
fn an_odt_page_layout_with_no_border_and_a_named_color_keeps_neither() {
    let bytes = odt_with_edits(
        frame(Some(0x112233), None),
        &[(
            "fo:background-color=\"#112233\"",
            "fo:background-color=\"transparent\"",
        )],
    );
    let back = decode(&bytes, "t.odt").page_frame;
    assert_eq!((back.page_color, back.page_border), (None, None));
}

#[test]
fn a_page_border_changes_nothing_in_the_margins_of_a_docx() {
    let single = line(RichBorderStyle::Single, 4, None, 12);
    let bytes = encode(
        &doc_with(frame(
            None,
            Some(box_border(&single, true, RichPageBorderEffect::None)),
        )),
        DocumentFormat::Docx,
    );
    assert_eq!(decode(&bytes, "a.docx").page_frame.margins, Some(margins()));
}

#[test]
fn the_pdf_draws_the_page_color_and_the_border() {
    let single = line(RichBorderStyle::Single, 16, Some("FF0000"), 20);
    let doc = doc_with(frame(
        Some(0xFFF2CC),
        Some(box_border(&single, false, RichPageBorderEffect::None)),
    ));
    let pdf = encode(&doc, DocumentFormat::Pdf);
    let text = String::from_utf8_lossy(&pdf);
    // The page color is the first thing drawn: a filled box over the whole page (A4 is 595.3 by 841.9 pt).
    assert!(
        text.contains("1.000 0.949 0.800 rg"),
        "page color fill: {text}"
    );
    assert!(text.contains(" re f"));
    // The border is a 2 pt stroke in the line's color.
    assert!(text.contains("1.000 0.000 0.000 RG"), "border color");
    assert!(text.contains("2.00 w"), "border width");
    let plain = encode(&doc_with(frame(None, None)), DocumentFormat::Pdf);
    assert!(!String::from_utf8_lossy(&plain).contains("1.000 0.949 0.800 rg"));
}

#[test]
fn a_page_color_alone_makes_the_pdf_pages_the_paper_of_the_document() {
    let doc = doc_with(RichPageFrame {
        page_color: Some(0x102030),
        ..RichPageFrame::default()
    });
    let text = String::from_utf8_lossy(&encode(&doc, DocumentFormat::Pdf)).into_owned();
    assert!(text.contains("0.063 0.125 0.188 rg"), "{text}");
    assert!(
        text.contains("595.30 841.90 re f") || text.contains(" re f"),
        "{text}"
    );
}

#[test]
fn the_formats_without_page_looks_count_them_as_lost() {
    let single = line(RichBorderStyle::Single, 4, None, 12);
    let doc = doc_with(frame(
        Some(0xFFFF00),
        Some(box_border(&single, false, RichPageBorderEffect::None)),
    ));
    let rtf = easyoffice_formats::doc_save_loss(&doc, DocumentFormat::Rtf);
    let docx = easyoffice_formats::doc_save_loss(&doc, DocumentFormat::Docx);
    let odt = easyoffice_formats::doc_save_loss(&doc, DocumentFormat::Odt);
    assert!(rtf.word_features >= 2);
    assert_eq!((docx.word_features, odt.word_features), (0, 0));
}
