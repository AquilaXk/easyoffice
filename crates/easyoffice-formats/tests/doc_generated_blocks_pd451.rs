//! Tables of figures, indexes and index entry marks (PD-451): the DOCX writer wraps a block in its own field
//! (`TOC \c "label"`, `INDEX`) and the reader gives the source back; a field instruction of a file that is not one of
//! those, or past a bound, never makes a block, and a flood of entry marks cannot grow the document without a bound.

use easyoffice_formats::{
    DecodedContent, DocumentFormat, RichBlock, RichDocument, RichParagraph, RichRun, RichToc,
    RichTocSource, UniversalFormatConverter, ZipArchiveCodec, ZipSecurityPolicy,
};

fn entry(text: &str, toc: RichToc, source: &RichTocSource) -> RichBlock {
    RichBlock::Paragraph(RichParagraph {
        runs: vec![RichRun::plain(text)],
        toc: Some(toc),
        toc_source: Some(Box::new(source.clone())),
        ..RichParagraph::default()
    })
}

fn index_source() -> RichTocSource {
    RichTocSource::Index {
        columns: 2,
        right_align: true,
        switches: Some("\\h \"A\" \\z \"1042\"".to_string()),
    }
}

fn figures_source(label: &str) -> RichTocSource {
    RichTocSource::Captions {
        label: label.to_string(),
        switches: Some("\\h \\z".to_string()),
    }
}

fn index_doc() -> RichDocument {
    RichDocument {
        title: "색인".to_string(),
        blocks: vec![
            entry("ㄱ", RichToc::Group, &index_source()),
            entry("가지\t1", RichToc::Entry(1), &index_source()),
            entry("그림 1", RichToc::Entry(1), &figures_source("그림")),
        ],
        ..RichDocument::default()
    }
}

fn docx(doc: &RichDocument) -> Vec<u8> {
    UniversalFormatConverter::encode_rich(doc, DocumentFormat::Docx, None).unwrap()
}

fn read(bytes: &[u8]) -> RichDocument {
    let DecodedContent::Document(doc) =
        UniversalFormatConverter::decode_rich(bytes, Some("x.docx"))
            .unwrap()
            .content
    else {
        panic!("document expected");
    };
    doc
}

/// The document part with `edit` applied, packed again.
fn patched(bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
    let mut entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    for e in &mut entries {
        if e.path == "word/document.xml" {
            e.data = edit(&String::from_utf8(e.data.clone()).unwrap()).into_bytes();
        }
    }
    let pairs: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    ZipArchiveCodec::pack_compressed(&pairs).unwrap()
}

