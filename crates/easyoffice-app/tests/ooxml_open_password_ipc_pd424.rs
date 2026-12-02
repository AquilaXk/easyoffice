use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

fn parse_obj(raw: &str) -> Vec<(String, StrictJsonValue)> {
    match StrictJsonValue::parse(raw).expect("valid json") {
        StrictJsonValue::Object(entries) => entries,
        other => panic!("expected object, got {other:?}"),
    }
}

fn str_field<'a>(entries: &'a [(String, StrictJsonValue)], key: &str) -> &'a str {
    StrictJsonValue::get_field(entries, key)
        .and_then(StrictJsonValue::as_str)
        .unwrap_or("")
}

#[test]
fn ooxml_open_password_ipc_roundtrip_for_doc_sheet_slide_and_loss_refusal() {
    let cases = [
        (
            "docx",
            "secret.docx",
            "DOC",
            r#"{"sourceFormat":"docx","targetFormat":"docx","forSave":true,"title":"기밀문서","openPassword":"DocPw#2026","blocks":[{"type":"paragraph","runs":[{"text":"암호화 본문"}]}]}"#,
            "암호화 본문",
        ),
        (
            "xlsx",
            "secret.xlsx",
            "SHEET",
            r#"{"sourceFormat":"xlsx","targetFormat":"xlsx","forSave":true,"title":"기밀시트","openPassword":"DocPw#2026","sheets":[{"name":"Sheet1","cells":[{"ref":"A1","raw":"비밀수치"},{"ref":"B1","raw":"=10+32"}]}]}"#,
            "비밀수치",
        ),
        (
            "pptx",
            "secret.pptx",
            "SLIDE",
            r#"{"sourceFormat":"pptx","targetFormat":"pptx","forSave":true,"title":"기밀발표","openPassword":"DocPw#2026","slides":[{"title":"비밀 발표","bullets":["항목 하나"],"notes":""}]}"#,
            "비밀 발표",
        ),
    ];

    for (ext, file_name, expected_mod, save_payload, needle) in cases {
        let saved_raw = EasyOfficeIpcRouter::dispatch("convert_document_format", save_payload)
            .expect("encrypted save");
        let saved = parse_obj(&saved_raw);
        assert_eq!(str_field(&saved, "status"), "OK");
        let b64 = str_field(&saved, "convertedBase64");
        assert!(!b64.is_empty());

        // 1. Decode without password -> PASSWORD_REQUIRED
        let req_no_pw =
            format!(r#"{{"action":"decode","fileName":"{file_name}","sourceBase64":"{b64}"}}"#);
        let resp_no_pw = parse_obj(
            &EasyOfficeIpcRouter::dispatch("convert_document_format", &req_no_pw).unwrap(),
        );
        assert_eq!(str_field(&resp_no_pw, "status"), "PASSWORD_REQUIRED");

        // 2. Decode with wrong password -> WRONG_PASSWORD
        let req_bad_pw = format!(
            r#"{{"action":"decode","fileName":"{file_name}","sourceBase64":"{b64}","openPassword":"wrong"}}"#
        );
        let resp_bad_pw = parse_obj(
            &EasyOfficeIpcRouter::dispatch("convert_document_format", &req_bad_pw).unwrap(),
        );
        assert_eq!(str_field(&resp_bad_pw, "status"), "WRONG_PASSWORD");

        // 3. Decode with correct password -> OK + encrypted:true + exact content
        let req_ok = format!(
            r#"{{"action":"decode","fileName":"{file_name}","sourceBase64":"{b64}","openPassword":"DocPw#2026"}}"#
        );
        let raw_ok = EasyOfficeIpcRouter::dispatch("convert_document_format", &req_ok).unwrap();
        let resp_ok = parse_obj(&raw_ok);
        assert_eq!(str_field(&resp_ok, "status"), "OK");
        assert_eq!(str_field(&resp_ok, "module"), expected_mod);
        assert_eq!(str_field(&resp_ok, "format"), ext);
        assert_eq!(
            StrictJsonValue::get_field(&resp_ok, "encrypted").and_then(StrictJsonValue::as_bool),
            Some(true)
        );
        assert!(
            raw_ok.contains(needle),
            "decoded payload missing {needle}: {raw_ok}"
        );
    }

    // 4. Saving with openPassword to non-OOXML (ODT) refuses unless acceptPasswordLoss: true
    let odt_refuse = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        r#"{"sourceFormat":"docx","targetFormat":"odt","forSave":true,"title":"손실거부","openPassword":"DocPw#2026","blocks":[{"type":"paragraph","runs":[{"text":"본문"}]}]}"#,
    )
    .unwrap();
    assert!(
        odt_refuse.contains("\"refused\":\"passwordLoss\""),
        "{odt_refuse}"
    );

    let odt_accept = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        r#"{"sourceFormat":"docx","targetFormat":"odt","forSave":true,"acceptPasswordLoss":true,"title":"손실허용","openPassword":"DocPw#2026","blocks":[{"type":"paragraph","runs":[{"text":"본문"}]}]}"#,
    )
    .unwrap();
    assert!(odt_accept.contains("\"status\":\"OK\""));
    assert!(odt_accept.contains("열기 암호를 지원하지 않아"));
}
