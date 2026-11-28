//! 시트 문맥 고밀도 압축기.
//!
//! Tian et al. (EMNLP 2024, "SpreadsheetLLM: Encoding Spreadsheets for Large Language Models")의
//! 구조 앵커 추출(시트·사용범위 경계), 밀도 판별(고밀도 TSV 격자 vs 희소 역색인),
//! 열 방향 연속 동형 수식 `{r}` 병합을 단일 평탄 정렬 파이프라인으로 구현한다.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::super::context::{SelectionContext, SheetCellInput, SheetContext};
use super::super::prompt::{escape_context_text, push_line_with_limit, push_omitted};
use super::super::types::{MAX_PROMPT_CONTEXT_BYTES, MAX_PROMPT_SHEET_CELLS};

const MAX_SHEET_COL: u32 = 16_384;
const MAX_SHEET_ROW: u32 = 1_048_576;
const MAX_DENSE_TSV_COLS: usize = 12;
const MIN_DENSE_OCCUPANCY_PCT: usize = 35;
const MIN_ISOMORPHIC_RUN: usize = 3;

fn col_to_index(letters: &str) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut col = 0u32;
    for b in letters.bytes() {
        let up = b.to_ascii_uppercase();
        if !up.is_ascii_uppercase() {
            return None;
        }
        col = col * 26 + u32::from(up - b'A' + 1);
    }
    (1..=MAX_SHEET_COL).contains(&col).then_some(col)
}

fn push_col_name(out: &mut String, mut col: u32) {
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    while col > 0 && len < buf.len() {
        buf[len] = b'A' + ((col - 1) % 26) as u8;
        len += 1;
        col = (col - 1) / 26;
    }
    buf[..len].reverse();
    for &b in &buf[..len] {
        out.push(char::from(b));
    }
}

fn col_name(col: u32) -> String {
    let mut buf = String::with_capacity(3);
    push_col_name(&mut buf, col);
    buf
}

/// A1 좌표를 1-based `(row, col)`로 해석한다(`$XFD$1048576` 상한 검증 포함).
pub(in crate::copilot) fn parse_cell_coord(coord: &str) -> Option<(u32, u32)> {
    let clean = coord.trim();
    let clean = clean.strip_prefix('$').unwrap_or(clean);
    let digit_at = clean.find(|c: char| c.is_ascii_digit())?;
    let (col_raw, row_part) = clean.split_at(digit_at);
    let col_str = col_raw.strip_suffix('$').unwrap_or(col_raw);
    let col = col_to_index(col_str)?;
    let row = row_part.parse::<u32>().ok()?;
    (1..=MAX_SHEET_ROW).contains(&row).then_some((row, col))
}

pub(in crate::copilot) fn parse_range_bounds(range: &str) -> Option<((u32, u32), (u32, u32))> {
    let trimmed = range.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (a, b) = trimmed.split_once(':').unwrap_or((trimmed, trimmed));
    let (r1, c1) = parse_cell_coord(a)?;
    let (r2, c2) = parse_cell_coord(b)?;
    Some(((r1.min(r2), c1.min(c2)), (r1.max(r2), c1.max(c2))))
}

