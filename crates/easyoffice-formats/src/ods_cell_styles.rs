//! OpenDocument spreadsheet named cell styles (`<office:styles>` `<style:style style:family="table-cell">`)
//! and parent-style inheritance/override serialization for [`NamedCellStyle`].
//!
//! Reuse judgment (구현 원칙 3단계): (1) permissive ODF crates duplicate our streaming codec and do
//! not preserve `NamedCellStyle` metadata (`builtin_id`, `parts`, parent-override semantics);
//! (2) reuses `ods_default_style`, `ods_numfmt`, `sheet_look`, `sheet_cell_styles`, `rtf_xml_helpers`;
//! (3) clean-room OASIS ODF 1.2/1.3 named style reader/writer with Fail-Closed bounds.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_tags_or_self_closing_with_attrs,
    extract_tags_or_self_closing_with_attrs_limit, extract_tags_with_attrs,
};
use crate::sheet_styling::ods_default_style::{
    first_ods_font_family, length_to_pt, ods_color, parse_text_properties, quote_ods_font_family,
};
use crate::sheet_styling::ods_numfmt::{data_style_xml, read_data_styles};
use crate::sheet_styling::sheet_cell_styles::{
    valid_cell_style_name, NamedCellStyle, ALL_PARTS, MAX_BUILTIN_ID, MAX_CELL_STYLES,
};
use crate::sheet_styling::sheet_look::{ods_border_attrs, ods_border_edge, ods_borders_from};
use crate::sheet_styling::{
    clean_font_name, code_within_bounds, format_centipt, CellStyle, FontTable, HAlign, NumFmtTable,
    StyleKey, VAlign,
};
use crate::XmlSanitizer;

/// Maximum `<style:style>` tags inspected inside `<office:styles>` (Fail-Closed DoS bound).
const MAX_NAMED_STYLE_TAGS: usize = 4_096;
/// Maximum inheritance depth for `style:parent-style-name` chains (Fail-Closed cycle/depth bound).
pub(crate) const MAX_STYLE_INHERIT_DEPTH: usize = 16;
/// Maximum unique cell style references collected from `<office:body>` when lazily resolving named styles.
const MAX_BODY_STYLE_REFS: usize = 16_384;

/// Parsed workbook named cell styles from `styles.xml` `<office:styles>`.
#[derive(Debug, Default)]
pub(crate) struct OdsNamedStyles {
    pub(crate) styles: Vec<NamedCellStyle>,
    /// Maps unescaped `style:name` in `styles.xml` to 0-based index in `styles`.
    pub(crate) by_xml_name: HashMap<String, usize>,
    /// Workbook `<number:*>` data styles declared in `styles.xml` `<office:styles>`, available to
    /// both named styles and `<office:automatic-styles>` in `content.xml`.
    pub(crate) data_codes: HashMap<String, String>,
}

/// `style:cell-protect` attribute token for a cell style; `None` for the default locked state.
pub(crate) fn cell_protect(k: StyleKey) -> Option<&'static str> {
    match (k.unlocked(), k.force_locked(), k.formula_hidden()) {
        (true, _, false) => Some("none"),
        (true, _, true) => Some("formula-hidden"),
        (false, true, false) => Some("protected"),
        (false, _, true) => Some("protected formula-hidden"),
        (false, false, false) => None,
    }
}

/// Applies an ODF `style:cell-protect` value to `style`.
pub(crate) fn parse_cell_protect(value: &str, style: &mut CellStyle) {
    let tokens: Vec<&str> = value.split_whitespace().collect();
    let has = |t: &str| tokens.contains(&t);
    let hidden_all = has("hidden-and-protected");
    style.formula_hidden = has("formula-hidden") || hidden_all;
    let locked = has("protected") || hidden_all;
    style.unlocked = !locked;
    style.force_locked = locked;
}

