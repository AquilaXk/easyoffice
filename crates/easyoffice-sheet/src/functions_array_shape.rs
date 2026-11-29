//! Dynamic array reshaping, slicing, stacking, edge-trimming, and parameter predicates:
//! `TAKE`, `DROP`, `TOCOL`, `TOROW`, `VSTACK`, `HSTACK`, `CHOOSEROWS`, `CHOOSECOLS`,
//! `EXPAND`, `WRAPROWS`, `WRAPCOLS`, `TRIMRANGE`, `INDEX` (array mode), and `ISOMITTED`.

use crate::array::{Env, FuncElem, FuncGrid, Grid, Val};
use crate::array_eval::{broadcast_at, broadcast_dims, subst_env_bindings, uses_vars, ValResult};
use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError, SheetEngine};
use std::ops::Range;
use std::sync::Arc;

#[inline]
fn is_blank_cell(v: &V) -> bool {
    matches!(v, V::Empty)
}

#[inline]
fn row_has_content(grid: &Grid, r: usize) -> bool {
    let start = r * grid.cols;
    grid.data[start..start + grid.cols]
        .iter()
        .any(|v| !is_blank_cell(v))
}

#[inline]
fn col_has_content(grid: &Grid, c: usize) -> bool {
    (0..grid.rows).any(|r| !is_blank_cell(grid.get(r, c)))
}

/// Copies rectangular region `row_range x col_range` from `grid`, preserving hyperlink ids.
fn extract_subgrid(
    ctx: &mut EvalContext<'_>,
    grid: &Grid,
    row_range: Range<usize>,
    col_range: Range<usize>,
) -> Result<Grid, FormulaError> {
    let rows = row_range.len();
    let cols = col_range.len();
    Grid::build_with_links_checked(ctx, rows, cols, |r_off, c_off| {
        let r = row_range.start + r_off;
        let c = col_range.start + c_off;
        (grid.get(r, c).clone(), grid.link_id(r, c))
    })
}

/// Computes `[start..end)` along one axis for `TAKE` (`keep=true`) or `DROP` (`keep=false`).
fn axis_slice(total: usize, count: i64, keep: bool) -> Result<Range<usize>, FormulaError> {
    let abs_n = count.unsigned_abs().min(total as u64) as usize;
    let range = match (keep, count >= 0) {
        (true, true) => 0..abs_n,
        (true, false) => (total - abs_n)..total,
        (false, true) => abs_n..total,
        (false, false) => 0..(total - abs_n),
    };
    if range.is_empty() {
        Err(FormulaError::Calc)
    } else {
        Ok(range)
    }
}

#[inline]
fn pad_value(arg: Option<V>) -> V {
    arg.unwrap_or(V::Error(FormulaError::Na))
}

fn stack_func_grids(vertical: bool, vals: Vec<Val>) -> ValResult {
    let mut parts: Vec<FuncGrid> = Vec::with_capacity(vals.len());
    let (mut rows, mut cols) = (0usize, 0usize);
    for v in vals {
        let fg = match v {
            Val::Lambda(c) => FuncGrid {
                rows: 1,
                cols: 1,
                data: vec![FuncElem::Lambda(c)],
            },
            Val::FuncGrid(fg) => Arc::unwrap_or_clone(fg),
            other => {
                let g = other.into_grid()?;
                if g.data.len() == 1 {
                    if let V::Error(e) = g.data[0] {
                        return Err(e);
                    }
                }
                FuncGrid {
                    rows: g.rows,
                    cols: g.cols,
                    data: g.data.iter().cloned().map(FuncElem::Scalar).collect(),
                }
            }
        };
        if vertical {
            rows = rows.checked_add(fg.rows).ok_or(FormulaError::Spill)?;
            cols = cols.max(fg.cols);
        } else {
            rows = rows.max(fg.rows);
            cols = cols.checked_add(fg.cols).ok_or(FormulaError::Spill)?;
        }
        parts.push(fg);
    }
    crate::array::check_cells(rows, cols)?;
    let total = rows.checked_mul(cols).ok_or(FormulaError::Spill)?;
    let mut data = Vec::with_capacity(total);
    if vertical {
        for p in &parts {
            for r in 0..p.rows {
                for c in 0..cols {
                    if c < p.cols {
                        data.push(p.get(r, c).clone());
                    } else {
                        data.push(FuncElem::Scalar(V::Error(FormulaError::Na)));
                    }
                }
            }
        }
    } else {
        for r in 0..rows {
            for p in &parts {
                for c in 0..p.cols {
                    if r < p.rows {
                        data.push(p.get(r, c).clone());
                    } else {
                        data.push(FuncElem::Scalar(V::Error(FormulaError::Na)));
                    }
                }
            }
        }
    }
    Ok(Val::func_grid(FuncGrid { rows, cols, data }))
}

