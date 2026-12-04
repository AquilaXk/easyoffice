//! Object names and hidden objects, custom slide shows and sections of a slide deck (PD-445): PPTX and ODP round trips and the
//! limits the readers and the validator keep against hostile values.

use easyoffice_formats::{
    CustomShow, DeckSection, DeckSettings, EasyOfficeError, ElementFx, OdfCodec, OoxmlCodec,
    RichSlide, RichSlideDeck, SlideBox, SlideElement, SlideExt, SlideShapeType, SlideTextAlign,
    ZipArchiveCodec, ZipSecurityPolicy, MAX_CUSTOM_SHOWS, MAX_SECTIONS, MAX_SHAPE_NAME_CHARS,
    MAX_SHOW_SLIDES,
};

fn text_box(id: &str) -> SlideElement {
    SlideElement::TextBox {
        id: id.into(),
        rect: SlideBox {
            x: 40.0,
            y: 40.0,
            w: 300.0,
            h: 80.0,
        },
        text: "글".into(),
        font_size_pt: 20.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Left,
        color: None,
        fill: None,
        role: None,
    }
}

fn shape(id: &str) -> SlideElement {
    SlideElement::Shape {
        id: id.into(),
        rect: SlideBox {
            x: 60.0,
            y: 200.0,
            w: 200.0,
            h: 90.0,
        },
        shape_type: SlideShapeType::Rect,
        text: "도형".into(),
        fill: Some("2563EB".into()),
        stroke: None,
        stroke_width_pt: 1.0,
        color: None,
        font_size_pt: 16.0,
        bold: false,
        italic: false,
        underline: false,
        align: SlideTextAlign::Center,
    }
}

fn slide(title: &str, elements: Vec<SlideElement>, fx: Vec<ElementFx>) -> RichSlide {
    RichSlide {
        title: title.into(),
        elements,
        ext: SlideExt {
            fx,
            ..SlideExt::default()
        },
        ..RichSlide::default()
    }
}

fn named(id: &str, name: Option<&str>, hidden: bool) -> ElementFx {
    let mut fx = ElementFx::new(id);
    fx.name = name.map(str::to_string);
    fx.hidden = hidden;
    fx
}

fn deck(slides: Vec<RichSlide>, settings: DeckSettings) -> RichSlideDeck {
    RichSlideDeck {
        title: "목록".into(),
        slides,
        settings,
        ..RichSlideDeck::default()
    }
}

fn show(name: &str, slides: &[usize]) -> CustomShow {
    CustomShow {
        name: name.into(),
        slides: slides.to_vec(),
    }
}

fn section(name: &str, first: usize) -> DeckSection {
    DeckSection {
        name: name.into(),
        first,
    }
}

fn five_slides(settings: DeckSettings) -> RichSlideDeck {
    let slides = (1..=5)
        .map(|n| slide(&format!("슬라이드 {n}"), Vec::new(), Vec::new()))
        .collect();
    deck(slides, settings)
}

fn part(bytes: &[u8], path: &str) -> String {
    ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
        .expect("unpack")
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| String::from_utf8(e.data).expect("utf8"))
        .unwrap_or_else(|| panic!("{path} missing"))
}

