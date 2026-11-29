//! Clean-room CommonMark 0.31.2 + GFM Markdown block scanner and plain-text decoder.
//!
//! Single-pass line scanner supporting thematic breaks, ATX/Setext headings, fenced
//! and indented code blocks, GFM blockquotes (`<= 32` depth), ordered/unordered/GFM
//! task lists, GFM pipe tables, and CommonMark inline markup under Fail-Closed limits.

#[path = "rich_read_text/entities.rs"]
mod entities;
#[path = "rich_read_text/inline.rs"]
mod inline;
#[path = "rich_read_text/inline_syntax.rs"]
mod inline_syntax;
#[path = "rich_read_text/tables.rs"]
mod tables;
#[cfg(test)]
#[path = "rich_read_text/tests.rs"]
mod tests;

use self::inline::{try_parse_md_inline_with_budget, MAX_INLINE_BYTES, MAX_LINKS_PER_DOC};
use self::tables::{
    append_table_row, parse_table_separator_cols, split_pipe_row_bounded, MAX_TABLE_COLS,
};
use crate::{
    EasyOfficeError, RichBlock, RichListKind, RichListNumber, RichNumberEnclosure,
    RichNumberFormat, RichParagraph, RichRun, RichTable, TableCellLink,
};

/// Fail-Closed upper bound on Markdown or plain-text payload size (32 MiB).
pub(crate) const MAX_MARKDOWN_BYTES: usize = 32 * 1024 * 1024;
/// Fail-Closed upper bound on total lines scanned per document.
pub(crate) const MAX_MARKDOWN_LINES: usize = 500_000;
/// Fail-Closed upper bound on emitted rich blocks per document.
pub(crate) const MAX_MARKDOWN_BLOCKS: usize = 200_000;
/// Fail-Closed maximum blockquote nesting depth (`>` markers).
pub(crate) const MAX_QUOTE_DEPTH: usize = 32;
/// Fail-Closed maximum list nesting depth.
pub(crate) const MAX_LIST_DEPTH: usize = 32;

#[cfg(test)]
pub(crate) use self::inline::{parse_md_inline, try_parse_md_inline};

struct PendingPara {
    text: String,
    quote_depth: usize,
}

struct PendingListItem {
    kind: RichListKind,
    task_checked: bool,
    level: u8,
    list_number: Option<RichListNumber>,
    quote_depth: usize,
    text: String,
}

struct FenceBlock {
    ch: u8,
    len: usize,
    quote_depth: usize,
    text: String,
}

struct IndentedCode {
    quote_depth: usize,
    text: String,
    trailing_blanks: usize,
}

#[derive(Clone, Copy)]
struct ListOpen {
    kind: RichListKind,
    task_checked: bool,
    list_number: Option<RichListNumber>,
    content_start: usize,
}

/// Zero-copy CRLF/CR/LF line iterator with optional NUL replacement and line-count guard.
struct NormalizedLines<'a> {
    rest: &'a str,
    line_count: usize,
    first: bool,
}

impl<'a> NormalizedLines<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            rest: src,
            line_count: 0,
            first: true,
        }
    }

    fn next_line(&mut self) -> Result<Option<std::borrow::Cow<'a, str>>, EasyOfficeError> {
        if self.rest.is_empty() {
            return Ok(None);
        }
        self.line_count += 1;
        if self.line_count > MAX_MARKDOWN_LINES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "문서 줄 수가 허용 상한({MAX_MARKDOWN_LINES})을 초과했습니다."
            )));
        }
        let bytes = self.rest.as_bytes();
        let mut idx = 0usize;
        while idx < bytes.len() && bytes[idx] != b'\n' && bytes[idx] != b'\r' {
            idx += 1;
        }
        let mut line = &self.rest[..idx];
        if self.first {
            self.first = false;
            line = line.strip_prefix('\u{FEFF}').unwrap_or(line);
        }
        let advance = if idx < bytes.len() {
            if bytes[idx] == b'\r' && idx + 1 < bytes.len() && bytes[idx + 1] == b'\n' {
                idx + 2
            } else {
                idx + 1
            }
        } else {
            idx
        };
        self.rest = &self.rest[advance..];
        if line.contains('\0') {
            Ok(Some(std::borrow::Cow::Owned(
                line.replace('\0', "\u{FFFD}"),
            )))
        } else {
            Ok(Some(std::borrow::Cow::Borrowed(line)))
        }
    }
}

