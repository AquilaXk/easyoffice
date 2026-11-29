//! Streaming ECMA-376 SpreadsheetML worksheet parser (`xl/worksheets/sheet*.xml`, `§18.3`).
//!
//! Decodes cell values, shared/array formulas, inline strings, phonetic metadata, styles, column
//! widths, row heights, merged cells, outlines, auto-filters, page setup, and protection from a
//! single pull-event pass while enforcing workbook-wide decoded byte budgets (`DecodeBudget`).

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

use crate::decode_budget::DecodeBudget;
use crate::rtf_xml_helpers::parse_a1_zero_based;
use crate::sheet_styling::sheet_view::{push_level, Outline, MAX_OUTLINE_ROWS};
use crate::sheet_styling::xlsx_filter::FilterScan;
use crate::sheet_styling::xlsx_layout::{add_run, parse_merge, MAX_MERGES};
use crate::sheet_styling::xlsx_page::PageScan;
use crate::sheet_styling::xlsx_phonetic::PhoneticScan;
pub(crate) use crate::sheet_styling::xlsx_phonetic::{
    decode_xlsx_escapes, read_shared_strings, SharedStrings,
};
use crate::sheet_styling::xlsx_protect::ProtectScan;
use crate::sheet_styling::xlsx_styles::{xlsx_width_to_px, XfStyles};
use crate::sheet_styling::xlsx_view::{level_attr, ThemeTab, ViewScan, LAST_COL};
use crate::sheet_styling::{run_total, CellStyle, SheetStyling, MAX_HIDDEN_ROWS, MAX_STYLED_CELLS};
use crate::xml_stream::{unescape_cow, Attrs, XmlEvent, XmlReader};
use crate::{EasyOfficeError, OoxmlCodec};

const CELL_BUDGET_WHAT: &str = "XLSX 셀 텍스트";

#[inline]
fn plain_name(name: &str) -> &str {
    name.strip_prefix("eo:").unwrap_or(name)
}

#[inline]
fn attrs_flag(attrs: &Attrs<'_>, name: &str) -> bool {
    attrs
        .iter_raw()
        .any(|(n, v)| plain_name(n) == name && matches!(v.trim(), "1" | "true"))
}

#[inline]
fn append_cow<'a>(dst: &mut Cow<'a, str>, chunk: Cow<'a, str>) {
    if dst.is_empty() {
        *dst = chunk;
    } else {
        dst.to_mut().push_str(&chunk);
    }
}

/// Decoded worksheet cell list and optional styling/hyperlink/tab metadata.
pub(crate) struct WorksheetScan {
    pub(crate) cells: Vec<(u32, u32, String)>,
    pub(crate) styling: SheetStyling,
    pub(crate) tab_theme: Option<ThemeTab>,
    pub(crate) tab_indexed: Option<usize>,
    pub(crate) link_styled: Vec<(u32, u32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextTarget {
    None,
    Formula,
    Value,
    InlineText,
}

struct PendingFormula<'a> {
    shared: bool,
    index: Option<u32>,
    body: Cow<'a, str>,
    array_ref: Option<Cow<'a, str>>,
    has_cm: bool,
}

struct OpenCell<'a> {
    pos: (u32, u32),
    cell_type: Cow<'a, str>,
    formula: Option<PendingFormula<'a>>,
    value: Option<Cow<'a, str>>,
    inline: Cow<'a, str>,
    phonetic: Option<Box<PhoneticScan>>,
    has_inline: bool,
    has_cm: bool,
    phonetic_depth: usize,
    target: TextTarget,
}

