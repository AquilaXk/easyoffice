//! Sparklines of one sheet (`[MS-XLSX]` §§2.4.8, 2.6.6–2.6.8 `x14:sparklineGroups`, `PD-406` / `PD-415`):
//! parses and emits the worksheet sparkline group extension within fail-closed `lineWeight` (`0..=1584`) and
//! group/series count limits, delegating SVG viewport geometry to `sheet-spark-svg.js`.
//!
//! A reader of untrusted files stops at the limits here: groups and sparklines per sheet, characters of a reference and cells of
//! the data a sparkline reads. What breaks a limit or does not parse is left out and counted (`rejected`); the sheet is not refused.

use crate::sheet_styling::sheet_chart::sheet_name_needs_quotes;
use crate::sheet_styling::sheet_rules::CellBox;

/// Groups of one sheet. A group is one set of options for many sparklines (the program makes one group per 삽입 command).
pub const MAX_SPARKLINE_GROUPS_PER_SHEET: usize = 1_024;
/// Sparklines of one sheet, over all of its groups. The page draws only the cells in view, so the count bounds memory, not drawing.
pub const MAX_SPARKLINES_PER_SHEET: usize = 100_000;
/// Cells of the data a sparkline reads (one row or column of a sheet is at most 16,384 cells).
pub const MAX_SPARKLINE_DATA_CELLS: u64 = 16_384;
/// Cells of the data of all the sparklines of one group together: a group that shares its axis is read whole to find its bounds.
pub const MAX_GROUP_DATA_CELLS: u64 = 2_000_000;
/// Characters of a data reference (`'Sheet name'!$B$2:$F$2`).
pub const MAX_SPARKLINE_REF_CHARS: usize = 255;
/// Unknown `<ext>` elements of the worksheet extension list kept as written, their number and their total size in bytes.
pub const MAX_KEPT_EXTENSIONS: usize = 32;
pub const MAX_KEPT_EXTENSION_BYTES: usize = 262_144;

/// `type` of a group: the program's `꺾은선형`, `열` and `승패` (`stacked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SparklineKind {
    #[default]
    Line,
    Column,
    WinLoss,
}

impl SparklineKind {
    pub(crate) const fn xlsx_name(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Column => "column",
            Self::WinLoss => "stacked",
        }
    }

    pub(crate) fn from_xlsx(name: &str) -> Option<Self> {
        match name {
            "line" => Some(Self::Line),
            "column" => Some(Self::Column),
            "stacked" => Some(Self::WinLoss),
            _ => None,
        }
    }

    /// The names of the page's JSON.
    pub const fn json_name(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Column => "column",
            Self::WinLoss => "winloss",
        }
    }

    pub fn from_json(name: &str) -> Option<Self> {
        match name {
            "line" => Some(Self::Line),
            "column" => Some(Self::Column),
            "winloss" => Some(Self::WinLoss),
            _ => None,
        }
    }
}

/// `displayEmptyCellsAs`: a gap, the points joined over the empty cells, or the empty cells read as zero (the schema default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptyCells {
    Gap,
    Span,
    #[default]
    Zero,
}

impl EmptyCells {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gap => "gap",
            Self::Span => "span",
            Self::Zero => "zero",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "gap" => Some(Self::Gap),
            "span" => Some(Self::Span),
            "zero" => Some(Self::Zero),
            _ => None,
        }
    }
}

/// `minAxisType` / `maxAxisType` with `manualMin` / `manualMax`: the bound of the vertical axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum AxisBound {
    /// Each sparkline scales to its own data.
    #[default]
    Individual,
    /// All sparklines of the group share the bound of the group's data.
    Group,
    Custom(f64),
}

impl AxisBound {
    /// Parses `individual` / `group` / `custom` axis attributes shared by XLSX (`x14`) and ODS (`calcext`).
    pub(crate) fn parse_xml(attrs: &str, kind_attr: &str, manual_attr: &str) -> Result<Self, ()> {
        use crate::rtf_xml_helpers::extract_attr_from_fragment;
        match extract_attr_from_fragment(attrs, kind_attr) {
            None | Some("individual") => Ok(Self::Individual),
            Some("group") => Ok(Self::Group),
            Some("custom") => {
                let manual = match extract_attr_from_fragment(attrs, manual_attr) {
                    None => 0.0,
                    Some(text) => text
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or(())?,
                };
                Ok(Self::Custom(manual))
            }
            Some(_) => Err(()),
        }
    }
}

