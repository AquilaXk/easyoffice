//! Date grouping and hierarchy builder for OOXML AutoFilter date items.
//!
//! Implements ECMA-376 Part 1 §18.3.2.4 (`dateGroupItem`) grouping semantics and hierarchical
//! Year → Month → Day decomposition over spreadsheet serial numbers (`1..=2_958_465`) using
//! the shared workbook date system converter (`civil_from_serial`), bounded to
//! `MAX_FILTER_DATE_GROUPS`.

use super::bits::RowBits;
use crate::functions_date_fin::civil_from_serial;
use easyoffice_formats::{DateGroup, DateUnit, MAX_FILTER_DATE_GROUPS};
use std::collections::{BTreeMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

const SECONDS_PER_DAY: f64 = 86_400.0;
const FIRST_SERIAL: f64 = 1.0;
const LAST_SERIAL: f64 = 2_958_465.0;

/// Minimum whole-day serial recognized as a spreadsheet filter date (`1900-01-01`).
pub const FIRST_DAY_SERIAL: i64 = 1;
/// Maximum whole-day serial recognized as a spreadsheet filter date (`9999-12-31`).
pub const LAST_DAY_SERIAL: i64 = 2_958_465;

/// Extracts the integer calendar day serial of `serial`, rounding sub-day fractions to the nearest
/// second and carrying midnight rollovers (`86_400s`) into the next day.
#[inline]
pub fn serial_day(serial: f64) -> Option<i64> {
    if !serial.is_finite() || !(FIRST_SERIAL..LAST_SERIAL + 1.0).contains(&serial) {
        return None;
    }
    let mut day = serial.floor();
    if ((serial - day) * SECONDS_PER_DAY).round() >= SECONDS_PER_DAY {
        day += 1.0;
    }
    (day <= LAST_SERIAL).then_some(day as i64)
}

/// Decomposed calendar and clock fields matching OOXML `dateGroupItem` granularity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Moment {
    /// Converts a floating-point spreadsheet date serial into calendar/clock components.
    #[inline]
    pub fn of_serial(serial: f64) -> Option<Self> {
        if !serial.is_finite() || !(FIRST_SERIAL..LAST_SERIAL + 1.0).contains(&serial) {
            return None;
        }
        let whole = serial.floor();
        let mut secs = ((serial - whole) * SECONDS_PER_DAY).round() as u32;
        let mut day_serial = whole as i64;
        if secs >= 86_400 {
            secs = 0;
            day_serial += 1;
        }
        if day_serial > LAST_DAY_SERIAL {
            return None;
        }
        let (y, m, d) = civil_from_serial(day_serial);
        let hour = (secs / 3600) as u8;
        let rem = secs % 3600;
        let minute = (rem / 60) as u8;
        let second = (rem % 60) as u8;
        Some(Self {
            year: u16::try_from(y).ok()?,
            month: m as u8,
            day: d as u8,
            hour,
            minute,
            second,
        })
    }

    #[inline]
    fn unit_tag(unit: DateUnit) -> u64 {
        match unit {
            DateUnit::Year => 0,
            DateUnit::Month => 1,
            DateUnit::Day => 2,
            DateUnit::Hour => 3,
            DateUnit::Minute => 4,
            DateUnit::Second => 5,
        }
    }

    /// Bit-packs unit tag and relevant hierarchy prefix into a single collision-free `u64`.
    #[inline]
    fn pack_key(self, unit: DateUnit) -> u64 {
        let tag = Self::unit_tag(unit);
        let y = u64::from(self.year);
        let mo = if tag >= 1 { u64::from(self.month) } else { 0 };
        let d = if tag >= 2 { u64::from(self.day) } else { 0 };
        let h = if tag >= 3 { u64::from(self.hour) } else { 0 };
        let mi = if tag >= 4 { u64::from(self.minute) } else { 0 };
        let s = if tag >= 5 { u64::from(self.second) } else { 0 };
        (y << 29) | (mo << 25) | (d << 20) | (h << 15) | (mi << 9) | (s << 3) | tag
    }
}