/// Reads plain UTF-8 text lines as unformatted document paragraphs under Fail-Closed bounds.
pub(crate) fn read_plain_text(text: &str) -> Result<Vec<RichBlock>, EasyOfficeError> {
    if text.len() > MAX_MARKDOWN_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: text.len(),
            max: MAX_MARKDOWN_BYTES,
        });
    }
    let mut blocks = Vec::new();
    let mut lines = NormalizedLines::new(text);
    while let Some(line) = lines.next_line()? {
        if line.trim().is_empty() {
            continue;
        }
        if blocks.len() >= MAX_MARKDOWN_BLOCKS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "문단 수가 허용 상한({MAX_MARKDOWN_BLOCKS})을 초과했습니다."
            )));
        }
        blocks.push(RichBlock::Paragraph(plain_paragraph(
            line.trim_end().to_string(),
            None,
        )));
    }
    Ok(blocks)
}

/// Reads CommonMark 0.31.2 + GFM Markdown text into structured rich document blocks.
pub(crate) fn read_markdown(text: &str) -> Result<Vec<RichBlock>, EasyOfficeError> {
    if text.len() > MAX_MARKDOWN_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: text.len(),
            max: MAX_MARKDOWN_BYTES,
        });
    }

    let mut scanner = NormalizedLines::new(text);
    let mut raw_lines: Vec<std::borrow::Cow<'_, str>> = Vec::new();
    while let Some(line) = scanner.next_line()? {
        raw_lines.push(line);
    }

    let mut blocks = Vec::new();
    let mut links_remaining = MAX_LINKS_PER_DOC;
    let mut total_table_cells = 0usize;

    let mut pending_para: Option<PendingPara> = None;
    let mut pending_list: Option<PendingListItem> = None;
    let mut in_fence: Option<FenceBlock> = None;
    let mut indented_code: Option<IndentedCode> = None;
    let mut list_indents: Vec<usize> = Vec::new();

    let mut idx = 0usize;
    while idx < raw_lines.len() {
        // 1. Inside an open fenced code block: strip only up to `fence.quote_depth` markers so
        // literal `>` inside code stays intact and dropping out of the blockquote closes the fence.
        if let Some(ref mut fence) = in_fence {
            let (fq_depth, fq_extra, fq_after) =
                strip_up_to_n_blockquote_markers(&raw_lines[idx], fence.quote_depth);
            if fq_depth < fence.quote_depth {
                let mut completed = in_fence.take().expect("fence present");
                if completed.text.ends_with('\n') {
                    completed.text.pop();
                }
                push_block(
                    &mut blocks,
                    RichBlock::Paragraph(plain_paragraph(
                        completed.text,
                        quote_indent(completed.quote_depth),
                    )),
                )?;
            } else if is_closing_fence(fq_extra, fq_after, fence.ch, fence.len) {
                let mut completed = in_fence.take().expect("fence present");
                if completed.text.ends_with('\n') {
                    completed.text.pop();
                }
                push_block(
                    &mut blocks,
                    RichBlock::Paragraph(plain_paragraph(
                        completed.text,
                        quote_indent(completed.quote_depth),
                    )),
                )?;
                idx += 1;
                continue;
            } else {
                if fence.text.len() + fq_extra + fq_after.len() + 1 > MAX_INLINE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "코드 블록 크기가 허용 상한({MAX_INLINE_BYTES} bytes)을 초과했습니다."
                    )));
                }
                for _ in 0..fq_extra {
                    fence.text.push(' ');
                }
                fence.text.push_str(fq_after);
                fence.text.push('\n');
                idx += 1;
                continue;
            }
        }

        let (quote_depth, extra_spaces, after_quote) = strip_blockquote_markers(&raw_lines[idx])?;

        // 2. Check Setext heading underline when a paragraph is open at the same quote depth.
        if let Some(ref para) = pending_para {
            if para.quote_depth == quote_depth {
                if let Some(level) = parse_setext_underline(extra_spaces, after_quote) {
                    let completed = pending_para.take().expect("pending para");
                    let runs = try_parse_md_inline_with_budget(
                        completed.text.trim(),
                        &mut links_remaining,
                    )?;
                    push_block(
                        &mut blocks,
                        RichBlock::Paragraph(RichParagraph {
                            runs,
                            heading_level: level,
                            left_indent_twips: quote_indent(completed.quote_depth),
                            ..RichParagraph::default()
                        }),
                    )?;
                    list_indents.clear();
                    idx += 1;
                    continue;
                }
            }
        }

        // 3. Blank line handling.
        if after_quote.trim().is_empty() {
            flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;
            flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
            if let Some(ref mut code) = indented_code {
                code.text.push('\n');
                code.trailing_blanks += 1;
            }
            idx += 1;
            continue;
        }

        let leading = extra_spaces + leading_columns(after_quote);

        // 4. Indented code block continuation/start (when outside pending paragraph/list).
        if let Some(ref mut code) = indented_code {
            if quote_depth == code.quote_depth && leading >= 4 {
                let (rem_spaces, body) =
                    strip_up_to_4_columns_with_extra(extra_spaces, after_quote);
                if code.text.len() + rem_spaces + body.len() + 1 > MAX_INLINE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "들여쓴 코드 블록 크기가 허용 상한({MAX_INLINE_BYTES} bytes)을 초과했습니다."
                    )));
                }
                code.trailing_blanks = 0;
                for _ in 0..rem_spaces {
                    code.text.push(' ');
                }
                code.text.push_str(body);
                code.text.push('\n');
                idx += 1;
                continue;
            } else {
                flush_indented_code(&mut indented_code, &mut blocks)?;
            }
        }

        // 5. Thematic break (`---`, `***`, `___`), emits no block per spec contract.
        if leading <= 3 && is_thematic_break(after_quote) {
            flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;
            flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
            list_indents.clear();
            idx += 1;
            continue;
        }

        // 6. Fenced code block opener.
        if leading <= 3 {
            if let Some((f_ch, f_len)) = parse_fence_open(after_quote) {
                flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;
                flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
                list_indents.clear();
                in_fence = Some(FenceBlock {
                    ch: f_ch,
                    len: f_len,
                    quote_depth,
                    text: String::new(),
                });
                idx += 1;
                continue;
            }
        }

        // 7. ATX heading (`#`..`######`).
        if leading <= 3 {
            if let Some((level, content)) = parse_atx_heading(after_quote) {
                flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;
                flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
                list_indents.clear();
                let runs = try_parse_md_inline_with_budget(content, &mut links_remaining)?;
                push_block(
                    &mut blocks,
                    RichBlock::Paragraph(RichParagraph {
                        runs,
                        heading_level: level,
                        left_indent_twips: quote_indent(quote_depth),
                        ..RichParagraph::default()
                    }),
                )?;
                idx += 1;
                continue;
            }
        }

        // 8. Bullet, ordered, or GFM task list item (including nested 2/4-space items inside lists).
        if leading <= 3 || !list_indents.is_empty() {
            if let Some(lm) = parse_list_marker(after_quote, leading) {
                flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;
                flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
                let level = update_list_indent_stack(&mut list_indents, leading)?;
                let content = &after_quote[lm.content_start..];
                pending_list = Some(PendingListItem {
                    kind: lm.kind,
                    task_checked: lm.task_checked,
                    level,
                    list_number: lm.list_number,
                    quote_depth,
                    text: content.trim_start_matches([' ', '\t']).to_string(),
                });
                idx += 1;
                continue;
            }
        }

        // 9. New indented code block (`>= 4` columns, cannot interrupt a paragraph or list item).
        if leading >= 4 && pending_para.is_none() && pending_list.is_none() {
            list_indents.clear();
            let (rem_spaces, body) = strip_up_to_4_columns_with_extra(extra_spaces, after_quote);
            if rem_spaces + body.len() + 1 > MAX_INLINE_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "들여쓴 코드 블록 크기가 허용 상한({MAX_INLINE_BYTES} bytes)을 초과했습니다."
                )));
            }
            let mut text = String::with_capacity(rem_spaces + body.len() + 1);
            for _ in 0..rem_spaces {
                text.push(' ');
            }
            text.push_str(body);
            text.push('\n');
            indented_code = Some(IndentedCode {
                quote_depth,
                text,
                trailing_blanks: 0,
            });
            idx += 1;
            continue;
        }

        // 10. GFM pipe table (validate separator row first so non-table pipe paragraphs never trip MAX_TABLE_COLS).
        if idx + 1 < raw_lines.len() && after_quote.contains('|') {
            let (next_q, _next_extra, next_after) = strip_blockquote_markers(&raw_lines[idx + 1])?;
            if next_q == quote_depth {
                if let Some(sep_cols) = parse_table_separator_cols(next_after)? {
                    if let Ok(header_cells) = split_pipe_row_bounded(after_quote, sep_cols) {
                        if header_cells.len() == sep_cols {
                            flush_pending_para(
                                &mut pending_para,
                                &mut blocks,
                                &mut links_remaining,
                            )?;
                            flush_pending_list(
                                &mut pending_list,
                                &mut blocks,
                                &mut links_remaining,
                            )?;
                            list_indents.clear();

                            let col_count = header_cells.len();
                            let mut rows: Vec<Vec<String>> = Vec::new();
                            let mut table_links: Vec<TableCellLink> = Vec::new();

                            append_table_row(
                                0,
                                &header_cells,
                                col_count,
                                &mut rows,
                                &mut table_links,
                                &mut links_remaining,
                                &mut total_table_cells,
                            )?;

                            idx += 2;
                            let mut row_idx = 1usize;
                            while idx < raw_lines.len() {
                                let (rq, rx, rafter) = strip_blockquote_markers(&raw_lines[idx])?;
                                if rq != quote_depth || rafter.trim().is_empty() {
                                    break;
                                }
                                let rlead = rx + leading_columns(rafter);
                                if rlead <= 3
                                    && (is_thematic_break(rafter)
                                        || parse_fence_open(rafter).is_some()
                                        || parse_atx_heading(rafter).is_some()
                                        || parse_list_marker(rafter, rlead).is_some())
                                {
                                    break;
                                }
                                if !rafter.contains('|') {
                                    break;
                                }
                                let body_cells = split_pipe_row_bounded(rafter, MAX_TABLE_COLS)?;
                                append_table_row(
                                    row_idx,
                                    &body_cells,
                                    col_count,
                                    &mut rows,
                                    &mut table_links,
                                    &mut links_remaining,
                                    &mut total_table_cells,
                                )?;
                                row_idx += 1;
                                idx += 1;
                            }

                            let mut table = RichTable::from(rows);
                            table.links = table_links;
                            push_block(&mut blocks, RichBlock::Table(table))?;
                            continue;
                        }
                    }
                }
            }
        }

        // 11. Lazy continuation of an active list item, or paragraph accumulation.
        if let Some(ref mut item) = pending_list {
            if item.quote_depth == quote_depth {
                if item.text.len() + after_quote.len() + 1 > MAX_INLINE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "목록 항목 텍스트 크기가 상한({MAX_INLINE_BYTES} bytes)을 초과했습니다."
                    )));
                }
                item.text.push('\n');
                item.text
                    .push_str(after_quote.trim_start_matches([' ', '\t']));
                idx += 1;
                continue;
            }
            flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
        }

        list_indents.clear();
        if let Some(ref mut para) = pending_para {
            if para.quote_depth != quote_depth {
                flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;
            }
        }
        match pending_para {
            Some(ref mut para) => {
                if para.text.len() + after_quote.len() + 1 > MAX_INLINE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "문단 텍스트 크기가 허용 상한({MAX_INLINE_BYTES} bytes)을 초과했습니다."
                    )));
                }
                para.text.push('\n');
                para.text.push_str(after_quote);
            }
            None => {
                pending_para = Some(PendingPara {
                    text: after_quote.to_string(),
                    quote_depth,
                });
            }
        }
        idx += 1;
    }

    if let Some(mut fence) = in_fence.take() {
        if fence.text.ends_with('\n') {
            fence.text.pop();
        }
        push_block(
            &mut blocks,
            RichBlock::Paragraph(plain_paragraph(fence.text, quote_indent(fence.quote_depth))),
        )?;
    }
    flush_indented_code(&mut indented_code, &mut blocks)?;
    flush_pending_list(&mut pending_list, &mut blocks, &mut links_remaining)?;
    flush_pending_para(&mut pending_para, &mut blocks, &mut links_remaining)?;

    Ok(blocks)
}

