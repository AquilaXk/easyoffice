//! Worksheet auto-filter model (PD-198) conforming to ECMA-376 Part 1 §18.3.2
//! (`autoFilter`, `filterColumn`, `filters`, `customFilters`, `dateGroupItem`, `top10`,
//! `dynamicFilter`, `colorFilter`) and §18.18.17 / §18.18.26 / §18.18.31.
//!
//! Columns are indexed by zero-based sheet column, date filters track proleptic Gregorian
//! calendar bounds (`MIN_DATE_YEAR..=MAX_DATE_YEAR`), and filtered-out rows are tracked
//! separately from user-hidden rows (`SheetStyling::hidden_rows`) as sorted disjoint runs.

use crate::CellBox;

/// Maximum rows (including header) permitted in an auto-filter range.
pub const MAX_FILTER_ROWS: u32 = 200_000;
/// Maximum filtered columns permitted per worksheet.
pub const MAX_FILTER_COLUMNS: usize = 256;
/// Maximum discrete values listed in a value filter.
pub const MAX_FILTER_VALUES: usize = 10_000;
/// Maximum Unicode scalar characters in a custom condition or discrete filter value.
pub const MAX_FILTER_TEXT_CHARS: usize = 255;
/// Maximum date group items permitted in a column filter.
pub const MAX_FILTER_DATE_GROUPS: usize = 10_000;
/// Maximum item count or percent permitted in a top/bottom filter.
pub const MAX_TOP_ITEMS: u32 = 1_000_000;
pub const MAX_TOP_PERCENT: u32 = 100;
/// Proleptic Gregorian year bounds supported by spreadsheet serial dates.
pub const MIN_DATE_YEAR: u16 = 1900;
pub const MAX_DATE_YEAR: u16 = 9999;

/// Comparison operator for a custom filter condition (ECMA-376 §18.18.31 `ST_FilterOperator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomOp {
    Equal,
    NotEqual,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
}

impl CustomOp {
    /// Serialized SpreadsheetML attribute value.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::NotEqual => "notEqual",
            Self::GreaterThan => "greaterThan",
            Self::GreaterThanOrEqual => "greaterThanOrEqual",
            Self::LessThan => "lessThan",
            Self::LessThanOrEqual => "lessThanOrEqual",
        }
    }

    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "equal" => Self::Equal,
            "notEqual" => Self::NotEqual,
            "greaterThan" => Self::GreaterThan,
            "greaterThanOrEqual" => Self::GreaterThanOrEqual,
            "lessThan" => Self::LessThan,
            "lessThanOrEqual" => Self::LessThanOrEqual,
            _ => return None,
        })
    }
}

/// One condition inside a custom column filter; omitted `op` evaluates as a whole-cell wildcard match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomCondition {
    pub op: Option<CustomOp>,
    pub text: String,
}

/// Date grouping granularity (ECMA-376 §18.18.17 `ST_DateTimeGrouping`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateUnit {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
}

impl DateUnit {
    /// Serialized `dateTimeGrouping` attribute value.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Month => "month",
            Self::Day => "day",
            Self::Hour => "hour",
            Self::Minute => "minute",
            Self::Second => "second",
        }
    }

    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "year" => Self::Year,
            "month" => Self::Month,
            "day" => Self::Day,
            "hour" => Self::Hour,
            "minute" => Self::Minute,
            "second" => Self::Second,
            _ => return None,
        })
    }
}

/// Selected date hierarchy node (`dateGroupItem`, ECMA-376 §18.3.2.4); finer fields below `unit` are zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateGroup {
    pub unit: DateUnit,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl DateGroup {
    /// Validates calendar and time ranges up to `self.unit` (including leap-year day counts).
    pub fn is_valid(&self) -> bool {
        let unit = self.unit;
        if !(MIN_DATE_YEAR..=MAX_DATE_YEAR).contains(&self.year) {
            return false;
        }
        if unit >= DateUnit::Month && !(1..=12).contains(&self.month) {
            return false;
        }
        if unit >= DateUnit::Day && !(1..=days_in_month(self.year, self.month)).contains(&self.day)
        {
            return false;
        }
        (unit < DateUnit::Hour || self.hour < 24)
            && (unit < DateUnit::Minute || self.minute < 60)
            && (unit < DateUnit::Second || self.second < 60)
    }
}