/// One sparkline: the cells it reads (`Sheet1!B2:F2`, as the file writes it) and the cell it is drawn in (zero-based).
#[derive(Debug, Clone, PartialEq)]
pub struct Sparkline {
    pub data: String,
    pub row: u32,
    pub col: u32,
}

/// The colours of a group as `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparklineColors {
    pub series: u32,
    pub negative: u32,
    pub axis: u32,
    pub markers: u32,
    pub first: u32,
    pub last: u32,
    pub high: u32,
    pub low: u32,
}

impl Default for SparklineColors {
    /// What the program gives a new group: a dark blue line and red points.
    fn default() -> Self {
        Self {
            series: 0x37_60_92,
            negative: 0xD0_00_00,
            axis: 0x00_00_00,
            markers: 0xD0_00_00,
            first: 0xD0_00_00,
            last: 0xD0_00_00,
            high: 0xD0_00_00,
            low: 0xD0_00_00,
        }
    }
}

/// One `x14:sparklineGroup`.
#[derive(Debug, Clone, PartialEq)]
pub struct SparklineGroup {
    pub kind: SparklineKind,
    /// `lineWeight` in points (the schema default is 0.75).
    pub line_weight: f64,
    pub empty_cells: EmptyCells,
    pub display_hidden: bool,
    pub markers: bool,
    pub high: bool,
    pub low: bool,
    pub first: bool,
    pub last: bool,
    pub negative: bool,
    pub display_x_axis: bool,
    pub right_to_left: bool,
    pub min: AxisBound,
    pub max: AxisBound,
    /// The `xm:f` date axis reference and `dateAxis`; kept for the file, the page draws the points evenly spaced.
    pub date_axis: Option<String>,
    pub colors: SparklineColors,
    pub sparklines: Vec<Sparkline>,
}

impl Default for SparklineGroup {
    fn default() -> Self {
        Self {
            kind: SparklineKind::Line,
            line_weight: 0.75,
            empty_cells: EmptyCells::Zero,
            display_hidden: false,
            markers: false,
            high: false,
            low: false,
            first: false,
            last: false,
            negative: false,
            display_x_axis: false,
            right_to_left: false,
            min: AxisBound::Individual,
            max: AxisBound::Individual,
            date_axis: None,
            colors: SparklineColors::default(),
            sparklines: Vec::new(),
        }
    }
}

/// The sparklines of a sheet, and what a reader turned away or kept.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SheetSparklines {
    pub groups: Vec<SparklineGroup>,
    /// Groups and sparklines a reader left out: past a limit, a reference or a cell that does not parse.
    pub rejected: u32,
    /// Unknown `<ext>` elements of the worksheet's extension list, as written (`<ext uri="...">...</ext>`), written back on a save.
    pub kept_ext: Vec<String>,
}

impl SheetSparklines {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.kept_ext.is_empty()
    }

    pub fn count(&self) -> usize {
        self.groups.iter().map(|g| g.sparklines.len()).sum()
    }

    /// Whether the model keeps its limits and every sparkline sits inside a sheet of `max_row` rows and `max_col` columns: a save
    /// is refused otherwise.
    pub fn within_bounds(&self, max_row: u32, max_col: u32) -> bool {
        self.groups.len() <= MAX_SPARKLINE_GROUPS_PER_SHEET
            && self.count() <= MAX_SPARKLINES_PER_SHEET
            && self.groups.iter().all(|g| {
                g.line_weight.is_finite()
                    && (0.0..=1_584.0).contains(&g.line_weight)
                    && [g.min, g.max]
                        .iter()
                        .all(|b| !matches!(b, AxisBound::Custom(v) if !v.is_finite()))
                    && g.date_axis
                        .as_deref()
                        .is_none_or(|f| valid_data_ref(f).is_some())
                    && g.sparklines
                        .iter()
                        .map(|s| valid_data_ref(&s.data).map_or(u64::MAX, |(_, area)| area.area()))
                        .fold(0u64, u64::saturating_add)
                        <= MAX_GROUP_DATA_CELLS
            })
            && self
                .groups
                .iter()
                .flat_map(|g| &g.sparklines)
                .all(|s| s.row < max_row && s.col < max_col && valid_data_ref(&s.data).is_some())
            && self.kept_ext.len() <= MAX_KEPT_EXTENSIONS
            && self.kept_ext.iter().map(String::len).sum::<usize>() <= MAX_KEPT_EXTENSION_BYTES
            && self
                .kept_ext
                .iter()
                .all(|xml| crate::sheet_styling::xlsx_sparklines::keepable(xml))
    }
}

