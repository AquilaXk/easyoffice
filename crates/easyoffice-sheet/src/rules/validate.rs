//! ECMA-376 Part 1 §18.3.1.33 Worksheet Data Validation (`dataValidation`) evaluator.
//!
//! Validates candidate cell inputs against whole-number, decimal, date, time, text-length,
//! list, multi-list, checkbox, and bounded custom formula constraints using zero-mutation virtual
//! cell overlays so custom validation preserves workbook cell contents and recalculation memos.

use super::cf::truthy;
use super::data::{Cells, SheetCells};
use crate::date_locale_parse::parse_date_serial_locale;
use crate::{EvalContext, EvaluatedCellValue, MemoTable, PackedCellCoordinate, WorkbookEngine};
use easyoffice_formats::{numeric_cell_value, CellBox, Cmp, DataValidation, DvAlert, DvKind};
use std::time::Duration;

const MAX_VALIDATION_TIME: Duration = Duration::from_secs(2);
const CHECKBOX_TRUE_DEFAULT: &str = "TRUE";
const CHECKBOX_FALSE_DEFAULT: &str = "FALSE";

/// Validation decision for a candidate edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Valid,
    Invalid {
        alert: DvAlert,
        title: String,
        message: String,
        /// Mirrors `showErrorMessage`: when `false`, invalid values pass silently without prompting.
        show: bool,
    },
}

fn parse_cell_input(raw: &str) -> EvaluatedCellValue {
    if let Some(literal) = raw.strip_prefix('\'') {
        return EvaluatedCellValue::Text(literal.to_string());
    }
    let trimmed = raw.trim();
    if let Some(n) = numeric_cell_value(trimmed) {
        return EvaluatedCellValue::Number(n);
    }
    if trimmed.eq_ignore_ascii_case("TRUE") {
        return EvaluatedCellValue::Boolean(true);
    }
    if trimmed.eq_ignore_ascii_case("FALSE") {
        return EvaluatedCellValue::Boolean(false);
    }
    EvaluatedCellValue::Text(raw.to_string())
}

#[inline]
fn parse_clock_fraction(s: &str) -> Option<f64> {
    let mut parts = s.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let sec: f64 = parts.next().map_or(Some(0.0), |p| p.parse().ok())?;
    (parts.next().is_none()
        && (0.0..24.0).contains(&h)
        && (0.0..60.0).contains(&m)
        && (0.0..60.0).contains(&sec))
    .then_some((h * 3600.0 + m * 60.0 + sec) / 86_400.0)
}

fn eval_numeric_bound(expr_text: &str, kind: DvKind, cells: &mut dyn Cells) -> Option<f64> {
    let expr = expr_text.trim().trim_start_matches('=');
    if let Ok(n) = expr.parse::<f64>() {
        return Some(n);
    }
    if kind == DvKind::Date {
        if let Some(serial) = parse_date_serial_locale(expr.trim_matches('"')) {
            return Some(serial);
        }
    }
    if kind == DvKind::Time {
        if let Some(frac) = parse_clock_fraction(expr.trim_matches('"')) {
            return Some(frac);
        }
    }
    match cells.eval_formula(expr) {
        EvaluatedCellValue::Number(n) => Some(n),
        _ => None,
    }
}

#[inline]
fn compare_scalar(cmp: Cmp, v: f64, a: f64, b: f64) -> bool {
    match cmp {
        Cmp::Between => v >= a.min(b) && v <= a.max(b),
        Cmp::NotBetween => v < a.min(b) || v > a.max(b),
        Cmp::Equal => v == a,
        Cmp::NotEqual => v != a,
        Cmp::Greater => v > a,
        Cmp::GreaterEqual => v >= a,
        Cmp::Less => v < a,
        Cmp::LessEqual => v <= a,
    }
}

/// Resolves list candidates from a comma-separated inline list (`"a, b, c"`) or a range formula.
pub(crate) fn list_items(dv: &DataValidation, cells: &mut dyn Cells) -> Vec<String> {
    match dv.a.strip_prefix('=') {
        None => {
            dv.a.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        }
        Some(reference) => {
            let (sheet, range_ref) = match reference.rsplit_once('!') {
                Some((name, target)) => (
                    Some(WorkbookEngine::unquote_formula_sheet_token(name).unwrap_or(name.into())),
                    target,
                ),
                None => (None, reference),
            };
            let Some(rect) = CellBox::parse(range_ref) else {
                return Vec::new();
            };
            let mut items = Vec::new();
            let area = rect.area().min(super::data::BLANK_SCAN_CELLS);
            let width = u64::from(rect.col1 - rect.col0 + 1);
            for offset in 0..area {
                let row = rect.row0 + (offset / width) as u32;
                let col = rect.col0 + (offset % width) as u32;
                let at = PackedCellCoordinate((u64::from(row) << 32) | u64::from(col));
                let val = match &sheet {
                    None => cells.value(at),
                    Some(name) => match cells.value_on(name, at) {
                        Some(v) => v,
                        None => return Vec::new(),
                    },
                };
                if val != EvaluatedCellValue::Empty {
                    items.push(val.to_display_string());
                }
            }
            items
        }
    }
}

