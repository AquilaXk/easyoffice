//! ISO 32000-2:2020 Standard Security Handler (`V=5, R=6` AES-256-CBC) PDF encryption and
//! `V=5, R=5/6` PDF decryption (`PD-425`, `PD-472`).
//!
//! Security invariants (Fail-Closed):
//! - Caps payload size at [`FormatDetector::MAX_PAYLOAD_BYTES`], password length at 1,024 UTF-8 bytes,
//!   object count at [`MAX_PDF_INDIRECT_OBJECTS`], and nesting depth at [`MAX_PDF_NESTING_DEPTH`].
//! - Rejects legacy weak algorithms (RC4 `V=1..3`, `V=4`, `/CFM /V2`, `/CFM /AESV2`) and unknown
//!   security handlers fail-closed with [`EasyOfficeError::EncryptedDocumentUnsupported`].
//! - Compares password hashes and `/Perms` integrity checks in constant time (`subtle::ConstantTimeEq`)
//!   and zeroes file encryption keys on drop.

#[path = "pdf_crypto/algo.rs"]
mod algo;
#[path = "pdf_crypto/rewrite.rs"]
mod rewrite;

use std::collections::HashMap;

use algo::{
    aes256_cbc_decrypt_pdf, aes256_cbc_encrypt_pdf, build_r6_encrypt_material, derive_r56_file_key,
    R56DecryptParams, R6EncryptMaterial,
};
use rewrite::{
    emit_pdf_document, encode_pdf_hex_ascii, extract_pdf_string_bytes, is_crypt_identity_stream,
    set_dict_length, transform_pdf_value, CryptDir, RewrittenObject,
};

use super::pdf_object_graph::{
    dict_get, dict_name_eq, resolve_int, resolve_value, PdfIndirectObject, PdfObjValue,
    MAX_PDF_INDIRECT_OBJECTS,
};
use super::PdfTopLevelScan;
use crate::{ContainerFamily, DocumentFormat, EasyOfficeError, FormatDetector};

const PDF_HEADER_ENCRYPTED: &[u8] = b"%PDF-2.0\n%\xE2\xE3\xCF\xD3\n";
const PDF_HEADER_DECRYPTED: &[u8] = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n";

struct MergedTrailer<'a> {
    root: Option<&'a PdfObjValue>,
    info: Option<&'a PdfObjValue>,
    encrypt: Option<&'a PdfObjValue>,
    id: Option<&'a PdfObjValue>,
}

fn collect_latest_trailer<'a>(
    objects: &'a HashMap<(u32, u16), PdfIndirectObject>,
    trailers: &'a [Vec<(String, PdfObjValue)>],
) -> MergedTrailer<'a> {
    let mut out = MergedTrailer {
        root: None,
        info: None,
        encrypt: None,
        id: None,
    };
    let mut absorb = |entries: &'a [(String, PdfObjValue)]| {
        if out.root.is_none() {
            if let Some(v) = dict_get(entries, "/Root").filter(|v| !matches!(v, PdfObjValue::Null))
            {
                out.root = Some(v);
            }
        }
        if out.info.is_none() {
            if let Some(v) = dict_get(entries, "/Info").filter(|v| !matches!(v, PdfObjValue::Null))
            {
                out.info = Some(v);
            }
        }
        if out.encrypt.is_none() {
            if let Some(v) =
                dict_get(entries, "/Encrypt").filter(|v| !matches!(v, PdfObjValue::Null))
            {
                out.encrypt = Some(v);
            }
        }
        if out.id.is_none() {
            if let Some(v) = dict_get(entries, "/ID").filter(|v| !matches!(v, PdfObjValue::Null)) {
                out.id = Some(v);
            }
        }
    };
    for t in trailers.iter().rev() {
        absorb(t);
    }
    let mut xrefs: Vec<&PdfIndirectObject> = objects
        .values()
        .filter(|obj| matches!(&obj.val, PdfObjValue::Dict(d) if dict_name_eq(d, "/Type", "/XRef")))
        .collect();
    xrefs.sort_by_key(|o| std::cmp::Reverse(o.order_seq));
    for x in xrefs {
        if let PdfObjValue::Dict(d) = &x.val {
            absorb(d);
        }
    }
    out
}

