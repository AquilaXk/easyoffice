//! Reference-aware lookup and metadata functions per OASIS OpenFormula 1.3 §6.13–§6.14:
//! `LOOKUP`, `HYPERLINK`, `ISFORMULA`, `FORMULATEXT`, `ADDRESS`, and `AREAS`.
//!
//! `LOOKUP` reuses [`sorted_approx_binary_search`] with linear fallback on unsorted inputs.
//! `HYPERLINK` enforces safe URI schemes (`http`, `https`, `mailto`) or workbook-internal `#`
//! anchors, preserving friendly-name types and cell link handles across array/conditional wrappers.

use crate::array_class::expr_contains_valid_hyperlink;
use crate::functions_lookup::{
    check_lookup_arity, same_value_type, sorted_approx_binary_search, update_best_floor,
};
use crate::parser::{needs_sheet_quoting, strip_formula_prefix, strip_open_formula_prefix};
use crate::range_refs::StreamingRangeSpec;
use crate::{
    EvalContext, EvaluatedCellValue, Expr, FormulaError, PackedCellCoordinate, SheetEngine,
};
use easyoffice_formats::rich_document::{safe_link_target, MAX_LINK_CHARS};
use std::borrow::Cow;

type CellResult = Result<EvaluatedCellValue, FormulaError>;

/// Validates a spreadsheet hyperlink target against the safe-URI allowlist (`http`, `https`,
/// `mailto`) or a non-empty workbook-internal `#` jump target bounded by [`MAX_LINK_CHARS`].
fn validate_hyperlink_url(raw: &str) -> Result<String, FormulaError> {
    let trimmed = raw.trim();
    if let Some(safe) = safe_link_target(trimmed) {
        return Ok(safe.to_string());
    }
    if let Some(anchor) = trimmed.strip_prefix('#') {
        let valid_chars = !anchor.is_empty()
            && trimmed.chars().count() <= MAX_LINK_CHARS
            && !anchor
                .chars()
                .any(|c| c < ' ' || ('\u{7f}'..='\u{9f}').contains(&c));
        if valid_chars {
            return Ok(trimmed.to_string());
        }
    }
    Err(FormulaError::Value)
}

/// Formats a zero-based column index as uppercase A1 letters (`0 -> A`, `26 -> AA`).
fn push_col_letters(out: &mut String, mut col_zero: u32) {
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    loop {
        buf[len] = b'A' + ((col_zero % 26) as u8);
        len += 1;
        if col_zero < 26 {
            break;
        }
        col_zero = col_zero / 26 - 1;
    }
    for &b in buf[..len].iter().rev() {
        out.push(char::from(b));
    }
}

/// Linear view over a 1-D vector or outer row/column edge of a 2-D range.
struct LookupStrip<'a> {
    spec: &'a StreamingRangeSpec<'a>,
    len: usize,
    horizontal: bool,
    last_slice: bool,
}

impl<'a> LookupStrip<'a> {
    fn from_vector(spec: &'a StreamingRangeSpec<'a>) -> Result<Self, FormulaError> {
        let (_, _, _, rows, cols, _) = *spec;
        if rows != 1 && cols != 1 {
            return Err(FormulaError::Na);
        }
        Ok(Self {
            spec,
            len: rows.max(cols),
            horizontal: rows == 1 && cols > 1,
            last_slice: false,
        })
    }

    fn coords(&self, idx: usize) -> (usize, usize) {
        let (_, _, _, rows, cols, _) = *self.spec;
        match (self.horizontal, self.last_slice) {
            (false, false) => (idx, 0),
            (false, true) => (idx, cols - 1),
            (true, false) => (0, idx),
            (true, true) => (rows - 1, idx),
        }
    }
}