/// The sheet name part and the box of a data reference: `Sheet1!B2:F2`, `'My sheet'!$B$2:$F$2` or a range of the sheet that holds
/// the sparkline (`B2:F2`). `None` for a name, a whole row or column, a 3-D reference, a reference with an error or more cells than
/// [`MAX_SPARKLINE_DATA_CELLS`].
pub fn valid_data_ref(text: &str) -> Option<(Option<String>, CellBox)> {
    if text.is_empty() || text.chars().count() > MAX_SPARKLINE_REF_CHARS {
        return None;
    }
    let (sheet, range) = split_sheet(text)?;
    let plain: String = range.chars().filter(|c| *c != '$').collect();
    let area = CellBox::parse(&plain)?;
    let cells = u64::from(area.row1 - area.row0 + 1) * u64::from(area.col1 - area.col0 + 1);
    // A whole row or column parses as a box too: it reaches the last cell of the sheet.
    if cells > MAX_SPARKLINE_DATA_CELLS || area.row1 >= 1_048_575 || area.col1 >= 16_383 {
        return None;
    }
    Some((sheet, area))
}

/// `text` (a valid data reference) with its sheet name quoted by the one policy of the page and the charts
/// ([`sheet_name_needs_quotes`]): quotes a file wrote around a plain name go, and a name that needs them keeps them.
pub fn requoted_data_ref(text: &str) -> Option<String> {
    valid_data_ref(text)?;
    let (sheet, rest) = split_sheet(text)?;
    Some(match sheet {
        None => rest.to_string(),
        Some(name) if sheet_name_needs_quotes(&name) => {
            format!("'{}'!{rest}", name.replace('\'', "''"))
        }
        Some(name) => format!("{name}!{rest}"),
    })
}

/// Whether `name` may stand unquoted in front of `!` when a file is read: letters (of any script, as a file written by the program has
/// them), digits not first, `_` and `.`, and not a name the policy of [`sheet_name_needs_quotes`] reads as a cell (`Q1`), `R1C1` or a
/// boolean. A name with a space, a colon or another sign has to be quoted.
fn plain_sheet_name(name: &str) -> bool {
    let first_ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_');
    first_ok
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        && (!name.is_ascii() || !sheet_name_needs_quotes(&name.replace('.', "_")))
}

fn split_sheet(text: &str) -> Option<(Option<String>, &str)> {
    let first = text.chars().next()?;
    if first == '\'' {
        let mut name = String::new();
        let mut chars = text.char_indices().skip(1).peekable();
        while let Some((at, ch)) = chars.next() {
            if ch != '\'' {
                name.push(ch);
            } else if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                name.push('\'');
                chars.next();
            } else {
                let rest = text.get(at + 1..)?.strip_prefix('!')?;
                return (!name.is_empty()).then_some((Some(name), rest));
            }
        }
        return None;
    }
    match text.split_once('!') {
        Some((sheet, rest)) => plain_sheet_name(sheet).then_some((Some(sheet.to_string()), rest)),
        None => Some((None, text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_reference_is_a_box_with_an_optional_sheet() {
        let (sheet, area) = valid_data_ref("Sheet1!$B$2:$F$2").unwrap();
        assert_eq!(sheet.as_deref(), Some("Sheet1"));
        assert_eq!((area.row0, area.col0, area.row1, area.col1), (1, 1, 1, 5));
        let (sheet, _) = valid_data_ref("'O''Neil sheet'!B2:B9").unwrap();
        assert_eq!(sheet.as_deref(), Some("O'Neil sheet"));
        assert_eq!(valid_data_ref("B2:F2").unwrap().0, None);
    }

    #[test]
    fn what_is_not_a_bounded_box_is_refused() {
        for bad in [
            "",
            "Sheet1!B:B",
            "Sheet1!2:2",
            "Sheet1!A1:A16385",
            "Name",
            "Sheet1!#REF!",
            "'open!B2",
            "a b!B2",
            "Sheet1!A1:B2:C3",
            "S1:S3!A1",
        ] {
            assert!(valid_data_ref(bad).is_none(), "{bad}");
        }
        assert!(valid_data_ref(&format!("Sheet1!A1:A{MAX_SPARKLINE_DATA_CELLS}")).is_some());
        assert!(valid_data_ref(&format!("{}!A1", "x".repeat(300))).is_none());
    }
}
