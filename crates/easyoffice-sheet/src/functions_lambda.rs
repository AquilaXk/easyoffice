//! Lexical binding and higher-order array combinators per ECMA-376 dynamic-array semantics:
//! `LET`, `LAMBDA`, `MAP`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, and `MAKEARRAY`.
//!
//! Uses immutable lexical scope chains (`Env`) rather than AST rewriting, enforces required
//! parameter ordering, checked grid bounds, and `MAX_LAMBDA_DEPTH` recursion limits.

use crate::array::{Env, Grid, Val, MAX_LAMBDA_DEPTH};
use crate::array_eval::{broadcast_at, broadcast_dims, single, ValResult};
use crate::{
    EvalContext, EvaluatedCellValue as V, Expr, FormulaError, PackedCellCoordinate, SheetEngine,
};
use std::collections::HashSet;
use std::sync::Arc;

#[inline]
fn require_lambda_with_arity(
    engine: &SheetEngine,
    expr: &Expr,
    arity: usize,
    env: &Env,
    ctx: &mut EvalContext<'_>,
    depth: usize,
) -> Result<Val, FormulaError> {
    let val = match expr.peeled() {
        Expr::Name(n) => engine
            .eval_name_for_eta(n, Some(arity), ctx, depth)
            .unwrap_or_else(|| Val::error(FormulaError::Name)),
        _ => engine.eval_val(expr, env, ctx, depth + 1)?,
    };
    match val {
        Val::Lambda(_) => Ok(val),
        Val::Grid(g) => match g.data.as_slice() {
            [V::Error(e)] => Err(*e),
            _ => Err(FormulaError::Value),
        },
        _ => Err(FormulaError::Value),
    }
}

#[inline]
fn unwrap_scalar_with_link(val: Val) -> Result<(V, u32), FormulaError> {
    match val {
        Val::Grid(g) if g.data.len() == 1 => Ok((g.top_left(), g.link_id_flat(0))),
        Val::Grid(_) => Err(FormulaError::Calc),
        other => Ok((single(other)?, 0)),
    }
}

#[inline]
fn unwrap_scalar(val: Val) -> Result<V, FormulaError> {
    unwrap_scalar_with_link(val).map(|(v, _)| v)
}

impl SheetEngine {
    /// Invokes an eta-reduced built-in function name with dynamically supplied arguments.
    pub(crate) fn apply_eta_builtin(
        &self,
        upper: &str,
        args: Vec<Val>,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if ctx.lambda_depth >= MAX_LAMBDA_DEPTH {
            return Ok(Val::error(FormulaError::Num));
        }
        let mut env = Env::default();
        let mut arg_exprs = Vec::with_capacity(args.len());
        for (idx, val) in args.into_iter().enumerate() {
            let key = format!("__ETA_{idx}");
            env = env.bind(&key, val);
            arg_exprs.push(Expr::Var(key));
        }
        let call = Expr::func_call(upper.to_string(), arg_exprs);
        ctx.lambda_depth += 1;
        let out = self.eval_val(&call, &env, ctx, depth + 1);
        ctx.lambda_depth -= 1;
        out
    }

    /// `LET(name1, value1, ..., body)`: sequential immutable lexical bindings.
    pub(crate) fn fn_let(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 3 || args.len().is_multiple_of(2) {
            return Err(FormulaError::Value);
        }
        let mut scope = env.clone();
        for pair in args[..args.len() - 1].chunks_exact(2) {
            let Expr::Var(name) = &pair[0] else {
                return Err(FormulaError::Value);
            };
            if name.starts_with('?') {
                return Err(FormulaError::Value);
            }
            let bound_val = self.eval_bound(&pair[1], &scope, ctx, depth + 1)?;
            scope = scope.bind(name, bound_val);
        }
        self.eval_val(&args[args.len() - 1], &scope, ctx, depth + 1)
    }

