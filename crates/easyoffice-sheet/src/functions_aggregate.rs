//! `AGGREGATE` (ECMA-376 §18.17.7.4): 19 statistical/math aggregators across 8 skip bitmasks.
//!
//! Uses bit flags (`option & 1` hidden rows, `option & 2` errors, `option & 4 == 0` nested
//! `SUBTOTAL`/`AGGREGATE`), single-pass online Welford accumulation for codes `1..=11`, linear
//! selection (`select_nth_unstable_by`) for order statistics `12` and `14..=19`, and an `O(n)`
//! frequency table for `MODE.SNGL` (`13`).

use crate::hidden_rows::RowStatus;
use crate::range_refs::StreamingRangeSpec;
use crate::{
    EvalContext, EvaluatedCellValue as V, Expr, FormulaError as E, PackedCellCoordinate,
    SheetEngine,
};
use std::collections::HashMap;

type Fallible<T> = Result<T, E>;

const MAX_FN_CODE: i64 = 19;
const MAX_OPTION_MASK: i64 = 7;

#[derive(Clone, Copy)]
struct SkipMask {
    nested: bool,
    hidden: bool,
    errors: bool,
}

impl SkipMask {
    #[inline]
    fn from_option(opt: i64) -> Option<Self> {
        if !(0..=MAX_OPTION_MASK).contains(&opt) {
            return None;
        }
        Some(Self {
            hidden: (opt & 1) != 0,
            errors: (opt & 2) != 0,
            nested: (opt & 4) == 0,
        })
    }
}

/// Online single-pass accumulator for codes `1..=11` (zero vector allocation).
struct OnlineFold {
    code: i64,
    num_count: usize,
    non_empty_count: usize,
    mean: f64,
    m2: f64,
    sum: f64,
    product: f64,
    min: f64,
    max: f64,
}

