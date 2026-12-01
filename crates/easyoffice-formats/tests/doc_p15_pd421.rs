//! Regression and adversarial tests for P1.5 (`PD-421`):
//! - Automatic hyphenation (`RichHyphenation`) round-trip in DOCX (`word/settings.xml`) and ODT (`styles.xml`) + bounds.
//! - ODT & HWPX coded fields (`DATE`, `TIME`, `REF`, `PAGEREF`, `SEQ`), named bookmarks, and repeated table header rows.
//! - Hostile/malformed field injection and bookmark cap enforcement (`Fail-Closed`).

use easyoffice_formats::rich_word_features::{
    MAX_BOOKMARKS, MAX_HYPHEN_LIMIT, MAX_HYPHEN_ZONE_TWIPS,
};
use easyoffice_formats::{
    doc_save_loss, DecodedContent, DocumentFormat, RichBlock, RichDocument, RichHyphenation,
    RichParagraph, RichRun, RichTable, UniversalFormatConverter, ZipArchiveCodec,
    ZipSecurityPolicy,
};

fn encode(doc: &RichDocument, format: DocumentFormat) -> Vec<u8> {
    UniversalFormatConverter::encode_rich(doc, format, None).expect("encode_rich")
}

fn decode(bytes: &[u8], file_name: &str) -> RichDocument {
    let decoded = UniversalFormatConverter::decode_rich(bytes, Some(file_name)).expect("decode");
    match decoded.content {
        DecodedContent::Document(doc) => doc,
        other => panic!("expected Document, got {other:?}"),
    }
}

fn zip_part(bytes: &[u8], path: &str) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let entry = entries
        .iter()
        .find(|e| e.path == path)
        .unwrap_or_else(|| panic!("missing part {path}"));
    String::from_utf8(entry.data.clone()).expect("utf8")
}

#[test]
fn hyphenation_round_trips_in_docx_and_odt_and_ignores_hostile_bounds() {
    let mut doc = RichDocument {
        title: "하이픈 문서".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun::plain("Internationalization hyphenation test.")],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    let hyp = RichHyphenation {
        auto: true,
        caps: false,
        zone_twips: Some(420),
        limit: Some(3),
    };
    doc.page_frame.hyphenation = Some(hyp);

    // DOCX round-trip + schema order in word/settings.xml
    let docx = encode(&doc, DocumentFormat::Docx);
    let settings = zip_part(&docx, "word/settings.xml");
    let pos_tab = settings.find("<w:defaultTabStop").expect("defaultTabStop");
    let pos_auto = settings
        .find("<w:autoHyphenation/>")
        .expect("autoHyphenation");
    let pos_lim = settings
        .find("<w:consecutiveHyphenLimit w:val=\"3\"/>")
        .expect("consecutiveHyphenLimit");
    let pos_zone = settings
        .find("<w:hyphenationZone w:val=\"420\"/>")
        .expect("hyphenationZone");
    let pos_caps = settings
        .find("<w:doNotHyphenateCaps/>")
        .expect("doNotHyphenateCaps");
    assert!(pos_tab < pos_auto && pos_auto < pos_lim && pos_lim < pos_zone && pos_zone < pos_caps);

    let back_docx = decode(&docx, "hyp.docx");
    assert_eq!(back_docx.page_frame.hyphenation, Some(hyp));

    // ODT round-trip (fo:hyphenate + fo:hyphenation-ladder-count in styles.xml)
    let odt = encode(&doc, DocumentFormat::Odt);
    let styles = zip_part(&odt, "styles.xml");
    assert!(styles.contains("fo:hyphenate=\"true\""));
    assert!(styles.contains("fo:hyphenation-ladder-count=\"3\""));
    let back_odt = decode(&odt, "hyp.odt");
    assert_eq!(
        back_odt.page_frame.hyphenation,
        Some(RichHyphenation {
            auto: true,
            caps: true,
            zone_twips: None,
            limit: Some(3),
        })
    );

    // Bounds check on model
    assert!(RichHyphenation {
        auto: true,
        caps: true,
        zone_twips: Some(0),
        limit: None,
    }
    .checked()
    .is_none());
    assert!(RichHyphenation {
        auto: true,
        caps: true,
        zone_twips: Some(MAX_HYPHEN_ZONE_TWIPS + 1),
        limit: None,
    }
    .checked()
    .is_none());
    assert!(RichHyphenation {
        auto: true,
        caps: true,
        zone_twips: None,
        limit: Some(MAX_HYPHEN_LIMIT + 1),
    }
    .checked()
    .is_none());

    // Save loss: DOCX and ODT preserve hyphenation; HWPX and RTF count it as lost.
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Docx).word_features, 0);
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Odt).word_features, 0);
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Hwpx).word_features, 1);
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Rtf).word_features, 1);
}

