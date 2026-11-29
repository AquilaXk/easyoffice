//! Custom SpreadsheetML table styles (`tableStyles`, `tableStyle`, `tableStyleElement`, `dxf`)
//! per ECMA-376 Part 1 `§18.8.14`, `§18.8.40-42`, `§18.18.77`, and Annex G (PD-231).
//!
//! Clean-room implementation directly from ECMA-376:
//! - Style element precedence strictly follows `ST_TableStyleType` override order (`wholeTable`
//!   first, corner header/total cell formats last).
//! - Built-in Annex G style family verification (`TableStyleLight1..21`,
//!   `TableStyleMedium1..28`, `TableStyleDark1..11`).
//! - Fail-closed parsing limits: maximum [`MAX_TABLE_STYLES`] custom styles per workbook,
//!   unique elements per style, and stripe sizes clamped to `1..=[MAX_STRIPE]`.

use std::collections::HashMap;
use std::fmt::Write;

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_tag_bodies, extract_tags_or_self_closing_with_attrs,
    extract_tags_with_attrs,
};
use crate::sheet_styling::xlsx_color::{ColorScheme, XlsxColor};
use crate::XmlSanitizer;

/// Maximum custom styles allowed in one workbook.
pub const MAX_TABLE_STYLES: usize = 1_000;
/// Maximum stripe width/height allowed by SpreadsheetML UI (`1..=9`).
pub const MAX_STRIPE: u8 = 9;

/// SpreadsheetML `ST_TableStyleType` regions ordered from lowest to highest cascade precedence
/// (ECMA-376 Part 1 `§18.18.77`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StyleElement {
    Whole,
    ColumnStripe1,
    ColumnStripe2,
    RowStripe1,
    RowStripe2,
    LastColumn,
    FirstColumn,
    Header,
    Total,
    FirstHeader,
    LastHeader,
    FirstTotal,
    LastTotal,
}

impl StyleElement {
    pub const ALL: [Self; 13] = [
        Self::Whole,
        Self::ColumnStripe1,
        Self::ColumnStripe2,
        Self::RowStripe1,
        Self::RowStripe2,
        Self::LastColumn,
        Self::FirstColumn,
        Self::Header,
        Self::Total,
        Self::FirstHeader,
        Self::LastHeader,
        Self::FirstTotal,
        Self::LastTotal,
    ];

    /// ECMA-376 `tableStyleElement/@type` token.
    pub const fn xlsx(self) -> &'static str {
        match self {
            Self::Whole => "wholeTable",
            Self::ColumnStripe1 => "firstColumnStripe",
            Self::ColumnStripe2 => "secondColumnStripe",
            Self::RowStripe1 => "firstRowStripe",
            Self::RowStripe2 => "secondRowStripe",
            Self::LastColumn => "lastColumn",
            Self::FirstColumn => "firstColumn",
            Self::Header => "headerRow",
            Self::Total => "totalRow",
            Self::FirstHeader => "firstHeaderCell",
            Self::LastHeader => "lastHeaderCell",
            Self::FirstTotal => "firstTotalCell",
            Self::LastTotal => "lastTotalCell",
        }
    }

    /// Compact JSON key used by the editor UI layer.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Whole => "w",
            Self::ColumnStripe1 => "c1",
            Self::ColumnStripe2 => "c2",
            Self::RowStripe1 => "r1",
            Self::RowStripe2 => "r2",
            Self::LastColumn => "lc",
            Self::FirstColumn => "fc",
            Self::Header => "h",
            Self::Total => "t",
            Self::FirstHeader => "fh",
            Self::LastHeader => "lh",
            Self::FirstTotal => "ft",
            Self::LastTotal => "lt",
        }
    }

    pub fn from_xlsx(name: &str) -> Option<Self> {
        match name {
            "wholeTable" => Some(Self::Whole),
            "firstColumnStripe" => Some(Self::ColumnStripe1),
            "secondColumnStripe" => Some(Self::ColumnStripe2),
            "firstRowStripe" => Some(Self::RowStripe1),
            "secondRowStripe" => Some(Self::RowStripe2),
            "lastColumn" => Some(Self::LastColumn),
            "firstColumn" => Some(Self::FirstColumn),
            "headerRow" => Some(Self::Header),
            "totalRow" => Some(Self::Total),
            "firstHeaderCell" => Some(Self::FirstHeader),
            "lastHeaderCell" => Some(Self::LastHeader),
            "firstTotalCell" => Some(Self::FirstTotal),
            "lastTotalCell" => Some(Self::LastTotal),
            _ => None,
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "w" => Some(Self::Whole),
            "c1" => Some(Self::ColumnStripe1),
            "c2" => Some(Self::ColumnStripe2),
            "r1" => Some(Self::RowStripe1),
            "r2" => Some(Self::RowStripe2),
            "lc" => Some(Self::LastColumn),
            "fc" => Some(Self::FirstColumn),
            "h" => Some(Self::Header),
            "t" => Some(Self::Total),
            "fh" => Some(Self::FirstHeader),
            "lh" => Some(Self::LastHeader),
            "ft" => Some(Self::FirstTotal),
            "lt" => Some(Self::LastTotal),
            _ => None,
        }
    }
}

