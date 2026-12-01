//! OOXML AutoFilter bitset evaluator, value-list extractor, and hidden-row splitter.
//!
//! Implements ECMA-376 Part 1 §18.3.2 (`autoFilter` / `filterColumn` / `filters`) cleanly without
//! third-party filter engines:
//! - Column conditions evaluate in two phases: non-statistical predicates (`Values`, `Custom`,
//!   `Color`, `Dynamic`) hide failing rows into a dense bitset [`RowBits`], then column-wide
//!   statistical predicates (`Top`, `Average`) operate over the surviving visible rows.
//! - Filter-hidden vs user-hidden rows split deterministically from run intersections on open.
//! - Distinct column values deduplicate in O(R) via hashed string indexing and sort numbers before
//!   case-folded text.

mod bits;
mod cell_aux;
mod condition;
mod dates;
mod dynamic;
mod runs;
mod stats;
mod wildcard;

pub use bits::RowBits;
pub use cell_aux::{color_list, CellAux, ColorList, NO_COLOR};
pub use condition::{number_of, ColumnMatcher};
pub use dates::{
    date_tree, serial_day, tree_rows, DateKeys, DateTree, Moment, MonthNode, FIRST_DAY_SERIAL,
    LAST_DAY_SERIAL,
};
pub use dynamic::{utc_today, DynamicPlan};
pub use runs::{intersect_runs, subtract_runs};
pub use wildcard::{Wildcard, MAX_PATTERN_CHARS};

use condition::TextHasher;
use easyoffice_formats::EasyOfficeError;
use easyoffice_formats::{FilterCriteria, SheetFilter, MAX_FILTER_TEXT_CHARS};
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

/// Displayed cell text and optional numeric/date/color metadata for one filter column.
#[derive(Debug, Clone, Copy)]
pub struct ColumnText<'a> {
    pub col: u32,
    pub texts: &'a [String],
    pub aux: Option<&'a CellAux>,
}

impl<'a> ColumnText<'a> {
    /// Wraps plain displayed cell strings without auxiliary metadata.
    pub const fn text(col: u32, texts: &'a [String]) -> Self {
        Self {
            col,
            texts,
            aux: None,
        }
    }
}

fn invalid_filter(reason: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(format!("필터 요청이 올바르지 않습니다: {reason}"))
}

#[inline]
fn data_row_count(filter: &SheetFilter) -> usize {
    filter.range.row1.saturating_sub(filter.range.row0) as usize
}

fn resolve_column<'a>(
    columns: &[ColumnText<'a>],
    col_idx: u32,
    expected_rows: usize,
) -> Result<ColumnText<'a>, EasyOfficeError> {
    let found = columns
        .iter()
        .copied()
        .find(|c| c.col == col_idx)
        .ok_or_else(|| invalid_filter("column"))?;
    if found.texts.len() < expected_rows {
        return Err(invalid_filter("rows"));
    }
    Ok(found)
}