/// Resolves zero-based coordinates from explicit `row`/`col`, A1 `r` attribute, or sequential cursor
/// per ECMA-376 `§18.3.1.4` (optional `r`).
fn resolve_cell_pos(
    row: Option<&str>,
    col: Option<&str>,
    a1: Option<&str>,
    follow: (u32, u32),
) -> Result<(u32, u32), EasyOfficeError> {
    if let (Some(r), Some(c)) = (
        row.and_then(|v| v.parse::<u32>().ok()),
        col.and_then(|v| v.parse::<u32>().ok()),
    ) {
        if r >= OoxmlCodec::MAX_XLSX_ROWS || c >= OoxmlCodec::MAX_XLSX_COLS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "XLSX 셀 좌표가 ECMA-376 허용 범위를 초과했습니다.".to_string(),
            ));
        }
        return Ok((r, c));
    }
    match a1 {
        Some(a1) => parse_a1_zero_based(a1).ok_or_else(|| {
            EasyOfficeError::ResourceBudgetExceeded(
                "XLSX A1 셀 참조가 ECMA-376 허용 범위를 초과했거나 잘못되었습니다.".to_string(),
            )
        }),
        None if follow.0 >= OoxmlCodec::MAX_XLSX_ROWS || follow.1 >= OoxmlCodec::MAX_XLSX_COLS => {
            Err(EasyOfficeError::ResourceBudgetExceeded(
                "XLSX 셀 위치가 ECMA-376 허용 범위를 초과했습니다.".to_string(),
            ))
        }
        None => Ok(follow),
    }
}

struct WorksheetBuilder<'s> {
    shared: &'s SharedStrings,
    budget: &'s mut DecodeBudget,
    xf_styles: &'s [CellStyle],
    link_xfs: &'s [bool],
    link_styled: Vec<(u32, u32)>,
    want_styling: bool,
    date1904: bool,
    cells: Vec<(u32, u32, String)>,
    styling: SheetStyling,
    shared_masters: HashMap<u32, (u32, u32, String)>,
    row: u32,
    next_row: u32,
    next_col: u32,
    outline_rows: u64,
    hidden_rows_total: u64,
    outline_cols: u64,
    marks_rows: Vec<u32>,
    marks_cols: Vec<u32>,
    marks_col_seen: [u64; (LAST_COL as usize >> 6) + 1],
}

