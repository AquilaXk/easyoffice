use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

#[test]
fn dotx_and_form_controls_roundtrip_through_ipc_and_reject_hostile_inputs() {
    let payload = r#"{
        "sourceFormat": "docx",
        "targetFormat": "dotx",
        "forSave": true,
        "title": "신청서 서식",
        "blocks": [{
            "type": "paragraph",
            "runs": [
                {"text": "확인: "},
                {"text": "☑ 동의", "formControl": {"kind": "checkbox", "name": "Agree", "checked": true, "label": "동의"}},
                {"text": " / "},
                {"text": "보류", "formControl": {"kind": "dropdown", "name": "State", "options": ["승인", "보류", "반려"], "selected": 1}},
                {"text": " / "},
                {"text": "홍길동", "formControl": {"kind": "text", "name": "Name", "value": "홍길동", "defaultText": "성명"}}
            ]
        }]
    }"#;
    let saved =
        EasyOfficeIpcRouter::dispatch("convert_document_format", payload).expect("save dotx");
    let saved_json = StrictJsonValue::parse(&saved).expect("json");
    let b64 = saved_json
        .as_object()
        .and_then(|o| StrictJsonValue::get_field(o, "convertedBase64"))
        .and_then(StrictJsonValue::as_str)
        .expect("b64");

    let decoded = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"apply.dotx","sourceBase64":"{b64}"}}"#),
    )
    .expect("decode dotx");
    assert!(decoded.contains(r#""isTemplate":true"#), "{decoded}");
    assert!(decoded.contains(r#""kind":"checkbox""#), "{decoded}");
    assert!(decoded.contains(r#""checked":true"#), "{decoded}");
    assert!(decoded.contains(r#""kind":"dropdown""#), "{decoded}");
    assert!(decoded.contains(r#""selected":1"#), "{decoded}");
    assert!(decoded.contains(r#""kind":"text""#), "{decoded}");
    assert!(decoded.contains(r#""value":"홍길동""#), "{decoded}");

    // Hostile unknown formControl kind fails closed
    let hostile = payload.replace(r#""kind": "checkbox""#, r#""kind": "script""#);
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", &hostile).is_err());
}
