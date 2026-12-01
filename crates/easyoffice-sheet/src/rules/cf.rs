//! ECMA-376 Part 1 §18.3.1 Conditional Formatting (`cfRule`) rule compiler and evaluator.
//!
//! Compiles worksheet conditional formatting specifications into immutable evaluation plans:
//! - Cell value & text predicates (§18.3.1.10 `cellIs`, `containsText`, `beginsWith`, `endsWith`)
//! - Blanks, error states, and relative calendar periods (§18.18.82 `ST_TimePeriod`)
//! - Statistical ranks (`top10`), averages (`aboveAverage` with standard deviations), and duplicates
//! - Multi-stop RGB color gradients (`colorScale`, §18.3.1.15) with degenerate-span safety
//! - Axis-aware proportional data bars (`dataBar`, §18.3.1.30; `axisPosition` automatic/midpoint/none)
//! - Threshold icon sets (`iconSet`, §18.3.1.49)

use super::data::{Cells, RangeData};
use super::period::period_days;
use super::{Bar, Icon};
use crate::{EvaluatedCellValue, FormulaError};
use easyoffice_formats::{
    CfBarAxis, CfBarDirection, CfKind, CfRule, CfValue, Cmp, TextOp, ValueKind,
};
use std::collections::HashMap;

/// Outcome emitted by evaluating one compiled rule on a single cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Style,
    Color(u32),
    Bar(Bar),
    Icon(Icon),
}

/// Dependency scope of a conditional formatting rule for incremental invalidation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Locality {
    /// Only the cell's own value and constants.
    Cell,
    /// Statistics over the rule's target range.
    Range,
    /// Cells anywhere on the local sheet.
    LocalSheet,
    /// Other sheets or volatile functions (`INDIRECT`, `OFFSET`, `NOW`, ...).
    Sheet,
}

#[inline]
fn is_constant_expr(text: &str) -> bool {
    let t = text.trim();
    t.parse::<f64>().is_ok() || (t.len() >= 2 && t.starts_with('"') && t.ends_with('"'))
}

#[inline]
fn expr_crosses_sheet_or_volatile(expr: &str) -> bool {
    if expr.contains('!') {
        return true;
    }
    let upper = expr.to_ascii_uppercase();
    upper.contains("INDIRECT(")
        || upper.contains("OFFSET(")
        || upper.contains("RAND(")
        || upper.contains("NOW(")
        || upper.contains("TODAY(")
}

#[inline]
fn expr_scope(expr: &str) -> Locality {
    let body = expr.trim().trim_start_matches('=');
    if is_constant_expr(body) {
        Locality::Cell
    } else if expr_crosses_sheet_or_volatile(body) {
        Locality::Sheet
    } else {
        Locality::LocalSheet
    }
}

/// Computes minimal invalidation locality for `kind`.
pub(crate) fn locality(kind: &CfKind) -> Locality {
    let span_locality = |vals: &[&CfValue]| {
        if vals.iter().any(|v| v.kind == ValueKind::Formula) {
            if vals
                .iter()
                .filter(|v| v.kind == ValueKind::Formula)
                .any(|v| expr_crosses_sheet_or_volatile(&v.text))
            {
                Locality::Sheet
            } else {
                Locality::LocalSheet
            }
        } else if vals.iter().all(|v| v.kind == ValueKind::Num) {
            Locality::Cell
        } else {
            Locality::Range
        }
    };

    match kind {
        CfKind::CellIs { a, b, .. } => {
            let la = expr_scope(a);
            let lb = if b.trim().is_empty() {
                Locality::Cell
            } else {
                expr_scope(b)
            };
            match (la, lb) {
                (Locality::Sheet, _) | (_, Locality::Sheet) => Locality::Sheet,
                (Locality::LocalSheet, _) | (_, Locality::LocalSheet) => Locality::LocalSheet,
                _ => la.max(lb),
            }
        }
        CfKind::Text { .. }
        | CfKind::Blanks { .. }
        | CfKind::Errors { .. }
        | CfKind::TimePeriod(_) => Locality::Cell,
        CfKind::Top { .. } | CfKind::Average { .. } | CfKind::Duplicates { .. } => Locality::Range,
        CfKind::Expression(formula) => expr_scope(formula),
        CfKind::ColorScale(stops) => {
            let refs: Vec<&CfValue> = stops.iter().map(|(v, _)| v).collect();
            span_locality(&refs)
        }
        CfKind::DataBar { min, max, .. } => span_locality(&[min, max]),
        CfKind::IconSet { thresholds, .. } => {
            let refs: Vec<&CfValue> = thresholds.iter().collect();
            span_locality(&refs)
        }
    }
}

