//! OOXML structured table structural shift rules (`shift_table`, `shift_tables`).
//!
//! Adjusts ECMA-376 Part 1 §18.5.1 `table` definitions during row/column insertions and deletions:
//! deleting a table's header row removes the table, deleting the totals row clears `totals`, and
//! inserting columns inside a table assigns collision-free `ColumnN` names while remapping filter
//! criteria, hidden filter buttons, calculated-column templates, and column slicers.

use super::layout::shift_runs_on_axis;
use super::{Axis, AxisEdit, EditKind};
use easyoffice_formats::{FilterColumn, SheetTable, TableSlicer};
use std::collections::HashSet;

#[inline]
fn fold_col_name(name: &str) -> String {
    if name.is_ascii() {
        name.to_ascii_lowercase()
    } else {
        name.to_lowercase()
    }
}

/// Applies `edit` to `table`, returning `None` if its header row or all spanned rows/columns are removed.
pub fn shift_table(table: &SheetTable, edit: &AxisEdit) -> Option<SheetTable> {
    let mut updated = table.clone();
    match edit.axis {
        Axis::Row => {
            let box_ref = table.range;
            if !edit.covers_box(&box_ref) {
                return Some(updated);
            }
            let row_deleted = |r: u32| {
                edit.kind == EditKind::Delete && (edit.at..edit.at + edit.count).contains(&r)
            };
            if table.header && row_deleted(box_ref.row0) {
                return None;
            }
            (updated.range.row0, updated.range.row1) =
                edit.shift_span(box_ref.row0, box_ref.row1)?;
            updated.totals = table.totals && !row_deleted(box_ref.row1);
            updated.filter_hidden = shift_runs_on_axis(&table.filter_hidden, edit);
        }
        Axis::Col => {
            let box_ref = table.range;
            if !edit.covers_box(&box_ref) {
                return Some(updated);
            }
            let (new_c0, new_c1) = edit.shift_span(box_ref.col0, box_ref.col1)?;
            updated.range.col0 = new_c0;
            updated.range.col1 = new_c1;

            let span_len = (new_c1 - new_c0 + 1) as usize;
            let mut taken_folded = HashSet::with_capacity(span_len);
            let mut next_cols = Vec::with_capacity(span_len);
            let mut inserted_slots = Vec::new();

            for col in new_c0..=new_c1 {
                let prev = edit
                    .unmap_index(col)
                    .filter(|c| (box_ref.col0..=box_ref.col1).contains(c));
                if let Some(old_col) = prev {
                    let name = table.columns[(old_col - box_ref.col0) as usize].clone();
                    taken_folded.insert(fold_col_name(&name));
                    next_cols.push(name);
                } else {
                    inserted_slots.push(next_cols.len());
                    next_cols.push(String::new());
                }
            }

            let mut counter = 1usize;
            for slot in inserted_slots {
                loop {
                    let candidate = format!("Column{counter}");
                    counter += 1;
                    if taken_folded.insert(fold_col_name(&candidate)) {
                        next_cols[slot] = candidate;
                        break;
                    }
                }
            }
            updated.columns = next_cols;

            updated.filter = table.filter.as_ref().map(|conds| {
                conds
                    .iter()
                    .filter_map(|c| {
                        let mapped = edit
                            .map_index(c.col)
                            .filter(|col| (new_c0..=new_c1).contains(col))?;
                        Some(FilterColumn {
                            col: mapped,
                            criteria: c.criteria.clone(),
                        })
                    })
                    .collect()
            });

            updated.hidden_buttons = table
                .hidden_buttons
                .iter()
                .filter_map(|&c| {
                    edit.map_index(c)
                        .filter(|col| (new_c0..=new_c1).contains(col))
                })
                .collect();

            if !table.calculated_columns.is_empty() {
                let mut next_calc = Vec::with_capacity(span_len);
                for col in new_c0..=new_c1 {
                    let formula = edit
                        .unmap_index(col)
                        .filter(|c| (box_ref.col0..=box_ref.col1).contains(c))
                        .and_then(|c| table.calculated_columns.get((c - box_ref.col0) as usize))
                        .cloned()
                        .flatten();
                    next_calc.push(formula);
                }
                if next_calc.iter().any(Option::is_some) {
                    updated.calculated_columns = next_calc;
                } else {
                    updated.calculated_columns.clear();
                }
            }

            updated.slicers = table
                .slicers
                .iter()
                .filter_map(|s| {
                    let mapped_abs = edit
                        .map_index(box_ref.col0 + s.col)
                        .filter(|col| (new_c0..=new_c1).contains(col))?;
                    Some(TableSlicer {
                        col: mapped_abs - new_c0,
                        ..s.clone()
                    })
                })
                .collect();
        }
    }
    Some(updated)
}