#[inline]
fn plain_paragraph(text: String, left_indent_twips: Option<u32>) -> RichParagraph {
    let runs = if text.is_empty() {
        Vec::new()
    } else {
        vec![RichRun {
            text,
            ..RichRun::default()
        }]
    };
    RichParagraph {
        runs,
        left_indent_twips,
        ..RichParagraph::default()
    }
}

#[inline]
fn quote_indent(depth: usize) -> Option<u32> {
    if depth == 0 {
        None
    } else {
        Some((depth.min(6) as u32) * 720)
    }
}

fn push_block(blocks: &mut Vec<RichBlock>, block: RichBlock) -> Result<(), EasyOfficeError> {
    if blocks.len() >= MAX_MARKDOWN_BLOCKS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "문서 블록 수가 허용 상한({MAX_MARKDOWN_BLOCKS})을 초과했습니다."
        )));
    }
    blocks.push(block);
    Ok(())
}

fn flush_pending_para(
    pending: &mut Option<PendingPara>,
    blocks: &mut Vec<RichBlock>,
    links_remaining: &mut usize,
) -> Result<(), EasyOfficeError> {
    let Some(para) = pending.take() else {
        return Ok(());
    };
    let trimmed = para.text.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let runs = try_parse_md_inline_with_budget(trimmed, links_remaining)?;
    push_block(
        blocks,
        RichBlock::Paragraph(RichParagraph {
            runs,
            left_indent_twips: quote_indent(para.quote_depth),
            ..RichParagraph::default()
        }),
    )
}

