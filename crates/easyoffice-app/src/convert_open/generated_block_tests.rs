//! A table of figures, an index with its entry marks and the per-paragraph line number switch through the save and
//! open requests: the field instruction of a block is written and read as a typed value, and a hostile one is refused.

use super::tests::{json_field, request};
use super::*;

fn save_docx(payload: &str) -> Option<Vec<u8>> {
    let saved = EasyOfficeIpcRouter::dispatch("convert_document_format", payload).ok()?;
    EasyOfficeIpcRouter::decode_base64(json_field(&saved, "convertedBase64"))
}

fn reopen(bytes: &[u8]) -> String {
    EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &request(Some("decode"), "문서.docx", bytes, ""),
    )
    .unwrap()
}

fn document_xml(bytes: &[u8]) -> String {
    let entries = easyoffice_formats::ZipArchiveCodec::unpack(
        bytes,
        &easyoffice_formats::ZipSecurityPolicy::default(),
    )
    .unwrap();
    let entry = entries
        .iter()
        .find(|e| e.path == "word/document.xml")
        .unwrap();
    String::from_utf8(entry.data.clone()).unwrap()
}

const FIGURES: &str = concat!(
    "{\"targetFormat\":\"docx\",\"blocks\":[",
    "{\"type\":\"paragraph\",\"toc\":1,\"tocPage\":2,\"tocDots\":true,\"tocSource\":{\"kind\":\"captions\",\"label\":\"그림\"},\"runs\":[{\"text\":\"그림 1 첫째\",\"link\":\"#_Toc1000001\"}]},",
    "{\"type\":\"paragraph\",\"toc\":1,\"tocPage\":3,\"tocDots\":true,\"tocSource\":{\"kind\":\"captions\",\"label\":\"그림\"},\"runs\":[{\"text\":\"그림 2 둘째\",\"link\":\"#_Toc1000002\"}]},",
    "{\"type\":\"paragraph\",\"caption\":true,\"bookmark\":1000001,\"runs\":[{\"text\":\"그림 1 첫째\"}]},",
    "{\"type\":\"paragraph\",\"caption\":true,\"bookmark\":1000002,\"runs\":[{\"text\":\"그림 2 둘째\"}]}]}"
);

#[test]
fn a_table_of_figures_is_one_toc_caption_field_and_reads_back_with_its_label() {
    let bytes = save_docx(FIGURES).unwrap();
    let xml = document_xml(&bytes);
    assert_eq!(xml.matches("TOC \\h \\z \\c \"그림\"").count(), 1, "{xml}");
    assert!(xml.contains("w:pStyle w:val=\"TableofFigures\""), "{xml}");
    assert!(!xml.contains("Table of Contents"), "{xml}");
    let json = reopen(&bytes);
    assert_eq!(
        json.matches("\"tocSource\":{\"kind\":\"captions\",\"label\":\"그림\"}")
            .count(),
        2,
        "{json}"
    );
    assert!(json.contains("\"tocPage\":2,\"tocDots\":true"), "{json}");
}

#[test]
fn a_table_of_figures_next_to_a_table_of_contents_stays_two_fields() {
    let payload = FIGURES.replacen(
        "\"blocks\":[",
        "\"blocks\":[{\"type\":\"paragraph\",\"toc\":1,\"runs\":[{\"text\":\"개요\"}]},",
        1,
    );
    let xml = document_xml(&save_docx(&payload).unwrap());
    assert_eq!(xml.matches("TOC \\o \"1-1\"").count(), 1, "{xml}");
    assert_eq!(xml.matches("\\c \"그림\"").count(), 1, "{xml}");
    assert!(xml.matches("fldCharType=\"end\"").count() >= 2, "{xml}");
}

const INDEX: &str = concat!(
    "{\"targetFormat\":\"docx\",\"blocks\":[",
    "{\"type\":\"paragraph\",\"runs\":[{\"text\":\"사과\"},{\"text\":\"\",\"fieldCode\":\"XE \\\"사과\\\"\"},{\"text\":\" 이야기\"}]},",
    "{\"type\":\"paragraph\",\"toc\":10,\"tocSource\":{\"kind\":\"index\",\"columns\":2,\"rightAlign\":true},\"runs\":[{\"text\":\"ㅅ\"}]},",
    "{\"type\":\"paragraph\",\"toc\":1,\"tocSource\":{\"kind\":\"index\",\"columns\":2,\"rightAlign\":true},\"runs\":[{\"text\":\"사과\\t1\"}]}]}"
);