/// Supported border line weights rendered in sheet grid and `<border>` XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableLine {
    Thin,
    Medium,
    Thick,
    Double,
}

impl TableLine {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Thin => "thin",
            Self::Medium => "medium",
            Self::Thick => "thick",
            Self::Double => "double",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "thin" => Some(Self::Thin),
            "medium" => Some(Self::Medium),
            "thick" => Some(Self::Thick),
            "double" => Some(Self::Double),
            _ => None,
        }
    }

    /// Maps `ST_BorderStyle` (ECMA-376 `§18.18.3`) to the four renderable table weights.
    fn from_xlsx(style: &str) -> Option<Self> {
        match style {
            "" | "none" => None,
            "medium" | "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => {
                Some(Self::Medium)
            }
            "thick" => Some(Self::Thick),
            "double" => Some(Self::Double),
            _ => Some(Self::Thin),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TableEdge {
    pub line: TableLine,
    pub color: u32,
}

/// Compact edge keys ordered `[top, bottom, left, right, horizontal, vertical]`.
pub const EDGE_KEYS: [&str; 6] = ["t", "b", "l", "r", "h", "v"];
const EDGE_TAGS: [&str; 6] = ["top", "bottom", "left", "right", "horizontal", "vertical"];

/// Visual subset of an ECMA-376 `<dxf>` applied to one table style region.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct StyleFormat {
    pub fill: Option<u32>,
    pub color: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub edges: [Option<TableEdge>; 6],
    pub stripe: u8,
}

impl StyleFormat {
    pub fn is_empty(&self) -> bool {
        self.fill.is_none()
            && self.color.is_none()
            && !self.bold
            && !self.italic
            && self.edges.iter().all(Option::is_none)
    }
}

/// Custom table style definition carrying at most one entry per [`StyleElement`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct TableStyleDef {
    pub elements: Vec<(StyleElement, StyleFormat)>,
}

impl TableStyleDef {
    pub fn within_bounds(&self) -> bool {
        let mut seen = 0u16;
        if self.elements.len() > StyleElement::ALL.len() {
            return false;
        }
        for (elem, fmt) in &self.elements {
            if fmt.stripe > MAX_STRIPE {
                return false;
            }
            let bit = 1u16 << (*elem as u8);
            if seen & bit != 0 {
                return false;
            }
            seen |= bit;
        }
        true
    }
}

/// Returns `true` iff `name` matches one of the 60 ECMA-376 Annex G built-in table styles.
pub fn is_builtin_table_style(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix("TableStyle") else {
        return false;
    };
    let (limit, digits) = if let Some(d) = suffix.strip_prefix("Light") {
        (21u8, d)
    } else if let Some(d) = suffix.strip_prefix("Medium") {
        (28u8, d)
    } else if let Some(d) = suffix.strip_prefix("Dark") {
        (11u8, d)
    } else {
        return false;
    };
    let bytes = digits.as_bytes();
    let num = match bytes.len() {
        1 => bytes[0].wrapping_sub(b'0'),
        2 if bytes[0] >= b'1' && bytes[0] <= b'9' && bytes[1].is_ascii_digit() => {
            (bytes[0] - b'0') * 10 + (bytes[1] - b'0')
        }
        _ => return false,
    };
    (1..=limit).contains(&num)
}

// ---- XML reader ----