/// Resolved scalar comparison operand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    Num(f64),
    Text(String),
}

fn eval_operand(text: &str, cells: &mut dyn Cells) -> Operand {
    let expr = text.trim().trim_start_matches('=');
    if let Ok(n) = expr.parse::<f64>() {
        return Operand::Num(n);
    }
    match cells.eval_formula(expr) {
        EvaluatedCellValue::Number(n) => Operand::Num(n),
        EvaluatedCellValue::Boolean(b) => Operand::Num(f64::from(u8::from(b))),
        EvaluatedCellValue::Empty => Operand::Num(0.0),
        EvaluatedCellValue::Text(s) => Operand::Text(s),
        EvaluatedCellValue::Error(_) => Operand::Text(expr.to_string()),
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) enum DupKey {
    Num(u64),
    Bool(bool),
    Error(FormulaError),
    Text(String),
}

#[inline]
fn dup_key_of(value: &EvaluatedCellValue) -> Option<DupKey> {
    Some(match value {
        EvaluatedCellValue::Empty => return None,
        EvaluatedCellValue::Number(n) => {
            let canon = if *n == 0.0 { 0.0 } else { *n };
            DupKey::Num(canon.to_bits())
        }
        EvaluatedCellValue::Boolean(b) => DupKey::Bool(*b),
        EvaluatedCellValue::Error(e) => DupKey::Error(*e),
        EvaluatedCellValue::Text(s) if s.trim().is_empty() => return None,
        EvaluatedCellValue::Text(s) => DupKey::Text(fold_text(s)),
    })
}

#[inline]
fn fold_text(text: &str) -> String {
    if text.is_ascii() {
        text.to_ascii_lowercase()
    } else {
        text.to_lowercase()
    }
}

/// Pre-resolved evaluation plan for one conditional formatting rule over its target ranges.
pub(crate) enum Plan {
    CellIs {
        cmp: Cmp,
        a: Operand,
        b: Operand,
    },
    Text {
        op: TextOp,
        needle: String,
    },
    Blanks(bool),
    Errors(bool),
    Period(i64, i64),
    Rank {
        cut: f64,
        bottom: bool,
    },
    Average {
        line: f64,
        above: bool,
        equal: bool,
    },
    Duplicates {
        counts: HashMap<DupKey, u32>,
        unique: bool,
    },
    Scale(Vec<(f64, u32)>),
    Bar(BarPlan),
    Icons {
        set: u8,
        thresholds: Vec<(f64, bool)>,
        reverse: bool,
    },
}

pub(crate) struct BarPlan {
    min: f64,
    max: f64,
    axis_pct: u8,
    positive: u32,
    negative: u32,
    gradient: bool,
    direction: CfBarDirection,
    border: bool,
    border_positive: u32,
    border_negative: u32,
    axis_position: CfBarAxis,
    axis_color: u32,
}

#[inline]
fn parse_pct_value(v: &CfValue) -> f64 {
    v.text
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        .clamp(0.0, 100.0)
}

fn resolve_cf_value(v: &CfValue, data: &RangeData, cells: &mut dyn Cells) -> Option<f64> {
    match v.kind {
        ValueKind::Num => v.text.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        ValueKind::Min => data.sorted().first().copied(),
        ValueKind::Max => data.sorted().last().copied(),
        ValueKind::Percent => {
            let min = *data.sorted().first()?;
            let max = *data.sorted().last()?;
            Some(min + (parse_pct_value(v) / 100.0) * (max - min))
        }
        ValueKind::Percentile => data.percentile(parse_pct_value(v)),
        ValueKind::Formula => match cells.eval_formula(v.text.trim().trim_start_matches('=')) {
            EvaluatedCellValue::Number(n) if n.is_finite() => Some(n),
            _ => None,
        },
    }
}

fn rank_threshold(n: u32, percent: bool, bottom: bool, data: &RangeData) -> Option<f64> {
    let sorted = data.sorted();
    let len = sorted.len();
    if len == 0 {
        return None;
    }
    if percent {
        let frac = f64::from(n.min(100)) / 100.0;
        let count = (frac * len as f64).floor() as usize;
        let offset = count.saturating_sub(1).min(len - 1);
        return Some(if bottom {
            sorted[offset]
        } else {
            sorted[len - 1 - offset]
        });
    }
    let rank_offset = (n as usize).min(len).saturating_sub(1);
    Some(if bottom {
        sorted[rank_offset]
    } else {
        sorted[len - 1 - rank_offset]
    })
}

fn compile_bar_plan(kind: &CfKind, data: &RangeData, cells: &mut dyn Cells) -> Option<BarPlan> {
    let CfKind::DataBar {
        min: min_val,
        max: max_val,
        positive,
        negative,
        gradient,
        direction,
        border,
        border_positive,
        border_negative,
        axis_position,
        axis_color,
        ..
    } = kind
    else {
        return None;
    };
    let a = resolve_cf_value(min_val, data, cells)?;
    let b = resolve_cf_value(max_val, data, cells)?;
    let (min, max) = (a.min(b), a.max(b));
    let axis_pct = match *axis_position {
        CfBarAxis::Midpoint => 50,
        CfBarAxis::None => 0,
        CfBarAxis::Automatic => {
            let pos = if min < 0.0 && max <= 0.0 {
                100.0
            } else if min < 0.0 && max > 0.0 {
                (min.abs() / (max.abs() + min.abs()) * 100.0).clamp(1.0, 99.0)
            } else if min >= 0.0 && max > 0.0 {
                0.0
            } else {
                50.0
            };
            pos.round().clamp(0.0, 100.0) as u8
        }
    };
    Some(BarPlan {
        min,
        max,
        axis_pct,
        positive: *positive,
        negative: *negative,
        gradient: *gradient,
        direction: *direction,
        border: *border,
        border_positive: *border_positive,
        border_negative: *border_negative,
        axis_position: *axis_position,
        axis_color: *axis_color,
    })
}

/// Builds an evaluation [`Plan`] for `rule` from preloaded `data` and workbook `cells`.
pub(crate) fn make_plan(
    rule: &CfRule,
    data: &RangeData,
    cells: &mut dyn Cells,
    today: i64,
) -> Option<Plan> {
    Some(match &rule.kind {
        CfKind::CellIs { cmp, a, b } => {
            let mut op_a = match eval_operand(a, cells) {
                Operand::Text(t) => Operand::Text(fold_text(&t)),
                num => num,
            };
            let mut op_b = match eval_operand(b, cells) {
                Operand::Text(t) => Operand::Text(fold_text(&t)),
                num => num,
            };
            if matches!(cmp, Cmp::Between | Cmp::NotBetween) {
                match (&op_a, &op_b) {
                    (Operand::Num(x), Operand::Num(y)) if x > y => {
                        let (lo, hi) = (*y, *x);
                        op_a = Operand::Num(lo);
                        op_b = Operand::Num(hi);
                    }
                    (Operand::Text(x), Operand::Text(y)) if x > y => {
                        let lo = y.clone();
                        let hi = x.clone();
                        op_a = Operand::Text(lo);
                        op_b = Operand::Text(hi);
                    }
                    _ => {}
                }
            }
            Plan::CellIs {
                cmp: *cmp,
                a: op_a,
                b: op_b,
            }
        }
        CfKind::Text { op, text } => Plan::Text {
            op: *op,
            needle: fold_text(text),
        },
        CfKind::Blanks { not } => Plan::Blanks(*not),
        CfKind::Errors { not } => Plan::Errors(*not),
        CfKind::TimePeriod(period) => {
            let (first, last) = period_days(*period, today);
            Plan::Period(first, last)
        }
        CfKind::Top { n, percent, bottom } => Plan::Rank {
            cut: rank_threshold(*n, *percent, *bottom, data)?,
            bottom: *bottom,
        },
        CfKind::Average {
            above,
            equal,
            std_dev,
        } => {
            let mean = data.average()?;
            let delta = if *std_dev > 0 {
                data.std_dev()? * f64::from(*std_dev)
            } else {
                0.0
            };
            Plan::Average {
                line: if *above { mean + delta } else { mean - delta },
                above: *above,
                equal: *equal,
            }
        }
        CfKind::Duplicates { unique } => {
            let mut counts: HashMap<DupKey, u32> = HashMap::with_capacity(data.cells.len());
            for (_, v) in &data.cells {
                if let Some(key) = dup_key_of(v) {
                    *counts.entry(key).or_insert(0) += 1;
                }
            }
            Plan::Duplicates {
                counts,
                unique: *unique,
            }
        }
        CfKind::Expression(_) => return None,
        CfKind::ColorScale(stops) => {
            if stops.is_empty() {
                return None;
            }
            let mut resolved_vals = Vec::with_capacity(stops.len());
            for (v, _) in stops {
                resolved_vals.push(resolve_cf_value(v, data, cells)?);
            }
            resolved_vals.sort_unstable_by(f64::total_cmp);
            Plan::Scale(
                resolved_vals
                    .into_iter()
                    .zip(stops.iter().map(|(_, rgb)| *rgb))
                    .collect(),
            )
        }
        CfKind::DataBar { .. } => Plan::Bar(compile_bar_plan(&rule.kind, data, cells)?),
        CfKind::IconSet {
            set,
            thresholds,
            reverse,
            ..
        } => {
            if thresholds.is_empty() || thresholds.len() > 16 {
                return None;
            }
            let mut resolved = Vec::with_capacity(thresholds.len());
            for th in thresholds {
                resolved.push((resolve_cf_value(th, data, cells)?, th.gte));
            }
            Plan::Icons {
                set: *set,
                thresholds: resolved,
                reverse: *reverse,
            }
        }
    })
}

#[inline]
fn approx_eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
}

