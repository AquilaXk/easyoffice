use crate::EasyOfficeIpcRouter;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

const FFI_VERSION_CSTR: &[u8] = b"easyoffice-rust-ffi-1.0.0\0";

/// Returns a static NUL-terminated version string for the C-ABI bridge.
#[no_mangle]
pub extern "C" fn easyoffice_ffi_version() -> *const c_char {
    FFI_VERSION_CSTR.as_ptr() as *const c_char
}

/// Longest command name the bridge reads; the commands are a few dozen bytes.
const MAX_COMMAND_BYTES: usize = 1024;
const MAX_PAYLOAD_BYTES: usize = crate::http_server::MAX_IPC_HTTP_BODY_BYTES;
const PANIC_JSON: &str =
    "{\"ok\":false,\"error\":\"internal panic caught at FFI boundary (Fail-Closed)\"}";

/// Dispatches an IPC command over the C-ABI boundary, returning a heap-allocated NUL-terminated JSON string.
/// A string longer than its limit is refused without being read to its end (the payload limit is the
/// one `dispatch` applies, 16 MiB). The result is null only when even the fixed error answer could not
/// be made.
///
/// # Safety
/// `command_ptr` and `payload_ptr` must be either null (handled Fail-Closed) or valid pointers to NUL-terminated C strings.
/// The returned pointer must be freed via `easyoffice_ffi_free_string`.
#[no_mangle]
pub unsafe extern "C" fn easyoffice_ffi_dispatch_json(
    command_ptr: *const c_char,
    payload_ptr: *const c_char,
) -> *mut c_char {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees `command_ptr` and `payload_ptr` are null or valid NUL-terminated C strings.
        into_raw_c_string(unsafe { &respond(command_ptr, payload_ptr) })
    }));
    outcome.unwrap_or_else(|_| {
        std::panic::catch_unwind(|| into_raw_c_string(PANIC_JSON)).unwrap_or(std::ptr::null_mut())
    })
}

/// The answer JSON for one call.
///
/// # Safety
/// The pointers are those of [`easyoffice_ffi_dispatch_json`].
unsafe fn respond(command_ptr: *const c_char, payload_ptr: *const c_char) -> String {
    const FAIL_CLOSED: &str = "(Fail-Closed)";
    let error = |what: &str| format!("{{\"ok\":false,\"error\":\"{what} {FAIL_CLOSED}\"}}");
    if command_ptr.is_null() {
        return error("null command pointer");
    }
    // SAFETY: Checked non-null above; caller guarantees a valid NUL-terminated C string.
    let Some(command) = (unsafe { bounded_c_str(command_ptr, MAX_COMMAND_BYTES) }) else {
        return error("command is too long");
    };
    let Ok(command) = std::str::from_utf8(command) else {
        return error("invalid UTF-8 in command_ptr");
    };
    let payload = if payload_ptr.is_null() {
        &[][..]
    } else {
        // SAFETY: Checked non-null above; caller guarantees a valid NUL-terminated C string.
        match unsafe { bounded_c_str(payload_ptr, MAX_PAYLOAD_BYTES) } {
            Some(bytes) => bytes,
            None => return error("payload exceeds the IPC limit"),
        }
    };
    let Ok(payload) = std::str::from_utf8(payload) else {
        return error("invalid UTF-8 in payload_ptr");
    };
    match EasyOfficeIpcRouter::dispatch(command, payload) {
        Ok(json) => json,
        Err(err) => {
            let escaped = EasyOfficeIpcRouter::escape_json_str(&err.to_string());
            format!("{{\"ok\":false,\"error\":\"{escaped}\"}}")
        }
    }
}

unsafe extern "C" {
    fn strnlen(s: *const c_char, maxlen: usize) -> usize;
}

/// The bytes of the NUL-terminated string at `ptr`, or `None` when it is longer than `limit`. The
/// scan stops at the terminator or after `limit + 1` bytes, so it never reads past what a valid
/// string holds and never walks a string that is already over the limit to its end.
///
/// # Safety
/// `ptr` points to a NUL-terminated string.
unsafe fn bounded_c_str<'a>(ptr: *const c_char, limit: usize) -> Option<&'a [u8]> {
    let max_len = limit.saturating_add(1);
    let len = unsafe { strnlen(ptr, max_len) };
    if len <= limit {
        Some(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) })
    } else {
        None
    }
}

/// Frees a C string previously allocated by `easyoffice_ffi_dispatch_json`.
///
/// # Safety
/// `ptr` must be either null or a pointer returned by `easyoffice_ffi_dispatch_json` that has not yet been freed.
#[no_mangle]
pub unsafe extern "C" fn easyoffice_ffi_free_string(ptr: *mut c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !ptr.is_null() {
            // SAFETY: Caller passes a pointer previously allocated by `easyoffice_ffi_dispatch_json` at most once.
            let _ = unsafe { CString::from_raw(ptr) };
        }
    }));
}

