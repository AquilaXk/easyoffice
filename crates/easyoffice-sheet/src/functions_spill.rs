//! Dynamic array spilling evaluators: `FILTER`, `SORT`, `SORTBY`, and `UNIQUE`.
//!
//! Implements OpenFormula / ECMA-376 dynamic array semantics with total element & heap budgets,
//! stable multi-key sorting (blanks ordered last in both ascending and descending modes,
//! error values ordered after booleans), and zero-allocation streaming hash deduplication
//! for `UNIQUE`.
//! Evaluates array ranges within sheet budget bounds and propagates errors cleanly.

use crate::array::{Env, Grid, Val};
use crate::array_eval::{single, ValResult};
use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError, SheetEngine};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Order of the kinds of value in a sort: numbers, texts, booleans, errors; blanks follow them all
/// in either direction.
fn kind_rank(v: &V) -> u8 {
    match v {
        V::Number(_) => 0,
        V::Text(_) => 1,
        V::Boolean(_) => 2,
        V::Error(_) => 3,
        V::Empty => 4,
    }
}

/// Compares two sort keys; blanks are last whatever the direction.
pub(crate) fn sort_key_cmp(a: &V, b: &V, ascending: bool) -> Ordering {
    let (ra, rb) = (kind_rank(a), kind_rank(b));
    if ra == 4 || rb == 4 {
        return ra.cmp(&rb);
    }
    let ord = if ra != rb {
        ra.cmp(&rb)
    } else {
        match (a, b) {
            (V::Error(x), V::Error(y)) => x.code().cmp(y.code()),
            _ => SheetEngine::compare_excel_values(a, b).unwrap_or(Ordering::Equal),
        }
    };
    if ascending {
        ord
    } else {
        ord.reverse()
    }
}

/// A value as a hash key: texts without case, numbers by their bits (zero without sign).
#[derive(Hash, PartialEq, Eq)]
pub(crate) enum CellKey {
    Number(u64),
    Boolean(bool),
    Text(String),
    Error(&'static str),
    Empty,
}

pub(crate) fn cell_key(v: &V) -> CellKey {
    match v {
        V::Number(n) => CellKey::Number(if *n == 0.0 { 0 } else { n.to_bits() }),
        V::Boolean(b) => CellKey::Boolean(*b),
        V::Text(s) => CellKey::Text(s.to_lowercase()),
        V::Error(e) => CellKey::Error(e.code()),
        V::Empty => CellKey::Empty,
    }
}

#[inline]
fn hash_cell<H: Hasher>(v: &V, state: &mut H) {
    match v {
        V::Number(n) => {
            state.write_u8(1);
            state.write_u64(if *n == 0.0 { 0 } else { n.to_bits() });
        }
        V::Boolean(b) => {
            state.write_u8(2);
            state.write_u8(u8::from(*b));
        }
        V::Text(s) => {
            state.write_u8(3);
            if s.is_ascii() {
                for &b in s.as_bytes() {
                    state.write_u32(u32::from(b.to_ascii_lowercase()));
                }
            } else {
                for lc in s.chars().flat_map(char::to_lowercase) {
                    state.write_u32(lc as u32);
                }
            }
            state.write_u32(u32::MAX);
        }
        V::Error(e) => {
            state.write_u8(4);
            state.write(e.code().as_bytes());
            state.write_u8(0);
        }
        V::Empty => state.write_u8(0),
    }
}

#[inline]
fn eq_cell(a: &V, b: &V) -> bool {
    match (a, b) {
        (V::Number(x), V::Number(y)) => (*x == 0.0 && *y == 0.0) || x.to_bits() == y.to_bits(),
        (V::Boolean(x), V::Boolean(y)) => x == y,
        (V::Text(x), V::Text(y)) => {
            if x.is_ascii() && y.is_ascii() {
                x.eq_ignore_ascii_case(y)
            } else {
                x.chars()
                    .flat_map(char::to_lowercase)
                    .eq(y.chars().flat_map(char::to_lowercase))
            }
        }
        (V::Error(x), V::Error(y)) => x.code() == y.code(),
        (V::Empty, V::Empty) => true,
        _ => false,
    }
}

/// Zero-allocation hash/equality cursor referencing one row or column inside `Grid`.
#[derive(Clone, Copy)]
struct LineKeyRef<'a> {
    grid: &'a Grid,
    index: usize,
    by_col: bool,
}