#[inline]
fn cmp_f64(cmp: Cmp, v: f64, a: f64, b: f64) -> bool {
    match cmp {
        Cmp::Between => v >= a.min(b) && v <= a.max(b),
        Cmp::NotBetween => v < a.min(b) || v > a.max(b),
        Cmp::Equal => approx_eq(v, a),
        Cmp::NotEqual => !approx_eq(v, a),
        Cmp::Greater => v > a,
        Cmp::GreaterEqual => v >= a,
        Cmp::Less => v < a,
        Cmp::LessEqual => v <= a,
    }
}

#[inline]
fn ascii_icase_cmp(lhs: &str, rhs: &str) -> std::cmp::Ordering {
    for (&lb, &rb) in lhs.as_bytes().iter().zip(rhs.as_bytes().iter()) {
        let a = lb.to_ascii_lowercase();
        let b = rb.to_ascii_lowercase();
        if a != b {
            return a.cmp(&b);
        }
    }
    lhs.len().cmp(&rhs.len())
}

fn cmp_text(cmp: Cmp, v: &str, a: &str, b: &str) -> bool {
    if v.is_ascii() && a.is_ascii() && b.is_ascii() {
        return match cmp {
            Cmp::Equal => v.eq_ignore_ascii_case(a),
            Cmp::NotEqual => !v.eq_ignore_ascii_case(a),
            Cmp::Greater => ascii_icase_cmp(v, a).is_gt(),
            Cmp::GreaterEqual => !ascii_icase_cmp(v, a).is_lt(),
            Cmp::Less => ascii_icase_cmp(v, a).is_lt(),
            Cmp::LessEqual => !ascii_icase_cmp(v, a).is_gt(),
            Cmp::Between => !ascii_icase_cmp(v, a).is_lt() && !ascii_icase_cmp(v, b).is_gt(),
            Cmp::NotBetween => ascii_icase_cmp(v, a).is_lt() || ascii_icase_cmp(v, b).is_gt(),
        };
    }
    let lv = fold_text(v);
    let ls = lv.as_str();
    match cmp {
        Cmp::Equal => ls == a,
        Cmp::NotEqual => ls != a,
        Cmp::Greater => ls > a,
        Cmp::GreaterEqual => ls >= a,
        Cmp::Less => ls < a,
        Cmp::LessEqual => ls <= a,
        Cmp::Between => ls >= a && ls <= b,
        Cmp::NotBetween => ls < a || ls > b,
    }
}

