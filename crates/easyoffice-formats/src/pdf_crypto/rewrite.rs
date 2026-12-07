//! Bounded PDF object serializer and string/stream cryptographer (`PD-425`, `PD-472`).
//!
//! Converts between parsed [`PdfObjValue`] graphs and canonical PDF bytes while applying AES-256-CBC
//! encryption/decryption to indirect object strings and streams with strict depth and byte budgets.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::super::pdf_object_graph::{
    dict_get, dict_name_eq, resolve_value, PdfIndirectObject, PdfObjValue, MAX_PDF_NESTING_DEPTH,
    MAX_PDF_STRING_BYTES,
};
use super::algo::{aes256_cbc_decrypt_pdf, aes256_cbc_encrypt_pdf};
use crate::{EasyOfficeError, FormatDetector};

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
/// Maximum total output bytes emitted by PDF encryption/decryption (fail-closed against expansion).
pub(super) const MAX_PDF_CRYPTO_OUTPUT_BYTES: usize = FormatDetector::MAX_PAYLOAD_BYTES;

#[derive(Clone, Copy)]
pub(super) enum CryptDir {
    Encrypt,
    Decrypt,
}

/// Decodes raw bytes inside a PDF literal string `(...)` per ISO 32000-2 §7.3.4.2.
pub(super) fn decode_pdf_paren_bytes(raw: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    if raw.len() > MAX_PDF_STRING_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 문자열 길이가 허용 상한을 초과했습니다.".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        match raw[i] {
            b'\\' => {
                i += 1;
                if i >= raw.len() {
                    break;
                }
                match raw[i] {
                    b'n' => {
                        out.push(b'\n');
                        i += 1;
                    }
                    b'r' => {
                        out.push(b'\r');
                        i += 1;
                    }
                    b't' => {
                        out.push(b'\t');
                        i += 1;
                    }
                    b'b' => {
                        out.push(0x08);
                        i += 1;
                    }
                    b'f' => {
                        out.push(0x0C);
                        i += 1;
                    }
                    b'(' | b')' | b'\\' => {
                        out.push(raw[i]);
                        i += 1;
                    }
                    b'\r' => {
                        i += 1;
                        if i < raw.len() && raw[i] == b'\n' {
                            i += 1;
                        }
                    }
                    b'\n' => {
                        i += 1;
                    }
                    b'0'..=b'7' => {
                        let mut val = u32::from(raw[i] - b'0');
                        i += 1;
                        for _ in 0..2 {
                            if i < raw.len() && (b'0'..=b'7').contains(&raw[i]) {
                                val = (val << 3) | u32::from(raw[i] - b'0');
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        out.push((val & 0xFF) as u8);
                    }
                    other => {
                        out.push(other);
                        i += 1;
                    }
                }
            }
            b'\r' => {
                out.push(b'\n');
                i += 1;
                if i < raw.len() && raw[i] == b'\n' {
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    Ok(out)
}

/// Decodes raw ASCII hex digits inside `<...>` per ISO 32000-2 §7.3.4.3.
pub(super) fn decode_pdf_hex_bytes(raw: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    if raw.len() > MAX_PDF_STRING_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 16진 문자열 길이가 허용 상한을 초과했습니다.".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(raw.len().div_ceil(2));
    let mut hi: Option<u8> = None;
    for &b in raw {
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            0x00 | 0x09 | 0x0A | 0x0C | 0x0D | 0x20 => continue,
            _ => {
                return Err(EasyOfficeError::CorruptedContainer(
                    "PDF 16진 문자열에 허용되지 않는 문자가 포함되어 있습니다.".to_string(),
                ));
            }
        };
        if let Some(h) = hi.take() {
            out.push((h << 4) | nibble);
        } else {
            hi = Some(nibble);
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    Ok(out)
}

pub(super) fn extract_pdf_string_bytes(
    val: &PdfObjValue,
) -> Result<Option<Vec<u8>>, EasyOfficeError> {
    match val {
        PdfObjValue::ParenStr(raw) => decode_pdf_paren_bytes(raw).map(Some),
        PdfObjValue::HexStr(raw) => decode_pdf_hex_bytes(raw).map(Some),
        _ => Ok(None),
    }
}

pub(super) fn encode_pdf_hex_ascii(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_UPPER[usize::from(b >> 4)]);
        out.push(HEX_UPPER[usize::from(b & 0x0F)]);
    }
    out
}

/// Checks if a stream dictionary has `/Crypt` as its leading `/Filter` (resolving indirect refs).
pub(super) fn has_leading_crypt_filter(
    entries: &[(String, PdfObjValue)],
    objects: &HashMap<(u32, u16), PdfIndirectObject>,
) -> bool {
    match dict_get(entries, "/Filter").and_then(|v| resolve_value(v, objects)) {
        Some(PdfObjValue::Name(n)) => n == "/Crypt",
        Some(PdfObjValue::Array(arr)) => arr
            .first()
            .and_then(|v| resolve_value(v, objects))
            .is_some_and(|v| matches!(v, PdfObjValue::Name(n) if n == "/Crypt")),
        _ => false,
    }
}

/// Checks if a stream dictionary declares `/Filter /Crypt` with `/DecodeParms << /Name /Identity >>`.
pub(super) fn is_crypt_identity_stream(
    entries: &[(String, PdfObjValue)],
    objects: &HashMap<(u32, u16), PdfIndirectObject>,
) -> bool {
    if !has_leading_crypt_filter(entries, objects) {
        return false;
    }
    let parms = match dict_get(entries, "/DecodeParms").and_then(|v| resolve_value(v, objects)) {
        Some(PdfObjValue::Dict(d)) => Some(d.as_slice()),
        Some(PdfObjValue::Array(arr)) => arr
            .first()
            .and_then(|v| resolve_value(v, objects))
            .and_then(|v| match v {
                PdfObjValue::Dict(d) => Some(d.as_slice()),
                _ => None,
            }),
        _ => None,
    };
    match parms {
        None => true, // Default /Name for /Crypt filter is /Identity per ISO 32000-2 Table 14.
        Some(d) => dict_name_eq(d, "/Name", "/Identity") || dict_get(d, "/Name").is_none(),
    }
}

/// Recursively encrypts or decrypts all PDF string literals inside `val`.
pub(super) fn transform_pdf_value(
    val: &PdfObjValue,
    key: &[u8],
    dir: CryptDir,
    depth: usize,
) -> Result<PdfObjValue, EasyOfficeError> {
    if depth > MAX_PDF_NESTING_DEPTH {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF 객체 중첩 깊이가 상한을 초과했습니다.".to_string(),
        ));
    }
    match val {
        PdfObjValue::ParenStr(raw) => {
            let bytes = decode_pdf_paren_bytes(raw)?;
            let next = match dir {
                CryptDir::Encrypt => aes256_cbc_encrypt_pdf(key, &bytes)?,
                CryptDir::Decrypt => aes256_cbc_decrypt_pdf(key, &bytes)?,
            };
            Ok(PdfObjValue::HexStr(encode_pdf_hex_ascii(&next)))
        }
        PdfObjValue::HexStr(raw) => {
            let bytes = decode_pdf_hex_bytes(raw)?;
            let next = match dir {
                CryptDir::Encrypt => aes256_cbc_encrypt_pdf(key, &bytes)?,
                CryptDir::Decrypt => aes256_cbc_decrypt_pdf(key, &bytes)?,
            };
            Ok(PdfObjValue::HexStr(encode_pdf_hex_ascii(&next)))
        }
        PdfObjValue::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(transform_pdf_value(item, key, dir, depth + 1)?);
            }
            Ok(PdfObjValue::Array(out))
        }
        PdfObjValue::Dict(entries) => {
            let mut out = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                out.push((k.clone(), transform_pdf_value(v, key, dir, depth + 1)?));
            }
            Ok(PdfObjValue::Dict(out))
        }
        other => Ok(other.clone()),
    }
}