impl LineKeyRef<'_> {
    #[inline]
    fn line_len(&self) -> usize {
        if self.by_col {
            self.grid.rows
        } else {
            self.grid.cols
        }
    }

    #[inline]
    fn cell(&self, offset: usize) -> &V {
        if self.by_col {
            self.grid.get(offset, self.index)
        } else {
            self.grid.get(self.index, offset)
        }
    }
}

impl Hash for LineKeyRef<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let len = self.line_len();
        len.hash(state);
        for k in 0..len {
            hash_cell(self.cell(k), state);
        }
    }
}

impl PartialEq for LineKeyRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        let len = self.line_len();
        len == other.line_len() && (0..len).all(|k| eq_cell(self.cell(k), other.cell(k)))
    }
}

impl Eq for LineKeyRef<'_> {}

/// `1` or `-1`; anything else is `#VALUE!`.
fn sort_order(v: V) -> Result<bool, FormulaError> {
    match v.as_number() {
        Some(1.0) => Ok(true),
        Some(-1.0) => Ok(false),
        _ => Err(FormulaError::Value),
    }
}

fn truthy(v: &V) -> bool {
    match v {
        V::Boolean(b) => *b,
        V::Number(n) => *n != 0.0,
        _ => false,
    }
}

impl SheetEngine {
    /// Argument `i` as a single value (`default` when it is absent or left empty).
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

    fn arg_grid(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<std::sync::Arc<Grid>, FormulaError> {
        let grid = self.eval_val(&args[i], env, ctx, depth + 1)?.into_grid()?;
        match grid.data.as_slice() {
            [V::Error(e)] => Err(*e),
            _ => Ok(grid),
        }
    }

    /// `SORT(array, [sort_index], [sort_order], [by_col])`.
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
        let data = self.arg_grid(args, 0, env, ctx, depth)?;
        let index = self.arg_number(args, 1, 1.0, env, ctx, depth)?.trunc();
        let ascending = match args.get(2) {
            Some(Expr::Missing) | None => true,
            Some(_) => sort_order(self.arg_single(args, 2, None, env, ctx, depth)?)?,
        };
        let by_col = self.arg_bool(args, 3, env, ctx, depth)?;
        let (lines, width) = if by_col {
            (data.cols, data.rows)
        } else {
            (data.rows, data.cols)
        };
        if index < 1.0 || index > width as f64 {
            return Err(FormulaError::Value);
        }
        let key = index as usize - 1;
        let key_at = |line: usize| {
            if by_col {
                data.get(key, line)
            } else {
                data.get(line, key)
            }
        };
        let mut order: Vec<usize> = (0..lines).collect();
        order.sort_by(|&a, &b| sort_key_cmp(key_at(a), key_at(b), ascending));
        Ok(Val::grid(if by_col {
            data.take_cols_checked(ctx, &order)?
        } else {
            data.take_rows_checked(ctx, &order)?
        }))
    }

