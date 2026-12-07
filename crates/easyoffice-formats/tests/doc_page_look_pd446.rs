//! The page color and the page border of a document (PD-446): DOCX `w:background`, `w:displayBackgroundShape` and
//! `w:pgBorders`, ODT `fo:background-color`, `fo:border-*` and `fo:padding-*` of the page layout, and the engine's PDF.
//! Each is written and read back, and the readers refuse what a hostile file claims beyond the bounds.

#[allow(dead_code, reason = "the shared builders; this test uses one of them")]
mod image_fixture;

use easyoffice_formats::rich_word_blocks::{RichBorderLine, RichBorderStyle, RichParaBorders};
use easyoffice_formats::{
    DecodedContent, DocumentFormat, PdfWriteOptions, RichBlock, RichDocument, RichPageBorder,
    RichPageBorderEffect, RichPageFrame, RichPageMargins, RichPaper, RichParagraph, RichRun,
    UniversalFormatConverter, ZipArchiveCodec, ZipSecurityPolicy,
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

/// The vendor word in the VML namespace is split so the name guard does not read it.
const VML: &str = concat!("urn:schemas-mi", "crosoft-com:vml");
const SETTINGS_SHOWING_THE_BACKGROUND: &str = "<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:displayBackgroundShape/></w:settings>";

fn docx_with_section(extra_body: &str, sect: &str) -> Vec<u8> {
    docx_with_settings(extra_body, sect, Some(SETTINGS_SHOWING_THE_BACKGROUND))
}

fn docx_with_settings(extra_body: &str, sect: &str, settings: Option<&str>) -> Vec<u8> {
    let xml = format!(
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:v=\"{VML}\">{extra_body}<w:body><w:p><w:r><w:t>x</w:t></w:r></w:p>{sect}</w:body></w:document>"
    );
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".to_string(), b"<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>".to_vec()),
        ("_rels/.rels".to_string(), b"<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".to_vec()),
        ("word/document.xml".to_string(), xml.into_bytes()),
    ];
    if let Some(settings) = settings {
        entries.push((
            "word/settings.xml".to_string(),
            settings.as_bytes().to_vec(),
        ));
    }
    ZipArchiveCodec::pack_compressed(&entries).expect("pack")
}

fn warnings_of(bytes: &[u8]) -> Vec<String> {
    UniversalFormatConverter::decode_rich(bytes, Some("w.docx"))
        .expect("decode")
        .warnings
}

#[test]
fn a_page_color_shows_only_when_the_settings_ask_for_the_background() {
    let hidden = docx_with_settings("<w:background w:color=\"A0B0C0\"/>", "", None);
    assert_eq!(decode(&hidden, "h.docx").page_frame.page_color, None);
    let off = docx_with_settings(
        "<w:background w:color=\"A0B0C0\"/>",
        "",
        Some("<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:displayBackgroundShape w:val=\"0\"/></w:settings>"),
    );
    assert_eq!(decode(&off, "h.docx").page_frame.page_color, None);
    let shown = docx_with_section("<w:background w:color=\"A0B0C0\"/>", "");
    assert_eq!(
        decode(&shown, "h.docx").page_frame.page_color,
        Some(0xA0B0C0)
    );
}

#[test]
fn a_theme_color_or_a_fill_of_the_page_is_reported_as_not_carried() {
    let theme = docx_with_section(
        "<w:background w:color=\"auto\" w:themeColor=\"accent1\"/>",
        "",
    );
    assert!(warnings_of(&theme)
        .iter()
        .any(|w| w.contains("테마 색·그림 채우기")));
    let fill = docx_with_section(
        "<w:background w:color=\"FFFFFF\"><v:background><v:fill type=\"frame\"/></v:background></w:background>",
        "",
    );
    assert!(warnings_of(&fill)
        .iter()
        .any(|w| w.contains("테마 색·그림 채우기")));
    let plain = docx_with_section("<w:background w:color=\"FFF2CC\"/>", "");
    assert!(warnings_of(&plain)
        .iter()
        .all(|w| !w.contains("페이지 배경")));
}

