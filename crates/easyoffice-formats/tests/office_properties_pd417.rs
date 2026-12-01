//! XLSX/ODS/PPTX/ODP core properties round-trip and adversarial boundary tests (`PD-417`).

use easyoffice_formats::{
    CoreProperties, DeckSettings, EasyOfficeError, OdfCodec, OoxmlCodec, RichSlide, RichSlideDeck,
    SheetStyling, ZipArchiveCodec, ZipSecurityPolicy, MAX_PROPERTY_BYTES,
};

fn sample_props() -> CoreProperties {
    CoreProperties {
        title: "2026년 4분기 실적 <요약> & 전망".to_string(),
        author: "홍길동".to_string(),
        subject: "재무 보고".to_string(),
        keywords: "매출, 영업이익, Q4".to_string(),
        comments: "1차 검토본\n외부 배포 금지".to_string(),
    }
}

fn zip_part(bytes: &[u8], path: &str) -> Option<String> {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    entries
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| String::from_utf8(e.data).unwrap())
}

#[test]
fn xlsx_round_trips_all_five_core_properties_and_omits_part_when_empty() {
    let styling = SheetStyling {
        properties: sample_props(),
        ..SheetStyling::default()
    };
    let sheets = vec![("Sheet1".to_string(), vec![(0, 0, "100".to_string())])];
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[styling]).unwrap();

    let core = zip_part(&bytes, "docProps/core.xml").expect("docProps/core.xml must be written");
    assert!(core.contains("<dc:title>2026년 4분기 실적 &lt;요약&gt; &amp; 전망</dc:title>"));
    assert!(core.contains("<dc:creator>홍길동</dc:creator>"));
    assert!(core.contains("<dc:subject>재무 보고</dc:subject>"));
    assert!(core.contains("<cp:keywords>매출, 영업이익, Q4</cp:keywords>"));
    assert!(core.contains("<dc:description>1차 검토본\n외부 배포 금지</dc:description>"));
    assert!(zip_part(&bytes, "[Content_Types].xml")
        .unwrap()
        .contains("/docProps/core.xml"));
    assert!(zip_part(&bytes, "_rels/.rels")
        .unwrap()
        .contains("Target=\"docProps/core.xml\""));

    let (_, read_stylings) = OoxmlCodec::unpack_xlsx_with_styling(&bytes).unwrap();
    assert_eq!(read_stylings[0].1.properties, sample_props());

    // Empty properties keep the package minimal without docProps/core.xml.
    let empty_bytes =
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[SheetStyling::default()]).unwrap();
    assert!(zip_part(&empty_bytes, "docProps/core.xml").is_none());
    let (_, empty_read) = OoxmlCodec::unpack_xlsx_with_styling(&empty_bytes).unwrap();
    assert!(empty_read[0].1.properties.is_empty());
}

#[test]
fn ods_round_trips_all_five_meta_properties_and_reads_initial_creator_and_multi_keywords() {
    let styling = SheetStyling {
        properties: sample_props(),
        ..SheetStyling::default()
    };
    let sheets = vec![("Sheet1".to_string(), vec![(0, 0, "42".to_string())])];
    let bytes = OdfCodec::pack_ods_multi_styled(&sheets, &[styling]).unwrap();

    let meta = zip_part(&bytes, "meta.xml").expect("meta.xml must be written");
    assert!(meta.contains("<dc:title>2026년 4분기 실적 &lt;요약&gt; &amp; 전망</dc:title>"));
    assert!(meta.contains("<dc:creator>홍길동</dc:creator>"));
    assert!(meta.contains("<meta:keyword>매출, 영업이익, Q4</meta:keyword>"));
    assert!(zip_part(&bytes, "META-INF/manifest.xml")
        .unwrap()
        .contains("meta.xml"));

    let (_, read_stylings) = OdfCodec::unpack_ods_with_styling(&bytes).unwrap();
    assert_eq!(read_stylings[0].1.properties, sample_props());
    let styling_only = OdfCodec::unpack_ods_styling(&bytes).unwrap();
    assert_eq!(styling_only[0].1.properties, sample_props());

    // External ODS with meta:initial-creator fallback and multiple meta:keyword elements.
    let mut entries = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).unwrap();
    for entry in &mut entries {
        if entry.path == "meta.xml" {
            entry.data = concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
                "<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
                "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" ",
                "xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" office:version=\"1.2\">",
                "<office:meta><dc:title>외부 시트</dc:title><meta:initial-creator>김영희</meta:initial-creator>",
                "<meta:keyword>예산</meta:keyword><meta:keyword>2026</meta:keyword></office:meta></office:document-meta>"
            )
            .as_bytes()
            .to_vec();
        }
    }
    let pairs: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    let custom_ods = ZipArchiveCodec::pack_compressed(&pairs).unwrap();
    let (_, ext_read) = OdfCodec::unpack_ods_with_styling(&custom_ods).unwrap();
    assert_eq!(ext_read[0].1.properties.title, "외부 시트");
    assert_eq!(ext_read[0].1.properties.author, "김영희");
    assert_eq!(ext_read[0].1.properties.keywords, "예산, 2026");
}