/// Evaluates all column criteria in `filter` (excluding `skip`) using today's UTC serial.
pub fn hidden_bits(
    filter: &SheetFilter,
    columns: &[ColumnText<'_>],
    skip: Option<u32>,
) -> Result<RowBits, EasyOfficeError> {
    hidden_bits_at(filter, columns, skip, utc_today())
}

/// Evaluates all column criteria in `filter` (excluding `skip`) relative to `today`.
pub fn hidden_bits_at(
    filter: &SheetFilter,
    columns: &[ColumnText<'_>],
    skip: Option<u32>,
    today: i64,
) -> Result<RowBits, EasyOfficeError> {
    let rows = data_row_count(filter);
    let mut hidden = RowBits::new(rows);
    let mut scratch: Vec<char> = Vec::new();
    let empty_aux = CellAux::default();
    let mut deferred_stats: Vec<(ColumnText<'_>, &FilterCriteria)> = Vec::new();

    for entry in filter.columns.iter().filter(|c| Some(c.col) != skip) {
        let col_data = resolve_column(columns, entry.col, rows)?;
        let matcher = ColumnMatcher::compile_at(&entry.criteria, today)
            .ok_or_else(|| invalid_filter("criteria"))?;
        if matcher.is_statistic() {
            deferred_stats.push((col_data, &entry.criteria));
            continue;
        }
        let aux = col_data.aux.unwrap_or(&empty_aux);
        for (i, text) in col_data.texts[..rows].iter().enumerate() {
            if !hidden.get(i) && !matcher.accepts_at(i, text, aux, &mut scratch) {
                hidden.set(i);
            }
        }
    }

    for (col_data, criteria) in deferred_stats {
        stats::hide_by_statistic(
            criteria,
            col_data.aux.unwrap_or(&empty_aux),
            rows,
            &mut hidden,
        );
    }

    Ok(hidden)
}

/// Returns inclusive zero-based sheet row runs `(start, end)` hidden by `filter`.
pub fn hidden_runs(
    filter: &SheetFilter,
    columns: &[ColumnText<'_>],
) -> Result<Vec<(u32, u32)>, EasyOfficeError> {
    Ok(hidden_bits(filter, columns, None)?.runs(filter.range.row0 + 1))
}

/// Distinct displayed string inside a column and its visible row frequency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueItem {
    pub text: String,
    pub count: u32,
}

/// Bounded list of distinct column values for the AutoFilter menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValueList {
    pub items: Vec<ValueItem>,
    pub blank: u32,
    pub more: bool,
}

const NOT_INDEXED: u32 = u32::MAX;

/// Collects distinct non-empty values among rows not set in `excluded`, bounded to `limit` items.
/// Numeric strings sort before case-folded text entries.
pub fn value_list(texts: &[String], excluded: &RowBits, query: &str, limit: usize) -> ValueList {
    let needle = query.to_lowercase();
    let mut index: HashMap<&str, u32, BuildHasherDefault<TextHasher>> = HashMap::default();
    let mut out = ValueList::default();

    for (row_idx, raw) in texts.iter().enumerate() {
        if excluded.get(row_idx) {
            continue;
        }
        if raw.is_empty() {
            out.blank += 1;
            continue;
        }
        if let Some(&slot) = index.get(raw.as_str()) {
            if slot != NOT_INDEXED {
                out.items[slot as usize].count += 1;
            }
            continue;
        }
        if raw.chars().nth(MAX_FILTER_TEXT_CHARS).is_some()
            || (!needle.is_empty() && !raw.to_lowercase().contains(&needle))
        {
            index.insert(raw.as_str(), NOT_INDEXED);
            continue;
        }
        if out.items.len() >= limit {
            out.more = true;
            index.insert(raw.as_str(), NOT_INDEXED);
            continue;
        }
        let slot = u32::try_from(out.items.len()).unwrap_or(NOT_INDEXED);
        index.insert(raw.as_str(), slot);
        out.items.push(ValueItem {
            text: raw.clone(),
            count: 1,
        });
    }

    if !needle.is_empty() {
        out.blank = 0;
    }

    let mut sort_keys: Vec<(Option<f64>, String, usize)> = out
        .items
        .iter()
        .enumerate()
        .map(|(i, item)| (number_of(&item.text), item.text.to_lowercase(), i))
        .collect();
    sort_keys.sort_by(|a, b| match (a.0, b.0) {
        (Some(na), Some(nb)) => na
            .total_cmp(&nb)
            .then_with(|| out.items[a.2].text.cmp(&out.items[b.2].text)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => {
            a.1.cmp(&b.1)
                .then_with(|| out.items[a.2].text.cmp(&out.items[b.2].text))
        }
    });

    out.items = sort_keys
        .into_iter()
        .map(|(_, _, idx)| ValueItem {
            text: std::mem::take(&mut out.items[idx].text),
            count: out.items[idx].count,
        })
        .collect();
    out
}

/// Partitions file-recorded hidden row intervals into filter-owned (`filter.hidden`) vs user-owned
/// (`hidden_rows`), treating unread rows in `assume` as filter-owned when marked hidden.
pub fn split_hidden_rows(
    filter: &mut SheetFilter,
    hidden_rows: &mut Vec<(u32, u32)>,
    columns: &[ColumnText<'_>],
    assume: &RowBits,
) -> Result<(), EasyOfficeError> {
    if !filter.has_criteria() {
        return Ok(());
    }
    let mut bits = hidden_bits(filter, columns, None)?;
    bits.union_with(assume);
    let predicted = bits.runs(filter.range.row0 + 1);
    filter.hidden = intersect_runs(&predicted, hidden_rows);
    *hidden_rows = subtract_runs(hidden_rows, &filter.hidden);
    Ok(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
