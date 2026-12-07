use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::{
    base64_codec, is_pdf_encrypted, verify_encrypted_pdf_structure, DocumentFormat,
    StrictJsonValue, UniversalDocumentModel, UniversalFormatConverter,
};

fn json_str<'a>(val: &'a StrictJsonValue, key: &str) -> Option<&'a str> {
    let StrictJsonValue::Object(entries) = val else {
        return None;
    };
    entries
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.as_str())
}

fn json_bool(val: &StrictJsonValue, key: &str) -> Option<bool> {
    let StrictJsonValue::Object(entries) = val else {
        return None;
    };
    entries
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.as_bool())
}

#[test]
fn pdf_open_password_ipc_save_decode_convert_and_legacy_rejection() {
    let pw = "PdfIpc#2026";
    // 1. Structured save directly to encrypted PDF
    let save_req = format!(
        r#"{{"sourceFormat":"docx","targetFormat":"pdf","forSave":true,"title":"기밀 PDF","openPassword":"{pw}","blocks":[{{"type":"paragraph","runs":[{{"text":"암호화 PDF 본문 SECRET_LINE"}}]}}]}}"#
    );
    let save_raw = EasyOfficeIpcRouter::dispatch("convert_document_format", &save_req)
        .expect("save encrypted pdf");
    let save_json = StrictJsonValue::parse(&save_raw).expect("parse save json");
    let b64 = json_str(&save_json, "convertedBase64").expect("convertedBase64");
    let pdf_bytes = base64_codec::decode(b64).expect("decode b64");
    assert!(is_pdf_encrypted(&pdf_bytes));
    verify_encrypted_pdf_structure(&pdf_bytes).expect("valid encrypted pdf");

    // 2. Decode without password -> PASSWORD_REQUIRED
    let no_pw_req =
        format!(r#"{{"action":"decode","fileName":"secret.pdf","sourceBase64":"{b64}"}}"#);
    let no_pw_raw =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &no_pw_req).expect("decode no pw");
    let no_pw_json = StrictJsonValue::parse(&no_pw_raw).expect("parse no pw json");
    assert_eq!(json_str(&no_pw_json, "status"), Some("PASSWORD_REQUIRED"));
    assert_eq!(json_bool(&no_pw_json, "encrypted"), Some(true));

    // 3. Decode with wrong password -> WRONG_PASSWORD
    let wrong_req = format!(
        r#"{{"action":"decode","fileName":"secret.pdf","sourceBase64":"{b64}","openPassword":"wrong"}}"#
    );
    let wrong_raw = EasyOfficeIpcRouter::dispatch("convert_document_format", &wrong_req)
        .expect("decode wrong pw");
    let wrong_json = StrictJsonValue::parse(&wrong_raw).expect("parse wrong json");
    assert_eq!(json_str(&wrong_json, "status"), Some("WRONG_PASSWORD"));
    assert_eq!(json_bool(&wrong_json, "encrypted"), Some(true));

    // 4. Decode with correct password -> OK + encrypted:true + decryptedPdfBase64
    let ok_req = format!(
        r#"{{"action":"decode","fileName":"secret.pdf","sourceBase64":"{b64}","openPassword":"{pw}"}}"#
    );
    let ok_raw =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &ok_req).expect("decode ok");
    let ok_json = StrictJsonValue::parse(&ok_raw).expect("parse ok json");
    assert_eq!(json_str(&ok_json, "status"), Some("OK"));
    assert_eq!(json_str(&ok_json, "module"), Some("PDF"));
    assert_eq!(json_bool(&ok_json, "encrypted"), Some(true));
    assert!(ok_raw.contains("SECRET_LINE"), "{ok_raw}");
    let dec_b64 = json_str(&ok_json, "decryptedPdfBase64").expect("decryptedPdfBase64");
    let dec_bytes = base64_codec::decode(dec_b64).expect("decode decrypted pdf");
    assert!(!is_pdf_encrypted(&dec_bytes));

    // 5. Convert DOCX -> PDF with savePassword produces encrypted PDF
    let model = UniversalDocumentModel {
        title: "변환기밀".to_string(),
        paragraphs: vec!["변환 암호화 PDF".to_string()],
        ..Default::default()
    };
    let docx = UniversalFormatConverter::encode(&model, DocumentFormat::Docx).expect("docx");
    let docx_b64 = base64_codec::encode(&docx);
    let conv_req = format!(
        r#"{{"action":"convert","fileName":"in.docx","sourceBase64":"{docx_b64}","targetFormat":"pdf","savePassword":"{pw}"}}"#
    );
    let conv_raw = EasyOfficeIpcRouter::dispatch("convert_document_format", &conv_req)
        .expect("convert to pdf");
    let conv_json = StrictJsonValue::parse(&conv_raw).expect("parse convert json");
    let conv_pdf =
        base64_codec::decode(json_str(&conv_json, "convertedBase64").expect("convertedBase64"))
            .expect("b64");
    assert!(is_pdf_encrypted(&conv_pdf));

    // 6. Legacy RC4 PDF is rejected immediately (does NOT prompt PASSWORD_REQUIRED)
    let legacy_rc4 = b"%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n\
3 0 obj\n<< /Filter /Standard /V 2 /R 3 /Length 128 /P -4 /O <0000000000000000000000000000000000000000000000000000000000000000> /U <0000000000000000000000000000000000000000000000000000000000000000> >>\nendobj\n\
xref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000107 00000 n \n\
trailer\n<< /Size 4 /Root 1 0 R /Encrypt 3 0 R >>\nstartxref\n320\n%%EOF\n";
    let rc4_b64 = base64_codec::encode(legacy_rc4);
    let rc4_req =
        format!(r#"{{"action":"decode","fileName":"old.pdf","sourceBase64":"{rc4_b64}"}}"#);
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", &rc4_req).is_err(),
        "legacy RC4 PDF must fail closed without prompting"
    );
}
