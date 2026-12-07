use easyoffice_formats::ooxml_crypto::MAX_PASSWORD_BYTES;
use easyoffice_formats::{
    decrypt_pdf, encrypt_pdf_aes256, is_pdf_encrypted, verify_encrypted_pdf_structure,
    DecodedContent, DocumentFormat, EasyOfficeError, PdfSerializer, UniversalDocumentModel,
    UniversalFormatConverter,
};

fn sample_pdf() -> Vec<u8> {
    let model = UniversalDocumentModel {
        title: "기밀 보고서".to_string(),
        paragraphs: vec![
            "CONFIDENTIAL_TOP_SECRET_MARKER_2026".to_string(),
            "두 번째 문단 한글 본문 내용".to_string(),
        ],
        tables: vec![vec![
            vec!["항목".to_string(), "금액".to_string()],
            vec!["매출".to_string(), "120000".to_string()],
        ]],
        sheet_cells: Vec::new(),
        slides: Vec::new(),
        official_agency: None,
    };
    UniversalFormatConverter::encode(&model, DocumentFormat::Pdf).expect("encode pdf")
}

#[test]
fn pdf_aes256_r6_roundtrip_ascii_and_unicode_passwords_and_no_plaintext_leak() {
    let plain = sample_pdf();
    assert!(!is_pdf_encrypted(&plain));
    let expected_parsed = PdfSerializer::parse(&plain).expect("parse plain pdf");

    for pw in ["PdfSecret#2026!", "한글암호_2026!@#"] {
        let encrypted = encrypt_pdf_aes256(&plain, pw).expect("encrypt pdf");
        assert!(encrypted.starts_with(b"%PDF-2.0\n"));
        assert!(is_pdf_encrypted(&encrypted));
        verify_encrypted_pdf_structure(&encrypted).expect("verify encrypted structure");

        // Plaintext secret marker must not appear unencrypted in the output bytes.
        assert!(
            !encrypted
                .windows(b"CONFIDENTIAL_TOP_SECRET_MARKER_2026".len())
                .any(|w| w == b"CONFIDENTIAL_TOP_SECRET_MARKER_2026"),
            "plaintext leaked in encrypted PDF"
        );

        // Opening without password rejects as encrypted.
        assert!(matches!(
            PdfSerializer::parse(&encrypted),
            Err(EasyOfficeError::EncryptedDocumentUnsupported(
                DocumentFormat::Pdf
            ))
        ));
        assert!(matches!(
            UniversalFormatConverter::decode_rich_with_password(&encrypted, Some("sec.pdf"), None),
            Err(EasyOfficeError::EncryptedDocumentUnsupported(
                DocumentFormat::Pdf
            ))
        ));

        // Wrong password fails with WrongPassword.
        assert!(matches!(
            decrypt_pdf(&encrypted, "WrongPassword!"),
            Err(EasyOfficeError::WrongPassword)
        ));
        assert!(matches!(
            UniversalFormatConverter::decode_rich_with_password(
                &encrypted,
                Some("sec.pdf"),
                Some("WrongPassword!")
            ),
            Err(EasyOfficeError::WrongPassword)
        ));

        // Correct password decrypts cleanly and recovers identical PDF pages and text.
        let decrypted = decrypt_pdf(&encrypted, pw).expect("decrypt pdf");
        assert!(!is_pdf_encrypted(&decrypted));
        let back = PdfSerializer::parse(&decrypted).expect("parse decrypted pdf");
        assert_eq!(back.pages.len(), expected_parsed.pages.len());
        assert_eq!(back.pages[0].body_text, expected_parsed.pages[0].body_text);
        assert!(back.pages[0]
            .body_text
            .contains("CONFIDENTIAL_TOP_SECRET_MARKER_2026"));

        let decoded = UniversalFormatConverter::decode_rich_with_password(
            &encrypted,
            Some("sec.pdf"),
            Some(pw),
        )
        .expect("decode_rich_with_password");
        assert_eq!(decoded.format, DocumentFormat::Pdf);
        let DecodedContent::Document(doc) = decoded.content else {
            panic!("expected document");
        };
        assert!(!doc.blocks.is_empty());
    }
}