impl OnlineFold {
    fn new(code: i64) -> Self {
        Self {
            code,
            num_count: 0,
            non_empty_count: 0,
            mean: 0.0,
            m2: 0.0,
            sum: 0.0,
            product: 1.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }

    fn push_value(&mut self, val: &V, from_range: bool, skip_errors: bool) -> Fallible<()> {
        match val {
            V::Error(e) => {
                if !skip_errors {
                    return Err(*e);
                }
            }
            V::Empty => {}
            V::Number(n) => {
                if !n.is_finite() {
                    return Err(E::Num);
                }
                self.non_empty_count += 1;
                self.record_num(*n);
            }
            V::Boolean(b) => {
                self.non_empty_count += 1;
                if !from_range && self.code != 3 {
                    self.record_num(f64::from(u8::from(*b)));
                }
            }
            V::Text(s) => {
                self.non_empty_count += 1;
                if !from_range && self.code != 3 {
                    let parsed = crate::coercion::coerce_to_number(&V::Text(s.clone()))?;
                    self.record_num(parsed);
                }
            }
        }
        Ok(())
    }

    #[inline]
    fn record_num(&mut self, x: f64) {
        self.num_count += 1;
        self.sum += x;
        self.product *= x;
        self.min = self.min.min(x);
        self.max = self.max.max(x);
        let d1 = x - self.mean;
        self.mean += d1 / (self.num_count as f64);
        let d2 = x - self.mean;
        self.m2 += d1 * d2;
    }

    fn finish(self) -> Fallible<f64> {
        match self.code {
            1 => (self.num_count > 0)
                .then_some(self.mean)
                .ok_or(E::DivByZero),
            2 => Ok(self.num_count as f64),
            3 => Ok(self.non_empty_count as f64),
            4 => Ok(if self.num_count == 0 { 0.0 } else { self.max }),
            5 => Ok(if self.num_count == 0 { 0.0 } else { self.min }),
            6 => Ok(if self.num_count == 0 {
                0.0
            } else {
                self.product
            }),
            7 => {
                if self.num_count < 2 {
                    Err(E::DivByZero)
                } else {
                    Ok((self.m2 / ((self.num_count - 1) as f64)).sqrt())
                }
            }
            8 => {
                if self.num_count == 0 {
                    Err(E::DivByZero)
                } else {
                    Ok((self.m2 / (self.num_count as f64)).sqrt())
                }
            }
            9 => Ok(self.sum),
            10 => {
                if self.num_count < 2 {
                    Err(E::DivByZero)
                } else {
                    Ok(self.m2 / ((self.num_count - 1) as f64))
                }
            }
            11 => {
                if self.num_count == 0 {
                    Err(E::DivByZero)
                } else {
                    Ok(self.m2 / (self.num_count as f64))
                }
            }
            _ => Err(E::Value),
        }
    }
}

/// Linear-time kth smallest selection (`O(n)`) via partial quickselect.
#[inline]
fn nth_smallest(nums: &mut [f64], k: usize) -> f64 {
    let (_, val, _) = nums.select_nth_unstable_by(k, f64::total_cmp);
    *val
}

/// Computes quantile linearly between order statistics at continuous rank `pos` in `[0, len - 1]`.
fn interp_rank(nums: &mut [f64], pos: f64) -> f64 {
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(nums.len() - 1);
    let frac = pos - (lo as f64);
    let a = nth_smallest(nums, lo);
    if lo == hi || frac == 0.0 {
        return a;
    }
    let b = nth_smallest(&mut nums[lo + 1..], 0);
    a + frac * (b - a)
}

fn eval_order_statistic(code: i64, nums: &mut [f64], k: Option<f64>) -> Fallible<f64> {
    let n = nums.len();
    if n == 0 {
        return Err(E::Num);
    }
    match code {
        12 => {
            let mid = n / 2;
            let hi = nth_smallest(nums, mid);
            if n % 2 == 1 {
                Ok(hi)
            } else {
                let lo = nums[..mid]
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max);
                Ok(0.5 * (lo + hi))
            }
        }
        13 => {
            let mut counts: HashMap<u64, (usize, usize, f64)> = HashMap::with_capacity(n);
            for (idx, &v) in nums.iter().enumerate() {
                let key = if v == 0.0 {
                    0.0f64.to_bits()
                } else {
                    v.to_bits()
                };
                counts
                    .entry(key)
                    .and_modify(|e| e.0 += 1)
                    .or_insert((1, idx, v));
            }
            let best = counts
                .into_values()
                .filter(|(c, _, _)| *c >= 2)
                .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
            best.map(|(_, _, v)| v).ok_or(E::Na)
        }
        14 | 15 => {
            let rank = k.ok_or(E::Value)?.trunc() as isize;
            if rank < 1 || (rank as usize) > n {
                return Err(E::Num);
            }
            let idx = if code == 14 {
                n - (rank as usize)
            } else {
                (rank as usize) - 1
            };
            Ok(nth_smallest(nums, idx))
        }
        16 | 17 => {
            let p = if code == 16 {
                k.ok_or(E::Value)?
            } else {
                let q = k.ok_or(E::Value)?.trunc();
                if !(0.0..=4.0).contains(&q) {
                    return Err(E::Num);
                }
                q * 0.25
            };
            if !(0.0..=1.0).contains(&p) {
                return Err(E::Num);
            }
            Ok(interp_rank(nums, p * ((n - 1) as f64)))
        }
        18 | 19 => {
            let p = if code == 18 {
                k.ok_or(E::Value)?
            } else {
                let q = k.ok_or(E::Value)?.trunc();
                if !(1.0..=3.0).contains(&q) {
                    return Err(E::Num);
                }
                q * 0.25
            };
            let pos = p * ((n + 1) as f64) - 1.0;
            if p <= 0.0 || p >= 1.0 || pos < 0.0 || pos > ((n - 1) as f64) {
                return Err(E::Num);
            }
            Ok(interp_rank(nums, pos))
        }
        _ => Err(E::Value),
    }
}

impl SheetEngine {
    fn visit_aggregate_spec(
        &self,
        spec: &StreamingRangeSpec<'_>,
        skip: SkipMask,
        ctx: &mut EvalContext<'_>,
        depth: usize,
        on_val: &mut impl FnMut(&V, bool) -> Fallible<()>,
    ) -> Fallible<()> {
        let (ref sheet_opt, min_r, min_c, rows, cols, transposed) = *spec;
        let sheet_name = sheet_opt.as_deref();
        let target_sheet = match sheet_name {
            None => Some(self),
            Some(s) if crate::array::virtual_sheet_index(s).is_some() => None,
            Some(s) if crate::WorkbookEngine::is_same_sheet_identity(s, &self.name) => Some(self),
            Some(s) => ctx.workbook.and_then(|wb| wb.sheet(s)),
        };
        let hidden = if skip.hidden {
            target_sheet.and_then(|s| s.hidden_rows.clone())
        } else {
            None
        };

        let mut step = 0usize;
        for r_off in 0..rows {
            for c_off in 0..cols {
                let (pr, pc) = if transposed {
                    (min_r + c_off as u32, min_c + r_off as u32)
                } else {
                    (min_r + r_off as u32, min_c + c_off as u32)
                };
                if let Some(ref hr) = hidden {
                    if hr.status(pr) != RowStatus::Normal {
                        continue;
                    }
                }
                let coord = PackedCellCoordinate::new(pr, pc).map_err(|_| E::Ref)?;
                if skip.nested && self.is_nested_subtotal_cell(sheet_name, coord, ctx) {
                    continue;
                }
                let val = self.eval_streaming_cell_allow_error(spec, r_off, c_off, ctx, depth)?;
                on_val(&val, true)?;
                step += 1;
                if (step & 1023) == 0 {
                    ctx.charge_steps(1)?;
                    ctx.poll_deadline();
                    if ctx.expired() {
                        return Err(E::Value);
                    }
                }
            }
        }
        Ok(())
    }