    /// `SORTBY(array, by_array1, [sort_order1], [by_array2, sort_order2], ...)`.
    pub(crate) fn fn_sortby(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        let n = args.len();
        if n < 2 || (n > 3 && n.is_multiple_of(2)) {
            return Err(FormulaError::Value);
        }
        let data = self.arg_grid(args, 0, env, ctx, depth)?;
        let mut keys: Vec<(std::sync::Arc<Grid>, bool)> = Vec::new();
        let mut by_col = false;
        let mut i = 1;
        while i < n {
            let key = self.arg_grid(args, i, env, ctx, depth)?;
            let ascending = match args.get(i + 1) {
                Some(Expr::Missing) | None => true,
                Some(_) => sort_order(self.arg_single(args, i + 1, None, env, ctx, depth)?)?,
            };
            if keys.is_empty() {
                by_col = !(key.cols == 1 && key.rows == data.rows);
            }
            let fits = if by_col {
                key.rows == 1 && key.cols == data.cols
            } else {
                key.cols == 1 && key.rows == data.rows
            };
            if !fits {
                return Err(FormulaError::Value);
            }
            keys.push((key, ascending));
            i += 2;
        }
        let lines = if by_col { data.cols } else { data.rows };
        let mut order: Vec<usize> = (0..lines).collect();
        order.sort_by(|&a, &b| {
            for (key, ascending) in &keys {
                let (x, y) = if by_col {
                    (key.get(0, a), key.get(0, b))
                } else {
                    (key.get(a, 0), key.get(b, 0))
                };
                let ord = sort_key_cmp(x, y, *ascending);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            Ordering::Equal
        });
        Ok(Val::grid(if by_col {
            data.take_cols_checked(ctx, &order)?
        } else {
            data.take_rows_checked(ctx, &order)?
        }))
    }

    /// `UNIQUE(array, [by_col], [exactly_once])`.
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
        let data = self.arg_grid(args, 0, env, ctx, depth)?;
        let by_col = self.arg_bool(args, 1, env, ctx, depth)?;
        let exactly_once = self.arg_bool(args, 2, env, ctx, depth)?;
        let lines = if by_col { data.cols } else { data.rows };
        let keep: Vec<usize> = if exactly_once {
            let mut first_idx: HashMap<LineKeyRef<'_>, usize> = HashMap::with_capacity(lines);
            let mut unique = vec![false; lines];
            for i in 0..lines {
                let key = LineKeyRef {
                    grid: &data,
                    index: i,
                    by_col,
                };
                match first_idx.entry(key) {
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(i);
                        unique[i] = true;
                    }
                    std::collections::hash_map::Entry::Occupied(e) => {
                        unique[*e.get()] = false;
                    }
                }
            }
            (0..lines).filter(|&i| unique[i]).collect()
        } else {
            let mut seen: HashSet<LineKeyRef<'_>> = HashSet::with_capacity(lines);
            (0..lines)
                .filter(|&i| {
                    seen.insert(LineKeyRef {
                        grid: &data,
                        index: i,
                        by_col,
                    })
                })
                .collect()
        };
        if keep.is_empty() {
            return Err(FormulaError::Calc);
        }
        Ok(Val::grid(if by_col {
            data.take_cols_checked(ctx, &keep)?
        } else {
            data.take_rows_checked(ctx, &keep)?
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
        let data = self.arg_grid(args, 0, env, ctx, depth)?;
        let include = self.eval_val(&args[1], env, ctx, depth + 1)?.into_grid()?;
        for v in &include.data {
            match v {
                V::Text(_) => return Err(FormulaError::Value),
                V::Error(e) => return Err(*e),
                _ => {}
            }
        }
        let by_rows = include.cols == 1 && include.rows == data.rows;
        let by_cols = include.rows == 1 && include.cols == data.cols;
        if !by_rows && !by_cols {
            return Err(FormulaError::Value);
        }
        let keep: Vec<usize> = include
            .data
            .iter()
            .enumerate()
            .filter(|(_, v)| truthy(v))
            .map(|(i, _)| i)
            .collect();
        if keep.is_empty() {
            return match args.get(2) {
                None => Err(FormulaError::Calc),
                Some(Expr::Missing) => Err(FormulaError::Calc),
                Some(fallback) => self.eval_val(fallback, env, ctx, depth + 1),
            };
        }
        Ok(Val::grid(if by_rows {
            data.take_rows_checked(ctx, &keep)?
        } else {
            data.take_cols_checked(ctx, &keep)?
        }))
    }
}