#[test]
fn odt_and_hwpx_round_trip_fields_bookmarks_and_table_header_rows() {
    let mut table = RichTable::new(vec![
        vec!["항목".to_string(), "값".to_string()],
        vec!["세부".to_string(), "단위".to_string()],
        vec!["매출".to_string(), "100".to_string()],
    ]);
    table.header_rows = 2;

    let doc = RichDocument {
        title: "교차 포맷 문서".to_string(),
        blocks: vec![
            RichBlock::Paragraph(RichParagraph {
                runs: vec![
                    RichRun {
                        text: "도입".to_string(),
                        bookmark_start: Some("sec_intro".to_string()),
                        bookmark_end: Some("sec_intro".to_string()),
                        ..RichRun::default()
                    },
                    RichRun::plain(" / 날짜 "),
                    RichRun {
                        text: "2026-12-02".to_string(),
                        field_code: Some("DATE".to_string()),
                        ..RichRun::default()
                    },
                    RichRun::plain(" / 시각 "),
                    RichRun {
                        text: "09:30".to_string(),
                        field_code: Some("TIME".to_string()),
                        ..RichRun::default()
                    },
                    RichRun::plain(" / 참조 "),
                    RichRun {
                        text: "도입".to_string(),
                        field_code: Some("REF sec_intro".to_string()),
                        ..RichRun::default()
                    },
                    RichRun::plain(" / 페이지 "),
                    RichRun {
                        text: "1".to_string(),
                        field_code: Some("PAGEREF sec_intro".to_string()),
                        ..RichRun::default()
                    },
                    RichRun::plain(" / 번호 "),
                    RichRun {
                        text: "1".to_string(),
                        field_code: Some("SEQ 그림".to_string()),
                        ..RichRun::default()
                    },
                ],
                ..RichParagraph::default()
            }),
            RichBlock::Table(table),
        ],
        ..RichDocument::default()
    };

    // ODT
    let odt_bytes = encode(&doc, DocumentFormat::Odt);
    let odt_xml = zip_part(&odt_bytes, "content.xml");
    assert!(odt_xml.contains("<table:table-header-rows>"));
    assert!(odt_xml.contains("<text:bookmark-start text:name=\"sec_intro\"/>"));
    assert!(odt_xml.contains("<text:date "));
    assert!(odt_xml.contains("<text:time "));
    assert!(odt_xml.contains("text:ref-name=\"sec_intro\""));
    assert!(odt_xml.contains("<text:sequence text:name=\"그림\">"));

    let odt_back = decode(&odt_bytes, "p15.odt");
    let RichBlock::Paragraph(op) = &odt_back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert!(op
        .runs
        .iter()
        .any(|r| r.bookmark_start.as_deref() == Some("sec_intro")
            && r.bookmark_end.as_deref() == Some("sec_intro")));
    let odt_codes: Vec<&str> = op
        .runs
        .iter()
        .filter_map(|r| r.field_code.as_deref())
        .collect();
    assert_eq!(
        odt_codes,
        vec![
            "DATE",
            "TIME",
            "REF sec_intro",
            "PAGEREF sec_intro",
            "SEQ 그림"
        ]
    );
    let RichBlock::Table(ot) = &odt_back.blocks[1] else {
        panic!("expected table");
    };
    assert_eq!(ot.header_rows, 2);

    // HWPX
    let hwpx_bytes = encode(&doc, DocumentFormat::Hwpx);
    let sec_xml = zip_part(&hwpx_bytes, "Contents/section0.xml");
    assert!(sec_xml.contains("type=\"BOOKMARK\" name=\"sec_intro\""));
    assert!(sec_xml.contains("type=\"DATE\""));
    assert!(sec_xml.contains("type=\"CROSSREF\""));
    assert!(sec_xml.contains("type=\"FORMULA\""));
    assert!(!sec_xml.contains("type=\"TIME\"")); // OWPML forbids non-enum TIME

    let hwpx_back = decode(&hwpx_bytes, "p15.hwpx");
    let RichBlock::Paragraph(hp) = &hwpx_back.blocks[0] else {
        panic!("expected paragraph");
    };
    assert!(hp
        .runs
        .iter()
        .any(|r| r.bookmark_start.as_deref() == Some("sec_intro")
            && r.bookmark_end.as_deref() == Some("sec_intro")));
    let hwpx_codes: Vec<&str> = hp
        .runs
        .iter()
        .filter_map(|r| r.field_code.as_deref())
        .collect();
    assert_eq!(
        hwpx_codes,
        vec![
            "DATE",
            "TIME",
            "REF sec_intro",
            "PAGEREF sec_intro",
            "SEQ 그림"
        ]
    );
    let RichBlock::Table(ht) = &hwpx_back.blocks[1] else {
        panic!("expected table");
    };
    assert_eq!(ht.header_rows, 2);

    // Non-header multi-row table keeps header_rows = 0 across both ODT and HWPX round-trips.
    let plain_tbl_doc = RichDocument {
        title: "일반 표".to_string(),
        blocks: vec![RichBlock::Table(RichTable::new(vec![
            vec!["A".to_string(), "B".to_string()],
            vec!["1".to_string(), "2".to_string()],
        ]))],
        ..RichDocument::default()
    };
    for (fmt, fname) in [
        (DocumentFormat::Odt, "plain_tbl.odt"),
        (DocumentFormat::Hwpx, "plain_tbl.hwpx"),
    ] {
        let back = decode(&encode(&plain_tbl_doc, fmt), fname);
        let RichBlock::Table(t) = &back.blocks[0] else {
            panic!("expected table");
        };
        assert_eq!(t.header_rows, 0, "{fmt:?} must keep header_rows=0");
    }

    // Save loss is 0 for DOCX, ODT, and HWPX when only fields/bookmarks/header rows are used.
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Docx).word_features, 0);
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Odt).word_features, 0);
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Hwpx).word_features, 0);
    assert_eq!(doc_save_loss(&doc, DocumentFormat::Rtf).word_features, 7);
}