fn validate_pdf_signature_and_size(bytes: &[u8]) -> Result<(), EasyOfficeError> {
    if bytes.len() > FormatDetector::MAX_PAYLOAD_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 파일 크기가 허용 상한을 초과했습니다.".to_string(),
        ));
    }
    let detected = FormatDetector::detect(bytes, Some("pdf"))?;
    if detected != DocumentFormat::Pdf {
        return Err(EasyOfficeError::SignatureMismatch {
            expected: ContainerFamily::PdfIso32000,
            detail: "유효한 PDF 시그니처가 아닙니다.".to_string(),
        });
    }
    Ok(())
}

/// Fast structural check: returns `true` if `bytes` is a PDF carrying a non-null `/Encrypt` entry.
pub fn is_pdf_encrypted(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&FormatDetector::PDF_MAGIC)
        || bytes.len() > FormatDetector::MAX_PAYLOAD_BYTES
    {
        return false;
    }
    let mut scan = PdfTopLevelScan::new(bytes);
    match scan.run() {
        Ok(()) => scan.has_encrypt,
        Err(EasyOfficeError::EncryptedDocumentUnsupported(DocumentFormat::Pdf)) => true,
        Err(_) => false,
    }
}

struct ParsedEncryptDict {
    revision: u8,
    p_value: i32,
    encrypt_metadata: bool,
    u_entry: Vec<u8>,
    ue_entry: Vec<u8>,
    o_entry: Vec<u8>,
    oe_entry: Vec<u8>,
    perms: Option<Vec<u8>>,
}

fn parse_encrypt_dict(
    enc_val: &PdfObjValue,
    objects: &HashMap<(u32, u16), PdfIndirectObject>,
) -> Result<ParsedEncryptDict, EasyOfficeError> {
    let Some(PdfObjValue::Dict(d)) = resolve_value(enc_val, objects) else {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /Encrypt 딕셔너리를 해석할 수 없습니다.".to_string(),
        ));
    };
    if !dict_name_eq(d, "/Filter", "/Standard") {
        return Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf,
        ));
    }
    let version = dict_get(d, "/V")
        .and_then(|v| resolve_int(v, objects))
        .ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(
                "PDF /Encrypt /V 항목이 누락되었습니다.".to_string(),
            )
        })?;
    let revision_i64 = dict_get(d, "/R")
        .and_then(|v| resolve_int(v, objects))
        .ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(
                "PDF /Encrypt /R 항목이 누락되었습니다.".to_string(),
            )
        })?;
    if version != 5 || !matches!(revision_i64, 5 | 6) {
        return Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf,
        ));
    }
    if let Some(len_bits) = dict_get(d, "/Length").and_then(|v| resolve_int(v, objects)) {
        if len_bits != 256 {
            return Err(EasyOfficeError::EncryptedDocumentUnsupported(
                DocumentFormat::Pdf,
            ));
        }
    }
    validate_v5_crypt_filters(d, objects)?;

    let p_i64 = dict_get(d, "/P")
        .and_then(|v| resolve_int(v, objects))
        .ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(
                "PDF /Encrypt /P 권한 항목이 누락되었습니다.".to_string(),
            )
        })?;
    let p_value = i32::try_from(p_i64).map_err(|_| {
        EasyOfficeError::CorruptedContainer(
            "PDF /Encrypt /P 값이 32비트 정수 범위를 벗어났습니다.".to_string(),
        )
    })?;
    let encrypt_metadata =
        match dict_get(d, "/EncryptMetadata").and_then(|v| resolve_value(v, objects)) {
            Some(PdfObjValue::Bool(b)) => *b,
            None => true,
            _ => {
                return Err(EasyOfficeError::CorruptedContainer(
                    "PDF /EncryptMetadata 값이 불리언이 아닙니다.".to_string(),
                ));
            }
        };

    let req_bytes = |key: &str| -> Result<Vec<u8>, EasyOfficeError> {
        let Some(v) = dict_get(d, key).and_then(|v| resolve_value(v, objects)) else {
            return Err(EasyOfficeError::CorruptedContainer(format!(
                "PDF /Encrypt {key} 항목이 누락되었습니다."
            )));
        };
        extract_pdf_string_bytes(v)?.ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(format!(
                "PDF /Encrypt {key} 항목이 문자열이 아닙니다."
            ))
        })
    };

    let u_entry = req_bytes("/U")?;
    let ue_entry = req_bytes("/UE")?;
    let o_entry = req_bytes("/O")?;
    let oe_entry = req_bytes("/OE")?;
    let perms = match dict_get(d, "/Perms").and_then(|v| resolve_value(v, objects)) {
        Some(v) => Some(extract_pdf_string_bytes(v)?.ok_or_else(|| {
            EasyOfficeError::CorruptedContainer("PDF /Perms 항목이 문자열이 아닙니다.".to_string())
        })?),
        None => None,
    };

    if u_entry.len() < 48 || o_entry.len() < 48 || ue_entry.len() != 32 || oe_entry.len() != 32 {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /Encrypt 키 항목 길이가 ISO 32000-2 V=5 규격과 일치하지 않습니다.".to_string(),
        ));
    }
    if revision_i64 == 6 && perms.as_ref().is_none_or(|p| p.len() != 16) {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF R=6 /Perms 항목이 누락되었거나 16바이트가 아닙니다.".to_string(),
        ));
    }

    Ok(ParsedEncryptDict {
        revision: revision_i64 as u8,
        p_value,
        encrypt_metadata,
        u_entry,
        ue_entry,
        o_entry,
        oe_entry,
        perms,
    })
}

