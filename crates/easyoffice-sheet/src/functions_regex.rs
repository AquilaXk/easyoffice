//! Regular-expression dynamic array and text evaluators (`REGEXEXTRACT`, `REGEXREPLACE`, `REGEXTEST`).
//!
//! Uses bounded Thompson/DFA regex compilation (`MAX_PATTERN_BYTES`, `REGEX_SIZE_LIMIT`,
//! `REGEX_NEST_LIMIT`) guaranteeing linear-time matching without backtracking DoS, enforces
//! cell text and array size budgets early, and streams replacements (`occurrence == 0`, early
//! stop for positive `occurrence`, bounded tail ring for negative `occurrence`).

use crate::array::{Env, Grid, Val};
use crate::array_eval::ValResult;
use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError, SheetEngine};
use regex::{Captures, Regex, RegexBuilder};
use std::collections::VecDeque;

/// Compiled program size and lazy DFA cache limit per pattern, in bytes.
const REGEX_SIZE_LIMIT: usize = 1 << 20;
/// Maximum group nesting depth permitted in a regex pattern.
const REGEX_NEST_LIMIT: u32 = 64;
/// Maximum accepted regex pattern length in bytes.
const MAX_PATTERN_BYTES: usize = 4096;

fn new_regex(pattern: &str, case_insensitive: bool) -> Result<Regex, FormulaError> {
    if pattern.len() > MAX_PATTERN_BYTES {
        return Err(FormulaError::Value);
    }
    RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .nest_limit(REGEX_NEST_LIMIT)
        .build()
        .map_err(|_| FormulaError::Value)
}

fn push_expanded(
    out: &mut String,
    text: &str,
    tail: &mut usize,
    caps: &Captures<'_>,
    replacement: &str,
) -> Result<(), FormulaError> {
    let whole = caps.get(0).map_or(0..0, |m| m.range());
    out.push_str(&text[*tail..whole.start]);
    caps.expand(replacement, out);
    *tail = whole.end;
    if out.len() > SheetEngine::MAX_CELL_TEXT_CHARS * 4 {
        return Err(FormulaError::Value);
    }
    Ok(())
}

impl SheetEngine {
    fn get_string(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<String, FormulaError> {
        match self.arg_single(args, i, None, env, ctx, depth)? {
            V::Error(e) => Err(e),
            v => Ok(v.to_display_string()),
        }
    }

    fn get_case_insensitive(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<bool, FormulaError> {
        match self.arg_number(args, i, 0.0, env, ctx, depth)?.trunc() as i64 {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(FormulaError::Value),
        }
    }

    /// `REGEXEXTRACT(text, regular_expression, [return_mode], [case_sensitivity])`.
    pub(crate) fn fn_regexextract(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 4 {
            return Err(FormulaError::Value);
        }
        let text = self.get_string(args, 0, env, ctx, depth)?;
        let pattern = self.get_string(args, 1, env, ctx, depth)?;
        let return_mode = if args.len() >= 3 {
            self.arg_number(args, 2, 0.0, env, ctx, depth)?.trunc() as i64
        } else {
            0
        };
        if !(0..=2).contains(&return_mode) {
            return Err(FormulaError::Value);
        }
        let case_insensitive = self.get_case_insensitive(args, 3, env, ctx, depth)?;
        let re = new_regex(&pattern, case_insensitive)?;
        let row: Vec<V> = if return_mode == 1 {
            let max_cells =
                usize::try_from(crate::PackedCellCoordinate::MAX_COLS).unwrap_or(16_384);
            let mut out = Vec::new();
            for m in re.find_iter(&text) {
                if out.len() >= max_cells {
                    return Err(FormulaError::Spill);
                }
                out.push(V::Text(m.as_str().to_string()));
            }
            out
        } else if return_mode == 2 {
            match re.captures(&text) {
                None => vec![],
                Some(caps) => caps
                    .iter()
                    .skip(1)
                    .map(|g| V::Text(g.map_or("", |m| m.as_str()).to_string()))
                    .collect(),
            }
        } else {
            match re.find(&text) {
                None => vec![],
                Some(m) => vec![V::Text(m.as_str().to_string())],
            }
        };
        if row.is_empty() {
            return Err(FormulaError::Na);
        }
        let columns = row.len();
        Ok(Val::grid(Grid::from_rows_checked(ctx, 1, columns, row)?))
    }

    /// `REGEXREPLACE(text, regular_expression, replacement, [occurrence], [case_sensitivity])`.
    pub(crate) fn fn_regexreplace(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 3 || args.len() > 5 {
            return Err(FormulaError::Value);
        }
        let text = self.get_string(args, 0, env, ctx, depth)?;
        let pattern = self.get_string(args, 1, env, ctx, depth)?;
        let replacement = self.get_string(args, 2, env, ctx, depth)?;
        let occurrence = self.arg_number(args, 3, 0.0, env, ctx, depth)?.trunc() as i64;
        let case_insensitive = self.get_case_insensitive(args, 4, env, ctx, depth)?;
        let re = new_regex(&pattern, case_insensitive)?;
        let mut out = String::new();
        let mut tail = 0usize;
        if occurrence == 0 {
            for caps in re.captures_iter(&text) {
                push_expanded(&mut out, &text, &mut tail, &caps, &replacement)?;
            }
        } else if occurrence > 0 {
            let target = usize::try_from(occurrence - 1).unwrap_or(usize::MAX);
            if let Some(caps) = re.captures_iter(&text).nth(target) {
                push_expanded(&mut out, &text, &mut tail, &caps, &replacement)?;
            }
        } else {
            let need = usize::try_from(occurrence.unsigned_abs()).unwrap_or(usize::MAX);
            if need <= text.len() + 1 {
                let mut ring: VecDeque<Captures<'_>> = VecDeque::with_capacity(need.min(256));
                for caps in re.captures_iter(&text) {
                    if ring.len() == need {
                        ring.pop_front();
                    }
                    ring.push_back(caps);
                }
                if ring.len() == need {
                    if let Some(caps) = ring.front() {
                        push_expanded(&mut out, &text, &mut tail, caps, &replacement)?;
                    }
                }
            }
        }
        out.push_str(&text[tail..]);
        if out.chars().count() > Self::MAX_CELL_TEXT_CHARS {
            return Err(FormulaError::Value);
        }
        Ok(Val::scalar(V::Text(out)))
    }

    /// `REGEXTEST(text, regular_expression, [case_sensitivity])`.
    pub(crate) fn fn_regextest(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 3 {
            return Err(FormulaError::Value);
        }
        let text = self.get_string(args, 0, env, ctx, depth)?;
        let pattern = self.get_string(args, 1, env, ctx, depth)?;
        let case_insensitive = self.get_case_insensitive(args, 2, env, ctx, depth)?;
        let re = new_regex(&pattern, case_insensitive)?;
        Ok(Val::scalar(V::Boolean(re.is_match(&text))))
    }
}
