//! `TEXTSPLIT` and `ARRAYTOTEXT` evaluators per OpenFormula / ECMA-376 array-text semantics.
//!
//! Splits UTF-8 text directly via byte-span ranges without intermediate `Vec<char>` allocations,
//! bounding `text_chars * delimiter_count` work by [`MAX_SPLIT_WORK`] and enforcing grid/cell limits
//! fail-closed. `ARRAYTOTEXT` formats arrays directly into a single bounded output buffer.

use crate::array::{Env, Grid, Val};
use crate::array_eval::ValResult;
use crate::{EvalContext, EvaluatedCellValue as V, Expr, FormulaError, SheetEngine};
use core::fmt::Write as _;
use core::ops::Range;

/// Work cap on `character_count * delimiter_count` per `TEXTSPLIT` call.
const MAX_SPLIT_WORK: usize = 4_000_000;

/// Single-scalar case folding (`to_lowercase` when length-preserving 1-to-1) so positions in
/// folded comparison match UTF-8 `char` boundaries on the original `&str`.
#[inline]
fn fold_char(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        let mut lower = c.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(one), None) => one,
            _ => c,
        }
    }
}

/// If `delim` matches at the start of `hay`, returns the matched byte length in `hay`.
#[inline]
fn match_delim_at(hay: &str, delim: &str, case_insensitive: bool) -> Option<usize> {
    if !case_insensitive {
        return hay.starts_with(delim).then_some(delim.len());
    }
    if hay.is_ascii() && delim.is_ascii() {
        return hay
            .get(..delim.len())
            .filter(|prefix| prefix.eq_ignore_ascii_case(delim))
            .map(|_| delim.len());
    }
    let mut h_chars = hay.char_indices();
    for dc in delim.chars() {
        let (_, hc) = h_chars.next()?;
        if fold_char(hc) != fold_char(dc) {
            return None;
        }
    }
    Some(h_chars.next().map_or(hay.len(), |(idx, _)| idx))
}

/// Splits `slice = &full[span.clone()]` by the earliest occurrence of any non-empty delimiter,
/// returning UTF-8 byte ranges relative to `full`.
fn split_span_by_any(
    full: &str,
    span: Range<usize>,
    delims: &[&str],
    case_insensitive: bool,
) -> Vec<Range<usize>> {
    if delims.is_empty() {
        return vec![span];
    }
    let mut result = Vec::new();
    let mut seg_start = span.start;
    let mut pos = span.start;
    while pos <= span.end {
        let hay = &full[pos..span.end];
        let matched = delims
            .iter()
            .find_map(|d| match_delim_at(hay, d, case_insensitive));
        if let Some(d_bytes) = matched {
            result.push(seg_start..pos);
            pos += d_bytes;
            seg_start = pos;
            continue;
        }
        let Some(ch) = hay.chars().next() else {
            break;
        };
        pos += ch.len_utf8();
    }
    result.push(seg_start..span.end);
    result
}

fn get_string(v: V) -> Result<String, FormulaError> {
    match v {
        V::Error(e) => Err(e),
        other => Ok(other.to_display_string()),
    }
}

fn push_array_value(out: &mut String, node: &V, strict: bool) -> Result<(), FormulaError> {
    match node {
        V::Text(s) if strict => {
            out.push('"');
            for ch in s.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        }
        other => {
            let _ = write!(out, "{}", other.to_display_string());
        }
    }
    if out.len() > SheetEngine::MAX_CELL_TEXT_CHARS * 4 {
        return Err(FormulaError::Value);
    }
    Ok(())
}

