//! Statistical AutoFilter predicates (`top10` and `aboveAverage`) over column numeric values.
//!
//! Implements ECMA-376 Part 1 §18.3.2.10 (`top10`) and §18.3.2.5 (`dynamicFilter` average modes)
//! cleanly using linear-time selection (`select_nth_unstable_by`) for rank/percentage cutoffs so
//! tied boundary values remain visible without full O(n log n) sorting.

use super::{CellAux, RowBits};
use easyoffice_formats::FilterCriteria;

enum StatRule {
    RejectAll,
    AllNumbers,
    Threshold { cutoff: f64, keep_above_or_eq: bool },
    Mean { mean: f64, above: bool },
}

impl StatRule {
    #[inline]
    fn accepts(&self, value: f64) -> bool {
        match *self {
            Self::RejectAll => false,
            Self::AllNumbers => true,
            Self::Threshold {
                cutoff,
                keep_above_or_eq,
            } => {
                if keep_above_or_eq {
                    value >= cutoff
                } else {
                    value <= cutoff
                }
            }
            Self::Mean { mean, above } => {
                if above {
                    value > mean
                } else {
                    value < mean
                }
            }
        }
    }
}

/// Marks rows that fail statistical criteria (`Top` / `Average`) inside `hidden`, evaluating only
/// rows still visible prior to this column. Non-numeric cells are hidden.
pub(super) fn hide_by_statistic(
    criteria: &FilterCriteria,
    aux: &CellAux,
    rows: usize,
    hidden: &mut RowBits,
) {
    let mut nums: Vec<f64> = (0..rows)
        .filter(|&i| !hidden.get(i))
        .filter_map(|i| aux.number(i))
        .collect();

    let rule = match *criteria {
        FilterCriteria::Top {
            bottom,
            percent,
            count,
        } => {
            if nums.is_empty() || count == 0 {
                StatRule::RejectAll
            } else {
                let keep_count = if percent {
                    ((nums.len().saturating_mul(count as usize)) / 100).max(1)
                } else {
                    count as usize
                };
                if keep_count >= nums.len() {
                    StatRule::AllNumbers
                } else {
                    let idx = if bottom {
                        keep_count - 1
                    } else {
                        nums.len() - keep_count
                    };
                    let (_, cutoff_ref, _) =
                        nums.select_nth_unstable_by(idx, |a, b| a.total_cmp(b));
                    StatRule::Threshold {
                        cutoff: *cutoff_ref,
                        keep_above_or_eq: !bottom,
                    }
                }
            }
        }
        FilterCriteria::Average { above } => {
            if nums.is_empty() {
                StatRule::RejectAll
            } else {
                let sum: f64 = nums.iter().sum();
                StatRule::Mean {
                    mean: sum / (nums.len() as f64),
                    above,
                }
            }
        }
        _ => return,
    };

    for i in 0..rows {
        if hidden.get(i) {
            continue;
        }
        if !aux.number(i).is_some_and(|n| rule.accepts(n)) {
            hidden.set(i);
        }
    }
}
