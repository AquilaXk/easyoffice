//! OpenDocument spreadsheet sparklines (`calcext:sparkline-groups`, ODF 1.4+calcext extension schema).
//!
//! Emits and parses `<calcext:sparkline-groups>` inside `<table:table>` for [`SheetSparklines`].
//! Reuse judgment (구현 원칙 3단계): (1) permissive ODF crates do not cover `calcext:sparkline-groups`;
//! (2) existing crate primitives (`rtf_xml_helpers`, `ods_default_style`, `sheet_sparkline`, `XmlSanitizer`)
//! cover all XML, length, color, and reference parsing; (3) clean-room reader/writer written against
//! the ODF 1.4+calcext extension schema (`calcext:sparkline-groups`) with Fail-Closed bounds.

use std::fmt::Write;

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_balanced_elements,
    extract_tags_or_self_closing_with_attrs_limit,
};
use crate::sheet_styling::ods_default_style::{length_to_pt, ods_color};
use crate::sheet_styling::sheet_rules::CellBox;
use crate::sheet_styling::sheet_sparkline::{
    requoted_data_ref, valid_data_ref, AxisBound, EmptyCells, SheetSparklines, Sparkline,
    SparklineColors, SparklineGroup, SparklineKind, MAX_GROUP_DATA_CELLS, MAX_SPARKLINES_PER_SHEET,
    MAX_SPARKLINE_GROUPS_PER_SHEET, MAX_SPARKLINE_REF_CHARS,
};
use crate::{OdfCodec, SheetStyling, XmlSanitizer};

const MAX_LINE_WEIGHT_PT: f64 = 1_584.0;

/// Quotes an ODF sheet name when it contains characters outside ASCII/Unicode alphanumerics and `_`.
fn ods_sheet_token(name: &str) -> String {
    let plain = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if plain {
        name.to_string()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

/// Formats a single cell address as ODF `cellAddress` (`Sheet1.F2` or `'My Sheet'.F2`).
fn format_ods_cell_addr(sheet_name: &str, row: u32, col: u32) -> String {
    format!(
        "{}.{}",
        ods_sheet_token(sheet_name),
        CellBox::cell(row, col).to_a1()
    )
}

/// Splits an XLSX data reference into `(optional unquoted sheet name, range part)`.
fn split_xlsx_ref(text: &str) -> Option<(Option<String>, &str)> {
    if let Some(rest) = text.strip_prefix('\'') {
        let mut sheet = String::new();
        let mut chars = rest.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            if ch != '\'' {
                sheet.push(ch);
            } else if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                sheet.push('\'');
                chars.next();
            } else {
                let tail = rest.get(i + 1..)?.strip_prefix('!')?;
                return (!sheet.is_empty()).then_some((Some(sheet), tail));
            }
        }
        return None;
    }
    match text.split_once('!') {
        Some((s, tail)) if !s.is_empty() => Some((Some(s.to_string()), tail)),
        Some(_) => None,
        None => Some((None, text)),
    }
}

/// Converts a validated XLSX data reference (`Sheet1!$A$1:$E$1` or `A1:E1`) into an ODF
/// `cellRangeAddress` (`Sheet1.$A$1:Sheet1.$E$1` or `.A1:.E1`).
fn format_ods_data_ref(data_ref: &str) -> String {
    let Some((sheet, range)) = split_xlsx_ref(data_ref) else {
        return data_ref.to_string();
    };
    let prefix = sheet.map_or_else(String::new, |s| ods_sheet_token(&s));
    match range.split_once(':') {
        Some((a, b)) => format!("{prefix}.{a}:{prefix}.{b}"),
        None => format!("{prefix}.{range}"),
    }
}

/// Splits one ODF cell endpoint (`$Sheet1.$A$1`, `'My Sheet'.B2`, `.A1`, `A1`) into `(optional sheet, cell)`.
fn split_ods_endpoint(raw: &str) -> Option<(Option<String>, &str)> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let body = s.strip_prefix('$').unwrap_or(s);
    if let Some(quoted) = body.strip_prefix('\'') {
        let mut sheet = String::new();
        let mut chars = quoted.char_indices().peekable();
        while let Some((i, ch)) = chars.next() {
            if ch != '\'' {
                sheet.push(ch);
            } else if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                sheet.push('\'');
                chars.next();
            } else {
                let cell = quoted.get(i + 1..)?.strip_prefix('.')?;
                return (!sheet.is_empty() && !cell.is_empty()).then_some((Some(sheet), cell));
            }
        }
        return None;
    }
    if let Some((head, cell)) = s.rsplit_once('.') {
        if cell.is_empty() {
            return None;
        }
        let head = head.strip_prefix('$').unwrap_or(head);
        if head.is_empty() {
            return Some((None, cell));
        }
        return Some((Some(head.to_string()), cell));
    }
    Some((None, s))
}

