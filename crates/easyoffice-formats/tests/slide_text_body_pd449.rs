//! PD-449: the direction (`a:bodyPr@vert`) and the vertical place (`@anchor`) of the text of a slide text box or shape are
//! saved to PPTX and read back; a value the editor does not offer (a hostile or foreign file) leaves the text horizontal at the
//! default place; an ODP save warns that they are not kept.

use easyoffice_formats::{
    odp_unsaved_extras_warnings, OoxmlCodec, RichSlide, RichSlideDeck, SlideBox, SlideElement,
    SlideExt, SlideShapeType, SlideTextAlign, SlideTextAnchor, SlideTextDir, ZipArchiveCodec,
    ZipSecurityPolicy,
};

fn rect() -> SlideBox {
    SlideBox {
        x: 40.0,
        y: 40.0,
        w: 300.0,
        h: 120.0,
    }
}

fn text_box(id: &str) -> SlideElement {
    SlideElement::TextBox {
        id: id.into(),
        rect: rect(),
        text: "가로 글".into(),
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
        rect: rect(),
        shape_type: SlideShapeType::Rect,
        text: "도형 글".into(),
        fill: None,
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

fn deck(ext: SlideExt) -> RichSlideDeck {
    RichSlideDeck {
        title: "글 방향".into(),
        slides: vec![RichSlide {
            title: "제목".into(),
            elements: vec![text_box("t1"), shape("s1")],
            ext,
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    }
}

fn ext_with(dir: Option<SlideTextDir>, anchor: Option<SlideTextAnchor>) -> SlideExt {
    let mut ext = SlideExt::default();
    for id in ["t1", "s1"] {
        let fx = ext.fx_mut(id);
        fx.text_dir = dir;
        fx.text_anchor = anchor;
    }
    ext
}

fn slide_xml(bytes: &[u8]) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).expect("unpack");
    let part = entries
        .into_iter()
        .find(|e| e.path == "ppt/slides/slide1.xml")
        .expect("slide part");
    String::from_utf8(part.data).expect("utf8")
}

fn repacked(bytes: &[u8], edit: impl Fn(&str) -> String) -> Vec<u8> {
    let pairs: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
            .expect("unpack")
            .into_iter()
            .map(|e| {
                if e.path == "ppt/slides/slide1.xml" {
                    (
                        e.path,
                        edit(&String::from_utf8(e.data).expect("utf8")).into_bytes(),
                    )
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    ZipArchiveCodec::pack(&pairs).expect("repack")
}

#[test]
fn every_direction_and_place_survives_a_pptx_round_trip() {
    for dir in [
        None,
        Some(SlideTextDir::Rotate90),
        Some(SlideTextDir::Rotate270),
        Some(SlideTextDir::Stacked),
    ] {
        for anchor in [
            None,
            Some(SlideTextAnchor::Top),
            Some(SlideTextAnchor::Middle),
            Some(SlideTextAnchor::Bottom),
        ] {
            let bytes =
                OoxmlCodec::pack_pptx_rich(&deck(ext_with(dir, anchor)), false).expect("pack");
            let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
            for id in ["t1", "s1"] {
                let fx = read.slides[0].ext.fx_of(id);
                assert_eq!(fx.and_then(|f| f.text_dir), dir, "{id} {dir:?}");
                // A shape is written centered when it has no place of its own, so the middle is its default and is not kept.
                let expected = anchor.filter(|a| id != "s1" || *a != SlideTextAnchor::Middle);
                assert_eq!(fx.and_then(|f| f.text_anchor), expected, "{id} {anchor:?}");
            }
        }
    }
}

#[test]
fn the_package_carries_the_standard_attribute_values() {
    let bytes = OoxmlCodec::pack_pptx_rich(
        &deck(ext_with(
            Some(SlideTextDir::Stacked),
            Some(SlideTextAnchor::Bottom),
        )),
        false,
    )
    .expect("pack");
    let xml = slide_xml(&bytes);
    assert_eq!(xml.matches("vert=\"wordArtVert\"").count(), 2, "{xml}");
    assert_eq!(xml.matches("anchor=\"b\"").count(), 2, "{xml}");
    let plain =
        slide_xml(&OoxmlCodec::pack_pptx_rich(&deck(SlideExt::default()), false).expect("pack"));
    assert!(!plain.contains("vert="), "{plain}");
}

#[test]
fn values_the_editor_does_not_offer_read_as_horizontal_at_the_default_place() {
    let bytes = OoxmlCodec::pack_pptx_rich(
        &deck(ext_with(
            Some(SlideTextDir::Rotate90),
            Some(SlideTextAnchor::Top),
        )),
        false,
    )
    .expect("pack");
    for (vert, anchor) in [
        ("eaVert", "just"),
        ("mongolianVert", "dist"),
        ("VERT", "T"),
        ("", ""),
        ("vert270; drop", "ctr ctr"),
        ("wordArtVertRtl", "bottom"),
    ] {
        let evil = repacked(&bytes, |x| {
            x.replace("vert=\"vert\"", &format!("vert=\"{vert}\""))
                .replace("anchor=\"t\"", &format!("anchor=\"{anchor}\""))
        });
        let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
        let fx = read.slides[0].ext.fx_of("t1");
        assert_eq!(fx.and_then(|f| f.text_dir), None, "{vert}");
        assert_eq!(fx.and_then(|f| f.text_anchor), None, "{anchor}");
    }
}

#[test]
fn names_parse_back_and_foreign_names_do_not() {
    for dir in [
        SlideTextDir::Rotate90,
        SlideTextDir::Rotate270,
        SlideTextDir::Stacked,
    ] {
        assert_eq!(SlideTextDir::parse(dir.as_str()), Some(dir));
        assert_eq!(SlideTextDir::from_ooxml(dir.ooxml_vert()), Some(dir));
    }
    for anchor in [
        SlideTextAnchor::Top,
        SlideTextAnchor::Middle,
        SlideTextAnchor::Bottom,
    ] {
        assert_eq!(SlideTextAnchor::parse(anchor.as_str()), Some(anchor));
        assert_eq!(
            SlideTextAnchor::from_ooxml(anchor.ooxml_anchor()),
            Some(anchor)
        );
    }
    for hostile in ["", "horz", "Rotate90", "rotate90 ", "vert", "../x"] {
        assert_eq!(SlideTextDir::parse(hostile), None, "{hostile}");
    }
    for hostile in ["", "center", "Top", "ctr", "t "] {
        assert_eq!(SlideTextAnchor::parse(hostile), None, "{hostile}");
    }
}

#[test]
fn an_odp_save_keeps_the_direction_and_place_without_loss_warnings() {
    let d = deck(ext_with(
        Some(SlideTextDir::Rotate90),
        Some(SlideTextAnchor::Bottom),
    ));
    let with = odp_unsaved_extras_warnings(&d);
    assert!(with.is_empty(), "{with:?}");
    let bytes = easyoffice_formats::OdfCodec::pack_odp_rich(&d).expect("odp pack");
    let back = easyoffice_formats::OdfCodec::unpack_odp_rich(&bytes).expect("odp unpack");
    let fx = back.slides[0].ext.fx_of("t1").expect("t1 fx");
    assert_eq!(fx.text_dir, Some(SlideTextDir::Rotate90));
    assert_eq!(fx.text_anchor, Some(SlideTextAnchor::Bottom));
    assert!(odp_unsaved_extras_warnings(&deck(SlideExt::default())).is_empty());
}