fn eval_cell_is(cmp: Cmp, a: &Operand, b: &Operand, value: &EvaluatedCellValue) -> bool {
    let sorts_above_numbers = matches!(
        cmp,
        Cmp::NotEqual | Cmp::NotBetween | Cmp::Greater | Cmp::GreaterEqual
    );
    let num_of = |op: &Operand| match op {
        Operand::Num(n) => Some(*n),
        Operand::Text(_) => None,
    };

    match value {
        EvaluatedCellValue::Error(_) => false,
        EvaluatedCellValue::Boolean(_) => sorts_above_numbers,
        EvaluatedCellValue::Text(s) => match (a, b) {
            (Operand::Text(x), Operand::Text(y)) => cmp_text(cmp, s, x, y),
            (Operand::Text(x), _) if !cmp.takes_two() => cmp_text(cmp, s, x, ""),
            _ => sorts_above_numbers,
        },
        other => {
            let v = other.as_number().unwrap_or(0.0);
            match (num_of(a), num_of(b)) {
                (Some(x), Some(y)) => cmp_f64(cmp, v, x, y),
                (Some(x), None) if !cmp.takes_two() => cmp_f64(cmp, v, x, 0.0),
                _ => matches!(cmp, Cmp::NotEqual | Cmp::Less | Cmp::LessEqual),
            }
        }
    }
}