/// Fast SplitMix64 mixer for packed 64-bit date keys.
#[derive(Default)]
struct PackedKeyHasher(u64);

impl Hasher for PackedKeyHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        let mut x = i.wrapping_add(0x9E37_79B9_7F4A_7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        self.0 = x ^ (x >> 31);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Compiled O(1) lookup set of OOXML `dateGroupItem` targets.
#[derive(Debug, Clone, Default)]
pub struct DateKeys {
    keys: HashSet<u64, BuildHasherDefault<PackedKeyHasher>>,
    /// Bitmask tracking which [`DateUnit`] granularities are active.
    units_mask: u8,
}

impl DateKeys {
    const ALL_UNITS: [DateUnit; 6] = [
        DateUnit::Year,
        DateUnit::Month,
        DateUnit::Day,
        DateUnit::Hour,
        DateUnit::Minute,
        DateUnit::Second,
    ];

    /// Compiles a slice of OOXML date group items into packed hash keys.
    pub fn new(groups: &[DateGroup]) -> Self {
        let mut out = Self::default();
        for g in groups {
            let m = Moment {
                year: g.year,
                month: g.month,
                day: g.day,
                hour: g.hour,
                minute: g.minute,
                second: g.second,
            };
            out.keys.insert(m.pack_key(g.unit));
            out.units_mask |= 1u8 << (Moment::unit_tag(g.unit) as u8);
        }
        out
    }

    /// Returns `true` when no date group criteria are active.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Returns `true` if `serial` falls inside any selected date group.
    #[inline]
    pub fn covers(&self, serial: f64) -> bool {
        if self.keys.is_empty() {
            return false;
        }
        let Some(moment) = Moment::of_serial(serial) else {
            return false;
        };
        let mut mask = self.units_mask;
        while mask != 0 {
            let bit = mask.trailing_zeros() as usize;
            if self.keys.contains(&moment.pack_key(Self::ALL_UNITS[bit])) {
                return true;
            }
            mask &= mask - 1;
        }
        false
    }
}

/// Hierarchical calendar distribution of visible date cells for filter UI panels.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DateTree {
    /// `(year, total_count, months)` ordered ascending.
    pub years: Vec<(u16, u32, Vec<MonthNode>)>,
    /// Set when distinct calendar days exceed `MAX_FILTER_DATE_GROUPS`.
    pub more: bool,
}

/// One month node inside [`DateTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthNode {
    pub month: u8,
    pub count: u32,
    /// `(day, count)` ordered ascending.
    pub days: Vec<(u8, u32)>,
}

/// Builds a bounded Year → Month → Day count hierarchy over visible date rows.
pub fn date_tree(numbers: &[f64], dates: &RowBits, excluded: &RowBits) -> DateTree {
    let mut day_counts: BTreeMap<(u16, u8, u8), u32> = BTreeMap::new();
    let mut more = false;

    for (idx, &serial) in numbers.iter().enumerate() {
        if !dates.get(idx) || excluded.get(idx) {
            continue;
        }
        let Some(moment) = Moment::of_serial(serial) else {
            continue;
        };
        let key = (moment.year, moment.month, moment.day);
        if let Some(cnt) = day_counts.get_mut(&key) {
            *cnt += 1;
        } else if day_counts.len() < MAX_FILTER_DATE_GROUPS {
            day_counts.insert(key, 1);
        } else {
            more = true;
        }
    }

    let mut years: Vec<(u16, u32, Vec<MonthNode>)> = Vec::new();
    for ((year, month, day), count) in day_counts {
        if years.last().is_none_or(|&(y, _, _)| y != year) {
            years.push((year, 0, Vec::new()));
        }
        let (_, year_count, months) = years.last_mut().unwrap();
        *year_count += count;

        if months.last().is_none_or(|m| m.month != month) {
            months.push(MonthNode {
                month,
                count: 0,
                days: Vec::new(),
            });
        }
        let month_node = months.last_mut().unwrap();
        month_node.count += count;
        month_node.days.push((day, count));
    }

    DateTree { years, more }
}