impl SheetEngine {
    /// `=TEXTSPLIT(text, col_delimiter, [row_delimiter], [ignore_empty], [match_mode], [pad_with])`
    pub(crate) fn fn_textsplit(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.len() < 2 || args.len() > 6 {
            return Err(FormulaError::Value);
        }
        let text = get_string(self.arg_single(args, 0, None, env, ctx, depth)?)?;
        let col_delims = self.extract_delimiters(args, 1, env, ctx, depth)?;
        if col_delims.iter().any(String::is_empty) {
            return Err(FormulaError::Value);
        }
        let row_delims: Vec<String> = if args.len() >= 3 {
            self.extract_delimiters(args, 2, env, ctx, depth)?
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        if col_delims.is_empty() && row_delims.is_empty() {
            return Err(FormulaError::Value);
        }
        let ignore_empty = if args.len() >= 4 {
            self.arg_bool(args, 3, env, ctx, depth)?
        } else {
            false
        };
        let case_insensitive = if args.len() >= 5 {
            self.arg_number(args, 4, 0.0, env, ctx, depth)? != 0.0
        } else {
            false
        };
        let pad_with: Option<V> = if args.len() >= 6 {
            match args[5] {
                Expr::Missing => None,
                _ => match self.arg_single(args, 5, None, env, ctx, depth)? {
                    V::Empty => None,
                    v => Some(v),
                },
            }
        } else {
            None
        };
        let na_node = V::Error(FormulaError::Na);
        let pad_node = pad_with.as_ref().unwrap_or(&na_node);

        let text_chars = text.chars().count();
        let delim_count = col_delims.len() + row_delims.len();
        if text_chars.saturating_mul(delim_count) > MAX_SPLIT_WORK {
            return Err(FormulaError::Value);
        }
        ctx.charge_steps(text_chars.saturating_mul(delim_count) / 1024 + 1)?;

        let col_refs: Vec<&str> = col_delims.iter().map(String::as_str).collect();
        let row_refs: Vec<&str> = row_delims.iter().map(String::as_str).collect();
        let rows_of_cols: Vec<Vec<Range<usize>>> = if !row_refs.is_empty() {
            split_span_by_any(&text, 0..text.len(), &row_refs, case_insensitive)
                .into_iter()
                .filter_map(|row_span| {
                    if ignore_empty && row_span.is_empty() {
                        return None;
                    }
                    let mut cols = split_span_by_any(&text, row_span, &col_refs, case_insensitive);
                    if ignore_empty {
                        cols.retain(|s| !s.is_empty());
                    }
                    Some(cols)
                })
                .collect()
        } else {
            let mut cols = split_span_by_any(&text, 0..text.len(), &col_refs, case_insensitive);
            if ignore_empty {
                cols.retain(|s| !s.is_empty());
            }
            vec![cols]
        };

        if rows_of_cols.is_empty() || rows_of_cols.iter().all(Vec::is_empty) {
            return Err(FormulaError::Value);
        }
        let max_cols = rows_of_cols.iter().map(Vec::len).max().unwrap_or(0);
        let result =
            Grid::build_checked(
                ctx,
                rows_of_cols.len(),
                max_cols,
                |r, c| match rows_of_cols[r].get(c) {
                    Some(span) => V::Text(text[span.clone()].to_string()),
                    None => pad_node.clone(),
                },
            )?;
        Ok(Val::grid(result))
    }

    fn extract_delimiters(
        &self,
        args: &[Expr],
        i: usize,
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Vec<String>, FormulaError> {
        if matches!(args[i], Expr::Missing) {
            return Ok(Vec::new());
        }
        let grid = self.eval_val(&args[i], env, ctx, depth + 1)?.into_grid()?;
        let mut delims = Vec::new();
        for item in &grid.data {
            match item {
                V::Text(s) => delims.push(s.clone()),
                V::Number(_) => delims.push(item.to_display_string()),
                V::Empty => {}
                V::Error(e) if grid.data.len() == 1 => return Err(*e),
                _ => return Err(FormulaError::Value),
            }
        }
        Ok(delims)
    }

    /// `ARRAYTOTEXT(array, [format])`.
    pub(crate) fn fn_arraytotext(
        &self,
        args: &[Expr],
        env: &Env,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> ValResult {
        if args.is_empty() || args.len() > 2 {
            return Err(FormulaError::Value);
        }
        let format = if args.len() == 2 {
            self.arg_number(args, 1, 0.0, env, ctx, depth)?.floor() as i32
        } else {
            0
        };
        if format != 0 && format != 1 {
            return Err(FormulaError::Value);
        }
        let strict = format == 1;
        let array = self.eval_val(&args[0], env, ctx, depth + 1)?.into_grid()?;
        let mut result = String::new();
        if array.data.len() == 1 {
            if let V::Error(e) = array.get(0, 0) {
                return Err(*e);
            }
            push_array_value(&mut result, array.get(0, 0), strict)?;
        } else if strict {
            result.push('{');
            for r in 0..array.rows {
                if r > 0 {
                    result.push(';');
                }
                for c in 0..array.cols {
                    if c > 0 {
                        result.push(',');
                    }
                    push_array_value(&mut result, array.get(r, c), true)?;
                }
            }
            result.push('}');
        } else {
            for (idx, v) in array.data.iter().enumerate() {
                if idx > 0 {
                    result.push_str(", ");
                }
                push_array_value(&mut result, v, false)?;
            }
        }
        if result.chars().count() > Self::MAX_CELL_TEXT_CHARS {
            return Err(FormulaError::Value);
        }
        Ok(Val::scalar(V::Text(result)))
    }
}