fn validate_v5_crypt_filters(
    enc_dict: &[(String, PdfObjValue)],
    objects: &HashMap<(u32, u16), PdfIndirectObject>,
) -> Result<(), EasyOfficeError> {
    let stm_f = dict_get(enc_dict, "/StmF")
        .and_then(|v| resolve_value(v, objects))
        .and_then(|v| match v {
            PdfObjValue::Name(n) => Some(n.as_str()),
            _ => None,
        })
        .unwrap_or("/StdCF");
    let str_f = dict_get(enc_dict, "/StrF")
        .and_then(|v| resolve_value(v, objects))
        .and_then(|v| match v {
            PdfObjValue::Name(n) => Some(n.as_str()),
            _ => None,
        })
        .unwrap_or("/StdCF");
    if stm_f != str_f || stm_f == "/Identity" {
        return Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf,
        ));
    }
    let Some(PdfObjValue::Dict(cf)) =
        dict_get(enc_dict, "/CF").and_then(|v| resolve_value(v, objects))
    else {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF V=5 /CF 암호 필터 딕셔너리가 누락되었습니다.".to_string(),
        ));
    };
    let Some(PdfObjValue::Dict(std_cf)) =
        dict_get(cf, stm_f).and_then(|v| resolve_value(v, objects))
    else {
        return Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf,
        ));
    };
    if !dict_name_eq(std_cf, "/CFM", "/AESV3") {
        return Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf,
        ));
    }
    Ok(())
}

fn build_encrypt_dict_value(mat: &R6EncryptMaterial) -> PdfObjValue {
    let std_cf = PdfObjValue::Dict(vec![
        (
            "/AuthEvent".to_string(),
            PdfObjValue::Name("/DocOpen".to_string()),
        ),
        ("/CFM".to_string(), PdfObjValue::Name("/AESV3".to_string())),
        ("/Length".to_string(), PdfObjValue::Int(32)),
    ]);
    let cf = PdfObjValue::Dict(vec![("/StdCF".to_string(), std_cf)]);
    PdfObjValue::Dict(vec![
        (
            "/Filter".to_string(),
            PdfObjValue::Name("/Standard".to_string()),
        ),
        ("/V".to_string(), PdfObjValue::Int(5)),
        ("/R".to_string(), PdfObjValue::Int(6)),
        ("/Length".to_string(), PdfObjValue::Int(256)),
        ("/P".to_string(), PdfObjValue::Int(i64::from(mat.p_value))),
        ("/EncryptMetadata".to_string(), PdfObjValue::Bool(true)),
        ("/CF".to_string(), cf),
        ("/StmF".to_string(), PdfObjValue::Name("/StdCF".to_string())),
        ("/StrF".to_string(), PdfObjValue::Name("/StdCF".to_string())),
        (
            "/U".to_string(),
            PdfObjValue::HexStr(encode_pdf_hex_ascii(&mat.u_entry)),
        ),
        (
            "/UE".to_string(),
            PdfObjValue::HexStr(encode_pdf_hex_ascii(&mat.ue_entry)),
        ),
        (
            "/O".to_string(),
            PdfObjValue::HexStr(encode_pdf_hex_ascii(&mat.o_entry)),
        ),
        (
            "/OE".to_string(),
            PdfObjValue::HexStr(encode_pdf_hex_ascii(&mat.oe_entry)),
        ),
        (
            "/Perms".to_string(),
            PdfObjValue::HexStr(encode_pdf_hex_ascii(&mat.perms)),
        ),
    ])
}

