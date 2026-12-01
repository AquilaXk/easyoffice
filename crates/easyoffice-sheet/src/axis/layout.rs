//! Merge range, hidden run, column width, and custom row height structural updates.
//!
//! Adjusts worksheet formatting/layout metadata for [`AxisEdit`] operations while enforcing
//! OOXML merge integrity, hidden interval splitting on insertions, and row-height inheritance
//! from the preceding row above newly inserted rows.

use super::{Axis, AxisEdit, EditKind};
use easyoffice_formats::{normalize_runs, CellBox, RowHeights};
use std::collections::BTreeMap;

#[inline]
const fn box_axis_span(b: &CellBox, axis: Axis) -> (u32, u32) {
    match axis {
        Axis::Row => (b.row0, b.row1),
        Axis::Col => (b.col0, b.col1),
    }
}

/// Shifts cell boxes (`merges`, conditional/validation spans) across `edit`.
///
/// With `drop_single`, any range reduced to a single cell is dropped (used for merged cell blocks).
pub fn shift_boxes(boxes: &[CellBox], edit: &AxisEdit, drop_single: bool) -> Vec<CellBox> {
    boxes
        .iter()
        .filter_map(|&b| {
            if edit.axis == Axis::Row && !edit.covers_cols(b.col0, b.col1) {
                return (!drop_single || b.area() > 1).then_some(b);
            }
            let (s, e) = box_axis_span(&b, edit.axis);
            let (ns, ne) = edit.shift_span(s, e)?;
            let mut shifted = b;
            match edit.axis {
                Axis::Row => {
                    shifted.row0 = ns;
                    shifted.row1 = ne;
                }
                Axis::Col => {
                    shifted.col0 = ns;
                    shifted.col1 = ne;
                }
            }
            (!drop_single || shifted.area() > 1).then_some(shifted)
        })
        .collect()
}

/// Shifts sorted inclusive index runs unless restricted by a column-bounded row edit.
pub fn shift_runs(runs: &[(u32, u32)], edit: &AxisEdit) -> Vec<(u32, u32)> {
    if edit.cols.is_some() {
        return runs.to_vec();
    }
    shift_runs_on_axis(runs, edit)
}

/// Shifts sorted inclusive index runs directly along `edit`'s axis, splitting intervals pierced by
/// newly inserted non-hidden slots and merging adjacent surviving runs.
pub(super) fn shift_runs_on_axis(runs: &[(u32, u32)], edit: &AxisEdit) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::with_capacity(runs.len() + 1);
    let mut append = |lo: u32, hi: u32| match out.last_mut() {
        Some(prev) if prev.1 + 1 >= lo => prev.1 = prev.1.max(hi),
        _ => out.push((lo, hi)),
    };

    let last = edit.limit() - 1;
    for &(lo, hi) in runs {
        if edit.kind == EditKind::Insert && lo < edit.at && hi >= edit.at {
            append(lo, edit.at - 1);
            if let Some(tail_lo) = (edit.at + edit.count <= last).then_some(edit.at + edit.count) {
                let tail_hi = if hi == last {
                    last
                } else {
                    (hi + edit.count).min(last)
                };
                append(tail_lo, tail_hi);
            }
        } else if let Some((nlo, nhi)) = edit.shift_span(lo, hi) {
            append(nlo, nhi);
        }
    }
    out
}

/// Shifts explicit column width overrides (`zero_col -> px`) across column edits.
pub fn shift_widths(widths: &BTreeMap<u32, u32>, edit: &AxisEdit) -> BTreeMap<u32, u32> {
    if edit.axis == Axis::Row {
        return widths.clone();
    }
    widths
        .iter()
        .filter_map(|(&col, &px)| Some((edit.map_index(col)?, px)))
        .collect()
}

/// Shifts custom row heights across whole-row edits; newly inserted rows inherit the height of the
/// row immediately above `edit.at` when present.
pub fn shift_row_heights(heights: &RowHeights, edit: &AxisEdit) -> RowHeights {
    if edit.axis == Axis::Col || edit.cols.is_some() {
        return heights.clone();
    }
    let mut out: RowHeights = heights
        .iter()
        .filter_map(|(&row, &ht)| Some((edit.map_index(row)?, ht)))
        .collect();
    if edit.kind == EditKind::Insert {
        if let Some(&inherited) = edit.at.checked_sub(1).and_then(|above| heights.get(&above)) {
            let fill_end = edit.at.saturating_add(edit.count).min(edit.limit());
            for row in edit.at..fill_end {
                out.insert(row, inherited);
            }
        }
    }
    out
}

pub(super) fn settle_runs(runs: &mut Vec<(u32, u32)>) {
    normalize_runs(runs);
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_formats::RowHeight;

    fn rh(pt: f64) -> RowHeight {
        RowHeight {
            centipt: (pt * 100.0).round() as u32,
            custom: true,
        }
    }

    #[test]
    fn row_insert_copies_above_row_height_onto_inserted_rows() {
        let mut h = RowHeights::default();
        h.insert(1, rh(24.0));
        h.insert(4, rh(30.0));
        let ins = AxisEdit::new(Axis::Row, EditKind::Insert, 2, 2).unwrap();
        let next = shift_row_heights(&h, &ins);
        assert_eq!(next.get(&1), Some(&rh(24.0)));
        assert_eq!(next.get(&2), Some(&rh(24.0)));
        assert_eq!(next.get(&3), Some(&rh(24.0)));
        assert_eq!(next.get(&6), Some(&rh(30.0)));
    }

    #[test]
    fn inserting_at_row_zero_does_not_invent_height() {
        let mut h = RowHeights::default();
        h.insert(0, rh(28.0));
        let ins = AxisEdit::new(Axis::Row, EditKind::Insert, 0, 2).unwrap();
        let next = shift_row_heights(&h, &ins);
        assert_eq!(next.get(&0), None);
        assert_eq!(next.get(&2), Some(&rh(28.0)));
    }

    #[test]
    fn column_bounded_row_insert_leaves_row_heights_alone() {
        let mut h = RowHeights::default();
        h.insert(0, rh(28.0));
        h.insert(1, rh(32.0));
        let bounded = AxisEdit::new(Axis::Row, EditKind::Insert, 1, 1)
            .unwrap()
            .with_cols(1, 2)
            .unwrap();
        assert_eq!(shift_row_heights(&h, &bounded), h);
    }
}