/// Parses an ODF `style:rotation-angle` attribute into `-90..=90` degrees.
pub(crate) fn parse_ods_rotation(raw: &str) -> i16 {
    let Ok(mut deg) = raw.trim().parse::<i32>() else {
        return 0;
    };
    if (270..=359).contains(&deg) {
        deg -= 360;
    }
    if (-90..=90).contains(&deg) {
        deg as i16
    } else {
        0
    }
}

/// Emits `<style:table-cell-properties>` and `<style:paragraph-properties>`, adding explicit ODF
/// reset attributes whenever a cell clears a property inherited from `parent`.
pub(crate) fn cell_look_xml(k: StyleKey, parent: Option<&NamedCellStyle>) -> String {
    let mut cell = String::new();
    let parent_style = parent.map(|p| &p.style);
    if let Some(protect) = cell_protect(k) {
        let _ = write!(cell, " style:cell-protect=\"{protect}\"");
    } else if parent_style.is_some_and(|p| p.unlocked || p.force_locked || p.formula_hidden) {
        cell.push_str(" eo:clear-cell-protect=\"true\"");
    }
    if let Some(v) = k.v_align().ods() {
        let _ = write!(cell, " style:vertical-align=\"{v}\"");
    } else if parent_style.is_some_and(|p| p.v_align != VAlign::Bottom) {
        cell.push_str(" style:vertical-align=\"bottom\"");
    }
    if k.wrap() {
        cell.push_str(" fo:wrap-option=\"wrap\"");
    } else if parent_style.is_some_and(|p| p.wrap) {
        cell.push_str(" fo:wrap-option=\"no-wrap\"");
    }
    let rot = k.text_rotation();
    if rot != 0 {
        let _ = write!(cell, " style:rotation-angle=\"{rot}\"");
    } else if parent_style.is_some_and(|p| p.text_rotation != 0) {
        cell.push_str(" style:rotation-angle=\"0\"");
    }
    if let Some(rgb) = k.fill() {
        let _ = write!(cell, " fo:background-color=\"#{rgb:06x}\"");
    } else if parent_style.is_some_and(|p| p.fill.is_some()) {
        cell.push_str(" fo:background-color=\"transparent\"");
    }
    let borders = k.borders();
    cell.push_str(&ods_border_attrs(borders));
    if let Some(pb) = parent_style.map(|p| p.borders) {
        for (side, cur, par) in [
            ("top", borders.top, pb.top),
            ("right", borders.right, pb.right),
            ("bottom", borders.bottom, pb.bottom),
            ("left", borders.left, pb.left),
        ] {
            if cur.is_none() && !par.is_none() {
                let _ = write!(cell, " fo:border-{side}=\"none\"");
            }
        }
    }
    let mut xml = String::new();
    if !cell.is_empty() {
        let _ = write!(xml, "<style:table-cell-properties{cell}/>");
    }
    if let Some(h) = k.h_align().ods() {
        let _ = write!(xml, "<style:paragraph-properties fo:text-align=\"{h}\"/>");
    } else if parent_style.is_some_and(|p| p.h_align != HAlign::General) {
        xml.push_str("<style:paragraph-properties eo:clear-h-align=\"true\"/>");
    }
    xml
}