/// Parses an ODF `cellAddress` (`Sheet1.F2`, `$Sheet1.$F$2`, `F2`) into zero-based `(row, col)`.
fn parse_ods_cell_addr(raw: &str) -> Option<(u32, u32)> {
    if raw.chars().count() > MAX_SPARKLINE_REF_CHARS {
        return None;
    }
    let (_, cell) = split_ods_endpoint(raw)?;
    let plain: String = cell.chars().filter(|c| *c != '$').collect();
    let box_cell = CellBox::parse(&plain)?;
    if box_cell.row0 != box_cell.row1
        || box_cell.col0 != box_cell.col1
        || box_cell.row0 > OdfCodec::MAX_ROWS
        || box_cell.col0 > OdfCodec::MAX_COLS
    {
        return None;
    }
    Some((box_cell.row0, box_cell.col0))
}

/// Parses an ODF `cellRangeAddress` (`Sheet1.A1:Sheet1.E1`, `$Sheet1.$A$1:$E$1`, `.A1:.E1`, `A1:E1`)
/// into a canonical XLSX data reference and its bounded cell count.
fn parse_ods_data_ref(raw: &str) -> Option<(u64, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_SPARKLINE_REF_CHARS * 2 {
        return None;
    }
    // Split on ':' outside single quotes.
    let mut quoted = false;
    let mut colon = None;
    for (i, ch) in trimmed.char_indices() {
        match ch {
            '\'' => quoted = !quoted,
            ':' if !quoted => {
                if colon.is_some() {
                    return None;
                }
                colon = Some(i);
            }
            _ => {}
        }
    }
    let (sheet, range_text) = match colon {
        Some(at) => {
            let (s1, c1) = split_ods_endpoint(&trimmed[..at])?;
            let (s2, c2) = split_ods_endpoint(&trimmed[at + 1..])?;
            if let (Some(a), Some(b)) = (&s1, &s2) {
                if a != b {
                    return None;
                }
            }
            (s1.or(s2), format!("{c1}:{c2}"))
        }
        None => {
            let (s1, c1) = split_ods_endpoint(trimmed)?;
            (s1, c1.to_string())
        }
    };
    let candidate = match sheet {
        Some(name) => format!("'{}'!{range_text}", name.replace('\'', "''")),
        None => range_text,
    };
    let (_, area) = valid_data_ref(&candidate)?;
    let canonical = requoted_data_ref(&candidate)?;
    Some((area.area(), canonical))
}

fn push_ods_bound(out: &mut String, kind_attr: &str, manual_attr: &str, bound: AxisBound) {
    match bound {
        AxisBound::Individual => {}
        AxisBound::Group => {
            let _ = write!(out, " {kind_attr}=\"group\"");
        }
        AxisBound::Custom(v) => {
            let _ = write!(out, " {kind_attr}=\"custom\" {manual_attr}=\"{v}\"");
        }
    }
}

