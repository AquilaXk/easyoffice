//! Reciprocal/inverse hyperbolic functions, significance rounding (`CEILING.*`/`FLOOR.*`/
//! `ISO.CEILING`), banker's rounding (`ROUNDBANK`), and share ratio (`PERCENTOF`) per OASIS
//! OpenFormula 1.3 §6.16.

use crate::sig_digits::{to_precision, EXCEL_PRECISION};
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type Fallible<T> = Result<T, FormulaError>;

/// Argument magnitude ceiling (`2^27`) for cyclic reciprocal trigonometric functions to prevent
/// complete loss of phase significance.
const TRIG_LIMIT: f64 = 134_217_728.0;

#[inline]
fn finite(v: f64) -> Fallible<EvaluatedCellValue> {
    if v.is_finite() {
        Ok(EvaluatedCellValue::Number(if v == 0.0 { 0.0 } else { v }))
    } else {
        Err(FormulaError::Num)
    }
}

#[inline]
fn reciprocal(v: f64) -> Fallible<EvaluatedCellValue> {
    if v == 0.0 {
        Err(FormulaError::DivByZero)
    } else {
        finite(1.0 / v)
    }
}

/// Rounds `number` to `step` significance with IEEE 15-digit quotient normalization.
///
/// When `symmetric` is true (`.MATH` with nonzero `mode` on negative inputs), rounding moves away
/// from/toward zero symmetrically by magnitude rather than `+infinity` / `-infinity`.
fn significance_round(number: f64, significance: f64, ceil: bool, symmetric: bool) -> f64 {
    if number == 0.0 || significance == 0.0 {
        return 0.0;
    }
    let step = significance.abs();
    let ratio = to_precision(number / step, EXCEL_PRECISION);
    let q = if symmetric && number < 0.0 {
        if ceil {
            ratio.floor()
        } else {
            ratio.ceil()
        }
    } else if ceil {
        ratio.ceil()
    } else {
        ratio.floor()
    };
    let out = q * step;
    if out == 0.0 {
        0.0
    } else {
        out
    }
}

/// Banker's round-half-to-even (`ROUNDBANK`) at `digits` decimal places using IEEE `round_ties_even`
/// after 15-significant-digit normalization and overflow-safe scaling.
fn round_banker(number: f64, digits: f64) -> f64 {
    if !number.is_finite() || !digits.is_finite() {
        return f64::NAN;
    }
    if number == 0.0 {
        return 0.0;
    }
    let d = digits.trunc();
    if d.abs() >= 308.0 {
        return if d > 0.0 { number } else { 0.0 };
    }
    let exp = number.abs().log10().floor();
    // Past ~16 significant digits from the decimal point, every binary float is already exact at d.
    if d > 16.0 - exp {
        return number;
    }
    let di = d as i32;
    let out = if di >= 0 {
        let scale = 10f64.powi(di);
        if !scale.is_finite() {
            return number;
        }
        let prod = number * scale;
        if !prod.is_finite() {
            return number;
        }
        to_precision(prod, EXCEL_PRECISION).round_ties_even() / scale
    } else {
        let scale = 10f64.powi(-di);
        if !scale.is_finite() {
            return 0.0;
        }
        let quot = to_precision(number / scale, EXCEL_PRECISION);
        quot.round_ties_even() * scale
    };
    if out == 0.0 {
        0.0
    } else {
        out
    }
}

fn eval_unary_trig(name: &str, x: f64) -> Fallible<EvaluatedCellValue> {
    match name {
        "ACOSH" if x < 1.0 => Err(FormulaError::Num),
        "ACOSH" => finite(x.acosh()),
        "ASINH" => finite(x.asinh()),
        "ATANH" if x.abs() >= 1.0 => Err(FormulaError::Num),
        "ATANH" => finite(x.atanh()),
        // OpenFormula principal branch for ACOT(x) is (0, pi).
        "ACOT" => finite(1.0_f64.atan2(x)),
        "ACOTH" if x.abs() <= 1.0 => Err(FormulaError::Num),
        "ACOTH" => finite(0.5 * ((x + 1.0) / (x - 1.0)).ln()),
        "COT" | "CSC" | "SEC" if x.abs() >= TRIG_LIMIT => Err(FormulaError::Num),
        "COT" if x == 0.0 => Err(FormulaError::DivByZero),
        "COT" => reciprocal(x.tan()),
        "CSC" if x == 0.0 => Err(FormulaError::DivByZero),
        "CSC" => reciprocal(x.sin()),
        "SEC" => reciprocal(x.cos()),
        "COTH" if x == 0.0 => Err(FormulaError::DivByZero),
        "COTH" => reciprocal(x.tanh()),
        "CSCH" if x == 0.0 => Err(FormulaError::DivByZero),
        "CSCH" if !x.sinh().is_finite() => finite(0.0),
        "CSCH" => reciprocal(x.sinh()),
        "SECH" if !x.cosh().is_finite() => finite(0.0),
        "SECH" => reciprocal(x.cosh()),
        _ => Err(FormulaError::Name),
    }
}

