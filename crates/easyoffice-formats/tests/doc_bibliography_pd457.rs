//! Citations and the bibliography (PD-457): the sources are a custom XML part of the DOCX package, a citation is a `CITATION`
//! field, the bibliography is a `BIBLIOGRAPHY` block, and WordArt is a text box whose runs carry text effects. Each is written
//! and read back, and the reader refuses what a hostile file claims beyond the bounds.

use easyoffice_formats::rich_bibliography::{
    RichBibliography, RichPerson, RichSource, MAX_SOURCES,
};
use easyoffice_formats::rich_word_blocks::RichTextBox;
use easyoffice_formats::{
    CharAdvanced, DecodedContent, DocumentFormat, RichBlock, RichDocument, RichImageWrap,
    RichParagraph, RichRun, RichToc, RichTocSource, TextFx, UniversalFormatConverter,
    ZipArchiveCodec, ZipSecurityPolicy,
};

fn paragraph(text: &str) -> RichParagraph {
    RichParagraph {
        runs: vec![RichRun::plain(text)],
        ..RichParagraph::default()
    }
}

fn encode(doc: &RichDocument) -> Vec<u8> {
    UniversalFormatConverter::encode_rich(doc, DocumentFormat::Docx, None).expect("encode")
}

fn decode_with_warnings(bytes: &[u8]) -> (RichDocument, Vec<String>) {
    let decoded = UniversalFormatConverter::decode_rich(bytes, Some("x.docx")).expect("decode");
    match decoded.content {
        DecodedContent::Document(doc) => (doc, decoded.warnings),
        _ => panic!("document expected"),
    }
}

fn parts(bytes: &[u8]) -> Vec<(String, String)> {
    ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
        .expect("unpack")
        .into_iter()
        .map(|e| (e.path, String::from_utf8_lossy(&e.data).into_owned()))
        .collect()
}

fn part(bytes: &[u8], path: &str) -> String {
    parts(bytes)
        .into_iter()
        .find(|(p, _)| p == path)
        .unwrap_or_else(|| panic!("missing part {path}"))
        .1
}

/// The package with `path` replaced by `data`.
fn patched(bytes: &[u8], path: &str, data: &str) -> Vec<u8> {
    let mut entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    for e in &mut entries {
        if e.path == path {
            e.data = data.as_bytes().to_vec();
        }
    }
    let pairs: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    ZipArchiveCodec::pack_compressed(&pairs).unwrap()
}

fn source(tag: &str, title: &str) -> RichSource {
    RichSource {
        tag: tag.to_string(),
        source_type: "Book".to_string(),
        authors: vec![RichPerson {
            last: "김".to_string(),
            first: "철수".to_string(),
            middle: String::new(),
        }],
        corporate: None,
        fields: vec![
            ("Title".to_string(), title.to_string()),
            ("Year".to_string(), "2020".to_string()),
            ("Publisher".to_string(), "한빛".to_string()),
        ],
    }
}

fn citation_doc() -> RichDocument {
    let citation = RichRun {
        field_code: Some("CITATION Kim20 \\l 1042".to_string()),
        ..RichRun::plain("(김철수, 2020)")
    };
    let entry = |text: &str| RichParagraph {
        runs: vec![RichRun::plain(text)],
        toc: Some(RichToc::Entry(1)),
        toc_source: Some(Box::new(RichTocSource::Bibliography { switches: None })),
        ..RichParagraph::default()
    };
    RichDocument {
        title: "인용".to_string(),
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("본문 "), citation],
                ..RichParagraph::default()
            }),
            RichBlock::Paragraph(entry("김철수. (2020). 책 이름. 한빛.")),
            RichBlock::Paragraph(entry("이영희. (2019). 다른 책. 새벽.")),
        ],
        bibliography: Some(RichBibliography {
            style: "APA".to_string(),
            sources: vec![source("Kim20", "책 이름"), source("Lee19", "다른 책")],
        }),
        ..RichDocument::default()
    }
}