fn resolve_first_color(colors: &ColorScheme, fragment: &str, tags: &[&str]) -> Option<u32> {
    tags.iter().find_map(|tag| {
        let found = extract_tags_or_self_closing_with_attrs(fragment, tag);
        match found.first().map(|(attrs, _)| colors.resolve(attrs)) {
            Some(XlsxColor::Rgb(rgb)) => Some(rgb),
            _ => None,
        }
    })
}

fn flag_enabled(font: &str, tag: &str) -> bool {
    extract_tags_or_self_closing_with_attrs(font, tag)
        .first()
        .is_some_and(|(attrs, _)| {
            !matches!(
                extract_attr_from_fragment(attrs, "val"),
                Some("0" | "false")
            )
        })
}

fn parse_dxf_format(dxf: &str, colors: &ColorScheme) -> StyleFormat {
    let mut format = StyleFormat {
        stripe: 1,
        ..StyleFormat::default()
    };
    if let Some(font) = extract_tag_bodies(dxf, "font").into_iter().next() {
        format.bold = flag_enabled(font, "b");
        format.italic = flag_enabled(font, "i");
        format.color = resolve_first_color(colors, font, &["color"]);
    }
    if let Some(fill) = extract_tag_bodies(dxf, "fill").into_iter().next() {
        if !fill.contains("patternType=\"none\"") {
            format.fill = resolve_first_color(colors, fill, &["bgColor", "fgColor"]);
        }
    }
    if let Some(border) = extract_tag_bodies(dxf, "border").into_iter().next() {
        for (slot, tag) in format.edges.iter_mut().zip(EDGE_TAGS) {
            let found = extract_tags_or_self_closing_with_attrs(border, tag);
            let Some((attrs, body)) = found.first() else {
                continue;
            };
            let line = extract_attr_from_fragment(attrs, "style").and_then(TableLine::from_xlsx);
            *slot = line.map(|line| TableEdge {
                line,
                color: resolve_first_color(colors, body, &["color"]).unwrap_or(0),
            });
        }
    }
    format
}

/// Parses non-built-in `<tableStyle>` definitions from `xl/styles.xml`, memoizing `<dxf>` entries
/// across elements and failing closed past [`MAX_TABLE_STYLES`].
pub(crate) fn parse_table_styles(
    styles_xml: &str,
    dxfs: &[&str],
    colors: &ColorScheme,
) -> HashMap<String, TableStyleDef> {
    let mut out = HashMap::new();
    let Some(block) = extract_tag_bodies(styles_xml, "tableStyles")
        .into_iter()
        .next()
    else {
        return out;
    };
    let mut dxf_cache: HashMap<usize, StyleFormat> = HashMap::new();
    for (attrs, body) in extract_tags_with_attrs(block, "tableStyle") {
        if out.len() >= MAX_TABLE_STYLES {
            break;
        }
        let Some(name) = extract_attr_from_fragment(attrs, "name").map(XmlSanitizer::unescape)
        else {
            continue;
        };
        if is_builtin_table_style(&name) || name.is_empty() || out.contains_key(&name) {
            continue;
        }
        let mut def = TableStyleDef::default();
        let mut seen_mask = 0u16;
        for (attrs, _) in extract_tags_or_self_closing_with_attrs(body, "tableStyleElement")
            .into_iter()
            .take(StyleElement::ALL.len() * 2)
        {
            let Some(element) =
                extract_attr_from_fragment(attrs, "type").and_then(StyleElement::from_xlsx)
            else {
                continue;
            };
            let elem_bit = 1u16 << (element as u8);
            if seen_mask & elem_bit != 0 {
                continue;
            }
            let Some(dxf_id) = extract_attr_from_fragment(attrs, "dxfId")
                .and_then(|raw| raw.trim().parse::<usize>().ok())
                .filter(|&id| id < dxfs.len())
            else {
                continue;
            };
            seen_mask |= elem_bit;
            let mut format = dxf_cache
                .entry(dxf_id)
                .or_insert_with(|| parse_dxf_format(dxfs[dxf_id], colors))
                .clone();
            if let Some(size) =
                extract_attr_from_fragment(attrs, "size").and_then(|s| s.trim().parse::<u8>().ok())
            {
                format.stripe = size.clamp(1, MAX_STRIPE);
            }
            if !format.is_empty() {
                def.elements.push((element, format));
            }
        }
        out.insert(name, def);
    }
    out
}