fn repack(bytes: &[u8], path: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let pairs: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
            .expect("unpack")
            .into_iter()
            .map(|e| {
                if e.path == path {
                    let text = String::from_utf8(e.data).expect("utf8");
                    (e.path, edit(&text).into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    ZipArchiveCodec::pack(&pairs).expect("repack")
}

#[test]
fn pptx_keeps_object_name_and_hidden_flag_for_every_kind() {
    let d = deck(
        vec![slide(
            "제목",
            vec![text_box("el-1"), shape("el-2")],
            vec![
                named("el-1", Some("제목 상자"), false),
                named("el-2", None, true),
            ],
        )],
        DeckSettings::default(),
    );
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let xml = part(&bytes, "ppt/slides/slide1.xml");
    assert!(xml.contains("name=\"제목 상자\""), "{xml}");
    assert!(xml.contains("name=\"el-2\" hidden=\"1\""), "{xml}");
    let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    let s = &read.slides[0];
    // The name is the id on a file read, so the display name survives under it.
    assert_eq!(s.elements[0].id(), "제목 상자");
    assert!(!s.ext.fx_of("제목 상자").is_some_and(|f| f.hidden));
    assert!(s.ext.fx_of("el-2").expect("fx").hidden);
}

#[test]
fn pptx_two_objects_with_one_name_keep_it_as_their_name() {
    let d = deck(
        vec![slide(
            "제목",
            vec![text_box("a"), text_box("b")],
            vec![
                named("a", Some("같은 이름"), false),
                named("b", Some("같은 이름"), false),
            ],
        )],
        DeckSettings::default(),
    );
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    let s = &read.slides[0];
    assert_ne!(s.elements[0].id(), s.elements[1].id());
    assert_eq!(
        s.ext
            .fx_of(s.elements[1].id())
            .and_then(|f| f.name.as_deref()),
        Some("같은 이름")
    );
}

#[test]
fn odp_keeps_object_name_and_hidden_flag() {
    let d = deck(
        vec![slide(
            "제목",
            vec![text_box("el-1"), shape("el-2")],
            vec![
                named("el-1", Some("제목 상자"), false),
                named("el-2", None, true),
            ],
        )],
        DeckSettings::default(),
    );
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    let xml = part(&bytes, "content.xml");
    assert!(xml.contains("draw:name=\"제목 상자\""), "{xml}");
    assert!(xml.contains("draw:display=\"none\""), "{xml}");
    let read = OdfCodec::unpack_odp_rich(&bytes).expect("unpack");
    let s = &read.slides[0];
    assert_eq!(s.elements[0].id(), "제목 상자");
    assert!(s.ext.fx_of("el-2").expect("fx").hidden);
    assert!(!s.ext.fx_of("제목 상자").is_some_and(|f| f.hidden));
}

#[test]
fn names_are_escaped_in_both_formats() {
    let hostile = "a\"<b>&'c";
    let d = deck(
        vec![slide(
            "t",
            vec![text_box("x")],
            vec![named("x", Some(hostile), false)],
        )],
        DeckSettings {
            custom_shows: vec![show(hostile, &[0])],
            sections: vec![section(hostile, 0)],
            ..DeckSettings::default()
        },
    );
    let pptx = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let slide_xml = part(&pptx, "ppt/slides/slide1.xml");
    assert!(!slide_xml.contains("a\"<b>"), "{slide_xml}");
    let pres = part(&pptx, "ppt/presentation.xml");
    assert!(!pres.contains("a\"<b>"), "{pres}");
    let back = OoxmlCodec::unpack_pptx_rich(&pptx).expect("unpack");
    assert_eq!(back.settings.custom_shows[0].name, hostile);
    assert_eq!(back.settings.sections[0].name, hostile);
    assert_eq!(back.slides[0].elements[0].id(), hostile);

    let odp = OdfCodec::pack_odp_rich(&d).expect("pack");
    let content = part(&odp, "content.xml");
    assert!(!content.contains("a\"<b>"), "{content}");
    let back = OdfCodec::unpack_odp_rich(&odp).expect("unpack");
    assert_eq!(back.settings.custom_shows[0].name, hostile);
}

#[test]
fn pptx_custom_shows_and_sections_round_trip() {
    let d = five_slides(DeckSettings {
        custom_shows: vec![show("영업", &[3, 0, 3]), show("전체", &[0, 1, 2, 3, 4])],
        sections: vec![section("시작", 0), section("본론", 2), section("맺음", 4)],
        ..DeckSettings::default()
    });
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let pres = part(&bytes, "ppt/presentation.xml");
    assert!(pres.contains("<p:custShowLst>"), "{pres}");
    assert!(
        pres.contains("{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"),
        "{pres}"
    );
    assert!(pres.contains("<p14:section name=\"본론\""), "{pres}");
    let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
    assert_eq!(read.settings.custom_shows, d.settings.custom_shows);
    assert_eq!(read.settings.sections, d.settings.sections);
}

#[test]
fn pptx_without_lists_writes_none() {
    let bytes =
        OoxmlCodec::pack_pptx_rich(&five_slides(DeckSettings::default()), false).expect("pack");
    let pres = part(&bytes, "ppt/presentation.xml");
    assert!(
        !pres.contains("custShowLst") && !pres.contains("sectionLst"),
        "{pres}"
    );
}

#[test]
fn pptx_reader_drops_references_to_slides_the_deck_lacks() {
    let d = five_slides(DeckSettings {
        custom_shows: vec![show("A", &[1, 2]), show("B", &[4])],
        sections: vec![section("x", 0), section("y", 3)],
        ..DeckSettings::default()
    });
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let patched = repack(&bytes, "ppt/presentation.xml", |xml| {
        xml.replace("<p:sldId r:id=\"rId5\"/>", "<p:sldId r:id=\"rId99\"/>")
            .replace("<p14:sldId id=\"259\"/>", "<p14:sldId id=\"9999\"/>")
    });
    let read = OoxmlCodec::unpack_pptx_rich(&patched).expect("unpack");
    // Show B pointed only at the slide that is gone: it goes, show A stays whole.
    assert_eq!(read.settings.custom_shows, vec![show("A", &[1, 2])]);
    // Section y still has slide 4 (id 260), so it starts there now.
    assert_eq!(
        read.settings.sections,
        vec![section("x", 0), section("y", 4)]
    );
}

#[test]
fn pptx_reader_refuses_more_shows_or_sections_than_the_limits() {
    let d = five_slides(DeckSettings {
        custom_shows: vec![show("A", &[0])],
        sections: vec![section("x", 0)],
        ..DeckSettings::default()
    });
    let bytes = OoxmlCodec::pack_pptx_rich(&d, false).expect("pack");
    let many_shows: String = (0..=MAX_CUSTOM_SHOWS)
        .map(|i| format!("<p:custShow name=\"s{i}\" id=\"{i}\"><p:sldLst><p:sldId r:id=\"rId1\"/></p:sldLst></p:custShow>"))
        .collect();
    let patched = repack(&bytes, "ppt/presentation.xml", |xml| {
        xml.replace("<p:custShowLst>", &format!("<p:custShowLst>{many_shows}"))
    });
    assert!(matches!(
        OoxmlCodec::unpack_pptx_rich(&patched),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    let many_refs: String = "<p:sldId r:id=\"rId1\"/>".repeat(MAX_SHOW_SLIDES + 1);
    let patched = repack(&bytes, "ppt/presentation.xml", |xml| {
        xml.replace("<p:sldLst>", &format!("<p:sldLst>{many_refs}"))
    });
    assert!(matches!(
        OoxmlCodec::unpack_pptx_rich(&patched),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    let many_sections: String = (0..=MAX_SECTIONS)
        .map(|i| format!("<p14:section name=\"s{i}\" id=\"{{0}}\"><p14:sldIdLst><p14:sldId id=\"256\"/></p14:sldIdLst></p14:section>"))
        .collect();
    let patched = repack(&bytes, "ppt/presentation.xml", |xml| {
        xml.replace("<p14:section ", &format!("{many_sections}<p14:section "))
    });
    assert!(matches!(
        OoxmlCodec::unpack_pptx_rich(&patched),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn odp_custom_shows_round_trip_and_sections_are_not_saved() {
    let slides = vec![
        slide("같은 제목", Vec::new(), Vec::new()),
        slide("같은 제목", Vec::new(), Vec::new()),
        slide("", Vec::new(), Vec::new()),
        slide("쉼표, 있음", Vec::new(), Vec::new()),
    ];
    let d = deck(
        slides,
        DeckSettings {
            custom_shows: vec![show("영업", &[3, 1, 2, 1]), show("둘", &[0, 1])],
            sections: vec![section("나눔", 0), section("둘째", 2)],
            ..DeckSettings::default()
        },
    );
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    let content = part(&bytes, "content.xml");
    assert!(
        content.contains("<presentation:show presentation:name=\"영업\""),
        "{content}"
    );
    let read = OdfCodec::unpack_odp_rich(&bytes).expect("unpack");
    assert_eq!(read.settings.custom_shows, d.settings.custom_shows);
    assert!(read.settings.sections.is_empty());
    // The page names that make the lists exact are not taken for titles.
    assert_eq!(read.slides[2].title, "");
    assert_eq!(read.slides[3].title, "쉼표, 있음");
}

#[test]
fn odp_reader_drops_unknown_pages_and_refuses_too_many_shows() {
    let d = five_slides(DeckSettings {
        custom_shows: vec![show("A", &[0, 1]), show("B", &[2])],
        ..DeckSettings::default()
    });
    let bytes = OdfCodec::pack_odp_rich(&d).expect("pack");
    let patched = repack(&bytes, "content.xml", |xml| {
        xml.replace(
            "presentation:pages=\"슬라이드 1,슬라이드 2\"",
            "presentation:pages=\"슬라이드 1,없는 쪽,슬라이드 2\"",
        )
        .replace(
            "presentation:pages=\"슬라이드 3\"",
            "presentation:pages=\"없는 쪽\"",
        )
    });
    let read = OdfCodec::unpack_odp_rich(&patched).expect("unpack");
    assert_eq!(read.settings.custom_shows, vec![show("A", &[0, 1])]);

    let many: String = (0..=MAX_CUSTOM_SHOWS)
        .map(|i| {
            format!(
                "<presentation:show presentation:name=\"s{i}\" presentation:pages=\"슬라이드 1\"/>"
            )
        })
        .collect();
    let patched = repack(&bytes, "content.xml", |xml| {
        xml.replace(
            "</presentation:settings>",
            &format!("{many}</presentation:settings>"),
        )
    });
    assert!(matches!(
        OdfCodec::unpack_odp_rich(&patched),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn validate_refuses_lists_that_point_past_the_deck_or_repeat_names() {
    let bad = [
        DeckSettings {
            custom_shows: vec![show("A", &[5])],
            ..DeckSettings::default()
        },
        DeckSettings {
            custom_shows: vec![show("A", &[0]), show("A", &[1])],
            ..DeckSettings::default()
        },
        DeckSettings {
            custom_shows: vec![show("A", &[])],
            ..DeckSettings::default()
        },
        DeckSettings {
            custom_shows: vec![show(&"가".repeat(MAX_SHAPE_NAME_CHARS + 1), &[0])],
            ..DeckSettings::default()
        },
        DeckSettings {
            sections: vec![section("x", 1)],
            ..DeckSettings::default()
        },
        DeckSettings {
            sections: vec![section("x", 0), section("y", 0)],
            ..DeckSettings::default()
        },
        DeckSettings {
            sections: vec![section("x", 0), section("y", 9)],
            ..DeckSettings::default()
        },
    ];
    for settings in bad {
        assert!(
            OoxmlCodec::pack_pptx_rich(&five_slides(settings), false).is_err(),
            "accepted"
        );
    }
    let mut over = five_slides(DeckSettings::default());
    over.slides[0].elements = vec![text_box("a")];
    over.slides[0].ext.fx = vec![named(
        "a",
        Some(&"x".repeat(MAX_SHAPE_NAME_CHARS + 1)),
        false,
    )];
    assert!(OoxmlCodec::pack_pptx_rich(&over, false).is_err());
}

#[test]
fn hidden_objects_are_not_drawn_in_pdf() {
    use easyoffice_formats::encode_slide_pdf;
    let visible = deck(
        vec![slide("t", vec![shape("s")], Vec::new())],
        DeckSettings::default(),
    );
    let mut hidden = visible.clone();
    hidden.slides[0].ext.fx = vec![named("s", None, true)];
    let a = encode_slide_pdf(&visible, "t").expect("pdf");
    let b = encode_slide_pdf(&hidden, "t").expect("pdf");
    assert_ne!(a, b);
}
