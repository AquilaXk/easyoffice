//! Structural updates for conditional formatting rules and data validation constraints.
//!
//! Shifts ECMA-376 §18.3.1.10 (`cfRule`) and §18.3.1.33 (`dataValidation`) sqref intervals via
//! [`crate::axis::shift_boxes`] and rewrites formula operands via [`crate::axis::rewrite_formula_refs`],
//! keeping expression anchors sticky when the first rule range's starting cell is deleted.

use crate::axis::{rewrite_formula_refs, shift_boxes, Axis, AxisEdit, EditKind};
use easyoffice_formats::{CfKind, CfRule, CfValue, DataValidation, DvKind, SheetRules, ValueKind};

struct RewriteContext<'a> {
    own: &'a str,
    target: &'a str,
    edit: &'a AxisEdit,
}

impl RewriteContext<'_> {
    fn rewrite_text(&self, text: &mut String, collapse: bool) {
        if let Some(updated) =
            rewrite_formula_refs(text, self.own, self.target, self.edit, collapse)
        {
            *text = updated;
        }
    }
}

/// Visits every mutable formula string carried by `rule`, passing `is_expression` (`true` for
/// formula-based CF rules whose references anchor on the top-left range cell).
pub(super) fn cf_formulas(rule: &mut CfRule, mut visit: impl FnMut(&mut String, bool)) {
    let mut visit_cf_value = |val: &mut CfValue| {
        if val.kind == ValueKind::Formula {
            visit(&mut val.text, false);
        }
    };
    match &mut rule.kind {
        CfKind::CellIs { a, b, .. } => {
            visit(a, false);
            visit(b, false);
        }
        CfKind::Expression(formula) => visit(formula, true),
        CfKind::ColorScale(stops) => {
            for (val, _) in stops {
                visit_cf_value(val);
            }
        }
        CfKind::DataBar { min, max, .. } => {
            visit_cf_value(min);
            visit_cf_value(max);
        }
        CfKind::IconSet { thresholds, .. } => {
            for val in thresholds {
                visit_cf_value(val);
            }
        }
        _ => {}
    }
}

/// Visits mutable formula operands of a [`DataValidation`] rule, skipping literal list strings and
/// checkbox values.
pub(super) fn dv_formulas(rule: &mut DataValidation, mut visit: impl FnMut(&mut String)) {
    let is_literal_only =
        rule.kind == DvKind::Checkbox || (rule.kind.is_list() && !rule.a.starts_with('='));
    if is_literal_only {
        return;
    }
    visit(&mut rule.a);
    visit(&mut rule.b);
}

fn anchor_cell_deleted(rule: &CfRule, edit: &AxisEdit) -> bool {
    let Some(first) = rule.ranges.first() else {
        return false;
    };
    if !edit.covers_box(first) {
        return false;
    }
    let anchor_idx = match edit.axis {
        Axis::Row => first.row0,
        Axis::Col => first.col0,
    };
    edit.kind == EditKind::Delete && (edit.at..edit.at + edit.count).contains(&anchor_idx)
}