/// Emits `<calcext:sparkline-groups>` for one worksheet table, or an empty string when none exist.
pub(crate) fn sparklines_xml(sheet_name: &str, sparklines: &SheetSparklines) -> String {
    if sparklines.groups.is_empty() {
        return String::new();
    }
    let mut out = String::from("<calcext:sparkline-groups>");
    for (idx, group) in sparklines.groups.iter().enumerate() {
        let _ = write!(
            out,
            "<calcext:sparkline-group calcext:id=\"eospk{idx}\" calcext:type=\"{}\" calcext:line-width=\"{}pt\" calcext:display-empty-cells-as=\"{}\"",
            group.kind.xlsx_name(),
            group.line_weight,
            group.empty_cells.name()
        );
        if let Some(axis) = &group.date_axis {
            let _ = write!(
                out,
                " calcext:date-axis=\"true\" eo:date-axis-range=\"{}\"",
                XmlSanitizer::escape(&format_ods_data_ref(axis))
            );
        }
        for (attr, on) in [
            ("calcext:display-hidden", group.display_hidden),
            ("calcext:markers", group.markers),
            ("calcext:high", group.high),
            ("calcext:low", group.low),
            ("calcext:first", group.first),
            ("calcext:last", group.last),
            ("calcext:negative", group.negative),
            ("calcext:display-x-axis", group.display_x_axis),
            ("calcext:right-to-left", group.right_to_left),
        ] {
            if on {
                let _ = write!(out, " {attr}=\"true\"");
            }
        }
        push_ods_bound(
            &mut out,
            "calcext:min-axis-type",
            "calcext:manual-min",
            group.min,
        );
        push_ods_bound(
            &mut out,
            "calcext:max-axis-type",
            "calcext:manual-max",
            group.max,
        );
        let c = &group.colors;
        let _ = write!(
            out,
            " calcext:color-series=\"#{:06x}\" calcext:color-negative=\"#{:06x}\" calcext:color-axis=\"#{:06x}\" calcext:color-markers=\"#{:06x}\" calcext:color-first=\"#{:06x}\" calcext:color-last=\"#{:06x}\" calcext:color-high=\"#{:06x}\" calcext:color-low=\"#{:06x}\"><calcext:sparklines>",
            c.series, c.negative, c.axis, c.markers, c.first, c.last, c.high, c.low
        );
        for s in &group.sparklines {
            let cell = format_ods_cell_addr(sheet_name, s.row, s.col);
            let data = format_ods_data_ref(&s.data);
            let _ = write!(
                out,
                "<calcext:sparkline calcext:cell-address=\"{}\" calcext:data-range=\"{}\"/>",
                XmlSanitizer::escape(&cell),
                XmlSanitizer::escape(&data)
            );
        }
        out.push_str("</calcext:sparklines></calcext:sparkline-group>");
    }
    out.push_str("</calcext:sparkline-groups>");
    out
}

fn parse_ods_flag(attrs: &str, name: &str) -> Option<bool> {
    match extract_attr_from_fragment(attrs, name) {
        None | Some("false" | "0") => Some(false),
        Some("true" | "1") => Some(true),
        Some(_) => None,
    }
}

