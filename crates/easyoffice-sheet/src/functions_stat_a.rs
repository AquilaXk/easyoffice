//! Mixed-type descriptive statistics evaluators per OASIS OpenFormula 1.3 §6.18:
//! `MAXA`, `MINA`, `STDEVA`, `STDEVPA`, `VARA`, and `VARPA`.
//!
//! Inside range or matrix operands, text counts as `0.0`, booleans count as `1.0`/`0.0`, and blank
//! cells are omitted; direct scalar arguments evaluate blanks as `0.0` and reject non-numeric
//! text with `#VALUE!`. Standard deviations/variances accumulate via single-pass Welford updates.

use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError as E, SheetEngine};

type Fallible<T> = Result<T, E>;

impl SheetEngine {
    /// Streams all arguments according to OpenFormula mixed-type `-A` statistical coercion.
    fn visit_a_values(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
        mut f: impl FnMut(f64),
    ) -> Fallible<()> {
        if args.is_empty() {
            return Err(E::Value);
        }
        for arg in args {
            let is_ref_or_matrix = self.extract_streaming_range_ctx(arg, ctx, depth)?.is_some()
                || self.matrix_expr(arg, ctx, depth)?.is_some();
            if is_ref_or_matrix {
                self.visit_args_streaming(std::slice::from_ref(arg), ctx, depth, |v| {
                    match v {
                        V::Number(n) => f(n),
                        V::Boolean(b) => f(f64::from(u8::from(b))),
                        V::Text(_) => f(0.0),
                        V::Empty | V::Error(_) => {}
                    }
                    Ok(())
                })?;
                continue;
            }
            match self.eval_expr_ctx(arg, ctx, depth) {
                V::Error(e) => return Err(e),
                V::Boolean(b) => f(f64::from(u8::from(b))),
                V::Empty => f(0.0),
                other => f(other.as_number().ok_or(E::Value)?),
            }
        }
        Ok(())
    }

    pub(crate) fn eval_stat_a_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<V> {
        if matches!(name, "MAXA" | "MINA") {
            let is_max = name == "MAXA";
            let mut best: Option<f64> = None;
            self.visit_a_values(args, ctx, depth, |x| {
                best = Some(match best {
                    Some(b) if is_max => b.max(x),
                    Some(b) => b.min(x),
                    None => x,
                });
            })?;
            return Ok(V::Number(best.unwrap_or(0.0)));
        }
        let (mut count, mut mean, mut m2) = (0usize, 0.0f64, 0.0f64);
        self.visit_a_values(args, ctx, depth, |x| {
            count += 1;
            let delta = x - mean;
            mean += delta / count as f64;
            m2 += delta * (x - mean);
        })?;
        let sample = matches!(name, "STDEVA" | "VARA");
        let divisor = count as f64 - f64::from(u8::from(sample));
        if divisor <= 0.0 {
            return Err(E::DivByZero);
        }
        let variance = m2 / divisor;
        Ok(V::Number(if name.starts_with("STDEV") {
            variance.sqrt()
        } else {
            variance
        }))
    }
}