    fn walk_aggregate_arg(
        &self,
        arg: &Expr,
        skip: SkipMask,
        ctx: &mut EvalContext<'_>,
        depth: usize,
        on_val: &mut impl FnMut(&V, bool) -> Fallible<()>,
    ) -> Fallible<()> {
        if let Some(spec) = self.extract_streaming_range_ctx(arg, ctx, depth)? {
            return self.visit_aggregate_spec(&spec, skip, ctx, depth, on_val);
        }
        if crate::array_class::needs_array(arg) {
            let cells = self.eval_range_vec(arg, ctx, depth)?;
            for cell in &cells {
                on_val(cell, true)?;
            }
            return Ok(());
        }
        if matches!(arg.peeled(), Expr::Missing) {
            return on_val(&V::Number(0.0), false);
        }
        let val = match self.eval_arg_val(arg, ctx, depth) {
            Ok(v) => v,
            Err(e) => V::Error(e),
        };
        on_val(&val, false)
    }

    /// Evaluates `AGGREGATE(function_num, options, ref1, ...)` or `(..., array, k)`.
    pub(crate) fn eval_aggregate(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<V> {
        if args.len() < 3 {
            return Err(E::Value);
        }
        let code = self.eval_arg_num_blank_zero(&args[0], ctx, depth)?.floor() as i64;
        let opt = self.eval_arg_num_blank_zero(&args[1], ctx, depth)?.floor() as i64;
        let skip = SkipMask::from_option(opt).ok_or(E::Value)?;
        if !(1..=MAX_FN_CODE).contains(&code) {
            return Err(E::Value);
        }

        if code >= 14 {
            if args.len() != 4 {
                return Err(E::Value);
            }
            let k = self.eval_arg_num_blank_zero(&args[3], ctx, depth)?;
            let mut nums = Vec::new();
            self.walk_aggregate_arg(&args[2], skip, ctx, depth, &mut |v, _| match v {
                V::Error(e) => {
                    if skip.errors {
                        Ok(())
                    } else {
                        Err(*e)
                    }
                }
                V::Number(n) => {
                    if !n.is_finite() {
                        return Err(E::Num);
                    }
                    nums.push(*n);
                    Ok(())
                }
                _ => Ok(()),
            })?;
            return Ok(V::Number(eval_order_statistic(code, &mut nums, Some(k))?));
        }

        if code <= 11 {
            let mut fold = OnlineFold::new(code);
            for arg in &args[2..] {
                self.walk_aggregate_arg(arg, skip, ctx, depth, &mut |v, from_range| {
                    fold.push_value(v, from_range, skip.errors)
                })?;
            }
            return Ok(V::Number(fold.finish()?));
        }

        let mut nums = Vec::new();
        for arg in &args[2..] {
            self.walk_aggregate_arg(arg, skip, ctx, depth, &mut |v, from_range| match v {
                V::Error(e) => {
                    if skip.errors {
                        Ok(())
                    } else {
                        Err(*e)
                    }
                }
                V::Number(n) => {
                    if !n.is_finite() {
                        return Err(E::Num);
                    }
                    nums.push(*n);
                    Ok(())
                }
                V::Boolean(b) if !from_range => {
                    nums.push(f64::from(u8::from(*b)));
                    Ok(())
                }
                V::Text(s) if !from_range => {
                    nums.push(crate::coercion::coerce_to_number(&V::Text(s.clone()))?);
                    Ok(())
                }
                _ => Ok(()),
            })?;
        }
        Ok(V::Number(eval_order_statistic(code, &mut nums, None)?))
    }
}
