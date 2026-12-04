//! Custom slide shows (`p:custShowLst`) and sections (`p14:sectionLst` in `p:extLst`) of `ppt/presentation.xml`, PD-445.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained permissive Rust crate reads these lists; (2) the reader is the `XmlReader` the other
//! parts use and the lists are checked by [`crate::rich_slide_ext::finish_custom_shows`] and [`finish_sections`]; (3) element
//! names and the section extension URI follow ECMA-376 Part 1 §19.2.1.8 and `[MS-PPTX]` `p14:sectionLst`.
//! A custom show names its slides by relationship id (`p:sldId r:id`), a section by slide id (`p14:sldId id`); a reference to a
//! slide the deck does not have is dropped.

use std::collections::HashMap;
use std::fmt::Write;

use crate::pptx_rich_read::loc;
use crate::rich_slide_ext::{
    finish_custom_shows, finish_sections, CustomShow, DeckSection, MAX_CUSTOM_SHOWS, MAX_SECTIONS,
    MAX_SHOW_SLIDES,
};
use crate::xml_stream::{attr, XmlEvent, XmlReader};
use crate::{EasyOfficeError, XmlSanitizer};

const SECTION_EXT_URI: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";
const P14_NS: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const MAX_PRESENTATION_EVENTS: usize = 262_144;
/// `id` of the first `p:sldId` the writer makes (`255 + n`, n from 1).
const FIRST_SLIDE_ID: usize = 256;

/// `<p:custShowLst>` after `p:notesSz`, or nothing. Slide `i` is the relationship `rId{i+1}` of the presentation part.
pub(crate) fn cust_show_lst_xml(shows: &[CustomShow]) -> String {
    if shows.is_empty() {
        return String::new();
    }
    let mut out = String::from("<p:custShowLst>");
    for (id, show) in shows.iter().enumerate() {
        let _ = write!(
            out,
            "<p:custShow name=\"{}\" id=\"{id}\"><p:sldLst>",
            XmlSanitizer::escape(&show.name)
        );
        for &slide in &show.slides {
            let _ = write!(out, "<p:sldId r:id=\"rId{}\"/>", slide + 1);
        }
        out.push_str("</p:sldLst></p:custShow>");
    }
    out.push_str("</p:custShowLst>");
    out
}

/// `<p:extLst>` with the section list at the end of the presentation part, or nothing.
pub(crate) fn section_ext_xml(sections: &[DeckSection], slide_count: usize) -> String {
    if sections.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "<p:extLst><p:ext uri=\"{SECTION_EXT_URI}\"><p14:sectionLst xmlns:p14=\"{P14_NS}\">"
    );
    for (i, section) in sections.iter().enumerate() {
        let end = sections.get(i + 1).map_or(slide_count, |next| next.first);
        let _ = write!(
            out,
            "<p14:section name=\"{}\" id=\"{{00000000-0000-4000-8000-{:012X}}}\"><p14:sldIdLst>",
            XmlSanitizer::escape(&section.name),
            i + 1
        );
        for slide in section.first..end {
            let _ = write!(out, "<p14:sldId id=\"{}\"/>", FIRST_SLIDE_ID + slide);
        }
        out.push_str("</p14:sldIdLst></p14:section>");
    }
    out.push_str("</p14:sectionLst></p:ext></p:extLst>");
    out
}

#[derive(Default)]
struct Raw {
    /// `(r:id, id)` of the deck's `p:sldId` entries in order.
    slides: Vec<(Option<String>, Option<String>)>,
    shows: Vec<(String, Vec<String>)>,
    sections: Vec<(String, Vec<String>)>,
}

fn scan(pres_xml: &str) -> Result<Raw, EasyOfficeError> {
    let mut raw = Raw::default();
    let mut reader = XmlReader::with_budget(pres_xml, MAX_PRESENTATION_EVENTS);
    let mut stack: Vec<&str> = Vec::new();
    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                let at = |i: usize| {
                    stack
                        .len()
                        .checked_sub(i)
                        .and_then(|k| stack.get(k))
                        .copied()
                };
                let (parent, grand) = (at(1).unwrap_or(""), at(2).unwrap_or(""));
                match (ln, parent, grand) {
                    ("sldId", "sldIdLst", "presentation") if raw.slides.len() < 4 * 2_000 => {
                        raw.slides.push((
                            attr(&attrs, "r:id").map(|v| v.into_owned()),
                            attr(&attrs, "id").map(|v| v.into_owned()),
                        ));
                    }
                    ("custShow", _, _) if raw.shows.len() <= MAX_CUSTOM_SHOWS => {
                        let name =
                            attr(&attrs, "name").map_or_else(String::new, |v| v.into_owned());
                        raw.shows.push((name, Vec::new()));
                    }
                    ("sldId", "sldLst", "custShow") => {
                        if let (Some((_, rids)), Some(rid)) =
                            (raw.shows.last_mut(), attr(&attrs, "r:id"))
                        {
                            if rids.len() <= MAX_SHOW_SLIDES {
                                rids.push(rid.into_owned());
                            }
                        }
                    }
                    ("section", _, _) if raw.sections.len() <= MAX_SECTIONS => {
                        let name =
                            attr(&attrs, "name").map_or_else(String::new, |v| v.into_owned());
                        raw.sections.push((name, Vec::new()));
                    }
                    ("sldId", "sldIdLst", "section") => {
                        if let (Some((_, ids)), Some(id)) =
                            (raw.sections.last_mut(), attr(&attrs, "id"))
                        {
                            if ids.len() <= 4 * 2_000 {
                                ids.push(id.into_owned());
                            }
                        }
                    }
                    _ => {}
                }
                stack.push(ln);
            }
            XmlEvent::End(_) => {
                stack.pop();
            }
            XmlEvent::Text(_) => {}
        }
    }
    Ok(raw)
}

/// The custom shows and sections of the presentation part. `slide_paths` is the slide parts in deck order and `rel_targets`
/// the presentation part's relationships (id to part path), the way [`crate::OoxmlCodec::ordered_pptx_slides`] reads them.
pub(crate) fn read_show_lists(
    pres_xml: &str,
    slide_paths: &[&str],
    rel_targets: &HashMap<String, String>,
) -> Result<(Vec<CustomShow>, Vec<DeckSection>), EasyOfficeError> {
    if !pres_xml.contains("custShow") && !pres_xml.contains("sectionLst") {
        return Ok((Vec::new(), Vec::new()));
    }
    let raw = scan(pres_xml)?;
    let (mut by_rid, mut by_id) = (HashMap::new(), HashMap::new());
    for (rid, id) in &raw.slides {
        let place = rid
            .as_ref()
            .and_then(|r| rel_targets.get(r))
            .and_then(|path| slide_paths.iter().position(|p| p == path));
        let Some(place) = place else { continue };
        if let Some(r) = rid {
            by_rid.entry(r.clone()).or_insert(place);
        }
        if let Some(i) = id {
            by_id.entry(i.clone()).or_insert(place);
        }
    }
    let shows = raw
        .shows
        .into_iter()
        .map(|(name, rids)| CustomShow {
            name,
            slides: rids.iter().filter_map(|r| by_rid.get(r).copied()).collect(),
        })
        .collect();
    let sections = raw
        .sections
        .into_iter()
        .filter_map(|(name, ids)| {
            let first = ids.iter().filter_map(|i| by_id.get(i).copied()).min()?;
            Some(DeckSection { name, first })
        })
        .collect();
    Ok((
        finish_custom_shows(shows, slide_paths.len())?,
        finish_sections(sections, slide_paths.len())?,
    ))
}
