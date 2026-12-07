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

use std::collections::{HashMap, HashSet};

use algo::{
    aes256_cbc_decrypt_pdf, aes256_cbc_encrypt_pdf, build_r6_encrypt_material, derive_r56_file_key,
    R56DecryptParams, R6EncryptMaterial,
};
use rewrite::{
    emit_pdf_document, encode_pdf_hex_ascii, extract_pdf_string_bytes, has_leading_crypt_filter,
    is_crypt_identity_stream, set_dict_length, transform_pdf_value, CryptDir, RewrittenObject,
};

use super::pdf_object_graph::{
    decode_pdf_stream_filters, dict_get, dict_name_eq, expand_pdf_object_streams, resolve_int,
    resolve_value, PdfIndirectObject, PdfObjValue, MAX_PDF_INDIRECT_OBJECTS,
    MAX_PDF_TOTAL_DECODED_BYTES,
};
use super::PdfTopLevelScan;
use crate::decode_budget::DecodeBudget;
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
    let p_value = if let Ok(signed) = i32::try_from(p_i64) {
        signed
    } else if let Ok(unsigned) = u32::try_from(p_i64) {
        // Real-world PDF writers often serialize the 32-bit /P bitfield as unsigned (e.g. 4294967292 for -4).
        unsigned as i32
    } else {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /Encrypt /P 값이 32비트 정수 범위를 벗어났습니다.".to_string(),
        ));
    };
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