fn flush_pending_list(
    pending: &mut Option<PendingListItem>,
    blocks: &mut Vec<RichBlock>,
    links_remaining: &mut usize,
) -> Result<(), EasyOfficeError> {
    let Some(item) = pending.take() else {
        return Ok(());
    };
    let runs = try_parse_md_inline_with_budget(item.text.trim(), links_remaining)?;
    push_block(
        blocks,
        RichBlock::Paragraph(RichParagraph {
            runs,
            list: Some(item.kind),
            task_checked: item.task_checked,
            list_level: item.level,
            list_number: item.list_number,
            left_indent_twips: quote_indent(item.quote_depth),
            ..RichParagraph::default()
        }),
    )
}

fn flush_indented_code(
    pending: &mut Option<IndentedCode>,
    blocks: &mut Vec<RichBlock>,
) -> Result<(), EasyOfficeError> {
    let Some(mut code) = pending.take() else {
        return Ok(());
    };
    let mut drop_n = code.trailing_blanks;
    while drop_n > 0 && code.text.ends_with('\n') {
        code.text.pop();
        drop_n -= 1;
    }
    if code.text.ends_with('\n') {
        code.text.pop();
    }
    push_block(
        blocks,
        RichBlock::Paragraph(plain_paragraph(code.text, quote_indent(code.quote_depth))),
    )
}

