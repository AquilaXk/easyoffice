//! XLSX worksheet extension `x14:sparklineGroups` (MS-XLSX 2.4.8 and 2.6.6 to 2.6.8, the 2010 extension of ECMA-376 18.2.10 `extLst`)
//! read and write for [`SheetSparklines`] (PD-406). Reuse judgement: see `sheet_sparkline.rs`; nothing is ported.
//!
//! The groups live in `<ext uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}">` of the worksheet's trailing `<extLst>`:
//! `x14:sparklineGroup` (attributes of the whole group, the eight `x14:color*` elements, the optional date axis `xm:f`) over
//! `x14:sparklines` of `x14:sparkline` (`xm:f` the data, `xm:sqref` the cell). An `<ext>` this module does not know is kept as
//! written and written back (`kept_ext`), unless it points at a part of the package (`rId...`), uses a namespace prefix it does not
//! declare itself or breaks a size limit: those cannot be carried over unchanged and are dropped, as every `<ext>` was before.
//! The count of everything a reader accepts is limited (`sheet_sparkline.rs`); what breaks a limit or does not parse is counted
//! in `rejected` and left out (Fail-Closed, the sheet itself still opens).

use std::fmt::Write;

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_tag_bodies, extract_tags_or_self_closing_with_attrs_limit,
    extract_tags_with_attrs,
};
use crate::sheet_styling::sheet_rules::CellBox;
use crate::sheet_styling::sheet_sparkline::{
    requoted_data_ref, valid_data_ref, AxisBound, EmptyCells, SheetSparklines, Sparkline,
    SparklineColors, SparklineGroup, SparklineKind, MAX_GROUP_DATA_CELLS, MAX_KEPT_EXTENSIONS,
    MAX_KEPT_EXTENSION_BYTES, MAX_SPARKLINES_PER_SHEET, MAX_SPARKLINE_GROUPS_PER_SHEET,
};
use crate::sheet_styling::xlsx_color::{ColorScheme, XlsxColor};
use crate::xml_stream::xml_part_guard::{
    attrs_of, general_ref_ok, has_forbidden_char, strict_reader, Scopes,
};
use crate::XmlSanitizer;
use quick_xml::events::{BytesStart, Event};

const SPARKLINE_EXT_URI: &str = "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}";
const X14_NS: &str = concat!(
    "http://schemas.micro",
    "soft.com/office/spreadsheetml/2009/9/main"
);
const XM_NS: &str = concat!(
    "http://schemas.micro",
    "soft.com/office/ex",
    "cel/2006/main"
);
/// Extensions the other readers of the worksheet consume (and the writer makes again from its model): they are not kept as text.
const HANDLED_EXT_URIS: [&str; 5] = [
    SPARKLINE_EXT_URI,
    "{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}",
    "{78C0D932-649D-46B8-A469-E5A362C6BD93}",
    "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}",
    "{4D0B5E1C-7A52-4C77-9F0A-2E6B1D93A8C4}",
];
const MAX_KEPT_ONE_BYTES: usize = 65_536;
const MAX_LINE_WEIGHT: f64 = 1_584.0;

fn is_handled(uri: &str) -> bool {
    HANDLED_EXT_URIS.iter().any(|h| h.eq_ignore_ascii_case(uri))
}

/// The body of the worksheet's own trailing `<extLst>`: the last one of the part, with nothing but the closing tag after it.
/// An `<extLst>` inside a rule or a table is not it.
fn worksheet_ext_list(sheet_xml: &str) -> Option<&str> {
    let body = extract_tags_with_attrs(sheet_xml, "extLst").pop()?.1;
    let end = body.as_ptr() as usize - sheet_xml.as_ptr() as usize + body.len();
    let tail = sheet_xml.get(end..)?.trim_start();
    tail.strip_prefix("</extLst>")?
        .trim()
        .starts_with("</worksheet>")
        .then_some(body)
}

fn flag(attrs: &str, name: &str) -> Option<bool> {
    match extract_attr_from_fragment(attrs, name) {
        None | Some("0" | "false") => Some(false),
        Some("1" | "true") => Some(true),
        Some(_) => None,
    }
}