    /// `LAMBDA([p1], ..., body)`: validates parameter ordering/uniqueness and captures `env`.
    pub(crate) fn fn_lambda(&self, args: &[Expr], env: &Env) -> ValResult {
        let Some((body, param_exprs)) = args.split_last() else {
            return Err(FormulaError::Value);
        };
        let mut params = Vec::with_capacity(param_exprs.len());
        let mut seen = HashSet::with_capacity(param_exprs.len());
        let mut required = 0usize;
        let mut saw_optional = false;

        for p_expr in param_exprs {
            let Expr::Var(raw_name) = p_expr else {
                return Err(FormulaError::Value);
            };
            let (is_opt, plain) = match raw_name.strip_prefix('?') {
                Some(rest) => (true, rest),
                None => (false, raw_name.as_str()),
            };
            if is_opt {
                saw_optional = true;
            } else if saw_optional {
                // Required parameter cannot follow an optional parameter.
                return Err(FormulaError::Value);
            } else {
                required += 1;
            }
            if !seen.insert(plain) {
                return Err(FormulaError::Value);
            }
            params.push(plain.to_string());
        }
        Ok(self.make_closure(params, required, body, env))
    }

    /// `MAP(array1, [array2, ...], lambda)`: broadcasts input grids and maps element-wise.
    pub(crate) fn fn_map(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 {
            return Err(FormulaError::Value);
        }
        let (array_exprs, fn_exprs) = args.split_at(args.len() - 1);
        let lambda =
            require_lambda_with_arity(self, &fn_exprs[0], array_exprs.len(), env, ctx, depth)?;
        let mut grids = Vec::with_capacity(array_exprs.len());
        for arg in array_exprs {
            grids.push(self.eval_val(arg, env, ctx, depth + 1)?.into_grid()?);
        }
        let refs: Vec<&Grid> = grids.iter().map(Arc::as_ref).collect();
        let (rows, cols) = broadcast_dims(&refs);
        ctx.charge_array_cells(rows, cols)?;
        let total = rows.checked_mul(cols).ok_or(FormulaError::Spill)?;
        let mut out = Vec::with_capacity(total);
        let mut links: Option<Vec<u32>> = None;
        let pick_link = |g: &Grid, r: usize, c: usize| -> u32 {
            let rr = if g.rows == 1 { 0 } else { r };
            let cc = if g.cols == 1 { 0 } else { c };
            if rr < g.rows && cc < g.cols {
                g.link_id(rr, cc)
            } else {
                0
            }
        };

        for r in 0..rows {
            for c in 0..cols {
                let mut call_args = Vec::with_capacity(refs.len());
                for g in &refs {
                    let lid = pick_link(g, r, c);
                    call_args.push(Val::grid(Grid::scalar_with_link(
                        broadcast_at(g, r, c),
                        lid,
                    )));
                }
                let mapped = self.apply_val(&lambda, call_args, ctx, depth + 1)?;
                let (cell, lid) = unwrap_scalar_with_link(mapped)?;
                let hb = cell.heap_bytes();
                if hb > 0 {
                    ctx.charge_array_extra_bytes(hb)?;
                }
                let idx = out.len();
                out.push(cell);
                if lid != 0 {
                    links.get_or_insert_with(|| vec![0; total])[idx] = lid;
                }
                if (out.len() & 1023) == 0 {
                    ctx.charge_steps(1)?;
                    ctx.poll_deadline();
                    if ctx.expired() {
                        return Err(FormulaError::Value);
                    }
                }
            }
        }
        Ok(Val::grid(Grid::from_rows_with_links(
            rows, cols, out, links,
        )))
    }