#[test]
fn the_sources_are_a_custom_xml_part_and_come_back() {
    let doc = citation_doc();
    let bytes = encode(&doc);
    let item = part(&bytes, "customXml/item1.xml");
    assert!(
        item.contains("<b:Sources SelectedStyle=\"\\APA.XSL\" StyleName=\"APA\""),
        "{item}"
    );
    assert!(item.contains("<b:Tag>Kim20</b:Tag>"), "{item}");
    assert!(part(&bytes, "customXml/itemProps1.xml").contains("ds:itemID"));
    assert!(part(&bytes, "customXml/_rels/item1.xml.rels").contains("customXmlProps"));
    assert!(part(&bytes, "word/_rels/document.xml.rels")
        .contains("relationships/customXml\" Target=\"../customXml/item1.xml\""));
    assert!(part(&bytes, "[Content_Types].xml").contains("/customXml/itemProps1.xml"));
    let (back, warnings) = decode_with_warnings(&bytes);
    assert_eq!(back.bibliography, doc.bibliography);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_citation_and_the_bibliography_block_come_back() {
    let bytes = encode(&citation_doc());
    let xml = part(&bytes, "word/document.xml");
    assert!(xml.contains("CITATION Kim20 \\l 1042"), "{xml}");
    assert!(xml.contains(" BIBLIOGRAPHY \\l 1042 "), "{xml}");
    assert!(xml.contains("w:val=\"Bibliography\""), "{xml}");
    let (back, _) = decode_with_warnings(&bytes);
    let RichBlock::Paragraph(first) = &back.blocks[0] else {
        panic!("paragraph expected");
    };
    let code = first.runs.iter().find_map(|r| r.field_code.as_deref());
    assert_eq!(code, Some("CITATION Kim20 \\l 1042"));
    let entries: Vec<_> = back
        .blocks
        .iter()
        .filter_map(|b| match b {
            RichBlock::Paragraph(p) if p.toc == Some(RichToc::Entry(1)) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .all(|p| matches!(p.block_source(), RichTocSource::Bibliography { .. })));
    assert_eq!(entries[0].plain_text(), "김철수. (2020). 책 이름. 한빛.");
}

#[test]
fn markup_in_a_source_text_stays_text() {
    let mut doc = citation_doc();
    let list = doc.bibliography.as_mut().unwrap();
    list.sources[0].fields[0].1 = "</b:Title><b:Tag>x</b:Tag>&\"'".to_string();
    list.sources[0].authors[0].last = "<김>".to_string();
    let bytes = encode(&doc);
    let item = part(&bytes, "customXml/item1.xml");
    assert!(
        !item.contains("<b:Tag>x</b:Tag>") && !item.contains("<김>"),
        "{item}"
    );
    assert_eq!(
        decode_with_warnings(&bytes).0.bibliography,
        doc.bibliography
    );
}

#[test]
fn a_flood_of_sources_in_a_file_is_cut_and_reported() {
    let bytes = encode(&citation_doc());
    let mut item = String::from("<b:Sources StyleName=\"MLA\" xmlns:b=\"http://schemas.openxmlformats.org/officeDocument/2006/bibliography\">");
    for n in 0..MAX_SOURCES + 7 {
        item.push_str(&format!(
            "<b:Source><b:Tag>T{n}</b:Tag><b:SourceType>Book</b:SourceType><b:Title>t{n}</b:Title></b:Source>"
        ));
    }
    item.push_str("</b:Sources>");
    let (back, warnings) = decode_with_warnings(&patched(&bytes, "customXml/item1.xml", &item));
    let list = back.bibliography.expect("list");
    assert_eq!(
        (list.style.as_str(), list.sources.len()),
        ("MLA", MAX_SOURCES)
    );
    assert!(
        warnings.iter().any(|w| w.contains("인용 원본 7개")),
        "{warnings:?}"
    );
}

/// The package with the entries `extra` added (a path that exists is replaced).
fn with_entries(bytes: &[u8], extra: &[(String, String)]) -> Vec<u8> {
    let mut pairs: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
            .unwrap()
            .into_iter()
            .map(|e| (e.path, e.data))
            .filter(|(path, _)| extra.iter().all(|(p, _)| p != path))
            .collect();
    pairs.extend(
        extra
            .iter()
            .map(|(path, data)| (path.clone(), data.clone().into_bytes())),
    );
    ZipArchiveCodec::pack_compressed(&pairs).unwrap()
}

#[test]
fn a_list_that_cannot_be_read_opens_the_document_without_it_and_says_so() {
    let bytes = encode(&citation_doc());
    let good = part(&bytes, "customXml/item1.xml");
    let truncated = good[..good.len() / 2].to_string();
    for broken in [
        "<b:Sources xmlns:b=\"x\"><b:Source><b:Tag>a</b:Tag></b:Sourc".to_string(),
        "<b:Sources StyleName=\"APA><b:Source/></b:Sources>".to_string(),
        truncated,
        "not xml at all <<<".to_string(),
    ] {
        let patched = with_entries(
            &bytes,
            &[("customXml/item1.xml".to_string(), broken.clone())],
        );
        let (back, warnings) = match UniversalFormatConverter::decode_rich(&patched, Some("x.docx"))
        {
            Ok(decoded) => match decoded.content {
                DecodedContent::Document(doc) => (doc, decoded.warnings),
                _ => panic!("document expected"),
            },
            Err(error) => panic!("the document must open: {error:?} for {broken:?}"),
        };
        assert!(back.bibliography.is_none(), "{broken:?}");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("인용 원본 목록을 읽지 못해")),
            "{broken:?}: {warnings:?}"
        );
        assert!(back.blocks.len() >= 3, "the body is kept");
    }
    // A part of another root is not a list and gives no warning.
    let other = with_entries(
        &bytes,
        &[(
            "customXml/item1.xml".to_string(),
            "<x:Other xmlns:x=\"y\"/>".to_string(),
        )],
    );
    let (back, warnings) = decode_with_warnings(&other);
    assert!(
        back.bibliography.is_none() && warnings.is_empty(),
        "{warnings:?}"
    );
}