#[test]
fn hostile_fields_and_excess_bookmarks_are_dropped_in_odt_and_hwpx() {
    let mut runs = vec![
        RichRun {
            text: "evil".to_string(),
            field_code: Some("DDEAUTO cmd calc".to_string()),
            ..RichRun::default()
        },
        RichRun {
            text: "badbm".to_string(),
            bookmark_start: Some("1invalid-name".to_string()),
            bookmark_end: Some("1invalid-name".to_string()),
            ..RichRun::default()
        },
    ];
    for idx in 0..(MAX_BOOKMARKS + 50) {
        runs.push(RichRun {
            text: "x".to_string(),
            bookmark_start: Some(format!("bm_{idx}")),
            bookmark_end: Some(format!("bm_{idx}")),
            ..RichRun::default()
        });
    }
    let doc = RichDocument {
        title: "악의 입력".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs,
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };

    for (fmt, name) in [
        (DocumentFormat::Odt, "hostile.odt"),
        (DocumentFormat::Hwpx, "hostile.hwpx"),
    ] {
        let bytes = encode(&doc, fmt);
        let back = decode(&bytes, name);
        let RichBlock::Paragraph(p) = &back.blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(p.runs.iter().all(|r| r.field_code.is_none()), "{fmt:?}");
        let kept = p.runs.iter().filter(|r| r.bookmark_start.is_some()).count();
        assert_eq!(kept, MAX_BOOKMARKS, "{fmt:?}");
    }
}