fn sources(doc: &RichDocument) -> Vec<(Option<RichToc>, RichTocSource)> {
    doc.blocks
        .iter()
        .filter_map(|b| match b {
            RichBlock::Paragraph(p) => Some((p.toc, p.block_source().clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn blocks_of_two_sources_next_to_each_other_read_back_with_their_own_source() {
    let back = read(&docx(&index_doc()));
    assert_eq!(
        sources(&back),
        vec![
            (Some(RichToc::Group), index_source()),
            (Some(RichToc::Entry(1)), index_source()),
            (Some(RichToc::Entry(1)), figures_source("그림")),
        ]
    );
    let RichBlock::Paragraph(entry) = &back.blocks[1] else {
        panic!("paragraph expected");
    };
    assert_eq!(
        entry.plain_text(),
        "가지\t1",
        "the pages of an index entry stay text"
    );
}

/// The text as the document part has it: the quotes of an instruction are escaped.
fn q(text: &str) -> String {
    text.replace('"', "&quot;")
}

#[test]
fn an_instruction_the_reader_does_not_take_makes_no_block() {
    let bytes = docx(&index_doc());
    for (from, to) in [
        ("\\c \"2\"", "\\c \"9\""),
        ("\\c \"2\"", "\\c \"-1\""),
        ("INDEX", "INCLUDETEXT"),
        ("\\c \"그림\"", "\\c \"\""),
    ] {
        let hostile = patched(&bytes, |xml| xml.replace(&q(from), &q(to)));
        assert_ne!(hostile, bytes, "{from}");
        let back = read(&hostile);
        let blocks = sources(&back);
        let kept = blocks
            .iter()
            .filter(|(role, source)| role.is_some() && *source != RichTocSource::Headings)
            .count();
        let expected = match from {
            "\\c \"2\"" | "INDEX" => 1,
            _ => 2,
        };
        assert_eq!(kept, expected, "{from} -> {to}: {blocks:?}");
    }
}

#[test]
fn a_flood_of_entry_marks_in_a_file_is_bounded_by_the_text_budget() {
    let doc = RichDocument {
        title: "표시".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun {
                text: String::new(),
                field_code: Some("XE \"가\"".to_string()),
                ..RichRun::default()
            }],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    let bytes = docx(&doc);
    let flood = patched(&bytes, |xml| {
        let begin = xml
            .find("<w:r><w:fldChar w:fldCharType=\"begin\"/>")
            .unwrap();
        let end_marker = "<w:fldChar w:fldCharType=\"end\"/></w:r>";
        let end = xml.find(end_marker).unwrap() + end_marker.len();
        xml.replace(&xml[begin..end], &xml[begin..end].repeat(200_000))
    });
    // The reader keeps the first MAX_INDEX_MARKS marks, drops the rest and says so in the warnings of the open.
    let decoded = UniversalFormatConverter::decode_rich(&flood, Some("flood.docx")).unwrap();
    let dropped = 200_000 - easyoffice_formats::rich_word_features::MAX_INDEX_MARKS;
    assert!(
        decoded
            .warnings
            .iter()
            .any(|w| w.contains(&format!("색인 항목 {dropped}개"))),
        "{:?}",
        decoded.warnings
    );
    let DecodedContent::Document(doc) = decoded.content else {
        panic!("document expected");
    };
    let marks: usize = doc
        .blocks
        .iter()
        .map(|b| match b {
            RichBlock::Paragraph(p) => p.runs.iter().filter(|r| r.field_code.is_some()).count(),
            _ => 0,
        })
        .sum();
    assert_eq!(
        marks,
        easyoffice_formats::rich_word_features::MAX_INDEX_MARKS
    );
}

fn document_xml(bytes: &[u8]) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    let part = entries.iter().find(|e| e.path == "word/document.xml");
    String::from_utf8(part.unwrap().data.clone()).unwrap()
}

#[test]
fn a_label_or_an_entry_with_markup_characters_is_escaped_and_round_trips() {
    let labels = ["A&B", "<", ">", "</w:instrText></w:r><w:p>", "a'b"];
    let mut doc = RichDocument {
        title: "이스케이프".to_string(),
        ..RichDocument::default()
    };
    for label in labels {
        doc.blocks
            .push(entry("항목", RichToc::Entry(1), &figures_source(label)));
        doc.blocks
            .push(entry("구분", RichToc::Title, &RichTocSource::Headings));
    }
    doc.blocks.push(RichBlock::Paragraph(RichParagraph {
        runs: vec![RichRun {
            field_code: Some("XE \"A&B <b> </w:instrText>\"".to_string()),
            ..RichRun::default()
        }],
        ..RichParagraph::default()
    }));
    let bytes = docx(&doc);
    let xml = document_xml(&bytes);
    assert_eq!(
        xml.matches("<w:instrText").count(),
        xml.matches("</w:instrText>").count(),
        "{xml}"
    );
    assert!(
        !xml.contains("<w:p></w:r>") && !xml.contains("<b> </w:instrText>"),
        "{xml}"
    );
    assert!(
        xml.contains("A&amp;B") && xml.contains("&lt;/w:instrText&gt;"),
        "{xml}"
    );
    let back = read(&bytes);
    let read_labels: Vec<String> = back
        .blocks
        .iter()
        .filter_map(|b| match b {
            RichBlock::Paragraph(p) => match p.block_source() {
                RichTocSource::Captions { label, .. } => Some(label.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(read_labels, labels.map(str::to_string));
    let mark = back
        .blocks
        .iter()
        .filter_map(|b| match b {
            RichBlock::Paragraph(p) => p.runs.iter().find_map(|r| r.field_code.clone()),
            _ => None,
        })
        .next()
        .unwrap();
    assert_eq!(mark, "XE \"A&B <b> </w:instrText>\"");
}

#[test]
fn the_other_switches_of_a_file_survive_open_and_save() {
    let bytes = docx(&index_doc());
    let file = patched(&bytes, |xml| {
        xml.replace(
            &q("\\h \"A\" \\z \"1042\""),
            &q("\\b \"부록\" \\f \"x\" \\h \"가\" \\z \"1033\" \\r"),
        )
        .replace("\\h \\z", &q("\\h \\z \\p \" \" \\t \"A,1\""))
    });
    let once = read(&file);
    let rewritten = docx(&once);
    let xml = document_xml(&rewritten);
    for kept in [
        "\\b \"부록\"",
        "\\f \"x\"",
        "\\h \"가\"",
        "\\z \"1033\"",
        "\\p \" \"",
        "\\t \"A,1\"",
    ] {
        assert!(xml.contains(&q(kept)), "{kept}: {xml}");
    }
    assert_eq!(sources(&read(&rewritten)), sources(&once));
}
