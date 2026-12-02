//! Deck-wide PresentationML parts of [`crate::DeckSettings`] (`PD-398`, `PD-415`): `ppt/presProps.xml`
//! (`p:showPr loop`, `useTimings`) and the theme's `a:clrScheme` (12 color slots).
//!
//! Clean-room specification (`ECMA-376-1` §§19.2.1.27, 20.1.6.2):
//! - `a:clrScheme` defines the twelve canonical theme color slots in order: `dk1`, `lt1`, `dk2`, `lt2`,
//!   `accent1`..`accent6`, `hlink`, `folHlink` (fixed `COLOR_SCHEME_SLOTS = 12`).
//! - Uses `PptxThemePalette` to resolve slots and swaps only the `<a:clrScheme>` block inside the base theme.

use std::fmt::Write;
use std::sync::OnceLock;

use crate::ooxml_shared_parts::drawingml_theme_xml;
use crate::pptx_theme_color::{rgb_to_hex, PptxThemePalette, ThemeSlot};
use crate::rich_slide_ext::{ColorScheme, DeckSettings, ThemeFontScheme, COLOR_SCHEME_SLOTS};
use crate::rtf_xml_helpers::{extract_attr, extract_tag_bodies};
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
}
