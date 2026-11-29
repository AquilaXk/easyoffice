//! Complex trigonometric, hyperbolic, and logarithm evaluators per OASIS OpenFormula 1.3 §6.16
//! and NIST DLMF §4.21 / §4.35:
//! `IMSINH`, `IMCOSH`, `IMTAN`, `IMTANH`, `IMSEC`, `IMSECH`, `IMCSC`, `IMCSCH`, `IMCOT`,
//! `IMCOTH`, and `IMLOG`.
//!
//! Circular functions (`IMTAN`, `IMCOT`, `IMSEC`, `IMCSC`) apply scaled exponential decay for
//! large imaginary magnitudes (`|2b| > 36`) so `cosh(2b)`/`sinh(2b)` ratios avoid spurious
//! `Inf/Inf = NaN` overflows while remaining consistent with the principal domain.

use crate::functions_complex::format_complex_res;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type Fallible<T> = Result<T, FormulaError>;

/// Threshold beyond which `e^{-|2b|}` underflows `f64` relative to `e^{|2b|}` (`> ln(2^53)`).
const ASYMPTOTIC_HYP: f64 = 36.0;

#[inline]
fn eval_im_tan(a: f64, b: f64) -> (f64, f64) {
    if b == 0.0 {
        return (a.tan(), 0.0);
    }
    let ab2 = (2.0 * b).abs();
    if ab2 > ASYMPTOTIC_HYP {
        let decay = (-ab2).exp();
        let (s2a, c2a) = (2.0 * a).sin_cos();
        let re = 2.0 * decay * s2a;
        let im = b.signum() * (1.0 - 2.0 * decay * c2a);
        return (re, im);
    }
    let (s2a, c2a) = (2.0 * a).sin_cos();
    let den = c2a + (2.0 * b).cosh();
    (s2a / den, (2.0 * b).sinh() / den)
}

#[inline]
fn eval_im_cot(a: f64, b: f64) -> (f64, f64) {
    if b == 0.0 {
        return (1.0 / a.tan(), 0.0);
    }
    let ab2 = (2.0 * b).abs();
    if ab2 > ASYMPTOTIC_HYP {
        let decay = (-ab2).exp();
        let (s2a, c2a) = (2.0 * a).sin_cos();
        let re = 2.0 * decay * s2a;
        let im = -b.signum() * (1.0 + 2.0 * decay * c2a);
        return (re, im);
    }
    let (s2a, c2a) = (2.0 * a).sin_cos();
    let den = (2.0 * b).cosh() - c2a;
    (s2a / den, -(2.0 * b).sinh() / den)
}

#[inline]
fn eval_im_sec(a: f64, b: f64) -> (f64, f64) {
    if b == 0.0 {
        return (1.0 / a.cos(), 0.0);
    }
    let ab = b.abs();
    if ab > ASYMPTOTIC_HYP {
        let (sa, ca) = a.sin_cos();
        let scale = 2.0 * (-ab).exp();
        return (scale * ca, scale * sa * b.signum());
    }
    let den = (2.0 * b).cosh() + (2.0 * a).cos();
    (
        2.0 * a.cos() * b.cosh() / den,
        2.0 * a.sin() * b.sinh() / den,
    )
}

#[inline]
fn eval_im_csc(a: f64, b: f64) -> (f64, f64) {
    if b == 0.0 {
        return (1.0 / a.sin(), 0.0);
    }
    let ab = b.abs();
    if ab > ASYMPTOTIC_HYP {
        let (sa, ca) = a.sin_cos();
        let scale = 2.0 * (-ab).exp();
        return (scale * sa, -scale * ca * b.signum());
    }
    let den = (2.0 * b).cosh() - (2.0 * a).cos();
    (
        2.0 * a.sin() * b.cosh() / den,
        -2.0 * a.cos() * b.sinh() / den,
    )
}