const MONTH_DAYS_LUT: [u8; 13] = [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// Days in `month` (`1..=12`) of proleptic Gregorian `year`, returning `0` for invalid months.
#[inline]
pub const fn days_in_month(year: u16, month: u8) -> u8 {
    if month < 1 || month > 12 {
        return 0;
    }
    if month == 2
        && year.is_multiple_of(4)
        && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    {
        return 29;
    }
    MONTH_DAYS_LUT[month as usize]
}

/// Filter predicate attached to one column of an auto-filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterCriteria {
    Values {
        blank: bool,
        values: Vec<String>,
        dates: Vec<DateGroup>,
    },
    Custom {
        and: bool,
        first: CustomCondition,
        second: Option<CustomCondition>,
    },
    Top {
        bottom: bool,
        percent: bool,
        count: u32,
    },
    Average {
        above: bool,
    },
    DynamicDate(DynamicDate),
    Color {
        font: bool,
        color: Option<u32>,
    },
}

/// Date-based `ST_DynamicFilterType` values (ECMA-376 §18.18.26, PD-238).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicDate {
    Today,
    Yesterday,
    Tomorrow,
    ThisWeek,
    LastWeek,
    NextWeek,
    ThisMonth,
    LastMonth,
    NextMonth,
    ThisQuarter,
    LastQuarter,
    NextQuarter,
    ThisYear,
    LastYear,
    NextYear,
    YearToDate,
    Q1,
    Q2,
    Q3,
    Q4,
    M1,
    M2,
    M3,
    M4,
    M5,
    M6,
    M7,
    M8,
    M9,
    M10,
    M11,
    M12,
}

impl DynamicDate {
    pub const ALL: [Self; 32] = [
        Self::Today,
        Self::Yesterday,
        Self::Tomorrow,
        Self::ThisWeek,
        Self::LastWeek,
        Self::NextWeek,
        Self::ThisMonth,
        Self::LastMonth,
        Self::NextMonth,
        Self::ThisQuarter,
        Self::LastQuarter,
        Self::NextQuarter,
        Self::ThisYear,
        Self::LastYear,
        Self::NextYear,
        Self::YearToDate,
        Self::Q1,
        Self::Q2,
        Self::Q3,
        Self::Q4,
        Self::M1,
        Self::M2,
        Self::M3,
        Self::M4,
        Self::M5,
        Self::M6,
        Self::M7,
        Self::M8,
        Self::M9,
        Self::M10,
        Self::M11,
        Self::M12,
    ];

    const NAMES: [&'static str; 32] = [
        "today",
        "yesterday",
        "tomorrow",
        "thisWeek",
        "lastWeek",
        "nextWeek",
        "thisMonth",
        "lastMonth",
        "nextMonth",
        "thisQuarter",
        "lastQuarter",
        "nextQuarter",
        "thisYear",
        "lastYear",
        "nextYear",
        "yearToDate",
        "Q1",
        "Q2",
        "Q3",
        "Q4",
        "M1",
        "M2",
        "M3",
        "M4",
        "M5",
        "M6",
        "M7",
        "M8",
        "M9",
        "M10",
        "M11",
        "M12",
    ];

    /// Serialized `type` attribute of `dynamicFilter` (ECMA-376 §18.18.26).
    #[inline]
    pub const fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "today" => Self::Today,
            "yesterday" => Self::Yesterday,
            "tomorrow" => Self::Tomorrow,
            "thisWeek" => Self::ThisWeek,
            "lastWeek" => Self::LastWeek,
            "nextWeek" => Self::NextWeek,
            "thisMonth" => Self::ThisMonth,
            "lastMonth" => Self::LastMonth,
            "nextMonth" => Self::NextMonth,
            "thisQuarter" => Self::ThisQuarter,
            "lastQuarter" => Self::LastQuarter,
            "nextQuarter" => Self::NextQuarter,
            "thisYear" => Self::ThisYear,
            "lastYear" => Self::LastYear,
            "nextYear" => Self::NextYear,
            "yearToDate" => Self::YearToDate,
            "Q1" => Self::Q1,
            "Q2" => Self::Q2,
            "Q3" => Self::Q3,
            "Q4" => Self::Q4,
            "M1" => Self::M1,
            "M2" => Self::M2,
            "M3" => Self::M3,
            "M4" => Self::M4,
            "M5" => Self::M5,
            "M6" => Self::M6,
            "M7" => Self::M7,
            "M8" => Self::M8,
            "M9" => Self::M9,
            "M10" => Self::M10,
            "M11" => Self::M11,
            "M12" => Self::M12,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterColumn {
    pub col: u32,
    pub criteria: FilterCriteria,
}

/// Auto-filter state for one worksheet range (header row at `range.row0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetFilter {
    pub range: CellBox,
    pub columns: Vec<FilterColumn>,
    pub hidden_buttons: Vec<u32>,
    pub hidden: Vec<(u32, u32)>,
}

