//! Sheet & Slide core properties IPC round-trip and adversarial JSON tests (`PD-417`).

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

#[test]
fn sheet_xlsx_and_ods_round_trip_properties_over_ipc() {
    for target in ["xlsx", "ods"] {
        let save_req = format!(
            concat!(
                "{{\"sourceFormat\":\"xlsx\",\"targetFormat\":\"{}\",\"title\":\"예산\",",
                "\"properties\":{{\"title\":\"연간 예산표\",\"author\":\"김철수\",\"subject\":\"예산\",\"keywords\":\"재무, 2026\",\"comments\":\"확정본\"}},",
                "\"sheets\":[{{\"name\":\"Sheet1\",\"cells\":[{{\"ref\":\"A1\",\"raw\":\"100\"}}]}}]}}"
            ),
            target
        );
        let saved = dispatch("convert_document_format", &save_req);
        let b64 = str_field(&saved, "convertedBase64");
        assert!(!b64.is_empty(), "{target} save returned empty base64");

        let open_req = format!(
            "{{\"action\":\"decode\",\"fileName\":\"budget.{target}\",\"sourceBase64\":\"{b64}\"}}"
        );
        let opened = dispatch("convert_document_format", &open_req);
        let props = StrictJsonValue::get_field(opened.as_object().unwrap(), "properties")
            .expect("opened workbook must carry properties");
        assert_eq!(str_field(props, "title"), "연간 예산표");
        assert_eq!(str_field(props, "author"), "김철수");
        assert_eq!(str_field(props, "subject"), "예산");
        assert_eq!(str_field(props, "keywords"), "재무, 2026");
        assert_eq!(str_field(props, "comments"), "확정본");
    }
}

#[test]
fn slide_pptx_and_odp_round_trip_properties_over_ipc() {
    for target in ["pptx", "odp"] {
        let save_req = format!(
            concat!(
                "{{\"sourceFormat\":\"pptx\",\"targetFormat\":\"{}\",\"title\":\"발표\",",
                "\"properties\":{{\"title\":\"제품 로드맵\",\"author\":\"이영희\",\"subject\":\"기획\",\"keywords\":\"로드맵, 2026\",\"comments\":\"발표용\"}},",
                "\"slides\":[{{\"title\":\"소개\",\"bullets\":[\"첫 항목\"],\"notes\":\"\"}}]}}"
            ),
            target
        );
        let saved = dispatch("convert_document_format", &save_req);
        let b64 = str_field(&saved, "convertedBase64");
        assert!(!b64.is_empty(), "{target} save returned empty base64");

        let open_req = format!(
            "{{\"action\":\"decode\",\"fileName\":\"deck.{target}\",\"sourceBase64\":\"{b64}\"}}"
        );
        let opened = dispatch("convert_document_format", &open_req);
        let props = StrictJsonValue::get_field(opened.as_object().unwrap(), "properties")
            .expect("opened deck must carry properties");
        assert_eq!(str_field(props, "title"), "제품 로드맵");
        assert_eq!(str_field(props, "author"), "이영희");
        assert_eq!(str_field(props, "subject"), "기획");
        assert_eq!(str_field(props, "keywords"), "로드맵, 2026");
        assert_eq!(str_field(props, "comments"), "발표용");
    }
}

#[test]
fn hostile_properties_json_is_rejected_fail_closed_for_sheet_and_slide() {
    let huge = "a".repeat(5_000);
    for req in [
        format!("{{\"sourceFormat\":\"xlsx\",\"targetFormat\":\"xlsx\",\"properties\":{{\"author\":\"{huge}\"}},\"sheets\":[{{\"name\":\"S1\",\"cells\":[]}}]}}"),
        "{\"sourceFormat\":\"xlsx\",\"targetFormat\":\"xlsx\",\"properties\":\"bad\",\"sheets\":[{\"name\":\"S1\",\"cells\":[]}]}".to_string(),
        format!("{{\"sourceFormat\":\"pptx\",\"targetFormat\":\"pptx\",\"properties\":{{\"keywords\":\"{huge}\"}},\"slides\":[{{\"title\":\"S\",\"bullets\":[],\"notes\":\"\"}}]}}"),
        "{\"sourceFormat\":\"pptx\",\"targetFormat\":\"pptx\",\"properties\":{\"title\":123},\"slides\":[{\"title\":\"S\",\"bullets\":[],\"notes\":\"\"}]}".to_string(),
    ] {
        assert!(
            EasyOfficeIpcRouter::dispatch("convert_document_format", &req).is_err(),
            "expected error for hostile payload"
        );
    }
}