/// Marks every row index present in [`date_tree`] without allocating the tree.
pub fn tree_rows(numbers: &[f64], dates: &RowBits, excluded: &RowBits) -> RowBits {
    let mut rows = RowBits::new(numbers.len());
    for (idx, &serial) in numbers.iter().enumerate() {
        if dates.get(idx) && !excluded.get(idx) && Moment::of_serial(serial).is_some() {
            rows.set(idx);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::functions_date_fin::serial_from_civil;

    fn group(unit: DateUnit, y: u16, mo: u8, d: u8, h: u8, mi: u8, s: u8) -> DateGroup {
        DateGroup {
            unit,
            year: y,
            month: mo,
            day: d,
            hour: h,
            minute: mi,
            second: s,
        }
    }

    #[test]
    fn serials_split_into_calendar_fields() {
        let base = serial_from_civil(2023, 3, 15) as f64;
        assert_eq!(
            Moment::of_serial(base + 0.5),
            Some(Moment {
                year: 2023,
                month: 3,
                day: 15,
                hour: 12,
                minute: 0,
                second: 0,
            })
        );
        // Sub-second rollover near midnight advances day serial by one.
        let near_midnight = base + (86_399.9 / SECONDS_PER_DAY);
        assert_eq!(serial_day(near_midnight), Some(base as i64 + 1));
        assert_eq!(Moment::of_serial(near_midnight).unwrap().day, 16);
        assert!(Moment::of_serial(0.5).is_none());
        assert!(Moment::of_serial(f64::NAN).is_none());
    }

    #[test]
    fn group_covers_all_descendant_levels_down_to_unit() {
        let keys = DateKeys::new(&[
            group(DateUnit::Year, 2024, 0, 0, 0, 0, 0),
            group(DateUnit::Month, 2023, 3, 0, 0, 0, 0),
            group(DateUnit::Second, 2025, 1, 2, 12, 0, 0),
        ]);
        assert!(keys.covers(serial_from_civil(2024, 11, 9) as f64));
        assert!(keys.covers(serial_from_civil(2023, 3, 28) as f64));
        assert!(!keys.covers(serial_from_civil(2023, 4, 1) as f64));
        assert!(keys.covers(serial_from_civil(2025, 1, 2) as f64 + 0.5));
        assert!(!keys.covers(serial_from_civil(2025, 1, 2) as f64 + 0.25));
    }

    #[test]
    fn tree_counts_days_months_and_years_in_order() {
        let d1 = serial_from_civil(2023, 3, 15) as f64;
        let d2 = serial_from_civil(2024, 1, 2) as f64;
        let d3 = serial_from_civil(2023, 3, 10) as f64;
        let numbers = [d1, d2, d1, d3];
        let mut dates = RowBits::new(4);
        for i in 0..4 {
            dates.set(i);
        }
        let tree = date_tree(&numbers, &dates, &RowBits::new(4));
        assert!(!tree.more);
        assert_eq!(tree.years.len(), 2);
        assert_eq!(tree.years[0].0, 2023);
        assert_eq!(tree.years[0].1, 3);
        assert_eq!(tree.years[0].2[0].days, vec![(10, 1), (15, 2)]);
        assert_eq!(tree.years[1].0, 2024);
        assert_eq!(tree.years[1].1, 1);
    }

    #[test]
    fn tree_respects_distinct_day_ceiling() {
        let count = MAX_FILTER_DATE_GROUPS + 10;
        let numbers: Vec<f64> = (1..=count).map(|d| d as f64).collect();
        let mut dates = RowBits::new(count);
        for i in 0..count {
            dates.set(i);
        }
        let tree = date_tree(&numbers, &dates, &RowBits::new(count));
        assert!(tree.more);
        let total_days: usize = tree
            .years
            .iter()
            .flat_map(|(_, _, ms)| ms.iter())
            .map(|m| m.days.len())
            .sum();
        assert_eq!(total_days, MAX_FILTER_DATE_GROUPS);
    }
}