fn write_pdf_name(out: &mut Vec<u8>, name: &str) {
    let body = name.strip_prefix('/').unwrap_or(name);
    out.push(b'/');
    for &b in body.as_bytes() {
        let needs_escape = b <= 0x20
            || b >= 0x7F
            || matches!(
                b,
                b'#' | b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
            );
        if needs_escape {
            out.push(b'#');
            out.push(HEX_UPPER[usize::from(b >> 4)]);
            out.push(HEX_UPPER[usize::from(b & 0x0F)]);
        } else {
            out.push(b);
        }
    }
}

fn format_pdf_real(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let s = format!("{v:.6}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn write_pdf_value(
    out: &mut Vec<u8>,
    val: &PdfObjValue,
    depth: usize,
) -> Result<(), EasyOfficeError> {
    if depth > MAX_PDF_NESTING_DEPTH {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF 직렬화 객체 중첩 깊이가 상한을 초과했습니다.".to_string(),
        ));
    }
    if out.len() > MAX_PDF_CRYPTO_OUTPUT_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 직렬화 출력 크기가 허용 상한을 초과했습니다.".to_string(),
        ));
    }
    match val {
        PdfObjValue::Null => out.extend_from_slice(b"null"),
        PdfObjValue::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        PdfObjValue::Int(n) => {
            let mut tmp = String::new();
            let _ = write!(tmp, "{n}");
            out.extend_from_slice(tmp.as_bytes());
        }
        PdfObjValue::Real(f) => {
            out.extend_from_slice(format_pdf_real(*f).as_bytes());
        }
        PdfObjValue::Name(name) => write_pdf_name(out, name),
        PdfObjValue::ParenStr(raw) => {
            let bytes = decode_pdf_paren_bytes(raw)?;
            out.push(b'<');
            out.extend_from_slice(&encode_pdf_hex_ascii(&bytes));
            out.push(b'>');
        }
        PdfObjValue::HexStr(raw) => {
            out.push(b'<');
            out.extend_from_slice(raw);
            out.push(b'>');
        }
        PdfObjValue::Array(items) => {
            out.push(b'[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(b' ');
                }
                write_pdf_value(out, item, depth + 1)?;
            }
            out.push(b']');
        }
        PdfObjValue::Dict(entries) => {
            out.extend_from_slice(b"<<");
            for (idx, (k, v)) in entries.iter().enumerate() {
                if idx > 0 {
                    out.push(b' ');
                }
                write_pdf_name(out, k);
                out.push(b' ');
                write_pdf_value(out, v, depth + 1)?;
            }
            out.extend_from_slice(b">>");
        }
        PdfObjValue::Ref(on, gn) => {
            let mut tmp = String::new();
            let _ = write!(tmp, "{on} {gn} R");
            out.extend_from_slice(tmp.as_bytes());
        }
    }
    Ok(())
}

