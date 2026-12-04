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
    }
}

fn index_doc() -> RichDocument {
    RichDocument {
        title: "색인".to_string(),
        blocks: vec![
            entry("ㄱ", RichToc::Group, &index_source()),
            entry("가지\t1", RichToc::Entry(1), &index_source()),
            entry(
                "그림 1",
                RichToc::Entry(1),
                &RichTocSource::Captions {
                    label: "그림".to_string(),
                },
            ),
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
            (
                Some(RichToc::Entry(1)),
                RichTocSource::Captions {
                    label: "그림".to_string()
                }
            ),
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

#[test]
fn an_instruction_the_reader_does_not_take_makes_no_block() {
    let bytes = docx(&index_doc());
    for (from, to) in [
        ("\\c \"2\"", "\\c \"9\""),
        ("\\c \"2\"", "\\c \"-1\""),
        ("INDEX", "INCLUDETEXT"),
        ("\\c \"그림\"", "\\c \"\""),
    ] {
        let hostile = patched(&bytes, |xml| xml.replace(from, to));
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
    // The reader keeps the first MAX_INDEX_MARKS marks and drops the rest.
    let doc = read(&flood);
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