fn validate_against_rule(dv: &DataValidation, cells: &mut dyn Cells, input: &str) -> bool {
    let parsed = parse_cell_input(input);
    let char_count = input.strip_prefix('\'').unwrap_or(input).chars().count() as f64;

    match dv.kind {
        DvKind::Whole | DvKind::Decimal => {
            let EvaluatedCellValue::Number(n) = parsed else {
                return false;
            };
            if dv.kind == DvKind::Whole && n.fract() != 0.0 {
                return false;
            }
            let Some(a) = eval_numeric_bound(&dv.a, dv.kind, cells) else {
                return false;
            };
            let b = if dv.cmp.takes_two() {
                let Some(v) = eval_numeric_bound(&dv.b, dv.kind, cells) else {
                    return false;
                };
                v
            } else {
                0.0
            };
            compare_scalar(dv.cmp, n, a, b)
        }
        DvKind::TextLength => {
            let Some(a) = eval_numeric_bound(&dv.a, dv.kind, cells) else {
                return false;
            };
            let b = if dv.cmp.takes_two() {
                let Some(v) = eval_numeric_bound(&dv.b, dv.kind, cells) else {
                    return false;
                };
                v
            } else {
                0.0
            };
            compare_scalar(dv.cmp, char_count, a, b)
        }
        DvKind::Date | DvKind::Time => {
            let candidate = match parsed {
                EvaluatedCellValue::Number(n) => Some(n),
                EvaluatedCellValue::Text(ref s) if dv.kind == DvKind::Date => {
                    parse_date_serial_locale(s)
                }
                EvaluatedCellValue::Text(ref s) => parse_clock_fraction(s),
                _ => None,
            };
            let Some(v) = candidate else {
                return false;
            };
            let Some(a) = eval_numeric_bound(&dv.a, dv.kind, cells) else {
                return false;
            };
            let b = if dv.cmp.takes_two() {
                let Some(x) = eval_numeric_bound(&dv.b, dv.kind, cells) else {
                    return false;
                };
                x
            } else {
                0.0
            };
            compare_scalar(dv.cmp, v, a, b)
        }
        DvKind::List => {
            let items = list_items(dv, cells);
            if dv.a.starts_with('=') {
                items.iter().any(|item| item.eq_ignore_ascii_case(input))
            } else {
                items.iter().any(|item| item == input)
            }
        }
        DvKind::ListMultiple => {
            let items = list_items(dv, cells);
            let mut has_part = false;
            for part in input
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                has_part = true;
                if !items.iter().any(|item| item.eq_ignore_ascii_case(part)) {
                    return false;
                }
            }
            has_part
        }
        DvKind::Checkbox => {
            let checked = if dv.a.trim().is_empty() {
                CHECKBOX_TRUE_DEFAULT
            } else {
                dv.a.trim()
            };
            let unchecked = if dv.b.trim().is_empty() {
                CHECKBOX_FALSE_DEFAULT
            } else {
                dv.b.trim()
            };
            if checked.eq_ignore_ascii_case(unchecked) {
                return false;
            }
            let trimmed = input.trim();
            trimmed.eq_ignore_ascii_case(checked) || trimmed.eq_ignore_ascii_case(unchecked)
        }
        DvKind::Custom => {
            let expr = dv.a.trim().trim_start_matches('=');
            !expr.is_empty() && truthy(&cells.eval_formula(expr))
        }
    }
}

/// Validates user `input` at `coord` on `sheet` under standard time limits, keeping `memo` intact.
pub fn validate_input(
    wb: &mut WorkbookEngine,
    sheet: usize,
    rules: &[DataValidation],
    coord: PackedCellCoordinate,
    input: &str,
    memo: MemoTable,
) -> (Verdict, MemoTable) {
    validate_within(wb, sheet, rules, coord, input, memo, MAX_VALIDATION_TIME)
}

/// Validates `input` with an explicit execution deadline `limit`.
pub(crate) fn validate_within(
    wb: &mut WorkbookEngine,
    sheet: usize,
    rules: &[DataValidation],
    coord: PackedCellCoordinate,
    input: &str,
    memo: MemoTable,
    limit: Duration,
) -> (Verdict, MemoTable) {
    let Some(rule) = rules.iter().find(|dv| {
        dv.ranges
            .iter()
            .any(|rect| rect.contains(coord.row(), coord.col()))
    }) else {
        return (Verdict::Valid, memo);
    };
    if input.is_empty() || input.trim_start().starts_with('=') {
        return (Verdict::Valid, memo);
    }

    let is_custom = rule.kind == DvKind::Custom;
    let sid = wb.sheets()[sheet].resolved_sheet_id();
    let (active_memo, preserved_memo) = if is_custom {
        (MemoTable::new(sid), Some(memo))
    } else {
        (memo, None)
    };

    let (accepted, updated_memo) = {
        let mut ctx = EvalContext::with_workbook(wb, sid).with_time_limit(limit);
        ctx.memo = active_memo;
        if is_custom {
            ctx.cell_overlay = Some((sid, coord, parse_cell_input(input)));
        }
        let passed = {
            let mut cells = SheetCells {
                sheet: &wb.sheets()[sheet],
                ctx: &mut ctx,
            };
            validate_against_rule(rule, &mut cells, input) && !ctx.expired()
        };
        (passed, ctx.memo)
    };

    let returned_memo = preserved_memo.unwrap_or(updated_memo);
    let verdict = if accepted {
        Verdict::Valid
    } else {
        Verdict::Invalid {
            alert: rule.alert,
            title: rule.error_title.clone(),
            message: rule.error.clone(),
            show: rule.show_error,
        }
    };
    (verdict, returned_memo)
}