impl<'s> WorksheetBuilder<'s> {
    fn open_row(&mut self, attrs: &Attrs<'_>) -> Result<(), EasyOfficeError> {
        let declared = attrs
            .iter_raw()
            .find(|(name, _)| plain_name(name) == "r")
            .and_then(|(_, value)| value.trim().parse::<u32>().ok())
            .and_then(|r| r.checked_sub(1));
        self.row = declared.unwrap_or(self.next_row);
        if self.row >= OoxmlCodec::MAX_XLSX_ROWS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "XLSX 행 번호가 ECMA-376 허용 범위를 초과했습니다.".to_string(),
            ));
        }
        self.next_row = self.row + 1;
        self.next_col = 0;
        if self.want_styling {
            if attrs_flag(attrs, "hidden") && self.has_room() {
                add_run(&mut self.styling.hidden_rows, self.row, self.row);
                self.hidden_rows_total += 1;
            }
            self.record_row_group(attrs);
            self.record_row_lock(attrs);
            self.styling.record_xlsx_row_height(attrs, self.row);
        }
        Ok(())
    }

    #[inline]
    fn has_room(&self) -> bool {
        self.styling.merges.len() < MAX_MERGES
            && self.hidden_rows_total < MAX_HIDDEN_ROWS + MAX_OUTLINE_ROWS
    }

    fn record_row_lock(&mut self, attrs: &Attrs<'_>) {
        if attrs_flag(attrs, "customFormat")
            && self.xf_unlocked(attrs, "s")
            && run_total(&self.styling.unlocked_rows) < MAX_HIDDEN_ROWS + MAX_OUTLINE_ROWS
        {
            add_run(&mut self.styling.unlocked_rows, self.row, self.row);
        }
    }

    fn xf_unlocked(&self, attrs: &Attrs<'_>, attr: &str) -> bool {
        attrs
            .iter_raw()
            .find(|(name, _)| plain_name(name) == attr)
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .and_then(|i| self.xf_styles.get(i))
            .is_some_and(|style| style.unlocked)
    }

    fn record_row_group(&mut self, attrs: &Attrs<'_>) {
        push_level(
            &mut self.styling.outline.rows,
            &mut self.outline_rows,
            MAX_OUTLINE_ROWS,
            (self.row, self.row),
            level_attr(attrs),
        );
        if attrs_flag(attrs, "collapsed") && (self.marks_rows.len() as u64) < MAX_OUTLINE_ROWS {
            self.marks_rows.push(self.row);
        }
    }

    fn open_cell<'a>(
        &mut self,
        attrs: &Attrs<'a>,
        empty: bool,
    ) -> Result<Option<OpenCell<'a>>, EasyOfficeError> {
        let (mut a1, mut row, mut col, mut cell_type, mut style, mut has_cm) =
            (None, None, None, None, None, false);
        for (name, value) in attrs.iter_raw() {
            match plain_name(name) {
                "r" => {
                    a1.get_or_insert_with(|| unescape_cow(value));
                }
                "row" => {
                    row.get_or_insert_with(|| unescape_cow(value));
                }
                "col" => {
                    col.get_or_insert_with(|| unescape_cow(value));
                }
                "t" => {
                    cell_type.get_or_insert_with(|| unescape_cow(value));
                }
                "s" => {
                    style.get_or_insert_with(|| unescape_cow(value));
                }
                "cm" => has_cm = true,
                _ => {}
            }
        }
        let follow = (self.row, self.next_col);
        if self.want_styling && !self.xf_styles.is_empty() {
            let at = a1
                .as_deref()
                .and_then(parse_a1_zero_based)
                .unwrap_or(follow);
            self.record_style(style.as_deref(), at);
        }
        if empty {
            self.next_col = a1
                .as_deref()
                .and_then(parse_a1_zero_based)
                .map_or(follow.1, |(_, c)| c)
                .saturating_add(1);
            return Ok(None);
        }
        let pos = resolve_cell_pos(row.as_deref(), col.as_deref(), a1.as_deref(), follow)?;
        self.next_col = pos.1.saturating_add(1);
        Ok(Some(OpenCell {
            pos,
            cell_type: cell_type.unwrap_or_default(),
            formula: None,
            value: None,
            inline: Cow::Borrowed(""),
            phonetic: None,
            has_inline: false,
            has_cm,
            phonetic_depth: 0,
            target: TextTarget::None,
        }))
    }

    fn finish_view(&mut self, view: &ViewScan) {
        if !self.want_styling {
            return;
        }
        let styling = &mut self.styling;
        view.apply_to(styling);
        let outline = &mut styling.outline;
        if outline.is_empty() {
            return;
        }
        (outline.summary_above, outline.summary_left) = (view.summary_above, view.summary_left);
        self.marks_rows.sort_unstable();
        self.marks_cols.sort_unstable();
        outline.collapsed_rows = Outline::split_collapsed(
            &outline.rows,
            &mut styling.hidden_rows,
            &self.marks_rows,
            outline.summary_above,
        );
        outline.collapsed_cols = Outline::split_collapsed(
            &outline.cols,
            &mut styling.hidden_cols,
            &self.marks_cols,
            outline.summary_left,
        );
        outline.open_rows = Outline::open_inside(
            &outline.rows,
            &outline.collapsed_rows,
            &self.marks_rows,
            outline.summary_above,
        );
        outline.open_cols = Outline::open_inside(
            &outline.cols,
            &outline.collapsed_cols,
            &self.marks_cols,
            outline.summary_left,
        );
    }

    fn record_style(&mut self, style: Option<&str>, at: (u32, u32)) {
        if self.styling.cells.len() >= MAX_STYLED_CELLS {
            return;
        }
        let Some((index, resolved)) = style
            .and_then(|v| v.parse::<usize>().ok())
            .and_then(|i| Some((i, self.xf_styles.get(i)?)))
            .filter(|(_, s)| !s.is_plain())
        else {
            return;
        };
        self.styling.cells.insert(at, *resolved);
        if self.link_xfs.get(index).copied().unwrap_or(false) {
            self.link_styled.push(at);
        }
    }

    fn record_merge(&mut self, attrs: &Attrs<'_>) {
        if !self.has_room() {
            return;
        }
        let merge = attrs
            .iter_raw()
            .find(|(name, _)| plain_name(name) == "ref")
            .and_then(|(_, value)| parse_merge(value));
        self.styling.merges.extend(merge);
    }

    fn record_column(&mut self, attrs: &Attrs<'_>) {
        let (mut custom, mut min, mut max, mut width) = (None, None, None, None);
        for (name, value) in attrs.iter_raw() {
            match plain_name(name) {
                "customWidth" => {
                    custom.get_or_insert_with(|| unescape_cow(value));
                }
                "min" => {
                    min.get_or_insert_with(|| unescape_cow(value));
                }
                "max" => {
                    max.get_or_insert_with(|| unescape_cow(value));
                }
                "width" => {
                    width.get_or_insert_with(|| unescape_cow(value));
                }
                _ => {}
            }
        }
        let (Some(min), Some(max)) = (
            min.and_then(|v| v.parse::<u32>().ok()),
            max.and_then(|v| v.parse::<u32>().ok()),
        ) else {
            return;
        };
        if min >= 1 && max >= min {
            let span = (min - 1, (max - 1).min(LAST_COL));
            if self.xf_unlocked(attrs, "style") {
                add_run(&mut self.styling.unlocked_cols, span.0, span.1);
            }
            if attrs_flag(attrs, "hidden") {
                add_run(&mut self.styling.hidden_cols, span.0, span.1);
            }
            push_level(
                &mut self.styling.outline.cols,
                &mut self.outline_cols,
                u64::from(LAST_COL) + 1,
                span,
                level_attr(attrs),
            );
            if attrs_flag(attrs, "collapsed") && self.marks_cols.len() <= LAST_COL as usize {
                for col in span.0..=span.1 {
                    let idx = col as usize;
                    let word = &mut self.marks_col_seen[idx >> 6];
                    let bit = 1u64 << (idx & 63);
                    if (*word & bit) == 0 {
                        *word |= bit;
                        self.marks_cols.push(col);
                    }
                }
            }
        }
        if matches!(custom.as_deref(), None | Some("0" | "false")) {
            return;
        }
        let Some(width) = width.and_then(|w| w.parse::<f64>().ok()) else {
            return;
        };
        if !width.is_finite() || width <= 0.0 || min == 0 || max < min {
            return;
        }
        let px = xlsx_width_to_px(width, self.styling.digit_px());
        for col in min..=max.min(OoxmlCodec::MAX_XLSX_COLS) {
            if self.styling.columns.len() >= MAX_STYLED_CELLS {
                break;
            }
            self.styling.columns.insert(col - 1, px);
        }
    }

    fn feed_cell<'a>(
        &self,
        cell: &mut OpenCell<'a>,
        event: XmlEvent<'a>,
        empty_start: bool,
    ) -> Result<(), EasyOfficeError> {
        match event {
            XmlEvent::Start { name: "f", attrs } if cell.formula.is_none() => {
                let (mut kind, mut index, mut array_ref) = (None, None, None);
                for (name, value) in attrs.iter_raw() {
                    match plain_name(name) {
                        "t" => {
                            kind.get_or_insert(value);
                        }
                        "si" => {
                            index.get_or_insert(value);
                        }
                        "ref" => {
                            array_ref.get_or_insert_with(|| unescape_cow(value));
                        }
                        _ => {}
                    }
                }
                let is_array = kind == Some("array");
                cell.formula = Some(PendingFormula {
                    shared: kind == Some("shared"),
                    index: index.and_then(|s| s.trim().parse::<u32>().ok()),
                    body: Cow::Borrowed(""),
                    array_ref: array_ref.filter(|_| is_array),
                    has_cm: cell.has_cm,
                });
                cell.target = TextTarget::Formula;
            }
            XmlEvent::Start { name: "v", .. } if cell.value.is_none() && !empty_start => {
                cell.value = Some(Cow::Borrowed(""));
                cell.target = TextTarget::Value;
            }
            XmlEvent::Start { name: "is", .. } => cell.has_inline = true,
            XmlEvent::Start { name: "rPh", attrs } => {
                cell.phonetic_depth += 1;
                if self.want_styling && cell.phonetic_depth == 1 {
                    cell.phonetic
                        .get_or_insert_with(Box::default)
                        .start_rph(&attrs)?;
                }
            }
            XmlEvent::End("rPh") => {
                if cell.phonetic_depth == 1 {
                    if let Some(scan) = cell.phonetic.as_mut() {
                        scan.end_rph();
                    }
                }
                cell.phonetic_depth = cell.phonetic_depth.saturating_sub(1);
            }
            XmlEvent::Start {
                name: "phoneticPr",
                attrs,
            } if cell.phonetic_depth == 0 => {
                if self.want_styling {
                    cell.phonetic
                        .get_or_insert_with(Box::default)
                        .on_phonetic_pr(&attrs);
                }
            }
            XmlEvent::Start { name: "t", .. } if !empty_start => {
                if cell.phonetic_depth == 0 {
                    cell.target = TextTarget::InlineText;
                } else if cell.phonetic_depth == 1 {
                    if let Some(scan) = cell.phonetic.as_mut() {
                        scan.start_t();
                    }
                }
            }
            XmlEvent::End("t") if cell.phonetic_depth == 1 => {
                if let Some(scan) = cell.phonetic.as_mut() {
                    scan.end_t();
                }
            }
            XmlEvent::End("f" | "v" | "t") => cell.target = TextTarget::None,
            XmlEvent::Text(text) => match cell.target {
                TextTarget::Formula => {
                    if let Some(f) = cell.formula.as_mut() {
                        append_cow(&mut f.body, text);
                    }
                }
                TextTarget::Value => {
                    if let Some(v) = cell.value.as_mut() {
                        append_cow(v, text);
                    }
                }
                TextTarget::InlineText => append_cow(&mut cell.inline, text),
                TextTarget::None if cell.phonetic_depth == 1 => {
                    if let Some(scan) = cell.phonetic.as_mut() {
                        scan.push_text(&text)?;
                    }
                }
                TextTarget::None => {}
            },
            _ => {}
        }
        Ok(())
    }

    fn formula_text(&mut self, cell: &OpenCell<'_>) -> Result<Option<String>, EasyOfficeError> {
        let Some(formula) = cell.formula.as_ref() else {
            return Ok(None);
        };
        let (row, col) = cell.pos;
        if !formula.body.is_empty() {
            if let (true, Some(index)) = (formula.shared, formula.index) {
                self.budget.charge(formula.body.len(), CELL_BUDGET_WHAT)?;
                self.shared_masters
                    .insert(index, (row, col, formula.body.to_string()));
            }
            self.budget
                .charge_cell(formula.body.len() + 1, CELL_BUDGET_WHAT)?;
            let normalized = crate::from_file_formula(&formula.body);
            let mut out = String::with_capacity(normalized.len() + 1);
            out.push('=');
            out.push_str(&normalized);
            return Ok(Some(out));
        }
        if !formula.shared {
            return Ok(None);
        }
        let Some((mr, mc, master)) = formula
            .index
            .and_then(|index| self.shared_masters.get(&index))
        else {
            return Ok(None);
        };
        let Some(shifted) = shift_shared_formula(
            master,
            i64::from(row) - i64::from(*mr),
            i64::from(col) - i64::from(*mc),
        ) else {
            return Ok(None);
        };
        self.budget
            .charge_cell(shifted.len() + 1, CELL_BUDGET_WHAT)?;
        let normalized = crate::from_file_formula(&shifted);
        let mut out = String::with_capacity(normalized.len() + 1);
        out.push('=');
        out.push_str(&normalized);
        Ok(Some(out))
    }

    fn resolve_cell(
        &mut self,
        cell: OpenCell<'_>,
    ) -> Result<Option<(String, crate::CellValueKind, Option<crate::CellPhonetic>)>, EasyOfficeError>
    {
        if let Some(formula) = self.formula_text(&cell)? {
            return Ok(Some((formula, crate::CellValueKind::Formula, None)));
        }
        if cell.cell_type == "inlineStr" || (cell.cell_type.is_empty() && cell.has_inline) {
            let text = decode_xlsx_escapes(cell.inline);
            self.budget.charge_cell(text.len(), CELL_BUDGET_WHAT)?;
            let phonetic = self
                .want_styling
                .then(|| cell.phonetic.and_then(|p| p.finish(&text)))
                .flatten();
            if let Some(ref ph) = phonetic {
                self.budget.charge_cell(ph.byte_len(), CELL_BUDGET_WHAT)?;
            }
            return Ok(Some((text, crate::CellValueKind::Text, phonetic)));
        }
        let Some(raw) = cell.value else {
            return Ok(None);
        };
        let (text, kind) = match &*cell.cell_type {
            "s" => {
                let (shared, ph) = self.shared_entry(&raw)?;
                self.budget.charge_cell(shared.len(), CELL_BUDGET_WHAT)?;
                let phonetic = self.want_styling.then_some(ph).flatten().cloned();
                if let Some(ref ph) = phonetic {
                    self.budget.charge_cell(ph.byte_len(), CELL_BUDGET_WHAT)?;
                }
                return Ok(Some((
                    shared.to_string(),
                    crate::CellValueKind::Text,
                    phonetic,
                )));
            }
            "str" => (decode_xlsx_escapes(raw), crate::CellValueKind::Text),
            "b" => match raw.trim() {
                "1" | "true" | "TRUE" => ("TRUE".to_string(), crate::CellValueKind::Boolean),
                "0" | "false" | "FALSE" => ("FALSE".to_string(), crate::CellValueKind::Boolean),
                _ => (raw.into_owned(), crate::CellValueKind::Boolean),
            },
            "e" => (decode_xlsx_escapes(raw), crate::CellValueKind::Error),
            "d" => match crate::iso_serial::iso_to_serial(&raw, self.date1904) {
                Some(serial) => (serial, crate::CellValueKind::Number),
                None => (raw.trim().to_string(), crate::CellValueKind::Text),
            },
            _ => {
                let decoded = decode_xlsx_escapes(raw);
                let kind = if crate::cell_numbers::numeric_cell_value(&decoded).is_some()
                    || decoded.trim().parse::<f64>().is_ok_and(f64::is_finite)
                {
                    crate::CellValueKind::Number
                } else {
                    crate::CellValueKind::infer(&decoded)
                };
                (decoded, kind)
            }
        };
        self.budget.charge_cell(text.len(), CELL_BUDGET_WHAT)?;
        Ok(Some((text, kind, None)))
    }

    fn finish_cell(&mut self, cell: OpenCell<'_>) -> Result<(), EasyOfficeError> {
        let (row, col) = cell.pos;
        if let Some(formula) = cell.formula.as_ref() {
            if let Some(reference) = formula.array_ref.as_deref() {
                if formula.has_cm
                    || crate::sheet_styling::xlsx_array_kind::is_dynamic_array_formula(
                        &formula.body,
                    )
                {
                    self.record_spill(row, col, reference)?;
                }
            }
        }
        if let Some((text, kind, phonetic)) = self.resolve_cell(cell)? {
            if self.want_styling {
                self.styling.set_cell_kind(row, col, &text, kind);
                if let Some(ph) = phonetic {
                    self.styling.set_cell_phonetic(row, col, &text, ph);
                }
            }
            self.cells.push((row, col, text));
        }
        Ok(())
    }

    fn drop_spilled_cells(&mut self) {
        self.styling.spills = crate::normalize_spills(
            &self.styling.spills,
            OoxmlCodec::MAX_XLSX_ROWS,
            OoxmlCodec::MAX_XLSX_COLS,
        );
        if self.styling.spills.is_empty() {
            return;
        }
        let spills = &self.styling.spills;
        self.cells.retain(|(row, col, _)| {
            let before = spills.partition_point(|r| r.row <= *row);
            let keep = !crate::is_covered_by_spills(&spills[..before], *row, *col);
            if !keep {
                let packed = crate::pack_cell_pos(*row, *col);
                self.styling.cell_types.remove(&packed);
                self.styling.phonetics.remove(&packed);
            }
            keep
        });
    }

    fn record_spill(&mut self, row: u32, col: u32, reference: &str) -> Result<(), EasyOfficeError> {
        if !self.want_styling {
            return Ok(());
        }
        let Some(area) = crate::sheet_styling::xlsx_layout::parse_merge(reference) else {
            return Ok(());
        };
        if (area.row0, area.col0) != (row, col) {
            return Ok(());
        }
        let (Some(rows), Some(cols)) = (
            area.row1
                .checked_sub(area.row0)
                .and_then(|d| d.checked_add(1)),
            area.col1
                .checked_sub(area.col0)
                .and_then(|d| d.checked_add(1)),
        ) else {
            return Ok(());
        };
        if rows > 1 || cols > 1 {
            if self.styling.spills.len() >= crate::MAX_SPILL_REFS {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "XLSX 시트당 배열 수식 스필 개수가 허용 상한을 초과했습니다.".to_string(),
                ));
            }
            self.styling.spills.push(crate::SpillRef {
                row,
                col,
                rows,
                cols,
            });
        }
        Ok(())
    }

    fn shared_entry(
        &self,
        raw: &str,
    ) -> Result<(&'s str, Option<&'s crate::CellPhonetic>), EasyOfficeError> {
        raw.trim()
            .parse::<usize>()
            .ok()
            .and_then(|index| Some((self.shared.get(index)?, self.shared.phonetic(index))))
            .ok_or_else(|| {
                EasyOfficeError::CorruptedContainer(format!(
                    "XLSX 공유 문자열 인덱스 '{raw}'를 읽을 수 없습니다."
                ))
            })
    }
}