#[inline]
fn strip_one_blockquote_marker(s: &str, extra_spaces: usize) -> Option<(usize, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut cols = extra_spaces;
    while i < bytes.len() && cols <= 3 && matches!(bytes[i], b' ' | b'\t') {
        if bytes[i] == b'\t' {
            let s_col = cols - extra_spaces;
            cols += 4 - (s_col % 4);
        } else {
            cols += 1;
        }
        i += 1;
    }
    if cols > 3 || i >= bytes.len() || bytes[i] != b'>' {
        return None;
    }
    let col_after_gt = cols + 1;
    i += 1;
    let mut next_extra = 0usize;
    if i < bytes.len() {
        if bytes[i] == b' ' {
            i += 1;
        } else if bytes[i] == b'\t' {
            let tab_w = 4 - (col_after_gt % 4);
            next_extra = tab_w.saturating_sub(1);
            i += 1;
        }
    }
    Some((next_extra, &s[i..]))
}

/// Strips CommonMark §5.1 blockquote markers `>` and enforces [`MAX_QUOTE_DEPTH`].
fn strip_blockquote_markers(mut s: &str) -> Result<(usize, usize, &str), EasyOfficeError> {
    let mut depth = 0usize;
    let mut extra_spaces = 0usize;
    while let Some((next_extra, rest)) = strip_one_blockquote_marker(s, extra_spaces) {
        depth += 1;
        if depth > MAX_QUOTE_DEPTH {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "인용문 중첩 깊이({depth})가 상한({MAX_QUOTE_DEPTH})을 초과했습니다."
            )));
        }
        extra_spaces = next_extra;
        s = rest;
    }
    Ok((depth, extra_spaces, s))
}