/// Emits `<style:text-properties .../>` attributes for `k` and optional `font_name`, adding explicit
/// reset attributes whenever a cell clears a text property inherited from `parent`.
pub(crate) fn text_properties_attrs(
    k: StyleKey,
    font_name: Option<&str>,
    parent: Option<&NamedCellStyle>,
) -> String {
    let mut props = String::new();
    let parent_style = parent.map(|p| &p.style);
    if k.bold() {
        props.push_str(" fo:font-weight=\"bold\"");
    } else if parent_style.is_some_and(|p| p.bold) {
        props.push_str(" fo:font-weight=\"normal\"");
    }
    if k.italic() {
        props.push_str(" fo:font-style=\"italic\"");
    } else if parent_style.is_some_and(|p| p.italic) {
        props.push_str(" fo:font-style=\"normal\"");
    }
    if k.underline() {
        props.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"");
    } else if parent_style.is_some_and(|p| p.underline) {
        props.push_str(" style:text-underline-style=\"none\"");
    }
    if k.strike() {
        props.push_str(" style:text-line-through-style=\"solid\"");
    } else if parent_style.is_some_and(|p| p.strike) {
        props.push_str(" style:text-line-through-style=\"none\"");
    }
    if let Some(centi) = k.size_centipt() {
        let _ = write!(props, " fo:font-size=\"{}pt\"", format_centipt(centi));
    } else if parent_style.is_some_and(|p| p.size_pt.is_some()) {
        props.push_str(" eo:clear-font-size=\"true\"");
    }
    if let Some(rgb) = k.font_color() {
        let _ = write!(props, " fo:color=\"#{rgb:06x}\"");
    } else if parent_style.is_some_and(|p| p.font_color.is_some()) {
        props.push_str(" style:use-window-font-color=\"true\"");
    }
    if let Some(name) = font_name {
        let _ = write!(props, " fo:font-family=\"{}\"", quote_ods_font_family(name));
    } else if parent.is_some_and(|p| p.font_name.is_some()) {
        props.push_str(" eo:clear-font=\"true\"");
    }
    props
}

/// Emits one `<style:style style:name="ce{index}" ...>` automatic cell style, wiring
/// `style:parent-style-name="eoCS{id}"` when `k.cell_style() != 0`.
pub(crate) fn automatic_cell_style_xml(
    index: usize,
    k: StyleKey,
    font_name: Option<&str>,
    named_styles: &[NamedCellStyle],
) -> String {
    let parent_id = k.cell_style();
    let parent = parent_id
        .checked_sub(1)
        .and_then(|idx| named_styles.get(usize::from(idx)));
    let parent_attr = if parent.is_some() {
        format!(" style:parent-style-name=\"eoCS{parent_id}\"")
    } else {
        String::new()
    };
    let data_attr = match k.num_fmt() {
        0 if parent.is_some_and(|p| p.num_fmt_code.is_some()) => {
            " eo:clear-data-style=\"true\"".to_string()
        }
        0 => String::new(),
        id => format!(" style:data-style-name=\"eonf{id}\""),
    };
    let props = text_properties_attrs(k, font_name, parent);
    let look = cell_look_xml(k, parent);
    format!(
        "<style:style style:name=\"ce{index}\" style:family=\"table-cell\"{parent_attr}{data_attr}>{look}<style:text-properties{props}/></style:style>"
    )
}

/// Emits `<number:*>` data styles and `<style:style style:family="table-cell">` entries for
/// `<office:styles>` in `styles.xml`.
pub(crate) fn named_cell_styles_xml(list: &[NamedCellStyle]) -> String {
    if list.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(list.len() * 192);
    for (i, entry) in list.iter().enumerate() {
        let id = i + 1;
        let data_attr = match entry.num_fmt_code.as_deref() {
            Some(code) if !code.is_empty() => {
                out.push_str(&data_style_xml(&format!("eoCSnf{id}"), code));
                format!(" style:data-style-name=\"eoCSnf{id}\"")
            }
            _ => String::new(),
        };
        let builtin_attr = entry
            .builtin_id
            .map_or_else(String::new, |b| format!(" eo:builtin-id=\"{b}\""));
        let parts_attr = if entry.parts != ALL_PARTS {
            format!(" eo:style-parts=\"{}\"", entry.parts)
        } else {
            String::new()
        };
        let key = entry.style.key();
        let look = cell_look_xml(key, None);
        let props = text_properties_attrs(key, entry.font_name.as_deref(), None);
        let _ = write!(
            out,
            "<style:style style:name=\"eoCS{id}\" style:display-name=\"{}\" style:family=\"table-cell\"{data_attr}{builtin_attr}{parts_attr}>{look}<style:text-properties{props}/></style:style>",
            XmlSanitizer::escape(&entry.name)
        );
    }
    out
}

