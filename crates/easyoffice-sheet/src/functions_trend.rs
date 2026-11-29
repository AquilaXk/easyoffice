//! Multi-cell statistical regression, frequency binning, mode extraction, and discrete
//! probability functions per OASIS OpenFormula 1.3 §6.18:
//! `LINEST`, `LOGEST`, `TREND`, `GROWTH`, `FREQUENCY`, `MODE.MULT`, and `PROB`.
//!
//! Array-valued matrix errors (`#N/A`, `#NUM!`) are carried inside quiet IEEE NaN bit patterns via
//! [`error_cell`] and decoded back into [`EvaluatedCellValue`] by [`cell_value`].

use crate::functions_matrix::{Matrix, MAX_MATRIX_CELLS};
use crate::functions_regression::{
    estimate_multiple, estimate_simple, fit, serial_numbers, slope_intercept, to_matrix,
};
use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError as E, SheetEngine};
use std::collections::HashMap;

type Fallible<T> = Result<T, E>;

const QNAN_TAG_BASE: u64 = 0x7ff8_0000_0000_0000;
const QNAN_PAYLOAD_MASK: u64 = 0x0000_ffff_ffff_ffff;

/// Encodes `#N/A` into a quiet NaN payload for sparse statistical matrices (`LINEST` statistics).
#[inline]
pub(crate) fn na_cell() -> f64 {
    error_cell(E::Na)
}

/// Encodes `error` into a quiet NaN bit payload.
#[inline]
pub(crate) fn error_cell(error: E) -> f64 {
    let code: u64 = match error {
        E::Num => 1,
        E::Value => 2,
        E::DivByZero => 3,
        _ => 0,
    };
    f64::from_bits(QNAN_TAG_BASE | code)
}

/// Converts a stored matrix float back into a spreadsheet cell value.
#[inline]
pub(crate) fn cell_value(x: f64) -> V {
    if x.is_nan() {
        let payload = x.to_bits() & QNAN_PAYLOAD_MASK;
        let err = match payload {
            1 => E::Num,
            2 => E::Value,
            3 => E::DivByZero,
            _ => E::Na,
        };
        V::Error(err)
    } else {
        V::Number(if x == 0.0 { 0.0 } else { x })
    }
}

/// Returns `true` for functions evaluated via the matrix path before falling back to scalar.
#[inline]
pub(crate) fn is_trend_array_fn(name: &str) -> bool {
    matches!(
        name,
        "LINEST" | "LOGEST" | "TREND" | "GROWTH" | "FREQUENCY" | "MODE.MULT"
    )
}