    /// `REDUCE([initial_value], array, lambda)`: left fold over array elements in row-major order.
    pub(crate) fn fn_reduce(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        let (init, arr_expr, fn_expr) = match args {
            [arr, lam] => (None, arr, lam),
            [init_expr, arr, lam] if !matches!(init_expr.peeled(), Expr::Missing) => {
                (Some(init_expr), arr, lam)
            }
            [_, arr, lam] => (None, arr, lam),
            _ => return Err(FormulaError::Value),
        };
        let lambda = require_lambda_with_arity(self, fn_expr, 2, env, ctx, depth)?;
        let grid = self.eval_val(arr_expr, env, ctx, depth + 1)?.into_grid()?;
        let (mut acc, start_idx) = match init {
            Some(expr) => (self.eval_val(expr, env, ctx, depth + 1)?, 0usize),
            None => {
                let first = grid.data.first().ok_or(FormulaError::Value)?.clone();
                (Val::scalar(first), 1usize)
            }
        };
        for (offset, item) in grid.data[start_idx..].iter().enumerate() {
            acc = self.apply_val(
                &lambda,
                vec![acc, Val::scalar(item.clone())],
                ctx,
                depth + 1,
            )?;
            if matches!(&acc, Val::Grid(g) if g.data.len() > 1) {
                return Err(FormulaError::Calc);
            }
            if (offset & 1023) == 1023 {
                ctx.charge_steps(1)?;
                ctx.poll_deadline();
                if ctx.expired() {
                    return Err(FormulaError::Value);
                }
            }
        }
        Ok(Val::scalar(unwrap_scalar(acc)?))
    }

    /// `SCAN([initial_value], array, lambda)`: prefix scan collecting each intermediate scalar.
    pub(crate) fn fn_scan(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        let (init, arr_expr, fn_expr) = match args {
            [arr, lam] => (None, arr, lam),
            [init_expr, arr, lam] if !matches!(init_expr.peeled(), Expr::Missing) => {
                (Some(init_expr), arr, lam)
            }
            [_, arr, lam] => (None, arr, lam),
            _ => return Err(FormulaError::Value),
        };
        let lambda = require_lambda_with_arity(self, fn_expr, 2, env, ctx, depth)?;
        let grid = self.eval_val(arr_expr, env, ctx, depth + 1)?.into_grid()?;
        if grid.data.is_empty() {
            return Err(FormulaError::Value);
        }
        ctx.charge_array_cells(grid.rows, grid.cols)?;
        let mut results = Vec::with_capacity(grid.data.len());
        let (mut acc, start_idx) = match init {
            Some(expr) => (self.eval_val(expr, env, ctx, depth + 1)?, 0usize),
            None => {
                let first = grid.data[0].clone();
                let hb = first.heap_bytes();
                if hb > 0 {
                    ctx.charge_array_extra_bytes(hb)?;
                }
                results.push(first.clone());
                (Val::scalar(first), 1usize)
            }
        };
        for (offset, item) in grid.data[start_idx..].iter().enumerate() {
            acc = self.apply_val(
                &lambda,
                vec![acc, Val::scalar(item.clone())],
                ctx,
                depth + 1,
            )?;
            let scalar = unwrap_scalar(acc.clone())?;
            let hb = scalar.heap_bytes();
            if hb > 0 {
                ctx.charge_array_extra_bytes(hb)?;
            }
            results.push(scalar);
            if (offset & 1023) == 1023 {
                ctx.charge_steps(1)?;
                ctx.poll_deadline();
                if ctx.expired() {
                    return Err(FormulaError::Value);
                }
            }
        }
        Ok(Val::grid(Grid::from_rows(grid.rows, grid.cols, results)))
    }

