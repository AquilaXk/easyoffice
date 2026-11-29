//! Dynamic-array sorting, multi-key sorting, deduplication, and predicate filtering per ECMA-376:
//! `SORT`, `SORTBY`, `UNIQUE`, and `FILTER`.
//!
//! `UNIQUE` hashes borrowed cell keys via zero-allocation `FNV-1a` (`LineKeyRef`) over scalar slices.

use crate::array::{Env, Grid, Val};
use crate::array_eval::{single, ValResult};
use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError, SheetEngine};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

#[inline]
fn type_precedence(v: &V) -> u8 {
    match v {
        V::Number(_) => 0,
        V::Text(_) => 1,
        V::Boolean(_) => 2,
        V::Error(_) => 3,
        V::Empty => 4,
    }
}

/// Spreadsheet-order comparison for `SORT`, `SORTBY`, and `GROUPBY`: numbers < text < booleans
/// < errors, with empty cells always ordered last regardless of sort direction.
pub(crate) fn sort_key_cmp(a: &V, b: &V, ascending: bool) -> Ordering {
    let ra = type_precedence(a);
    let rb = type_precedence(b);
    if ra == 4 || rb == 4 {
        return ra.cmp(&rb);
    }
    let ord = if ra != rb {
        ra.cmp(&rb)
    } else {
        match (a, b) {
            (V::Number(x), V::Number(y)) => x.total_cmp(y),
            (V::Text(x), V::Text(y)) => x
                .to_ascii_lowercase()
                .cmp(&y.to_ascii_lowercase())
                .then_with(|| x.cmp(y)),
            (V::Boolean(x), V::Boolean(y)) => x.cmp(y),
            (V::Error(x), V::Error(y)) => x.code().cmp(y.code()),
            _ => Ordering::Equal,
        }
    };
    if ascending {
        ord
    } else {
        ord.reverse()
    }
}

/// Hashable scalar equality key matching spreadsheet exact-value comparison (`-0.0 == 0.0`,
/// ASCII-case-insensitive text).
#[derive(Hash, PartialEq, Eq)]
pub(crate) enum CellKey {
    Number(u64),
    Boolean(bool),
    Text(String),
    Error(&'static str),
    Empty,
}

#[inline]
fn canonical_num_bits(x: f64) -> u64 {
    if x == 0.0 {
        0.0f64.to_bits()
    } else {
        x.to_bits()
    }
}

pub(crate) fn cell_key(v: &V) -> CellKey {
    match v {
        V::Number(x) => CellKey::Number(canonical_num_bits(*x)),
        V::Boolean(b) => CellKey::Boolean(*b),
        V::Text(s) => CellKey::Text(s.to_ascii_lowercase()),
        V::Error(e) => CellKey::Error(e.code()),
        V::Empty => CellKey::Empty,
    }
}

#[inline]
fn cell_eq(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::Number(x), V::Number(y)) => canonical_num_bits(*x) == canonical_num_bits(*y),
        (V::Boolean(x), V::Boolean(y)) => x == y,
        (V::Text(x), V::Text(y)) => x.eq_ignore_ascii_case(y),
        (V::Error(x), V::Error(y)) => x == y,
        (V::Empty, V::Empty) => true,
        _ => false,
    }
}

#[inline]
fn hash_cell(v: &V, state: &mut impl Hasher) {
    match v {
        V::Number(x) => {
            0u8.hash(state);
            canonical_num_bits(*x).hash(state);
        }
        V::Boolean(b) => {
            1u8.hash(state);
            b.hash(state);
        }
        V::Text(s) => {
            2u8.hash(state);
            for b in s.as_bytes() {
                b.to_ascii_lowercase().hash(state);
            }
            s.len().hash(state);
        }
        V::Error(e) => {
            3u8.hash(state);
            e.code().hash(state);
        }
        V::Empty => 4u8.hash(state),
    }
}

/// Zero-allocation slice view over one row or column of a `Grid` for `UNIQUE` hashing.
struct LineView<'a> {
    grid: &'a Grid,
    line: usize,
    by_col: bool,
    hash: u64,
}

impl<'a> LineView<'a> {
    fn new(grid: &'a Grid, line: usize, by_col: bool) -> Self {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        let len = if by_col { grid.rows } else { grid.cols };
        for elem in 0..len {
            let (r, c) = if by_col { (elem, line) } else { (line, elem) };
            hash_cell_fnv(grid.get(r, c), &mut h);
        }
        Self {
            grid,
            line,
            by_col,
            hash: h,
        }
    }
}

