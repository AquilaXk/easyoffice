//! Shared argument decoding and validation rules for bond, depreciation, Bessel, and unit
//! conversion formulas per OASIS OpenFormula 1.3 scalar coercion and error precedence.

use crate::coercion::coerce_to_number;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

/// Maximum serial date accepted by the 1900 spreadsheet epoch (`9999-12-31`).
pub(crate) const MAX_SERIAL: f64 = 2_958_465.0;

/// Policy for empty and logical scalar arguments.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArgRule {
    /// Rejects logical values with `#VALUE!`; coerces blanks to `0.0`.
    Strict,
    /// Rejects logical values with `#VALUE!` and required missing/blank arguments with `#N/A`.
    BlankNa,
    /// Accepts logical values as `1.0`/`0.0` and blanks as `0.0`.
    BoolOk,
}

/// Pre-validated scalar argument vector evaluated in declaration order.
pub(crate) struct FinArgs {
    vals: Vec<EvaluatedCellValue>,
}

impl FinArgs {
    /// Parses argument `i` as a finite spreadsheet number.
    pub(crate) fn num(&self, i: usize) -> Result<f64, FormulaError> {
        self.num_or(i, 0.0)
    }

    /// Parses optional argument `i`, returning `default` when omitted or empty.
    pub(crate) fn num_or(&self, i: usize, default: f64) -> Result<f64, FormulaError> {
        match self.vals.get(i) {
            None | Some(EvaluatedCellValue::Empty) => Ok(default),
            Some(v) => scalar_to_finite(v),
        }
    }

    /// Parses optional argument `i` truncated toward zero, defaulting to `default`.
    pub(crate) fn int_or(&self, i: usize, default: f64) -> Result<f64, FormulaError> {
        Ok(self.num_or(i, default)?.trunc())
    }

    /// Returns argument `i` rendered as display text.
    pub(crate) fn text(&self, i: usize) -> String {
        self.vals
            .get(i)
            .map(EvaluatedCellValue::to_display_string)
            .unwrap_or_default()
    }

    /// Parses argument `i` as an integer date serial in `[0, MAX_SERIAL]`.
    pub(crate) fn date(&self, i: usize) -> Result<i64, FormulaError> {
        let serial = self.num(i)?.trunc();
        if !(0.0..=MAX_SERIAL).contains(&serial) {
            Err(FormulaError::Num)
        } else {
            Ok(serial as i64)
        }
    }
}

fn scalar_to_finite(value: &EvaluatedCellValue) -> Result<f64, FormulaError> {
    let n = match value {
        EvaluatedCellValue::Number(v) => *v,
        EvaluatedCellValue::Boolean(b) => f64::from(u8::from(*b)),
        EvaluatedCellValue::Empty => 0.0,
        EvaluatedCellValue::Text(_) => coerce_to_number(value)?,
        EvaluatedCellValue::Error(e) => return Err(*e),
    };
    if n.is_finite() {
        Ok(n)
    } else {
        Err(FormulaError::Num)
    }
}

impl SheetEngine {
    /// Evaluates `args` against `[min, max]` arity and `rule` type/blank constraints.
    pub(crate) fn fin_args(
        &self,
        args: &[Expr],
        (min, max): (usize, usize),
        rule: ArgRule,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<FinArgs, FormulaError> {
        if args.len() < min || args.len() > max {
            return Err(FormulaError::Value);
        }
        let mut vals = Vec::with_capacity(args.len());
        for (idx, expr) in args.iter().enumerate() {
            if matches!(expr.peeled(), Expr::Missing) {
                if idx < min && rule == ArgRule::BlankNa {
                    return Err(FormulaError::Na);
                }
                vals.push(EvaluatedCellValue::Empty);
                continue;
            }
            let val = self.eval_arg_val(expr, ctx, depth)?;
            match val {
                EvaluatedCellValue::Error(e) => return Err(e),
                EvaluatedCellValue::Boolean(_) if rule != ArgRule::BoolOk => {
                    return Err(FormulaError::Value);
                }
                EvaluatedCellValue::Empty if idx < min && rule == ArgRule::BlankNa => {
                    return Err(FormulaError::Na);
                }
                other => vals.push(other),
            }
        }
        Ok(FinArgs { vals })
    }
}