#[test]
fn the_list_is_found_after_many_other_custom_parts_and_the_search_has_a_byte_bound() {
    let bytes = encode(&citation_doc());
    let list = part(&bytes, "customXml/item1.xml");
    let mut extra: Vec<(String, String)> = (2..40)
        .map(|n| {
            (
                format!("customXml/item{n}.xml"),
                "<x:Other xmlns:x=\"y\"/>".to_string(),
            )
        })
        .collect();
    // The list moves to the last of 40 items, behind the 16 the reader once looked at.
    extra.push((
        "customXml/item1.xml".to_string(),
        "<x:Other xmlns:x=\"y\"/>".to_string(),
    ));
    extra.push(("customXml/item99.xml".to_string(), list));
    let (back, warnings) = decode_with_warnings(&with_entries(&bytes, &extra));
    assert_eq!(
        back.bibliography.map(|b| b.sources.len()),
        Some(2),
        "{warnings:?}"
    );
    // Items past the byte bound before the list: the search ends with a warning.
    let filler = format!("<x:Other xmlns:x=\"y\">{}</x:Other>", "a".repeat(1_000_000));
    let mut heavy: Vec<(String, String)> = (2..14)
        .map(|n| (format!("customXml/item{n}.xml"), filler.clone()))
        .collect();
    heavy.push((
        "customXml/item1.xml".to_string(),
        "<x:Other xmlns:x=\"y\"/>".to_string(),
    ));
    heavy.push((
        "customXml/item99.xml".to_string(),
        part(&bytes, "customXml/item1.xml"),
    ));
    let (back, warnings) = decode_with_warnings(&with_entries(&bytes, &heavy));
    assert!(back.bibliography.is_none());
    assert!(
        warnings.iter().any(|w| w.contains("찾지 못")),
        "{warnings:?}"
    );
}

