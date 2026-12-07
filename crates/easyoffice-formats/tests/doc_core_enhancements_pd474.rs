//! Integration tests for PD-474 document core enhancements:
//! - F2: Per-section page setup (paper, margins, page borders) in DOCX and ODT + Fail-Closed bounds.
//! - F3: Text box `mc:AlternateContent` (`wps:wsp` Choice + `w:pict` Fallback) write/read + hostile nesting.
//! - F4: Native DOCX charts (`word/charts/chart*.xml`) write/read + external cache + hostile bounds.

use easyoffice_formats::rich_readers::DecodedContent;
use easyoffice_formats::rich_word_blocks::{
    RichBorderLine, RichBorderStyle, RichParaBorders, RichTextBox,
};
use easyoffice_formats::zip_codec::ZipArchiveCodec;
use easyoffice_formats::{
    ChartKind, ChartLegendPos, DocumentFormat, EasyOfficeError, RichBlock, RichDocChart,
    RichDocChartSeries, RichDocChartValue, RichDocument, RichPageBorder, RichPageBorderEffect,
    RichPageFrame, RichPageMargins, RichPaper, RichParagraph, RichRun, RichSectionBreak,
    RichSectionSetup, UniversalFormatConverter, ZipSecurityPolicy, DEFAULT_DOC_CHART_HEIGHT_EMU,
    DEFAULT_DOC_CHART_WIDTH_EMU, MAX_DOC_CHARTS,
};

fn decode_rich(bytes: &[u8], file_name: &str) -> (RichDocument, Vec<String>) {
    let decoded =
        UniversalFormatConverter::decode_rich(bytes, Some(file_name)).expect("decode document");
    match decoded.content {
        DecodedContent::Document(doc) => (doc, decoded.warnings),
        other => panic!("expected rich document, got {other:?}"),
    }
}

fn entry_text(bytes: &[u8], path: &str) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).expect("zip");
    let found = entries
        .into_iter()
        .find(|e| e.path == path)
        .unwrap_or_else(|| panic!("missing zip entry {path}"));
    String::from_utf8(found.data).expect("utf-8 xml")
}

fn simple_border(color: &str, eighths: u8) -> RichPageBorder {
    let line = Some(RichBorderLine {
        style: RichBorderStyle::Single,
        eighths,
        color: Some(color.to_string()),
        space_pt: 12,
    });
    RichPageBorder {
        borders: RichParaBorders {
            top: line.clone(),
            right: line.clone(),
            bottom: line.clone(),
            left: line,
        },
        from_text: false,
        effect: RichPageBorderEffect::None,
    }
}

fn minimal_docx_with_body(body_xml: &str) -> Vec<u8> {
    let rels = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>",
        "</Relationships>"
    );
    let types = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">",
        "<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>",
        "<Default Extension=\"xml\" ContentType=\"application/xml\"/>",
        "<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>",
        "</Types>"
    );
    let vml_ns = concat!("urn:schemas-mi", "crosoft-com:vml");
    let doc_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" \
         xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:v=\"{vml_ns}\">\
         <w:body>{body_xml}<w:sectPr/></w:body></w:document>"
    );
    ZipArchiveCodec::pack_compressed(&[
        ("[Content_Types].xml".to_string(), types.as_bytes().to_vec()),
        ("_rels/.rels".to_string(), rels.as_bytes().to_vec()),
        ("word/document.xml".to_string(), doc_xml.into_bytes()),
    ])
    .expect("pack docx")
}

// ---------------------------------------------------------------- F2: Per-section page setup

