//! Reciprocal, inverse hyperbolic, and significance/banker rounding functions per OASIS
//! OpenFormula 1.3 §6.16: `ACOSH`, `ASINH`, `ATANH`, `ACOT`, `ACOTH`, `COT`, `COTH`, `CSC`, `CSCH`,
//! `SEC`, `SECH`, `CEILING.MATH`, `CEILING.PRECISE`, `FLOOR.MATH`, `FLOOR.PRECISE`, `ROUNDBANK`,
//! `ISO.CEILING`, and `PERCENTOF`.
//!
//! Numeric scalar coercion accepts blanks as 0, booleans as 1/0, and numeric text (`#VALUE!` on
//! non-numeric text); non-finite outputs yield `#NUM!`.

use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type Fallible<T> = Result<T, FormulaError>;

/// Domain guard (`2^27`) above which reciprocal trig evaluations (`COT`, `CSC`, `SEC`) return `#NUM!`.
const TRIG_LIMIT: f64 = 134_217_728.0;
/// Precision bounds beyond which `ROUNDBANK` returns the value unchanged or rounds to zero.
const BANK_MAX_DIGITS: f64 = 16.0;
/// Halfway tie tolerance band around `0.5` after scaling in `ROUNDBANK`.
const BANK_HALF_BAND: f64 = 1e-8;

/// Upper integer snap absorbing 1-ULP IEEE-754 binary noise around integer multiples.
fn ceil_eps(x: f64) -> f64 {
    (x - f64::EPSILON * x.abs().max(1.0)).ceil()
}

fn floor_eps(x: f64) -> f64 {
    (x + f64::EPSILON * x.abs().max(1.0)).floor()
}

/// The significance rounding of `CEILING.MATH` and `FLOOR.MATH`: toward the larger value, or away
/// from zero for a negative number when `mode` is not 0. The sign of `significance` is ignored.
fn round_to_multiple(up: bool, number: f64, significance: f64, mode: f64) -> f64 {
    let step = |x: f64| if up { ceil_eps(x) } else { floor_eps(x) };
    if number < 0.0 && mode != 0.0 {
        if significance < 0.0 {
            step(number.abs() / significance.abs()) * significance
        } else {
            -step(number.abs() / significance) * significance
        }
    } else if significance < 0.0 {
        -step(number / significance.abs()) * significance
    } else {
        step(number / significance) * significance
    }
}

/// `ROUNDBANK`: halves round to the even neighbor; the scaled value is first fixed to 8 decimals.
fn round_bank(number: f64, digits: f64) -> f64 {
    if !number.is_finite() {
        return number;
    }
    if digits > BANK_MAX_DIGITS || number.abs() >= 4_503_599_627_370_496.0 {
        return number;
    }
    if digits < -BANK_MAX_DIGITS {
        return 0.0;
    }
    let multiplier = 10f64.powf(digits);
    let scaled = round_decimals(number * multiplier, 8);
    let integer = scaled.floor();
    let fraction = scaled - integer;
    let mut result = (scaled + 0.5).floor();
    if fraction > 0.5 - BANK_HALF_BAND && fraction < 0.5 + BANK_HALF_BAND {
        result = if integer % 2.0 == 0.0 {
            integer
        } else {
            integer + 1.0
        };
    }
    if digits == 0.0 {
        result
    } else {
        result / multiplier
    }
}

/// Pure f64 scale/rounding replacing format!("{:.places$}").parse() round-trip.
#[inline]
fn round_decimals(x: f64, places: usize) -> f64 {
    let scale = 10f64.powi(places as i32);
    if !x.is_finite() || x.abs() >= 4_503_599_627_370_496.0 / scale {
        return x;
    }
    (x * scale).round() / scale
}

fn finite(v: f64) -> Fallible<EvaluatedCellValue> {
    if v.is_finite() {
        Ok(EvaluatedCellValue::Number(v))
    } else {
        Err(FormulaError::Num)
    }
}