/// Shifts all CF and DV rules owned by `own` when `edit` mutates sheet `target`.
///
/// Rules on `target` whose ranges shrink to zero cells are dropped; returns `true` if `rules`
/// changed.
pub fn shift_rules(rules: &mut SheetRules, own: &str, target: &str, edit: &AxisEdit) -> bool {
    let before = rules.clone();
    let on_target_sheet = own.eq_ignore_ascii_case(target);
    let ctx = RewriteContext { own, target, edit };

    for rule in &mut rules.cf {
        let collapse = on_target_sheet && anchor_cell_deleted(rule, edit);
        if on_target_sheet {
            rule.ranges = shift_boxes(&rule.ranges, edit, false);
        }
        cf_formulas(rule, |text, is_expr| {
            ctx.rewrite_text(text, is_expr && collapse);
        });
    }

    for dv in &mut rules.dv {
        if on_target_sheet {
            dv.ranges = shift_boxes(&dv.ranges, edit, false);
        }
        dv_formulas(dv, |text| ctx.rewrite_text(text, false));
    }

    if on_target_sheet {
        rules.cf.retain(|r| !r.ranges.is_empty());
        rules.dv.retain(|r| !r.ranges.is_empty());
    }

    *rules != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_formats::{CellBox, CfStyle, Cmp};

    fn cell_is(range: CellBox, a: &str) -> CfRule {
        CfRule {
            ranges: vec![range],
            priority: 1,
            stop_if_true: false,
            kind: CfKind::CellIs {
                cmp: Cmp::Greater,
                a: a.to_string(),
                b: String::new(),
            },
            style: CfStyle::default(),
        }
    }

    fn rows(r0: u32, r1: u32) -> CellBox {
        CellBox {
            row0: r0,
            col0: 0,
            row1: r1,
            col1: 1,
        }
    }

    fn row_edit(kind: EditKind, at: u32, count: u32) -> AxisEdit {
        AxisEdit::new(Axis::Row, kind, at, count).unwrap()
    }

    #[test]
    fn ranges_and_operands_follow_insertion() {
        let mut rules = SheetRules {
            cf: vec![cell_is(rows(1, 5), "=$A$9"), cell_is(rows(10, 12), "5")],
            ..SheetRules::default()
        };
        assert!(shift_rules(
            &mut rules,
            "S",
            "S",
            &row_edit(EditKind::Insert, 3, 2)
        ));
        assert_eq!(rules.cf[0].ranges[0], rows(1, 7));
        assert!(matches!(&rules.cf[0].kind, CfKind::CellIs { a, .. } if a == "=$A$11"));
        assert_eq!(rules.cf[1].ranges[0], rows(12, 14));
    }

    #[test]
    fn a_row_bounded_column_insert_moves_the_ranges_inside_its_rows_only() {
        let at = |r: u32, c0: u32, c1: u32| CellBox {
            row0: r,
            col0: c0,
            row1: r,
            col1: c1,
        };
        let mut rules = SheetRules {
            cf: vec![cell_is(at(1, 3, 4), "=C2"), cell_is(at(2, 3, 4), "5")],
            ..SheetRules::default()
        };
        let edit = AxisEdit::new(Axis::Col, EditKind::Insert, 2, 1)
            .unwrap()
            .with_rows(1, 1)
            .unwrap();
        assert!(shift_rules(&mut rules, "S", "S", &edit));
        assert_eq!(rules.cf[0].ranges[0], at(1, 4, 5), "row 2 moves right");
        assert!(matches!(&rules.cf[0].kind, CfKind::CellIs { a, .. } if a == "=D2"));
        assert_eq!(rules.cf[1].ranges[0], at(2, 3, 4), "row 3 stays");
    }

    #[test]
    fn other_sheet_rule_rewrites_qualified_operands_without_moving_ranges() {
        let mut rules = SheetRules {
            cf: vec![cell_is(rows(0, 2), "=T!$A$2+A2")],
            ..SheetRules::default()
        };
        assert!(shift_rules(
            &mut rules,
            "S",
            "T",
            &row_edit(EditKind::Insert, 1, 1)
        ));
        assert_eq!(rules.cf[0].ranges[0], rows(0, 2));
        assert!(matches!(&rules.cf[0].kind, CfKind::CellIs { a, .. } if a == "=T!$A$3+A2"));
    }

    #[test]
    fn empty_rule_after_deletion_is_dropped_while_anchor_deletion_collapses_expr() {
        let mut expr_rule = cell_is(rows(1, 4), "");
        expr_rule.kind = CfKind::Expression("$A2>10".into());
        let mut rules = SheetRules {
            cf: vec![cell_is(rows(1, 2), "0"), expr_rule],
            ..SheetRules::default()
        };
        assert!(shift_rules(
            &mut rules,
            "S",
            "S",
            &row_edit(EditKind::Delete, 1, 2)
        ));
        assert_eq!(rules.cf.len(), 1);
        assert_eq!(rules.cf[0].ranges[0], rows(1, 2));
        assert!(matches!(&rules.cf[0].kind, CfKind::Expression(f) if f == "$A2>10"));
    }

    #[test]
    fn validation_literal_lists_stay_intact_while_formula_lists_move() {
        let mut literal_dv = DataValidation::new(vec![rows(0, 5)], DvKind::List);
        literal_dv.a = "A1,B2".into();
        let mut formula_dv = DataValidation::new(vec![rows(0, 5)], DvKind::List);
        formula_dv.a = "=S!$D$2:$D$8".into();
        let mut rules = SheetRules {
            dv: vec![literal_dv, formula_dv],
            ..SheetRules::default()
        };
        assert!(shift_rules(
            &mut rules,
            "S",
            "S",
            &row_edit(EditKind::Insert, 1, 3)
        ));
        assert_eq!(rules.dv[0].a, "A1,B2");
        assert_eq!(rules.dv[1].a, "=S!$D$5:$D$11");
    }
}