/// Parses alignment, wrapping, rotation, borders and fill from a standalone style body.
pub(crate) fn parse_cell_look(body: &str, style: &mut CellStyle) {
    if let Some((attrs, _)) =
        extract_tags_or_self_closing_with_attrs(body, "style:paragraph-properties")
            .into_iter()
            .next()
    {
        style.h_align = extract_attr_from_fragment(attrs, "fo:text-align")
            .map_or(HAlign::General, HAlign::from_ods);
    }
    let Some((attrs, _)) =
        extract_tags_or_self_closing_with_attrs(body, "style:table-cell-properties")
            .into_iter()
            .next()
    else {
        return;
    };
    let get = |name: &str| extract_attr_from_fragment(attrs, name);
    if let Some(value) = get("style:cell-protect") {
        parse_cell_protect(value, style);
    }
    style.v_align = get("style:vertical-align").map_or(VAlign::Bottom, VAlign::from_ods);
    style.wrap = get("fo:wrap-option") == Some("wrap");
    style.text_rotation = get("style:rotation-angle").map_or(0, parse_ods_rotation);
    style.fill = get("fo:background-color").and_then(ods_color);
    style.borders = ods_borders_from(get);
}

fn is_reserved_style_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("standard")
        || trimmed.eq_ignore_ascii_case("normal")
        || trimmed.eq_ignore_ascii_case("hyperlink")
        || trimmed.eq_ignore_ascii_case("followed hyperlink")
        || trimmed == "표준"
        || trimmed == "eoLink"
        || trimmed == "eoLinkVisited"
}

/// Raw `<style:style style:family="table-cell">` declaration from `styles.xml` `<office:styles>`,
/// kept before resolving multi-level `style:parent-style-name` inheritance.
struct RawNamedStyle<'a> {
    xml_name: String,
    display_name: String,
    parent_xml_name: Option<String>,
    builtin_id: Option<u8>,
    parts: u8,
    attrs: &'a str,
    body: &'a str,
}

/// Applies explicit text, paragraph, and table-cell properties from `body` on top of `style`.
/// Returns `Some(Some(family))` when a font family was set, `Some(None)` when `eo:clear-font`
/// explicitly cleared the font, or `None` when the font attribute was absent.
fn overlay_style_body(style: &mut CellStyle, body: &str) -> Option<Option<String>> {
    let mut font_update = None;
    if let Some((props, _)) = extract_tags_or_self_closing_with_attrs(body, "style:text-properties")
        .into_iter()
        .next()
    {
        let get = |name: &str| extract_attr_from_fragment(props, name);
        if let Some(w) = get("fo:font-weight") {
            style.bold = w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600);
        }
        if let Some(s) = get("fo:font-style") {
            style.italic = s == "italic" || s == "oblique";
        }
        if let Some(u) = get("style:text-underline-style") {
            style.underline = u != "none";
        }
        if let Some(st) = get("style:text-line-through-style") {
            style.strike = st != "none";
        }
        if get("eo:clear-font-size") == Some("true") {
            style.size_pt = None;
        } else if let Some(raw) = get("fo:font-size") {
            style.size_pt = length_to_pt(raw)
                .map(|pt| (pt * 100.0).round() / 100.0)
                .filter(|pt| *pt >= 1.0);
        }
        if get("style:use-window-font-color") == Some("true") {
            style.font_color = None;
        } else if let Some(raw) = get("fo:color") {
            style.font_color = ods_color(raw);
        }
        if get("eo:clear-font") == Some("true") {
            font_update = Some(None);
        } else if let Some(family) = first_ods_font_family(props, true) {
            font_update = Some(Some(family));
        }
    }
    if let Some((p_attrs, _)) =
        extract_tags_or_self_closing_with_attrs(body, "style:paragraph-properties")
            .into_iter()
            .next()
    {
        if extract_attr_from_fragment(p_attrs, "eo:clear-h-align") == Some("true") {
            style.h_align = HAlign::General;
        } else if let Some(a) = extract_attr_from_fragment(p_attrs, "fo:text-align") {
            style.h_align = HAlign::from_ods(a);
        }
    }
    if let Some((c_attrs, _)) =
        extract_tags_or_self_closing_with_attrs(body, "style:table-cell-properties")
            .into_iter()
            .next()
    {
        let get = |name: &str| extract_attr_from_fragment(c_attrs, name);
        if get("eo:clear-cell-protect") == Some("true") {
            style.unlocked = false;
            style.force_locked = false;
            style.formula_hidden = false;
        } else if let Some(value) = get("style:cell-protect") {
            parse_cell_protect(value, style);
        }
        if let Some(v) = get("style:vertical-align") {
            style.v_align = VAlign::from_ods(v);
        }
        if let Some(w) = get("fo:wrap-option") {
            style.wrap = w == "wrap";
        }
        if let Some(rot) = get("style:rotation-angle") {
            style.text_rotation = parse_ods_rotation(rot);
        }
        if let Some(bg) = get("fo:background-color") {
            style.fill = ods_color(bg);
        }
        let all = get("fo:border").map(ods_border_edge);
        if let Some(edge) = get("fo:border-top").map(ods_border_edge).or(all) {
            style.borders.top = edge;
        }
        if let Some(edge) = get("fo:border-right").map(ods_border_edge).or(all) {
            style.borders.right = edge;
        }
        if let Some(edge) = get("fo:border-bottom").map(ods_border_edge).or(all) {
            style.borders.bottom = edge;
        }
        if let Some(edge) = get("fo:border-left").map(ods_border_edge).or(all) {
            style.borders.left = edge;
        }
    }
    font_update
}