fn into_raw_c_string(text: &str) -> *mut c_char {
    if let Ok(c) = CString::new(text) {
        return c.into_raw();
    }
    let sanitized = text.replace('\0', " ");
    CString::new(sanitized)
        .unwrap_or_else(|_| CString::new("{\"ok\":false}").unwrap())
        .into_raw()
}

/// Safe helper exercising the C-ABI entrypoints (`easyoffice_ffi_dispatch_json` + `easyoffice_ffi_free_string`).
pub fn invoke_c_abi_roundtrip(command: &str, payload: &str) -> String {
    let c_cmd = CString::new(command).unwrap_or_default();
    let c_payload = CString::new(payload).unwrap_or_default();
    unsafe {
        let raw_out = easyoffice_ffi_dispatch_json(c_cmd.as_ptr(), c_payload.as_ptr());
        if raw_out.is_null() {
            return "{\"ok\":false}".to_string();
        }
        let result = CStr::from_ptr(raw_out).to_string_lossy().into_owned();
        easyoffice_ffi_free_string(raw_out);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_c_abi_ffi_version_dispatch_and_null_guards() {
        unsafe {
            let ver_ptr = easyoffice_ffi_version();
            assert!(!ver_ptr.is_null());
            let ver = CStr::from_ptr(ver_ptr).to_str().unwrap();
            assert_eq!(ver, "easyoffice-rust-ffi-1.0.0");

            let null_res_ptr = easyoffice_ffi_dispatch_json(std::ptr::null(), std::ptr::null());
            assert!(!null_res_ptr.is_null());
            let null_json = CStr::from_ptr(null_res_ptr).to_string_lossy().into_owned();
            easyoffice_ffi_free_string(null_res_ptr);
            assert!(null_json.contains("null command pointer"));

            easyoffice_ffi_free_string(std::ptr::null_mut());
        }

        let bootstrap_json = invoke_c_abi_roundtrip("get_workspace_bootstrap", "");
        assert!(bootstrap_json.contains("shortcutModifier"));
    }

    #[test]
    fn a_string_over_its_limit_is_refused_without_being_read_to_its_end() {
        let at_limit = |len: usize, nul_at: usize| {
            let mut buf = vec![b'a'; len];
            buf[nul_at] = 0;
            buf
        };
        // The terminator at the limit is the longest string that passes; one byte later is over.
        let ok = at_limit(10, 5);
        assert_eq!(
            unsafe { bounded_c_str(ok.as_ptr().cast(), 5) },
            Some(&b"aaaaa"[..])
        );
        let over = at_limit(10, 6);
        assert_eq!(unsafe { bounded_c_str(over.as_ptr().cast(), 5) }, None);
        // Nothing past `limit + 1` bytes is touched: this buffer has no terminator after them.
        let unterminated = [b'a'; 6];
        assert_eq!(
            unsafe { bounded_c_str(unterminated.as_ptr().cast(), 5) },
            None
        );

        let command = CString::new("x".repeat(MAX_COMMAND_BYTES + 1)).unwrap();
        let answer = invoke_c_abi_roundtrip(command.to_str().unwrap(), "");
        assert!(answer.contains("command is too long"), "{answer}");
        let payload = "a".repeat(MAX_PAYLOAD_BYTES + 1);
        let answer = invoke_c_abi_roundtrip("scrub_pii", &payload);
        assert!(answer.contains("payload exceeds the IPC limit"), "{answer}");
        let within = "a".repeat(1024);
        assert!(invoke_c_abi_roundtrip("scrub_pii", &within).contains("\"scrubbedText\""));
    }

    #[test]
    fn test_ipc_router_commands_and_self_test() {
        use crate::{run_self_test, EasyOfficeError, EasyOfficeIpcRouter};

        let bootstrap = EasyOfficeIpcRouter::dispatch("get_workspace_bootstrap", "").unwrap();
        assert!(bootstrap.contains("shortcutModifier"));
        assert!(
            !bootstrap.contains("ribbonCategories"),
            "the ribbon UI is gone"
        );

        let detect_res =
            EasyOfficeIpcRouter::dispatch("detect_format", "docx|HEX:504B03041400").unwrap();
        assert!(detect_res.contains("\"format\":\"docx\""));

        let sheet_res = EasyOfficeIpcRouter::dispatch(
            "evaluate_sheet",
            r#"{"sheet":"Sheet1","expr":"A3","cells":[{"cell":"A1","value":150},{"cell":"A2","value":250},{"cell":"A3","value":"=SUM(A1:A2)"}]}"#,
        )
        .unwrap();
        assert!(sheet_res.contains("\"value\":\"400\""));

        let wb_res = EasyOfficeIpcRouter::dispatch(
            "evaluate_workbook_formula",
            r#"{"sheet":"Sheet1","expr":"=Sheet2!A1+50","cells":[]}"#,
        )
        .unwrap();
        assert!(wb_res.contains("\"value\":\"#REF!\""));

        let wb_dyn_res = EasyOfficeIpcRouter::dispatch(
            "evaluate_workbook_formula",
            r#"{"sheet":"Sheet1","expr":"=Sheet1!A1+Sheet2!A1","cells":[{"sheet":"Sheet2","cell":"A1","value":300},{"sheet":"Sheet1","cell":"A1","value":700}]}"#,
        )
        .unwrap();
        assert!(wb_dyn_res.contains("\"value\":\"1000\""));

        let bench_res = EasyOfficeIpcRouter::dispatch("run_engine_benchmark", "3").unwrap();
        assert!(bench_res.contains("\"allEquivalent\":true"));
        assert!(bench_res.contains("crc32_slicing_by_8"));

        let conv_res = EasyOfficeIpcRouter::dispatch(
            "convert_document_format",
            "docx->hwpx|연간계획서|1. 추진 배경\n2. 실행 계획",
        )
        .unwrap();
        assert!(conv_res.contains("\"targetFormat\":\"hwpx\""));
        assert!(conv_res.contains("\"status\":\"OK\""));

        let cat_res =
            EasyOfficeIpcRouter::dispatch("get_ribbon_category_commands", "HWP|module").unwrap();
        assert!(cat_res.contains("hwp-mod-manuscript"));

        let layout_res = EasyOfficeIpcRouter::dispatch("compute_layout", "landscape").unwrap();
        assert!(layout_res.contains("\"widthPt\":842.0"));

        let sec_res = EasyOfficeIpcRouter::dispatch(
            "audit_security",
            r#"{"entries":[{"name":"word/document.xml","compressed":512,"uncompressed":2048,"encrypted":false}],"xml":"<doc>safe</doc>"}"#,
        )
        .unwrap();
        assert!(sec_res.contains("\"status\":\"SAFE\""));
        assert!(sec_res.contains("\"checkedEntries\":1"));

        let rib_res = EasyOfficeIpcRouter::dispatch(
            "execute_ribbon_command",
            r#"{"commandId":"doc-mod-toc","sessionId":"ffi-router-test"}"#,
        )
        .unwrap();
        assert!(rib_res.contains("\"catalogCount\":140"));
        assert!(rib_res.contains("표·개체 도구"));

        let style_res = EasyOfficeIpcRouter::dispatch("switch_ribbon_style", "hangul").unwrap();
        assert!(style_res.contains("쪽·원고지"));

        let smart_res = EasyOfficeIpcRouter::dispatch(
            "run_smart_assistant",
            "첫 문장입니다. TODO: 보안 결재를 완료합니다.",
        )
        .unwrap();
        assert!(smart_res.contains("\"actionItemCount\":1"));

        let pii_res = EasyOfficeIpcRouter::dispatch(
            "scrub_pii",
            "주민번호 880101-1234567 전화 010-9876-5432",
        )
        .unwrap();
        assert!(pii_res.contains("******-*******"));
        assert!(pii_res.contains("010-****-****"));
        assert!(pii_res.contains("\"spans\":["));

        assert!(matches!(
            EasyOfficeIpcRouter::dispatch(
                "audit_security",
                r#"{"entries":[{"name":"../../etc/passwd","compressed":100,"uncompressed":200,"encrypted":false}],"xml":"<doc>safe</doc>"}"#
            ),
            Err(EasyOfficeError::SecurityViolation(_))
        ));
        assert!(matches!(
            EasyOfficeIpcRouter::dispatch(
                "audit_security",
                r#"{"entries":[{"name":"word/document.xml","compressed":10,"uncompressed":50000,"encrypted":false}],"xml":"<doc>safe</doc>"}"#
            ),
            Err(EasyOfficeError::DecompressionBombDetected { .. })
        ));

        let summary = run_self_test().unwrap();
        assert!(summary.contains("PASSED"));
        assert!(summary.contains("ipc_commands=15"));
    }

    #[test]
    fn test_f6_and_f13_error_json_escaping_and_webui_no_silent_fallback() {
        let err_json = invoke_c_abi_roundtrip("unknown_cmd_\n\r\t\x07", "");
        assert!(
            !err_json.contains('\n')
                && !err_json.contains('\r')
                && !err_json.contains('\t')
                && !err_json.contains('\x07'),
            "FFI error JSON must escape control chars: {err_json:?}"
        );
        assert!(
            err_json.contains("\\n")
                && err_json.contains("\\r")
                && err_json.contains("\\t")
                && err_json.contains("\\u0007")
        );

        let transport_js = include_str!("../ui/ipc-transport.js");
        let http_start = transport_js.find("async function invokeHttp(").unwrap();
        let http_end = transport_js[http_start..]
            .find("async function viaTransport(")
            .unwrap()
            + http_start;
        let http_fn = &transport_js[http_start..http_end];
        assert!(
            http_fn.contains("if (!resp.ok)") && http_fn.contains("throw reportedError(msg)"),
            "the HTTP transport must throw on non-OK responses instead of falling back to MOCK_IPC_HANDLERS"
        );
    }
}