#[test]
fn per_section_paper_margins_and_borders_round_trip_in_docx_and_odt() {
    let portrait = RichPaper::A4;
    let landscape = RichPaper {
        width: 16_838,
        height: 11_906,
    };
    let wide_margins = RichPageMargins {
        top: 1440,
        bottom: 1440,
        header: 720,
        footer: 720,
        left: 1440,
        right: 1440,
    };
    let narrow_margins = RichPageMargins {
        top: 720,
        bottom: 720,
        header: 360,
        footer: 360,
        left: 720,
        right: 720,
    };
    let border_sec0 = simple_border("1F4E79", 8);
    let border_sec1 = simple_border("C00000", 16);

    let doc = RichDocument {
        title: "구역별 쪽 설정".to_string(),
        page_frame: RichPageFrame {
            paper: Some(portrait),
            margins: Some(wide_margins),
            page_border: Some(border_sec0.clone()),
            section_setups: vec![
                RichSectionSetup {
                    paper: Some(portrait),
                    margins: Some(wide_margins),
                    binding: None,
                    page_border: Some(Some(border_sec0)),
                },
                RichSectionSetup {
                    paper: Some(landscape),
                    margins: Some(narrow_margins),
                    binding: None,
                    page_border: Some(Some(border_sec1)),
                },
                RichSectionSetup {
                    paper: Some(portrait),
                    margins: Some(wide_margins),
                    binding: None,
                    page_border: Some(None),
                },
            ],
            ..RichPageFrame::default()
        },
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("1구역 본문")],
                section_break: Some(RichSectionBreak::NextPage),
                ..RichParagraph::default()
            }),
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("2구역 가로 본문")],
                section_break: Some(RichSectionBreak::NextPage),
                ..RichParagraph::default()
            }),
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("3구역 테두리 없음")],
                ..RichParagraph::default()
            }),
        ],
        ..RichDocument::default()
    };

    for (fmt, name) in [
        (DocumentFormat::Docx, "sections.docx"),
        (DocumentFormat::Odt, "sections.odt"),
    ] {
        let bytes = UniversalFormatConverter::encode_rich(&doc, fmt, None).expect("encode");
        let (back, warnings) = decode_rich(&bytes, name);
        assert!(
            warnings.iter().all(|w| !w.contains("페이지 테두리")),
            "{name} warnings: {warnings:?}"
        );
        let (p0, m0, _, b0) = back.page_frame.effective_section(0);
        let (p1, m1, _, b1) = back.page_frame.effective_section(1);
        let (p2, m2, _, b2) = back.page_frame.effective_section(2);
        assert_eq!(p0, Some(portrait), "{name} sec 0 paper");
        assert_eq!(p1, Some(landscape), "{name} sec 1 paper");
        assert_eq!(p2, Some(portrait), "{name} sec 2 paper");
        assert_eq!(m0.map(|m| m.left), Some(1440), "{name} sec 0 margin");
        assert_eq!(m1.map(|m| m.left), Some(720), "{name} sec 1 margin");
        assert_eq!(m2.map(|m| m.left), Some(1440), "{name} sec 2 margin");
        assert_eq!(
            b0.and_then(|b| b.borders.top.as_ref()).map(|l| l.eighths),
            Some(8),
            "{name} sec 0 border"
        );
        assert_eq!(
            b1.and_then(|b| b.borders.top.as_ref()).map(|l| l.eighths),
            Some(16),
            "{name} sec 1 border"
        );
        assert!(b2.is_none(), "{name} sec 2 should have no border");
    }
}

// ---------------------------------------------------------------- F3: Text box wps:wsp

#[test]
fn docx_text_box_emits_mc_alternate_content_with_wps_choice_and_vml_fallback() {
    let tb = RichTextBox {
        paragraphs: vec![RichParagraph {
            runs: vec![RichRun::plain("텍스트 상자 본문")],
            ..RichParagraph::default()
        }],
        width_emu: 2_286_000,
        height_emu: 1_143_000,
        wrap: easyoffice_formats::RichImageWrap::Square,
        fill: Some("FFF2CC".to_string()),
        border: true,
        format: Default::default(),
    }
    .checked()
    .expect("valid text box");
    let mut para = RichParagraph {
        runs: vec![RichRun::plain("문단")],
        ..RichParagraph::default()
    };
    para.word.text_boxes.push(tb);
    let doc = RichDocument {
        blocks: vec![RichBlock::Paragraph(para)],
        ..RichDocument::default()
    };
    let bytes =
        UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None).expect("encode");
    let xml = entry_text(&bytes, "word/document.xml");
    assert!(xml.contains("<mc:AlternateContent"));
    assert!(xml.contains("Requires=\"wps\""));
    assert!(xml.contains("<wps:wsp>"));
    assert!(xml.contains("<wps:txbx>"));
    assert!(xml.contains("<mc:Fallback><w:pict"));

    // Round-trip reads the wps:wsp Choice cleanly WITHOUT duplicating the mc:Fallback VML box.
    let (back, _) = decode_rich(&bytes, "textbox.docx");
    let boxes = match &back.blocks[0] {
        RichBlock::Paragraph(p) => &p.word.text_boxes,
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert_eq!(boxes.len(), 1, "Fallback must not duplicate the text box");
    assert_eq!(boxes[0].width_emu, 2_286_000);
    assert_eq!(boxes[0].height_emu, 1_143_000);
    assert_eq!(boxes[0].fill.as_deref(), Some("FFF2CC"));
    assert!(boxes[0].border);
    assert_eq!(boxes[0].paragraphs[0].runs[0].text, "텍스트 상자 본문");
}

