//! The sources, a citation and the bibliography block through the save and open requests (PD-457): the list rides on the
//! payload as `bibliography`, a citation is a run with a `CITATION` field code, and a hostile list or instruction rejects
//! the save.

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

const CITED: &str = concat!(
    "{\"targetFormat\":\"docx\",",
    "\"bibliography\":{\"style\":\"MLA\",\"sources\":[{\"tag\":\"Kim20\",\"type\":\"Book\",",
    "\"authors\":[{\"last\":\"김\",\"first\":\"철수\",\"middle\":\"\"}],\"fields\":{\"Title\":\"책 & 글\",\"Year\":\"2020\"}}]},",
    "\"blocks\":[",
    "{\"type\":\"paragraph\",\"runs\":[{\"text\":\"본문 \"},{\"text\":\"(김)\",\"fieldCode\":\"CITATION Kim20 \\\\l 1042\"}]},",
    "{\"type\":\"paragraph\",\"toc\":1,\"tocSource\":{\"kind\":\"bibliography\"},\"runs\":[{\"text\":\"김철수. 책 & 글. 2020.\"}]}]}"
);

#[test]
fn the_sources_a_citation_and_the_block_survive_docx_save_and_reopen() {
    let bytes = save_docx(CITED).unwrap();
    let json = reopen(&bytes);
    assert!(
        json.contains(
            "\"bibliography\":{\"style\":\"MLA\",\"sources\":[{\"tag\":\"Kim20\",\"type\":\"Book\""
        ),
        "{json}"
    );
    assert!(json.contains("\"Title\":\"책 & 글\""), "{json}");
    assert!(
        json.contains("\"fieldCode\":\"CITATION Kim20 \\\\l 1042\""),
        "{json}"
    );
    assert!(
        json.contains("\"tocSource\":{\"kind\":\"bibliography\""),
        "{json}"
    );
}

#[test]
fn a_hostile_list_or_instruction_rejects_the_save() {
    for bad in [
        CITED.replace("\"style\":\"MLA\"", "\"style\":\"Evil\""),
        CITED.replace("\"tag\":\"Kim20\"", "\"tag\":\"a<b\""),
        CITED.replace("\"type\":\"Book\"", "\"type\":\"Hack\""),
        CITED.replace("\"Title\":", "\"Nope\":"),
        CITED.replace("CITATION Kim20", "CITATION a\\\"b"),
    ] {
        assert!(save_docx(&bad).is_none(), "{bad}");
    }
}