impl SheetEngine {
    pub(crate) fn eval_lookup_ref_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        match name {
            "LOOKUP" => self.eval_lookup_vector_or_array(args, ctx, depth),
            "HYPERLINK" => self.eval_hyperlink_call(args, ctx, depth),
            "ISFORMULA" => self.eval_formula_probe(true, args, ctx, depth),
            "FORMULATEXT" => self.eval_formula_probe(false, args, ctx, depth),
            "ADDRESS" => self.eval_address(args, ctx, depth),
            "AREAS" => self.eval_areas(args, ctx, depth),
            _ => Err(FormulaError::Name),
        }
    }

    fn eval_lookup_vector_or_array(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        check_lookup_arity(args, 2, 3)?;
        let needle = self.eval_arg_val(&args[0], ctx, depth)?;
        if let EvaluatedCellValue::Error(e) = needle {
            return Err(e);
        }

        if args.len() == 2 {
            let Some(spec) = self.extract_streaming_range_ctx(&args[1], ctx, depth)? else {
                let grid = self
                    .eval_val(&args[1], &crate::array::Env::default(), ctx, depth)?
                    .into_grid()?;
                let (rows, cols) = (grid.rows, grid.cols);
                if rows == 0 || cols == 0 {
                    return Err(FormulaError::Na);
                }
                let by_row = rows >= cols;
                let len = if by_row { rows } else { cols };
                let key_at = |i: usize| -> &EvaluatedCellValue {
                    if by_row {
                        grid.get(i, 0)
                    } else {
                        grid.get(0, i)
                    }
                };
                let res_at = |i: usize| -> &EvaluatedCellValue {
                    if by_row {
                        grid.get(i, cols - 1)
                    } else {
                        grid.get(rows - 1, i)
                    }
                };
                let hit =
                    match sorted_approx_binary_search(
                        len,
                        true,
                        &needle,
                        |i| Ok(key_at(i).clone()),
                    )? {
                        Ok(Some(idx)) => idx,
                        Ok(None) => return Err(FormulaError::Na),
                        Err(()) => {
                            let mut best: Option<(u32, EvaluatedCellValue)> = None;
                            for i in 0..len {
                                let k = key_at(i);
                                if same_value_type(k, &needle) {
                                    update_best_floor(&mut best, i as u32, k.clone(), &needle);
                                }
                            }
                            best.ok_or(FormulaError::Na)?.0 as usize
                        }
                    };
                return match res_at(hit) {
                    EvaluatedCellValue::Error(e) => Err(*e),
                    other => Ok(other.clone()),
                };
            };
            let (_, _, _, rows, cols, _) = spec;
            if rows == 0 || cols == 0 {
                return Err(FormulaError::Na);
            }
            let by_row = rows >= cols;
            let len = if by_row { rows } else { cols };
            let keys = LookupStrip {
                spec: &spec,
                len,
                horizontal: !by_row,
                last_slice: false,
            };
            let results = LookupStrip {
                spec: &spec,
                len,
                horizontal: !by_row,
                last_slice: true,
            };
            return self.resolve_lookup_strips(&needle, &keys, &results, ctx, depth);
        }

        let (Some(key_spec), Some(res_spec)) = (
            self.extract_streaming_range_ctx(&args[1], ctx, depth)?,
            self.extract_streaming_range_ctx(&args[2], ctx, depth)?,
        ) else {
            let key_arr = self.eval_range_vec(&args[1], ctx, depth)?;
            let res_arr = self.eval_range_vec(&args[2], ctx, depth)?;
            if key_arr.len() != res_arr.len() {
                return Err(FormulaError::Ref);
            }
            let hit = match sorted_approx_binary_search(key_arr.len(), true, &needle, |i| {
                Ok(key_arr[i].clone())
            })? {
                Ok(Some(idx)) => idx,
                Ok(None) => return Err(FormulaError::Na),
                Err(()) => {
                    let mut best: Option<(u32, EvaluatedCellValue)> = None;
                    for (i, k) in key_arr.iter().enumerate() {
                        if same_value_type(k, &needle) {
                            update_best_floor(&mut best, i as u32, k.clone(), &needle);
                        }
                    }
                    best.ok_or(FormulaError::Na)?.0 as usize
                }
            };
            return match &res_arr[hit] {
                EvaluatedCellValue::Error(e) => Err(*e),
                other => Ok(other.clone()),
            };
        };

        let keys = LookupStrip::from_vector(&key_spec)?;
        let results = LookupStrip::from_vector(&res_spec)?;
        if keys.len != results.len {
            return Err(FormulaError::Ref);
        }
        self.resolve_lookup_strips(&needle, &keys, &results, ctx, depth)
    }

    fn resolve_lookup_strips(
        &self,
        needle: &EvaluatedCellValue,
        keys: &LookupStrip<'_>,
        results: &LookupStrip<'_>,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        let read_key = |i: usize, c: &mut EvalContext<'_>| -> CellResult {
            let (dr, dc) = keys.coords(i);
            self.eval_streaming_cell_allow_error(keys.spec, dr, dc, c, depth)
        };
        let hit = match sorted_approx_binary_search(keys.len, true, needle, |i| read_key(i, ctx))? {
            Ok(Some(idx)) => idx,
            Ok(None) => return Err(FormulaError::Na),
            Err(()) => {
                let mut best: Option<(u32, EvaluatedCellValue)> = None;
                for i in 0..keys.len {
                    let k = read_key(i, ctx)?;
                    if same_value_type(&k, needle) {
                        update_best_floor(&mut best, i as u32, k, needle);
                    }
                }
                best.ok_or(FormulaError::Na)?.0 as usize
            }
        };
        let (rr, rc) = results.coords(hit);
        match self.eval_streaming_cell_allow_error(results.spec, rr, rc, ctx, depth)? {
            EvaluatedCellValue::Error(e) => Err(e),
            other => Ok(other),
        }
    }

    /// Evaluates `HYPERLINK(link_location, [friendly_name])` scalar outputs and records the
    /// validated target handle on `ctx`.
    pub(crate) fn eval_hyperlink_vals(
        target_res: CellResult,
        name_res: Option<CellResult>,
        ctx: &mut EvalContext<'_>,
    ) -> CellResult {
        let target_val = match target_res {
            Ok(v) => v,
            Err(e) => {
                ctx.last_hyperlink_id = ctx.record_hyperlink(Err(e));
                return Err(e);
            }
        };
        let raw_target = match target_val {
            EvaluatedCellValue::Error(e) => {
                ctx.last_hyperlink_id = ctx.record_hyperlink(Err(e));
                return Err(e);
            }
            EvaluatedCellValue::Empty => {
                ctx.last_hyperlink_id = ctx.record_hyperlink(Err(FormulaError::Value));
                return Err(FormulaError::Value);
            }
            other => other.to_display_string(),
        };
        let validated = match validate_hyperlink_url(&raw_target) {
            Ok(url) => url,
            Err(e) => {
                ctx.last_hyperlink_id = ctx.record_hyperlink(Err(e));
                return Err(e);
            }
        };
        ctx.last_hyperlink_id = ctx.record_hyperlink(Ok(validated.clone()));
        match name_res {
            None => Ok(EvaluatedCellValue::Text(validated)),
            Some(Ok(v)) => Ok(v),
            Some(Err(e)) => Err(e),
        }
    }

    fn eval_hyperlink_call(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        check_lookup_arity(args, 1, 2)?;
        let target_res = self.eval_arg_val(&args[0], ctx, depth);
        let name_res = match args.get(1) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                Some(self.eval_arg_val(e, ctx, depth))
            }
            _ => None,
        };
        Self::eval_hyperlink_vals(target_res, name_res, ctx)
    }

    /// Resolves the click-target URL of a scalar or spilled `HYPERLINK` formula cell on this sheet.
    pub(crate) fn hyperlink_address_ctx(
        &self,
        raw_formula: &str,
        r_off: usize,
        c_off: usize,
        ctx: &mut EvalContext<'_>,
    ) -> Option<Result<String, FormulaError>> {
        let trimmed = raw_formula.trim();
        let body = strip_formula_prefix(trimmed)
            .or_else(|| strip_open_formula_prefix(trimmed))?
            .trim();
        if body.is_empty() {
            return None;
        }
        let expr = match self.compile_formula(ctx.current_coord, body).entry {
            Some(Ok(expr)) => expr,
            _ => return None,
        };
        if !expr_contains_valid_hyperlink(&expr) {
            return None;
        }
        let saved_pool = ctx.link_targets.replace(Vec::new());
        let saved_link_id = ctx.last_hyperlink_id;
        ctx.last_hyperlink_id = 0;

        let handle = if crate::array_class::needs_array(&expr) {
            match self.eval_val(&expr, &crate::array::Env::default(), ctx, 0) {
                Ok(val) => match val.into_grid() {
                    Ok(grid) if r_off < grid.rows && c_off < grid.cols => {
                        grid.link_id(r_off, c_off)
                    }
                    _ => 0,
                },
                Err(_) => 0,
            }
        } else if r_off == 0 && c_off == 0 {
            let _ = self.eval_expr_ctx(&expr, ctx, 0);
            ctx.last_hyperlink_id
        } else {
            0
        };

        let pool = std::mem::replace(&mut ctx.link_targets, saved_pool);
        ctx.last_hyperlink_id = saved_link_id;
        if handle == 0 {
            return None;
        }
        pool.and_then(|vec| vec.get((handle as usize).saturating_sub(1)).cloned())
    }

    /// Implements `ISFORMULA(ref)` (`predicate = true`) and `FORMULATEXT(ref)` (`predicate = false`).
    fn eval_formula_probe(
        &self,
        predicate: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        check_lookup_arity(args, 1, 1)?;
        let ep = args[0].peeled();
        let (sheet_opt, range) = if let Expr::SpillRef(sp) = ep {
            self.spill_ref_range(sp.sheet.as_deref(), sp.coord, ctx, depth + 1)?
        } else {
            match self.extract_range_and_sheet_ctx(ep, ctx, depth)? {
                Some((s, r, false)) => (s, r),
                _ => return Err(FormulaError::Na),
            }
        };
        if Self::is_virtual_sheet(sheet_opt.as_deref()) {
            return Err(FormulaError::Na);
        }
        let target_sheet = match sheet_opt.as_deref() {
            None => self,
            Some(name) if crate::WorkbookEngine::is_same_sheet_identity(name, &self.name) => self,
            Some(name) => ctx
                .workbook
                .and_then(|wb| wb.sheet(name))
                .ok_or(FormulaError::Ref)?,
        };
        let top_left = PackedCellCoordinate::new(
            range.start.row().min(range.end.row()),
            range.start.col().min(range.end.col()),
        )
        .map_err(|_| FormulaError::Ref)?;
        let formula_text = if target_sheet.is_explicit_text(top_left) {
            None
        } else {
            target_sheet.cells.get(&top_left).and_then(|raw| {
                let trimmed = raw.trim();
                if trimmed.starts_with('=') {
                    Some(Cow::Borrowed(raw.trim_start()))
                } else {
                    strip_open_formula_prefix(trimmed).map(|body| Cow::Owned(format!("={body}")))
                }
            })
        };
        if predicate {
            return Ok(EvaluatedCellValue::Boolean(formula_text.is_some()));
        }
        formula_text
            .map(|t| EvaluatedCellValue::Text(t.into_owned()))
            .ok_or(FormulaError::Na)
    }

    /// `ADDRESS(row_num, column_num, [abs_num=1], [a1=TRUE], [sheet_text])` per OpenFormula 1.3.
    fn eval_address(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> CellResult {
        check_lookup_arity(args, 2, 5)?;
        let row = self.eval_arg_num(&args[0], ctx, depth)?.trunc();
        let col = self.eval_arg_num(&args[1], ctx, depth)?.trunc();
        if !(1.0..=f64::from(PackedCellCoordinate::MAX_ROWS)).contains(&row)
            || !(1.0..=f64::from(PackedCellCoordinate::MAX_COLS)).contains(&col)
        {
            return Err(FormulaError::Value);
        }
        let abs_num = match args.get(2) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                self.eval_arg_num(e, ctx, depth)?.trunc() as i64
            }
            _ => 1,
        };
        if !(1..=4).contains(&abs_num) {
            return Err(FormulaError::Value);
        }
        let a1_style = match args.get(3) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => self
                .eval_arg_val(e, ctx, depth)?
                .as_bool()
                .ok_or(FormulaError::Value)?,
            _ => true,
        };
        let sheet_prefix = match args.get(4) {
            Some(e) if !matches!(e.peeled(), Expr::Missing) => {
                let s = self.eval_arg_val(e, ctx, depth)?.to_display_string();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            }
            _ => None,
        };

        let abs_row = matches!(abs_num, 1 | 2);
        let abs_col = matches!(abs_num, 1 | 3);
        let r_int = row as u32;
        let c_int = col as u32;

        let mut out = String::with_capacity(32);
        if let Some(sheet) = sheet_prefix {
            if needs_sheet_quoting(&sheet) {
                out.push('\'');
                for ch in sheet.chars() {
                    if ch == '\'' {
                        out.push_str("''");
                    } else {
                        out.push(ch);
                    }
                }
                out.push('\'');
            } else {
                out.push_str(&sheet);
            }
            out.push('!');
        }
        use std::fmt::Write;
        if a1_style {
            if abs_col {
                out.push('$');
            }
            push_col_letters(&mut out, c_int - 1);
            if abs_row {
                out.push('$');
            }
            let _ = write!(out, "{r_int}");
        } else {
            out.push('R');
            if abs_row {
                let _ = write!(out, "{r_int}");
            } else {
                let _ = write!(out, "[{r_int}]");
            }
            out.push('C');
            if abs_col {
                let _ = write!(out, "{c_int}");
            } else {
                let _ = write!(out, "[{c_int}]");
            }
        }
        Ok(EvaluatedCellValue::Text(out))
    }

    /// `AREAS(reference)`: counts area regions in a reference (`1` for single rectangular area).
    fn eval_areas(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> CellResult {
        check_lookup_arity(args, 1, 1)?;
        match self.extract_range_and_sheet_ctx(&args[0], ctx, depth)? {
            Some(_) => Ok(EvaluatedCellValue::Number(1.0)),
            None => Err(FormulaError::Value),
        }
    }
}
