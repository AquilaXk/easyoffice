//! Worksheet row/column outline grouping shifts for structural axis edits.
//!
//! Implements ECMA-376 Part 1 §18.3.1.73 outline level and collapsed/open state tracking:
//! newly inserted rows/columns between outline groups adopt the minimum level of their two
//! immediate neighbors (`min(level(at - 1), level(at + count))`), and collapsed/open run sets
//! stay coherent via [`Outline::settle_open`].

use super::layout::settle_runs;
use super::{Axis, AxisEdit, EditKind};
use easyoffice_formats::{LevelRun, Outline};

#[inline]
fn level_at_idx(runs: &[LevelRun], idx: u32) -> u8 {
    let pos = runs.partition_point(|&(_, hi, _)| hi < idx);
    runs.get(pos)
        .filter(|&&(lo, hi, _)| idx >= lo && idx <= hi)
        .map_or(0, |&(_, _, lvl)| lvl)
}

fn coalesce_level_runs(runs: &mut Vec<LevelRun>) {
    runs.sort_unstable();
    let mut merged: Vec<LevelRun> = Vec::with_capacity(runs.len());
    for &(lo, hi, lvl) in runs.iter() {
        match merged.last_mut() {
            Some(prev) if prev.2 == lvl && lo <= prev.1.saturating_add(1) => {
                prev.1 = prev.1.max(hi);
            }
            _ => merged.push((lo, hi, lvl)),
        }
    }
    *runs = merged;
}

/// Shifts outline [`LevelRun`]s (`(start, end, level)`) across `edit`.
pub fn shift_levels(runs: &[LevelRun], edit: &AxisEdit) -> Vec<LevelRun> {
    if edit.cross.is_some() {
        return runs.to_vec();
    }
    let mut shifted: Vec<LevelRun> = runs
        .iter()
        .filter_map(|&(lo, hi, level)| {
            let (nlo, nhi) = edit.shift_span(lo, hi)?;
            Some((nlo, nhi, level))
        })
        .collect();

    if edit.kind == EditKind::Insert {
        let above = edit
            .at
            .checked_sub(1)
            .map_or(0, |idx| level_at_idx(&shifted, idx));
        let below = edit
            .at
            .checked_add(edit.count)
            .filter(|&idx| idx < edit.limit())
            .map_or(0, |idx| level_at_idx(&shifted, idx));
        let inherited = above.min(below);
        if inherited > 0 && level_at_idx(&shifted, edit.at) == 0 {
            let gap_end = (edit.at + edit.count).min(edit.limit()) - 1;
            shifted.push((edit.at, gap_end, inherited));
        }
    }

    coalesce_level_runs(&mut shifted);
    shifted
}

/// Shifts row/column outline levels, collapsed group intervals, and nested open intervals across
/// `edit`.
pub fn shift_outline(outline: &Outline, edit: &AxisEdit) -> Outline {
    if edit.cross.is_some() {
        return outline.clone();
    }
    let mut out = outline.clone();
    let (levels, collapsed, open) = match edit.axis {
        Axis::Row => (&mut out.rows, &mut out.collapsed_rows, &mut out.open_rows),
        Axis::Col => (&mut out.cols, &mut out.collapsed_cols, &mut out.open_cols),
    };

    *levels = shift_levels(levels, edit);

    let mut shifted_collapsed: Vec<(u32, u32)> = collapsed
        .iter()
        .filter_map(|&(lo, hi)| edit.shift_span(lo, hi))
        .collect();
    settle_runs(&mut shifted_collapsed);

    let mut grouped_bounds: Vec<(u32, u32)> = levels.iter().map(|&(lo, hi, _)| (lo, hi)).collect();
    settle_runs(&mut grouped_bounds);
    *collapsed = easyoffice_formats::intersect_runs(&shifted_collapsed, &grouped_bounds);

    let shifted_open: Vec<LevelRun> = open
        .iter()
        .filter_map(|&(lo, hi, lvl)| {
            let (nlo, nhi) = edit.shift_span(lo, hi)?;
            Some((nlo, nhi, lvl))
        })
        .collect();
    *open = Outline::settle_open(levels, collapsed, shifted_open);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_edit(kind: EditKind, at: u32, count: u32) -> AxisEdit {
        AxisEdit::new(Axis::Row, kind, at, count).unwrap()
    }

    #[test]
    fn inserted_rows_inside_group_inherit_group_level_and_edge_stays_outside() {
        let levels = vec![(1, 3, 1)];
        assert_eq!(
            shift_levels(&levels, &row_edit(EditKind::Insert, 2, 2)),
            vec![(1, 5, 1)]
        );
        assert_eq!(
            shift_levels(&levels, &row_edit(EditKind::Insert, 1, 1)),
            vec![(2, 4, 1)]
        );
        assert_eq!(
            shift_levels(&levels, &row_edit(EditKind::Insert, 4, 1)),
            vec![(1, 3, 1)]
        );
    }

    #[test]
    fn rows_between_adjacent_levels_adopt_smaller_neighbor_level() {
        let levels = vec![(0, 1, 2), (2, 3, 1)];
        assert_eq!(
            shift_levels(&levels, &row_edit(EditKind::Insert, 2, 1)),
            vec![(0, 1, 2), (2, 4, 1)]
        );
    }

    #[test]
    fn deletions_shrink_and_drop_collapsed_ranges() {
        let outline = Outline {
            rows: vec![(1, 4, 1)],
            collapsed_rows: vec![(1, 4)],
            ..Outline::default()
        };

        let partial = shift_outline(&outline, &row_edit(EditKind::Delete, 2, 2));
        assert_eq!(partial.rows, vec![(1, 2, 1)]);
        assert_eq!(partial.collapsed_rows, vec![(1, 2)]);

        let all = shift_outline(&outline, &row_edit(EditKind::Delete, 1, 4));
        assert!(all.rows.is_empty());
        assert!(all.collapsed_rows.is_empty());
    }

    #[test]
    fn inner_open_group_inside_collapsed_outer_group_shifts_together() {
        let outline = Outline {
            rows: vec![(1, 3, 1), (4, 6, 2), (7, 8, 1)],
            collapsed_rows: vec![(1, 8)],
            open_rows: vec![(4, 6, 2)],
            ..Outline::default()
        };

        let moved = shift_outline(&outline, &row_edit(EditKind::Insert, 2, 2));
        assert_eq!(moved.rows, vec![(1, 5, 1), (6, 8, 2), (9, 10, 1)]);
        assert_eq!(moved.collapsed_rows, vec![(1, 10)]);
        assert_eq!(moved.open_rows, vec![(6, 8, 2)]);
    }

    #[test]
    fn column_edit_preserves_row_outline() {
        let outline = Outline {
            rows: vec![(0, 2, 1)],
            ..Outline::default()
        };
        let col_ins = AxisEdit::new(Axis::Col, EditKind::Insert, 0, 1).unwrap();
        assert_eq!(shift_outline(&outline, &col_ins).rows, vec![(0, 2, 1)]);
    }
}