/// Scans an OOXML worksheet XML stream in one pass, extracting cells and optional sheet metadata.
pub(crate) fn scan_worksheet(
    sheet_xml: &str,
    shared: &SharedStrings,
    xf: &XfStyles,
    want_styling: bool,
    budget: &mut DecodeBudget,
) -> Result<WorksheetScan, EasyOfficeError> {
    let mut builder = WorksheetBuilder {
        shared,
        budget,
        xf_styles: &xf.styles,
        link_xfs: &xf.link_xfs,
        link_styled: Vec::new(),
        want_styling,
        date1904: xf.date1904,
        cells: Vec::new(),
        styling: SheetStyling::default(),
        shared_masters: HashMap::new(),
        row: 0,
        next_row: 0,
        next_col: 0,
        outline_rows: 0,
        hidden_rows_total: 0,
        outline_cols: 0,
        marks_rows: Vec::new(),
        marks_cols: Vec::new(),
        marks_col_seen: [0u64; (LAST_COL as usize >> 6) + 1],
    };
    builder.styling.default_font = xf.default_font.clone();
    let mut reader = XmlReader::unbounded(sheet_xml);
    let mut cell: Option<OpenCell<'_>> = None;
    let mut filter = FilterScan::new(&xf.dxf_colors);
    let mut view = ViewScan::default();
    let mut page = PageScan::default();
    let mut protect = ProtectScan::default();

    while let Some(event) = reader.next_event()? {
        if want_styling {
            filter.feed(&event);
            view.feed(&event);
            page.feed(&event);
            protect.feed(&event);
        }
        match event {
            XmlEvent::Start {
                name: "c",
                ref attrs,
            } => cell = builder.open_cell(attrs, reader.last_start_was_empty())?,
            XmlEvent::Start {
                name: "row",
                ref attrs,
            } => builder.open_row(attrs)?,
            XmlEvent::Start {
                name: "col",
                ref attrs,
            } if want_styling => builder.record_column(attrs),
            XmlEvent::Start {
                name: "mergeCell",
                ref attrs,
            } if want_styling => builder.record_merge(attrs),
            XmlEvent::End("c") => {
                if let Some(done) = cell.take() {
                    builder.finish_cell(done)?;
                }
            }
            event => {
                if let Some(open) = cell.as_mut() {
                    builder.feed_cell(open, event, reader.last_start_was_empty())?;
                }
            }
        }
    }

    builder.styling.filter = filter.finish();
    builder.styling.page = page.finish();
    builder.styling.protect = protect.finish()?;
    builder.styling.normalize_locks();
    builder.finish_view(&view);
    builder.drop_spilled_cells();
    Ok(WorksheetScan {
        cells: builder.cells,
        styling: builder.styling,
        tab_theme: view.tab_theme,
        tab_indexed: view.tab_indexed,
        link_styled: builder.link_styled,
    })
}