impl SheetEngine {
    fn shape_grid(
        &self,
        expr: &Expr,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Arc<Grid>, FormulaError> {
        self.eval_val(expr, env, ctx, depth + 1)?.into_grid()
    }

    fn optional_trunc(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Option<i64>, FormulaError> {
        match args.get(i) {
            None | Some(Expr::Missing) => Ok(None),
            Some(_) => Ok(Some(
                self.arg_number(args, i, 0.0, env, ctx, depth)?.trunc() as i64,
            )),
        }
    }

    /// `TAKE(array, [rows], [columns])` and `DROP(array, [rows], [columns])`.
    pub(crate) fn fn_take_drop(
        &self,
        keep: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let grid = self.shape_grid(&args[0], env, ctx, depth)?;
        let r_arg = self.optional_trunc(args, 1, env, ctx, depth)?;
        let c_arg = self.optional_trunc(args, 2, env, ctx, depth)?;
        if r_arg.is_none() && c_arg.is_none() {
            return Err(FormulaError::Value);
        }
        let rows = match r_arg {
            None => 0..grid.rows,
            Some(0) if keep => return Err(FormulaError::Calc),
            Some(n) => axis_slice(grid.rows, n, keep)?,
        };
        let cols = match c_arg {
            None => 0..grid.cols,
            Some(0) if keep => return Err(FormulaError::Calc),
            Some(n) => axis_slice(grid.cols, n, keep)?,
        };
        Ok(Val::grid(extract_subgrid(ctx, &grid, rows, cols)?))
    }

    /// `TOCOL(array, [ignore], [scan_by_column])` and `TOROW(...)`.
    pub(crate) fn fn_tocol_torow(
        &self,
        as_col: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let mut grids = Vec::new();
        let resolved_first = match args[0].peeled() {
            Expr::Var(name) => match env.get(name) {
                Some(Val::Ref(r)) => Some((**r).clone()),
                _ => None,
            },
            _ => None,
        };
        let first_expr = resolved_first.as_ref().unwrap_or(&args[0]).peeled();
        if let Expr::SheetSpan(sp) = first_expr {
            if self.exact_quoted_sheet(sp, ctx).is_none() {
                for sh_expr in self.expand_sheet_span_exprs(sp, ctx)? {
                    grids.push(self.shape_grid(&sh_expr, env, ctx, depth)?);
                }
            } else {
                grids.push(self.shape_grid(&args[0], env, ctx, depth)?);
            }
        } else {
            grids.push(self.shape_grid(&args[0], env, ctx, depth)?);
        }
        let ignore = self.arg_number(args, 1, 0.0, env, ctx, depth)?.trunc() as i64;
        if !(0..=3).contains(&ignore) {
            return Err(FormulaError::Value);
        }
        let by_col = self.arg_bool(args, 2, env, ctx, depth)?;
        let skip_blank = (ignore & 1) != 0;
        let skip_error = (ignore & 2) != 0;

        let total_hint: usize = grids.iter().map(|g| g.data.len()).sum();
        let mut data = Vec::with_capacity(total_hint);
        let mut links: Option<Vec<u32>> = None;

        for grid in &grids {
            let outer = if by_col { grid.cols } else { grid.rows };
            let inner = if by_col { grid.rows } else { grid.cols };
            for o in 0..outer {
                for i in 0..inner {
                    let (r, c) = if by_col { (i, o) } else { (o, i) };
                    let cell = grid.get(r, c);
                    if (skip_blank && is_blank_cell(cell))
                        || (skip_error && matches!(cell, V::Error(_)))
                    {
                        continue;
                    }
                    if data.len() >= crate::array::MAX_ARRAY_CELLS {
                        return Err(FormulaError::Spill);
                    }
                    let hb = cell.heap_bytes();
                    if hb > 0 {
                        ctx.charge_array_extra_bytes(hb)?;
                    }
                    let idx = data.len();
                    data.push(cell.clone());
                    let lid = grid.link_id(r, c);
                    if lid != 0 {
                        links.get_or_insert_with(|| vec![0; total_hint])[idx] = lid;
                    }
                }
            }
        }
        if data.is_empty() {
            return Err(FormulaError::Calc);
        }
        if let Some(ref mut vec) = links {
            vec.truncate(data.len());
        }
        let (rows, cols) = if as_col {
            (data.len(), 1)
        } else {
            (1, data.len())
        };
        ctx.charge_array_cells(rows, cols)?;
        Ok(Val::grid(Grid::from_rows_with_links(
            rows, cols, data, links,
        )))
    }

    /// `VSTACK(array1, ...)` and `HSTACK(array1, ...)`: stacks grids or function/label vectors
    /// (`Val::Lambda` / `Val::FuncGrid` for `GROUPBY`/`PIVOTBY`), padding short extents with `#N/A`.
    pub(crate) fn fn_stack(
        &self,
        vertical: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() {
            return Err(FormulaError::Value);
        }
        let mut vals = Vec::with_capacity(args.len());
        let mut has_func = false;
        for arg in args {
            let resolved_var = match arg.peeled() {
                Expr::Var(name) => match env.get(name) {
                    Some(Val::Ref(r)) => Some((**r).clone()),
                    _ => None,
                },
                _ => None,
            };
            let ep = resolved_var.as_ref().unwrap_or(arg).peeled();
            if let Expr::SheetSpan(sp) = ep {
                if self.exact_quoted_sheet(sp, ctx).is_none() {
                    for sh_expr in self.expand_sheet_span_exprs(sp, ctx)? {
                        let v = self.eval_val(&sh_expr, env, ctx, depth + 1)?;
                        has_func |= matches!(v, Val::Lambda(_) | Val::FuncGrid(_));
                        vals.push(v);
                    }
                    continue;
                }
            }
            let v = self.eval_val(arg, env, ctx, depth + 1)?;
            has_func |= matches!(v, Val::Lambda(_) | Val::FuncGrid(_));
            vals.push(v);
        }
        if has_func {
            return stack_func_grids(vertical, vals);
        }
        let mut inputs = Vec::with_capacity(vals.len());
        let mut rows = 0usize;
        let mut cols = 0usize;
        for v in vals {
            let g = v.into_grid()?;
            if let [V::Error(e)] = g.data.as_slice() {
                return Err(*e);
            }
            if vertical {
                rows = rows.checked_add(g.rows).ok_or(FormulaError::Spill)?;
                cols = cols.max(g.cols);
            } else {
                rows = rows.max(g.rows);
                cols = cols.checked_add(g.cols).ok_or(FormulaError::Spill)?;
            }
            inputs.push(g);
        }
        ctx.charge_array_cells(rows, cols)?;
        let total = rows.checked_mul(cols).ok_or(FormulaError::Spill)?;
        let mut data = Vec::with_capacity(total);
        let mut links: Option<Vec<u32>> = None;

        if vertical {
            let mut out_idx = 0usize;
            for g in &inputs {
                for r in 0..g.rows {
                    for c in 0..cols {
                        let (cell, lid) = if c < g.cols {
                            (g.get(r, c).clone(), g.link_id(r, c))
                        } else {
                            (V::Error(FormulaError::Na), 0)
                        };
                        let hb = cell.heap_bytes();
                        if hb > 0 {
                            ctx.charge_array_extra_bytes(hb)?;
                        }
                        data.push(cell);
                        if lid != 0 {
                            links.get_or_insert_with(|| vec![0; total])[out_idx] = lid;
                        }
                        if (out_idx & 4095) == 4095 {
                            ctx.charge_steps(1)?;
                            ctx.poll_deadline();
                            if ctx.expired() {
                                return Err(FormulaError::Value);
                            }
                        }
                        out_idx += 1;
                    }
                }
            }
        } else {
            let mut out_idx = 0usize;
            for r in 0..rows {
                for g in &inputs {
                    for c in 0..g.cols {
                        let (cell, lid) = if r < g.rows {
                            (g.get(r, c).clone(), g.link_id(r, c))
                        } else {
                            (V::Error(FormulaError::Na), 0)
                        };
                        let hb = cell.heap_bytes();
                        if hb > 0 {
                            ctx.charge_array_extra_bytes(hb)?;
                        }
                        data.push(cell);
                        if lid != 0 {
                            links.get_or_insert_with(|| vec![0; total])[out_idx] = lid;
                        }
                        if (out_idx & 4095) == 4095 {
                            ctx.charge_steps(1)?;
                            ctx.poll_deadline();
                            if ctx.expired() {
                                return Err(FormulaError::Value);
                            }
                        }
                        out_idx += 1;
                    }
                }
            }
        }
        Ok(Val::grid(Grid::from_rows_with_links(
            rows, cols, data, links,
        )))
    }

    /// `CHOOSEROWS(array, row1, ...)` and `CHOOSECOLS(array, col1, ...)`.
    pub(crate) fn fn_choose(
        &self,
        rows: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 {
            return Err(FormulaError::Value);
        }
        let grid = self.shape_grid(&args[0], env, ctx, depth)?;
        let axis_len = if rows { grid.rows } else { grid.cols };
        let mut indices = Vec::with_capacity(args.len() - 1);
        for i in 1..args.len() {
            let raw = self.arg_number(args, i, 0.0, env, ctx, depth)?.trunc() as i64;
            let mag = raw.unsigned_abs() as usize;
            if raw == 0 || mag > axis_len {
                return Err(FormulaError::Value);
            }
            indices.push(if raw > 0 { mag - 1 } else { axis_len - mag });
        }
        Ok(Val::grid(if rows {
            grid.take_rows_checked(ctx, &indices)?
        } else {
            grid.take_cols_checked(ctx, &indices)?
        }))
    }

    /// `EXPAND(array, rows, [columns], [pad_with])`.
    pub(crate) fn fn_expand(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 4 {
            return Err(FormulaError::Value);
        }
        let grid = self.shape_grid(&args[0], env, ctx, depth)?;
        let rows_arg = self.optional_trunc(args, 1, env, ctx, depth)?;
        let cols_arg = self.optional_trunc(args, 2, env, ctx, depth)?;
        if rows_arg.is_some_and(|v| v < 0) || cols_arg.is_some_and(|v| v < 0) {
            return Err(FormulaError::Value);
        }
        let rows = rows_arg.map_or(grid.rows, |v| v as usize);
        let cols = cols_arg.map_or(grid.cols, |v| v as usize);
        if rows < grid.rows || cols < grid.cols {
            return Err(FormulaError::Value);
        }
        let pad = match args.get(3) {
            None | Some(Expr::Missing) => pad_value(None),
            Some(_) => pad_value(Some(self.arg_single(args, 3, None, env, ctx, depth)?)),
        };
        Ok(Val::grid(Grid::build_with_links_checked(
            ctx,
            rows,
            cols,
            |r, c| {
                if r < grid.rows && c < grid.cols {
                    (grid.get(r, c).clone(), grid.link_id(r, c))
                } else {
                    (pad.clone(), 0)
                }
            },
        )?))
    }

    /// `WRAPROWS(vector, wrap_count, [pad_with])` and `WRAPCOLS(...)`.
    pub(crate) fn fn_wrap(
        &self,
        by_rows: bool,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let grid = self.shape_grid(&args[0], env, ctx, depth)?;
        if grid.rows != 1 && grid.cols != 1 {
            return Err(FormulaError::Value);
        }
        let wrap_count = self.arg_number(args, 1, 0.0, env, ctx, depth)?.trunc();
        if wrap_count < 1.0 {
            return Err(FormulaError::Value);
        }
        let count = wrap_count as usize;
        let pad = match args.get(2) {
            None | Some(Expr::Missing) => pad_value(None),
            Some(_) => pad_value(Some(self.arg_single(args, 2, None, env, ctx, depth)?)),
        };
        let len = grid.data.len();
        let lines = len.div_ceil(count);
        let elem = |idx: usize| {
            (
                grid.data.get(idx).cloned().unwrap_or_else(|| pad.clone()),
                grid.link_id_flat(idx),
            )
        };
        let out = if by_rows {
            Grid::build_with_links_checked(ctx, lines, count, |r, c| elem(r * count + c))?
        } else {
            Grid::build_with_links_checked(ctx, count, lines, |r, c| elem(c * count + r))?
        };
        Ok(Val::grid(out))
    }

    fn trim_mode_mask(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<u8, FormulaError> {
        match args.get(i) {
            None | Some(Expr::Missing) => Ok(3),
            Some(_) => {
                let n = self.arg_number(args, i, 0.0, env, ctx, depth)?.trunc();
                if !(0.0..=3.0).contains(&n) {
                    Err(FormulaError::Value)
                } else {
                    Ok(n as u8)
                }
            }
        }
    }

    /// `TRIMRANGE(range, [trim_rows], [trim_cols])`: removes leading (bit 0) and/or trailing (bit 1)
    /// blank edges from a worksheet reference or in-memory array (`#REF!` if entirely blank).
    pub(crate) fn fn_trimrange(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let substituted =
            (!env.is_empty() && uses_vars(&args[0])).then(|| subst_env_bindings(&args[0], env));
        let arg0 = substituted.as_ref().unwrap_or(&args[0]);
        let trim_rows = self.trim_mode_mask(args, 1, env, ctx, depth)?;
        let trim_cols = self.trim_mode_mask(args, 2, env, ctx, depth)?;

        if let Some((sheet_opt, range, transposed)) =
            self.extract_range_and_sheet_ctx(arg0, ctx, depth + 1)?
        {
            if !Self::is_virtual_sheet(sheet_opt.as_deref()) {
                let trimmed = self.trim_sheet_range(
                    sheet_opt.as_deref(),
                    range,
                    transposed,
                    (trim_rows, trim_cols),
                    ctx,
                    depth + 1,
                )?;
                let r0 = trimmed.start.row().min(trimmed.end.row());
                let r1 = trimmed.start.row().max(trimmed.end.row());
                let c0 = trimmed.start.col().min(trimmed.end.col());
                let c1 = trimmed.start.col().max(trimmed.end.col());
                let (pr, pc) = ((r1 - r0 + 1) as usize, (c1 - c0 + 1) as usize);
                let (rows, cols) = if transposed { (pc, pr) } else { (pr, pc) };
                return Ok(Val::grid(self.read_streaming_spec_grid(
                    (sheet_opt, r0, c0, rows, cols, transposed),
                    ctx,
                    depth + 1,
                )?));
            }
        }

        let grid = self.shape_grid(&args[0], env, ctx, depth)?;
        let r_start = if (trim_rows & 1) != 0 {
            (0..grid.rows)
                .find(|&r| row_has_content(&grid, r))
                .unwrap_or(grid.rows)
        } else {
            0
        };
        let r_end = if (trim_rows & 2) != 0 {
            (0..grid.rows)
                .rev()
                .find(|&r| row_has_content(&grid, r))
                .map_or(0, |r| r + 1)
        } else {
            grid.rows
        };
        let c_start = if (trim_cols & 1) != 0 {
            (0..grid.cols)
                .find(|&c| col_has_content(&grid, c))
                .unwrap_or(grid.cols)
        } else {
            0
        };
        let c_end = if (trim_cols & 2) != 0 {
            (0..grid.cols)
                .rev()
                .find(|&c| col_has_content(&grid, c))
                .map_or(0, |c| c + 1)
        } else {
            grid.cols
        };
        if r_start >= r_end || c_start >= c_end {
            return Err(FormulaError::Ref);
        }
        Ok(Val::grid(extract_subgrid(
            ctx,
            &grid,
            r_start..r_end,
            c_start..c_end,
        )?))
    }

    /// `INDEX(array, row_num, [column_num])` over evaluated in-memory grids.
    pub(crate) fn fn_index_grid(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args
            .get(3)
            .is_some_and(|a| !matches!(a.peeled(), Expr::Missing))
        {
            let area = self.arg_number(args, 3, 1.0, env, ctx, depth)?.trunc();
            if area < 1.0 {
                return Err(FormulaError::Value);
            }
            if area > 1.0 {
                return Err(FormulaError::Ref);
            }
        }
        let grid = self.shape_grid(&args[0], env, ctx, depth)?;
        if (1..args.len().min(3)).any(|i| crate::array_class::arrayish(&args[i])) {
            return self.index_grid_vectorized(&grid, args, env, ctx, depth);
        }
        let mut r_idx = self.optional_trunc(args, 1, env, ctx, depth)?;
        let mut c_idx = self.optional_trunc(args, 2, env, ctx, depth)?;
        if r_idx.is_some_and(|n| n < 0) || c_idx.is_some_and(|n| n < 0) {
            return Err(FormulaError::Value);
        }
        if args.len() == 2 && grid.rows == 1 {
            (r_idx, c_idx) = (None, r_idx);
        }
        let axis_range = |sel: Option<i64>, len: usize| match sel.unwrap_or(0) {
            0 => Ok(0..len),
            k if (k as usize) <= len => Ok((k as usize - 1)..(k as usize)),
            _ => Err(FormulaError::Ref),
        };
        let (rows, cols) = (axis_range(r_idx, grid.rows)?, axis_range(c_idx, grid.cols)?);
        Ok(Val::grid(extract_subgrid(ctx, &grid, rows, cols)?))
    }

    fn index_grid_vectorized(
        &self,
        grid: &Grid,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        let mut coord_grids = [None, None];
        for (slot, i) in (1..3).enumerate() {
            coord_grids[slot] = match args.get(i) {
                None | Some(Expr::Missing) => None,
                Some(arg) => Some(self.shape_grid(arg, env, ctx, depth)?),
            };
        }
        let active: Vec<&Grid> = coord_grids.iter().flatten().map(Arc::as_ref).collect();
        let (out_rows, out_cols) = broadcast_dims(&active);
        let single_row_1d = args.len() == 2 && grid.rows == 1;

        let read_idx =
            |g: &Option<Arc<Grid>>, r: usize, c: usize| -> Result<Option<i64>, FormulaError> {
                let Some(g) = g else {
                    return Ok(None);
                };
                let n = match broadcast_at(g, r, c) {
                    V::Error(e) => return Err(e),
                    V::Empty => 0.0,
                    other => other.as_number().ok_or(FormulaError::Value)?.trunc(),
                };
                if n < 0.0 {
                    return Err(FormulaError::Value);
                }
                Ok(Some(n as i64))
            };
        let resolve_pos = |sel: Option<i64>, len: usize| match sel.unwrap_or(0) {
            0 if len == 1 => Ok(0usize),
            0 => Err(FormulaError::Value),
            k if (k as usize) <= len => Ok(k as usize - 1),
            _ => Err(FormulaError::Ref),
        };
        Ok(Val::grid(Grid::build_with_links_checked(
            ctx,
            out_rows,
            out_cols,
            |r, c| {
                let res = (|| -> Result<(usize, usize), FormulaError> {
                    let (mut rr, mut cc) = (
                        read_idx(&coord_grids[0], r, c)?,
                        read_idx(&coord_grids[1], r, c)?,
                    );
                    if single_row_1d {
                        (rr, cc) = (None, rr);
                    }
                    Ok((resolve_pos(rr, grid.rows)?, resolve_pos(cc, grid.cols)?))
                })();
                match res {
                    Ok((rr, cc)) => (grid.get(rr, cc).clone(), grid.link_id(rr, cc)),
                    Err(e) => (V::Error(e), 0),
                }
            },
        )?))
    }

    /// `ISOMITTED(parameter)`: returns `TRUE` when an optional `LAMBDA` parameter was left out.
    pub(crate) fn fn_isomitted(&self, args: &[Expr], env: &Env) -> ValResult {
        match args {
            [Expr::Var(name)] => Ok(Val::scalar(V::Boolean(matches!(
                env.get(name),
                Some(Val::Omitted)
            )))),
            _ => Err(FormulaError::Value),
        }
    }
}