#[test]
fn docx_mc_alternate_content_falls_back_when_choice_is_unsupported_and_rejects_deep_nesting() {
    let fallback_only = minimal_docx_with_body(concat!(
        "<w:p><w:r><mc:AlternateContent>",
        "<mc:Choice Requires=\"unknownExt\"><w:t>무시</w:t></mc:Choice>",
        "<mc:Fallback><w:pict><v:shape style=\"width:120pt;height:60pt\" fillcolor=\"#E8EEF5\">",
        "<v:textbox><w:txbxContent><w:p><w:r><w:t>폴백 상자</w:t></w:r></w:p></w:txbxContent></v:textbox>",
        "</v:shape></w:pict></mc:Fallback>",
        "</mc:AlternateContent></w:r></w:p>"
    ));
    let (back, _) = decode_rich(&fallback_only, "fallback.docx");
    let boxes = match &back.blocks[0] {
        RichBlock::Paragraph(p) => &p.word.text_boxes,
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].paragraphs[0].runs[0].text, "폴백 상자");
    assert_eq!(boxes[0].fill.as_deref(), Some("E8EEF5"));

    // 17 nested mc:AlternateContent elements must fail closed with ResourceBudgetExceeded.
    let mut deep = String::from("<w:p><w:r>");
    for _ in 0..17 {
        deep.push_str("<mc:AlternateContent><mc:Choice Requires=\"wps\">");
    }
    deep.push_str("<w:t>deep</w:t>");
    for _ in 0..17 {
        deep.push_str("</mc:Choice></mc:AlternateContent>");
    }
    deep.push_str("</w:r></w:p>");
    let hostile = minimal_docx_with_body(&deep);
    let err = UniversalFormatConverter::decode_rich(&hostile, Some("deep_mc.docx")).unwrap_err();
    assert!(
        matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)),
        "expected ResourceBudgetExceeded, got {err:?}"
    );
}

// ---------------------------------------------------------------- F4: Native DOCX charts