/// Reads a bounded range or array expression into row-major numeric grid, propagating errors
/// and rejecting non-numeric cells with `#VALUE!`.
fn read_numeric_grid(
    engine: &SheetEngine,
    expr: &Expr,
    ctx: &mut EvalContext<'_>,
    depth: usize,
) -> Fallible<Vec<Vec<f64>>> {
    let grid = engine
        .eval_val(expr, &crate::array::Env::default(), ctx, depth)?
        .into_grid()?;
    if grid.rows == 0 || grid.cols == 0 || grid.data.len() > MAX_MATRIX_CELLS {
        return Err(E::Value);
    }
    let mut rows = Vec::with_capacity(grid.rows);
    for r in 0..grid.rows {
        let mut row = Vec::with_capacity(grid.cols);
        for c in 0..grid.cols {
            match grid.get(r, c) {
                V::Error(e) => return Err(*e),
                V::Number(n) => {
                    if !n.is_finite() {
                        return Err(E::Num);
                    }
                    row.push(*n);
                }
                _ => return Err(E::Value),
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

type TrendInputs = (Vec<Vec<f64>>, Vec<Vec<f64>>, Vec<Vec<f64>>);

/// Validates and aligns `(known_y, known_x, new_x)` shapes for `LINEST`/`LOGEST`/`TREND`/`GROWTH`.
fn prepare_regression_inputs(
    y: Vec<Vec<f64>>,
    x_opt: Option<Vec<Vec<f64>>>,
    new_x_opt: Option<Vec<Vec<f64>>>,
) -> Fallible<TrendInputs> {
    let (yr, yc) = (y.len(), y[0].len());
    let y_is_vec = yr == 1 || yc == 1;
    let x = match x_opt {
        Some(grid) => grid,
        None => {
            return Ok((
                y.clone(),
                serial_numbers(yr, yc),
                new_x_opt.unwrap_or_else(|| serial_numbers(yr, yc)),
            ))
        }
    };
    let (xr, xc) = (x.len(), x[0].len());
    if !y_is_vec {
        return Err(E::Value);
    }
    if yr > 1 && yc == 1 && xr != yr {
        return Err(E::Ref);
    }
    if yr == 1 && yc > 1 && xc != yc {
        return Err(E::Ref);
    }
    let new_x = match new_x_opt {
        None => x.clone(),
        Some(nx) => {
            if yr > 1 && yc == 1 && nx[0].len() != xc {
                return Err(E::Ref);
            }
            if yr == 1 && yc > 1 && nx.len() != xr {
                return Err(E::Ref);
            }
            nx
        }
    };
    Ok((y, x, new_x))
}

impl SheetEngine {
    fn optional_bool_flag(
        &self,
        args: &[Expr],
        idx: usize,
        default: bool,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<bool> {
        match args.get(idx) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                self.eval_arg_val(e, ctx, depth)?.as_bool().ok_or(E::Value)
            }
            _ => Ok(default),
        }
    }

    pub(crate) fn eval_trend_matrix(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<Matrix> {
        match name {
            "LINEST" | "LOGEST" => {
                if args.is_empty() || args.len() > 4 {
                    return Err(E::Value);
                }
                let y = read_numeric_grid(self, &args[0], ctx, depth)?;
                let x = match args.get(1) {
                    Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                        Some(read_numeric_grid(self, e, ctx, depth)?)
                    }
                    _ => None,
                };
                let constb = self.optional_bool_flag(args, 2, true, ctx, depth)?;
                let stats = self.optional_bool_flag(args, 3, false, ctx, depth)?;
                let (ys, xs, _) = prepare_regression_inputs(y, x, None)?;
                let simple =
                    (ys[0].len() == 1 && xs[0].len() == 1) || (ys.len() == 1 && xs.len() == 1);
                if simple {
                    estimate_simple(&ys, &xs, constb, stats, name == "LOGEST")
                } else {
                    estimate_multiple(&ys, &xs, constb, stats, name == "LOGEST")
                }
            }
            "TREND" | "GROWTH" => {
                if args.is_empty() || args.len() > 4 {
                    return Err(E::Value);
                }
                let y = read_numeric_grid(self, &args[0], ctx, depth)?;
                let x = match args.get(1) {
                    Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                        Some(read_numeric_grid(self, e, ctx, depth)?)
                    }
                    _ => None,
                };
                let new_x = match args.get(2) {
                    Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                        Some(read_numeric_grid(self, e, ctx, depth)?)
                    }
                    _ => None,
                };
                let constb = self.optional_bool_flag(args, 3, true, ctx, depth)?;
                let exp = name == "GROWTH";
                let (ys, xs, nxs) = prepare_regression_inputs(y, x, new_x)?;
                let (yr, yc) = (ys.len(), ys[0].len());
                let simple = (yc == 1 && xs[0].len() == 1) || (yr == 1 && xs.len() == 1);
                if simple {
                    let x_flat: Vec<f64> = xs.into_iter().flatten().collect();
                    let y_flat: Vec<f64> = ys.into_iter().flatten().collect();
                    let (m, b, _) = slope_intercept(&x_flat, &y_flat, constb, exp)?;
                    let preds: Vec<Vec<f64>> = nxs
                        .into_iter()
                        .map(|row| {
                            row.into_iter()
                                .map(|xv| if exp { b * m.powf(xv) } else { m * xv + b })
                                .collect()
                        })
                        .collect();
                    Ok(to_matrix(&preds))
                } else {
                    let fitted = fit(&ys, &xs, &nxs, constb, exp, false)?;
                    let cl = fitted.coefficients.len();
                    let b = fitted.coefficients[cl - 1];
                    let col: Vec<f64> = fitted
                        .new_x
                        .iter()
                        .map(|row| {
                            let pairs = (0..cl - 1)
                                .rev()
                                .map(|j| (fitted.coefficients[cl - 2 - j], row[j]));
                            if exp {
                                pairs.fold(b, |acc, (m, x)| acc * m.powf(x))
                            } else {
                                pairs.fold(b, |acc, (m, x)| acc + m * x)
                            }
                        })
                        .collect();
                    let m = Matrix {
                        rows: if yr == 1 && yc > 1 { 1 } else { nxs.len() },
                        cols: if yr == 1 && yc > 1 { nxs.len() } else { 1 },
                        data: col,
                    };
                    Ok(m)
                }
            }
            "FREQUENCY" => self.eval_frequency(args, ctx, depth),
            "MODE.MULT" => self.eval_mode_mult(args, ctx, depth),
            _ => Err(E::Name),
        }
    }

    fn eval_frequency(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<Matrix> {
        if args.len() != 2 {
            return Err(E::Value);
        }
        let mut bins = Vec::new();
        self.visit_args_streaming(std::slice::from_ref(&args[1]), ctx, depth, |v| match v {
            V::Error(e) => Err(e),
            V::Number(n) => {
                if !n.is_finite() {
                    return Err(E::Num);
                }
                bins.push(n);
                Ok(())
            }
            _ => Ok(()),
        })?;
        if bins.len() > MAX_MATRIX_CELLS {
            return Err(E::Value);
        }
        let m = bins.len();
        let mut order: Vec<usize> = (0..m).collect();
        order.sort_by(|&a, &b| bins[a].total_cmp(&bins[b]));
        let sorted_bins: Vec<f64> = order.iter().map(|&i| bins[i]).collect();

        let mut counts = vec![0usize; m + 1];
        self.visit_args_streaming(std::slice::from_ref(&args[0]), ctx, depth, |v| match v {
            V::Error(e) => Err(e),
            V::Number(n) => {
                if !n.is_finite() {
                    return Err(E::Num);
                }
                let slot = sorted_bins.partition_point(|&b| b < n);
                if slot < m {
                    counts[order[slot]] += 1;
                } else {
                    counts[m] += 1;
                }
                Ok(())
            }
            _ => Ok(()),
        })?;

        Ok(Matrix {
            rows: m + 1,
            cols: 1,
            data: counts.into_iter().map(|c| c as f64).collect(),
        })
    }

    fn eval_mode_mult(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<Matrix> {
        if args.is_empty() {
            return Err(E::Value);
        }
        let mut freq: HashMap<u64, (usize, usize, f64)> = HashMap::new();
        let mut seq = 0usize;
        for arg in args {
            let is_range = self.extract_streaming_range_ctx(arg, ctx, depth)?.is_some()
                || crate::array_class::needs_array(arg);
            if is_range {
                self.visit_args_streaming(std::slice::from_ref(arg), ctx, depth, |v| match v {
                    V::Error(e) => Err(e),
                    V::Number(n) => {
                        if !n.is_finite() {
                            return Err(E::Num);
                        }
                        let key = if n == 0.0 {
                            0.0f64.to_bits()
                        } else {
                            n.to_bits()
                        };
                        freq.entry(key)
                            .and_modify(|e| e.0 += 1)
                            .or_insert((1, seq, n));
                        seq += 1;
                        Ok(())
                    }
                    _ => Ok(()),
                })?;
            } else {
                match self.eval_arg_val(arg, ctx, depth)? {
                    V::Error(e) => return Err(e),
                    V::Empty => {}
                    V::Number(n) => {
                        if !n.is_finite() {
                            return Err(E::Num);
                        }
                        let key = if n == 0.0 {
                            0.0f64.to_bits()
                        } else {
                            n.to_bits()
                        };
                        freq.entry(key)
                            .and_modify(|e| e.0 += 1)
                            .or_insert((1, seq, n));
                        seq += 1;
                    }
                    other => {
                        let n = crate::coercion::coerce_to_number(&other)?;
                        let key = if n == 0.0 {
                            0.0f64.to_bits()
                        } else {
                            n.to_bits()
                        };
                        freq.entry(key)
                            .and_modify(|e| e.0 += 1)
                            .or_insert((1, seq, n));
                        seq += 1;
                    }
                }
            }
        }
        let max_cnt = freq.values().map(|e| e.0).max().unwrap_or(0);
        if max_cnt < 2 {
            return Err(E::Na);
        }
        let mut winners: Vec<(usize, f64)> = freq
            .into_values()
            .filter(|(c, _, _)| *c == max_cnt)
            .map(|(_, first_idx, val)| (first_idx, val))
            .collect();
        winners.sort_unstable_by_key(|&(idx, _)| idx);
        Ok(Matrix {
            rows: winners.len(),
            cols: 1,
            data: winners.into_iter().map(|(_, v)| v).collect(),
        })
    }

    /// `PROB(x_range, prob_range, lower_limit, [upper_limit])`.
    pub(crate) fn eval_prob(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<V> {
        if !(3..=4).contains(&args.len()) {
            return Err(E::Value);
        }
        let lo = self.eval_arg_num(&args[2], ctx, depth)?;
        let hi = match args.get(3) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => self.eval_arg_num(e, ctx, depth)?,
            _ => lo,
        };
        let xs = read_numeric_grid(self, &args[0], ctx, depth)?;
        let ps = read_numeric_grid(self, &args[1], ctx, depth)?;
        let x_flat: Vec<f64> = xs.into_iter().flatten().collect();
        let p_flat: Vec<f64> = ps.into_iter().flatten().collect();
        if x_flat.len() != p_flat.len() {
            return Err(E::Na);
        }
        let mut p_sum = 0.0;
        let mut hit = 0.0;
        for (&x, &p) in x_flat.iter().zip(p_flat.iter()) {
            if !(0.0..=1.0).contains(&p) {
                return Err(E::Num);
            }
            p_sum += p;
            if x >= lo && x <= hi {
                hit += p;
            }
        }
        if (p_sum - 1.0).abs() > 1e-9 {
            return Err(E::Num);
        }
        Ok(V::Number(hit))
    }
}