#[inline]
fn ascii_contains_icase(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || (hay.len() >= needle.len()
            && hay.windows(needle.len()).any(|w| {
                w.iter()
                    .zip(needle.iter())
                    .all(|(h, n)| h.to_ascii_lowercase() == *n)
            }))
}

#[inline]
fn match_text_op(op: TextOp, needle: &str, hay: &str) -> bool {
    if needle.is_ascii() && hay.is_ascii() {
        let hb = hay.as_bytes();
        let nb = needle.as_bytes();
        return match op {
            TextOp::Contains => ascii_contains_icase(hb, nb),
            TextOp::NotContains => !ascii_contains_icase(hb, nb),
            TextOp::Begins => {
                hb.len() >= nb.len() && hb[..nb.len()].eq_ignore_ascii_case(needle.as_bytes())
            }
            TextOp::Ends => {
                hb.len() >= nb.len()
                    && hb[hb.len() - nb.len()..].eq_ignore_ascii_case(needle.as_bytes())
            }
        };
    }
    let lowered = fold_text(hay);
    match op {
        TextOp::Contains => lowered.contains(needle),
        TextOp::NotContains => !lowered.contains(needle),
        TextOp::Begins => lowered.starts_with(needle),
        TextOp::Ends => lowered.ends_with(needle),
    }
}