/// The reciprocal functions and the inverse hyperbolic functions of one number.
fn unary(name: &str, x: f64) -> Fallible<EvaluatedCellValue> {
    let reciprocal = |v: f64| {
        if v == 0.0 {
            Err(FormulaError::DivByZero)
        } else {
            finite(1.0 / v)
        }
    };
    match name {
        "ACOSH" => finite(x.acosh()),
        "ASINH" => finite(x.asinh()),
        "ATANH" => finite(x.atanh()),
        "ACOT" => {
            let r = (1.0 / x).atan();
            finite(if x < 0.0 { r + std::f64::consts::PI } else { r })
        }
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
        // SECH
        _ if !x.cosh().is_finite() => finite(0.0),
        _ => reciprocal(x.cosh()),
    }
}

impl SheetEngine {
    /// Evaluates a numeric scalar argument coercing blank cells to `0.0`.
    pub(crate) fn eval_arg_num_blank_zero(
        &self,
        arg: &Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<f64> {
        match self.eval_arg_val(arg, ctx, depth)? {
            EvaluatedCellValue::Empty => Ok(0.0),
            other => other.as_number().ok_or(FormulaError::Value),
        }
    }

    /// An optional number argument: absent or skipped (`f(1,,2)`) gives `default`.
    fn optional_num(
        &self,
        arg: Option<&Expr>,
        default: f64,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<f64> {
        match arg {
            None | Some(Expr::Missing) => Ok(default),
            Some(arg) => self.eval_arg_num_blank_zero(arg, ctx, depth),
        }
    }

    /// `PERCENTOF(subset, total)`: the sum of `subset` as a share of the sum of `total`.
    pub(crate) fn fn_percentof(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        if args.len() != 2 {
            return Err(FormulaError::Value);
        }
        // Evaluate streaming `SUM` on each argument independently.
        let fn_sum = |arg: &Expr, ctx: &mut EvalContext<'_>| {
            self.eval_streaming_range_agg_ctx("SUM", std::slice::from_ref(arg), ctx, depth)
        };
        let part = match fn_sum(&args[0], ctx)? {
            EvaluatedCellValue::Number(v) => v,
            _ => return Err(FormulaError::Value),
        };
        let total = match fn_sum(&args[1], ctx)? {
            EvaluatedCellValue::Number(v) => v,
            _ => return Err(FormulaError::Value),
        };
        if total == 0.0 {
            // Division by zero
            return Err(FormulaError::DivByZero);
        }
        Ok(EvaluatedCellValue::Number(part / total))
    }

    pub(crate) fn fn_iso_ceiling(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        // ISO.CEILING is equivalent to CEILING.PRECISE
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
        if !(min..=max).contains(&args.len()) {
            return Err(FormulaError::Value);
        }
        let number = self.eval_arg_num_blank_zero(&args[0], ctx, depth)?;
        match name {
            "ROUNDBANK" => {
                let digits = self.eval_arg_num_blank_zero(&args[1], ctx, depth)?;
                finite(round_bank(number, digits.trunc()))
            }
            "CEILING.MATH" | "FLOOR.MATH" | "CEILING.PRECISE" | "FLOOR.PRECISE" => {
                let significance = self.optional_num(args.get(1), 1.0, ctx, depth)?;
                let mode = self.optional_num(args.get(2), 0.0, ctx, depth)?;
                if number == 0.0 || significance == 0.0 {
                    return Ok(EvaluatedCellValue::Number(0.0));
                }
                finite(round_to_multiple(
                    name.starts_with("CEILING"),
                    number,
                    significance,
                    mode,
                ))
            }
            _ => unary(name, number),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundbank_handles_large_floats_without_overflow() {
        assert_eq!(round_bank(1e305, 2.0), 1e305);
        assert_eq!(round_bank(-1e305, 2.0), -1e305);
        assert_eq!(round_decimals(1e305, 8), 1e305);
    }
}
