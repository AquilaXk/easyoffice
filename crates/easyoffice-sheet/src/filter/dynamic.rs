//! Compiler and O(1) evaluator for OOXML dynamic date AutoFilter predicates.
//!
//! Covers all 32 `ST_DynamicFilterType` calendar variants from ECMA-376 Part 1 §18.3.2.5 /
//! §18.18.26, compiling relative day/week/month/quarter/year spans to bounded inclusive integer
//! intervals and recurring calendar quarters/months to a 12-bit month mask (`u16`).

use super::dates::{serial_day, FIRST_DAY_SERIAL, LAST_DAY_SERIAL};
use crate::functions_date_fin::{civil_from_serial, serial_from_civil};
use crate::rules::period::{month_start, utc_today as rules_utc_today, week_start};
use easyoffice_formats::DynamicDate;

/// Current UTC date serial in the active workbook date system.
pub fn utc_today() -> i64 {
    rules_utc_today()
}

/// Pre-compiled dynamic date predicate evaluated in O(1) per cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicPlan {
    /// Period falls completely outside `[FIRST_DAY_SERIAL, LAST_DAY_SERIAL]`.
    Never,
    /// Inclusive serial day range `[lo, hi]`.
    Span { lo: i64, hi: i64 },
    /// Recurring 12-bit month bitmap (bit `m - 1` set when month `m` in `1..=12` matches).
    Months(u16),
}

#[inline]
fn clamped_span(lo: i64, hi: i64) -> DynamicPlan {
    if lo > LAST_DAY_SERIAL || hi < FIRST_DAY_SERIAL {
        DynamicPlan::Never
    } else {
        DynamicPlan::Span {
            lo: lo.max(FIRST_DAY_SERIAL),
            hi: hi.min(LAST_DAY_SERIAL),
        }
    }
}

#[inline]
fn quarter_bounds(today: i64, offset: i64) -> (i64, i64) {
    let (year, month, _) = civil_from_serial(today);
    let q_base = ((month - 1) / 3) * 3;
    let start_idx = year * 12 + q_base + offset * 3;
    let end_idx = start_idx + 3;
    let lo = serial_from_civil(start_idx.div_euclid(12), start_idx.rem_euclid(12) + 1, 1);
    let hi = serial_from_civil(end_idx.div_euclid(12), end_idx.rem_euclid(12) + 1, 1) - 1;
    (lo, hi)
}

#[inline]
fn year_bounds(today: i64, offset: i64) -> (i64, i64) {
    let (year, _, _) = civil_from_serial(today);
    let target = year + offset;
    (
        serial_from_civil(target, 1, 1),
        serial_from_civil(target, 12, 31),
    )
}