pub(super) struct RewrittenObject {
    pub(super) obj_num: u32,
    pub(super) gen_num: u16,
    pub(super) order_seq: usize,
    pub(super) val: PdfObjValue,
    pub(super) stream: Option<Vec<u8>>,
}

/// Replaces or inserts direct `/Length <stream_len>` on a stream dictionary.
pub(super) fn set_dict_length(
    val: &mut PdfObjValue,
    stream_len: usize,
) -> Result<(), EasyOfficeError> {
    let PdfObjValue::Dict(entries) = val else {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF 스트림 객체가 딕셔너리가 아닙니다.".to_string(),
        ));
    };
    entries.retain(|(k, _)| k != "/Length");
    entries.push((
        "/Length".to_string(),
        PdfObjValue::Int(i64::try_from(stream_len).map_err(|_| {
            EasyOfficeError::ResourceBudgetExceeded(
                "PDF 스트림 길이가 범위를 초과했습니다.".to_string(),
            )
        })?),
    ));
    Ok(())
}

/// Emits a complete PDF document with classic sparse `xref` subsections, `trailer`, `startxref`, and `%%EOF`.
pub(super) fn emit_pdf_document(
    header: &[u8],
    objects: Vec<RewrittenObject>,
    mut trailer_entries: Vec<(String, PdfObjValue)>,
) -> Result<Vec<u8>, EasyOfficeError> {
    // Classic xref permits each object number at most once; keep the latest revision per obj_num.
    let mut latest: HashMap<u32, RewrittenObject> = HashMap::with_capacity(objects.len());
    for obj in objects {
        if obj.obj_num == 0 {
            continue;
        }
        match latest.get(&obj.obj_num) {
            Some(prev) if (prev.order_seq, prev.gen_num) > (obj.order_seq, obj.gen_num) => {}
            _ => {
                latest.insert(obj.obj_num, obj);
            }
        }
    }
    let mut objects: Vec<RewrittenObject> = latest.into_values().collect();
    objects.sort_by_key(|o| o.obj_num);
    let mut out = Vec::with_capacity(header.len() + 1024);
    out.extend_from_slice(header);

    let mut offsets: Vec<(u32, u16, usize)> = Vec::with_capacity(objects.len());
    let mut max_obj_num = 0u32;
    for obj in &objects {
        if obj.obj_num > max_obj_num {
            max_obj_num = obj.obj_num;
        }
        let off = out.len();
        offsets.push((obj.obj_num, obj.gen_num, off));
        let mut hdr = String::new();
        let _ = writeln!(hdr, "{} {} obj", obj.obj_num, obj.gen_num);
        out.extend_from_slice(hdr.as_bytes());
        write_pdf_value(&mut out, &obj.val, 0)?;
        if let Some(stream) = &obj.stream {
            out.extend_from_slice(b"\nstream\n");
            if out.len().saturating_add(stream.len()) > MAX_PDF_CRYPTO_OUTPUT_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "PDF 출력 크기가 허용 상한을 초과했습니다.".to_string(),
                ));
            }
            out.extend_from_slice(stream);
            out.extend_from_slice(b"\nendstream");
        }
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = out.len();
    out.extend_from_slice(b"xref\n0 1\n0000000000 65535 f \n");
    let mut idx = 0usize;
    while idx < offsets.len() {
        let start_num = offsets[idx].0;
        let mut end = idx + 1;
        while end < offsets.len() && offsets[end].0 == offsets[end - 1].0.saturating_add(1) {
            end += 1;
        }
        let count = end - idx;
        let mut sub = String::new();
        let _ = writeln!(sub, "{start_num} {count}");
        out.extend_from_slice(sub.as_bytes());
        for &(_, gen_num, off) in &offsets[idx..end] {
            let mut line = String::new();
            let _ = writeln!(line, "{off:010} {gen_num:05} n ");
            out.extend_from_slice(line.as_bytes());
        }
        idx = end;
    }

    let size = i64::from(max_obj_num) + 1;
    trailer_entries.retain(|(k, _)| !matches!(k.as_str(), "/Size" | "/Prev" | "/XRefStm"));
    trailer_entries.insert(0, ("/Size".to_string(), PdfObjValue::Int(size)));
    out.extend_from_slice(b"trailer\n");
    write_pdf_value(&mut out, &PdfObjValue::Dict(trailer_entries), 0)?;
    let mut tail = String::new();
    let _ = write!(tail, "\nstartxref\n{xref_offset}\n%%EOF\n");
    out.extend_from_slice(tail.as_bytes());
    if out.len() > MAX_PDF_CRYPTO_OUTPUT_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 출력 크기가 허용 상한을 초과했습니다.".to_string(),
        ));
    }
    Ok(out)
}