#[test]
fn pptx_and_odp_round_trip_all_five_properties() {
    let mut deck = RichSlideDeck {
        title: "기본 발표".to_string(),
        slides: vec![RichSlide {
            title: "첫 슬라이드".to_string(),
            ..RichSlide::default()
        }],
        settings: DeckSettings {
            properties: sample_props(),
            ..DeckSettings::default()
        },
        ..RichSlideDeck::default()
    };

    let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    let pptx_core = zip_part(&pptx, "docProps/core.xml").unwrap();
    assert!(pptx_core.contains("<dc:creator>홍길동</dc:creator>"));
    assert!(pptx_core.contains("<cp:keywords>매출, 영업이익, Q4</cp:keywords>"));
    let back_pptx = OoxmlCodec::unpack_pptx_rich(&pptx).unwrap();
    assert_eq!(back_pptx.settings.properties, sample_props());
    assert_eq!(back_pptx.title, sample_props().title);

    let odp = OdfCodec::pack_odp_rich(&deck).unwrap();
    let odp_meta = zip_part(&odp, "meta.xml").unwrap();
    assert!(odp_meta.contains("<dc:creator>홍길동</dc:creator>"));
    assert!(odp_meta.contains("<meta:keyword>매출, 영업이익, Q4</meta:keyword>"));
    let back_odp = OdfCodec::unpack_odp_rich(&odp).unwrap();
    assert_eq!(back_odp.settings.properties, sample_props());

    // Empty properties do not invent a creator.
    deck.settings.properties = CoreProperties::default();
    let plain_pptx = OoxmlCodec::pack_pptx_rich(&deck, false).unwrap();
    assert!(!zip_part(&plain_pptx, "docProps/core.xml")
        .unwrap()
        .contains("dc:creator"));
    let back_plain = OoxmlCodec::unpack_pptx_rich(&plain_pptx).unwrap();
    assert!(back_plain.settings.properties.author.is_empty());
}

#[test]
fn adversarial_properties_clamp_bounds_strip_controls_and_reject_xxe() {
    let huge = "가".repeat(MAX_PROPERTY_BYTES);
    let styling = SheetStyling {
        properties: CoreProperties {
            title: format!("제목\u{0000}\u{0007}\n줄바꿈{huge}"),
            author: "작성자\u{001B}".to_string(),
            subject: "주제".to_string(),
            keywords: "태그".to_string(),
            comments: format!("첫줄\n둘째줄\u{0000}{huge}"),
        },
        ..SheetStyling::default()
    };
    let sheets = vec![("Sheet1".to_string(), vec![(0, 0, "1".to_string())])];
    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[styling]).unwrap();
    let (_, back) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).unwrap();
    let p = &back[0].1.properties;
    assert!(p.title.len() <= MAX_PROPERTY_BYTES);
    assert!(!p.title.contains('\0') && !p.title.contains('\n'));
    assert_eq!(p.author, "작성자");
    assert!(p.comments.contains('\n') && !p.comments.contains('\0'));
    assert!(p.comments.len() <= MAX_PROPERTY_BYTES);

    // XXE DOCTYPE inside docProps/core.xml must be rejected Fail-Closed.
    let mut entries = ZipArchiveCodec::unpack(&xlsx, &ZipSecurityPolicy::default()).unwrap();
    for entry in &mut entries {
        if entry.path == "docProps/core.xml" {
            entry.data = b"<?xml version=\"1.0\"?><!DOCTYPE foo [<!ENTITY x \"boom\">]><cp:coreProperties><dc:title>&x;</dc:title></cp:coreProperties>".to_vec();
        }
    }
    let pairs: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    let hostile = ZipArchiveCodec::pack_compressed(&pairs).unwrap();
    assert!(matches!(
        OoxmlCodec::unpack_xlsx_with_styling(&hostile),
        Err(EasyOfficeError::XxeOrExternalEntityDetected)
    ));

    // Over-budget XML events inside docProps/core.xml AFTER <dc:creator> must fail closed (discard partial data).
    let mut entries2 = ZipArchiveCodec::unpack(&xlsx, &ZipSecurityPolicy::default()).unwrap();
    let mut flood = String::from(
        "<?xml version=\"1.0\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:creator>PartialLeak</dc:creator>",
    );
    for _ in 0..2_200 {
        flood.push_str("<x/>");
    }
    flood.push_str("</cp:coreProperties>");
    for entry in &mut entries2 {
        if entry.path == "docProps/core.xml" {
            entry.data = flood.as_bytes().to_vec();
        }
    }
    let pairs2: Vec<(String, Vec<u8>)> = entries2.into_iter().map(|e| (e.path, e.data)).collect();
    let flooded = ZipArchiveCodec::pack_compressed(&pairs2).unwrap();
    let (_, flooded_back) = OoxmlCodec::unpack_xlsx_with_styling(&flooded).unwrap();
    assert!(
        flooded_back[0].1.properties.is_empty(),
        "over-budget core.xml must fail closed without keeping partial dc:creator"
    );
}