#[test]
fn hostile_pdf_encryption_inputs_and_legacy_algorithms_fail_closed() {
    let plain = sample_pdf();

    // Empty and oversized passwords fail closed.
    assert!(matches!(
        encrypt_pdf_aes256(&plain, ""),
        Err(EasyOfficeError::InvalidArgument(_))
    ));
    let huge_pw = "a".repeat(MAX_PASSWORD_BYTES + 1);
    assert!(matches!(
        encrypt_pdf_aes256(&plain, &huge_pw),
        Err(EasyOfficeError::InvalidArgument(_))
    ));

    let encrypted = encrypt_pdf_aes256(&plain, "Valid#2026").expect("encrypt");
    assert!(matches!(
        decrypt_pdf(&encrypted, &huge_pw),
        Err(EasyOfficeError::InvalidArgument(_))
    ));
    // Re-encrypting encrypted PDF or decrypting plain PDF fails closed.
    assert!(matches!(
        encrypt_pdf_aes256(&encrypted, "Another#2026"),
        Err(EasyOfficeError::InvalidArgument(_))
    ));
    assert!(matches!(
        decrypt_pdf(&plain, "Valid#2026"),
        Err(EasyOfficeError::InvalidArgument(_))
    ));

    // Tampering /Perms hex string breaks integrity check even with the correct password.
    let mut tampered_perms = encrypted.clone();
    let needle = b"/Perms <";
    let pos = tampered_perms
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("/Perms entry");
    let flip_at = pos + needle.len();
    tampered_perms[flip_at] = if tampered_perms[flip_at] == b'0' {
        b'1'
    } else {
        b'0'
    };
    assert!(matches!(
        decrypt_pdf(&tampered_perms, "Valid#2026"),
        Err(EasyOfficeError::CorruptedContainer(_))
    ));

    // Legacy weak RC4 V=2 R=3 PDF fails closed as unsupported (never silently decrypted).
    let legacy_rc4 = b"%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n\
3 0 obj\n<< /Filter /Standard /V 2 /R 3 /Length 128 /P -4 /O <0000000000000000000000000000000000000000000000000000000000000000> /U <0000000000000000000000000000000000000000000000000000000000000000> >>\nendobj\n\
xref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000107 00000 n \n\
trailer\n<< /Size 4 /Root 1 0 R /Encrypt 3 0 R >>\nstartxref\n320\n%%EOF\n";
    assert!(is_pdf_encrypted(legacy_rc4));
    assert!(matches!(
        verify_encrypted_pdf_structure(legacy_rc4),
        Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf
        ))
    ));
    assert!(matches!(
        decrypt_pdf(legacy_rc4, "anything"),
        Err(EasyOfficeError::EncryptedDocumentUnsupported(
            DocumentFormat::Pdf
        ))
    ));

    // Truncated encrypted PDF fails closed.
    assert!(verify_encrypted_pdf_structure(&encrypted[..encrypted.len() / 2]).is_err());
    assert!(decrypt_pdf(&encrypted[..encrypted.len() / 2], "Valid#2026").is_err());
}