impl SheetEngine {
    /// Evaluates scalar argument as number, treating blank cells as `0.0`.
    pub(crate) fn eval_arg_num_blank_zero(
        &self,
        expr: &Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<f64> {
        let v = match self.eval_arg_val(expr, ctx, depth)? {
            EvaluatedCellValue::Empty => 0.0,
            other => other.as_number().ok_or(FormulaError::Value)?,
        };
        if v.is_finite() {
            Ok(v)
        } else {
            Err(FormulaError::Num)
        }
    }

    fn optional_num(
        &self,
        args: &[Expr],
        i: usize,
        default: f64,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<f64> {
        match args.get(i) {
            None | Some(Expr::Missing) => Ok(default),
            Some(arg) => self.eval_arg_num_blank_zero(arg, ctx, depth),
        }
    }

    /// `PERCENTOF(data_subset, data_all)`: sum of subset divided by sum of total.
    pub(crate) fn fn_percentof(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        if args.len() != 2 {
            return Err(FormulaError::Value);
        }
        let sum_arg = |arg: &Expr, c: &mut EvalContext<'_>| -> Fallible<f64> {
            match self.eval_streaming_range_agg_ctx("SUM", std::slice::from_ref(arg), c, depth)? {
                EvaluatedCellValue::Number(v) => Ok(v),
                EvaluatedCellValue::Error(e) => Err(e),
                _ => Err(FormulaError::Value),
            }
        };
        let subset = sum_arg(&args[0], ctx)?;
        let total = sum_arg(&args[1], ctx)?;
        if total == 0.0 {
            Err(FormulaError::DivByZero)
        } else {
            finite(subset / total)
        }
    }

    /// `ISO.CEILING(number, [significance])` (equivalent to `CEILING.PRECISE`).
    pub(crate) fn fn_iso_ceiling(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        self.eval_math_trig_func("CEILING.PRECISE", args, ctx, depth)
    }

    pub(crate) fn eval_math_trig_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let (min, max) = match name {
            "ROUNDBANK" => (2, 2),
            "CEILING.MATH" | "FLOOR.MATH" => (1, 3),
            "CEILING.PRECISE" | "FLOOR.PRECISE" => (1, 2),
            _ => (1, 1),
        };
        if args.len() < min || args.len() > max {
            return Err(FormulaError::Value);
        }
        let number = self.eval_arg_num_blank_zero(&args[0], ctx, depth)?;
        match name {
            "ROUNDBANK" => {
                let digits = self.eval_arg_num_blank_zero(&args[1], ctx, depth)?;
                finite(round_banker(number, digits))
            }
            "CEILING.MATH" | "FLOOR.MATH" | "CEILING.PRECISE" | "FLOOR.PRECISE" => {
                let default_sig = if number < 0.0 { -1.0 } else { 1.0 };
                let sig = self.optional_num(args, 1, default_sig, ctx, depth)?;
                let mode = self.optional_num(args, 2, 0.0, ctx, depth)?;
                let is_math = matches!(name, "CEILING.MATH" | "FLOOR.MATH");
                finite(significance_round(
                    number,
                    sig,
                    name.starts_with("CEILING"),
                    is_math && mode != 0.0,
                ))
            }
            _ => eval_unary_trig(name, number),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundbank_handles_ties_and_extreme_exponents() {
        assert_eq!(round_banker(2.5, 0.0), 2.0);
        assert_eq!(round_banker(3.5, 0.0), 4.0);
        assert_eq!(round_banker(2.345, 2.0), 2.34);
        assert_eq!(round_banker(2.355, 2.0), 2.36);
        assert_eq!(round_banker(1e30, 2.0), 1e30);
        assert_eq!(round_banker(1e-30, 0.0), 0.0);
        assert_eq!(round_banker(250.0, -2.0), 200.0);
        assert_eq!(round_banker(350.0, -2.0), 400.0);
        assert_eq!(round_banker(1.5, 400.0), 1.5);
        assert_eq!(round_banker(1.5, -400.0), 0.0);
    }
}