fn number(attrs: &str, name: &str) -> Result<Option<f64>, ()> {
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

fn bound(attrs: &str, kind_name: &str, manual_name: &str) -> Result<AxisBound, ()> {
    match extract_attr_from_fragment(attrs, kind_name) {
        None | Some("individual") => Ok(AxisBound::Individual),
        Some("group") => Ok(AxisBound::Group),
        Some("custom") => Ok(AxisBound::Custom(
            number(attrs, manual_name)?.unwrap_or(0.0),
        )),
        Some(_) => Err(()),
    }
}

fn color_of(head: &str, tag: &str, scheme: &ColorScheme, default: u32) -> u32 {
    let Some((attrs, _)) = extract_tags_or_self_closing_with_attrs_limit(head, tag, 1)
        .into_iter()
        .next()
    else {
        return default;
    };
    match scheme.resolve(attrs) {
        XlsxColor::Rgb(rgb) => rgb,
        XlsxColor::Auto | XlsxColor::Unknown => default,
    }
}

/// One `x14:sparklineGroup`, with `budget` the sparklines the sheet may still take. `None` when the group does not parse.
fn parse_group(
    attrs: &str,
    body: &str,
    scheme: &ColorScheme,
    budget: &mut usize,
    rejected: &mut u32,
) -> Option<SparklineGroup> {
    let mut group = SparklineGroup::default();
    if let Some(name) = extract_attr_from_fragment(attrs, "type") {
        group.kind = SparklineKind::from_xlsx(name)?;
    }
    if let Some(name) = extract_attr_from_fragment(attrs, "displayEmptyCellsAs") {
        group.empty_cells = EmptyCells::from_name(name)?;
    }
    if let Some(weight) = number(attrs, "lineWeight").ok()? {
        if !(0.0..=MAX_LINE_WEIGHT).contains(&weight) {
            return None;
        }
        group.line_weight = weight;
    }
    group.min = bound(attrs, "minAxisType", "manualMin").ok()?;
    group.max = bound(attrs, "maxAxisType", "manualMax").ok()?;
    group.display_hidden = flag(attrs, "displayHidden")?;
    group.markers = flag(attrs, "markers")?;
    group.high = flag(attrs, "high")?;
    group.low = flag(attrs, "low")?;
    group.first = flag(attrs, "first")?;
    group.last = flag(attrs, "last")?;
    group.negative = flag(attrs, "negative")?;
    group.display_x_axis = flag(attrs, "displayXAxis")?;
    group.right_to_left = flag(attrs, "rightToLeft")?;
    let (head, list) = body.split_once("<x14:sparklines").unwrap_or((body, ""));
    let defaults = SparklineColors::default();
    group.colors = SparklineColors {
        series: color_of(head, "x14:colorSeries", scheme, defaults.series),
        negative: color_of(head, "x14:colorNegative", scheme, defaults.negative),
        axis: color_of(head, "x14:colorAxis", scheme, defaults.axis),
        markers: color_of(head, "x14:colorMarkers", scheme, defaults.markers),
        first: color_of(head, "x14:colorFirst", scheme, defaults.first),
        last: color_of(head, "x14:colorLast", scheme, defaults.last),
        high: color_of(head, "x14:colorHigh", scheme, defaults.high),
        low: color_of(head, "x14:colorLow", scheme, defaults.low),
    };
    if flag(attrs, "dateAxis")? {
        group.date_axis = extract_tag_bodies(head, "xm:f")
            .into_iter()
            .next()
            .map(XmlSanitizer::unescape)
            .and_then(|f| requoted_data_ref(&f));
    }
    // The cells the data of the group's sparklines hold, over all of them: past the budget the rest is left out (the page reads them
    // all when the group shares its axis).
    let mut group_cells = 0u64;
    for (_, item) in
        extract_tags_or_self_closing_with_attrs_limit(list, "x14:sparkline", *budget + 1)
    {
        let data = extract_tag_bodies(item, "xm:f")
            .into_iter()
            .next()
            .map(|f| XmlSanitizer::unescape(f.trim()));
        let cell = extract_tag_bodies(item, "xm:sqref")
            .into_iter()
            .next()
            .and_then(|s| CellBox::parse(s.trim()))
            .filter(|b| b.row0 == b.row1 && b.col0 == b.col1);
        let checked =
            data.and_then(|d| Some((valid_data_ref(&d)?.1.area(), requoted_data_ref(&d)?)));
        match (checked, cell) {
            (Some((cells, data)), Some(cell))
                if *budget > 0 && group_cells + cells <= MAX_GROUP_DATA_CELLS =>
            {
                *budget -= 1;
                group_cells += cells;
                group.sparklines.push(Sparkline {
                    data,
                    row: cell.row0,
                    col: cell.col0,
                });
            }
            _ => *rejected += 1,
        }
    }
    (!group.sparklines.is_empty()).then_some(group)
}

/// Whether an `<ext>` can be written back as it is read (PD-406, the checks of `xml_part_guard.rs` that viewProps uses too): one
/// well-formed `<ext>` element, small, with a `uri` that no other reader of the worksheet handles, no character outside XML 1.0, no
/// reference but the five predefined and character references, no comment, CDATA, DOCTYPE or processing instruction, every prefix
/// bound by an element on its way up (a declaration ends with its element), and no attribute of the relationships namespace under any
/// prefix (it names a part of the package that this text cannot take along).
pub(crate) fn keepable(xml: &str) -> bool {
    if xml.len() > MAX_KEPT_ONE_BYTES || has_forbidden_char(xml) {
        return false;
    }
    let mut reader = strict_reader(xml);
    let mut scopes = Scopes::default();
    let mut depth = 0usize;
    let mut closed = false;
    loop {
        let Ok(event) = reader.read_event() else {
            return false;
        };
        match event {
            Event::Start(e) => {
                if closed || !start_ok(&e, depth, &mut scopes) {
                    return false;
                }
                depth += 1;
            }
            Event::Empty(e) => {
                if closed || !start_ok(&e, depth, &mut scopes) {
                    return false;
                }
                scopes.leave();
                closed = depth == 0;
            }
            Event::End(_) => {
                scopes.leave();
                depth = depth.saturating_sub(1);
                closed = depth == 0;
            }
            Event::Text(t) => {
                if depth == 0 && !t.trim_ascii().is_empty() {
                    return false;
                }
            }
            Event::GeneralRef(r) => {
                if depth == 0 || !general_ref_ok(&r) {
                    return false;
                }
            }
            Event::Eof => return closed,
            Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::DocType(_)
            | Event::PI(_) => return false,
        }
    }
}

/// Whether the start tag `e` (at `depth`) may open a kept extension: the root is `<ext uri="...">` with a `uri` that is not handled
/// elsewhere, and the names and attributes pass the namespace scopes.
fn start_ok(e: &BytesStart<'_>, depth: usize, scopes: &mut Scopes) -> bool {
    let name = e.name().as_ref().to_string();
    let Some(attrs) = attrs_of(e) else {
        return false;
    };
    if scopes.enter(&name, &attrs).is_err() {
        return false;
    }
    depth > 0
        || (name == "ext"
            && attrs
                .iter()
                .find(|(k, _)| k == "uri")
                .is_some_and(|(_, uri)| !uri.is_empty() && !is_handled(uri)))
}

/// The sparklines and the unknown extensions of `sheet_xml`.
pub(crate) fn read_sparklines(sheet_xml: &str, scheme: &ColorScheme) -> SheetSparklines {
    let mut out = SheetSparklines::default();
    if !sheet_xml.contains("<ext") {
        return out;
    }
    let Some(list) = worksheet_ext_list(sheet_xml) else {
        return out;
    };
    let mut budget = MAX_SPARKLINES_PER_SHEET;
    let mut kept_bytes = 0usize;
    for (attrs, body) in extract_tags_or_self_closing_with_attrs_limit(list, "ext", usize::MAX) {
        let uri = extract_attr_from_fragment(attrs, "uri").unwrap_or("");
        if uri.eq_ignore_ascii_case(SPARKLINE_EXT_URI) {
            let groups = extract_tags_or_self_closing_with_attrs_limit(
                body,
                "x14:sparklineGroup",
                MAX_SPARKLINE_GROUPS_PER_SHEET + 1,
            );
            for (i, (group_attrs, group_body)) in groups.into_iter().enumerate() {
                if i >= MAX_SPARKLINE_GROUPS_PER_SHEET {
                    out.rejected += 1;
                    break;
                }
                match parse_group(
                    group_attrs,
                    group_body,
                    scheme,
                    &mut budget,
                    &mut out.rejected,
                ) {
                    Some(group) => out.groups.push(group),
                    None => out.rejected += 1,
                }
            }
        } else if !uri.is_empty() && !is_handled(uri) && !body.trim().is_empty() {
            let xml = format!("<ext{attrs}>{body}</ext>");
            if out.kept_ext.len() < MAX_KEPT_EXTENSIONS
                && kept_bytes + xml.len() <= MAX_KEPT_EXTENSION_BYTES
                && keepable(&xml)
            {
                kept_bytes += xml.len();
                out.kept_ext.push(xml);
            }
        }
    }
    out
}

fn push_color(out: &mut String, tag: &str, rgb: u32) {
    let _ = write!(out, "<x14:{tag} rgb=\"FF{rgb:06X}\"/>");
}

fn push_bound(out: &mut String, kind_name: &str, manual_name: &str, bound: AxisBound) {
    match bound {
        AxisBound::Individual => {}
        AxisBound::Group => {
            let _ = write!(out, " {kind_name}=\"group\"");
        }
        AxisBound::Custom(value) => {
            let _ = write!(out, " {kind_name}=\"custom\" {manual_name}=\"{value}\"");
        }
    }
}

/// The `<ext>` that carries the groups, or the empty text for a sheet with none.
pub(crate) fn sparkline_ext_xml(sparklines: &SheetSparklines) -> String {
    if sparklines.groups.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let _ = write!(
        out,
        "<ext uri=\"{SPARKLINE_EXT_URI}\" xmlns:x14=\"{X14_NS}\"><x14:sparklineGroups xmlns:xm=\"{XM_NS}\">"
    );
    for group in &sparklines.groups {
        let _ = write!(
            out,
            "<x14:sparklineGroup displayEmptyCellsAs=\"{}\"",
            group.empty_cells.name()
        );
        if group.kind != SparklineKind::Line {
            let _ = write!(out, " type=\"{}\"", group.kind.xlsx_name());
        }
        if group.date_axis.is_some() {
            out.push_str(" dateAxis=\"1\"");
        }
        let _ = write!(out, " lineWeight=\"{}\"", group.line_weight);
        for (name, on) in [
            ("displayHidden", group.display_hidden),
            ("markers", group.markers),
            ("high", group.high),
            ("low", group.low),
            ("first", group.first),
            ("last", group.last),
            ("negative", group.negative),
            ("displayXAxis", group.display_x_axis),
            ("rightToLeft", group.right_to_left),
        ] {
            if on {
                let _ = write!(out, " {name}=\"1\"");
            }
        }
        push_bound(&mut out, "minAxisType", "manualMin", group.min);
        push_bound(&mut out, "maxAxisType", "manualMax", group.max);
        out.push('>');
        let c = &group.colors;
        push_color(&mut out, "colorSeries", c.series);
        push_color(&mut out, "colorNegative", c.negative);
        push_color(&mut out, "colorAxis", c.axis);
        push_color(&mut out, "colorMarkers", c.markers);
        push_color(&mut out, "colorFirst", c.first);
        push_color(&mut out, "colorLast", c.last);
        push_color(&mut out, "colorHigh", c.high);
        push_color(&mut out, "colorLow", c.low);
        if let Some(axis) = &group.date_axis {
            let _ = write!(out, "<xm:f>{}</xm:f>", XmlSanitizer::escape(axis));
        }
        out.push_str("<x14:sparklines>");
        for s in &group.sparklines {
            let cell = CellBox::cell(s.row, s.col).to_a1();
            let _ = write!(
                out,
                "<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{cell}</xm:sqref></x14:sparkline>",
                XmlSanitizer::escape(&s.data)
            );
        }
        out.push_str("</x14:sparklines></x14:sparklineGroup>");
    }
    out.push_str("</x14:sparklineGroups></ext>");
    out
}

/// The kept unknown extensions, written one after the other.
pub(crate) fn kept_ext_xml(sparklines: &SheetSparklines) -> String {
    sparklines.kept_ext.concat()
}

#[cfg(test)]
#[path = "xlsx_sparklines_tests.rs"]
mod tests;
