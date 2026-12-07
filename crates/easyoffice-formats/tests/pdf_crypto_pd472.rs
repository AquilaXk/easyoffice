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
