//! Clean-room GFM pipe-table row splitter, delimiter verifier, and bounded row builder.

use super::inline::try_parse_md_inline_with_budget;
use crate::rich_table::join_cell_paragraphs;
use crate::{EasyOfficeError, TableCellLink};
use std::collections::HashMap;

/// Fail-Closed maximum columns in a single GFM pipe table.
pub(crate) const MAX_TABLE_COLS: usize = 1_024;
/// Fail-Closed cumulative cells (`rows * cols`) across tables in one document.
pub(crate) const MAX_TABLE_CELLS: usize = 500_000;

/// Fast pre-check: returns `true` only if `line` consists solely of GFM separator characters
/// (`|`, `:`, `-`, space, tab) and contains at least one `|` and `-`.
pub(super) fn looks_like_table_separator(line: &str) -> bool {
    let mut has_pipe = false;
    let mut has_dash = false;
    for b in line.bytes() {
        match b {
            b'|' => has_pipe = true,
            b'-' => has_dash = true,
            b':' | b' ' | b'\t' => {}
            _ => return false,
        }
    }
    has_pipe && has_dash
}

fn last_backtick_positions(bytes: &[u8]) -> Option<HashMap<u32, usize>> {
    if !bytes.contains(&b'`') {
        return None;
    }
    let mut last_bt = HashMap::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            last_bt.insert((i - start) as u32, start);
        } else {
            i += 1;
        }
    }
    Some(last_bt)
}

/// Splits a GFM pipe table row into trimmed raw cells, failing closed above `max_cols`.
pub(super) fn split_pipe_row_bounded(
    raw: &str,
    max_cols: usize,
) -> Result<Vec<String>, EasyOfficeError> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    let last_bt = last_backtick_positions(bytes);
    let mut i = usize::from(bytes.first() == Some(&b'|'));

    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_bt_len: Option<u32> = None;
    let mut ended_on_pipe = false;

    while i < bytes.len() {
        let b = bytes[i];
        ended_on_pipe = false;
        if b == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let run_len = (i - start) as u32;
            match in_bt_len {
                Some(open_len) if open_len == run_len => in_bt_len = None,
                None if last_bt
                    .as_ref()
                    .and_then(|m| m.get(&run_len))
                    .is_some_and(|&last_start| last_start >= i) =>
                {
                    in_bt_len = Some(run_len);
                }
                _ => {}
            }
            cur.push_str(&trimmed[start..i]);
            continue;
        }
        if in_bt_len.is_none() && b == b'\\' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'|' {
                cur.push('|');
                i += 2;
                continue;
            } else if next == b'\\' {
                cur.push_str("\\\\");
                i += 2;
                continue;
            }
        }
        if in_bt_len.is_none() && b == b'|' {
            if cells.len() >= max_cols {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "Markdown 표 열 수가 허용 상한({max_cols})을 초과했습니다."
                )));
            }
            cells.push(cur.trim().to_string());
            cur.clear();
            ended_on_pipe = true;
            i += 1;
            continue;
        }
        let ch = trimmed[i..].chars().next().expect("valid utf8 boundary");
        cur.push(ch);
        i += ch.len_utf8();
    }

    if !ended_on_pipe || !cur.is_empty() {
        if cells.len() >= max_cols {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "Markdown 표 열 수가 허용 상한({max_cols})을 초과했습니다."
            )));
        }
        cells.push(cur.trim().to_string());
    }

    Ok(cells)
}

/// Validates a GFM table separator line and returns its column count if valid.
/// Fails closed if a separator-shaped line exceeds [`MAX_TABLE_COLS`].
pub(super) fn parse_table_separator_cols(line: &str) -> Result<Option<usize>, EasyOfficeError> {
    if !looks_like_table_separator(line) {
        return Ok(None);
    }
    let cells = split_pipe_row_bounded(line, MAX_TABLE_COLS)?;
    if cells.is_empty() {
        return Ok(None);
    }
    for cell in &cells {
        let s = cell.trim();
        if s.is_empty() {
            return Ok(None);
        }
        let left_colon = s.starts_with(':');
        let right_colon = s.ends_with(':') && s.len() >= 2;
        let mid_start = usize::from(left_colon);
        let mid_end = s.len() - usize::from(right_colon);
        let mid = &s[mid_start..mid_end];
        if mid.is_empty() || !mid.bytes().all(|b| b == b'-') {
            return Ok(None);
        }
    }
    Ok(Some(cells.len()))
}

pub(super) fn append_table_row(
    row_idx: usize,
    raw_cells: &[String],
    col_count: usize,
    rows: &mut Vec<Vec<String>>,
    table_links: &mut Vec<TableCellLink>,
    links_remaining: &mut usize,
    total_table_cells: &mut usize,
) -> Result<(), EasyOfficeError> {
    *total_table_cells = total_table_cells.saturating_add(col_count);
    if *total_table_cells > MAX_TABLE_CELLS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "Markdown 표 총 셀 수가 허용 상한({MAX_TABLE_CELLS})을 초과했습니다."
        )));
    }
    let mut row = Vec::with_capacity(col_count);
    for c in 0..col_count {
        let raw = raw_cells.get(c).map(String::as_str).unwrap_or("");
        let runs = try_parse_md_inline_with_budget(raw, links_remaining)?;
        let (txt, spans) = join_cell_paragraphs(&[runs]);
        for (start, end, url) in spans {
            table_links.push(TableCellLink {
                row: row_idx as u32,
                col: c as u32,
                start,
                end,
                url,
            });
        }
        row.push(txt);
    }
    rows.push(row);
    Ok(())
}