fn parse_ods_number(attrs: &str, name: &str) -> Result<Option<f64>, ()> {
    match extract_attr_from_fragment(attrs, name) {
        None => Ok(None),
        Some(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or(()),
    }
}

fn parse_ods_line_width(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    let pt = length_to_pt(trimmed).or_else(|| trimmed.parse::<f64>().ok())?;
    (pt.is_finite() && (0.0..=MAX_LINE_WEIGHT_PT).contains(&pt)).then_some(pt)
}

fn parse_ods_bound(attrs: &str, kind_attr: &str, manual_attr: &str) -> Result<AxisBound, ()> {
    match extract_attr_from_fragment(attrs, kind_attr) {
        None | Some("individual") => Ok(AxisBound::Individual),
        Some("group") => Ok(AxisBound::Group),
        Some("custom") => Ok(AxisBound::Custom(
            parse_ods_number(attrs, manual_attr)?.unwrap_or(0.0),
        )),
        Some(_) => Err(()),
    }
}

fn parse_ods_color_attr(attrs: &str, name: &str, default: u32) -> u32 {
    extract_attr_from_fragment(attrs, name)
        .and_then(ods_color)
        .unwrap_or(default)
}

fn parse_ods_group(
    attrs: &str,
    body: &str,
    budget: &mut usize,
    rejected: &mut u32,
) -> Option<SparklineGroup> {
    let mut group = SparklineGroup::default();
    if let Some(kind) = extract_attr_from_fragment(attrs, "calcext:type") {
        group.kind = SparklineKind::from_xlsx(kind)?;
    }
    if let Some(empty) = extract_attr_from_fragment(attrs, "calcext:display-empty-cells-as") {
        group.empty_cells = EmptyCells::from_name(empty)?;
    }
    if let Some(width_raw) = extract_attr_from_fragment(attrs, "calcext:line-width") {
        group.line_weight = parse_ods_line_width(width_raw)?;
    }
    group.min = parse_ods_bound(attrs, "calcext:min-axis-type", "calcext:manual-min").ok()?;
    group.max = parse_ods_bound(attrs, "calcext:max-axis-type", "calcext:manual-max").ok()?;
    group.display_hidden = parse_ods_flag(attrs, "calcext:display-hidden")?;
    group.markers = parse_ods_flag(attrs, "calcext:markers")?;
    group.high = parse_ods_flag(attrs, "calcext:high")?;
    group.low = parse_ods_flag(attrs, "calcext:low")?;
    group.first = parse_ods_flag(attrs, "calcext:first")?;
    group.last = parse_ods_flag(attrs, "calcext:last")?;
    group.negative = parse_ods_flag(attrs, "calcext:negative")?;
    group.display_x_axis = parse_ods_flag(attrs, "calcext:display-x-axis")?;
    group.right_to_left = parse_ods_flag(attrs, "calcext:right-to-left")?;
    if parse_ods_flag(attrs, "calcext:date-axis")? {
        if let Some(raw_axis) = extract_attr_from_fragment(attrs, "eo:date-axis-range") {
            let unescaped = XmlSanitizer::unescape(raw_axis);
            group.date_axis = parse_ods_data_ref(&unescaped).map(|(_, canonical)| canonical);
        }
    }
    let defaults = SparklineColors::default();
    group.colors = SparklineColors {
        series: parse_ods_color_attr(attrs, "calcext:color-series", defaults.series),
        negative: parse_ods_color_attr(attrs, "calcext:color-negative", defaults.negative),
        axis: parse_ods_color_attr(attrs, "calcext:color-axis", defaults.axis),
        markers: parse_ods_color_attr(attrs, "calcext:color-markers", defaults.markers),
        first: parse_ods_color_attr(attrs, "calcext:color-first", defaults.first),
        last: parse_ods_color_attr(attrs, "calcext:color-last", defaults.last),
        high: parse_ods_color_attr(attrs, "calcext:color-high", defaults.high),
        low: parse_ods_color_attr(attrs, "calcext:color-low", defaults.low),
    };
    let mut group_cells = 0u64;
    for (item_attrs, _) in
        extract_tags_or_self_closing_with_attrs_limit(body, "calcext:sparkline", *budget + 1)
    {
        let cell = extract_attr_from_fragment(item_attrs, "calcext:cell-address")
            .map(XmlSanitizer::unescape)
            .and_then(|s| parse_ods_cell_addr(&s));
        let data = extract_attr_from_fragment(item_attrs, "calcext:data-range")
            .map(XmlSanitizer::unescape)
            .and_then(|s| parse_ods_data_ref(&s));
        match (data, cell) {
            (Some((cells, canonical)), Some((row, col)))
                if *budget > 0 && group_cells.saturating_add(cells) <= MAX_GROUP_DATA_CELLS =>
            {
                *budget -= 1;
                group_cells = group_cells.saturating_add(cells);
                group.sparklines.push(Sparkline {
                    data: canonical,
                    row,
                    col,
                });
            }
            _ => *rejected = rejected.saturating_add(1),
        }
    }
    (!group.sparklines.is_empty()).then_some(group)
}

/// Reads `<calcext:sparkline-groups>` for every worksheet table in `content_xml`.
pub(crate) fn read_sparklines(content_xml: &str, stylings: &mut [(String, SheetStyling)]) {
    if !content_xml.contains("sparkline-group") {
        return;
    }
    for (attrs, inner) in extract_balanced_elements(content_xml, "table:table") {
        let Some(name) =
            extract_attr_from_fragment(attrs, "table:name").map(XmlSanitizer::unescape)
        else {
            continue;
        };
        let Some((_, styling)) = stylings.iter_mut().find(|(n, _)| *n == name) else {
            continue;
        };
        let mut out = SheetSparklines::default();
        let mut budget = MAX_SPARKLINES_PER_SHEET;
        for (_, groups_body) in extract_balanced_elements(inner, "calcext:sparkline-groups") {
            let groups = extract_tags_or_self_closing_with_attrs_limit(
                groups_body,
                "calcext:sparkline-group",
                MAX_SPARKLINE_GROUPS_PER_SHEET + 1,
            );
            for (group_attrs, group_body) in groups {
                if out.groups.len() >= MAX_SPARKLINE_GROUPS_PER_SHEET {
                    out.rejected = out.rejected.saturating_add(1);
                    break;
                }
                match parse_ods_group(group_attrs, group_body, &mut budget, &mut out.rejected) {
                    Some(group) => out.groups.push(group),
                    None => out.rejected = out.rejected.saturating_add(1),
                }
            }
        }
        styling.sparklines = out;
    }
}