/// Structurally verifies an encrypted PDF container without requiring the password (used by save verification).
pub fn verify_encrypted_pdf_structure(bytes: &[u8]) -> Result<(), EasyOfficeError> {
    validate_pdf_signature_and_size(bytes)?;
    let mut scan = PdfTopLevelScan::new(bytes);
    scan.run()?;
    if !scan.has_encrypt {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF에 /Encrypt 항목이 없습니다.".to_string(),
        ));
    }
    let merged = collect_latest_trailer(&scan.objects, &scan.trailers);
    let enc_val = merged.encrypt.ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("PDF 트레일러 /Encrypt 항목이 없습니다.".to_string())
    })?;
    if merged.root.is_none() {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 트레일러 /Root 항목이 없습니다.".to_string(),
        ));
    }
    parse_encrypt_dict(enc_val, &scan.objects)?;
    Ok(())
}

/// Encrypts a plain PDF document using ISO 32000-2 Standard Security Handler (`V=5, R=6`, AES-256-CBC).
pub fn encrypt_pdf_aes256(bytes: &[u8], password: &str) -> Result<Vec<u8>, EasyOfficeError> {
    validate_pdf_signature_and_size(bytes)?;
    let mat = build_r6_encrypt_material(password)?;

    let mut scan = PdfTopLevelScan::new(bytes);
    scan.run()?;
    if scan.has_encrypt {
        return Err(EasyOfficeError::InvalidArgument(
            "이미 암호화된 PDF 문서는 다시 암호화할 수 없습니다.".to_string(),
        ));
    }
    if scan.objects.len() >= MAX_PDF_INDIRECT_OBJECTS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 객체 수가 허용 상한을 초과했습니다.".to_string(),
        ));
    }
    let merged = collect_latest_trailer(&scan.objects, &scan.trailers);
    let root = merged.root.cloned().ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("PDF 트레일러 /Root 항목이 없습니다.".to_string())
    })?;
    let info = merged.info.cloned();

    let mut out_objects = Vec::with_capacity(scan.objects.len() + 1);
    let mut max_obj_num = 0u32;
    for (&(obj_num, gen_num), obj) in &scan.objects {
        if let PdfObjValue::Dict(d) = &obj.val {
            if dict_name_eq(d, "/Type", "/XRef") {
                continue;
            }
        }
        if obj_num > max_obj_num {
            max_obj_num = obj_num;
        }
        let mut new_val = transform_pdf_value(&obj.val, &mat.file_key.0, CryptDir::Encrypt, 0)?;
        let new_stream = if let Some((s, e)) = obj.stream_range {
            let enc_stream = aes256_cbc_encrypt_pdf(&mat.file_key.0, &bytes[s..e])?;
            set_dict_length(&mut new_val, enc_stream.len())?;
            Some(enc_stream)
        } else {
            None
        };
        out_objects.push(RewrittenObject {
            obj_num,
            gen_num,
            val: new_val,
            stream: new_stream,
        });
    }

    let encrypt_obj_num = max_obj_num.checked_add(1).ok_or_else(|| {
        EasyOfficeError::ResourceBudgetExceeded("PDF 객체 번호가 오버플로우되었습니다.".to_string())
    })?;
    out_objects.push(RewrittenObject {
        obj_num: encrypt_obj_num,
        gen_num: 0,
        val: build_encrypt_dict_value(&mat),
        stream: None,
    });

    let id_hex = encode_pdf_hex_ascii(&mat.file_id);
    let mut trailer_entries = vec![
        ("/Root".to_string(), root),
        ("/Encrypt".to_string(), PdfObjValue::Ref(encrypt_obj_num, 0)),
        (
            "/ID".to_string(),
            PdfObjValue::Array(vec![
                PdfObjValue::HexStr(id_hex.clone()),
                PdfObjValue::HexStr(id_hex),
            ]),
        ),
    ];
    if let Some(info_ref) = info {
        trailer_entries.push(("/Info".to_string(), info_ref));
    }

    emit_pdf_document(PDF_HEADER_ENCRYPTED, out_objects, trailer_entries)
}

