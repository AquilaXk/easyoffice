//! PD-465: the number of columns and the gap of the text of a slide text box or shape (`a:bodyPr@numCol`, `@spcCol`) are saved
//! to PPTX and read back; a value a file carries outside the limits leaves one column; a deck with a value outside them is
//! refused on save; an ODP save warns that the columns are not kept.

use easyoffice_formats::{
    odp_unsaved_extras_warnings, OoxmlCodec, RichSlide, RichSlideDeck, SlideBox, SlideElement,
    SlideExt, SlideShapeType, SlideTextAlign, TextColumns, ZipArchiveCodec, ZipSecurityPolicy,
    MAX_COLUMN_SPACING_CPT, MAX_TEXT_COLUMNS,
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
        text: "열 글".into(),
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
        title: "열".into(),
        slides: vec![RichSlide {
            title: "제목".into(),
            elements: vec![text_box("t1"), shape("s1")],
            ext,
            ..RichSlide::default()
        }],
        ..RichSlideDeck::default()
    }
}

fn ext_with(cols: Option<TextColumns>) -> SlideExt {
    let mut ext = SlideExt::default();
    for id in ["t1", "s1"] {
        ext.fx_mut(id).text_cols = cols;
    }
    ext
}

fn cols(count: u8, spacing_cpt: u32) -> TextColumns {
    TextColumns { count, spacing_cpt }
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
fn every_count_and_gap_survives_a_pptx_round_trip() {
    for count in 2..=MAX_TEXT_COLUMNS {
        for spacing in [0, 1, 3_600, MAX_COLUMN_SPACING_CPT] {
            let want = Some(cols(count, spacing));
            let bytes = OoxmlCodec::pack_pptx_rich(&deck(ext_with(want)), false).expect("pack");
            let read = OoxmlCodec::unpack_pptx_rich(&bytes).expect("unpack");
            for id in ["t1", "s1"] {
                let got = read.slides[0].ext.fx_of(id).and_then(|f| f.text_cols);
                assert_eq!(got, want, "{id} {count} {spacing}");
            }
        }
    }
}

#[test]
fn the_package_carries_the_standard_attributes_in_emu() {
    let bytes =
        OoxmlCodec::pack_pptx_rich(&deck(ext_with(Some(cols(3, 3_600)))), false).expect("pack");
    let xml = slide_xml(&bytes);
    assert_eq!(xml.matches("numCol=\"3\"").count(), 2, "{xml}");
    assert_eq!(xml.matches("spcCol=\"457200\"").count(), 2, "{xml}");
    let plain =
        slide_xml(&OoxmlCodec::pack_pptx_rich(&deck(SlideExt::default()), false).expect("pack"));
    assert!(!plain.contains("numCol"), "{plain}");
}

#[test]
fn a_gap_of_zero_is_written_without_a_spc_col() {
    let bytes = OoxmlCodec::pack_pptx_rich(&deck(ext_with(Some(cols(2, 0)))), false).expect("pack");
    let xml = slide_xml(&bytes);
    assert!(xml.contains("numCol=\"2\""), "{xml}");
    assert!(!xml.contains("spcCol"), "{xml}");
}

#[test]
fn counts_outside_the_limits_read_as_one_column() {
    let bytes =
        OoxmlCodec::pack_pptx_rich(&deck(ext_with(Some(cols(2, 3_600)))), false).expect("pack");
    for hostile in [
        "0",
        "1",
        "17",
        "4294967296",
        "-3",
        "2.5",
        "",
        "two",
        "99999999999999999999",
        "2 ",
    ] {
        let evil = repacked(&bytes, |x| {
            x.replace("numCol=\"2\"", &format!("numCol=\"{hostile}\""))
        });
        let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
        let got = read.slides[0].ext.fx_of("t1").and_then(|f| f.text_cols);
        assert_eq!(got, None, "{hostile:?}");
    }
}

#[test]
fn a_gap_outside_the_limits_reads_as_no_gap_and_keeps_the_count() {
    let bytes =
        OoxmlCodec::pack_pptx_rich(&deck(ext_with(Some(cols(2, 3_600)))), false).expect("pack");
    for hostile in ["-1", "99999999999999", "abc", "", "2.5e9", "1e3"] {
        let evil = repacked(&bytes, |x| {
            x.replace("spcCol=\"457200\"", &format!("spcCol=\"{hostile}\""))
        });
        let read = OoxmlCodec::unpack_pptx_rich(&evil).expect("still opens");
        let got = read.slides[0].ext.fx_of("t1").and_then(|f| f.text_cols);
        assert_eq!(got, Some(cols(2, 0)), "{hostile:?}");
    }
}

#[test]
fn a_gap_that_is_not_whole_hundredths_of_a_point_rounds_to_the_nearest() {
    let bytes =
        OoxmlCodec::pack_pptx_rich(&deck(ext_with(Some(cols(2, 3_600)))), false).expect("pack");
    // 914400 EMU is 72 pt; 200 EMU is 1.57 hundredths of a point.
    let odd = repacked(&bytes, |x| x.replace("spcCol=\"457200\"", "spcCol=\"200\""));
    let read = OoxmlCodec::unpack_pptx_rich(&odd).expect("opens");
    let got = read.slides[0].ext.fx_of("t1").and_then(|f| f.text_cols);
    assert_eq!(got, Some(cols(2, 2)));
}

#[test]
fn a_deck_with_columns_outside_the_limits_is_refused_on_save() {
    for bad in [
        cols(1, 0),
        cols(0, 0),
        cols(MAX_TEXT_COLUMNS + 1, 0),
        cols(2, MAX_COLUMN_SPACING_CPT + 1),
        cols(u8::MAX, u32::MAX),
    ] {
        let saved = OoxmlCodec::pack_pptx_rich(&deck(ext_with(Some(bad))), false);
        assert!(saved.is_err(), "{bad:?}");
    }
}

#[test]
fn an_odp_save_keeps_the_columns_without_loss_warnings() {
    let d = deck(ext_with(Some(cols(2, 3_600))));
    let with = odp_unsaved_extras_warnings(&d);
    assert!(with.is_empty(), "{with:?}");
    let bytes = easyoffice_formats::OdfCodec::pack_odp_rich(&d).expect("odp pack");
    let back = easyoffice_formats::OdfCodec::unpack_odp_rich(&bytes).expect("odp unpack");
    assert_eq!(
        back.slides[0].ext.fx_of("t1").and_then(|f| f.text_cols),
        Some(cols(2, 3_600))
    );
    assert!(odp_unsaved_extras_warnings(&deck(SlideExt::default())).is_empty());
}