fn eval_text_rule(op: TextOp, needle: &str, value: &EvaluatedCellValue) -> bool {
    match value {
        EvaluatedCellValue::Text(s) => match_text_op(op, needle, s),
        EvaluatedCellValue::Empty => match op {
            TextOp::Contains | TextOp::Begins | TextOp::Ends => needle.is_empty(),
            TextOp::NotContains => !needle.is_empty(),
        },
        EvaluatedCellValue::Number(_) => {
            if !needle
                .bytes()
                .any(|b| b.is_ascii_digit() || b == b'.' || b == b'-')
            {
                return matches!(op, TextOp::NotContains);
            }
            let text = value.to_display_string();
            match_text_op(op, needle, &text)
        }
        _ => {
            let text = value.to_display_string();
            match_text_op(op, needle, &text)
        }
    }
}

#[inline]
fn interpolate_rgb(lo: (f64, u32), hi: (f64, u32), val: f64) -> u32 {
    let span = hi.0 - lo.0;
    if span.abs() <= f64::EPSILON {
        return hi.1;
    }
    let t = ((val - lo.0) / span).clamp(0.0, 1.0);
    let mut rgb = 0u32;
    for shift in [16u32, 8, 0] {
        let a = f64::from((lo.1 >> shift) & 0xFF);
        let b = f64::from((hi.1 >> shift) & 0xFF);
        rgb |= ((a + (b - a) * t).round().clamp(0.0, 255.0) as u32) << shift;
    }
    rgb
}

#[inline]
fn eval_color_scale(stops: &[(f64, u32)], val: f64) -> u32 {
    match stops.iter().position(|&(s, _)| s >= val) {
        Some(0) => stops[0].1,
        Some(idx) => interpolate_rgb(stops[idx - 1], stops[idx], val),
        None => stops[stops.len() - 1].1,
    }
}

fn eval_data_bar(plan: &BarPlan, val: f64) -> Option<Hit> {
    if val < plan.min || plan.min == plan.max || plan.max < plan.min {
        return None;
    }
    let has_axis = plan.axis_position == CfBarAxis::Midpoint
        || (plan.axis_position == CfBarAxis::Automatic && plan.axis_pct > 0 && plan.axis_pct < 100);

    let emit = |pct_float: f64, pos_side: bool| -> Option<Hit> {
        let pct = pct_float.round().clamp(-100.0, 100.0) as i8;
        if pct == 0 && !has_axis {
            return None;
        }
        Some(Hit::Bar(Bar {
            pct,
            start: plan.axis_pct,
            color: if pos_side {
                plan.positive
            } else {
                plan.negative
            },
            gradient: plan.gradient,
            direction: plan.direction,
            border: plan.border,
            border_color: if pos_side {
                plan.border_positive
            } else {
                plan.border_negative
            },
            axis_position: plan.axis_position,
            axis_color: plan.axis_color,
        }))
    };

    if val == 0.0 {
        return has_axis.then_some(Hit::Bar(Bar {
            pct: 0,
            start: plan.axis_pct,
            color: plan.positive,
            gradient: plan.gradient,
            direction: plan.direction,
            border: plan.border,
            border_color: plan.border_positive,
            axis_position: plan.axis_position,
            axis_color: plan.axis_color,
        }));
    }

    if plan.axis_position == CfBarAxis::None {
        if plan.min < 0.0 && plan.max > 0.0 {
            let max_abs = plan.max.abs().max(plan.min.abs());
            return if val > 0.0 {
                emit(((val / max_abs).min(1.0) * 100.0).clamp(0.0, 100.0), true)
            } else {
                emit(
                    -((val.abs() / max_abs).min(1.0) * 100.0).clamp(0.0, 100.0),
                    false,
                )
            };
        }
        return if plan.min < 0.0 && plan.max <= 0.0 {
            emit(
                -(((plan.max - val) / (plan.max - plan.min) * 100.0).clamp(0.0, 100.0)),
                false,
            )
        } else if plan.min >= 0.0 && plan.max > 0.0 {
            emit(
                ((1.0 - (plan.max - val) / (plan.max - plan.min)) * 100.0).clamp(0.0, 100.0),
                true,
            )
        } else {
            None
        };
    }

    if plan.min < 0.0 && plan.max <= 0.0 {
        emit(
            -(((plan.max - val) / (plan.max - plan.min) * 100.0).clamp(0.0, 100.0)),
            false,
        )
    } else if plan.min < 0.0 && plan.max > 0.0 {
        if val > 0.0 {
            emit(((val / plan.max).min(1.0) * 100.0).clamp(0.0, 100.0), true)
        } else {
            emit(
                -(((val / plan.min).min(1.0) * 100.0).clamp(0.0, 100.0)),
                false,
            )
        }
    } else if plan.min >= 0.0 && plan.max > 0.0 {
        emit(
            ((1.0 - (plan.max - val) / (plan.max - plan.min)) * 100.0).clamp(0.0, 100.0),
            true,
        )
    } else {
        None
    }
}