fn strip_up_to_n_blockquote_markers(mut s: &str, max_depth: usize) -> (usize, usize, &str) {
    let mut depth = 0usize;
    let mut extra_spaces = 0usize;
    while depth < max_depth {
        let Some((next_extra, rest)) = strip_one_blockquote_marker(s, extra_spaces) else {
            break;
        };
        depth += 1;
        extra_spaces = next_extra;
        s = rest;
    }
    (depth, extra_spaces, s)
}

#[inline]
fn leading_columns(s: &str) -> usize {
    let mut cols = 0usize;
    for b in s.bytes() {
        match b {
            b' ' => cols += 1,
            b'\t' => cols += 4 - (cols % 4),
            _ => break,
        }
    }
    cols
}

#[inline]
fn skip_leading_ws(s: &str) -> &str {
    s.trim_start_matches([' ', '\t'])
}

#[inline]
fn strip_up_to_4_columns_with_extra(extra: usize, s: &str) -> (usize, &str) {
    if extra >= 4 {
        return (extra - 4, s);
    }
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut cols = extra;
    let mut rem_spaces = 0usize;
    while i < bytes.len() && cols < 4 {
        match bytes[i] {
            b' ' => {
                cols += 1;
                i += 1;
            }
            b'\t' => {
                let s_col = cols - extra;
                let add = 4 - (s_col % 4);
                if cols + add > 4 {
                    rem_spaces = (cols + add) - 4;
                }
                cols += add;
                i += 1;
            }
            _ => break,
        }
    }
    (rem_spaces, &s[i..])
}

fn is_thematic_break(line: &str) -> bool {
    let trimmed = skip_leading_ws(line);
    let mut bytes = trimmed.bytes();
    let Some(marker) = bytes.next() else {
        return false;
    };
    if !matches!(marker, b'-' | b'*' | b'_') {
        return false;
    }
    let mut count = 1usize;
    for b in bytes {
        if b == marker {
            count += 1;
        } else if !matches!(b, b' ' | b'\t') {
            return false;
        }
    }
    count >= 3
}