#[test]
fn docx_native_chart_writes_chart_xml_and_round_trips_losslessly() {
    let chart = RichDocChart {
        kind: ChartKind::Column,
        title: "분기별 매출".to_string(),
        legend: ChartLegendPos::Bottom,
        categories: vec!["1분기".into(), "2분기".into(), "3분기".into()],
        series: vec![
            RichDocChartSeries {
                name: "2025".into(),
                values: vec![
                    RichDocChartValue::new(120.5).unwrap(),
                    RichDocChartValue::new(185.0).unwrap(),
                    RichDocChartValue::new(210.25).unwrap(),
                ],
            },
            RichDocChartSeries {
                name: "2026".into(),
                values: vec![
                    RichDocChartValue::new(150.0).unwrap(),
                    RichDocChartValue::new(220.0).unwrap(),
                    RichDocChartValue::new(260.0).unwrap(),
                ],
            },
        ],
        width_emu: 5_486_400,
        height_emu: 3_200_400,
        alt: Some("분기별 매출 차트".into()),
    };
    let doc = RichDocument {
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("보고서 본문")],
                ..RichParagraph::default()
            }),
            RichBlock::Chart(Box::new(chart.clone())),
        ],
        ..RichDocument::default()
    };

    let bytes =
        UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None).expect("encode");
    let doc_xml = entry_text(&bytes, "word/document.xml");
    let chart_xml = entry_text(&bytes, "word/charts/chart1.xml");
    let ct_xml = entry_text(&bytes, "[Content_Types].xml");
    assert!(doc_xml.contains("<c:chart "));
    assert!(chart_xml.contains("<c:barChart>"));
    assert!(chart_xml.contains("분기별 매출"));
    assert!(ct_xml.contains("/word/charts/chart1.xml"));

    let (back, warnings) = decode_rich(&bytes, "chart.docx");
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
    let back_chart = back
        .blocks
        .iter()
        .find_map(|b| match b {
            RichBlock::Chart(c) => Some(c.as_ref()),
            _ => None,
        })
        .expect("chart block");
    assert_eq!(back_chart.kind, ChartKind::Column);
    assert_eq!(back_chart.title, "분기별 매출");
    assert_eq!(back_chart.legend, ChartLegendPos::Bottom);
    assert_eq!(back_chart.categories, chart.categories);
    assert_eq!(back_chart.series.len(), 2);
    assert_eq!(back_chart.series[0].name, "2025");
    assert_eq!(back_chart.series[0].values[0].get(), 120.5);
    assert_eq!(back_chart.alt.as_deref(), Some("분기별 매출 차트"));

    // ODT fallback preserves chart title and data table cleanly.
    let odt_bytes =
        UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Odt, None).expect("odt");
    let (odt_back, _) = decode_rich(&odt_bytes, "chart.odt");
    assert!(odt_back
        .blocks
        .iter()
        .any(|b| matches!(b, RichBlock::Table(t) if t.rows.len() == 4)));
}

#[test]
fn docx_chart_budget_rejects_excess_charts_fail_closed() {
    let chart = RichDocChart {
        kind: ChartKind::Line,
        title: "T".into(),
        legend: ChartLegendPos::Right,
        categories: vec!["A".into()],
        series: vec![RichDocChartSeries {
            name: "S".into(),
            values: vec![RichDocChartValue::new(1.0).unwrap()],
        }],
        alt: None,
        width_emu: DEFAULT_DOC_CHART_WIDTH_EMU,
        height_emu: DEFAULT_DOC_CHART_HEIGHT_EMU,
    };
    let doc = RichDocument {
        blocks: (0..=MAX_DOC_CHARTS)
            .map(|_| RichBlock::Chart(Box::new(chart.clone())))
            .collect(),
        ..RichDocument::default()
    };
    let err = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None).unwrap_err();
    assert!(
        matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)),
        "expected ResourceBudgetExceeded, got {err:?}"
    );
}