/// 수식 문자열 내 상대 행 번호를 `base_row` 기준 `{r}`/`{r±k}` 표기로 치환한다.
fn normalize_row_formula(formula: &str, base_row: u32) -> String {
    let bytes = formula.as_bytes();
    let mut out = String::with_capacity(formula.len() + 8);
    let (mut i, mut in_q, mut in_sq, mut bracket_depth) = (0usize, false, false, 0usize);
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' && !in_sq {
            in_q = !in_q;
            out.push('"');
            i += 1;
        } else if b == b'\'' && !in_q {
            in_sq = !in_sq;
            out.push('\'');
            i += 1;
        } else if !in_q && !in_sq && b == b'[' {
            bracket_depth += 1;
            out.push('[');
            i += 1;
        } else if !in_q && !in_sq && b == b']' && bracket_depth > 0 {
            bracket_depth -= 1;
            out.push(']');
            i += 1;
        } else if !in_q && !in_sq && bracket_depth == 0 && b.is_ascii_alphabetic() {
            let prev_ok = i == 0
                || (bytes[i - 1] == b'$'
                    && (i == 1
                        || !(bytes[i - 2].is_ascii_alphanumeric()
                            || bytes[i - 2] == b'_'
                            || bytes[i - 2] == b'.')))
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'$'
                    || bytes[i - 1] == b'.');
            if !prev_ok {
                out.push(char::from(b));
                i += 1;
                continue;
            }
            let col_start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() && i - col_start < 3 {
                i += 1;
            }
            if i < bytes.len() && bytes[i].is_ascii_digit() {
                let row_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let next_ok = i == bytes.len()
                    || !(bytes[i].is_ascii_alphanumeric()
                        || matches!(bytes[i], b'_' | b'.' | b'!' | b'(' | b'$'));
                let col_str = std::str::from_utf8(&bytes[col_start..row_start]).unwrap_or("");
                let row_val = std::str::from_utf8(&bytes[row_start..i])
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok());
                if next_ok && col_to_index(col_str).is_some() {
                    if let Some(row) = row_val.filter(|&r| (1..=MAX_SHEET_ROW).contains(&r)) {
                        out.push_str(col_str);
                        let diff = i64::from(row) - i64::from(base_row);
                        if diff == 0 {
                            out.push_str("{r}");
                        } else if diff > 0 {
                            let _ = write!(out, "{{r+{diff}}}");
                        } else {
                            let _ = write!(out, "{{r{diff}}}");
                        }
                        continue;
                    }
                }
            }
            out.push_str(std::str::from_utf8(&bytes[col_start..i]).unwrap_or(""));
        } else if let Some(ch) = formula[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub(in crate::copilot) fn format_cell_display(raw: &str, value: &str) -> String {
    let raw_esc = escape_context_text(raw);
    let val_esc = escape_context_text(value);
    if raw_esc == val_esc || raw.is_empty() {
        val_esc.into_owned()
    } else if value.is_empty() {
        raw_esc.into_owned()
    } else {
        format!("{val_esc} ({raw_esc})")
    }
}

#[derive(Clone, Copy)]
struct IndexedCell {
    row: u32,
    col: u32,
    input_idx: usize,
    slot_id: usize,
}

fn detect_isomorphic_runs(sheet: &SheetContext, cells: &[IndexedCell]) -> (Vec<String>, Vec<bool>) {
    let mut by_col: Vec<IndexedCell> = cells.to_vec();
    by_col.sort_unstable_by_key(|c| (c.col, c.row, c.input_idx));
    let mut collapsed = vec![false; cells.len()];
    let mut notes = Vec::new();
    let mut run_start = 0usize;
    while run_start < by_col.len() {
        let head = by_col[run_start];
        let raw0 = sheet.cells[head.input_idx].raw.trim();
        if !raw0.starts_with('=') {
            run_start += 1;
            continue;
        }
        let template = normalize_row_formula(raw0, head.row);
        let mut run_end = run_start + 1;
        while run_end < by_col.len() {
            let (cur, prev) = (by_col[run_end], by_col[run_end - 1]);
            let raw_cur = sheet.cells[cur.input_idx].raw.trim();
            if cur.col != head.col
                || cur.row != prev.row + 1
                || !raw_cur.starts_with('=')
                || normalize_row_formula(raw_cur, cur.row) != template
            {
                break;
            }
            run_end += 1;
        }
        if run_end - run_start >= MIN_ISOMORPHIC_RUN {
            let col_label = col_name(head.col);
            let tail_row = by_col[run_end - 1].row;
            notes.push(format!(
                "동형수식: {col_label}{}:{col_label}{tail_row} => {}",
                head.row,
                escape_context_text(&template)
            ));
            for item in &by_col[run_start + 1..run_end] {
                collapsed[item.slot_id] = true;
            }
        }
        run_start = run_end;
    }
    (notes, collapsed)
}

fn cell_text(cell: &SheetCellInput, is_collapsed: bool) -> String {
    if is_collapsed && !cell.value.is_empty() {
        escape_context_text(&cell.value).into_owned()
    } else {
        format_cell_display(&cell.raw, &cell.value)
    }
}

fn emit_dense_tsv_grid(
    out: &mut String,
    sheet: &SheetContext,
    row_major: &[IndexedCell],
    cols: &[u32],
    collapsed: &[bool],
    emitted_coords: &mut BTreeSet<(u32, u32)>,
    budget: usize,
) -> usize {
    let mut header = String::with_capacity(4 + cols.len() * 4);
    header.push_str("열: ");
    for (idx, &col) in cols.iter().enumerate() {
        if idx > 0 {
            header.push('\t');
        }
        push_col_name(&mut header, col);
    }
    if !push_line_with_limit(out, &header, budget) {
        return 0;
    }

    let (mut shown, mut start) = (0usize, 0usize);
    let mut row_line = String::with_capacity(128);
    while start < row_major.len() {
        let cur_row = row_major[start].row;
        let mut end = start + 1;
        while end < row_major.len() && row_major[end].row == cur_row {
            end += 1;
        }
        row_line.clear();
        let _ = write!(row_line, "  [{cur_row}] ");
        let row_slice = &row_major[start..end];
        let mut col_cursor = 0usize;
        let mut last_non_empty_len = row_line.len();
        for &item in row_slice {
            while col_cursor < cols.len() && cols[col_cursor] < item.col {
                row_line.push('\t');
                col_cursor += 1;
            }
            if col_cursor < cols.len() && cols[col_cursor] == item.col {
                for ch in cell_text(&sheet.cells[item.input_idx], collapsed[item.slot_id]).chars() {
                    row_line.push(if matches!(ch, '\t' | '\r' | '\n') {
                        ' '
                    } else {
                        ch
                    });
                }
                last_non_empty_len = row_line.len();
                row_line.push('\t');
                col_cursor += 1;
            }
        }
        row_line.truncate(last_non_empty_len);
        if !push_line_with_limit(out, &row_line, budget) {
            break;
        }
        for &item in row_slice {
            emitted_coords.insert((item.row, item.col));
        }
        shown += row_slice.len();
        start = end;
    }
    shown
}

pub fn write_sheet_context(out: &mut String, sheet: &SheetContext, selection: &SelectionContext) {
    let mut coords = BTreeSet::new();
    write_sheet_context_with_budget(
        out,
        sheet,
        selection,
        false,
        &mut coords,
        MAX_PROMPT_CONTEXT_BYTES,
    );
}

pub fn write_sheet_context_with_budget(
    out: &mut String,
    sheet: &SheetContext,
    selection: &SelectionContext,
    separate_volatile: bool,
    emitted_coords: &mut BTreeSet<(u32, u32)>,
    budget: usize,
) {
    let sel_bounds = selection.range.as_deref().and_then(parse_range_bounds);
    let mut parsed: Vec<(u32, u32, usize)> = Vec::with_capacity(sheet.cells.len());
    let (mut min_r, mut max_r, mut min_c, mut max_c) = (u32::MAX, 0u32, u32::MAX, 0u32);
    for (idx, cell) in sheet.cells.iter().enumerate() {
        if let Some((r, c)) = parse_cell_coord(&cell.coord) {
            min_r = min_r.min(r);
            max_r = max_r.max(r);
            min_c = min_c.min(c);
            max_c = max_c.max(c);
            parsed.push((r, c, idx));
        }
    }
    let derived_range = if min_r <= max_r && min_c <= max_c {
        format!("{}{min_r}:{}{max_r}", col_name(min_c), col_name(max_c))
    } else {
        "-".to_string()
    };
    let used_range = sheet.used_range.as_deref().unwrap_or(&derived_range);
    let total_cells = sheet
        .total_cells
        .unwrap_or(sheet.cells.len())
        .max(sheet.cells.len());

    let mut summary = format!("시트: {}", escape_context_text(&sheet.name));
    if !sheet.sheet_tabs.is_empty() {
        let tabs: Vec<Cow<'_, str>> = sheet
            .sheet_tabs
            .iter()
            .map(|t| escape_context_text(t))
            .collect();
        let _ = write!(summary, " | 탭: {}", tabs.join(", "));
    }
    let _ = write!(
        summary,
        " | 사용범위: {} ({}칸)",
        escape_context_text(used_range),
        total_cells
    );
    push_line_with_limit(out, &summary, budget);

    if separate_volatile {
        parsed.sort_unstable_by_key(|&(r, c, idx)| (r, c, idx));
    } else {
        parsed.sort_unstable_by_key(|&(r, c, idx)| {
            let in_sel = sel_bounds.is_some_and(|((r1, c1), (r2, c2))| {
                (r1..=r2).contains(&r) && (c1..=c2).contains(&c)
            });
            (!in_sel, r, c, idx)
        });
    }
    let mut row_major: Vec<(u32, u32, usize)> =
        parsed.into_iter().take(MAX_PROMPT_SHEET_CELLS).collect();
    row_major.sort_unstable_by_key(|&(r, c, idx)| (r, c, idx));
    let mut row_dedup: Vec<IndexedCell> = Vec::with_capacity(row_major.len());
    for (row, col, input_idx) in row_major {
        if let Some(last) = row_dedup
            .last_mut()
            .filter(|l| l.row == row && l.col == col)
        {
            last.input_idx = input_idx;
        } else {
            let slot_id = row_dedup.len();
            row_dedup.push(IndexedCell {
                row,
                col,
                input_idx,
                slot_id,
            });
        }
    }

    let (iso_notes, collapsed) = detect_isomorphic_runs(sheet, &row_dedup);
    for note in &iso_notes {
        if !push_line_with_limit(out, note, budget) {
            break;
        }
    }

    let mut cols: Vec<u32> = row_dedup.iter().map(|c| c.col).collect();
    cols.sort_unstable();
    cols.dedup();
    let distinct_rows = row_dedup.chunk_by(|a, b| a.row == b.row).count();

    let use_tsv = distinct_rows > 0
        && !cols.is_empty()
        && cols.len() <= MAX_DENSE_TSV_COLS
        && row_dedup.len() * 100 >= distinct_rows * cols.len() * MIN_DENSE_OCCUPANCY_PCT;

    let shown = if use_tsv {
        emit_dense_tsv_grid(
            out,
            sheet,
            &row_dedup,
            &cols,
            &collapsed,
            emitted_coords,
            budget,
        )
    } else {
        if !separate_volatile {
            if let Some(((r1, c1), (r2, c2))) = sel_bounds {
                row_dedup.sort_unstable_by_key(|c| {
                    let in_sel = (r1..=r2).contains(&c.row) && (c1..=c2).contains(&c.col);
                    (!in_sel, c.row, c.col, c.input_idx)
                });
            }
        }
        let mut count = 0usize;
        for item in &row_dedup {
            let cell = &sheet.cells[item.input_idx];
            let display = cell_text(cell, collapsed[item.slot_id]);
            if !push_line_with_limit(
                out,
                &format!("  {}: {display}", escape_context_text(&cell.coord)),
                budget,
            ) {
                break;
            }
            emitted_coords.insert((item.row, item.col));
            count += 1;
        }
        count
    };
    push_omitted(out, total_cells.saturating_sub(shown), "칸");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet_from(coords: &[(&str, &str, &str)]) -> SheetContext {
        let cells = coords
            .iter()
            .map(|(c, r, v)| SheetCellInput {
                coord: (*c).into(),
                raw: (*r).into(),
                value: (*v).into(),
            })
            .collect();
        SheetContext {
            cells,
            ..SheetContext::default()
        }
    }

    #[test]
    fn coord_used_range_isomorphic_runs_and_sparse_fallback() {
        assert_eq!(parse_cell_coord("A1"), Some((1, 1)));
        assert_eq!(parse_cell_coord("A$1"), Some((1, 1)));
        assert_eq!(parse_cell_coord("$XFD$1048576"), Some((1_048_576, 16_384)));
        for bad in ["A0", "XFE1", "A1048577", "$$A1", "XFD$$1048576", ""] {
            assert_eq!(parse_cell_coord(bad), None);
        }
        assert_eq!(
            normalize_row_formula("=S1!A2+LOG10(B2)", 2),
            "=S1!A{r}+LOG10(B{r})"
        );

        let mut out = String::new();
        write_sheet_context(
            &mut out,
            &sheet_from(&[("B2", "1", "1"), ("D5", "2", "2")]),
            &SelectionContext::default(),
        );
        assert!(out.contains("사용범위: B2:D5 (2칸)"));

        let mut out_short = String::new();
        write_sheet_context(
            &mut out_short,
            &sheet_from(&[("A1", "=B1*2", "2"), ("A2", "=B2*2", "4")]),
            &SelectionContext::default(),
        );
        assert!(!out_short.contains("동형수식:"));

        let mut out_long = String::new();
        write_sheet_context(
            &mut out_long,
            &sheet_from(&[
                ("A2", "10", "10"),
                ("A3", "20", "20"),
                ("A4", "30", "30"),
                ("B2", "=$A2+A1+$C$1", "11"),
                ("B3", "=$A3+A2+$C$1", "21"),
                ("B4", "=$A4+A3+$C$1", "31"),
            ]),
            &SelectionContext::default(),
        );
        assert!(out_long.contains("동형수식: B2:B4 => =$A{r}+A{r-1}+$C$1"));
        assert!(out_long.contains("  [3] 20\t21\n") && !out_long.contains("21 (="));

        let wide: Vec<(String, &'static str, &'static str)> = (1..=13)
            .map(|c| (format!("{}1", col_name(c)), "x", "x"))
            .collect();
        let wide_refs: Vec<(&str, &str, &str)> =
            wide.iter().map(|(c, r, v)| (c.as_str(), *r, *v)).collect();
        let mut out_wide = String::new();
        write_sheet_context(
            &mut out_wide,
            &sheet_from(&wide_refs),
            &SelectionContext::default(),
        );
        assert!(!out_wide.contains("열: ") && out_wide.contains("  A1: x"));
    }

    #[test]
    fn dedup_before_isomorphic_external_refs_and_header_budget_guard() {
        assert_eq!(
            normalize_row_formula("=[Book.xlsx]Sheet1!A2+[B1.xlsx]Sheet1!C2+[B1]Sheet1!D2", 2),
            "=[Book.xlsx]Sheet1!A{r}+[B1.xlsx]Sheet1!C{r}+[B1]Sheet1!D{r}"
        );
        assert_eq!(
            normalize_row_formula("='Sheet 1'!$A2+$A$2+RATE1(B2)+ATAN2(C2,D2)", 2),
            "='Sheet 1'!$A{r}+$A$2+RATE1(B{r})+ATAN2(C{r},D{r})"
        );
        assert_eq!(normalize_row_formula("=A2$", 2), "=A2$");

        let mut out_dup = String::new();
        write_sheet_context(
            &mut out_dup,
            &sheet_from(&[
                ("B2", "=A2*2", "20"),
                ("B3", "=A3*9", "90"),
                ("B3", "=A3*2", "40"),
                ("B4", "=A4*2", "60"),
            ]),
            &SelectionContext::default(),
        );
        assert!(out_dup.contains("동형수식: B2:B4 => =A{r}*2"));
        assert!(!out_dup.contains("=A3*9"));
        assert!(out_dup.contains("  [3] 40\n") && !out_dup.contains("40 (="));

        let sheet = sheet_from(&[("A1", "1", "1"), ("B1", "2", "2")]);
        let cells = vec![
            IndexedCell {
                row: 1,
                col: 1,
                input_idx: 0,
                slot_id: 0,
            },
            IndexedCell {
                row: 1,
                col: 2,
                input_idx: 1,
                slot_id: 1,
            },
        ];
        let mut tiny_out = String::new();
        let mut coords = BTreeSet::new();
        let shown = emit_dense_tsv_grid(
            &mut tiny_out,
            &sheet,
            &cells,
            &[1, 2],
            &[false, false],
            &mut coords,
            4,
        );
        assert_eq!(shown, 0);
        assert!(tiny_out.is_empty());
        assert!(coords.is_empty());
    }
}