fn parse_setext_underline(extra_spaces: usize, line: &str) -> Option<u8> {
    if extra_spaces + leading_columns(line) > 3 {
        return None;
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let marker = trimmed.as_bytes()[0];
    if !matches!(marker, b'=' | b'-') {
        return None;
    }
    if trimmed.bytes().all(|b| b == marker) {
        Some(if marker == b'=' { 1 } else { 2 })
    } else {
        None
    }
}

fn parse_fence_open(line: &str) -> Option<(u8, usize)> {
    let trimmed = skip_leading_ws(line);
    let bytes = trimmed.as_bytes();
    let first = *bytes.first()?;
    if !matches!(first, b'`' | b'~') {
        return None;
    }
    let mut len = 0usize;
    while len < bytes.len() && bytes[len] == first {
        len += 1;
    }
    if len < 3 {
        return None;
    }
    let info = &trimmed[len..];
    if first == b'`' && info.contains('`') {
        return None;
    }
    Some((first, len))
}

fn is_closing_fence(extra_spaces: usize, line: &str, ch: u8, open_len: usize) -> bool {
    if extra_spaces + leading_columns(line) > 3 {
        return false;
    }
    let trimmed = skip_leading_ws(line);
    let bytes = trimmed.as_bytes();
    let mut len = 0usize;
    while len < bytes.len() && bytes[len] == ch {
        len += 1;
    }
    if len < open_len {
        return false;
    }
    bytes[len..].iter().all(|b| matches!(b, b' ' | b'\t'))
}

fn parse_atx_heading(line: &str) -> Option<(u8, &str)> {
    let trimmed = skip_leading_ws(line);
    let bytes = trimmed.as_bytes();
    let mut level = 0usize;
    while level < bytes.len() && bytes[level] == b'#' {
        level += 1;
    }
    if !(1..=6).contains(&level) {
        return None;
    }
    if level < bytes.len() && !matches!(bytes[level], b' ' | b'\t') {
        return None;
    }
    let mut body = trimmed[level..].trim();
    let stripped_hashes = body.trim_end_matches('#');
    if stripped_hashes.is_empty() {
        body = "";
    } else if stripped_hashes.len() < body.len()
        && stripped_hashes
            .as_bytes()
            .last()
            .is_some_and(|b| matches!(b, b' ' | b'\t'))
    {
        body = stripped_hashes.trim_end();
    }
    Some((level as u8, body))
}

fn parse_list_marker(line: &str, leading_cols: usize) -> Option<ListOpen> {
    let bytes = line.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
        pos += 1;
    }
    let _ = leading_cols;
    let first = *bytes.get(pos)?;

    let (mut kind, mut list_number, after_marker) = if matches!(first, b'-' | b'*' | b'+') {
        let next = pos + 1;
        if next < bytes.len() && !matches!(bytes[next], b' ' | b'\t') {
            return None;
        }
        let body_start = if next < bytes.len() { next + 1 } else { next };
        (RichListKind::Bullet, None, body_start)
    } else if first.is_ascii_digit() {
        let mut d_end = pos;
        while d_end < bytes.len() && bytes[d_end].is_ascii_digit() {
            d_end += 1;
            if d_end - pos > 9 {
                return None;
            }
        }
        let delim = *bytes.get(d_end)?;
        if !matches!(delim, b'.' | b')') {
            return None;
        }
        let next = d_end + 1;
        if next < bytes.len() && !matches!(bytes[next], b' ' | b'\t') {
            return None;
        }
        let body_start = if next < bytes.len() { next + 1 } else { next };
        let number_style = (delim == b')').then_some(RichListNumber {
            format: RichNumberFormat::Decimal,
            enclosure: RichNumberEnclosure::RightParenthesis,
        });
        (RichListKind::Ordered, number_style, body_start)
    } else {
        return None;
    };

    let mut content_start = after_marker;
    while content_start < bytes.len() && matches!(bytes[content_start], b' ' | b'\t') {
        content_start += 1;
    }

    let mut task_checked = false;
    let rest = &line[content_start..];
    if let Some(mark_bytes) = rest.as_bytes().get(..3) {
        if mark_bytes[0] == b'['
            && matches!(mark_bytes[1], b' ' | b'x' | b'X')
            && mark_bytes[2] == b']'
            && (rest.len() == 3 || matches!(rest.as_bytes()[3], b' ' | b'\t'))
        {
            kind = RichListKind::Task;
            list_number = None;
            task_checked = mark_bytes[1] != b' ';
            content_start += if rest.len() > 3 { 4 } else { 3 };
        }
    }

    Some(ListOpen {
        kind,
        task_checked,
        list_number,
        content_start,
    })
}

fn update_list_indent_stack(
    indents: &mut Vec<usize>,
    leading: usize,
) -> Result<u8, EasyOfficeError> {
    if indents.is_empty() || leading > *indents.last().expect("checked non-empty") {
        if indents.len() >= MAX_LIST_DEPTH {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "목록 중첩 깊이({})가 상한({MAX_LIST_DEPTH})을 초과했습니다.",
                indents.len() + 1
            )));
        }
        indents.push(leading);
    } else {
        while indents.len() > 1 && *indents.last().expect("non-empty") > leading {
            indents.pop();
        }
        if indents.len() == 1 && indents[0] > leading {
            indents[0] = leading;
        }
    }
    Ok((indents.len().saturating_sub(1)).min(8) as u8)
}
