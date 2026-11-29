//! Hidden and filtered row tracking for ECMA-376 `SUBTOTAL` (`1..=11`, `101..=111`) and
//! `AGGREGATE` row-exclusion modes using disjoint sorted inclusive ranges queried via binary search.

use std::sync::Arc;

/// Row filtering mode derived from the `SUBTOTAL` function number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SubtotalMode {
    /// Codes `1..=11`: skips filter-hidden rows only; includes manually hidden rows.
    Full,
    /// Codes `101..=111`: skips both filter-hidden and manually hidden rows.
    SkipHidden,
}

/// Visibility state of a zero-based worksheet row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RowStatus {
    Normal,
    Hidden,
    Filtered,
}

/// Decodes an ECMA-376 `SUBTOTAL` function code (`1..=11` or `101..=111`) into `(base_fn, mode)`.
#[inline]
pub(crate) fn subtotal_mode(code: i32) -> Option<(i32, SubtotalMode)> {
    match code {
        1..=11 => Some((code, SubtotalMode::Full)),
        101..=111 => Some((code - 100, SubtotalMode::SkipHidden)),
        _ => None,
    }
}

impl SubtotalMode {
    /// Returns `true` when rows with `status` are excluded under this mode.
    #[inline]
    pub(crate) fn skips(self, status: RowStatus) -> bool {
        matches!(status, RowStatus::Filtered)
            || (self == SubtotalMode::SkipHidden && status == RowStatus::Hidden)
    }
}

/// Sorted, disjoint, zero-based inclusive row intervals `(start, end)` for user-hidden and
/// filter-hidden worksheet rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenRows {
    hidden: Vec<(u32, u32)>,
    filtered: Vec<(u32, u32)>,
}

#[inline]
fn interval_contains(runs: &[(u32, u32)], row: u32) -> bool {
    let idx = runs.partition_point(|&(start, _)| start <= row);
    idx > 0 && row <= runs[idx - 1].1
}

impl HiddenRows {
    /// Stores non-empty sorted disjoint inclusive row spans; returns `None` when both are empty.
    pub fn new(hidden: Vec<(u32, u32)>, filtered: Vec<(u32, u32)>) -> Option<Arc<Self>> {
        if hidden.is_empty() && filtered.is_empty() {
            None
        } else {
            Some(Arc::new(Self { hidden, filtered }))
        }
    }

    /// Returns the visibility state of zero-based `row` in `O(log N)` time.
    #[inline]
    pub(crate) fn status(&self, row: u32) -> RowStatus {
        if interval_contains(&self.filtered, row) {
            RowStatus::Filtered
        } else if interval_contains(&self.hidden, row) {
            RowStatus::Hidden
        } else {
            RowStatus::Normal
        }
    }

    /// Shifts hidden and filtered spans across a row insertion/deletion.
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
    fn subtotal_codes_map_to_full_and_skip_hidden_modes() {
        for base in 1..=11 {
            assert_eq!(subtotal_mode(base), Some((base, SubtotalMode::Full)));
            assert_eq!(
                subtotal_mode(base + 100),
                Some((base, SubtotalMode::SkipHidden))
            );
        }
        for invalid in [-10, 0, 12, 100, 112, 201] {
            assert_eq!(subtotal_mode(invalid), None);
        }
    }

    #[test]
    fn sorted_interval_lookup_and_skip_rules_match_ecma376() {
        let rows = HiddenRows::new(vec![(2, 3), (9, 9)], vec![(3, 5)]).unwrap();
        assert_eq!(rows.status(1), RowStatus::Normal);
        assert_eq!(rows.status(2), RowStatus::Hidden);
        assert_eq!(rows.status(3), RowStatus::Filtered);
        assert_eq!(rows.status(5), RowStatus::Filtered);
        assert_eq!(rows.status(9), RowStatus::Hidden);

        assert!(!SubtotalMode::Full.skips(RowStatus::Normal));
        assert!(!SubtotalMode::Full.skips(RowStatus::Hidden));
        assert!(SubtotalMode::Full.skips(RowStatus::Filtered));
        assert!(SubtotalMode::SkipHidden.skips(RowStatus::Hidden));
        assert!(SubtotalMode::SkipHidden.skips(RowStatus::Filtered));
    }
}
