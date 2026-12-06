//! Core formula & cell expression evaluation for [`SheetEngine`], split from `lib.rs`.

use crate::array_class;
use crate::deadline;
use crate::expr::{BinaryOp, Expr};
use crate::types::{EvaluatedCellValue, FormulaError, PackedCellCoordinate};
use crate::{CellEval, EvalContext, SheetEngine};

impl SheetEngine {
    pub(crate) fn eval_coord_core(
        &self,
        coord: PackedCellCoordinate,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellEval {
        ctx.steps = ctx.steps.saturating_add(1);
        if ctx.steps & deadline::POLL_STEPS_MASK == 0 {
            ctx.poll_deadline();
        }
        if ctx.steps > Self::MAX_EVAL_STEPS {
            return CellEval::Owned(EvaluatedCellValue::Error(FormulaError::Value));
        }
        if depth > Self::MAX_RECURSION_DEPTH {
            return CellEval::Owned(EvaluatedCellValue::Error(FormulaError::Ref));
        }
        let sid = self.resolved_sheet_id();
        if let Some((o_sid, o_coord, ref o_val)) = ctx.cell_overlay {
            if o_sid == sid && o_coord == coord {
                return CellEval::Owned(o_val.clone());
            }
        }
        let r = coord.row() as usize;
        let c = coord.col() as usize;
        if r < Self::DENSE_ROWS && c < Self::DENSE_COLS {
            if let Some(&n) = self.dense_numbers.get((r << 4) | c) {
                if !n.is_nan() {
                    return CellEval::Owned(EvaluatedCellValue::Number(n));
                }
            }
        }
        let sid = self.resolved_sheet_id();
        // Only formula cells are ever memoized, so a hit needs no further lookups.
        if ctx.memo.contains_at(sid, coord) {
            return CellEval::Memoized;
        }
        let Some(compiled) = self.compiled_asts.get(&coord) else {
            return CellEval::Owned(match self.cells.get(&coord) {
                None => EvaluatedCellValue::Empty,
                Some(raw) => {
                    if !self.is_explicit_text(coord)
                        && crate::parser::strip_formula_prefix(raw)
                            .is_some_and(|s| s.trim().is_empty())
                    {
                        EvaluatedCellValue::Empty
                    } else if raw.len() > Self::MAX_CELL_TEXT_CHARS
                        && raw.chars().count() > Self::MAX_CELL_TEXT_CHARS
                    {
                        EvaluatedCellValue::Error(FormulaError::Value)
                    } else {
                        EvaluatedCellValue::Text(raw.clone())
                    }
                }
            });
        };
        let expr = match compiled {
            Ok(Expr::Number(n)) => return CellEval::Owned(EvaluatedCellValue::Number(*n)),
            Ok(Expr::Boolean(b)) => return CellEval::Owned(EvaluatedCellValue::Boolean(*b)),
            Err(e) => return CellEval::Owned(EvaluatedCellValue::Error(*e)),
            Ok(expr) => expr,
        };

        if !ctx.memo.visit_insert(sid, coord) {
            if let Some(seed) = crate::calc_options_runtime::iter_fallback(ctx, sid, coord) {
                return CellEval::Owned(seed);
            }
            ctx.circular = true;
            return CellEval::Owned(EvaluatedCellValue::Error(FormulaError::Cycle));
        }

        let prev_coord = ctx.current_coord;
        ctx.current_coord = Some(coord);
        let mut result = if !self.array_formulas.is_empty() && self.array_formulas.contains(&coord)
        {
            self.eval_array_formula(expr, Some(coord), ctx, depth + 1)
        } else {
            self.eval_expr_ctx(expr, ctx, depth + 1)
        };
        ctx.current_coord = prev_coord;
        if ctx.expired() {
            // The deadline passed inside this cell: its value may rest on an aborted cell.
            ctx.memo.visit_remove(sid, coord);
            return CellEval::Owned(EvaluatedCellValue::Error(FormulaError::Value));
        }
        result = crate::coercion::sanitize_evaluated_value(result);
        if let EvaluatedCellValue::Text(ref s) = result {
            if s.len() > Self::MAX_CELL_TEXT_CHARS && s.chars().count() > Self::MAX_CELL_TEXT_CHARS
            {
                result = EvaluatedCellValue::Error(FormulaError::Value);
            }
        }

        ctx.memo.visit_remove(sid, coord);
        ctx.memo.insert_at(sid, coord, result);
        if let Some(touched) = ctx.iter_touched.as_mut() {
            touched.push((sid, coord));
        }
        CellEval::Memoized
    }

    pub(crate) fn eval_raw_string_ctx(
        &self,
        raw: &str,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> EvaluatedCellValue {
        if raw.is_empty() {
            return EvaluatedCellValue::Empty;
        }
        let trimmed = raw.trim();
        let mut res = if let Some(formula_body) = crate::parser::strip_formula_prefix(trimmed)
            .or_else(|| crate::parser::strip_open_formula_prefix(trimmed))
        {
            let expr_src = formula_body.trim();
            if expr_src.is_empty() {
                return EvaluatedCellValue::Empty;
            }
            match self.compile_formula(ctx.current_coord, expr_src).entry {
                Some(Ok(expr)) if array_class::needs_array(&expr) => {
                    self.eval_array_formula(&expr, None, ctx, depth)
                }
                Some(Ok(expr)) => self.eval_expr_ctx(&expr, ctx, depth),
                Some(Err(e)) => EvaluatedCellValue::Error(e),
                None => EvaluatedCellValue::Empty,
            }
        } else if crate::coercion::is_valid_decimal_syntax(trimmed) {
            if let Some(num) = crate::coercion::parse_strict_number(trimmed) {
                EvaluatedCellValue::Number(num)
            } else {
                EvaluatedCellValue::Error(FormulaError::Num)
            }
        } else if trimmed.eq_ignore_ascii_case("TRUE") {
            EvaluatedCellValue::Boolean(true)
        } else if trimmed.eq_ignore_ascii_case("FALSE") {
            EvaluatedCellValue::Boolean(false)
        } else {
            EvaluatedCellValue::Text(raw.to_string())
        };
        res = crate::coercion::sanitize_evaluated_value(res);
        if let EvaluatedCellValue::Text(ref s) = res {
            if s.len() > Self::MAX_CELL_TEXT_CHARS && s.chars().count() > Self::MAX_CELL_TEXT_CHARS
            {
                res = EvaluatedCellValue::Error(FormulaError::Value);
            }
        }
        res
    }

    pub(crate) fn eval_expr_ctx(
        &self,
        expr: &Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> EvaluatedCellValue {
        ctx.steps = ctx.steps.saturating_add(1);
        if ctx.steps & deadline::POLL_STEPS_MASK == 0 {
            ctx.poll_deadline();
        }
        if ctx.steps > Self::MAX_EVAL_STEPS {
            return EvaluatedCellValue::Error(FormulaError::Value);
        }
        if depth > Self::MAX_RECURSION_DEPTH {
            return EvaluatedCellValue::Error(FormulaError::Ref);
        }
        let res = match expr {
            Expr::Missing => EvaluatedCellValue::Number(0.0),
            Expr::Blank => EvaluatedCellValue::Empty,
            Expr::Number(n) => EvaluatedCellValue::Number(*n),
            Expr::Text(s) => {
                if s.len() > Self::MAX_CELL_TEXT_CHARS
                    && s.chars().count() > Self::MAX_CELL_TEXT_CHARS
                {
                    EvaluatedCellValue::Error(FormulaError::Value)
                } else {
                    EvaluatedCellValue::Text(s.clone())
                }
            }
            Expr::Boolean(b) => EvaluatedCellValue::Boolean(*b),
            Expr::ErrorLiteral(e) => EvaluatedCellValue::Error(*e),
            Expr::Name(_) | Expr::Var(_) | Expr::Call(_) => {
                EvaluatedCellValue::Error(FormulaError::Name)
            }
            Expr::Array(lit) => lit
                .data
                .first()
                .cloned()
                .unwrap_or(EvaluatedCellValue::Empty),
            Expr::SpillRef(sp) => self.eval_sheet_coord(sp.sheet.as_deref(), sp.coord, ctx, depth),
            Expr::Shared(shared) => self.eval_expr_ctx(&shared.expr, ctx, depth),
            Expr::Cell(coord) => self.eval_coord_ctx(*coord, ctx, depth),
            Expr::SheetCell(sc) => self.eval_sheet_coord(Some(&sc.sheet), sc.coord, ctx, depth),
            Expr::Range(range) => {
                if range.start == range.end {
                    self.eval_coord_ctx(range.start, ctx, depth)
                } else {
                    EvaluatedCellValue::Error(FormulaError::Value)
                }
            }
            Expr::SheetRange(sr) => {
                let sheet = &sr.sheet;
                let range = sr.range;
                if !self.has_sheet_in_ctx(sheet, ctx) {
                    EvaluatedCellValue::Error(FormulaError::Ref)
                } else if range.start == range.end {
                    self.eval_sheet_coord(Some(sheet), range.start, ctx, depth)
                } else {
                    EvaluatedCellValue::Error(FormulaError::Value)
                }
            }
            Expr::SheetSpan(sp) => self.eval_sheet_span_scalar(sp, ctx, depth),
            Expr::UnaryPlus(inner) => self.eval_unary(inner, ctx, depth, |n| n),
            Expr::UnaryMinus(inner) => self.eval_unary(inner, ctx, depth, |n| -n),
            Expr::PostfixPercent(inner) => self.eval_unary(inner, ctx, depth, |n| n / 100.0),
            Expr::Binary { op, lhs, rhs } if !matches!(**lhs, Expr::Binary { .. }) => {
                // Single operator (no left-nested chain): evaluate both sides without a scratch Vec.
                let l_val = self.eval_expr_ctx(lhs, ctx, depth);
                if let EvaluatedCellValue::Error(e) = l_val {
                    return EvaluatedCellValue::Error(e);
                }
                let r_val = self.eval_expr_ctx(rhs, ctx, depth);
                if let EvaluatedCellValue::Error(e) = r_val {
                    return EvaluatedCellValue::Error(e);
                }
                Self::apply_binary_op(*op, l_val, r_val)
            }
            Expr::Binary { .. } => self.eval_binary_chain(expr, ctx, depth),
            Expr::FuncCall(f) => self.eval_func_call_expr(&f.name, &f.args, ctx, depth),
        };
        crate::coercion::sanitize_evaluated_value(res)
    }

    /// Unary operator / postfix percent: propagates errors, coerces to a number and maps it.
    fn eval_unary(
        &self,
        inner: &Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
        map: impl FnOnce(f64) -> f64,
    ) -> EvaluatedCellValue {
        let val = self.eval_expr_ctx(inner, ctx, depth);
        if let EvaluatedCellValue::Error(e) = val {
            return EvaluatedCellValue::Error(e);
        }
        match val.as_number() {
            Some(n) => EvaluatedCellValue::Number(map(n)),
            None => EvaluatedCellValue::Error(FormulaError::Value),
        }
    }

    /// Left-nested binary chains are folded iteratively (no recursion on long chains); the
    /// first 8 operators live on the stack so typical formulas never allocate.
    fn eval_binary_chain(
        &self,
        expr: &Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> EvaluatedCellValue {
        let mut inline: [Option<(BinaryOp, &Expr)>; 8] = [None; 8];
        let mut spill: Vec<(BinaryOp, &Expr)> = Vec::new();
        let mut count = 0usize;
        let mut cur = expr;
        while let Expr::Binary { op, lhs, rhs } = cur {
            if count < inline.len() {
                inline[count] = Some((*op, &**rhs));
            } else {
                spill.push((*op, &**rhs));
            }
            count += 1;
            cur = lhs;
        }
        let mut l_val = self.eval_expr_ctx(cur, ctx, depth);
        if let EvaluatedCellValue::Error(e) = l_val {
            return EvaluatedCellValue::Error(e);
        }
        for idx in (0..count).rev() {
            let (op, rhs) = if idx >= inline.len() {
                spill[idx - inline.len()]
            } else {
                inline[idx].expect("slot filled while walking the spine")
            };
            let r_val = self.eval_expr_ctx(rhs, ctx, depth);
            if let EvaluatedCellValue::Error(e) = r_val {
                return EvaluatedCellValue::Error(e);
            }
            l_val = Self::apply_binary_op(op, l_val, r_val);
            if let EvaluatedCellValue::Error(e) = l_val {
                return EvaluatedCellValue::Error(e);
            }
        }
        l_val
    }

    fn eval_func_call_expr(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> EvaluatedCellValue {
        match name {
            // Hot path: same semantics as the `IF` arm of the function table, without the
            // multi-stage name dispatch.
            "IF" if (2..=3).contains(&args.len()) => {
                let cond = self.eval_expr_ctx(&args[0], ctx, depth);
                if let EvaluatedCellValue::Error(e) = cond {
                    return EvaluatedCellValue::Error(e);
                }
                match cond.as_bool() {
                    None => EvaluatedCellValue::Error(FormulaError::Value),
                    Some(true) => self.eval_expr_ctx(&args[1], ctx, depth),
                    Some(false) if args.len() == 3 => self.eval_expr_ctx(&args[2], ctx, depth),
                    Some(false) => EvaluatedCellValue::Boolean(false),
                }
            }
            "SUM" | "AVERAGE" | "AVG" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "COUNTBLANK"
            | "PRODUCT" => {
                let res = if Self::args_have_sheet_span_candidate(args)
                    && self.args_have_true_sheet_span(args, ctx)
                {
                    self.eval_func_with_sheet_span(name, args, ctx, depth)
                } else {
                    self.eval_streaming_range_agg_ctx(name, args, ctx, depth)
                };
                match res {
                    Ok(v) => v,
                    Err(e) => EvaluatedCellValue::Error(e),
                }
            }
            _ => self.eval_func_ctx(name, args, ctx, depth),
        }
    }

    pub(crate) fn expand_args_ctx(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Vec<EvaluatedCellValue>, FormulaError> {
        let mut out = Vec::new();
        self.visit_args_streaming(args, ctx, depth, |v| {
            out.push(v);
            Ok(())
        })?;
        Ok(out)
    }

    pub(crate) fn values_match(a: &EvaluatedCellValue, b: &EvaluatedCellValue) -> bool {
        use EvaluatedCellValue as V;
        match (a, b) {
            (V::Number(na), V::Number(nb)) => na == nb,
            (V::Boolean(ba), V::Boolean(bb)) => ba == bb,
            (V::Text(sa), V::Text(sb)) if sa.is_ascii() && sb.is_ascii() => {
                sa.eq_ignore_ascii_case(sb)
            }
            (V::Text(sa), V::Text(sb)) => sa
                .chars()
                .flat_map(char::to_lowercase)
                .eq(sb.chars().flat_map(char::to_lowercase)),
            (V::Empty, V::Empty) => true,
            (V::Empty, V::Text(s)) | (V::Text(s), V::Empty) => s.is_empty(),
            _ => false,
        }
    }

    pub(crate) fn values_match_wildcard(
        cell: &EvaluatedCellValue,
        pattern: &EvaluatedCellValue,
    ) -> bool {
        if let (EvaluatedCellValue::Text(s), EvaluatedCellValue::Text(p)) = (cell, pattern) {
            crate::wildcard_match(s, p)
        } else {
            Self::values_match(cell, pattern)
        }
    }
}
