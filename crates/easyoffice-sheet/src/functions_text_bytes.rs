//! Double-byte text functions (`LENB`, `LEFTB`, `MIDB`, `RIGHTB`, `FINDB`, `SEARCHB`,
//! `REPLACEB`, `ASC`, `DBCS`, `JIS`) implementing OpenFormula 1.3 DBCS byte-offset rules.

use crate::byte_width::{
    char_bytes, slice_bytes, tail_from_byte_offset, text_bytes, to_full_width, to_half_width,
};
use crate::functions_lookup_text::{bounded_text, find_literal, search_wildcard_ctx};
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type CellResult = Result<EvaluatedCellValue, FormulaError>;

#[inline]
fn require_arity(args: &[Expr], min: usize, max: usize) -> Result<(), FormulaError> {
    if args.len() < min || args.len() > max {
        Err(FormulaError::Value)
    } else {
        Ok(())
    }
}

/// Evaluates an integer DBCS count or 1-based byte position (`>= min_allowed`).
/// Values above `usize::MAX` saturate to `usize::MAX` when valid (`>= min_allowed`).
fn eval_byte_index(
    sheet: &SheetEngine,
    arg: &Expr,
    ctx: &mut EvalContext<'_>,
    depth: usize,
    min_allowed: i64,
) -> Result<usize, FormulaError> {
    let raw = sheet
        .eval_arg_val(arg, ctx, depth)?
        .as_number()
        .ok_or(FormulaError::Value)?;
    if !raw.is_finite() {
        return Err(FormulaError::Num);
    }
    let truncated = raw.trunc();
    if truncated < min_allowed as f64 {
        return Err(FormulaError::Value);
    }
    if truncated >= usize::MAX as f64 {
        Ok(usize::MAX)
    } else {
        Ok(truncated as usize)
    }
}

/// Runs `FINDB` (`wildcard = false`) or `SEARCHB` (`wildcard = true`) using DBCS byte offsets.
fn dbcs_find(
    sheet: &SheetEngine,
    args: &[Expr],
    ctx: &mut EvalContext<'_>,
    depth: usize,
    wildcard: bool,
) -> CellResult {
    require_arity(args, 2, 3)?;
    let needle = sheet.text_arg(&args[0], ctx, depth)?;
    let hay = sheet.text_arg(&args[1], ctx, depth)?;
    let start_byte = if args.len() == 3 {
        eval_byte_index(sheet, &args[2], ctx, depth, 1)?
    } else {
        1
    };

    let total = text_bytes(&hay);
    let from = start_byte - 1;
    if from > total {
        return Err(FormulaError::Value);
    }
    if needle.is_empty() {
        return Ok(EvaluatedCellValue::Number(start_byte as f64));
    }

    let Some((skipped_bytes, tail)) = tail_from_byte_offset(&hay, from) else {
        return Err(FormulaError::Value);
    };
    let char_match = if wildcard {
        search_wildcard_ctx(&needle, tail, 1, Some(ctx))?
    } else {
        find_literal(&needle, tail, 1)?
    };
    let char_pos_1based = char_match
        .as_number()
        .map(|v| v as usize)
        .ok_or(FormulaError::Value)?;
    let prefix_bytes: usize = tail
        .chars()
        .take(char_pos_1based.saturating_sub(1))
        .map(char_bytes)
        .sum();

    Ok(EvaluatedCellValue::Number(
        (skipped_bytes + prefix_bytes + 1) as f64,
    ))
}

impl SheetEngine {
    /// Evaluates East Asian byte-count and full/half-width text functions.
    pub(crate) fn eval_text_bytes_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        match name {
            "LENB" | "ASC" | "DBCS" | "JIS" => {
                require_arity(args, 1, 1)?;
                let text = self.text_arg(&args[0], ctx, depth)?;
                match name {
                    "LENB" => Ok(EvaluatedCellValue::Number(text_bytes(&text) as f64)),
                    "ASC" => bounded_text(to_half_width(&text)),
                    _ => bounded_text(to_full_width(&text)),
                }
            }
            "LEFTB" | "RIGHTB" => {
                require_arity(args, 1, 2)?;
                let text = self.text_arg(&args[0], ctx, depth)?;
                let count = if args.len() == 2 {
                    eval_byte_index(self, &args[1], ctx, depth, 0)?
                } else {
                    1
                };
                if count == 0 {
                    return bounded_text(String::new());
                }
                if name == "LEFTB" {
                    bounded_text(slice_bytes(&text, 0, count))
                } else {
                    let total = text_bytes(&text);
                    bounded_text(slice_bytes(&text, total.saturating_sub(count), total))
                }
            }
            "MIDB" => {
                require_arity(args, 3, 3)?;
                let text = self.text_arg(&args[0], ctx, depth)?;
                let start_byte = eval_byte_index(self, &args[1], ctx, depth, 1)?;
                let count = eval_byte_index(self, &args[2], ctx, depth, 0)?;
                let from = start_byte - 1;
                bounded_text(slice_bytes(&text, from, from.saturating_add(count)))
            }
            "REPLACEB" => {
                require_arity(args, 4, 4)?;
                let old_text = self.text_arg(&args[0], ctx, depth)?;
                let start_byte = eval_byte_index(self, &args[1], ctx, depth, 1)?;
                let count = eval_byte_index(self, &args[2], ctx, depth, 0)?;
                let new_text = self.text_arg(&args[3], ctx, depth)?;

                let from = start_byte - 1;
                let total = text_bytes(&old_text);
                let mut out = slice_bytes(&old_text, 0, from);
                if out.chars().count().saturating_add(new_text.chars().count())
                    > Self::MAX_CELL_TEXT_CHARS
                {
                    return Err(FormulaError::Value);
                }
                out.push_str(&new_text);
                let tail = slice_bytes(&old_text, from.saturating_add(count), total);
                if out.chars().count().saturating_add(tail.chars().count())
                    > Self::MAX_CELL_TEXT_CHARS
                {
                    return Err(FormulaError::Value);
                }
                out.push_str(&tail);
                bounded_text(out)
            }
            "FINDB" => dbcs_find(self, args, ctx, depth, false),
            "SEARCHB" => dbcs_find(self, args, ctx, depth, true),
            _ => Err(FormulaError::Name),
        }
    }
}