type ResolvedNamed = (CellStyle, Option<String>, Option<String>);

/// Resolves one named style in `raws` with bounded parent-chain inheritance (`MAX_STYLE_INHERIT_DEPTH`, cycle-safe).
fn resolve_raw_named<'a>(
    idx: usize,
    raws: &[RawNamedStyle<'a>],
    by_name: &HashMap<String, usize>,
    data_codes: &HashMap<String, String>,
    cache: &mut [Option<ResolvedNamed>],
    visiting: &mut Vec<usize>,
) -> ResolvedNamed {
    if let Some(done) = &cache[idx] {
        return done.clone();
    }
    let raw = &raws[idx];
    let (mut style, mut num_fmt_code, mut font_name) = if visiting.len() < MAX_STYLE_INHERIT_DEPTH {
        raw.parent_xml_name
            .as_deref()
            .and_then(|p| by_name.get(p).copied())
            .filter(|p_idx| *p_idx != idx && !visiting.contains(p_idx))
            .map(|p_idx| {
                visiting.push(idx);
                let resolved = resolve_raw_named(p_idx, raws, by_name, data_codes, cache, visiting);
                visiting.pop();
                resolved
            })
            .unwrap_or_else(|| (CellStyle::default(), None, None))
    } else {
        (CellStyle::default(), None, None)
    };
    if extract_attr_from_fragment(raw.attrs, "eo:clear-data-style") == Some("true") {
        num_fmt_code = None;
    } else if let Some(code) = extract_attr_from_fragment(raw.attrs, "style:data-style-name")
        .and_then(|data| data_codes.get(&*XmlSanitizer::unescape(data)))
        .filter(|code| code_within_bounds(code))
    {
        num_fmt_code = Some(code.clone());
    }
    if let Some(fam) = overlay_style_body(&mut style, raw.body) {
        font_name = fam.and_then(|f| clean_font_name(&f).map(str::to_string));
    }
    style.num_fmt = 0;
    style.font = 0;
    style.cell_style = 0;
    let res = (style, num_fmt_code, font_name);
    cache[idx] = Some(res.clone());
    res
}

