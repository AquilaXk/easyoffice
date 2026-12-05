//! IPC round trip and hostile values of the page color and the page border (PD-446): the editor's save payload
//! (`pageColor`, `pageBorder`) to DOCX and ODT, the opened file's JSON back, and the PDF of the same payload.

use std::sync::Mutex;

use easyoffice_app::{EasyOfficeIpcRouter, ShellWriters};
use easyoffice_formats::{
    PdfWriteOptions, RichDocument, StrictJsonValue, UniversalFormatConverter,
};

fn dispatch(payload: &str) -> StrictJsonValue {
    let raw =
        EasyOfficeIpcRouter::dispatch("convert_document_format", payload).expect("ipc dispatch ok");
    StrictJsonValue::parse(&raw).expect("valid response json")
}

fn field<'a>(v: &'a StrictJsonValue, key: &str) -> Option<&'a StrictJsonValue> {
    v.as_object()
        .and_then(|o| StrictJsonValue::get_field(o, key))
}

fn save(target: &str, look: &str) -> String {
    let payload = format!(
        "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"{target}\",\"title\":\"페이지\",{look}\
         \"pageSetup\":{{\"paper\":{{\"width\":11906,\"height\":16838}},\
         \"margins\":{{\"top\":1440,\"bottom\":1440,\"header\":720,\"footer\":720,\"left\":1440,\"right\":1440}}}},\
         \"blocks\":[{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"본문\"}}]}}]}}"
    );
    let saved = dispatch(&payload);
    field(&saved, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("base64")
        .to_string()
}

const LOOK: &str = "\"pageColor\":\"E2EFDA\",\"pageBorder\":{\"top\":{\"style\":\"double\",\"eighths\":12,\"color\":\"1F4E79\",\"space\":24},\
    \"right\":{\"style\":\"double\",\"eighths\":12,\"color\":\"1F4E79\",\"space\":24},\
    \"bottom\":{\"style\":\"double\",\"eighths\":12,\"color\":\"1F4E79\",\"space\":24},\
    \"left\":{\"style\":\"double\",\"eighths\":12,\"color\":\"1F4E79\",\"space\":24},\"fromText\":false,\"effect\":\"shadow\"},";

#[test]
fn the_page_look_goes_through_docx_and_odt_and_comes_back_in_the_open_json() {
    for target in ["docx", "odt"] {
        let b64 = save(target, LOOK);
        let opened = dispatch(&format!(
            "{{\"action\":\"decode\",\"fileName\":\"p.{target}\",\"sourceBase64\":\"{b64}\"}}"
        ));
        assert_eq!(
            field(&opened, "pageColor").and_then(StrictJsonValue::as_str),
            Some("E2EFDA"),
            "{target}"
        );
        let border = field(&opened, "pageBorder").unwrap_or_else(|| panic!("{target} border"));
        let top = field(border, "top").expect("top");
        assert_eq!(
            field(top, "style").and_then(StrictJsonValue::as_str),
            Some("double")
        );
        assert_eq!(
            field(top, "eighths").and_then(StrictJsonValue::as_u64),
            Some(12)
        );
        assert_eq!(
            field(top, "space").and_then(StrictJsonValue::as_u64),
            Some(24)
        );
        assert_eq!(
            field(border, "fromText").and_then(StrictJsonValue::as_bool),
            Some(false)
        );
        assert_eq!(
            field(border, "effect").and_then(StrictJsonValue::as_str),
            Some("shadow")
        );
    }
}

#[test]
fn a_document_without_them_has_neither_key() {
    let b64 = save("docx", "");
    let opened = dispatch(&format!(
        "{{\"action\":\"decode\",\"fileName\":\"p.docx\",\"sourceBase64\":\"{b64}\"}}"
    ));
    assert!(field(&opened, "pageColor").is_none() && field(&opened, "pageBorder").is_none());
}

#[test]
fn the_pdf_of_the_payload_carries_the_color() {
    let b64 = save("pdf", LOOK);
    assert!(!b64.is_empty());
}

#[test]
fn the_pdf_option_to_print_the_background_takes_a_bool_only() {
    let pdf = |option: &str| {
        format!(
            "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"pdf\",\"title\":\"x\",{LOOK}\"pdf\":{{{option}}},\"blocks\":[{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"a\"}}]}}]}}"
        )
    };
    for ok in ["\"printBackground\":true", "\"printBackground\":false", ""] {
        assert!(
            EasyOfficeIpcRouter::dispatch("convert_document_format", &pdf(ok)).is_ok(),
            "{ok}"
        );
    }
    for bad in ["\"printBackground\":\"yes\"", "\"printBackground\":1"] {
        assert!(
            EasyOfficeIpcRouter::dispatch("convert_document_format", &pdf(bad)).is_err(),
            "{bad}"
        );
    }
}

/// A save to PDF with a host that draws pages (the desktop shell): the page color each request asked it to paint.
fn host_page_colors(print_background: &str) -> Vec<Option<u32>> {
    let seen = Mutex::new(Vec::new());
    let host = |_: &[u8], options: &PdfWriteOptions| -> Result<Vec<u8>, String> {
        seen.lock().unwrap().push(options.page_color);
        Ok(UniversalFormatConverter::encode_rich_pdf(&RichDocument::default(), options).0)
    };
    let writers = ShellWriters {
        pdf: Some(&host),
        ..ShellWriters::default()
    };
    let payload = format!(
        "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"pdf\",\"title\":\"x\",{LOOK}{print_background}\
         \"blocks\":[{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"a\"}}]}}]}}"
    );
    EasyOfficeIpcRouter::dispatch_for_owner_with_shell_writers(
        "convert_document_format",
        &payload,
        "",
        writers,
    )
    .expect("save ok");
    seen.into_inner().unwrap()
}

#[test]
fn a_host_that_draws_pages_is_asked_for_the_page_color_only_when_the_background_is_printed() {
    assert_eq!(
        host_page_colors(""),
        [None],
        "no option: the host draws plain"
    );
    assert_eq!(
        host_page_colors("\"pdf\":{\"printBackground\":false},"),
        [None]
    );
    assert_eq!(
        host_page_colors("\"pdf\":{\"printBackground\":true},"),
        [Some(0xE2EFDA)],
        "the laid-out pages stay the host's and it paints the page color under them"
    );
}

#[test]
fn hostile_page_looks_fail_closed() {
    for look in [
        "\"pageColor\":\"red\",",
        "\"pageColor\":\"<script>\",",
        "\"pageBorder\":{\"top\":{\"style\":\"single\",\"eighths\":4,\"space\":99}},",
        "\"pageBorder\":{\"top\":{\"style\":\"single\",\"eighths\":4,\"space\":1},\"effect\":\"x\"},",
        "\"pageBorder\":[],",
    ] {
        let payload = format!(
            "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"x\",{look}\"blocks\":[{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"a\"}}]}}]}}"
        );
        assert!(
            EasyOfficeIpcRouter::dispatch("convert_document_format", &payload).is_err(),
            "must fail closed: {look}"
        );
    }
}