/// Applies `edit` across all worksheet tables, dropping tables whose anchor/header was deleted.
pub fn shift_tables(tables: &[SheetTable], edit: &AxisEdit) -> Vec<SheetTable> {
    tables.iter().filter_map(|t| shift_table(t, edit)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_formats::{CellBox, FilterCriteria};

    fn edit(axis: Axis, kind: EditKind, at1: u32, count: u32) -> AxisEdit {
        AxisEdit::new(axis, kind, at1 - 1, count).unwrap()
    }

    fn sample_table() -> SheetTable {
        let mut t = SheetTable::new(
            "표1",
            CellBox {
                row0: 1,
                col0: 1,
                row1: 5,
                col1: 3,
            },
        );
        t.totals = true;
        t.columns = vec!["월".into(), "매출".into(), "이익".into()];
        t.filter = Some(vec![FilterColumn {
            col: 2,
            criteria: FilterCriteria::Average { above: true },
        }]);
        t.filter_hidden = vec![(3, 4)];
        t
    }

    #[test]
    fn row_edits_shift_and_widen_table_preserving_header_and_totals() {
        let t = sample_table();
        let before = shift_table(&t, &edit(Axis::Row, EditKind::Insert, 1, 2)).unwrap();
        assert_eq!((before.range.row0, before.range.row1), (3, 7));
        assert_eq!(before.filter_hidden, vec![(5, 6)]);

        let inside = shift_table(&t, &edit(Axis::Row, EditKind::Insert, 4, 1)).unwrap();
        assert_eq!((inside.range.row0, inside.range.row1), (1, 6));
        assert!(inside.totals);
    }

    #[test]
    fn deleting_header_drops_table_and_deleting_totals_clears_flag() {
        let t = sample_table();
        assert!(shift_table(&t, &edit(Axis::Row, EditKind::Delete, 2, 1)).is_none());

        let no_totals = shift_table(&t, &edit(Axis::Row, EditKind::Delete, 6, 1)).unwrap();
        assert!(!no_totals.totals);
        assert_eq!((no_totals.range.row0, no_totals.range.row1), (1, 4));

        let mut headless = sample_table();
        headless.header = false;
        let shrunk = shift_table(&headless, &edit(Axis::Row, EditKind::Delete, 2, 1)).unwrap();
        assert_eq!((shrunk.range.row0, shrunk.range.row1), (1, 4));
    }

    #[test]
    fn inserting_column_adds_unique_default_name_and_shifts_filters() {
        let mut t = sample_table();
        t.columns[0] = "Column1".into();
        let grown = shift_table(&t, &edit(Axis::Col, EditKind::Insert, 3, 2)).unwrap();
        assert_eq!(
            grown.columns,
            vec!["Column1", "Column2", "Column3", "매출", "이익"]
        );
        assert_eq!(grown.filter.as_ref().unwrap()[0].col, 4);
    }

    #[test]
    fn deleting_filtered_column_drops_only_that_filter_column() {
        let t = sample_table();
        let shrunk = shift_table(&t, &edit(Axis::Col, EditKind::Delete, 3, 1)).unwrap();
        assert_eq!(shrunk.columns, vec!["월", "이익"]);
        assert!(shrunk.filter.as_ref().unwrap().is_empty());
        assert!(shift_table(&t, &edit(Axis::Col, EditKind::Delete, 2, 3)).is_none());
    }

    #[test]
    fn inserting_at_trailing_edge_expands_table() {
        let t = sample_table();
        let expanded = shift_table(&t, &edit(Axis::Row, EditKind::Insert, 6, 1)).unwrap();
        assert_eq!(expanded.range.row1, 6);
    }

    #[test]
    fn column_edits_preserve_table_relative_slicer_offsets() {
        let mut t = sample_table();
        t.slicers = vec![
            TableSlicer {
                caption: "월".into(),
                col: 0,
                left: 10,
                top: 20,
                width: 184,
                height: 208,
                multi_select: false,
            },
            TableSlicer {
                caption: "이익".into(),
                col: 2,
                left: 200,
                top: 20,
                width: 184,
                height: 208,
                multi_select: true,
            },
        ];
        let ins_left = shift_table(&t, &edit(Axis::Col, EditKind::Insert, 1, 2)).unwrap();
        assert_eq!(
            ins_left.slicers.iter().map(|s| s.col).collect::<Vec<_>>(),
            vec![0, 2]
        );
        let ins_mid = shift_table(&t, &edit(Axis::Col, EditKind::Insert, 3, 1)).unwrap();
        assert_eq!(
            ins_mid.slicers.iter().map(|s| s.col).collect::<Vec<_>>(),
            vec![0, 3]
        );
        let del_mid = shift_table(&ins_mid, &edit(Axis::Col, EditKind::Delete, 4, 1)).unwrap();
        assert_eq!(
            del_mid.slicers.iter().map(|s| s.col).collect::<Vec<_>>(),
            vec![0, 2]
        );
    }
}
