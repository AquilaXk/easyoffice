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
    assert_eq!(theme.style_set.as_deref(), Some("modern"));
    assert_eq!(theme.para_spacing.as_deref(), Some("open"));
    assert_eq!(theme.effect.as_deref(), Some("subtle"));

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
    let docx_loss = doc_save_loss(&doc, DocumentFormat::Docx);
    assert_eq!(
        (
            docx_loss.word_features,
            docx_loss.doc_theme,
            docx_loss.doc_protection
        ),
        (0, 0, 0)
    );
    assert!(docx_loss.warnings("DOCX").is_empty());
    for fmt in [
        DocumentFormat::Odt,
        DocumentFormat::Hwpx,
        DocumentFormat::Rtf,
        DocumentFormat::Pdf,
    ] {
        let loss = doc_save_loss(&doc, fmt);
        assert_eq!(
            (loss.word_features, loss.doc_theme, loss.doc_protection),
            (1, 1, 1),
            "format {fmt:?} must warn separately on image arrange, theme, and protection"
        );
        let warnings = loss.warnings("OUT");
        assert!(
            warnings.iter().any(|w| w.contains("그림 배치 1곳")),
            "{fmt:?}: {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("문서 테마 1개")),
            "{fmt:?}: {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("편집 제한 1개")),
            "{fmt:?}: {warnings:?}"
        );
    }

    // Theme + protection alone must NOT produce a misleading "그림 배치" warning.
    let meta_only = RichDocument {
        theme: Some(Box::new(sample_theme())),
        protection: Some(Box::new(RichDocumentProtection {
            edit: RichEditRestriction::ReadOnly,
            enforcement: true,
            password_hash: None,
            salt: None,
        })),
        ..RichDocument::default()
    };
    let meta_loss = doc_save_loss(&meta_only, DocumentFormat::Odt);
    assert_eq!(
        (
            meta_loss.word_features,
            meta_loss.doc_theme,
            meta_loss.doc_protection
        ),
        (0, 1, 1)
    );
    let meta_warnings = meta_loss.warnings("ODT");
    assert!(
        meta_warnings.iter().all(|w| !w.contains("그림 배치")),
        "{meta_warnings:?}"
    );
    assert!(meta_warnings.iter().any(|w| w.contains("문서 테마 1개")));
    assert!(meta_warnings.iter().any(|w| w.contains("편집 제한 1개")));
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

#[test]
fn inline_image_lock_roundtrips_in_docx_and_z_index_roundtrips_in_odt() {
    let mut inline_img = RichImage::new(tiny_png(), "잠긴 인라인").expect("png");
    inline_img
        .set_arrange(RichImageArrange {
            locked: true,
            ..RichImageArrange::default()
        })
        .expect("locked arrange");
    let docx_doc = RichDocument {
        blocks: vec![RichBlock::Image(inline_img)],
        ..RichDocument::default()
    };
    let docx_bytes = UniversalFormatConverter::encode_rich(&docx_doc, DocumentFormat::Docx, None)
        .expect("encode docx");
    let reopened_docx = decode_docx(&docx_bytes);
    let pic = reopened_docx
        .blocks
        .iter()
        .find_map(|b| match b {
            RichBlock::Image(i) => Some(i),
            _ => None,
        })
        .expect("inline image present");
    assert_eq!(pic.layout().wrap, RichImageWrap::Inline);
    assert!(
        pic.arrange().locked,
        "inline image lock must survive DOCX round-trip via a:picLocks"
    );

    let mut odt_img = RichImage::new(tiny_png(), "ODT 순서").expect("png");
    odt_img
        .set_arrange(RichImageArrange {
            z_index: Some(9),
            ..RichImageArrange::default()
        })
        .expect("z arrange");
    let odt_doc = RichDocument {
        blocks: vec![RichBlock::Image(odt_img)],
        ..RichDocument::default()
    };
    assert_eq!(
        doc_save_loss(&odt_doc, DocumentFormat::Odt).word_features,
        0,
        "positive z_index alone is preserved by ODT draw:z-index"
    );
    let odt_bytes = UniversalFormatConverter::encode_rich(&odt_doc, DocumentFormat::Odt, None)
        .expect("encode odt");
    let decoded_odt =
        UniversalFormatConverter::decode_rich(&odt_bytes, Some("z.odt")).expect("decode odt");
    let DecodedContent::Document(reopened_odt) = decoded_odt.content else {
        panic!("expected ODT document");
    };
    let odt_pic = reopened_odt
        .blocks
        .iter()
        .find_map(|b| match b {
            RichBlock::Image(i) => Some(i),
            _ => None,
        })
        .expect("odt image present");
    assert_eq!(odt_pic.arrange().z_index, Some(9));
}