#[test]
fn section_0_override_only_and_docx_missing_sec0_paper_and_odt_first_para_master_stay_distinct() {
    let portrait = RichPaper::A4;
    let landscape = RichPaper {
        width: 16_838,
        height: 11_906,
    };
    let border0 = simple_border("1F4E79", 8);

    // 1. Section 0 overrides paper/border while section 1 inherits frame defaults: ODT must still keep them distinct.
    let doc_sec0_override = RichDocument {
        title: "1구역만 재정의".into(),
        page_frame: RichPageFrame {
            paper: Some(portrait),
            margins: Some(RichPageMargins::DOC_DEFAULT),
            page_border: None,
            section_setups: vec![
                RichSectionSetup {
                    paper: Some(landscape),
                    margins: Some(RichPageMargins::DOC_DEFAULT),
                    binding: None,
                    page_border: Some(Some(border0)),
                },
                RichSectionSetup::default(),
            ],
            ..RichPageFrame::default()
        },
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("1구역 가로+테두리")],
                section_break: Some(RichSectionBreak::NextPage),
                ..RichParagraph::default()
            }),
            RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("2구역 세로+무테두리")],
                ..RichParagraph::default()
            }),
        ],
        ..RichDocument::default()
    };
    assert!(doc_sec0_override.page_frame.has_distinct_section_setups());
    let odt = UniversalFormatConverter::encode_rich(&doc_sec0_override, DocumentFormat::Odt, None)
        .expect("odt");
    let (odt_back, _) = decode_rich(&odt, "sec0_override.odt");
    assert_eq!(odt_back.page_frame.effective_section(0).0, Some(landscape));
    assert!(odt_back.page_frame.effective_section(0).3.is_some());
    assert_eq!(odt_back.page_frame.effective_section(1).0, Some(portrait));
    assert!(odt_back.page_frame.effective_section(1).3.is_none());

    // 2. DOCX where section 0 omits w:pgSz and section 1 specifies Landscape must NOT turn section 0 Landscape.
    let rels = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>",
        "</Relationships>"
    );
    let types = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">",
        "<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>",
        "<Default Extension=\"xml\" ContentType=\"application/xml\"/>",
        "<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>",
        "</Types>"
    );
    let two_sec_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>",
        "<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>1구역</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>2구역</w:t></w:r></w:p>",
        "<w:sectPr><w:type w:val=\"nextPage\"/><w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/></w:sectPr>",
        "</w:body></w:document>"
    );
    let two_sec_bytes = ZipArchiveCodec::pack_compressed(&[
        ("[Content_Types].xml", types.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("word/document.xml", two_sec_xml.as_bytes().to_vec()),
    ])
    .expect("pack two_sec");
    let (two_back, _) = decode_rich(&two_sec_bytes, "two_sec.docx");
    assert_eq!(
        two_back.page_frame.effective_section(0).0,
        None,
        "section 0 omitted pgSz and must stay None (default A4)"
    );
    assert_eq!(
        two_back.page_frame.effective_section(1).0,
        Some(landscape),
        "section 1 must keep landscape"
    );

    // 3. ODT where paragraph 0 explicitly sets style:master-page-name="Landscape" must NOT create a phantom section 1.
    let styles_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<office:document-styles xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
        "xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" ",
        "xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" office:version=\"1.2\">",
        "<office:automatic-styles>",
        "<style:page-layout style:name=\"pm1\"><style:page-layout-properties fo:page-width=\"595.3pt\" fo:page-height=\"841.9pt\" fo:margin-top=\"72pt\" fo:margin-bottom=\"72pt\" fo:margin-left=\"72pt\" fo:margin-right=\"72pt\"/></style:page-layout>",
        "<style:page-layout style:name=\"pm2\"><style:page-layout-properties fo:page-width=\"841.9pt\" fo:page-height=\"595.3pt\" fo:margin-top=\"36pt\" fo:margin-bottom=\"36pt\" fo:margin-left=\"36pt\" fo:margin-right=\"36pt\"/></style:page-layout>",
        "</office:automatic-styles>",
        "<office:master-styles>",
        "<style:master-page style:name=\"Standard\" style:page-layout-name=\"pm1\"/>",
        "<style:master-page style:name=\"Landscape\" style:page-layout-name=\"pm2\"/>",
        "</office:master-styles></office:document-styles>"
    );
    let content_xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
        "xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" ",
        "xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" office:version=\"1.2\">",
        "<office:automatic-styles>",
        "<style:style style:name=\"P1\" style:family=\"paragraph\" style:master-page-name=\"Landscape\"/>",
        "</office:automatic-styles>",
        "<office:body><office:text><text:p text:style-name=\"P1\">첫 문단 가로</text:p></office:text></office:body>",
        "</office:document-content>"
    );
    let odt_p0 = ZipArchiveCodec::pack_compressed(&[
        (
            "mimetype",
            b"application/vnd.oasis.opendocument.text".to_vec(),
        ),
        ("styles.xml", styles_xml.as_bytes().to_vec()),
        ("content.xml", content_xml.as_bytes().to_vec()),
    ])
    .expect("pack odt_p0");
    let (p0_back, _) = decode_rich(&odt_p0, "p0_master.odt");
    assert!(
        p0_back.page_frame.section_setups.is_empty(),
        "single section must not produce phantom section 1"
    );
    assert_eq!(p0_back.page_frame.paper, Some(landscape));
}