#[inline]
fn eval_icon_set(set: u8, thresholds: &[(f64, bool)], reverse: bool, val: f64) -> Hit {
    let count = thresholds.len();
    let idx = (1..count)
        .rev()
        .find(|&i| {
            let (t, gte) = thresholds[i];
            if gte {
                val >= t
            } else {
                val > t
            }
        })
        .unwrap_or(0);
    Hit::Icon(Icon {
        set,
        index: if reverse { count - 1 - idx } else { idx } as u8,
    })
}

/// Evaluates compiled `plan` against `value`.
pub(crate) fn apply_plan(plan: &Plan, value: &EvaluatedCellValue) -> Option<Hit> {
    match plan {
        Plan::CellIs { cmp, a, b } => eval_cell_is(*cmp, a, b, value).then_some(Hit::Style),
        Plan::Text { op, needle } => eval_text_rule(*op, needle, value).then_some(Hit::Style),
        Plan::Blanks(not) => {
            let is_blank = match value {
                EvaluatedCellValue::Empty => true,
                EvaluatedCellValue::Text(s) => s.trim().is_empty(),
                _ => false,
            };
            (is_blank != *not).then_some(Hit::Style)
        }
        Plan::Errors(not) => {
            (matches!(value, EvaluatedCellValue::Error(_)) != *not).then_some(Hit::Style)
        }
        Plan::Period(first, last) => match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => {
                let day = n.floor() as i64;
                (day >= *first && day <= *last).then_some(Hit::Style)
            }
            _ => None,
        },
        Plan::Rank { cut, bottom } => match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => {
                let matched = if *bottom { *n <= *cut } else { *n >= *cut };
                matched.then_some(Hit::Style)
            }
            _ => None,
        },
        Plan::Average { line, above, equal } => match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => {
                let matched = match (*above, *equal) {
                    (true, true) => *n >= *line,
                    (true, false) => *n > *line,
                    (false, true) => *n <= *line,
                    (false, false) => *n < *line,
                };
                matched.then_some(Hit::Style)
            }
            _ => None,
        },
        Plan::Duplicates { counts, unique } => {
            let key = dup_key_of(value)?;
            let count = counts.get(&key).copied().unwrap_or(0);
            let matched = if *unique { count == 1 } else { count > 1 };
            matched.then_some(Hit::Style)
        }
        Plan::Scale(stops) => match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => {
                Some(Hit::Color(eval_color_scale(stops, *n)))
            }
            _ => None,
        },
        Plan::Bar(bar_plan) => match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => eval_data_bar(bar_plan, *n),
            _ => None,
        },
        Plan::Icons {
            set,
            thresholds,
            reverse,
        } => match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => {
                Some(eval_icon_set(*set, thresholds, *reverse, *n))
            }
            _ => None,
        },
    }
}

/// Evaluates whether a formula conditional-format expression result is truthy.
#[inline]
pub(crate) fn truthy(value: &EvaluatedCellValue) -> bool {
    match value {
        EvaluatedCellValue::Boolean(b) => *b,
        EvaluatedCellValue::Number(n) => *n != 0.0,
        _ => false,
    }
}
