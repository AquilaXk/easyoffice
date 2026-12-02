use easyoffice_formats::{
    pack_dotx_rich, DecodedContent, DocumentFormat, RichBlock, RichDocument, RichFormControl,
    RichParagraph, RichRun, UniversalFormatConverter, ZipArchiveCodec, ZipSecurityPolicy,
    MAX_FORM_DROPDOWN_OPTIONS,
};

#[test]
fn dotx_template_writes_template_content_type_and_decodes_cleanly() {
    let doc = RichDocument {
        title: "보고서 서식".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            heading_level: 1,
            runs: vec![RichRun {
                text: "업무 보고서".to_string(),
                bold: true,
                ..RichRun::default()
            }],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    let dotx = pack_dotx_rich(&doc).expect("pack dotx");
    let entries = ZipArchiveCodec::unpack(&dotx, &ZipSecurityPolicy::default()).expect("unpack");
    let ct = entries
        .iter()
        .find(|e| e.path == "[Content_Types].xml")
        .expect("content types");
    let ct_xml = String::from_utf8_lossy(&ct.data);
    assert!(
        ct_xml.contains("wordprocessingml.template.main+xml"),
        "expected template main content type: {ct_xml}"
    );
    assert!(!ct_xml.contains("wordprocessingml.document.main+xml"));

    let decoded = UniversalFormatConverter::decode_rich(&dotx, Some("report.dotx")).expect("read");
    assert_eq!(decoded.format, DocumentFormat::Docx);
    let DecodedContent::Document(out) = decoded.content else {
        panic!("expected document");
    };
    assert_eq!(out.blocks.len(), 1);
}

#[test]
fn docx_form_controls_checkbox_dropdown_and_text_roundtrip() {
    let controls = [
        RichFormControl::CheckBox {
            name: "AgreeCheck".to_string(),
            checked: true,
            label: "개인정보 동의".to_string(),
        },
        RichFormControl::DropDown {
            name: "StatusList".to_string(),
            options: vec!["승인".to_string(), "보류".to_string(), "반려".to_string()],
            selected: 1,
        },
        RichFormControl::TextInput {
            name: "ApplicantName".to_string(),
            value: "홍길동".to_string(),
            default_text: "성명".to_string(),
        },
    ];
    let doc = RichDocument {
        title: "양식 문서".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: controls
                .iter()
                .map(|c| RichRun {
                    text: c.display_text(),
                    form_control: Some(Box::new(c.clone())),
                    ..RichRun::default()
                })
                .collect(),
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    let docx = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None)
        .expect("encode docx");
    let decoded = UniversalFormatConverter::decode_rich(&docx, Some("form.docx")).expect("decode");
    let DecodedContent::Document(out) = decoded.content else {
        panic!("expected document");
    };
    let RichBlock::Paragraph(p) = &out.blocks[0] else {
        panic!("expected paragraph");
    };
    let back: Vec<&RichFormControl> = p
        .runs
        .iter()
        .filter_map(|r| r.form_control.as_deref())
        .collect();
    assert_eq!(back.len(), 3);
    assert_eq!(back[0], &controls[0]);
    assert_eq!(back[1], &controls[1]);
    assert_eq!(back[2], &controls[2]);
}

#[test]
fn hostile_form_control_bounds_fail_closed() {
    let over_opts = RichFormControl::DropDown {
        name: "BigList".to_string(),
        options: (0..=MAX_FORM_DROPDOWN_OPTIONS)
            .map(|i| format!("항목{i}"))
            .collect(),
        selected: 0,
    };
    assert!(over_opts.checked().is_none());

    let bad_name = RichFormControl::CheckBox {
        name: "bad\0name".to_string(),
        checked: false,
        label: "ok".to_string(),
    };
    assert!(bad_name.checked().is_none());
}