fn build_pdf15_objstm_fixture(body_marker: &str) -> Vec<u8> {
    let content = format!("BT /F1 12 Tf 72 720 Td ({body_marker}) Tj ET");
    let obj1 = b"<< /Type /Catalog /Pages 2 0 R >>";
    let obj2 = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
    let obj3 = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>";
    let off1 = 0usize;
    let off2 = obj1.len() + 1;
    let off3 = off2 + obj2.len() + 1;
    let header = format!("1 {off1} 2 {off2} 3 {off3}\n");
    let mut objstm_plain = Vec::new();
    objstm_plain.extend_from_slice(header.as_bytes());
    objstm_plain.extend_from_slice(obj1);
    objstm_plain.push(b'\n');
    objstm_plain.extend_from_slice(obj2);
    objstm_plain.push(b'\n');
    objstm_plain.extend_from_slice(obj3);
    let objstm_deflated = easyoffice_formats::deflate::deflate_zlib(&objstm_plain);

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n");
    let off_obj4 = pdf.len();
    pdf.extend_from_slice(
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            content.len(),
            content
        )
        .as_bytes(),
    );
    let off_obj5 = pdf.len();
    pdf.extend_from_slice(
        format!(
            "5 0 obj\n<< /Type /ObjStm /N 3 /First {} /Filter /FlateDecode /Length {} >>\nstream\n",
            header.len(),
            objstm_deflated.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&objstm_deflated);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    let off_xref = pdf.len();
    // XRef stream entries: W [1 4 1] for objects 0..7
    let mut xref_data = Vec::new();
    let push_entry = |buf: &mut Vec<u8>, typ: u8, f2: u32, f3: u8| {
        buf.push(typ);
        buf.extend_from_slice(&f2.to_be_bytes());
        buf.push(f3);
    };
    push_entry(&mut xref_data, 0, 0, 255); // obj 0 free
    push_entry(&mut xref_data, 2, 5, 0); // obj 1 in ObjStm 5 index 0
    push_entry(&mut xref_data, 2, 5, 1); // obj 2 in ObjStm 5 index 1
    push_entry(&mut xref_data, 2, 5, 2); // obj 3 in ObjStm 5 index 2
    push_entry(&mut xref_data, 1, off_obj4 as u32, 0); // obj 4
    push_entry(&mut xref_data, 1, off_obj5 as u32, 0); // obj 5
    push_entry(&mut xref_data, 1, off_xref as u32, 0); // obj 6 (XRef itself)

    pdf.extend_from_slice(
        format!(
            "6 0 obj\n<< /Type /XRef /Size 7 /W [1 4 1] /Root 1 0 R /Length {} >>\nstream\n",
            xref_data.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&xref_data);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    pdf.extend_from_slice(format!("startxref\n{off_xref}\n%%EOF\n").as_bytes());
    pdf
}

#[test]
fn pdf15_objstm_inline_info_unsigned_p_and_incremental_gen_roundtrip() {
    // 1. PDF 1.5 with /ObjStm + /XRef encrypts & decrypts cleanly with unpacked top-level objects.
    let objstm_pdf = build_pdf15_objstm_fixture("OBJSTM_SECRET_2026");
    let enc = encrypt_pdf_aes256(&objstm_pdf, "ObjStm#2026").expect("encrypt pdf 1.5 objstm");
    assert!(is_pdf_encrypted(&enc));
    assert!(
        !enc.windows(b"OBJSTM_SECRET_2026".len())
            .any(|w| w == b"OBJSTM_SECRET_2026"),
        "ObjStm PDF content leaked in plaintext"
    );
    assert!(
        !enc.windows(b"/ObjStm".len()).any(|w| w == b"/ObjStm"),
        "ObjStm should be unpacked into classic xref top-level objects"
    );
    let dec = decrypt_pdf(&enc, "ObjStm#2026").expect("decrypt pdf 1.5 objstm");
    let parsed = PdfSerializer::parse(&dec).expect("parse decrypted objstm pdf");
    assert_eq!(parsed.pages.len(), 1);
    assert!(parsed.pages[0].body_text.contains("OBJSTM_SECRET_2026"));

    // 2. Unsigned 32-bit /P (4294967292 == -4 as u32) is accepted on verify & decrypt.
    let needle_p = b"/P -4";
    let pos_p = enc
        .windows(needle_p.len())
        .position(|w| w == needle_p)
        .expect("/P -4 entry");
    let mut unsigned_p_pdf = Vec::with_capacity(enc.len() + 8);
    unsigned_p_pdf.extend_from_slice(&enc[..pos_p]);
    unsigned_p_pdf.extend_from_slice(b"/P 4294967292");
    unsigned_p_pdf.extend_from_slice(&enc[pos_p + needle_p.len()..]);
    verify_encrypted_pdf_structure(&unsigned_p_pdf).expect("unsigned 32-bit /P verify");
    let dec_unsigned = decrypt_pdf(&unsigned_p_pdf, "ObjStm#2026").expect("unsigned 32-bit /P");
    let parsed_u = PdfSerializer::parse(&dec_unsigned).expect("parse unsigned /P decrypted");
    assert!(parsed_u.pages[0].body_text.contains("OBJSTM_SECRET_2026"));

    // 3. Inline trailer /Info dict is promoted & encrypted (no plaintext leak) and recovers title.
    let inline_info_pdf = b"%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 1 R >>\nendobj\n\
4 0 obj\n<< /Length 28 >>\nstream\nBT (INLINE_BODY_OK) Tj ET\nendstream\nendobj\n\
4 1 obj\n<< /Length 31 >>\nstream\nBT (INCREMENTAL_GEN_1) Tj ET\nendstream\nendobj\n\
xref\n0 5\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \n0000000192 00001 n \n\
trailer\n<< /Size 5 /Root 1 0 R /Info << /Title (INLINE_INFO_SECRET) >> >>\nstartxref\n320\n%%EOF\n";
    let enc_info = encrypt_pdf_aes256(inline_info_pdf, "Info#2026").expect("encrypt inline info");
    assert!(
        !enc_info
            .windows(b"INLINE_INFO_SECRET".len())
            .any(|w| w == b"INLINE_INFO_SECRET"),
        "inline /Info title leaked unencrypted in trailer"
    );
    let dec_info = decrypt_pdf(&enc_info, "Info#2026").expect("decrypt inline info");
    let parsed_info = PdfSerializer::parse(&dec_info).expect("parse decrypted inline info");
    assert_eq!(parsed_info.title, "INLINE_INFO_SECRET");
    assert!(parsed_info.pages[0].body_text.contains("INCREMENTAL_GEN_1"));
}