fn unpack_obj_streams_for_rewrite(
    bytes: &[u8],
    scan: &mut PdfTopLevelScan<'_>,
    decrypt_key: Option<&[u8]>,
    encrypt_ref: Option<(u32, u16)>,
) -> Result<(), EasyOfficeError> {
    let mut obj_stms: Vec<((u32, u16), usize)> = scan
        .objects
        .iter()
        .filter_map(|(&id, obj)| {
            if encrypt_ref == Some(id) {
                return None;
            }
            let PdfObjValue::Dict(d) = &obj.val else {
                return None;
            };
            (dict_name_eq(d, "/Type", "/ObjStm") && obj.stream_range.is_some())
                .then_some((id, obj.order_seq))
        })
        .collect();
    if obj_stms.is_empty() {
        return Ok(());
    }
    obj_stms.sort_by_key(|&(_, seq)| seq);

    let mut remaining_budget = MAX_PDF_TOTAL_DECODED_BYTES;
    let mut stream_cache: HashMap<(u32, u16), Vec<u8>> = HashMap::with_capacity(obj_stms.len());
    for (id, _) in obj_stms {
        let Some(obj) = scan.objects.get(&id) else {
            continue;
        };
        let (PdfObjValue::Dict(d), Some((s, e))) = (&obj.val, obj.stream_range) else {
            continue;
        };
        let raw_stream = &bytes[s..e];
        let mut dec_entries = d.clone();
        let plain_owned;
        let filter_input: &[u8] = if let Some(key) = decrypt_key {
            let skip_identity = is_crypt_identity_stream(d, &scan.objects);
            let leading_crypt = has_leading_crypt_filter(d, &scan.objects);
            if leading_crypt {
                strip_leading_crypt_filter(&mut dec_entries, &scan.objects);
            }
            if skip_identity {
                raw_stream
            } else {
                plain_owned = aes256_cbc_decrypt_pdf(key, raw_stream)?;
                &plain_owned
            }
        } else {
            raw_stream
        };
        let decoded = decode_pdf_stream_filters(
            filter_input,
            &dec_entries,
            &scan.objects,
            &mut remaining_budget,
        )?;
        let final_bytes = match decoded {
            Some(buf) => buf,
            None => {
                if filter_input.len() > remaining_budget {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(
                        "PDF ObjStm 스트림 바이트 예산을 초과했습니다.".to_string(),
                    ));
                }
                remaining_budget = remaining_budget.saturating_sub(filter_input.len());
                filter_input.to_vec()
            }
        };
        stream_cache.insert(id, final_bytes);
    }

    let mut decode_budget = DecodeBudget::new();
    expand_pdf_object_streams(
        bytes,
        &mut scan.objects,
        &stream_cache,
        &mut scan.order_seq,
        &mut decode_budget,
    )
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
    unpack_obj_streams_for_rewrite(bytes, &mut scan, None, None)?;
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

    let mut out_objects = Vec::with_capacity(scan.objects.len() + 2);
    let mut max_obj_num = 0u32;
    let mut next_order_seq = scan.order_seq;
    for (&(obj_num, gen_num), obj) in &scan.objects {
        if let PdfObjValue::Dict(d) = &obj.val {
            if dict_name_eq(d, "/Type", "/XRef") || dict_name_eq(d, "/Type", "/ObjStm") {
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
            order_seq: obj.order_seq,
            val: new_val,
            stream: new_stream,
        });
    }

    let info_entry = match info {
        Some(info_dict @ PdfObjValue::Dict(_)) => {
            // ISO 32000-2 Table 15 requires /Info to be an indirect object; promote & encrypt inline dicts.
            max_obj_num = max_obj_num.checked_add(1).ok_or_else(|| {
                EasyOfficeError::ResourceBudgetExceeded(
                    "PDF 객체 번호가 오버플로우되었습니다.".to_string(),
                )
            })?;
            next_order_seq += 1;
            let enc_info = transform_pdf_value(&info_dict, &mat.file_key.0, CryptDir::Encrypt, 0)?;
            out_objects.push(RewrittenObject {
                obj_num: max_obj_num,
                gen_num: 0,
                order_seq: next_order_seq,
                val: enc_info,
                stream: None,
            });
            Some(PdfObjValue::Ref(max_obj_num, 0))
        }
        other => other,
    };

    let encrypt_obj_num = max_obj_num.checked_add(1).ok_or_else(|| {
        EasyOfficeError::ResourceBudgetExceeded("PDF 객체 번호가 오버플로우되었습니다.".to_string())
    })?;
    next_order_seq += 1;
    out_objects.push(RewrittenObject {
        obj_num: encrypt_obj_num,
        gen_num: 0,
        order_seq: next_order_seq,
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
    if let Some(info_ref) = info_entry {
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
    let (root, info, id_val, encrypt_ref, parsed) = {
        let merged = collect_latest_trailer(&scan.objects, &scan.trailers);
        let enc_val = merged.encrypt.ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(
                "PDF 트레일러 /Encrypt 항목이 없습니다.".to_string(),
            )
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
        (root, info, id_val, encrypt_ref, parsed)
    };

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

    let top_level_keys: HashSet<(u32, u16)> = scan.objects.keys().copied().collect();
    unpack_obj_streams_for_rewrite(bytes, &mut scan, Some(&file_key.0), encrypt_ref)?;

    let mut out_objects = Vec::with_capacity(scan.objects.len());
    for (&(obj_num, gen_num), obj) in &scan.objects {
        if encrypt_ref == Some((obj_num, gen_num)) {
            continue;
        }
        if let PdfObjValue::Dict(d) = &obj.val {
            if dict_name_eq(d, "/Type", "/XRef") || dict_name_eq(d, "/Type", "/ObjStm") {
                continue;
            }
        }
        // Objects unpacked from a decrypted /ObjStm are already plaintext per ISO 32000-2 §7.6.1.
        if !top_level_keys.contains(&(obj_num, gen_num)) {
            out_objects.push(RewrittenObject {
                obj_num,
                gen_num,
                order_seq: obj.order_seq,
                val: obj.val.clone(),
                stream: None,
            });
            continue;
        }
        let skip_metadata_stream = !parsed.encrypt_metadata
            && obj.stream_range.is_some()
            && matches!(&obj.val, PdfObjValue::Dict(d) if dict_name_eq(d, "/Type", "/Metadata"));
        let leading_crypt =
            matches!(&obj.val, PdfObjValue::Dict(d) if has_leading_crypt_filter(d, &scan.objects));
        let skip_crypt_identity =
            matches!(&obj.val, PdfObjValue::Dict(d) if is_crypt_identity_stream(d, &scan.objects));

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
            if leading_crypt {
                if let PdfObjValue::Dict(ref mut d) = new_val {
                    strip_leading_crypt_filter(d, &scan.objects);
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
            order_seq: obj.order_seq,
            val: new_val,
            stream: new_stream,
        });
    }

    let mut trailer_entries = vec![("/Root".to_string(), root)];
    if let Some(info_val) = info {
        let final_info = match info_val {
            PdfObjValue::Dict(_) => {
                transform_pdf_value(&info_val, &file_key.0, CryptDir::Decrypt, 0)?
            }
            other => other,
        };
        trailer_entries.push(("/Info".to_string(), final_info));
    }
    if let Some(id) = id_val {
        trailer_entries.push(("/ID".to_string(), id));
    }
    emit_pdf_document(PDF_HEADER_DECRYPTED, out_objects, trailer_entries)
}

fn strip_leading_crypt_filter(
    entries: &mut Vec<(String, PdfObjValue)>,
    objects: &HashMap<(u32, u16), PdfIndirectObject>,
) {
    let mut remove_filter = false;
    for (k, v) in entries.iter_mut() {
        if k == "/Filter" {
            let resolved = resolve_value(v, objects).cloned();
            match resolved {
                Some(PdfObjValue::Name(n)) if n == "/Crypt" => remove_filter = true,
                Some(PdfObjValue::Array(mut arr))
                    if arr
                        .first()
                        .and_then(|item| resolve_value(item, objects))
                        .is_some_and(
                            |item| matches!(item, PdfObjValue::Name(n) if n == "/Crypt"),
                        ) =>
                {
                    arr.remove(0);
                    if arr.is_empty() {
                        remove_filter = true;
                    } else {
                        *v = PdfObjValue::Array(arr);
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
            let resolved = resolve_value(v, objects).cloned();
            match resolved {
                Some(PdfObjValue::Dict(_)) => remove_parms = true,
                Some(PdfObjValue::Array(mut arr)) if !arr.is_empty() => {
                    arr.remove(0);
                    if arr.is_empty() {
                        remove_parms = true;
                    } else {
                        *v = PdfObjValue::Array(arr);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PdfSerializer;

    #[test]
    fn decrypt_external_encrypted_pdf15_objstm_and_crypt_filter_stream() {
        let mat = build_r6_encrypt_material("ExtObjStm#2026").expect("r6 material");
        // Plain objects embedded inside /ObjStm (NOT individually encrypted per ISO 32000-2 §7.6.1).
        let obj1 = b"<< /Type /Catalog /Pages 2 0 R >>";
        let obj2 = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
        let obj3 = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>";
        let off2 = obj1.len() + 1;
        let off3 = off2 + obj2.len() + 1;
        let hdr = format!("1 0 2 {off2} 3 {off3}\n");
        let mut stm_plain = hdr.as_bytes().to_vec();
        stm_plain.extend_from_slice(obj1);
        stm_plain.push(b'\n');
        stm_plain.extend_from_slice(obj2);
        stm_plain.push(b'\n');
        stm_plain.extend_from_slice(obj3);
        let stm_deflated = crate::deflate::deflate_zlib(&stm_plain);
        let stm_encrypted =
            aes256_cbc_encrypt_pdf(&mat.file_key.0, &stm_deflated).expect("enc objstm");

        // Content stream with explicit /Filter [/Crypt /FlateDecode] + /DecodeParms [<< /Name /StdCF >> null].
        let content_deflated = crate::deflate::deflate_zlib(b"BT (EXT_OBJSTM_CRYPT_FILTER) Tj ET");
        let content_encrypted =
            aes256_cbc_encrypt_pdf(&mat.file_key.0, &content_deflated).expect("enc content");

        let enc_dict = build_encrypt_dict_value(&mat);
        let mut enc_dict_bytes = Vec::new();
        rewrite::write_pdf_value(&mut enc_dict_bytes, &enc_dict, 0).expect("write enc dict");

        let mut pdf = b"%PDF-2.0\n%\xE2\xE3\xCF\xD3\n".to_vec();
        pdf.extend_from_slice(
            format!(
                "4 0 obj\n<< /Filter [/Crypt /FlateDecode] /DecodeParms [<< /Name /StdCF >> null] /Length {} >>\nstream\n",
                content_encrypted.len()
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(&content_encrypted);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");

        pdf.extend_from_slice(
            format!(
                "5 0 obj\n<< /Type /ObjStm /N 3 /First {} /Filter /FlateDecode /Length {} >>\nstream\n",
                hdr.len(),
                stm_encrypted.len()
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(&stm_encrypted);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");

        pdf.extend_from_slice(b"6 0 obj\n");
        pdf.extend_from_slice(&enc_dict_bytes);
        pdf.extend_from_slice(b"\nendobj\n");

        let off_xref = pdf.len();
        let xref_data = vec![0u8; 7 * 6];
        pdf.extend_from_slice(
            format!(
                "7 0 obj\n<< /Type /XRef /Size 8 /W [1 4 1] /Root 1 0 R /Encrypt 6 0 R /Length {} >>\nstream\n",
                xref_data.len()
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(&xref_data);
        pdf.extend_from_slice(
            format!("\nendstream\nendobj\nstartxref\n{off_xref}\n%%EOF\n").as_bytes(),
        );

        assert!(is_pdf_encrypted(&pdf));
        let decrypted = decrypt_pdf(&pdf, "ExtObjStm#2026").expect("decrypt external objstm pdf");
        assert!(!is_pdf_encrypted(&decrypted));
        assert!(
            !decrypted.windows(b"/Crypt".len()).any(|w| w == b"/Crypt"),
            "decrypted PDF must strip /Filter /Crypt"
        );
        assert!(
            !decrypted.windows(b"/ObjStm".len()).any(|w| w == b"/ObjStm"),
            "decrypted PDF must unpack /ObjStm into top-level objects"
        );
        let parsed = PdfSerializer::parse(&decrypted).expect("parse decrypted pdf");
        assert_eq!(parsed.pages.len(), 1);
        assert!(parsed.pages[0]
            .body_text
            .contains("EXT_OBJSTM_CRYPT_FILTER"));
    }
}