#[test]
fn what_the_list_does_not_keep_is_said_at_the_open() {
    let bytes = encode(&citation_doc());
    let item = "<b:Sources StyleName=\"APA\" xmlns:b=\"x\"><b:Source><b:Tag>a</b:Tag><b:Guid>{1}</b:Guid><b:LCID>1042</b:LCID>\
        <b:Title>t</b:Title></b:Source></b:Sources>";
    let (back, warnings) = decode_with_warnings(&with_entries(
        &bytes,
        &[("customXml/item1.xml".to_string(), item.to_string())],
    ));
    assert_eq!(back.bibliography.map(|b| b.sources.len()), Some(1));
    assert!(
        warnings.iter().any(|w| w.contains("항목 2개")),
        "{warnings:?}"
    );
}

#[test]
fn a_hostile_citation_instruction_is_not_a_field() {
    let bytes = encode(&citation_doc());
    let xml = part(&bytes, "word/document.xml");
    let hostile = xml.replace("CITATION Kim20 \\l 1042", "CITATION a&lt;b&gt;\"x \\l 1042");
    let (back, _) = decode_with_warnings(&patched(&bytes, "word/document.xml", &hostile));
    let RichBlock::Paragraph(first) = &back.blocks[0] else {
        panic!("paragraph expected");
    };
    assert!(first.runs.iter().all(|r| r.field_code.is_none()));
    let long = xml.replace("CITATION Kim20", &format!("CITATION {}", "k".repeat(300)));
    let (back, _) = decode_with_warnings(&patched(&bytes, "word/document.xml", &long));
    let RichBlock::Paragraph(first) = &back.blocks[0] else {
        panic!("paragraph expected");
    };
    assert!(first.runs.iter().all(|r| r.field_code.is_none()));
}

#[test]
fn a_document_without_sources_writes_no_custom_part() {
    let doc = RichDocument {
        blocks: vec![RichBlock::Paragraph(paragraph("본문"))],
        ..RichDocument::default()
    };
    let bytes = encode(&doc);
    assert!(parts(&bytes)
        .iter()
        .all(|(p, _)| !p.starts_with("customXml/")));
    assert!(decode_with_warnings(&bytes).0.bibliography.is_none());
}

#[test]
fn the_other_formats_say_the_sources_are_left_out() {
    let doc = citation_doc();
    let warnings = easyoffice_formats::doc_save_loss(&doc, DocumentFormat::Odt).warnings("ODT");
    assert!(
        warnings.iter().any(|w| w.contains("인용 원본")),
        "{warnings:?}"
    );
}

#[test]
fn word_art_is_a_text_box_whose_runs_keep_their_effects() {
    let mut art = RichRun::plain("제목");
    art.advanced = CharAdvanced {
        fx: TextFx {
            text_fill_color: Some(0x4472C4),
            text_outline_color: Some(0xFFFFFF),
            text_outline_width_qpt: Some(6),
            text_shadow: true,
            ..TextFx::default()
        },
        ..CharAdvanced::default()
    };
    art.size_half_pt = Some(80);
    art.bold = true;
    let mut host = paragraph("본문");
    host.word.text_boxes = vec![RichTextBox {
        paragraphs: vec![RichParagraph {
            runs: vec![art],
            ..RichParagraph::default()
        }],
        width_emu: 4_953_000,
        height_emu: 952_500,
        wrap: RichImageWrap::Square,
        fill: None,
        border: false,
        format: Default::default(),
    }];
    let doc = RichDocument {
        blocks: vec![RichBlock::Paragraph(host)],
        ..RichDocument::default()
    };
    let bytes = encode(&doc);
    let xml = part(&bytes, "word/document.xml");
    let boxed = xml.split("<w:txbxContent>").nth(1).expect("text box");
    assert!(
        boxed.contains("<w14:textFill>") && boxed.contains("<w14:textOutline"),
        "{xml}"
    );
    let (back, _) = decode_with_warnings(&bytes);
    let RichBlock::Paragraph(p) = &back.blocks[0] else {
        panic!("paragraph expected");
    };
    let fx = p.word.text_boxes[0].paragraphs[0].runs[0].advanced.fx;
    assert_eq!(fx.text_fill_color, Some(0x4472C4));
    assert_eq!(fx.text_outline_color, Some(0xFFFFFF));
    assert!(fx.text_shadow);
}
