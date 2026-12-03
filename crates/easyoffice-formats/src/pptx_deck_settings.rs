//! Deck-wide PresentationML parts of [`crate::DeckSettings`] (`PD-398`, `PD-415`): `ppt/presProps.xml`
//! (`p:showPr loop`, `useTimings`) and the theme's `a:clrScheme` (12 color slots).
//!
//! Clean-room specification (`ECMA-376-1` §§19.2.1.27, 20.1.6.2):
//! - `a:clrScheme` defines the twelve canonical theme color slots in order: `dk1`, `lt1`, `dk2`, `lt2`,
//!   `accent1`..`accent6`, `hlink`, `folHlink` (fixed `COLOR_SCHEME_SLOTS = 12`).
//! - Uses `PptxThemePalette` to resolve slots and swaps only the `<a:clrScheme>` block inside the base theme.

use std::fmt::Write;
use std::sync::OnceLock;

use crate::ooxml_presentation::PML_NS;
use crate::ooxml_shared_parts::{drawingml_theme_xml, PML_CLR_MAP, PML_SP_TREE_HEADER};
use crate::pptx_theme_color::{rgb_to_hex, PptxThemePalette, ThemeSlot};
use crate::rich_slide_ext::{
    clamp_footer_text, ColorScheme, DeckSettings, SlideDate, ThemeFontScheme, COLOR_SCHEME_SLOTS,
    MAX_FOOTER_TEXT_BYTES,
};
use crate::rtf_xml_helpers::{
    extract_attr, extract_balanced_elements, extract_tag_bodies,
    extract_tags_or_self_closing_with_attrs_limit,
};
use crate::{EasyOfficeError, XmlSanitizer};

/// Slot order of a scheme, as the theme part lists them.
const SLOT_TAGS: [(&str, ThemeSlot); COLOR_SCHEME_SLOTS] = [
    ("dk1", ThemeSlot::Dk1),
    ("lt1", ThemeSlot::Lt1),
    ("dk2", ThemeSlot::Dk2),
    ("lt2", ThemeSlot::Lt2),
    ("accent1", ThemeSlot::Accent1),
    ("accent2", ThemeSlot::Accent2),
    ("accent3", ThemeSlot::Accent3),
    ("accent4", ThemeSlot::Accent4),
    ("accent5", ThemeSlot::Accent5),
    ("accent6", ThemeSlot::Accent6),
    ("hlink", ThemeSlot::Hlink),
    ("folHlink", ThemeSlot::FolHlink),
];

pub(crate) const PRES_PROPS_PATH: &str = "ppt/presProps.xml";
pub(crate) const PRES_PROPS_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml";
pub(crate) const HANDOUT_MASTER_PATH: &str = "ppt/handoutMasters/handoutMaster1.xml";
pub(crate) const HANDOUT_MASTER_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.handoutMaster+xml";
const MAX_HANDOUT_SHAPES: usize = 64;
/// The handout master's own theme part (the slide master keeps `theme1.xml`, the notes master `theme2.xml`).
const HANDOUT_THEME_PATH: &str = "ppt/theme/theme3.xml";
/// Placeholder boxes of the handout page in EMU, on the 6858000 x 9144000 `p:notesSz` page the writer declares.
/// Reference implementation: python-pptx (MIT, Copyright (c) 2013 Steve Canny), `src/pptx/templates/notesMaster.xml`, the
/// `hdr`, `dt`, `ftr` and `sldNum` placeholder `a:off`/`a:ext` (a handout page has the same four corner fields).
const HANDOUT_PH_W: u32 = 2_971_800;
const HANDOUT_PH_H: u32 = 457_200;
const HANDOUT_PH_RIGHT_X: u32 = 3_884_613;
const HANDOUT_PH_BOTTOM_Y: u32 = 8_685_213;

/// Notes and handout header/footer fields (`p:handoutMaster` `p:hf` + placeholders in PPTX,
/// `EoHandoutFooter` in ODP `settings.xml`, `PD-408` / `PD-434`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HandoutFooter {
    pub date: SlideDate,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub page_number: bool,
}