// ---- XML writer ----

fn write_edge_xml(xml: &mut String, tag: &str, edge: Option<TableEdge>) {
    if let Some(edge) = edge {
        let _ = write!(
            xml,
            "<{tag} style=\"{}\"><color rgb=\"FF{:06X}\"/></{tag}>",
            edge.line.name(),
            edge.color
        );
    }
}

fn format_dxf_xml(format: &StyleFormat) -> String {
    let mut xml = String::from("<dxf>");
    if format.bold || format.italic || format.color.is_some() {
        xml.push_str("<font>");
        if format.bold {
            xml.push_str("<b/>");
        }
        if format.italic {
            xml.push_str("<i/>");
        }
        if let Some(color) = format.color {
            let _ = write!(xml, "<color rgb=\"FF{color:06X}\"/>");
        }
        xml.push_str("</font>");
    }
    if let Some(fill) = format.fill {
        let _ = write!(
            xml,
            "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF{fill:06X}\"/><bgColor rgb=\"FF{fill:06X}\"/></patternFill></fill>"
        );
    }
    if format.edges.iter().any(Option::is_some) {
        xml.push_str("<border>");
        // CT_Border child order (ECMA-376 §18.8.4): left, right, top, bottom, vertical, horizontal.
        for (edge_idx, tag) in [
            (2, "left"),
            (3, "right"),
            (0, "top"),
            (1, "bottom"),
            (5, "vertical"),
            (4, "horizontal"),
        ] {
            write_edge_xml(&mut xml, tag, format.edges[edge_idx]);
        }
        xml.push_str("</border>");
    }
    xml.push_str("</dxf>");
    xml
}