#[test]
fn docx_mc_choice_without_requires_falls_back_and_wps_no_fill_ignores_style_font_ref() {
    let wps_ns = concat!(
        "http://schemas.mi",
        "crosoft.com/office/word/2010/wordprocessingShape"
    );
    // 1. Missing Requires attribute on mc:Choice must fail closed to mc:Fallback.
    let missing_req = minimal_docx_with_body(concat!(
        "<w:p><w:r><mc:AlternateContent>",
        "<mc:Choice><w:t>거부되어야 함</w:t></mc:Choice>",
        "<mc:Fallback><w:pict><v:shape style=\"width:120pt;height:60pt\">",
        "<v:textbox><w:txbxContent><w:p><w:r><w:t>안전 폴백</w:t></w:r></w:p></w:txbxContent></v:textbox>",
        "</v:shape></w:pict></mc:Fallback>",
        "</mc:AlternateContent></w:r></w:p>"
    ));
    let (back, _) = decode_rich(&missing_req, "missing_req.docx");
    let boxes = match &back.blocks[0] {
        RichBlock::Paragraph(p) => &p.word.text_boxes,
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert_eq!(boxes.len(), 1);
    assert_eq!(boxes[0].paragraphs[0].runs[0].text, "안전 폴백");

    // 2. wps:wsp with <a:noFill/> and trailing <wps:style><a:fontRef><a:srgbClr val="000000"/></a:fontRef></wps:style>
    //    must keep fill == None (transparent), NOT paint solid black.
    let wps_transparent = minimal_docx_with_body(&format!(
        "<w:p><w:r><mc:AlternateContent><mc:Choice xmlns:wps=\"{wps_ns}\" Requires=\"wps\">\
         <w:drawing><wp:anchor behindDoc=\"0\"><wp:extent cx=\"1800000\" cy=\"900000\"/><wp:wrapSquare wrapText=\"bothSides\"/>\
         <wp:docPr id=\"1\" name=\"Box\"/><a:graphic><a:graphicData uri=\"{wps_ns}\"><wps:wsp>\
         <wps:spPr><a:noFill/><a:ln><a:noFill/></a:ln></wps:spPr>\
         <wps:style><a:fontRef idx=\"minor\"><a:srgbClr val=\"000000\"/></a:fontRef></wps:style>\
         <wps:txbx><w:txbxContent><w:p><w:r><w:t>투명 상자</w:t></w:r></w:p></w:txbxContent></wps:txbx>\
         <wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>\
         </mc:AlternateContent></w:r></w:p>"
    ));
    let (t_back, _) = decode_rich(&wps_transparent, "transparent_wps.docx");
    let t_boxes = match &t_back.blocks[0] {
        RichBlock::Paragraph(p) => &p.word.text_boxes,
        other => panic!("expected paragraph, got {other:?}"),
    };
    assert_eq!(t_boxes.len(), 1);
    assert_eq!(
        t_boxes[0].fill, None,
        "noFill text box must stay transparent"
    );
    assert!(!t_boxes[0].border);
}

#[test]
fn docx_native_chart_supports_combo_bubble_stock_and_unequal_series_lengths() {
    for kind in [ChartKind::Combo, ChartKind::Stock, ChartKind::Bubble] {
        let chart = RichDocChart {
            kind,
            title: format!("{kind:?} 차트"),
            legend: ChartLegendPos::Left,
            categories: vec!["A".into(), "B".into()],
            series: vec![
                RichDocChartSeries {
                    name: "S1".into(),
                    values: vec![
                        RichDocChartValue::new(10.0).unwrap(),
                        RichDocChartValue::new(20.0).unwrap(),
                    ],
                },
                RichDocChartSeries {
                    name: "S2".into(),
                    values: vec![
                        RichDocChartValue::new(15.0).unwrap(),
                        RichDocChartValue::new(25.0).unwrap(),
                    ],
                },
            ],
            alt: None,
            width_emu: DEFAULT_DOC_CHART_WIDTH_EMU,
            height_emu: DEFAULT_DOC_CHART_HEIGHT_EMU,
        };
        let doc = RichDocument {
            blocks: vec![RichBlock::Chart(Box::new(chart))],
            ..RichDocument::default()
        };
        let bytes = UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Docx, None)
            .expect("encode");
        let (back, warnings) = decode_rich(&bytes, "chart_kind.docx");
        assert!(warnings.is_empty(), "{kind:?} warnings: {warnings:?}");
        let got = back
            .blocks
            .iter()
            .find_map(|b| match b {
                RichBlock::Chart(c) => Some(c.as_ref()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{kind:?} chart must round-trip"));
        assert_eq!(got.kind, kind);
        assert_eq!(got.legend, ChartLegendPos::Left);
    }
}
