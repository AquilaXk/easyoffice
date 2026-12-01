//! Relative calendar date intervals for conditional formatting time-period rules.
//!
//! Implements the ten relative period intervals defined by ECMA-376 Part 1 §18.18.82
//! (`ST_TimePeriod`: `today`, `yesterday`, `tomorrow`, `last7Days`, `thisWeek`, `lastWeek`,
//! `nextWeek`, `thisMonth`, `lastMonth`, `nextMonth`) over workbook date serials (`1..`),
//! running weeks Sunday through Saturday and months across both 1900 and 1904 date systems.

use crate::date_system::{from_1900, to_1900};
use crate::functions_date_fin::{civil_from_serial, serial_from_civil};
use easyoffice_formats::TimePeriod;

/// Days between workbook 1900 serial 0 (`1899-12-30`) and `1970-01-01` (`std::time` epoch).
const UNIX_EPOCH_SERIAL: i64 = 25_569;
const SECONDS_PER_DAY: i64 = 86_400;

/// Today's UTC whole-day serial in the active thread's date system.
pub(crate) fn utc_today() -> i64 {
    let elapsed_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    from_1900(UNIX_EPOCH_SERIAL + elapsed_secs / SECONDS_PER_DAY)
}

/// Serial of the first day of the month shifted `offset` months from `day`'s month.
pub(crate) fn month_start(day: i64, offset: i64) -> i64 {
    let (y, m, _) = civil_from_serial(day);
    let idx = y * 12 + (m - 1) + offset;
    serial_from_civil(idx.div_euclid(12), idx.rem_euclid(12) + 1, 1)
}

/// Sunday opening the Sunday-to-Saturday week that contains `day`.
pub(crate) fn week_start(day: i64) -> i64 {
    day - (to_1900(day) - 1).rem_euclid(7)
}

/// Inclusive `(start_serial, end_serial)` for `period` given reference day `today`.
pub(crate) fn period_days(period: TimePeriod, today: i64) -> (i64, i64) {
    let week = |offset: i64| {
        let start = week_start(today) + offset * 7;
        (start, start + 6)
    };
    let month = |offset: i64| {
        (
            month_start(today, offset),
            month_start(today, offset + 1) - 1,
        )
    };

    match period {
        TimePeriod::Yesterday => (today - 1, today - 1),
        TimePeriod::Today => (today, today),
        TimePeriod::Tomorrow => (today + 1, today + 1),
        TimePeriod::Last7Days => (today - 6, today),
        TimePeriod::LastWeek => week(-1),
        TimePeriod::ThisWeek => week(0),
        TimePeriod::NextWeek => week(1),
        TimePeriod::LastMonth => month(-1),
        TimePeriod::ThisMonth => month(0),
        TimePeriod::NextMonth => month(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i64, m: i64, d: i64) -> i64 {
        serial_from_civil(y, m, d)
    }

    fn range(period: TimePeriod, today: (i64, i64, i64)) -> ((i64, i64, i64), (i64, i64, i64)) {
        let (a, b) = period_days(period, day(today.0, today.1, today.2));
        (civil_from_serial(a), civil_from_serial(b))
    }

    #[test]
    fn daily_and_seven_day_windows_cross_month_and_leap_boundaries() {
        let today = (2026, 11, 12);
        assert_eq!(
            range(TimePeriod::Today, today),
            ((2026, 11, 12), (2026, 11, 12))
        );
        assert_eq!(
            range(TimePeriod::Yesterday, today),
            ((2026, 11, 11), (2026, 11, 11))
        );
        assert_eq!(
            range(TimePeriod::Tomorrow, today),
            ((2026, 11, 13), (2026, 11, 13))
        );
        assert_eq!(
            range(TimePeriod::Last7Days, today),
            ((2026, 11, 6), (2026, 11, 12))
        );
        assert_eq!(
            range(TimePeriod::Yesterday, (2026, 1, 1)),
            ((2025, 12, 31), (2025, 12, 31))
        );
        assert_eq!(
            range(TimePeriod::Tomorrow, (2024, 2, 28)),
            ((2024, 2, 29), (2024, 2, 29))
        );
    }

    #[test]
    fn week_spans_run_sunday_through_saturday() {
        let thu = (2026, 11, 12);
        assert_eq!(
            range(TimePeriod::ThisWeek, thu),
            ((2026, 11, 8), (2026, 11, 14))
        );
        assert_eq!(
            range(TimePeriod::LastWeek, thu),
            ((2026, 11, 1), (2026, 11, 7))
        );
        assert_eq!(
            range(TimePeriod::NextWeek, thu),
            ((2026, 11, 15), (2026, 11, 21))
        );
        assert_eq!(
            range(TimePeriod::ThisWeek, (2026, 11, 8)),
            ((2026, 11, 8), (2026, 11, 14))
        );
        assert_eq!(
            range(TimePeriod::ThisWeek, (2026, 11, 14)),
            ((2026, 11, 8), (2026, 11, 14))
        );
    }

    #[test]
    fn month_spans_handle_leap_february_and_year_rollover() {
        assert_eq!(
            range(TimePeriod::ThisMonth, (2024, 2, 15)),
            ((2024, 2, 1), (2024, 2, 29))
        );
        assert_eq!(
            range(TimePeriod::LastMonth, (2026, 1, 20)),
            ((2025, 12, 1), (2025, 12, 31))
        );
        assert_eq!(
            range(TimePeriod::NextMonth, (2026, 12, 5)),
            ((2027, 1, 1), (2027, 1, 31))
        );
    }
}