/// Serializes `<tableStyles ...>` and its referenced `<dxf>` items starting at `first_dxf`.
pub(crate) fn table_styles_xml<'a>(
    styles: impl IntoIterator<Item = (&'a str, &'a TableStyleDef)>,
    first_dxf: usize,
) -> (String, Vec<String>) {
    let mut dxfs: Vec<String> = Vec::new();
    let mut body = String::new();
    let mut count = 0usize;
    for (name, def) in styles.into_iter().take(MAX_TABLE_STYLES) {
        count += 1;
        let _ = write!(
            body,
            "<tableStyle name=\"{}\" pivot=\"0\" count=\"{}\">",
            XmlSanitizer::escape(name),
            def.elements.len()
        );
        for (element, format) in &def.elements {
            let _ = write!(
                body,
                "<tableStyleElement type=\"{}\" dxfId=\"{}\"",
                element.xlsx(),
                first_dxf + dxfs.len()
            );
            if format.stripe > 1 {
                let _ = write!(body, " size=\"{}\"", format.stripe);
            }
            body.push_str("/>");
            dxfs.push(format_dxf_xml(format));
        }
        body.push_str("</tableStyle>");
    }
    if count == 0 {
        return (String::new(), dxfs);
    }
    let xml = format!(
        "<tableStyles count=\"{count}\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\">{body}</tableStyles>"
    );
    (xml, dxfs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet_styling::xlsx_filter_dxf::dxf_bodies;

    #[test]
    fn built_in_names_cover_all_sixty_annex_g_styles_and_reject_invalid() {
        for ok in [
            "TableStyleLight1",
            "TableStyleLight21",
            "TableStyleMedium28",
            "TableStyleDark11",
            "TableStyleMedium2",
        ] {
            assert!(is_builtin_table_style(ok), "{ok}");
        }
        for bad in [
            "TableStyleLight22",
            "TableStyleMedium29",
            "TableStyleDark12",
            "TableStyleLight0",
            "TableStyleLight01",
            "TableStyle",
            "PivotStyleLight1",
            "Mine",
            "TableStyleMedium",
            "TableStyleLight-1",
        ] {
            assert!(!is_builtin_table_style(bad), "{bad}");
        }
        let all = (1..=21)
            .map(|n| format!("TableStyleLight{n}"))
            .chain((1..=28).map(|n| format!("TableStyleMedium{n}")))
            .chain((1..=11).map(|n| format!("TableStyleDark{n}")));
        assert_eq!(all.filter(|n| is_builtin_table_style(n)).count(), 60);
    }

    const STYLES: &str = concat!(
        "<styleSheet><dxfs count=\"4\">",
        "<dxf><font><b/><color rgb=\"FFFFFFFF\"/></font><fill><patternFill><bgColor rgb=\"FF1F4E78\"/></patternFill></fill></dxf>",
        "<dxf><fill><patternFill patternType=\"solid\"><fgColor theme=\"4\" tint=\"0.8\"/><bgColor theme=\"4\" tint=\"0.8\"/></patternFill></fill></dxf>",
        "<dxf><border><top style=\"double\"><color rgb=\"FF000000\"/></top><bottom style=\"hair\"><color indexed=\"10\"/></bottom><horizontal style=\"thin\"><color auto=\"1\"/></horizontal></border></dxf>",
        "<dxf><font><i/><b val=\"0\"/></font></dxf>",
        "</dxfs><tableStyles count=\"3\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\">",
        "<tableStyle name=\"Mine\" pivot=\"0\" count=\"4\">",
        "<tableStyleElement type=\"headerRow\" dxfId=\"0\"/>",
        "<tableStyleElement type=\"firstRowStripe\" dxfId=\"1\" size=\"2\"/>",
        "<tableStyleElement type=\"totalRow\" dxfId=\"2\"/>",
        "<tableStyleElement type=\"headerRow\" dxfId=\"3\"/>",
        "</tableStyle>",
        "<tableStyle name=\"TableStyleMedium2\" pivot=\"0\" count=\"1\"><tableStyleElement type=\"headerRow\" dxfId=\"0\"/></tableStyle>",
        "<tableStyle name=\"Broken\" pivot=\"0\" count=\"2\"><tableStyleElement type=\"headerRow\" dxfId=\"99\"/><tableStyleElement type=\"nope\" dxfId=\"0\"/></tableStyle>",
        "</tableStyles></styleSheet>"
    );

    #[test]
    fn custom_style_parses_colors_stripe_and_ignores_broken_entries() {
        let styles = parse_table_styles(STYLES, &dxf_bodies(STYLES), &ColorScheme::default());
        assert!(!styles.contains_key("TableStyleMedium2"));
        let mine = &styles["Mine"];
        let header = mine
            .elements
            .iter()
            .find(|(e, _)| *e == StyleElement::Header)
            .unwrap();
        assert_eq!(header.1.fill, Some(0x1F4E78));
        assert_eq!(header.1.color, Some(0xFFFFFF));
        assert!(header.1.bold);
        assert_eq!(
            mine.elements
                .iter()
                .filter(|(e, _)| *e == StyleElement::Header)
                .count(),
            1
        );
        let stripe = mine
            .elements
            .iter()
            .find(|(e, _)| *e == StyleElement::RowStripe1)
            .unwrap();
        assert_eq!(stripe.1.stripe, 2);
        assert_eq!(
            stripe.1.fill,
            Some(crate::sheet_styling::xlsx_view::apply_tint(0x4472C4, 0.8))
        );
        let total = mine
            .elements
            .iter()
            .find(|(e, _)| *e == StyleElement::Total)
            .unwrap();
        assert_eq!(
            total.1.edges[0],
            Some(TableEdge {
                line: TableLine::Double,
                color: 0
            })
        );
        assert_eq!(
            total.1.edges[1],
            Some(TableEdge {
                line: TableLine::Thin,
                color: 0xFF0000
            })
        );
        assert_eq!(
            total.1.edges[4],
            Some(TableEdge {
                line: TableLine::Thin,
                color: 0
            })
        );
        assert!(styles["Broken"].elements.is_empty());
        assert!(mine.within_bounds());
    }

    #[test]
    fn written_custom_style_roundtrips_cleanly() {
        let styles = parse_table_styles(STYLES, &dxf_bodies(STYLES), &ColorScheme::default());
        let mine = &styles["Mine"];
        let (xml, dxfs) = table_styles_xml([("Mine", mine)], 5);
        assert_eq!(dxfs.len(), mine.elements.len());
        assert!(xml.contains("dxfId=\"5\"") && xml.contains("dxfId=\"7\""));
        let padding = "<dxf/>".repeat(5);
        let file = format!(
            "<styleSheet><dxfs>{padding}{}</dxfs>{xml}</styleSheet>",
            dxfs.concat()
        );
        let again = parse_table_styles(&file, &dxf_bodies(&file), &ColorScheme::default());
        let sorted = |def: &TableStyleDef| {
            let mut e = def.elements.clone();
            e.sort_by_key(|(elem, _)| *elem as u8);
            e
        };
        assert_eq!(sorted(&again["Mine"]), sorted(mine));
        assert_eq!(table_styles_xml([], 0).0, "");
    }

    #[test]
    fn empty_dxfs_preserve_indexing_and_style_limit_is_enforced() {
        let xml = concat!(
            "<styleSheet><dxfs count=\"3\"><dxf/><dxf><font><b/></font><fill><patternFill><bgColor rgb=\"FFFF0000\"/></patternFill></fill></dxf><dxf/></dxfs>",
            "<tableStyles><tableStyle name=\"Red\"><tableStyleElement type=\"headerRow\" dxfId=\"1\"/><tableStyleElement type=\"totalRow\" dxfId=\"2\"/></tableStyle></tableStyles></styleSheet>"
        );
        let list = dxf_bodies(xml);
        assert_eq!(list.len(), 3);
        let styles = parse_table_styles(xml, &list, &ColorScheme::default());
        let header = &styles["Red"].elements[0];
        assert_eq!(
            (header.0, header.1.fill),
            (StyleElement::Header, Some(0xFF0000))
        );
        assert_eq!(styles["Red"].elements.len(), 1);
        let rule = crate::sheet_styling::sheet_rules::xlsx_rules::parse_dxf_styles(
            &list,
            &ColorScheme::default(),
        );
        assert_eq!(
            rule[1].bg,
            Some(0xFF0000),
            "a conditional format that names entry 1"
        );

        let mut flood = String::from("<styleSheet><dxfs><dxf><fill><patternFill><bgColor rgb=\"FF010203\"/></patternFill></fill></dxf></dxfs><tableStyles>");
        for n in 0..(MAX_TABLE_STYLES + 500) {
            let _ = write!(flood, "<tableStyle name=\"S{n}\"><tableStyleElement type=\"wholeTable\" dxfId=\"0\"/></tableStyle>");
        }
        flood.push_str("</tableStyles></styleSheet>");
        assert_eq!(
            parse_table_styles(&flood, &dxf_bodies(&flood), &ColorScheme::default()).len(),
            MAX_TABLE_STYLES
        );
    }

    #[test]
    fn one_big_dxf_named_by_every_element_of_a_thousand_styles_is_read_once() {
        let filler =
            "<border><top style=\"thin\"><color rgb=\"FF000000\"/></top></border>".repeat(16_000);
        let mut xml =
            format!("<styleSheet><dxfs><dxf><font><b/></font>{filler}</dxf></dxfs><tableStyles>");
        for n in 0..MAX_TABLE_STYLES {
            let _ = write!(xml, "<tableStyle name=\"S{n}\">");
            for e in StyleElement::ALL {
                let _ = write!(
                    xml,
                    "<tableStyleElement type=\"{}\" dxfId=\"0\"/>",
                    e.xlsx()
                );
            }
            xml.push_str("</tableStyle>");
        }
        xml.push_str("</tableStyles></styleSheet>");
        assert!(xml.len() > 1_000_000);
        let started = std::time::Instant::now();
        let styles = parse_table_styles(&xml, &dxf_bodies(&xml), &ColorScheme::default());
        assert_eq!(styles.len(), MAX_TABLE_STYLES);
        assert!(styles["S999"].elements.iter().all(|(_, f)| f.bold));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn within_bounds_rejects_duplicates_and_oversized_stripe() {
        let mut dup = TableStyleDef::default();
        dup.elements
            .push((StyleElement::Header, StyleFormat::default()));
        dup.elements
            .push((StyleElement::Header, StyleFormat::default()));
        assert!(!dup.within_bounds());

        let mut bad_stripe = TableStyleDef::default();
        bad_stripe.elements.push((
            StyleElement::RowStripe1,
            StyleFormat {
                stripe: MAX_STRIPE + 1,
                ..StyleFormat::default()
            },
        ));
        assert!(!bad_stripe.within_bounds());
    }
}
