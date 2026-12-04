//! AutoFilter range, criteria column, filter button, and hidden-row shift rules.
//!
//! Adjusts OOXML AutoFilter state ([`SheetFilter`]) cleanly during row/column insertions and
//! deletions according to ECMA-376 Part 1 §18.3.2 (`autoFilter`): deleting the header row drops
//! the AutoFilter, column deletions mark `reapply` when active filter conditions disappear, and
//! filter-hidden row intervals track structural edits via [`super::layout::shift_runs_on_axis`].

use super::layout::shift_runs_on_axis;
use super::{Axis, AxisEdit, EditKind};
use easyoffice_formats::{FilterColumn, SheetFilter, MAX_FILTER_ROWS};

/// Outcome of shifting an AutoFilter for an axis edit.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterShift {
    /// Updated AutoFilter (`None` if the header row or all spanned cells were removed).
    pub filter: Option<SheetFilter>,
    /// `true` when deleting a filtered column removed active criteria so remaining conditions need re-evaluation.
    pub reapply: bool,
}

/// Applies `edit` to `filter`.
pub fn shift_filter(filter: &SheetFilter, edit: &AxisEdit) -> FilterShift {
    let removed = FilterShift {
        filter: None,
        reapply: false,
    };
    let box_ref = filter.range;
    let mut updated = filter.clone();
    let mut reapply = false;

    match edit.axis {
        Axis::Row => {
            if !edit.covers_box(&box_ref) {
                return FilterShift {
                    filter: Some(updated),
                    reapply: false,
                };
            }
            let header_gone = edit.kind == EditKind::Delete
                && (edit.at..edit.at + edit.count).contains(&box_ref.row0);
            if header_gone {
                return removed;
            }
            let Some((new_r0, new_r1)) = edit.shift_span(box_ref.row0, box_ref.row1) else {
                return removed;
            };
            if new_r1 - new_r0 >= MAX_FILTER_ROWS {
                return removed;
            }
            updated.range.row0 = new_r0;
            updated.range.row1 = new_r1;
            updated.hidden = shift_runs_on_axis(&filter.hidden, edit);
        }
        Axis::Col => {
            if !edit.covers_box(&box_ref) {
                return FilterShift {
                    filter: Some(updated),
                    reapply: false,
                };
            }
            let Some((new_c0, new_c1)) = edit.shift_span(box_ref.col0, box_ref.col1) else {
                return removed;
            };
            updated.range.col0 = new_c0;
            updated.range.col1 = new_c1;

            let mut kept_cols = Vec::with_capacity(filter.columns.len());
            for entry in &filter.columns {
                match edit
                    .map_index(entry.col)
                    .filter(|c| (new_c0..=new_c1).contains(c))
                {
                    Some(mapped_col) => kept_cols.push(FilterColumn {
                        col: mapped_col,
                        criteria: entry.criteria.clone(),
                    }),
                    None => reapply = true,
                }
            }
            updated.columns = kept_cols;
            updated.hidden_buttons = filter
                .hidden_buttons
                .iter()
                .filter_map(|&c| {
                    edit.map_index(c)
                        .filter(|col| (new_c0..=new_c1).contains(col))
                })
                .collect();
        }
    }

    FilterShift {
        filter: Some(updated),
        reapply,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_formats::{CellBox, FilterCriteria};

    fn edit(axis: Axis, kind: EditKind, at1: u32, count: u32) -> AxisEdit {
        AxisEdit::new(axis, kind, at1 - 1, count).unwrap()
    }

    fn sample_filter() -> SheetFilter {
        let mut f = SheetFilter::new(CellBox {
            row0: 2,
            col0: 1,
            row1: 6,
            col1: 3,
        });
        f.columns = vec![
            FilterColumn {
                col: 1,
                criteria: FilterCriteria::Average { above: true },
            },
            FilterColumn {
                col: 3,
                criteria: FilterCriteria::Average { above: false },
            },
        ];
        f.hidden = vec![(4, 5)];
        f
    }

    #[test]
    fn row_insertions_shift_or_widen_range_and_hidden_runs() {
        let f = sample_filter();
        let before = shift_filter(&f, &edit(Axis::Row, EditKind::Insert, 2, 2))
            .filter
            .unwrap();
        assert_eq!((before.range.row0, before.range.row1), (4, 8));
        assert_eq!(before.hidden, vec![(6, 7)]);

        let inside = shift_filter(&f, &edit(Axis::Row, EditKind::Insert, 6, 1))
            .filter
            .unwrap();
        assert_eq!((inside.range.row0, inside.range.row1), (2, 7));
        assert_eq!(inside.hidden, vec![(4, 4), (6, 6)]);

        let after = shift_filter(&f, &edit(Axis::Row, EditKind::Insert, 8, 2))
            .filter
            .unwrap();
        assert_eq!(after.range, f.range);
    }

    #[test]
    fn row_deletions_shrink_move_or_remove_filter() {
        let f = sample_filter();
        let above = shift_filter(&f, &edit(Axis::Row, EditKind::Delete, 1, 1))
            .filter
            .unwrap();
        assert_eq!((above.range.row0, above.range.row1), (1, 5));
        assert_eq!(above.hidden, vec![(3, 4)]);

        let body = shift_filter(&f, &edit(Axis::Row, EditKind::Delete, 5, 2))
            .filter
            .unwrap();
        assert_eq!((body.range.row0, body.range.row1), (2, 4));
        assert!(body.hidden.is_empty());

        assert!(shift_filter(&f, &edit(Axis::Row, EditKind::Delete, 3, 1))
            .filter
            .is_none());
        assert!(shift_filter(&f, &edit(Axis::Row, EditKind::Delete, 2, 6))
            .filter
            .is_none());
    }

    #[test]
    fn column_edits_shift_columns_and_trigger_reapply_on_deletion() {
        let mut f = sample_filter();
        f.hidden_buttons = vec![1, 3];

        let ins = shift_filter(&f, &edit(Axis::Col, EditKind::Insert, 3, 2));
        let shifted = ins.filter.unwrap();
        assert!(!ins.reapply);
        assert_eq!((shifted.range.col0, shifted.range.col1), (1, 5));
        assert_eq!(
            shifted.columns.iter().map(|c| c.col).collect::<Vec<_>>(),
            vec![1, 5]
        );
        assert_eq!(shifted.hidden_buttons, vec![1, 5]);

        let del_d = shift_filter(&f, &edit(Axis::Col, EditKind::Delete, 4, 1));
        assert!(del_d.reapply);
        assert_eq!(
            del_d
                .filter
                .unwrap()
                .columns
                .iter()
                .map(|c| c.col)
                .collect::<Vec<_>>(),
            vec![1]
        );
    }

    #[test]
    fn filter_exceeding_max_filter_rows_drops_cleanly() {
        let mut f = sample_filter();
        f.range.row0 = 0;
        f.range.row1 = MAX_FILTER_ROWS;
        assert!(shift_filter(&f, &edit(Axis::Row, EditKind::Insert, 5, 1))
            .filter
            .is_none());
    }
}
