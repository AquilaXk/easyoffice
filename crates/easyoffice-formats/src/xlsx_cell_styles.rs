//! `cellStyles` and `cellStyleXfs` reader/writer for `xl/styles.xml` (`ECMA-376-1` §§18.8.7, 18.8.9,
//! `PD-404` / `PD-415`): links workbook-level named styles via `xfId` into `cellStyleXfs` and tracks
//! `apply*` component masks without altering hyperlink built-in styles (`builtinId` 8 and 9).

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_tag_bodies, extract_tags_or_self_closing_with_attrs,
};
use crate::sheet_styling::sheet_cell_styles::{
    valid_cell_style_name, NamedCellStyle, MAX_CELL_STYLES, PART_ALIGNMENT, PART_BORDER, PART_FILL,
    PART_FONT, PART_NUMBER, PART_PROTECTION,
};
use crate::sheet_styling::xlsx_styles::MAX_CELL_STYLE_ENTRIES;
use crate::XmlSanitizer;

/// `builtinId` of the "Hyperlink" and "Followed Hyperlink" cell styles (ECMA-376 18.8.7): the writer and the reader of links keep them apart.
const BUILTIN_HYPERLINK: u32 = 8;
const BUILTIN_FOLLOWED_HYPERLINK: u32 = 9;

/// A `cellStyle` element: its name, the `cellStyleXfs` index of its format and its `builtinId`.
pub(crate) struct CellStyleEntry {
    pub(crate) name: String,
    pub(crate) xf_id: u32,
    pub(crate) builtin_id: Option<u32>,
}

/// The `cellStyle` elements of `styles.xml`, at most [`MAX_CELL_STYLE_ENTRIES`] of them.
pub(crate) fn read_cell_style_entries(styles_xml: &str) -> Vec<CellStyleEntry> {
    let Some(body) = extract_tag_bodies(styles_xml, "cellStyles")
        .into_iter()
        .next()
    else {
        return Vec::new();
    };
    extract_tags_or_self_closing_with_attrs(body, "cellStyle")
        .into_iter()
        .take(MAX_CELL_STYLE_ENTRIES)
        .filter_map(|(attrs, _)| {
            Some(CellStyleEntry {
                name: XmlSanitizer::unescape(extract_attr_from_fragment(attrs, "name")?),
                xf_id: extract_attr_from_fragment(attrs, "xfId")?.parse().ok()?,
                builtin_id: extract_attr_from_fragment(attrs, "builtinId")
                    .and_then(|v| v.parse().ok()),
            })
        })
        .collect()
}

/// The `cellStyleXfs` indexes of the "Hyperlink" and "Followed Hyperlink" cell styles (`builtinId` 8 and 9), whatever the style is
/// called.
pub(crate) fn hyperlink_style_xfs(entries: &[CellStyleEntry]) -> HashSet<u32> {
    entries
        .iter()
        .filter(|e| {
            matches!(
                e.builtin_id,
                Some(BUILTIN_HYPERLINK | BUILTIN_FOLLOWED_HYPERLINK)
            )
        })
        .map(|e| e.xf_id)
        .collect()
}

/// The entries that become named styles: not the standard style (`builtinId` 0 or the first format), not a hyperlink style (the links keep those), with a
/// name a style can have, the first of each name and of each `xfId` (a repeat is read as no style), at most [`MAX_CELL_STYLES`].
pub(crate) fn named_entries(entries: &[CellStyleEntry]) -> Vec<&CellStyleEntry> {
    let hyperlinks = hyperlink_style_xfs(entries);
    let (mut names, mut xfs) = (HashSet::new(), HashSet::new());
    entries
        .iter()
        .filter(|e| {
            // The first format is the standard style's, whatever its name is (a localized file names it `표준` and others).
            e.builtin_id != Some(0)
                && e.xf_id != 0
                && !hyperlinks.contains(&e.xf_id)
                && valid_cell_style_name(&e.name)
                && names.insert(e.name.to_lowercase())
                && xfs.insert(e.xf_id)
        })
        .take(MAX_CELL_STYLES)
        .collect()
}

/// The 1-based style id of each `cellStyleXfs` index a named style stands on.
pub(crate) fn style_ids_by_xf(named: &[&CellStyleEntry]) -> HashMap<u32, u16> {
    named
        .iter()
        .enumerate()
        .map(|(i, e)| (e.xf_id, (i + 1) as u16))
        .collect()
}

/// Which groups a `cellStyleXfs` format carries: an `apply*` attribute that is missing counts as set (as the spreadsheet program reads it).
pub(crate) fn parts_of(xf_attrs: &str) -> u8 {
    [
        ("applyNumberFormat", PART_NUMBER),
        ("applyAlignment", PART_ALIGNMENT),
        ("applyFont", PART_FONT),
        ("applyBorder", PART_BORDER),
        ("applyFill", PART_FILL),
        ("applyProtection", PART_PROTECTION),
    ]
    .iter()
    .filter(|(name, _)| {
        !matches!(
            extract_attr_from_fragment(xf_attrs, name),
            Some("0" | "false")
        )
    })
    .fold(0, |bits, (_, bit)| bits | bit)
}

/// `cellStyleXfs`: Normal, the "Hyperlink" style when a cell carries a link (font `hyperlink_font`), then one format per named style.
pub(crate) fn cell_style_xfs_xml(hyperlink_font: Option<usize>, named_xfs: &[String]) -> String {
    let normal = "<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/>";
    let count = 1 + usize::from(hyperlink_font.is_some()) + named_xfs.len();
    let named_bytes: usize = named_xfs.iter().map(String::len).sum();
    let mut out = String::with_capacity(64 + normal.len() + 140 + named_bytes);
    let _ = write!(out, "<cellStyleXfs count=\"{count}\">{normal}");
    if let Some(font_id) = hyperlink_font {
        let _ = write!(
            out,
            "<xf numFmtId=\"0\" fontId=\"{font_id}\" fillId=\"0\" borderId=\"0\" applyNumberFormat=\"0\" applyFill=\"0\" applyBorder=\"0\" applyAlignment=\"0\" applyProtection=\"0\"/>"
        );
    }
    for xf in named_xfs {
        out.push_str(xf);
    }
    out.push_str("</cellStyleXfs>");
    out
}

/// `cellStyles`: Normal, "Hyperlink" (`builtinId` 8) when a cell carries a link, then the named styles; `first_named_xf` is the
/// `cellStyleXfs` index of the first one.
pub(crate) fn cell_styles_xml(
    linked: bool,
    named: &[NamedCellStyle],
    first_named_xf: usize,
) -> String {
    let count = 1 + usize::from(linked) + named.len();
    let mut out = String::with_capacity(96 + named.len() * 64);
    let _ = write!(
        out,
        "<cellStyles count=\"{count}\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/>"
    );
    if linked {
        let _ = write!(
            out,
            "<cellStyle name=\"Hyperlink\" xfId=\"1\" builtinId=\"{BUILTIN_HYPERLINK}\"/>"
        );
    }
    for (i, style) in named.iter().enumerate() {
        let _ = write!(
            out,
            "<cellStyle name=\"{}\" xfId=\"{}\"",
            XmlSanitizer::escape(&style.name),
            first_named_xf + i
        );
        if let Some(id) = style.builtin_id {
            let _ = write!(out, " builtinId=\"{id}\"");
        }
        out.push_str("/>");
    }
    out.push_str("</cellStyles>");
    out
}