impl DynamicPlan {
    /// Compiles `kind` relative to `today`.
    pub fn compile(kind: DynamicDate, today: i64) -> Self {
        let today = today.clamp(FIRST_DAY_SERIAL, LAST_DAY_SERIAL);
        let week = |offset: i64| {
            let s = week_start(today) + offset * 7;
            clamped_span(s, s + 6)
        };
        let month = |offset: i64| {
            clamped_span(
                month_start(today, offset),
                month_start(today, offset + 1) - 1,
            )
        };
        let quarter = |offset: i64| {
            let (lo, hi) = quarter_bounds(today, offset);
            clamped_span(lo, hi)
        };
        let year = |offset: i64| {
            let (lo, hi) = year_bounds(today, offset);
            clamped_span(lo, hi)
        };

        match kind {
            DynamicDate::Yesterday => clamped_span(today - 1, today - 1),
            DynamicDate::Today => clamped_span(today, today),
            DynamicDate::Tomorrow => clamped_span(today + 1, today + 1),
            DynamicDate::LastWeek => week(-1),
            DynamicDate::ThisWeek => week(0),
            DynamicDate::NextWeek => week(1),
            DynamicDate::LastMonth => month(-1),
            DynamicDate::ThisMonth => month(0),
            DynamicDate::NextMonth => month(1),
            DynamicDate::LastQuarter => quarter(-1),
            DynamicDate::ThisQuarter => quarter(0),
            DynamicDate::NextQuarter => quarter(1),
            DynamicDate::LastYear => year(-1),
            DynamicDate::ThisYear => year(0),
            DynamicDate::NextYear => year(1),
            DynamicDate::YearToDate => {
                let (y, _, _) = civil_from_serial(today);
                clamped_span(serial_from_civil(y, 1, 1), today)
            }
            DynamicDate::Q1 => Self::Months(0b0000_0000_0111),
            DynamicDate::Q2 => Self::Months(0b0000_0011_1000),
            DynamicDate::Q3 => Self::Months(0b0001_1100_0000),
            DynamicDate::Q4 => Self::Months(0b1110_0000_0000),
            DynamicDate::M1 => Self::Months(1 << 0),
            DynamicDate::M2 => Self::Months(1 << 1),
            DynamicDate::M3 => Self::Months(1 << 2),
            DynamicDate::M4 => Self::Months(1 << 3),
            DynamicDate::M5 => Self::Months(1 << 4),
            DynamicDate::M6 => Self::Months(1 << 5),
            DynamicDate::M7 => Self::Months(1 << 6),
            DynamicDate::M8 => Self::Months(1 << 7),
            DynamicDate::M9 => Self::Months(1 << 8),
            DynamicDate::M10 => Self::Months(1 << 9),
            DynamicDate::M11 => Self::Months(1 << 10),
            DynamicDate::M12 => Self::Months(1 << 11),
        }
    }

    /// Evaluates whether `serial` matches this dynamic date predicate.
    #[inline]
    pub fn accepts(self, serial: f64) -> bool {
        let Some(day) = serial_day(serial) else {
            return false;
        };
        match self {
            Self::Never => false,
            Self::Span { lo, hi } => (lo..=hi).contains(&day),
            Self::Months(mask) => {
                let (_, month, _) = civil_from_serial(day);
                (mask & (1u16 << (month - 1))) != 0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarters_years_and_ytd_follow_calendar_edges() {
        let today = serial_from_civil(2024, 2, 29);
        assert!(DynamicPlan::compile(DynamicDate::YearToDate, today)
            .accepts(serial_from_civil(2024, 1, 1) as f64));
        assert!(DynamicPlan::compile(DynamicDate::YearToDate, today).accepts(today as f64));
        assert!(!DynamicPlan::compile(DynamicDate::YearToDate, today)
            .accepts(serial_from_civil(2024, 3, 1) as f64));

        let last_q = DynamicPlan::compile(DynamicDate::LastQuarter, today);
        assert!(last_q.accepts(serial_from_civil(2023, 10, 1) as f64));
        assert!(last_q.accepts(serial_from_civil(2023, 12, 31) as f64));
        assert!(!last_q.accepts(serial_from_civil(2024, 1, 1) as f64));

        let next_y = DynamicPlan::compile(DynamicDate::NextYear, today);
        assert!(next_y.accepts(serial_from_civil(2025, 6, 15) as f64));
        assert!(!next_y.accepts(today as f64));
    }

    #[test]
    fn recurring_quarters_and_months_match_across_any_year() {
        let q3 = DynamicPlan::compile(DynamicDate::Q3, 1);
        assert!(q3.accepts(serial_from_civil(2021, 7, 1) as f64));
        assert!(q3.accepts(serial_from_civil(2026, 9, 30) as f64));
        assert!(!q3.accepts(serial_from_civil(2026, 10, 1) as f64));

        let dec = DynamicPlan::compile(DynamicDate::M12, 1);
        assert!(dec.accepts(serial_from_civil(1999, 12, 25) as f64));
        assert!(!dec.accepts(serial_from_civil(1999, 11, 25) as f64));
    }
}