fn find_quoted_end(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

#[inline]
fn push_col_letters(out: &mut String, col0: u32) {
    let mut buf = [0u8; 3];
    let mut len = 0usize;
    let mut n = col0 + 1;
    while n > 0 && len < buf.len() {
        n -= 1;
        buf[len] = b'A' + (n % 26) as u8;
        len += 1;
        n /= 26;
    }
    for &b in buf[..len].iter().rev() {
        out.push(b as char);
    }
}

/// Translates relative A1 cell references in a shared master formula by `(dr, dc)`.
pub(super) fn shift_shared_formula(formula: &str, dr: i64, dc: i64) -> Option<String> {
    let bytes = formula.as_bytes();
    let mut out = String::with_capacity(formula.len() + 8);
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let end = crate::group_end(formula, i)?;
            out.push_str(&formula[i..end]);
            i = end;
            continue;
        }
        if matches!(bytes[i], b'"' | b'\'') {
            let end = find_quoted_end(bytes, i);
            out.push_str(&formula[i..end]);
            i = end;
            continue;
        }
        let prev_ok = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'_' | b'.'));
        if prev_ok {
            if let Some((end_idx, abs_col, col0, abs_row, row0)) = scan_a1_ref(bytes, i) {
                let new_col = if abs_col {
                    col0 as i64
                } else {
                    col0 as i64 + dc
                };
                let new_row = if abs_row {
                    row0 as i64
                } else {
                    row0 as i64 + dr
                };
                if !(0..=16_383).contains(&new_col) || !(0..=1_048_575).contains(&new_row) {
                    return None;
                }
                if abs_col {
                    out.push('$');
                }
                push_col_letters(&mut out, new_col as u32);
                if abs_row {
                    out.push('$');
                }
                let _ = write!(out, "{}", new_row + 1);
                i = end_idx;
                continue;
            }
        }
        let ch = formula[i..].chars().next()?;
        out.push(ch);
        i += ch.len_utf8();
    }
    Some(out)
}