impl HandoutFooter {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        for (label, text) in [
            ("유인물 머리글", self.header.as_deref()),
            ("유인물 바닥글", self.footer.as_deref()),
            (
                "유인물 날짜",
                match &self.date {
                    SlideDate::Fixed(t) => Some(t.as_str()),
                    SlideDate::None | SlideDate::Auto => None,
                },
            ),
        ] {
            if let Some(s) = text {
                if s.len() > MAX_FOOTER_TEXT_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "{label} 길이({}B)가 상한({MAX_FOOTER_TEXT_BYTES}B)을 초과했습니다.",
                        s.len()
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Emits `ppt/handoutMasters/handoutMaster1.xml` (ECMA-376-1 §19.3.1.24 `CT_HandoutMaster`).
pub(crate) fn handout_master_xml(hf: &HandoutFooter) -> String {
    let mut shapes = String::new();
    let mut sid = 2u32;
    let push_ph = |out: &mut String, id: &mut u32, ph_type: &str, idx: u32, body: &str| {
        let cur = *id;
        *id += 1;
        let x = if matches!(ph_type, "dt" | "sldNum") {
            HANDOUT_PH_RIGHT_X
        } else {
            0
        };
        let y = if matches!(ph_type, "ftr" | "sldNum") {
            HANDOUT_PH_BOTTOM_Y
        } else {
            0
        };
        let _ = write!(
            out,
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{cur}\" name=\"Handout {ph_type} {cur}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"{ph_type}\" idx=\"{idx}\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{HANDOUT_PH_W}\" cy=\"{HANDOUT_PH_H}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p>{body}</a:p></p:txBody></p:sp>"
        );
    };
    let has_hdr = hf.header.as_deref().is_some_and(|s| !s.is_empty());
    let has_ftr = hf.footer.as_deref().is_some_and(|s| !s.is_empty());
    let has_dt = !matches!(hf.date, SlideDate::None);
    if let Some(hdr) = hf.header.as_deref().filter(|s| !s.is_empty()) {
        let run = format!("<a:r><a:t>{}</a:t></a:r>", XmlSanitizer::escape(hdr));
        push_ph(&mut shapes, &mut sid, "hdr", 1, &run);
    }
    match &hf.date {
        SlideDate::Auto => {
            push_ph(
                &mut shapes,
                &mut sid,
                "dt",
                2,
                "<a:fld id=\"{A1B2C3D4-0001-4000-8000-000000000001}\" type=\"datetimeFigureOut\"><a:t/></a:fld>",
            );
        }
        SlideDate::Fixed(t) if !t.is_empty() => {
            let run = format!("<a:r><a:t>{}</a:t></a:r>", XmlSanitizer::escape(t));
            push_ph(&mut shapes, &mut sid, "dt", 2, &run);
        }
        _ => {}
    }
    if let Some(ftr) = hf.footer.as_deref().filter(|s| !s.is_empty()) {
        let run = format!("<a:r><a:t>{}</a:t></a:r>", XmlSanitizer::escape(ftr));
        push_ph(&mut shapes, &mut sid, "ftr", 3, &run);
    }
    if hf.page_number {
        push_ph(
            &mut shapes,
            &mut sid,
            "sldNum",
            4,
            "<a:fld id=\"{A1B2C3D4-0002-4000-8000-000000000002}\" type=\"slidenum\"><a:t>&lt;#&gt;</a:t></a:fld>",
        );
    }
    let bit = |on: bool| if on { "1" } else { "0" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:handoutMaster {PML_NS}><p:cSld><p:spTree>{PML_SP_TREE_HEADER}{shapes}</p:spTree></p:cSld>{PML_CLR_MAP}<p:hf hdr=\"{}\" dt=\"{}\" ftr=\"{}\" sldNum=\"{}\"/></p:handoutMaster>",
        bit(has_hdr),
        bit(has_dt),
        bit(has_ftr),
        bit(hf.page_number),
    )
}

/// Appends `handoutMaster1.xml` content-type, rel, and ZIP entries when `hf` is non-default.
pub(crate) fn append_handout_master_parts(
    hf: &HandoutFooter,
    ct: &mut String,
    pres_rels: &mut Vec<(String, &'static str, String)>,
    entries: &mut Vec<(String, Vec<u8>)>,
) -> &'static str {
    if hf.is_default() {
        return "";
    }
    let _ = write!(
        ct,
        "<Override PartName=\"/{HANDOUT_THEME_PATH}\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/><Override PartName=\"/{HANDOUT_MASTER_PATH}\" ContentType=\"{HANDOUT_MASTER_CT}\"/>"
    );
    pres_rels.push((
        "rIdHandoutMaster1".into(),
        "handoutMaster",
        "handoutMasters/handoutMaster1.xml".into(),
    ));
    entries.push((
        HANDOUT_MASTER_PATH.into(),
        handout_master_xml(hf).into_bytes(),
    ));
    entries.push((
        "ppt/handoutMasters/_rels/handoutMaster1.xml.rels".into(),
        crate::ooxml_presentation::rels_xml(&[("rId1", "theme", "../theme/theme3.xml")]),
    ));
    entries.push((
        HANDOUT_THEME_PATH.into(),
        drawingml_theme_xml("EasyOffice Handout").into_bytes(),
    ));
    "<p:handoutMasterIdLst><p:handoutMasterId r:id=\"rIdHandoutMaster1\"/></p:handoutMasterIdLst>"
}

/// Reads handout header/footer fields from `ppt/handoutMasters/handoutMaster1.xml` (Fail-Closed).
pub(crate) fn read_handout_footer(xml: &str) -> HandoutFooter {
    let hf_flag = |name: &str| -> Option<bool> {
        extract_attr(xml, "<p:hf", name).map(|v| !matches!(v, "0" | "false"))
    };
    let allow_hdr = hf_flag("hdr").unwrap_or(true);
    let allow_ftr = hf_flag("ftr").unwrap_or(true);
    let allow_dt = hf_flag("dt").unwrap_or(true);
    let explicit_num = hf_flag("sldNum");
    let mut out = HandoutFooter::default();
    let mut saw_num_ph = false;
    for (_, sp) in extract_balanced_elements(xml, "p:sp")
        .into_iter()
        .take(MAX_HANDOUT_SHAPES)
    {
        let Some(ph_type) = extract_attr(sp, "<p:ph", "type") else {
            continue;
        };
        let text: String = extract_tag_bodies(sp, "a:t")
            .into_iter()
            .map(XmlSanitizer::unescape)
            .collect();
        let trimmed = text.trim();
        match ph_type {
            "hdr" if allow_hdr && !trimmed.is_empty() => {
                out.header = Some(clamp_footer_text(trimmed));
            }
            "ftr" if allow_ftr && !trimmed.is_empty() => {
                out.footer = Some(clamp_footer_text(trimmed));
            }
            "dt" if allow_dt => {
                let is_auto = extract_tags_or_self_closing_with_attrs_limit(sp, "a:fld", 4)
                    .into_iter()
                    .any(|(attrs, _)| {
                        crate::rtf_xml_helpers::extract_attr_from_fragment(attrs, "type")
                            .is_some_and(|t| t.starts_with("datetime"))
                    });
                if is_auto {
                    out.date = SlideDate::Auto;
                } else if !trimmed.is_empty() {
                    out.date = SlideDate::Fixed(clamp_footer_text(trimmed));
                }
            }
            "sldNum" => {
                saw_num_ph = true;
            }
            _ => {}
        }
    }
    out.page_number = match explicit_num {
        Some(flag) => flag,
        None => saw_num_ph && xml.contains("<p:hf"),
    };
    out
}

/// `ppt/presProps.xml`: only the show's repeat flag.
pub(crate) fn pres_props_xml(settings: &DeckSettings) -> String {
    let loop_attr = if settings.show_loop {
        " loop=\"1\""
    } else {
        ""
    };
    let timings = if settings.manual_advance {
        " useTimings=\"0\""
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:presentationPr xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:showPr{loop_attr}{timings}><p:present/></p:showPr></p:presentationPr>"
    )
}

/// The theme part: the writer's own theme with the deck's color scheme and font scheme in place of defaults.
pub(crate) fn theme_xml(name: &str, settings: &DeckSettings) -> String {
    let mut xml = drawingml_theme_xml(name);
    if let Some(scheme) = &settings.color_scheme {
        if let (Some(start), Some(end)) = (xml.find("<a:clrScheme"), xml.find("</a:clrScheme>")) {
            let mut out = String::with_capacity(xml.len() + 256);
            out.push_str(&xml[..start]);
            let _ = write!(
                out,
                "<a:clrScheme name=\"{}\">",
                XmlSanitizer::escape(&scheme.name)
            );
            for ((tag, _), hex) in SLOT_TAGS.iter().zip(&scheme.colors) {
                let _ = write!(out, "<a:{tag}><a:srgbClr val=\"{hex}\"/></a:{tag}>");
            }
            out.push_str(&xml[end..]);
            xml = out;
        }
    }
    if let Some(fonts) = &settings.font_scheme {
        if let (Some(start), Some(end)) = (xml.find("<a:fontScheme"), xml.find("</a:fontScheme>")) {
            let mut out = String::with_capacity(xml.len() + 256);
            out.push_str(&xml[..start]);
            let (fn_name, mj_lt, mj_ea, mn_lt, mn_ea) = (
                XmlSanitizer::escape(&fonts.name),
                XmlSanitizer::escape(&fonts.major_latin),
                XmlSanitizer::escape(&fonts.major_ea),
                XmlSanitizer::escape(&fonts.minor_latin),
                XmlSanitizer::escape(&fonts.minor_ea),
            );
            let _ = write!(
                out,
                "<a:fontScheme name=\"{fn_name}\"><a:majorFont><a:latin typeface=\"{mj_lt}\"/><a:ea typeface=\"{mj_ea}\"/><a:cs typeface=\"\"/><a:font script=\"Hang\" typeface=\"{mj_ea}\"/></a:majorFont><a:minorFont><a:latin typeface=\"{mn_lt}\"/><a:ea typeface=\"{mn_ea}\"/><a:cs typeface=\"\"/><a:font script=\"Hang\" typeface=\"{mn_ea}\"/></a:minorFont>"
            );
            out.push_str(&xml[end..]);
            xml = out;
        }
    }
    xml
}

/// The deck settings of a package: the repeat flag of `ppt/presProps.xml`, the theme's color scheme,
/// and the theme's font scheme (`a:fontScheme`) when they differ from defaults.
pub(crate) fn read_deck_settings(
    pres_props: Option<&str>,
    theme: Option<&str>,
) -> Result<DeckSettings, EasyOfficeError> {
    let flag = |name: &str, on: [&str; 2]| {
        pres_props
            .and_then(|x| extract_attr(x, "<p:showPr", name))
            .is_some_and(|v| on.contains(&v))
    };
    let show_loop = flag("loop", ["1", "true"]);
    let manual_advance = flag("useTimings", ["0", "false"]);
    let color_scheme = match theme {
        Some(xml) => scheme_of(xml)?,
        None => None,
    };
    let font_scheme = theme.and_then(font_scheme_of);
    Ok(DeckSettings {
        show_loop,
        manual_advance,
        color_scheme,
        font_scheme,
        ..DeckSettings::default()
    })
}

fn font_face_in(block: &str, tag: &str) -> Option<String> {
    extract_attr(block, tag, "typeface")
        .map(XmlSanitizer::unescape)
        .filter(|s| !s.trim().is_empty())
}

fn font_scheme_of(theme_xml: &str) -> Option<ThemeFontScheme> {
    let body = extract_tag_bodies(theme_xml, "a:fontScheme")
        .into_iter()
        .next()?;
    let major = extract_tag_bodies(body, "a:majorFont").into_iter().next()?;
    let minor = extract_tag_bodies(body, "a:minorFont").into_iter().next()?;
    let mj_lt = font_face_in(major, "<a:latin")?;
    let mj_ea = font_face_in(major, "<a:ea")
        .or_else(|| font_face_in(major, "<a:font script=\"Hang\""))
        .unwrap_or_else(|| mj_lt.clone());
    let mn_lt = font_face_in(minor, "<a:latin")?;
    let mn_ea = font_face_in(minor, "<a:ea")
        .or_else(|| font_face_in(minor, "<a:font script=\"Hang\""))
        .unwrap_or_else(|| mn_lt.clone());
    let name = extract_attr(theme_xml, "<a:fontScheme", "name")
        .map(XmlSanitizer::unescape)
        .unwrap_or_default();
    let parsed = ThemeFontScheme::checked(&name, &mj_lt, &mj_ea, &mn_lt, &mn_ea)?;
    let is_default = parsed.major_latin == "맑은 고딕"
        && parsed.major_ea == "맑은 고딕"
        && parsed.minor_latin == "맑은 고딕"
        && parsed.minor_ea == "맑은 고딕";
    (!is_default).then_some(parsed)
}

fn scheme_of(theme_xml: &str) -> Result<Option<ColorScheme>, EasyOfficeError> {
    let palette = PptxThemePalette::from_theme_xml(theme_xml)?;
    let colors: Vec<String> = SLOT_TAGS
        .iter()
        .map(|(_, slot)| rgb_to_hex(palette.slot_rgb(*slot)))
        .collect();
    let name = extract_attr(theme_xml, "<a:clrScheme", "name").unwrap_or("");
    let scheme = ColorScheme::checked(&XmlSanitizer::unescape(name), &colors);
    let default = scheme_of_default();
    Ok(scheme.filter(|s| s.colors.as_slice() != default.as_slice()))
}

/// The twelve colors of the scheme the writer emits when the deck names none.
fn scheme_of_default() -> &'static [String; COLOR_SCHEME_SLOTS] {
    static DEFAULT_SCHEME: OnceLock<[String; COLOR_SCHEME_SLOTS]> = OnceLock::new();
    DEFAULT_SCHEME.get_or_init(|| {
        let palette = PptxThemePalette::from_theme_xml(&drawingml_theme_xml("EasyOffice"))
            .unwrap_or_default();
        SLOT_TAGS.map(|(_, slot)| rgb_to_hex(palette.slot_rgb(slot)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scheme(first: &str) -> ColorScheme {
        let mut colors: Vec<String> = scheme_of_default().to_vec();
        colors[4] = first.to_string();
        ColorScheme::checked("테스트", &colors).expect("twelve colors")
    }

    #[test]
    fn a_color_scheme_goes_through_the_theme_and_back() {
        let settings = DeckSettings {
            show_loop: true,
            manual_advance: true,
            color_scheme: Some(scheme("AA0011")),
            ..DeckSettings::default()
        };
        let theme = theme_xml("EasyOffice", &settings);
        let props = pres_props_xml(&settings);
        let back = read_deck_settings(Some(&props), Some(&theme)).expect("read");
        assert_eq!(back, settings);
        assert!(theme.contains("<a:accent1><a:srgbClr val=\"AA0011\"/></a:accent1>"));
    }

    #[test]
    fn the_default_scheme_is_no_scheme() {
        let none = DeckSettings::default();
        let theme = theme_xml("EasyOffice", &none);
        let back = read_deck_settings(Some(&pres_props_xml(&none)), Some(&theme)).expect("read");
        assert_eq!(back, none);
    }

    #[test]
    fn handout_footer_round_trips_through_pptx_and_odp_and_honors_hf_flags() {
        use crate::{OdfCodec, OoxmlCodec, RichSlide, RichSlideDeck};

        let hf = HandoutFooter {
            date: SlideDate::Fixed("2026-12-03".to_string()),
            header: Some("분기 보고서 <1> & \"A\"".to_string()),
            footer: Some("대외비".to_string()),
            page_number: true,
        };
        let mut deck = RichSlideDeck {
            title: "테스트".to_string(),
            slides: vec![RichSlide {
                title: "표지".to_string(),
                bullets: vec!["항목 1".to_string()],
                ..RichSlide::default()
            }],
            settings: DeckSettings {
                handout_footer: hf.clone(),
                ..DeckSettings::default()
            },
            ..RichSlideDeck::default()
        };

        let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack pptx");
        let back_pptx = OoxmlCodec::unpack_pptx_rich(&pptx).expect("unpack pptx");
        assert_eq!(back_pptx.settings.handout_footer, hf);

        let odp = OdfCodec::pack_odp_rich(&back_pptx).expect("pack odp");
        let back_odp = OdfCodec::unpack_odp_rich(&odp).expect("unpack odp");
        assert_eq!(back_odp.settings.handout_footer, hf);

        // Auto date + no footer + no page number round-trips cleanly.
        deck.settings.handout_footer = HandoutFooter {
            date: SlideDate::Auto,
            header: Some("자동 날짜 머리글".to_string()),
            footer: None,
            page_number: false,
        };
        let pptx_auto = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack auto");
        let back_auto = OoxmlCodec::unpack_pptx_rich(&pptx_auto).expect("unpack auto");
        assert_eq!(
            back_auto.settings.handout_footer,
            deck.settings.handout_footer
        );

        // External handoutMaster with p:hf ftr="0" hides the footer placeholder text.
        let hidden_xml = r#"<p:handoutMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="hdr"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Visible Header</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:nvPr><p:ph type="ftr"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Hidden Footer</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:hf hdr="1" ftr="0" dt="0" sldNum="0"/></p:handoutMaster>"#;
        let parsed = read_handout_footer(hidden_xml);
        assert_eq!(parsed.header.as_deref(), Some("Visible Header"));
        assert_eq!(parsed.footer, None);
        assert_eq!(parsed.date, SlideDate::None);
        assert!(!parsed.page_number);

        // Fail-Closed on oversized header text.
        let mut oversized = deck;
        oversized.settings.handout_footer.header = Some("x".repeat(MAX_FOOTER_TEXT_BYTES + 1));
        assert!(OoxmlCodec::pack_pptx_rich(&oversized, false).is_err());
    }

    #[test]
    fn handout_master_has_its_own_theme_and_positioned_placeholders() {
        use crate::{OoxmlCodec, RichSlide, RichSlideDeck, ZipArchiveCodec, ZipSecurityPolicy};

        let deck = RichSlideDeck {
            title: "유인물".to_string(),
            slides: vec![RichSlide {
                title: "표지".to_string(),
                notes: "발표자 메모".to_string(),
                ..RichSlide::default()
            }],
            settings: DeckSettings {
                handout_footer: HandoutFooter {
                    date: SlideDate::Auto,
                    header: Some("머리글".to_string()),
                    footer: Some("바닥글".to_string()),
                    page_number: true,
                },
                ..DeckSettings::default()
            },
            ..RichSlideDeck::default()
        };
        let pptx = OoxmlCodec::pack_pptx_rich(&deck, false).expect("pack");
        let entries = ZipArchiveCodec::unpack(&pptx, &ZipSecurityPolicy::default()).expect("zip");
        let text = |path: &str| {
            let entry = entries
                .iter()
                .find(|e| e.path == path)
                .unwrap_or_else(|| panic!("{path} is in the package"));
            String::from_utf8(entry.data.clone()).expect("utf-8 part")
        };
        let rels = text("ppt/handoutMasters/_rels/handoutMaster1.xml.rels");
        assert!(rels.contains("../theme/theme3.xml"), "{rels}");
        assert!(
            !rels.contains("theme1.xml"),
            "the slide master theme is not shared: {rels}"
        );
        assert!(text("ppt/theme/theme3.xml").contains("EasyOffice Handout"));
        assert!(text("[Content_Types].xml").contains("/ppt/theme/theme3.xml"));
        assert!(text("ppt/notesMasters/_rels/notesMaster1.xml.rels").contains("theme2.xml"));

        let master = text(HANDOUT_MASTER_PATH);
        for (ph, x, y) in [
            ("hdr", 0, 0),
            ("dt", HANDOUT_PH_RIGHT_X, 0),
            ("ftr", 0, HANDOUT_PH_BOTTOM_Y),
            ("sldNum", HANDOUT_PH_RIGHT_X, HANDOUT_PH_BOTTOM_Y),
        ] {
            let sp = extract_balanced_elements(&master, "p:sp")
                .into_iter()
                .map(|(_, sp)| sp)
                .find(|sp| extract_attr(sp, "<p:ph", "type") == Some(ph))
                .unwrap_or_else(|| panic!("{ph} placeholder"));
            assert!(
                sp.contains(&format!("<a:off x=\"{x}\" y=\"{y}\"/>"))
                    && sp.contains(&format!(
                        "<a:ext cx=\"{HANDOUT_PH_W}\" cy=\"{HANDOUT_PH_H}\"/>"
                    )),
                "{ph} carries its a:xfrm: {sp}"
            );
        }
    }
}