/// Reads named `table-cell` styles from `<office:styles>` in `styles.xml` within `MAX_CELL_STYLES`,
/// resolving multi-level `style:parent-style-name` inheritance within `MAX_STYLE_INHERIT_DEPTH`.
pub(crate) fn parse_named_cell_styles(styles_xml: Option<&str>) -> OdsNamedStyles {
    let mut out = OdsNamedStyles::default();
    let Some(xml) = styles_xml else {
        return out;
    };
    let Some((_, office_styles)) = extract_tags_with_attrs(xml, "office:styles")
        .into_iter()
        .next()
    else {
        return out;
    };
    let data_codes = read_data_styles(office_styles);
    let mut raws: Vec<RawNamedStyle<'_>> = Vec::new();
    let mut raw_by_name: HashMap<String, usize> = HashMap::new();
    let mut seen_display = HashSet::new();
    for (attrs, body) in extract_tags_or_self_closing_with_attrs_limit(
        office_styles,
        "style:style",
        MAX_NAMED_STYLE_TAGS,
    ) {
        if raws.len() >= MAX_CELL_STYLES {
            break;
        }
        if extract_attr_from_fragment(attrs, "style:family") != Some("table-cell") {
            continue;
        }
        let Some(raw_xml_name) = extract_attr_from_fragment(attrs, "style:name") else {
            continue;
        };
        let xml_name = XmlSanitizer::unescape(raw_xml_name);
        if is_reserved_style_name(&xml_name) || raw_by_name.contains_key(&xml_name) {
            continue;
        }
        let display_name = extract_attr_from_fragment(attrs, "style:display-name")
            .map(XmlSanitizer::unescape)
            .unwrap_or_else(|| xml_name.clone());
        if is_reserved_style_name(&display_name) || !valid_cell_style_name(&display_name) {
            continue;
        }
        let lower = display_name.to_lowercase();
        if seen_display.contains(&lower) {
            continue;
        }
        let builtin_id = match extract_attr_from_fragment(attrs, "eo:builtin-id") {
            None => None,
            Some(raw) => match raw.trim().parse::<u8>() {
                Ok(id) if id > 0 && id <= MAX_BUILTIN_ID && !matches!(id, 8 | 9) => Some(id),
                _ => continue,
            },
        };
        let parts = match extract_attr_from_fragment(attrs, "eo:style-parts") {
            None => ALL_PARTS,
            Some(raw) => match raw.trim().parse::<u8>() {
                Ok(p) if p & !ALL_PARTS == 0 => p,
                _ => continue,
            },
        };
        let parent_xml_name = extract_attr_from_fragment(attrs, "style:parent-style-name")
            .map(XmlSanitizer::unescape)
            .filter(|p| !is_reserved_style_name(p));
        seen_display.insert(lower);
        let raw_idx = raws.len();
        raw_by_name.insert(xml_name.clone(), raw_idx);
        raws.push(RawNamedStyle {
            xml_name,
            display_name,
            parent_xml_name,
            builtin_id,
            parts,
            attrs,
            body,
        });
    }
    let mut cache: Vec<Option<ResolvedNamed>> = vec![None; raws.len()];
    let mut visiting = Vec::with_capacity(MAX_STYLE_INHERIT_DEPTH);
    for (raw_idx, raw) in raws.iter().enumerate() {
        let (style, num_fmt_code, font_name) = resolve_raw_named(
            raw_idx,
            &raws,
            &raw_by_name,
            &data_codes,
            &mut cache,
            &mut visiting,
        );
        let entry = NamedCellStyle {
            name: raw.display_name.clone(),
            builtin_id: raw.builtin_id,
            parts: raw.parts,
            style,
            num_fmt_code,
            font_name,
        };
        if entry.validate().is_err() {
            continue;
        }
        let idx = out.styles.len();
        out.styles.push(entry);
        out.by_xml_name.insert(raw.xml_name.clone(), idx);
    }
    out.data_codes = data_codes;
    out
}

