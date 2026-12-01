//! DOC document comparison E2E IPC & adversarial boundary tests (`PD-418`).

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::{OoxmlCodec, OoxmlDocxPayload, StrictJsonValue};

fn run_compare(payload: &str) -> StrictJsonValue {
    let raw = EasyOfficeIpcRouter::dispatch("run_smart_assistant", payload).expect("compare ok");
    StrictJsonValue::parse(&raw).expect("valid json")
}

fn field_bool(obj: &[(String, StrictJsonValue)], key: &str) -> Option<bool> {
    StrictJsonValue::get_field(obj, key).and_then(StrictJsonValue::as_bool)
}

fn field_u64(obj: &[(String, StrictJsonValue)], key: &str) -> Option<u64> {
    StrictJsonValue::get_field(obj, key).and_then(StrictJsonValue::as_u64)
}

#[test]
fn compare_documents_returns_lcs_diff_lines_and_summary() {
    let req = r#"{"action":"compare_documents","before":["첫 문단","둘째 문단","셋째 문단"],"after":["첫 문단","수정된 둘째","셋째 문단","추가 문단"]}"#;
    let res = run_compare(req);
    let obj = res.as_object().unwrap();
    assert_eq!(field_bool(obj, "truncated"), Some(false));
    assert_eq!(StrictJsonValue::get_str(obj, "warning"), Some(""));
    let summary = StrictJsonValue::get_field(obj, "summary")
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(field_u64(summary, "unchanged"), Some(2));
    assert_eq!(field_u64(summary, "removed"), Some(1));
    assert_eq!(field_u64(summary, "added"), Some(2));
    let lines = StrictJsonValue::get_field(obj, "lines")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(lines.len(), 5);
}

#[test]
fn compare_documents_reports_explicit_warning_above_512_paragraph_cap() {
    let before: Vec<String> = (0..520).map(|i| format!("\"문단 {i}\"")).collect();
    let after: Vec<String> = (0..515).map(|i| format!("\"문단 {i}\"")).collect();
    let req = format!(
        "{{\"action\":\"compare_documents\",\"before\":[{}],\"after\":[{}]}}",
        before.join(","),
        after.join(",")
    );
    let res = run_compare(&req);
    let obj = res.as_object().unwrap();
    assert_eq!(field_bool(obj, "truncated"), Some(true));
    assert_eq!(field_u64(obj, "beforeCount"), Some(520));
    assert_eq!(field_u64(obj, "afterCount"), Some(515));
    let warning = StrictJsonValue::get_str(obj, "warning").unwrap_or("");
    assert!(
        warning.contains("512"),
        "expected 512 cap warning, got: {warning}"
    );
}

#[test]
fn compare_documents_decodes_docx_file_and_rejects_non_document_or_hostile_inputs() {
    let docx = OoxmlCodec::pack_docx(&OoxmlDocxPayload {
        title: "비교본".to_string(),
        paragraphs: vec!["공통 문단".to_string(), "새로 추가된 내용".to_string()],
        tables: Vec::new(),
    })
    .unwrap();
    let b64 = EasyOfficeIpcRouter::encode_base64(&docx);
    let req = format!(
        "{{\"action\":\"compare_documents\",\"before\":[\"공통 문단\",\"옛 내용\"],\"afterFileName\":\"rev2.docx\",\"afterSourceBase64\":\"{b64}\"}}"
    );
    let res = run_compare(&req);
    let obj = res.as_object().unwrap();
    let summary = StrictJsonValue::get_field(obj, "summary")
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(field_u64(summary, "unchanged"), Some(1));
    assert_eq!(field_u64(summary, "removed"), Some(1));
    assert_eq!(field_u64(summary, "added"), Some(1));

    // Reject XLSX workbook as comparison target.
    let xlsx =
        OoxmlCodec::pack_xlsx_multi(&[("Sheet1".to_string(), vec![(0, 0, "1".to_string())])])
            .unwrap();
    let xlsx_b64 = EasyOfficeIpcRouter::encode_base64(&xlsx);
    let bad_kind = format!(
        "{{\"action\":\"compare_documents\",\"before\":[\"a\"],\"afterFileName\":\"book.xlsx\",\"afterSourceBase64\":\"{xlsx_b64}\"}}"
    );
    assert!(EasyOfficeIpcRouter::dispatch("run_smart_assistant", &bad_kind).is_err());

    // Reject invalid JSON types, bad base64, and over-budget paragraph counts.
    let over_budget = format!(
        "{{\"action\":\"compare_documents\",\"before\":[{}],\"after\":[]}}",
        vec!["\"x\""; 8_193].join(",")
    );
    for bad in [
        r#"{"action":"compare_documents","before":"not-array","after":[]}"#,
        r#"{"action":"compare_documents","before":[123],"after":[]}"#,
        r#"{"action":"compare_documents","before":[],"afterFileName":"a.docx","afterSourceBase64":"!!!invalid!!!"}"#,
        over_budget.as_str(),
    ] {
        assert!(
            EasyOfficeIpcRouter::dispatch("run_smart_assistant", bad).is_err(),
            "expected err for hostile input"
        );
    }
}

#[test]
fn compare_documents_trims_decoded_docx_paragraphs_to_match_editor_extraction() {
    let docx = OoxmlCodec::pack_docx(&OoxmlDocxPayload {
        title: "공백".to_string(),
        paragraphs: vec!["  첫 문단  ".to_string(), " 둘째 문단\t".to_string()],
        tables: Vec::new(),
    })
    .expect("pack docx");
    let b64 = EasyOfficeIpcRouter::encode_base64(&docx);
    let req = format!(
        "{{\"action\":\"compare_documents\",\"before\":[\"첫 문단\",\"둘째 문단\"],\"afterFileName\":\"same.docx\",\"afterSourceBase64\":\"{b64}\"}}"
    );
    let res = run_compare(&req);
    let obj = res.as_object().unwrap();
    let summary = StrictJsonValue::get_field(obj, "summary")
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(field_u64(summary, "unchanged"), Some(2));
    assert_eq!(field_u64(summary, "added"), Some(0));
    assert_eq!(field_u64(summary, "removed"), Some(0));
}
