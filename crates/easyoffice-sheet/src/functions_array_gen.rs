//! Array-generating and lazy array-aware branching evaluators: `SEQUENCE`, `RANDARRAY`,
//! `IF`, `IFERROR`, `IFNA`, `IFS`, `SWITCH`, `CHOOSE`, and `XLOOKUP` (2-D / array returns).
//!
//! `IF`/`IFS`/`SWITCH`/`CHOOSE` evaluate scalar selectors once and only enter the active branch,
//! preserving reference shapes and hyperlink IDs while avoiding exponential tree blow-up.

use crate::array::{Env, Grid, Val};
use crate::array_eval::{broadcast_at, broadcast_dims, single, ValResult};
use crate::lookup_helpers::XlookupModes;
use crate::{
    EvalContext, EvaluatedCellValue as V, Expr, FormulaError, PackedCellCoordinate, SheetEngine,
};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::Arc;

/// Lightweight SplitMix64 generator seeded per evaluation call from OS/process random state.
struct SplitMix64(u64);

impl SplitMix64 {
    fn from_entropy() -> Self {
        let seed = RandomState::new().hash_one(0x9E37_79B9_7F4A_7C15_u64);
        Self(seed | 1)
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform IEEE `f64` in `[0.0, 1.0)` using the top 53 mantissa bits.
    #[inline]
    fn next_unit_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    /// Uniform inclusive integer in `[lo, hi]` when `lo <= hi`.
    #[inline]
    fn next_i64_inclusive(&mut self, lo: i64, hi: i64) -> f64 {
        let span = (hi as i128 - lo as i128 + 1) as u128;
        let sample = ((self.next_u64() as u128).wrapping_mul(span)) >> 64;
        (lo as i128 + sample as i128) as f64
    }
}

#[inline]
fn scalar_truthy(v: &V) -> Result<bool, FormulaError> {
    match v {
        V::Error(e) => Err(*e),
        V::Boolean(b) => Ok(*b),
        V::Number(n) => Ok(*n != 0.0),
        V::Empty => Ok(false),
        V::Text(s) => {
            if s.eq_ignore_ascii_case("TRUE") {
                Ok(true)
            } else if s.eq_ignore_ascii_case("FALSE") {
                Ok(false)
            } else {
                Err(FormulaError::Value)
            }
        }
    }
}

impl SheetEngine {
    fn extent_arg(
        &self,
        args: &[Expr],
        i: usize,
        limit: u32,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<usize, FormulaError> {
        let n = self.arg_number(args, i, 1.0, env, ctx, depth)?.floor();
        if n < 0.0 {
            return Err(FormulaError::Value);
        }
        if n == 0.0 {
            return Err(FormulaError::Calc);
        }
        if n > f64::from(limit) {
            return Err(FormulaError::Spill);
        }
        Ok(n as usize)
    }

    /// `SEQUENCE(rows, [columns=1], [start=1], [step=1])`.
    pub(crate) fn fn_sequence(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() || args.len() > 4 {
            return Err(FormulaError::Value);
        }
        let rows = self.extent_arg(args, 0, PackedCellCoordinate::MAX_ROWS, env, ctx, depth)?;
        let cols = self.extent_arg(args, 1, PackedCellCoordinate::MAX_COLS, env, ctx, depth)?;
        let start = self.arg_number(args, 2, 1.0, env, ctx, depth)?;
        let step = self.arg_number(args, 3, 1.0, env, ctx, depth)?;
        crate::array::check_cells(rows, cols)?;
        let total = rows.checked_mul(cols).ok_or(FormulaError::Spill)?;
        let mut data = Vec::with_capacity(total);
        for idx in 0..total {
            data.push(V::Number(start + (idx as f64) * step));
            if (idx & 4095) == 4095 {
                ctx.charge_steps(1)?;
                ctx.poll_deadline();
                if ctx.expired() {
                    return Err(FormulaError::Value);
                }
            }
        }
        Ok(Val::grid(Grid::from_rows_checked(ctx, rows, cols, data)?))
    }

    /// `RANDARRAY([rows=1], [columns=1], [min=0], [max=1], [whole_number=FALSE])`.
    pub(crate) fn fn_randarray(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() > 5 {
            return Err(FormulaError::Value);
        }
        let rows = self.extent_arg(args, 0, PackedCellCoordinate::MAX_ROWS, env, ctx, depth)?;
        let cols = self.extent_arg(args, 1, PackedCellCoordinate::MAX_COLS, env, ctx, depth)?;
        let min = self.arg_number(args, 2, 0.0, env, ctx, depth)?;
        let max = self.arg_number(args, 3, 1.0, env, ctx, depth)?;
        if !min.is_finite() || !max.is_finite() || min > max {
            return Err(FormulaError::Value);
        }
        let whole = self.arg_bool(args, 4, env, ctx, depth)?;
        if whole && (min.fract() != 0.0 || max.fract() != 0.0) {
            return Err(FormulaError::Value);
        }
        crate::array::check_cells(rows, cols)?;
        let total = rows.checked_mul(cols).ok_or(FormulaError::Spill)?;
        let mut rng = SplitMix64::from_entropy();
        let mut data = Vec::with_capacity(total);
        if whole {
            if min < (i64::MIN as f64) || max > (i64::MAX as f64) {
                return Err(FormulaError::Num);
            }
            let (lo, hi) = (min as i64, max as i64);
            for idx in 0..total {
                data.push(V::Number(rng.next_i64_inclusive(lo, hi)));
                if (idx & 4095) == 4095 {
                    ctx.charge_steps(1)?;
                    ctx.poll_deadline();
                    if ctx.expired() {
                        return Err(FormulaError::Value);
                    }
                }
            }
        } else {
            let span = max - min;
            for idx in 0..total {
                data.push(V::Number(min + rng.next_unit_f64() * span));
                if (idx & 4095) == 4095 {
                    ctx.charge_steps(1)?;
                    ctx.poll_deadline();
                    if ctx.expired() {
                        return Err(FormulaError::Value);
                    }
                }
            }
        }
        Ok(Val::grid(Grid::from_rows_checked(ctx, rows, cols, data)?))
    }

    /// Lazy-branch `IF(condition, then_expr, [else_expr])`.
    pub(crate) fn fn_if_array(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if !(2..=3).contains(&args.len()) {
            return Err(FormulaError::Value);
        }
        let cond_val = self.eval_val(&args[0], env, ctx, depth + 1)?;
        let cond_grid = cond_val.into_grid()?;
        if cond_grid.is_scalar() {
            let take_then = match scalar_truthy(&cond_grid.top_left()) {
                Ok(b) => b,
                Err(e) => return Ok(Val::error(e)),
            };
            let branch = if take_then { args.get(1) } else { args.get(2) };
            return match branch {
                Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                    self.eval_val(e, env, ctx, depth + 1)
                }
                _ => Ok(Val::scalar(V::Boolean(false))),
            };
        }
        let then_grid = match args.get(1) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                self.eval_val(e, env, ctx, depth + 1)?.into_grid()?
            }
            _ => Arc::new(Grid::scalar(V::Number(0.0))),
        };
        let else_grid = match args.get(2) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                self.eval_val(e, env, ctx, depth + 1)?.into_grid()?
            }
            _ => Arc::new(Grid::scalar(V::Boolean(false))),
        };
        let (rows, cols) = broadcast_dims(&[&cond_grid, &then_grid, &else_grid]);
        let pick_link = |g: &Grid, r: usize, c: usize| -> u32 {
            let rr = if g.rows == 1 { 0 } else { r };
            let cc = if g.cols == 1 { 0 } else { c };
            if rr < g.rows && cc < g.cols {
                g.link_id(rr, cc)
            } else {
                0
            }
        };
        Ok(Val::grid(Grid::build_with_links_checked(
            ctx,
            rows,
            cols,
            |r, c| match scalar_truthy(&broadcast_at(&cond_grid, r, c)) {
                Err(e) => (V::Error(e), 0),
                Ok(true) => (broadcast_at(&then_grid, r, c), pick_link(&then_grid, r, c)),
                Ok(false) => (broadcast_at(&else_grid, r, c), pick_link(&else_grid, r, c)),
            },
        )?))
    }

    /// `IFERROR(value, value_if_error)` and `IFNA(value, value_if_na)`.
    pub(crate) fn fn_iferror_array(
        &self,
        na_only: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() != 2 {
            return Err(FormulaError::Value);
        }
        let val_grid = match self.eval_val(&args[0], env, ctx, depth + 1) {
            Ok(v) => v.into_grid()?,
            Err(e) => Arc::new(Grid::error(e)),
        };
        if val_grid.is_scalar() {
            let top = val_grid.top_left();
            let replace = match top {
                V::Error(FormulaError::Na) => true,
                V::Error(_) => !na_only,
                _ => false,
            };
            if replace {
                return self.eval_val(&args[1], env, ctx, depth + 1);
            }
            return Ok(Val::grid(Arc::unwrap_or_clone(val_grid)));
        }
        let fb_grid = match self.eval_val(&args[1], env, ctx, depth + 1) {
            Ok(v) => v.into_grid()?,
            Err(e) => Arc::new(Grid::error(e)),
        };
        let (rows, cols) = broadcast_dims(&[&val_grid, &fb_grid]);
        let pick_link = |g: &Grid, r: usize, c: usize| -> u32 {
            let rr = if g.rows == 1 { 0 } else { r };
            let cc = if g.cols == 1 { 0 } else { c };
            if rr < g.rows && cc < g.cols {
                g.link_id(rr, cc)
            } else {
                0
            }
        };
        Ok(Val::grid(Grid::build_with_links_checked(
            ctx,
            rows,
            cols,
            |r, c| {
                let primary = broadcast_at(&val_grid, r, c);
                let replace = match primary {
                    V::Error(FormulaError::Na) => true,
                    V::Error(_) => !na_only,
                    _ => false,
                };
                if replace {
                    (broadcast_at(&fb_grid, r, c), pick_link(&fb_grid, r, c))
                } else {
                    (primary, pick_link(&val_grid, r, c))
                }
            },
        )?))
    }

    /// `IFS(cond1, val1, [cond2, val2, ...])`: short-circuits on scalar conditions.
    pub(crate) fn fn_ifs_array(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || !args.len().is_multiple_of(2) {
            return Err(FormulaError::Value);
        }
        let mut cond_grids: Vec<Arc<Grid>> = Vec::with_capacity(args.len() / 2);
        let mut val_exprs: Vec<&Expr> = Vec::with_capacity(args.len() / 2);
        for pair in args.chunks_exact(2) {
            let cg = self.eval_val(&pair[0], env, ctx, depth + 1)?.into_grid()?;
            if cond_grids.is_empty() && cg.is_scalar() {
                match scalar_truthy(&cg.top_left()) {
                    Err(e) => return Ok(Val::error(e)),
                    Ok(true) => return self.eval_val(&pair[1], env, ctx, depth + 1),
                    Ok(false) => {
                        // Continue scanning remaining pairs in scalar mode if possible.
                        cond_grids.push(cg);
                        val_exprs.push(&pair[1]);
                        continue;
                    }
                }
            }
            cond_grids.push(cg);
            val_exprs.push(&pair[1]);
        }
        if cond_grids.iter().all(|g| g.is_scalar()) {
            for (cg, ve) in cond_grids.iter().zip(val_exprs.iter()) {
                match scalar_truthy(&cg.top_left()) {
                    Err(e) => return Ok(Val::error(e)),
                    Ok(true) => return self.eval_val(ve, env, ctx, depth + 1),
                    Ok(false) => {}
                }
            }
            return Err(FormulaError::Na);
        }
        let mut branch_grids = Vec::with_capacity(val_exprs.len());
        for ve in &val_exprs {
            branch_grids.push(self.eval_val(ve, env, ctx, depth + 1)?.into_grid()?);
        }
        let refs: Vec<&Grid> = cond_grids
            .iter()
            .chain(branch_grids.iter())
            .map(Arc::as_ref)
            .collect();
        let (rows, cols) = broadcast_dims(&refs);
        Ok(Val::grid(Grid::build_checked(ctx, rows, cols, |r, c| {
            for (cg, bg) in cond_grids.iter().zip(branch_grids.iter()) {
                match scalar_truthy(&broadcast_at(cg, r, c)) {
                    Err(e) => return V::Error(e),
                    Ok(true) => return broadcast_at(bg, r, c),
                    Ok(false) => {}
                }
            }
            V::Error(FormulaError::Na)
        })?))
    }

    /// `SWITCH(expr, val1, res1, ..., [default])`.
    pub(crate) fn fn_switch_array(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 3 {
            return Err(FormulaError::Value);
        }
        let key_grid = self.eval_val(&args[0], env, ctx, depth + 1)?.into_grid()?;
        let rest = &args[1..];
        let has_default = rest.len() % 2 == 1;
        let pair_count = rest.len() / 2;

        if key_grid.is_scalar() {
            let needle = key_grid.top_left();
            if let V::Error(e) = needle {
                return Ok(Val::error(e));
            }
            for i in 0..pair_count {
                let pat = single(self.eval_val(&rest[2 * i], env, ctx, depth + 1)?)?;
                if SheetEngine::values_match(&pat, &needle) {
                    return self.eval_val(&rest[2 * i + 1], env, ctx, depth + 1);
                }
            }
            return if has_default {
                self.eval_val(rest.last().unwrap_or(&args[0]), env, ctx, depth + 1)
            } else {
                Err(FormulaError::Na)
            };
        }

        let mut pat_grids = Vec::with_capacity(pair_count);
        let mut res_grids = Vec::with_capacity(pair_count);
        for i in 0..pair_count {
            pat_grids.push(
                self.eval_val(&rest[2 * i], env, ctx, depth + 1)?
                    .into_grid()?,
            );
            res_grids.push(
                self.eval_val(&rest[2 * i + 1], env, ctx, depth + 1)?
                    .into_grid()?,
            );
        }
        let default_grid = if has_default {
            Some(
                self.eval_val(rest.last().unwrap_or(&args[0]), env, ctx, depth + 1)?
                    .into_grid()?,
            )
        } else {
            None
        };
        let mut refs: Vec<&Grid> = Vec::with_capacity(1 + pair_count * 2 + 1);
        refs.push(&key_grid);
        for g in pat_grids.iter().chain(res_grids.iter()) {
            refs.push(g);
        }
        if let Some(ref dg) = default_grid {
            refs.push(dg);
        }
        let (rows, cols) = broadcast_dims(&refs);
        Ok(Val::grid(Grid::build_checked(ctx, rows, cols, |r, c| {
            let needle = broadcast_at(&key_grid, r, c);
            if let V::Error(e) = needle {
                return V::Error(e);
            }
            for (pg, rg) in pat_grids.iter().zip(res_grids.iter()) {
                let pat = broadcast_at(pg, r, c);
                if SheetEngine::values_match(&pat, &needle) {
                    return broadcast_at(rg, r, c);
                }
            }
            default_grid
                .as_ref()
                .map_or(V::Error(FormulaError::Na), |dg| broadcast_at(dg, r, c))
        })?))
    }

    /// `CHOOSE(index_num, value1, [value2, ...])` with scalar short-circuit and reference retention.
    pub(crate) fn fn_choose_branch_array(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 {
            return Err(FormulaError::Value);
        }
        let idx_grid = self.eval_val(&args[0], env, ctx, depth + 1)?.into_grid()?;
        if idx_grid.is_scalar() {
            let n = match idx_grid.top_left() {
                V::Error(e) => return Ok(Val::error(e)),
                other => other.as_number().ok_or(FormulaError::Value)?.trunc(),
            };
            if n < 1.0 || n >= (args.len() as f64) {
                return Err(FormulaError::Value);
            }
            return self.eval_val(&args[n as usize], env, ctx, depth + 1);
        }
        let mut choices: Vec<Arc<Grid>> = Vec::with_capacity(args.len() - 1);
        for expr in &args[1..] {
            choices.push(self.eval_val(expr, env, ctx, depth + 1)?.into_grid()?);
        }
        let mut refs: Vec<&Grid> = Vec::with_capacity(1 + choices.len());
        refs.push(&idx_grid);
        for g in &choices {
            refs.push(g);
        }
        let (rows, cols) = broadcast_dims(&refs);
        Ok(Val::grid(Grid::build_checked(ctx, rows, cols, |r, c| {
            let k = match broadcast_at(&idx_grid, r, c) {
                V::Error(e) => return V::Error(e),
                other => match other.as_number() {
                    Some(n) => n.trunc(),
                    None => return V::Error(FormulaError::Value),
                },
            };
            if k < 1.0 || k > (choices.len() as f64) {
                return V::Error(FormulaError::Value);
            }
            broadcast_at(&choices[k as usize - 1], r, c)
        })?))
    }

    /// `XLOOKUP` returning 2-D slices (`return_array` wider/taller than 1-D `lookup_array`).
    pub(crate) fn fn_xlookup_array(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 3 || args.len() > 6 {
            return Err(FormulaError::Value);
        }
        let needle = single(self.eval_val(&args[0], env, ctx, depth + 1)?)?;
        let lookup_grid = self.eval_val(&args[1], env, ctx, depth + 1)?.into_grid()?;
        let return_grid = self.eval_val(&args[2], env, ctx, depth + 1)?.into_grid()?;
        let match_mode = self.arg_number(args, 4, 0.0, env, ctx, depth)?.trunc() as i32;
        if !(-1..=2).contains(&match_mode) {
            return Err(FormulaError::Value);
        }
        let search_mode = self.arg_number(args, 5, 1.0, env, ctx, depth)?.trunc() as i32;
        if !matches!(search_mode, -2 | -1 | 1 | 2) {
            return Err(FormulaError::Value);
        }
        let by_row = if lookup_grid.cols == 1 {
            if return_grid.rows != lookup_grid.rows {
                return Err(FormulaError::Value);
            }
            true
        } else if lookup_grid.rows == 1 {
            if return_grid.cols != lookup_grid.cols {
                return Err(FormulaError::Value);
            }
            false
        } else {
            return Err(FormulaError::Value);
        };

        let len = lookup_grid.data.len();
        let modes = XlookupModes {
            match_mode,
            search_mode,
        };
        let found = if modes.search_mode.abs() == 2 {
            modes.binary_search(len, &needle, |i| Ok(lookup_grid.data[i].clone()))?
        } else {
            let mut exact = None;
            let mut approx: Option<(usize, V)> = None;
            for step in 0..len {
                let idx = modes.scan_index(step, len);
                let cand = &lookup_grid.data[idx];
                if modes.cell_matches(cand, &needle) {
                    exact = Some(idx);
                    break;
                }
                modes.update_approx(&mut approx, idx, cand, &needle);
            }
            exact.or_else(|| approx.map(|(idx, _)| idx))
        };

        let Some(hit_idx) = found else {
            return match args.get(3) {
                Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                    self.eval_val(e, env, ctx, depth + 1)
                }
                _ => Err(FormulaError::Na),
            };
        };

        let out = if by_row {
            let cols = return_grid.cols;
            Grid::build_with_links_checked(ctx, 1, cols, |_, c| {
                (
                    return_grid.get(hit_idx, c).clone(),
                    return_grid.link_id(hit_idx, c),
                )
            })?
        } else {
            let rows = return_grid.rows;
            Grid::build_with_links_checked(ctx, rows, 1, |r, _| {
                (
                    return_grid.get(r, hit_idx).clone(),
                    return_grid.link_id(r, hit_idx),
                )
            })?
        };
        Ok(Val::grid(out))
    }

    pub(crate) fn spill_area(&self, coord: PackedCellCoordinate) -> Option<(usize, usize)> {
        self.spill.area(coord)
    }
}