/// Collects `table:style-name` and `table:default-cell-style-name` values appearing in `<office:body>`
/// of `content_xml` so unused named styles never consume workbook `NumFmtTable` / `FontTable` slots.
pub(crate) fn referenced_body_style_names(content_xml: &str) -> HashSet<String> {
    let body = content_xml
        .find("<office:body")
        .map_or(content_xml, |at| &content_xml[at..]);
    let mut refs = HashSet::new();
    for needle in ["table:style-name=", "table:default-cell-style-name="] {
        let mut rest = body;
        while let Some(pos) = rest.find(needle) {
            let after = &rest[pos + needle.len()..];
            // XML allows either quote character around an attribute value.
            let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
                rest = after;
                continue;
            };
            let value_and_rest = &after[1..];
            let Some(end) = value_and_rest.find(quote) else {
                break;
            };
            let val = &value_and_rest[..end];
            if !val.is_empty() && refs.len() < MAX_BODY_STYLE_REFS {
                refs.insert(XmlSanitizer::unescape(val));
            }
            rest = &value_and_rest[end + 1..];
        }
    }
    refs
}

/// Materializes a [`CellStyle`] for a cell directly using `entry` (1-based `style_id`), interning
/// its workbook number format and font into the active tables.
pub(crate) fn resolve_named_cell_style(
    entry: &NamedCellStyle,
    style_id: u16,
    num_fmts: &mut NumFmtTable,
    font_table: &mut FontTable,
) -> CellStyle {
    let mut style = entry.style;
    style.cell_style = style_id;
    if let Some(code) = entry.num_fmt_code.as_deref() {
        style.num_fmt = num_fmts.intern(code);
    }
    if let Some(font) = entry.font_name.as_deref() {
        style.font = font_table.intern(font);
    }
    style
}

/// Overlays explicit child automatic-style attributes (and ODF reset tokens) on top of a resolved
/// parent style.
pub(crate) fn overlay_child_style(
    parent: CellStyle,
    attrs: &str,
    body: &str,
    data_codes: &HashMap<String, String>,
    num_fmts: &mut NumFmtTable,
    font_table: &mut FontTable,
) -> CellStyle {
    let mut style = parent;
    if extract_attr_from_fragment(attrs, "eo:clear-data-style") == Some("true") {
        style.num_fmt = 0;
    } else if let Some(code) = extract_attr_from_fragment(attrs, "style:data-style-name")
        .and_then(|data| data_codes.get(&*XmlSanitizer::unescape(data)))
    {
        style.num_fmt = num_fmts.intern(code);
    }
    if let Some(fam) = overlay_style_body(&mut style, body) {
        style.font = fam.map_or(0, |f| font_table.intern(&f));
    }
    style
}

/// Raw automatic `table-cell` style declaration inside `content.xml` `<office:automatic-styles>`.
pub(crate) struct RawAutoCellStyle<'a> {
    pub(crate) name: String,
    pub(crate) parent: Option<String>,
    pub(crate) attrs: &'a str,
    pub(crate) body: &'a str,
}

/// Resolves automatic and directly referenced named `table-cell` styles across chained
/// `style:parent-style-name` hierarchies within `MAX_STYLE_INHERIT_DEPTH`, lazily interning
/// only named styles actually referenced by automatic styles or `<office:body>`.
pub(crate) struct AutoStyleResolver<'a> {
    raws: &'a [RawAutoCellStyle<'a>],
    auto_by_name: HashMap<&'a str, usize>,
    named: Option<&'a OdsNamedStyles>,
    data_codes: &'a HashMap<String, String>,
    named_cache: HashMap<usize, CellStyle>,
    auto_cache: Vec<Option<CellStyle>>,
    visiting: Vec<usize>,
}