/// Decrypts an ISO 32000-2 `V=5, R=5/6` (AES-256-CBC) encrypted PDF into a plain PDF byte stream.
pub fn decrypt_pdf(bytes: &[u8], password: &str) -> Result<Vec<u8>, EasyOfficeError> {
    validate_pdf_signature_and_size(bytes)?;
    let mut scan = PdfTopLevelScan::new(bytes);
    scan.run()?;
    if !scan.has_encrypt {
        return Err(EasyOfficeError::InvalidArgument(
            "암호화되지 않은 PDF 문서입니다.".to_string(),
        ));
    }
    let merged = collect_latest_trailer(&scan.objects, &scan.trailers);
    let enc_val = merged.encrypt.ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("PDF 트레일러 /Encrypt 항목이 없습니다.".to_string())
    })?;
    let root = merged.root.cloned().ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("PDF 트레일러 /Root 항목이 없습니다.".to_string())
    })?;
    let info = merged.info.cloned();
    let id_val = merged.id.cloned();
    let encrypt_ref = match enc_val {
        PdfObjValue::Ref(on, gn) => Some((*on, *gn)),
        _ => None,
    };

    let parsed = parse_encrypt_dict(enc_val, &scan.objects)?;
    let file_key = derive_r56_file_key(
        password,
        &R56DecryptParams {
            revision: parsed.revision,
            u_entry: &parsed.u_entry,
            ue_entry: &parsed.ue_entry,
            o_entry: &parsed.o_entry,
            oe_entry: &parsed.oe_entry,
            perms: parsed.perms.as_deref(),
            p_value: parsed.p_value,
            encrypt_metadata: parsed.encrypt_metadata,
        },
    )?;

    let mut out_objects = Vec::with_capacity(scan.objects.len());
    for (&(obj_num, gen_num), obj) in &scan.objects {
        if encrypt_ref == Some((obj_num, gen_num)) {
            continue;
        }
        if let PdfObjValue::Dict(d) = &obj.val {
            if dict_name_eq(d, "/Type", "/XRef") {
                continue;
            }
        }
        let skip_metadata_stream = !parsed.encrypt_metadata
            && matches!(&obj.val, PdfObjValue::Dict(d) if dict_name_eq(d, "/Type", "/Metadata"));
        let skip_crypt_identity =
            matches!(&obj.val, PdfObjValue::Dict(d) if is_crypt_identity_stream(d));

        let mut new_val = if skip_metadata_stream {
            obj.val.clone()
        } else {
            transform_pdf_value(&obj.val, &file_key.0, CryptDir::Decrypt, 0)?
        };
        let new_stream = if let Some((s, e)) = obj.stream_range {
            let raw_stream = &bytes[s..e];
            let plain_stream = if skip_metadata_stream || skip_crypt_identity {
                raw_stream.to_vec()
            } else {
                aes256_cbc_decrypt_pdf(&file_key.0, raw_stream)?
            };
            if skip_crypt_identity {
                if let PdfObjValue::Dict(ref mut d) = new_val {
                    strip_leading_crypt_filter(d);
                }
            }
            set_dict_length(&mut new_val, plain_stream.len())?;
            Some(plain_stream)
        } else {
            None
        };
        out_objects.push(RewrittenObject {
            obj_num,
            gen_num,
            val: new_val,
            stream: new_stream,
        });
    }

    let mut trailer_entries = vec![("/Root".to_string(), root)];
    if let Some(info_ref) = info {
        trailer_entries.push(("/Info".to_string(), info_ref));
    }
    if let Some(id) = id_val {
        trailer_entries.push(("/ID".to_string(), id));
    }
    emit_pdf_document(PDF_HEADER_DECRYPTED, out_objects, trailer_entries)
}

fn strip_leading_crypt_filter(entries: &mut Vec<(String, PdfObjValue)>) {
    let mut remove_filter = false;
    for (k, v) in entries.iter_mut() {
        if k == "/Filter" {
            match v {
                PdfObjValue::Name(n) if n == "/Crypt" => remove_filter = true,
                PdfObjValue::Array(arr) if matches!(arr.first(), Some(PdfObjValue::Name(n)) if n == "/Crypt") =>
                {
                    arr.remove(0);
                    if arr.is_empty() {
                        remove_filter = true;
                    }
                }
                _ => {}
            }
        }
    }
    if remove_filter {
        entries.retain(|(k, _)| k != "/Filter" && k != "/DecodeParms");
        return;
    }
    let mut remove_parms = false;
    for (k, v) in entries.iter_mut() {
        if k == "/DecodeParms" {
            match v {
                PdfObjValue::Dict(_) => remove_parms = true,
                PdfObjValue::Array(arr) if !arr.is_empty() => {
                    arr.remove(0);
                    if arr.is_empty() {
                        remove_parms = true;
                    }
                }
                _ => {}
            }
        }
    }
    if remove_parms {
        entries.retain(|(k, _)| k != "/DecodeParms");
    }
}