#[inline]
fn scan_a1_ref(bytes: &[u8], start: usize) -> Option<(usize, bool, u32, bool, u32)> {
    let mut p = start;
    let abs_col = bytes.get(p) == Some(&b'$');
    if abs_col {
        p += 1;
    }
    let col_start = p;
    let mut col: u32 = 0;
    while p < bytes.len() && bytes[p].is_ascii_alphabetic() && p - col_start < 3 {
        let upper = bytes[p] & !0x20;
        col = col * 26 + u32::from(upper - b'A') + 1;
        p += 1;
    }
    if p == col_start || (p < bytes.len() && bytes[p].is_ascii_alphabetic()) {
        return None;
    }
    let abs_row = bytes.get(p) == Some(&b'$');
    if abs_row {
        p += 1;
    }
    let row_start = p;
    if p >= bytes.len() || !bytes[p].is_ascii_digit() || bytes[p] == b'0' {
        return None;
    }
    let mut row: u32 = 0;
    while p < bytes.len() && bytes[p].is_ascii_digit() && p - row_start < 7 {
        row = row
            .checked_mul(10)?
            .checked_add(u32::from(bytes[p] - b'0'))?;
        p += 1;
    }
    if p < bytes.len()
        && (bytes[p].is_ascii_alphanumeric() || matches!(bytes[p], b'_' | b'.' | b'(' | b'!'))
    {
        return None;
    }
    let col0 = col.checked_sub(1)?;
    let row0 = row.checked_sub(1)?;
    (col0 <= 16_383 && row0 <= 1_048_575).then_some((p, abs_col, col0, abs_row, row0))
}

#[cfg(test)]
#[path = "xlsx_sheet/tests.rs"]
mod tests;