impl SheetFilter {
    pub const fn new(range: CellBox) -> Self {
        Self {
            range,
            columns: Vec::new(),
            hidden_buttons: Vec::new(),
            hidden: Vec::new(),
        }
    }

    pub fn within_bounds(&self) -> bool {
        let r = self.range;
        r.row1 > r.row0
            && r.row1 - r.row0 < MAX_FILTER_ROWS
            && self
                .hidden
                .iter()
                .all(|&(first, last)| first > r.row0 && first <= last && last <= r.row1)
            && self.hidden.windows(2).all(|w| w[0].1 < w[1].0)
            && columns_within_bounds(&self.columns, &r)
            && hidden_buttons_within_bounds(&self.hidden_buttons, &r)
    }

    pub fn column(&self, col: u32) -> Option<&FilterColumn> {
        self.columns
            .binary_search_by_key(&col, |c| c.col)
            .ok()
            .map(|i| &self.columns[i])
    }

    pub fn has_criteria(&self) -> bool {
        !self.columns.is_empty()
    }

    pub fn hides(&self, row: u32) -> bool {
        crate::sheet_styling::xlsx_layout::run_contains(&self.hidden, row)
    }
}

pub(crate) fn columns_within_bounds(columns: &[FilterColumn], range: &CellBox) -> bool {
    let text_ok = |c: &CustomCondition| c.text.chars().count() <= MAX_FILTER_TEXT_CHARS;
    columns.len() <= MAX_FILTER_COLUMNS
        && columns.windows(2).all(|pair| pair[0].col < pair[1].col)
        && columns.iter().all(|c| {
            (range.col0..=range.col1).contains(&c.col)
                && criteria_within_bounds(&c.criteria, text_ok)
        })
}

pub(crate) fn hidden_buttons_within_bounds(buttons: &[u32], range: &CellBox) -> bool {
    buttons.len() <= (range.col1 - range.col0 + 1) as usize
        && buttons.windows(2).all(|pair| pair[0] < pair[1])
        && buttons
            .iter()
            .all(|c| (range.col0..=range.col1).contains(c))
}

fn criteria_within_bounds(c: &FilterCriteria, text_ok: impl Fn(&CustomCondition) -> bool) -> bool {
    match c {
        FilterCriteria::Values { values, dates, .. } => {
            values.len() <= MAX_FILTER_VALUES
                && dates.len() <= MAX_FILTER_DATE_GROUPS
                && values
                    .iter()
                    .all(|v| v.chars().count() <= MAX_FILTER_TEXT_CHARS)
                && dates.iter().all(DateGroup::is_valid)
        }
        FilterCriteria::Custom { first, second, .. } => {
            text_ok(first) && second.as_ref().is_none_or(text_ok)
        }
        FilterCriteria::Top { percent, count, .. } => {
            let max = if *percent {
                MAX_TOP_PERCENT
            } else {
                MAX_TOP_ITEMS
            };
            (1..=max).contains(count)
        }
        FilterCriteria::Average { .. } | FilterCriteria::DynamicDate(_) => true,
        FilterCriteria::Color { color, .. } => color.is_none_or(|c| c <= 0xFF_FFFF),
    }
}

pub(crate) fn color_criteria(
    columns: &[FilterColumn],
) -> impl Iterator<Item = (bool, Option<u32>)> + '_ {
    columns.iter().filter_map(|c| match c.criteria {
        FilterCriteria::Color { font, color } => Some((font, color)),
        _ => None,
    })
}

#[inline]
pub(crate) fn plain_number(text: &str) -> bool {
    text.trim().parse::<f64>().is_ok_and(f64::is_finite)
}
