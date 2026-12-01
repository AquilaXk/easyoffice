//! IPC round-trip and adversarial tests for P1.5 (`PD-421`):
//! - DOC `hyphenation` JSON save -> DOCX/ODT -> decode open JSON round-trip + Fail-Closed bounds.
//! - ODT & HWPX fields, bookmarks, and table headerRows round-trip over `convert_document_format`.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

fn dispatch(cmd: &str, payload: &str) -> StrictJsonValue {
    let raw = EasyOfficeIpcRouter::dispatch(cmd, payload).expect("ipc dispatch ok");
    StrictJsonValue::parse(&raw).expect("valid response json")
}

fn str_field<'a>(v: &'a StrictJsonValue, key: &str) -> &'a str {
    v.as_object()
        .and_then(|o| StrictJsonValue::get_field(o, key))
        .and_then(StrictJsonValue::as_str)
        .unwrap_or("")
}

fn num_field(v: &StrictJsonValue, key: &str) -> Option<u64> {
    v.as_object()
        .and_then(|o| StrictJsonValue::get_field(o, key))
        .and_then(StrictJsonValue::as_u64)
}

fn bool_field(v: &StrictJsonValue, key: &str) -> Option<bool> {
    v.as_object()
        .and_then(|o| StrictJsonValue::get_field(o, key))
        .and_then(StrictJsonValue::as_bool)
}

#[test]
fn doc_hyphenation_round_trips_over_ipc_for_docx_and_odt_and_rejects_bad_bounds() {
    for target in ["docx", "odt"] {
        let save_req = format!(
            concat!(
                "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"{}\",\"title\":\"하이픈\",",
                "\"hyphenation\":{{\"auto\":true,\"caps\":false,\"zoneTwips\":420,\"limit\":3}},",
                "\"blocks\":[{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"Internationalization\"}}]}}]}}"
            ),
            target
        );
        let saved = dispatch("convert_document_format", &save_req);
        let b64 = str_field(&saved, "convertedBase64");
        assert!(!b64.is_empty(), "{target} base64");

        let open_req = format!(
            "{{\"action\":\"decode\",\"fileName\":\"hyp.{target}\",\"sourceBase64\":\"{b64}\"}}"
        );
        let opened = dispatch("convert_document_format", &open_req);
        let hyp = StrictJsonValue::get_field(opened.as_object().unwrap(), "hyphenation")
            .expect("opened doc must carry hyphenation");
        assert_eq!(bool_field(hyp, "auto"), Some(true));
        assert_eq!(num_field(hyp, "limit"), Some(3));
        if target == "docx" {
            assert_eq!(bool_field(hyp, "caps"), Some(false));
            assert_eq!(num_field(hyp, "zoneTwips"), Some(420));
        }
    }

    // Fail-Closed on out-of-range zoneTwips or limit
    for bad in [
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"x\",\"hyphenation\":{\"auto\":true,\"zoneTwips\":0},\"blocks\":[{\"type\":\"paragraph\",\"runs\":[{\"text\":\"a\"}]}]}",
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"x\",\"hyphenation\":{\"auto\":true,\"zoneTwips\":99999},\"blocks\":[{\"type\":\"paragraph\",\"runs\":[{\"text\":\"a\"}]}]}",
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"x\",\"hyphenation\":{\"auto\":true,\"limit\":40000},\"blocks\":[{\"type\":\"paragraph\",\"runs\":[{\"text\":\"a\"}]}]}",
    ] {
        assert!(
            EasyOfficeIpcRouter::dispatch("convert_document_format", bad).is_err(),
            "hostile hyphenation must fail closed: {bad}"
        );
    }
}

#[test]
fn odt_and_hwpx_round_trip_fields_bookmarks_and_header_rows_over_ipc() {
    for target in ["odt", "hwpx"] {
        let save_req = format!(
            concat!(
                "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"{}\",\"title\":\"교차\",",
                "\"blocks\":[",
                "{{\"type\":\"paragraph\",\"runs\":[",
                "{{\"text\":\"도입\",\"bookmarkStart\":\"bm_intro\",\"bookmarkEnd\":\"bm_intro\"}},",
                "{{\"text\":\"2026-12-02\",\"fieldCode\":\"DATE\"}}",
                "]}},",
                "{{\"type\":\"table\",\"headerRows\":2,\"rows\":[[\"A\",\"B\"],[\"C\",\"D\"],[\"1\",\"2\"]]}}",
                "]}}"
            ),
            target
        );
        let saved = dispatch("convert_document_format", &save_req);
        let b64 = str_field(&saved, "convertedBase64");
        assert!(!b64.is_empty(), "{target} base64");

        let open_req = format!(
            "{{\"action\":\"decode\",\"fileName\":\"cross.{target}\",\"sourceBase64\":\"{b64}\"}}"
        );
        let opened = dispatch("convert_document_format", &open_req);
        let blocks = StrictJsonValue::get_field(opened.as_object().unwrap(), "blocks")
            .and_then(StrictJsonValue::as_array)
            .expect("blocks array");
        let p_runs = StrictJsonValue::get_field(blocks[0].as_object().unwrap(), "runs")
            .and_then(StrictJsonValue::as_array)
            .expect("runs array");
        assert!(
            p_runs
                .iter()
                .any(|r| str_field(r, "bookmarkStart") == "bm_intro"
                    && str_field(r, "bookmarkEnd") == "bm_intro"),
            "{target} bookmark round-trip"
        );
        assert!(
            p_runs.iter().any(|r| str_field(r, "fieldCode") == "DATE"),
            "{target} DATE field round-trip"
        );
        assert_eq!(
            num_field(&blocks[1], "headerRows"),
            Some(2),
            "{target} headerRows"
        );
    }
}
