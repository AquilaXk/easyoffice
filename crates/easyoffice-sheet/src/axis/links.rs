//! In-workbook cell hyperlink location rewriter (`#Sheet1!A1:B2`).
//!
//! Rewrites internal `#`-prefixed hyperlink destinations through [`rewrite_formula_refs`] for
//! structural edits and [`rewrite_sheet_names`] for sheet renames, deletions, and tab moves.

use super::{rewrite_formula_refs, rewrite_sheet_names, AxisEdit, SheetChange};

fn rewrite_internal_targets<'a>(
    targets: impl IntoIterator<Item = &'a str>,
    transform: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    targets
        .into_iter()
        .filter_map(|raw| {
            let loc = raw.strip_prefix('#')?;
            let updated = transform(loc)?;
            Some((raw.to_string(), format!("#{updated}")))
        })
        .collect()
}

/// Computes `(old_target, new_target)` pairs for internal workbook hyperlinks affected by `edit`.
pub fn shift_link_targets<'a>(
    targets: impl IntoIterator<Item = &'a str>,
    own: &str,
    target: &str,
    edit: &AxisEdit,
) -> Vec<(String, String)> {
    rewrite_internal_targets(targets, |loc| {
        rewrite_formula_refs(loc, own, target, edit, false)
    })
}

/// Computes `(old_target, new_target)` pairs for internal workbook hyperlinks after a sheet change.
pub fn follow_sheet_change_links<'a>(
    targets: impl IntoIterator<Item = &'a str>,
    change: SheetChange<'_>,
) -> Vec<(String, String)> {
    rewrite_internal_targets(targets, |loc| rewrite_sheet_names(loc, change))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::axis::{Axis, EditKind};

    #[test]
    fn internal_targets_move_with_edits_and_drop_to_ref_when_deleted() {
        let ins = AxisEdit::new(Axis::Row, EditKind::Insert, 1, 2).unwrap();
        assert_eq!(
            shift_link_targets(["#S!B4", "#T!B4", "https://example.com"], "T", "S", &ins),
            vec![("#S!B4".to_string(), "#S!B6".to_string())]
        );

        let del = AxisEdit::new(Axis::Row, EditKind::Delete, 1, 1).unwrap();
        assert_eq!(
            shift_link_targets(["#'S 1'!A2"], "T", "S 1", &del),
            vec![("#'S 1'!A2".to_string(), "##REF!".to_string())]
        );
    }

    #[test]
    fn external_targets_are_untouched() {
        let del = AxisEdit::new(Axis::Col, EditKind::Delete, 0, 1).unwrap();
        assert!(shift_link_targets(["https://a.example/x#A1"], "S", "S", &del).is_empty());
    }

    #[test]
    fn sheet_rename_and_delete_follow_same_location_rules() {
        assert_eq!(
            follow_sheet_change_links(
                ["#Old!B2:C5", "#Keep!A1"],
                SheetChange::Rename {
                    from: "old",
                    to: "New Sheet",
                }
            ),
            vec![("#Old!B2:C5".to_string(), "#'New Sheet'!B2:C5".to_string())]
        );
        assert_eq!(
            follow_sheet_change_links(
                ["#Old!A1"],
                SheetChange::Delete {
                    name: "Old",
                    tab_order: &["Old"],
                }
            ),
            vec![("#Old!A1".to_string(), "##REF!".to_string())]
        );
    }
}