impl<'a> AutoStyleResolver<'a> {
    pub(crate) fn new(
        raws: &'a [RawAutoCellStyle<'a>],
        named: Option<&'a OdsNamedStyles>,
        data_codes: &'a HashMap<String, String>,
    ) -> Self {
        let mut auto_by_name = HashMap::with_capacity(raws.len());
        for (idx, raw) in raws.iter().enumerate() {
            auto_by_name.insert(raw.name.as_str(), idx);
        }
        Self {
            raws,
            auto_by_name,
            named,
            data_codes,
            named_cache: HashMap::new(),
            auto_cache: vec![None; raws.len()],
            visiting: Vec::with_capacity(MAX_STYLE_INHERIT_DEPTH),
        }
    }

    pub(crate) fn resolve_named(
        &mut self,
        xml_name: &str,
        num_fmts: &mut NumFmtTable,
        font_table: &mut FontTable,
    ) -> Option<CellStyle> {
        let ns = self.named?;
        let n_idx = *ns.by_xml_name.get(xml_name)?;
        if let Some(&cached) = self.named_cache.get(&n_idx) {
            return Some(cached);
        }
        let entry = ns.styles.get(n_idx)?;
        let resolved = resolve_named_cell_style(entry, (n_idx + 1) as u16, num_fmts, font_table);
        self.named_cache.insert(n_idx, resolved);
        Some(resolved)
    }

    pub(crate) fn resolve_auto(
        &mut self,
        idx: usize,
        num_fmts: &mut NumFmtTable,
        font_table: &mut FontTable,
    ) -> CellStyle {
        if let Some(done) = self.auto_cache[idx] {
            return done;
        }
        let raw = &self.raws[idx];
        let parent_style = raw.parent.as_deref().and_then(|parent_name| {
            if self.visiting.len() < MAX_STYLE_INHERIT_DEPTH {
                if let Some(&p_idx) = self.auto_by_name.get(parent_name) {
                    if p_idx != idx && !self.visiting.contains(&p_idx) {
                        self.visiting.push(idx);
                        let resolved = self.resolve_auto(p_idx, num_fmts, font_table);
                        self.visiting.pop();
                        return Some(resolved);
                    }
                }
            }
            self.resolve_named(parent_name, num_fmts, font_table)
        });
        let resolved = if let Some(parent) = parent_style {
            overlay_child_style(
                parent,
                raw.attrs,
                raw.body,
                self.data_codes,
                num_fmts,
                font_table,
            )
        } else {
            let mut st = extract_tags_or_self_closing_with_attrs(raw.body, "style:text-properties")
                .into_iter()
                .next()
                .map_or_else(CellStyle::default, |(props, _)| {
                    parse_text_properties(props, font_table)
                });
            parse_cell_look(raw.body, &mut st);
            if let Some(code) = extract_attr_from_fragment(raw.attrs, "style:data-style-name")
                .and_then(|data| self.data_codes.get(&*XmlSanitizer::unescape(data)))
            {
                st.num_fmt = num_fmts.intern(code);
            }
            st
        };
        self.auto_cache[idx] = Some(resolved);
        resolved
    }
}

#[cfg(test)]
mod tests {
    use super::referenced_body_style_names;

    #[test]
    fn body_style_references_accept_either_quote_and_ignore_the_styles_part() {
        let xml =
            "<office:automatic-styles><style:style style:name=\"ce9\"/></office:automatic-styles>\
            <office:body><office:spreadsheet>\
            <table:table table:style-name='ta1'>\
            <table:table-cell table:style-name=\"ce1\"/>\
            <table:table-cell table:style-name='ce&amp;2'/>\
            <table:table-column table:default-cell-style-name='Heading'/>\
            <table:table-column table:default-cell-style-name=\"Result\"/>\
            <table:table-cell table:style-name=ce3/>\
            </table:table></office:spreadsheet></office:body>";
        let mut names: Vec<String> = referenced_body_style_names(xml).into_iter().collect();
        names.sort();
        assert_eq!(names, ["Heading", "Result", "ce&2", "ce1", "ta1"]);
    }
}