    /// `BYROW(array, lambda)` / `BYCOL(array, lambda)`: maps each 1-D slice to a scalar output.
    pub(crate) fn fn_byrow_bycol(
        &self,
        by_row: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() != 2 {
            return Err(FormulaError::Value);
        }
        let lambda = require_lambda_with_arity(self, &args[1], 1, env, ctx, depth)?;
        let grid = self.eval_val(&args[0], env, ctx, depth + 1)?.into_grid()?;
        let line_count = if by_row { grid.rows } else { grid.cols };
        let line_len = if by_row { grid.cols } else { grid.rows };
        let (out_rows, out_cols) = if by_row {
            (line_count, 1)
        } else {
            (1, line_count)
        };
        ctx.charge_array_cells(out_rows, out_cols)?;
        let mut out = Vec::with_capacity(line_count);
        let mut links: Option<Vec<u32>> = None;

        for line_idx in 0..line_count {
            let mut slice_data = Vec::with_capacity(line_len);
            let mut slice_links = None;
            for elem_idx in 0..line_len {
                let (r, c) = if by_row {
                    (line_idx, elem_idx)
                } else {
                    (elem_idx, line_idx)
                };
                slice_data.push(grid.get(r, c).clone());
                let lid = grid.link_id(r, c);
                if lid != 0 {
                    slice_links.get_or_insert_with(|| vec![0; line_len])[elem_idx] = lid;
                }
            }
            let (sr, sc) = if by_row { (1, line_len) } else { (line_len, 1) };
            let slice_val = Val::grid(Grid::from_rows_with_links(sr, sc, slice_data, slice_links));
            let res = self.apply_val(&lambda, vec![slice_val], ctx, depth + 1)?;
            let (cell, lid) = unwrap_scalar_with_link(res)?;
            let hb = cell.heap_bytes();
            if hb > 0 {
                ctx.charge_array_extra_bytes(hb)?;
            }
            out.push(cell);
            if lid != 0 {
                links.get_or_insert_with(|| vec![0; line_count])[line_idx] = lid;
            }
            if (line_idx & 255) == 255 {
                ctx.charge_steps(1)?;
                ctx.poll_deadline();
                if ctx.expired() {
                    return Err(FormulaError::Value);
                }
            }
        }
        Ok(Val::grid(Grid::from_rows_with_links(
            out_rows, out_cols, out, links,
        )))
    }

    /// `MAKEARRAY(rows, cols, lambda)`: builds a `rows x cols` grid using 1-based `(r, c)`.
    pub(crate) fn fn_makearray(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() != 3 {
            return Err(FormulaError::Value);
        }
        let rows_f = self.arg_number(args, 0, 1.0, env, ctx, depth)?.floor();
        let cols_f = self.arg_number(args, 1, 1.0, env, ctx, depth)?.floor();
        if rows_f < 1.0 || cols_f < 1.0 {
            return Err(FormulaError::Value);
        }
        if rows_f > f64::from(PackedCellCoordinate::MAX_ROWS)
            || cols_f > f64::from(PackedCellCoordinate::MAX_COLS)
        {
            return Err(FormulaError::Spill);
        }
        let rows = rows_f as usize;
        let cols = cols_f as usize;
        ctx.charge_array_cells(rows, cols)?;
        let lambda = require_lambda_with_arity(self, &args[2], 2, env, ctx, depth)?;
        let total = rows.checked_mul(cols).ok_or(FormulaError::Spill)?;
        let mut out = Vec::with_capacity(total);
        let mut links: Option<Vec<u32>> = None;

        for r in 1..=rows {
            for c in 1..=cols {
                let res = self.apply_val(
                    &lambda,
                    vec![
                        Val::scalar(V::Number(r as f64)),
                        Val::scalar(V::Number(c as f64)),
                    ],
                    ctx,
                    depth + 1,
                )?;
                let (cell, lid) = unwrap_scalar_with_link(res)?;
                let hb = cell.heap_bytes();
                if hb > 0 {
                    ctx.charge_array_extra_bytes(hb)?;
                }
                let idx = out.len();
                out.push(cell);
                if lid != 0 {
                    links.get_or_insert_with(|| vec![0; total])[idx] = lid;
                }
                if (out.len() & 1023) == 0 {
                    ctx.charge_steps(1)?;
                    ctx.poll_deadline();
                    if ctx.expired() {
                        return Err(FormulaError::Value);
                    }
                }
            }
        }
        Ok(Val::grid(Grid::from_rows_with_links(
            rows, cols, out, links,
        )))
    }
}
