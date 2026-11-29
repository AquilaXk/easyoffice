//! Hidden and filter-excluded row sets for OpenFormula `SUBTOTAL` and `AGGREGATE`.
//!
//! Distinguishes user-hidden rows (from manual hide or outline folding) from auto-filter-hidden
//! rows using sorted disjoint row runs queried by binary search:
//! - Function codes `1..=11` exclude filter-hidden rows only and include manually hidden rows.
//! - Function codes `101..=111` exclude both filter-hidden and manually hidden rows.

use std::sync::Arc;

/// Whether manually hidden rows participate in a `SUBTOTAL` / `AGGREGATE` pass.
/// Filter-hidden rows are always excluded under both modes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SubtotalMode {
    Full,
    SkipHidden,
}

/// Whether a row is visible, manually hidden, or hidden by an active filter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RowStatus {
    Normal,
    Hidden,
    Filtered,
}

/// Maps an OpenFormula `SUBTOTAL` function code (`1..=11` or `101..=111`) to its base aggregation
/// code (`1..=11`) and hidden-row visibility mode.
pub(crate) fn subtotal_mode(code: i32) -> Option<(i32, SubtotalMode)> {
    match code {
        1..=11 => Some((code, SubtotalMode::Full)),
        101..=111 => Some((code - 100, SubtotalMode::SkipHidden)),
        _ => None,
    }
}

impl SubtotalMode {
    /// Whether a row with `status` is left out: a filtered row always, a hidden row only in `SkipHidden`.
    pub(crate) fn skips(self, status: RowStatus) -> bool {
        status == RowStatus::Filtered || (self == Self::SkipHidden && status == RowStatus::Hidden)
    }
}

/// The hidden rows of one sheet as sorted, disjoint, zero-based inclusive runs; a row in both is filtered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HiddenRows {
    hidden: Vec<(u32, u32)>,
    filtered: Vec<(u32, u32)>,
}

fn contains(runs: &[(u32, u32)], row: u32) -> bool {
    let at = runs.partition_point(|&(first, _)| first <= row);
    at > 0 && runs[at - 1].1 >= row
}

impl HiddenRows {
    /// Runs that are sorted and disjoint (a reader or the page's request guarantees it); `None` when there are none.
    pub fn new(hidden: Vec<(u32, u32)>, filtered: Vec<(u32, u32)>) -> Option<Arc<Self>> {
        (!hidden.is_empty() || !filtered.is_empty()).then(|| Arc::new(Self { hidden, filtered }))
    }

    pub(crate) fn status(&self, row: u32) -> RowStatus {
        if contains(&self.filtered, row) {
            RowStatus::Filtered
        } else if contains(&self.hidden, row) {
            RowStatus::Hidden
        } else {
            RowStatus::Normal
        }
    }

    /// The same rows after a row edit.
    pub(crate) fn shifted(&self, edit: &crate::axis::AxisEdit) -> Option<Arc<Self>> {
        Self::new(
            crate::axis::shift_runs(&self.hidden, edit),
            crate::axis::shift_runs(&self.filtered, edit),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_function_numbers_split_into_the_two_modes() {
        for code in 1..=11 {
            assert_eq!(subtotal_mode(code), Some((code, SubtotalMode::Full)));
            assert_eq!(
                subtotal_mode(code + 100),
                Some((code, SubtotalMode::SkipHidden))
            );
        }
        for code in [-1, 0, 12, 100, 112, 999] {
            assert_eq!(subtotal_mode(code), None, "{code}");
        }
    }

    #[test]
    fn a_filtered_row_is_always_left_out_a_hidden_one_only_by_the_100s() {
        let rows = HiddenRows::new(vec![(2, 3), (9, 9)], vec![(3, 5)]).unwrap();
        assert_eq!(rows.status(1), RowStatus::Normal);
        assert_eq!(rows.status(2), RowStatus::Hidden);
        assert_eq!(rows.status(3), RowStatus::Filtered, "both: filtered");
        assert_eq!(rows.status(5), RowStatus::Filtered);
        assert_eq!(rows.status(6), RowStatus::Normal);
        assert_eq!(rows.status(9), RowStatus::Hidden);
        assert!(SubtotalMode::Full.skips(RowStatus::Filtered));
        assert!(SubtotalMode::SkipHidden.skips(RowStatus::Filtered));
        assert!(!SubtotalMode::Full.skips(RowStatus::Hidden));
        assert!(SubtotalMode::SkipHidden.skips(RowStatus::Hidden));
        assert!(!SubtotalMode::SkipHidden.skips(RowStatus::Normal));
        assert!(HiddenRows::new(vec![], vec![]).is_none());
    }
}
