use easyoffice_formats::encrypted_container::is_ole2_offcrypto_encrypted;
use easyoffice_formats::{
    decrypt_ooxml, encrypt_ooxml_agile, DecodedContent, DocumentFormat, EasyOfficeError,
    FormatDetector, Ole2ContainerCodec, UniversalDocumentModel, UniversalFormatConverter,
};

#[test]
fn docx_xlsx_pptx_encrypt_decrypt_full_roundtrip() {
    let pw = "보안문서!2026";
    let cases = [
        (
            DocumentFormat::Docx,
            "report.docx",
            UniversalDocumentModel {
                title: "기밀 보고서".to_string(),
                paragraphs: vec!["기밀 본문 문단입니다.".to_string()],
                tables: Vec::new(),
                sheet_cells: Vec::new(),
                slides: Vec::new(),
                official_agency: None,
            },
        ),
        (
            DocumentFormat::Xlsx,
            "budget.xlsx",
            UniversalDocumentModel {
                title: "예산표".to_string(),
                paragraphs: Vec::new(),
                tables: Vec::new(),
                sheet_cells: vec![(0, 0, "항목".to_string()), (0, 1, "4200".to_string())],
                slides: Vec::new(),
                official_agency: None,
            },
        ),
        (
            DocumentFormat::Pptx,
            "deck.pptx",
            UniversalDocumentModel {
                title: "발표자료".to_string(),
                paragraphs: Vec::new(),
                tables: Vec::new(),
                sheet_cells: Vec::new(),
                slides: vec![(
                    "비밀 슬라이드".to_string(),
                    vec!["핵심 요약".to_string()],
                    "노트".to_string(),
                )],
                official_agency: None,
            },
        ),
    ];

    for (fmt, name, model) in cases {
        let plain = UniversalFormatConverter::encode(&model, fmt).expect("encode");
        let encrypted = encrypt_ooxml_agile(&plain, pw).expect("encrypt");
        assert!(is_ole2_offcrypto_encrypted(&encrypted));

        // Fail-Closed without password
        assert_eq!(
            FormatDetector::detect(&encrypted, Some(fmt.extension())),
            Err(EasyOfficeError::EncryptedDocumentUnsupported(fmt))
        );
        assert_eq!(
            FormatDetector::detect(&encrypted, None),
            Err(EasyOfficeError::EncryptedOoxmlUnknownKind)
        );
        assert_eq!(
            UniversalFormatConverter::decode_rich_with_password(
                &encrypted,
                Some(name),
                Some("bad")
            ),
            Err(EasyOfficeError::WrongPassword)
        );

        // Exact ZIP byte recovery + full structured decode (even without extension hint!)
        assert_eq!(decrypt_ooxml(&encrypted, pw).expect("decrypt"), plain);
        let (decoded, _, deck, was_encrypted) =
            UniversalFormatConverter::decode_rich_full_with_password(&encrypted, None, Some(pw))
                .expect("decode with password");
        assert!(was_encrypted);
        assert_eq!(decoded.format, fmt);
        match (fmt, decoded.content) {
            (DocumentFormat::Docx, DecodedContent::Document(doc)) => {
                assert!(doc
                    .blocks
                    .iter()
                    .any(|b| format!("{b:?}").contains("기밀 본문 문단입니다.")));
            }
            (DocumentFormat::Xlsx, DecodedContent::Workbook(sheets)) => {
                assert!(sheets[0].1.iter().any(|(_, _, v)| v == "4200"));
            }
            (DocumentFormat::Pptx, DecodedContent::Slides(_)) => {
                let d = deck.expect("slide deck");
                assert!(d.slides.iter().any(|s| s.title.contains("비밀 슬라이드")));
            }
            other => panic!("unexpected decoded variant for {fmt:?}: {other:?}"),
        }
    }
}

#[test]
fn hostile_offcrypto_inputs_fail_closed() {
    let model = UniversalDocumentModel {
        title: "테스트".to_string(),
        paragraphs: vec!["본문".to_string()],
        tables: Vec::new(),
        sheet_cells: Vec::new(),
        slides: Vec::new(),
        official_agency: None,
    };
    let zip = UniversalFormatConverter::encode(&model, DocumentFormat::Docx).unwrap();

    // Empty / non-ZIP / oversized password rejected on encrypt
    assert!(matches!(
        encrypt_ooxml_agile(&zip, ""),
        Err(EasyOfficeError::InvalidArgument(_))
    ));
    assert!(matches!(
        encrypt_ooxml_agile(b"not-a-zip-payload", "pw"),
        Err(EasyOfficeError::InvalidArgument(_))
    ));
    assert!(matches!(
        encrypt_ooxml_agile(&zip, &"a".repeat(2_000)),
        Err(EasyOfficeError::InvalidArgument(_))
    ));

    // XXE DTD inside EncryptionInfo rejected
    let xxe_xml = concat!(
        "<!DOCTYPE encryption [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]>",
        "<encryption><keyData saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" ",
        "cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" ",
        "saltValue=\"AAAAAAAAAAAAAAAAAAAAAA==\"/></encryption>"
    );
    let mut enc_info = Vec::new();
    enc_info.extend_from_slice(&4u16.to_le_bytes());
    enc_info.extend_from_slice(&4u16.to_le_bytes());
    enc_info.extend_from_slice(&0x40u32.to_le_bytes());
    enc_info.extend_from_slice(xxe_xml.as_bytes());
    let xxe_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), enc_info),
        ("EncryptedPackage".to_string(), vec![0u8; 24]),
    ])
    .unwrap();
    assert_eq!(
        decrypt_ooxml(&xxe_ole2, "pw"),
        Err(EasyOfficeError::XxeOrExternalEntityDetected)
    );

    // Unsupported RC4 Standard container rejected
    let mut rc4_info = Vec::new();
    rc4_info.extend_from_slice(&3u16.to_le_bytes());
    rc4_info.extend_from_slice(&2u16.to_le_bytes());
    rc4_info.extend_from_slice(&0x04u32.to_le_bytes()); // fCryptoAPI without fAES
    rc4_info.extend_from_slice(&[0u8; 64]);
    let rc4_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), rc4_info),
        ("EncryptedPackage".to_string(), vec![0u8; 24]),
    ])
    .unwrap();
    assert!(matches!(
        decrypt_ooxml(&rc4_ole2, "pw"),
        Err(EasyOfficeError::SecurityViolation(_))
    ));

    // Declared plain_len > ciphertext length rejected
    let valid_enc = encrypt_ooxml_agile(&zip, "pw").unwrap();
    let mut streams = Ole2ContainerCodec::unpack(&valid_enc).unwrap();
    let pkg = streams
        .iter_mut()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap();
    pkg.data[..8].copy_from_slice(&999_999_999u64.to_le_bytes());
    let bad_len = Ole2ContainerCodec::pack(
        &streams
            .into_iter()
            .map(|s| (s.name, s.data))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    // Tampering size header fails HMAC integrity check first (SecurityViolation)
    assert!(matches!(
        decrypt_ooxml(&bad_len, "pw"),
        Err(EasyOfficeError::SecurityViolation(_))
    ));
}