#[test]
fn an_index_and_its_entry_marks_survive_docx_save_and_reopen() {
    let bytes = save_docx(INDEX).unwrap();
    let xml = document_xml(&bytes);
    assert!(xml.contains("XE &quot;사과&quot;"), "{xml}");
    assert_eq!(xml.matches(" INDEX \\e \"\t\"").count(), 1, "{xml}");
    assert!(xml.contains("w:pStyle w:val=\"IndexHeading\""), "{xml}");
    assert!(xml.contains("w:pStyle w:val=\"Index1\""), "{xml}");
    let json = reopen(&bytes);
    assert!(json.contains("\"fieldCode\":\"XE \\\"사과\\\"\""), "{json}");
    assert!(
        json.contains(
            "\"toc\":10,\"tocSource\":{\"kind\":\"index\",\"columns\":2,\"rightAlign\":true}"
        ),
        "{json}"
    );
    assert!(
        json.contains(
            "\"toc\":1,\"tocSource\":{\"kind\":\"index\",\"columns\":2,\"rightAlign\":true}"
        ),
        "{json}"
    );
    assert!(json.contains("사과\\t1"), "{json}");
}

#[test]
fn a_hostile_block_source_or_entry_mark_rejects_the_save() {
    for (good, bad) in [
        (INDEX, INDEX.replace("\"columns\":2", "\"columns\":9")),
        (
            INDEX,
            INDEX.replace("\"kind\":\"index\"", "\"kind\":\"macro\""),
        ),
        (INDEX, INDEX.replace("\"toc\":10", "\"toc\":11")),
        (
            INDEX,
            INDEX.replace(
                "XE \\\"사과\\\"",
                &format!("XE \\\"{}\\\"", "가".repeat(100)),
            ),
        ),
        (
            FIGURES,
            FIGURES.replace("\"label\":\"그림\"", "\"label\":\"\""),
        ),
        (
            FIGURES,
            FIGURES.replace(
                "\"label\":\"그림\"",
                &format!("\"label\":\"{}\"", "가".repeat(41)),
            ),
        ),
        (
            FIGURES,
            FIGURES.replace("\"label\":\"그림\"", "\"label\":\"a\\\"b\""),
        ),
    ] {
        assert!(save_docx(good).is_some());
        assert!(save_docx(&bad).is_none(), "{bad}");
    }
    let orphan = "{\"targetFormat\":\"docx\",\"blocks\":[{\"type\":\"paragraph\",\"tocSource\":{\"kind\":\"index\",\"columns\":1,\"rightAlign\":false},\"runs\":[{\"text\":\"가\"}]}]}";
    assert!(save_docx(orphan).is_none());
}

#[test]
fn a_foreign_toc_field_is_not_a_block_source() {
    // A `TOC \o` field with figure-list styles and an INDEX with 9 columns are plain paragraphs, not blocks.
    let hostile = [
        "TOC \\o \"1-3\" \\h",
        "INDEX \\c \"9\"",
        "INDEX \\c \"-1\"",
        "TOC \\c \"unterminated",
    ];
    for instruction in hostile {
        assert!(
            easyoffice_formats::rich_toc_source::parse_block_instruction(instruction).is_none(),
            "{instruction}"
        );
    }
}

#[test]
fn suppress_line_numbers_survives_docx_save_and_reopen() {
    let payload = concat!(
        "{\"targetFormat\":\"docx\",\"lineNumbers\":{\"start\":1,\"countBy\":1,\"distance\":0,\"restart\":\"newPage\"},\"blocks\":[",
        "{\"type\":\"paragraph\",\"suppressLineNumbers\":true,\"runs\":[{\"text\":\"번호 없음\"}]},",
        "{\"type\":\"paragraph\",\"runs\":[{\"text\":\"번호 있음\"}]}]}"
    );
    let bytes = save_docx(payload).unwrap();
    let xml = document_xml(&bytes);
    assert_eq!(xml.matches("<w:suppressLineNumbers/>").count(), 1, "{xml}");
    let json = reopen(&bytes);
    assert_eq!(
        json.matches("\"suppressLineNumbers\":true").count(),
        1,
        "{json}"
    );
}