#[test]
fn hostile_docx_relative_height_min_extra_clr_scheme_and_malformed_protection_fail_closed() {
    use easyoffice_formats::{ZipArchiveCodec, ZipArchiveEntry, ZipSecurityPolicy};

    let mut img = RichImage::new(tiny_png(), "overflow").expect("png");
    img.set_layout(RichImageLayout {
        wrap: RichImageWrap::InFront,
        ..RichImageLayout::default()
    })
    .expect("layout");
    let doc = RichDocument {
        blocks: vec![RichBlock::Image(img)],
        theme: Some(Box::new(sample_theme())),
        protection: Some(Box::new(RichDocumentProtection {
            edit: RichEditRestriction::ReadOnly,
            enforcement: true,
            password_hash: Some("a".repeat(64)),
            salt: Some("b".repeat(32)),
        })),
        ..RichDocument::default()
    };
    let base = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None)
        .expect("encode base docx");
    let mut entries: Vec<ZipArchiveEntry> =
        ZipArchiveCodec::unpack(&base, &ZipSecurityPolicy::default()).expect("unpack zip");
    for entry in &mut entries {
        if entry.path == "word/document.xml" {
            let xml = String::from_utf8(entry.data.clone()).expect("utf8");
            entry.data = xml
                .replace(
                    "relativeHeight=\"251658240\"",
                    "relativeHeight=\"-9223372036854775808\"",
                )
                .into_bytes();
        } else if entry.path == "word/theme/theme1.xml" {
            let xml = String::from_utf8(entry.data.clone()).expect("utf8");
            let with_extra = xml
                .replace("<a:ea typeface=\"맑은 고딕\"/>", "<a:ea typeface=\"\"/><a:font script=\"Hang\" typeface=\"맑은 고딕\"/>")
                .replace(
                    "</a:theme>",
                    "<a:extraClrSchemeLst><a:extraClrScheme><a:clrScheme name=\"Trap\"><a:accent1><a:srgbClr val=\"FF0000\"/></a:accent1></a:clrScheme></a:extraClrScheme></a:extraClrSchemeLst></a:theme>",
                );
            entry.data = with_extra.into_bytes();
        } else if entry.path == "word/settings.xml" {
            let xml = String::from_utf8(entry.data.clone()).expect("utf8");
            entry.data = xml.replace(&"a".repeat(64), "bad$invalid").into_bytes();
        }
    }
    let packed: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    let mutated = ZipArchiveCodec::pack(&packed).expect("rewrite zip");
    let reopened = decode_docx(&mutated);

    // i64::MIN relativeHeight must not panic and must yield z_index == None.
    let pic = reopened
        .blocks
        .iter()
        .find_map(|b| match b {
            RichBlock::Image(i) => Some(i),
            _ => None,
        })
        .expect("image decoded without panic");
    assert_eq!(pic.arrange().z_index, None);

    // extraClrSchemeLst must not overwrite primary accent1; Hang script font must resolve.
    let theme = reopened.theme.expect("theme decoded");
    assert_eq!(theme.colors[4], "4F5BD5");
    assert_eq!(theme.major_font, "맑은 고딕");

    // Malformed w:hash must fail closed (None), never downgrade to passwordless protection.
    assert!(reopened.protection.is_none());
}