/// Evaluates `(re, im)` for complex circular/hyperbolic function `name` at `a + b*i`.
/// Returns `Ok(None)` when `IMSECH`/`IMCSCH` underflows to exact real zero `0.0`.
fn evaluate(name: &str, a: f64, b: f64) -> Fallible<Option<(f64, f64)>> {
    let overflow = !a.sinh().is_finite() || !a.cosh().is_finite();
    let overflow_double = !(2.0 * a).sinh().is_finite() || !(2.0 * a).cosh().is_finite();
    let part = |re: f64, im: f64| Ok(Some((re, im)));
    match name {
        "IMSINH" | "IMCOSH" | "IMTANH" | "IMCOTH" if overflow => Err(FormulaError::Num),
        "IMSECH" if overflow_double => Ok(None),
        "IMCSCH" if overflow => Ok(None),
        "IMSINH" if b != 0.0 => part(a.sinh() * b.cos(), a.cosh() * b.sin()),
        "IMSINH" => part(a.sinh(), 0.0),
        "IMCOSH" if b != 0.0 => part(a.cosh() * b.cos(), a.sinh() * b.sin()),
        "IMCOSH" => part(a.cosh(), 0.0),
        "IMTAN" => {
            let (re, im) = eval_im_tan(a, b);
            part(re, im)
        }
        "IMTANH" if b != 0.0 => {
            let den = (2.0 * a).cosh() + (2.0 * b).cos();
            part((2.0 * a).sinh() / den, (2.0 * b).sin() / den)
        }
        "IMTANH" => part(a.tanh(), 0.0),
        "IMSEC" => {
            let (re, im) = eval_im_sec(a, b);
            part(re, im)
        }
        "IMSECH" if b != 0.0 => {
            let den = (2.0 * a).cosh() + (2.0 * b).cos();
            part(
                2.0 * a.cosh() * b.cos() / den,
                -2.0 * a.sinh() * b.sin() / den,
            )
        }
        "IMSECH" => part(1.0 / a.cosh(), 0.0),
        "IMCSC" => {
            let (re, im) = eval_im_csc(a, b);
            part(re, im)
        }
        "IMCSCH" if b != 0.0 => {
            let den = (2.0 * a).cosh() - (2.0 * b).cos();
            part(
                2.0 * a.sinh() * b.cos() / den,
                -2.0 * a.cosh() * b.sin() / den,
            )
        }
        "IMCSCH" => part(1.0 / a.sinh(), 0.0),
        "IMCOT" => {
            let (re, im) = eval_im_cot(a, b);
            part(re, im)
        }
        "IMCOTH" if b != 0.0 => {
            let den = (2.0 * a).cosh() - (2.0 * b).cos();
            part((2.0 * a).sinh() / den, -(2.0 * b).sin() / den)
        }
        "IMCOTH" => part(1.0 / a.tanh(), 0.0),
        _ => Err(FormulaError::Name),
    }
}

impl SheetEngine {
    pub(crate) fn eval_im_trig_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        if name == "IMLOG" {
            return self.eval_imlog(args, ctx, depth);
        }
        if args.len() != 1 {
            return Err(FormulaError::Value);
        }
        let (a, b, suffix) = self.eval_complex_arg(&args[0], ctx, depth)?;
        match evaluate(name, a, b)? {
            Some((re, im)) => format_complex_res(re, im, suffix),
            None => Ok(EvaluatedCellValue::Number(0.0)),
        }
    }

    /// `IMLOG(inumber, [base])`: complex logarithm in the given base (default 10).
    fn eval_imlog(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        if !(1..=2).contains(&args.len()) {
            return Err(FormulaError::Value);
        }
        let (a, b, suffix) = self.eval_complex_arg(&args[0], ctx, depth)?;
        let base = match args.get(1) {
            Some(arg) => self.eval_strict_num_arg(arg, ctx, depth)?,
            None => 10.0,
        };
        if (a == 0.0 && b == 0.0) || base <= 0.0 {
            return Err(FormulaError::Num);
        }
        let ln_base = base.ln();
        if ln_base == 0.0 {
            return Err(FormulaError::Num);
        }
        let ln_abs = a.hypot(b).ln();
        let argument = b.atan2(a);
        format_complex_res(ln_abs / ln_base, argument / ln_base, suffix)
    }
}
