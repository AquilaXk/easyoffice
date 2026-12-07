use easyoffice_formats::{
    doc_save_loss, DecodedContent, DocumentFormat, RichBlock, RichDocTheme, RichDocument,
    RichDocumentProtection, RichEditRestriction, RichImage, RichImageArrange, RichImageLayout,
    RichImageMask, RichImageWrap, RichParagraph, RichRun, UniversalFormatConverter,
    MAX_DOC_IMAGE_Z_INDEX, MAX_DOC_OBJECT_GROUP_ID,
};

fn tiny_png() -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let push_chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = easyoffice_formats::IeeeCrc32::update(
            easyoffice_formats::IeeeCrc32::checksum(kind),
            data,
        );
        out.extend_from_slice(&crc.to_be_bytes());
    };
    let ihdr = [0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0];
    push_chunk(&mut bytes, b"IHDR", &ihdr);
    push_chunk(
        &mut bytes,
        b"IDAT",
        &[0x78, 0x9c, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01],
    );
    push_chunk(&mut bytes, b"IEND", &[]);
    bytes
}

fn sample_theme() -> RichDocTheme {
    RichDocTheme {
        name: "EasyOffice".to_string(),
        colors: [
            "000000", "FFFFFF", "1C1F2E", "EEF0F6", "4F5BD5", "7A5AF8", "2E9E6B", "D98E04",
            "C2410C", "0E7490", "2563EB", "7C3AED",
        ]
        .map(str::to_string),
        major_font: "맑은 고딕".to_string(),
        minor_font: "나눔고딕".to_string(),
        style_set: Some("modern".to_string()),
        para_spacing: Some("open".to_string()),
        effect: Some("subtle".to_string()),
    }
}

fn decode_docx(bytes: &[u8]) -> RichDocument {
    let decoded =
        UniversalFormatConverter::decode_rich(bytes, Some("roundtrip.docx")).expect("decode docx");
    match decoded.content {
        DecodedContent::Document(doc) => doc,
        other => panic!("expected document, got {other:?}"),
    }
}

#[test]
fn docx_roundtrips_theme_protection_and_image_arrange_metadata() {
    let mut img = RichImage::new(tiny_png(), "표지 그림").expect("valid png");
    img.set_layout(RichImageLayout {
        wrap: RichImageWrap::InFront,
        ..RichImageLayout::default()
    })
    .expect("valid layout");
    img.set_arrange(RichImageArrange {
        mask_shape: Some(RichImageMask::Star5),
        z_index: Some(12),
        locked: true,
        hidden: true,
        group_id: Some(7),
    })
    .expect("valid arrange");

    let doc = RichDocument {
        title: "단계4 테스트".to_string(),
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("본문 문단")],
                ..RichParagraph::default()
            }),
            RichBlock::Image(img),
        ],
        theme: Some(Box::new(sample_theme())),
        protection: Some(Box::new(RichDocumentProtection {
            edit: RichEditRestriction::ReadOnly,
            enforcement: true,
            password_hash: Some("a".repeat(64)),
            salt: Some("b".repeat(32)),
        })),
        ..RichDocument::default()
    };

    let docx_bytes = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None)
        .expect("encode docx");
    let reopened = decode_docx(&docx_bytes);

    let theme = reopened.theme.expect("theme round-tripped");
    assert_eq!(theme.name, "EasyOffice");
    assert_eq!(theme.colors[4], "4F5BD5");
    assert_eq!(theme.major_font, "맑은 고딕");
    assert_eq!(theme.minor_font, "나눔고딕");

    let prot = reopened.protection.expect("protection round-tripped");
    assert_eq!(prot.edit, RichEditRestriction::ReadOnly);
    assert!(prot.enforcement);
    assert_eq!(
        prot.password_hash.as_deref(),
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
    );
    assert_eq!(
        prot.salt.as_deref(),
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
    );

    let pic = reopened
        .blocks
        .iter()
        .find_map(|b| match b {
            RichBlock::Image(i) => Some(i),
            _ => None,
        })
        .expect("image present");
    assert_eq!(pic.arrange().mask_shape, Some(RichImageMask::Star5));
    assert_eq!(pic.arrange().z_index, Some(12));
    assert!(pic.arrange().locked);
    assert!(pic.arrange().hidden);
    assert_eq!(pic.arrange().group_id, Some(7));
}

#[test]
fn non_docx_save_loss_reports_theme_protection_and_image_arrange() {
    let mut img = RichImage::new(tiny_png(), "마스크").expect("png");
    img.set_arrange(RichImageArrange {
        mask_shape: Some(RichImageMask::Ellipse),
        ..RichImageArrange::default()
    })
    .expect("mask arrange");
    let doc = RichDocument {
        blocks: vec![RichBlock::Image(img)],
        theme: Some(Box::new(sample_theme())),
        protection: Some(Box::new(RichDocumentProtection {
            edit: RichEditRestriction::Comments,
            enforcement: true,
            password_hash: None,
            salt: None,
        })),
        ..RichDocument::default()
    };
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Docx).word_features, 0);
    for fmt in [
        DocumentFormat::Odt,
        DocumentFormat::Hwpx,
        DocumentFormat::Rtf,
        DocumentFormat::Pdf,
    ] {
        assert_eq!(
            doc_save_loss(&doc, fmt).word_features,
            3,
            "format {fmt:?} must warn on image arrange + theme + protection"
        );
    }
}

#[test]
fn hostile_theme_protection_and_arrange_bounds_fail_closed() {
    let mut img = RichImage::new(tiny_png(), "").expect("png");
    assert!(img
        .set_arrange(RichImageArrange {
            z_index: Some(MAX_DOC_IMAGE_Z_INDEX + 1),
            ..RichImageArrange::default()
        })
        .is_err());
    assert!(img
        .set_arrange(RichImageArrange {
            z_index: Some(0),
            ..RichImageArrange::default()
        })
        .is_err());
    assert!(img
        .set_arrange(RichImageArrange {
            group_id: Some(0),
            ..RichImageArrange::default()
        })
        .is_err());
    assert!(img
        .set_arrange(RichImageArrange {
            group_id: Some(MAX_DOC_OBJECT_GROUP_ID + 1),
            ..RichImageArrange::default()
        })
        .is_err());

    let mut bad_theme = sample_theme();
    bad_theme.colors[0] = "ZZZZZZ".to_string();
    assert!(bad_theme.checked().is_none());

    let mut bad_style_set = sample_theme();
    bad_style_set.style_set = Some("evil".to_string());
    assert!(bad_style_set.checked().is_none());

    let bad_prot = RichDocumentProtection {
        edit: RichEditRestriction::ReadOnly,
        enforcement: true,
        password_hash: Some("bad<xml>".to_string()),
        salt: None,
    };
    assert!(bad_prot.checked().is_none());
}