#[inline]
fn fnv_mix(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    }
}

fn hash_cell_fnv(v: &V, h: &mut u64) {
    struct FnvWriter<'a>(&'a mut u64);
    impl Hasher for FnvWriter<'_> {
        fn finish(&self) -> u64 {
            *self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            fnv_mix(self.0, bytes);
        }
    }
    hash_cell(v, &mut FnvWriter(h));
}

impl PartialEq for LineView<'_> {
    fn eq(&self, other: &Self) -> bool {
        if self.hash != other.hash {
            return false;
        }
        let len = if self.by_col {
            self.grid.rows
        } else {
            self.grid.cols
        };
        (0..len).all(|elem| {
            let (r1, c1) = if self.by_col {
                (elem, self.line)
            } else {
                (self.line, elem)
            };
            let (r2, c2) = if other.by_col {
                (elem, other.line)
            } else {
                (other.line, elem)
            };
            cell_eq(self.grid.get(r1, c1), other.grid.get(r2, c2))
        })
    }
}

impl Eq for LineView<'_> {}

impl Hash for LineView<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

impl SheetEngine {
    fn eval_grid_or_error(
        &self,
        expr: &Expr,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<std::sync::Arc<Grid>, FormulaError> {
        let grid = self.eval_val(expr, env, ctx, depth + 1)?.into_grid()?;
        match grid.data.as_slice() {
            [V::Error(e)] => Err(*e),
            _ => Ok(grid),
        }
    }

    pub(crate) fn arg_single(
        &self,
        args: &[Expr],
        i: usize,
        default: Option<V>,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<V, FormulaError> {
        match args.get(i) {
            Some(Expr::Missing) | None => default.ok_or(FormulaError::Value),
            Some(arg) => single(self.eval_val(arg, env, ctx, depth + 1)?),
        }
    }

    pub(crate) fn arg_number(
        &self,
        args: &[Expr],
        i: usize,
        default: f64,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<f64, FormulaError> {
        let v = self.arg_single(args, i, Some(V::Number(default)), env, ctx, depth)?;
        match v {
            V::Empty => Ok(default),
            other => other.as_number().ok_or(FormulaError::Value),
        }
    }

    pub(crate) fn arg_bool(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<bool, FormulaError> {
        match self.arg_single(args, i, Some(V::Boolean(false)), env, ctx, depth)? {
            V::Empty => Ok(false),
            other => other.as_bool().ok_or(FormulaError::Value),
        }
    }

    /// `SORT(array, [sort_index=1], [sort_order=1], [by_col=FALSE])`.
    pub(crate) fn fn_sort(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() || args.len() > 4 {
            return Err(FormulaError::Value);
        }
        let grid = self.eval_grid_or_error(&args[0], env, ctx, depth)?;
        let sort_index = self.arg_number(args, 1, 1.0, env, ctx, depth)?.trunc() as i64;
        let sort_order = self.arg_number(args, 2, 1.0, env, ctx, depth)?.trunc() as i64;
        if !matches!(sort_order, -1 | 1) {
            return Err(FormulaError::Value);
        }
        let ascending = sort_order == 1;
        let by_col = self.arg_bool(args, 3, env, ctx, depth)?;
        let key_limit = if by_col { grid.rows } else { grid.cols };
        if sort_index < 1 || (sort_index as usize) > key_limit {
            return Err(FormulaError::Value);
        }
        let key_slot = (sort_index as usize) - 1;
        let count = if by_col { grid.cols } else { grid.rows };
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by(|&a, &b| {
            let va = if by_col {
                grid.get(key_slot, a)
            } else {
                grid.get(a, key_slot)
            };
            let vb = if by_col {
                grid.get(key_slot, b)
            } else {
                grid.get(b, key_slot)
            };
            sort_key_cmp(va, vb, ascending)
        });
        Ok(Val::grid(if by_col {
            grid.take_cols_checked(ctx, &order)?
        } else {
            grid.take_rows_checked(ctx, &order)?
        }))
    }

    /// `SORTBY(array, by_array1, [sort_order1], ...)`.
    pub(crate) fn fn_sortby(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 {
            return Err(FormulaError::Value);
        }
        let grid = self.eval_grid_or_error(&args[0], env, ctx, depth)?;
        let rest = &args[1..];
        let mut key_specs = Vec::with_capacity(rest.len().div_ceil(2));
        let mut i = 0usize;
        let mut horizontal: Option<bool> = None;
        while i < rest.len() {
            let key_grid = self.eval_grid_or_error(&rest[i], env, ctx, depth)?;
            let order_val = if i + 1 < rest.len() {
                self.arg_number(rest, i + 1, 1.0, env, ctx, depth)?.trunc() as i64
            } else {
                1
            };
            if !matches!(order_val, -1 | 1) {
                return Err(FormulaError::Value);
            }
            let is_horiz = if key_grid.cols == 1 && key_grid.rows == grid.rows {
                false
            } else if key_grid.rows == 1 && key_grid.cols == grid.cols {
                true
            } else {
                return Err(FormulaError::Value);
            };
            if let Some(prev) = horizontal {
                if prev != is_horiz {
                    return Err(FormulaError::Value);
                }
            } else {
                horizontal = Some(is_horiz);
            }
            key_specs.push((key_grid, order_val == 1));
            i += 2;
        }
        let by_col = horizontal.unwrap_or(false);
        let count = if by_col { grid.cols } else { grid.rows };
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by(|&a, &b| {
            for (kg, asc) in &key_specs {
                let ord = sort_key_cmp(&kg.data[a], &kg.data[b], *asc);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            Ordering::Equal
        });
        Ok(Val::grid(if by_col {
            grid.take_cols_checked(ctx, &order)?
        } else {
            grid.take_rows_checked(ctx, &order)?
        }))
    }

    /// `UNIQUE(array, [by_col=FALSE], [exactly_once=FALSE])`.
    pub(crate) fn fn_unique(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let grid = self.eval_grid_or_error(&args[0], env, ctx, depth)?;
        let by_col = self.arg_bool(args, 1, env, ctx, depth)?;
        let exactly_once = self.arg_bool(args, 2, env, ctx, depth)?;
        let count = if by_col { grid.cols } else { grid.rows };

        let picks: Vec<usize> = if exactly_once {
            let mut seen = std::collections::HashMap::with_capacity(count);
            let mut counts = vec![0u32; count];
            for idx in 0..count {
                let key = LineView::new(&grid, idx, by_col);
                let first_idx = *seen.entry(key).or_insert(idx);
                counts[first_idx] = counts[first_idx].saturating_add(1);
            }
            (0..count).filter(|&idx| counts[idx] == 1).collect()
        } else {
            let mut seen = HashSet::with_capacity(count);
            (0..count)
                .filter(|&idx| seen.insert(LineView::new(&grid, idx, by_col)))
                .collect()
        };
        if picks.is_empty() {
            return Err(FormulaError::Calc);
        }
        Ok(Val::grid(if by_col {
            grid.take_cols_checked(ctx, &picks)?
        } else {
            grid.take_rows_checked(ctx, &picks)?
        }))
    }

    /// `FILTER(array, include, [if_empty])`.
    pub(crate) fn fn_filter(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let grid = self.eval_grid_or_error(&args[0], env, ctx, depth)?;
        let inc = self.eval_val(&args[1], env, ctx, depth + 1)?.into_grid()?;
        if let [V::Error(e)] = inc.data.as_slice() {
            return Err(*e);
        }

        let (by_col, count) = if inc.cols == 1 && inc.rows == grid.rows {
            (false, grid.rows)
        } else if inc.rows == 1 && inc.cols == grid.cols {
            (true, grid.cols)
        } else {
            return Err(FormulaError::Value);
        };

        let mut picks = Vec::with_capacity(count);
        for idx in 0..count {
            let keep = match &inc.data[idx] {
                V::Error(e) => return Err(*e),
                V::Boolean(b) => *b,
                V::Number(n) => *n != 0.0,
                V::Empty => false,
                V::Text(_) => return Err(FormulaError::Value),
            };
            if keep {
                picks.push(idx);
            }
        }
        if picks.is_empty() {
            return match args.get(2) {
                Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                    self.eval_val(e, env, ctx, depth + 1)
                }
                _ => Err(FormulaError::Calc),
            };
        }
        Ok(Val::grid(if by_col {
            grid.take_cols_checked(ctx, &picks)?
        } else {
            grid.take_rows_checked(ctx, &picks)?
        }))
    }
}