#[test]
fn hwpx_unknown_field_end_keeps_open_hyperlink_and_consecutive_bookmarks_survive_odt_and_hwpx() {
    // 1) Consecutive bookmark starts before the same text must preserve BOTH bookmarks.
    let bm_doc = RichDocument {
        title: "연속 책갈피".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![
                RichRun {
                    bookmark_start: Some("BmFirst".to_string()),
                    ..RichRun::default()
                },
                RichRun {
                    text: "본문".to_string(),
                    bookmark_start: Some("BmSecond".to_string()),
                    bookmark_end: Some("BmSecond".to_string()),
                    ..RichRun::default()
                },
                RichRun {
                    bookmark_end: Some("BmFirst".to_string()),
                    ..RichRun::default()
                },
            ],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    for (fmt, name) in [
        (DocumentFormat::Odt, "multi_bm.odt"),
        (DocumentFormat::Hwpx, "multi_bm.hwpx"),
    ] {
        let back = decode(&encode(&bm_doc, fmt), name);
        let RichBlock::Paragraph(p) = &back.blocks[0] else {
            panic!("expected paragraph");
        };
        let starts: Vec<&str> = p
            .runs
            .iter()
            .filter_map(|r| r.bookmark_start.as_deref())
            .collect();
        assert!(
            starts.contains(&"BmFirst") && starts.contains(&"BmSecond"),
            "{fmt:?} dropped consecutive bookmark start: {starts:?}"
        );
    }

    // 2) An HWPX unknown <hp:fieldEnd beginIDRef="99"/> inside an open HYPERLINK (id="1")
    //    must NOT terminate the enclosing hyperlink prematurely.
    let link_doc = RichDocument {
        title: "링크".to_string(),
        blocks: vec![RichBlock::Paragraph(RichParagraph {
            runs: vec![RichRun {
                text: "앞부분".to_string(),
                link: Some("https://example.org".to_string()),
                ..RichRun::default()
            }],
            ..RichParagraph::default()
        })],
        ..RichDocument::default()
    };
    let hwpx = encode(&link_doc, DocumentFormat::Hwpx);
    let mut entries = ZipArchiveCodec::unpack(&hwpx, &ZipSecurityPolicy::default()).unwrap();
    for entry in &mut entries {
        if entry.path == "Contents/section0.xml" {
            let xml = String::from_utf8(entry.data.clone()).unwrap();
            let patched = xml.replace(
                "<hp:t>앞부분</hp:t>",
                "<hp:t>앞부분</hp:t></hp:run><hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldBegin id=\"99\" type=\"MEMO\" name=\"\" editable=\"0\" dirty=\"0\"/></hp:ctrl></hp:run><hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldEnd beginIDRef=\"99\"/></hp:ctrl></hp:run><hp:run charPrIDRef=\"0\"><hp:t>뒷부분</hp:t>",
            );
            assert_ne!(patched, xml, "expected target run in section0.xml");
            entry.data = patched.into_bytes();
        }
    }
    let pairs: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    let patched_hwpx = ZipArchiveCodec::pack_compressed(&pairs).unwrap();
    let back = decode(&patched_hwpx, "nested_field.hwpx");
    let RichBlock::Paragraph(p) = &back.blocks[0] else {
        panic!("expected paragraph");
    };
    let tail = p
        .runs
        .iter()
        .find(|r| r.text.contains("뒷부분"))
        .expect("tail run");
    assert_eq!(
        tail.link.as_deref(),
        Some("https://example.org"),
        "unrelated fieldEnd must not close enclosing hyperlink"
    );
}