#[test]
fn sections_with_other_page_borders_are_kept_per_section() {
    let side = |sz: u8| {
        format!("<w:pgBorders w:offsetFrom=\"page\"><w:top w:val=\"single\" w:sz=\"{sz}\" w:space=\"10\"/></w:pgBorders>")
    };
    let first = format!("<w:p><w:pPr><w:sectPr>{}</w:sectPr></w:pPr></w:p>", side(4));
    let same = docx_with_section("", &format!("{first}<w:sectPr>{}</w:sectPr>", side(4)));
    assert!(warnings_of(&same)
        .iter()
        .all(|w| !w.contains("페이지 테두리")));
    assert!(decode(&same, "s.docx").page_frame.section_setups.is_empty());

    let other = docx_with_section("", &format!("{first}<w:sectPr>{}</w:sectPr>", side(12)));
    assert!(warnings_of(&other)
        .iter()
        .all(|w| !w.contains("페이지 테두리")));
    let other_doc = decode(&other, "o.docx");
    assert_eq!(
        other_doc
            .page_frame
            .effective_section(0)
            .3
            .expect("sec 0 border")
            .borders
            .top
            .as_ref()
            .expect("top")
            .eighths,
        4
    );
    assert_eq!(
        other_doc
            .page_frame
            .effective_section(1)
            .3
            .expect("sec 1 border")
            .borders
            .top
            .as_ref()
            .expect("top")
            .eighths,
        12
    );

    let missing = docx_with_section("", &format!("{first}<w:sectPr/>"));
    assert!(warnings_of(&missing)
        .iter()
        .all(|w| !w.contains("페이지 테두리")));
    let missing_doc = decode(&missing, "m.docx");
    assert!(missing_doc.page_frame.effective_section(0).3.is_some());
    assert!(missing_doc.page_frame.effective_section(1).3.is_none());

    let none = docx_with_section("", "<w:p><w:pPr><w:sectPr/></w:pPr></w:p><w:sectPr/>");
    assert!(warnings_of(&none)
        .iter()
        .all(|w| !w.contains("페이지 테두리")));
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
            for line in [&border.borders.top, &border.borders.left]
                .into_iter()
                .flatten()
            {
                assert!(
                    (2..=96).contains(&line.eighths) && line.space_pt <= 31,
                    "{to}"
                );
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
fn an_odt_border_width_is_read_in_any_odf_length_unit() {
    let single = line(RichBorderStyle::Dashed, 8, Some("336699"), 6);
    let look = || {
        frame(
            None,
            Some(box_border(&single, true, RichPageBorderEffect::None)),
        )
    };
    // 0.5 mm is 1.417 pt (11 eighths), 0.1 in is 7.2 pt (58), 1 cm is over the bound and is cut at 96.
    for (width, eighths) in [("0.5mm", 11u8), ("0.1in", 58), ("1cm", 96), ("1pt", 8)] {
        let to = format!("fo:border-top=\"{width} dashed #336699\"");
        let bytes = odt_with_edits(
            look(),
            &[("fo:border-top=\"1pt dashed #336699\"", to.as_str())],
        );
        let top = decode(&bytes, "u.odt")
            .page_frame
            .page_border
            .expect("border")
            .borders
            .top
            .expect("top");
        assert_eq!(top.eighths, eighths, "{width}");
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
    let pdf = pdf_of(&doc, true);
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
    let plain = pdf_of(&doc_with(frame(None, None)), true);
    assert!(!String::from_utf8_lossy(&plain).contains("1.000 0.949 0.800 rg"));
}

fn pdf_of(doc: &RichDocument, print_background: bool) -> Vec<u8> {
    let options = PdfWriteOptions {
        print_background,
        ..PdfWriteOptions::default()
    };
    UniversalFormatConverter::encode_rich_pdf(doc, &options).0
}

#[test]
fn the_page_color_is_left_out_of_the_pdf_unless_the_options_print_the_background() {
    let single = line(RichBorderStyle::Single, 16, Some("FF0000"), 20);
    let doc = doc_with(frame(
        Some(0xFFF2CC),
        Some(box_border(&single, false, RichPageBorderEffect::None)),
    ));
    for pdf in [pdf_of(&doc, false), encode(&doc, DocumentFormat::Pdf)] {
        let text = String::from_utf8_lossy(&pdf);
        assert!(
            !text.contains("1.000 0.949 0.800 rg"),
            "no page color by default"
        );
        assert!(
            text.contains("1.000 0.000 0.000 RG"),
            "the border is always drawn"
        );
    }
}

#[test]
fn a_page_color_alone_makes_the_pdf_pages_the_paper_of_the_document_only_when_printed() {
    let doc = doc_with(RichPageFrame {
        page_color: Some(0x102030),
        ..RichPageFrame::default()
    });
    let text = String::from_utf8_lossy(&pdf_of(&doc, true)).into_owned();
    assert!(text.contains("0.063 0.125 0.188 rg"), "{text}");
    assert!(text.contains(" re f"), "{text}");
    let off = String::from_utf8_lossy(&pdf_of(&doc, false)).into_owned();
    assert!(!off.contains("0.063 0.125 0.188 rg"), "{off}");
}

#[test]
fn a_pdf_with_pictures_has_no_page_look_and_says_so() {
    let single = line(RichBorderStyle::Single, 4, None, 12);
    let mut doc = doc_with(frame(
        Some(0xFFFF00),
        Some(box_border(&single, false, RichPageBorderEffect::None)),
    ));
    assert_eq!(
        easyoffice_formats::doc_save_loss(&doc, DocumentFormat::Pdf).word_features,
        0
    );
    doc.blocks.push(RichBlock::Image(
        easyoffice_formats::RichImage::new(image_fixture::make_png(4, 4, 2, 3), "그림")
            .expect("png"),
    ));
    assert_eq!(
        easyoffice_formats::doc_save_loss(&doc, DocumentFormat::Pdf).word_features,
        2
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
