//! Structural row/column insertion & deletion coordinate transforms.
//!
//! Implements worksheet grid shift arithmetic bounded to OOXML worksheet limits
//! (ECMA-376 Part 1 §18.3.1: `1_048_576` rows x `16_384` columns) and enforces
//! fail-closed per-edit size bounds ([`MAX_ROWS_PER_EDIT`], [`MAX_COLS_PER_EDIT`]).

mod apply;
mod filter;
mod formula;
mod layout;
mod links;
mod names;
mod outline;
mod sheet_ref;
mod tables;

pub use apply::{AxisBudget, AxisEditReport};
pub use filter::{shift_filter, FilterShift};
pub use formula::rewrite_formula_refs;
pub use layout::{shift_boxes, shift_row_heights, shift_runs, shift_widths};
pub use links::{follow_sheet_change_links, shift_link_targets};
pub use names::{follow_sheet_change_names, shift_names};
pub use outline::{shift_levels, shift_outline};
pub use sheet_ref::{quote_sheet_name, rewrite_sheet_names, SheetChange};
pub use tables::{shift_table, shift_tables};

use crate::PackedCellCoordinate;
use easyoffice_formats::EasyOfficeError;

/// Maximum rows permitted in a single row insert/delete operation.
pub const MAX_ROWS_PER_EDIT: u32 = 10_000;
/// Maximum columns permitted in a single column insert/delete operation.
pub const MAX_COLS_PER_EDIT: u32 = 256;

/// Target dimension for a structural shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Row,
    Col,
}

/// Direction of structural modification along an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Insert,
    Delete,
}

/// Validated structural insertion or deletion at zero-based index `at` of length `count`.
///
/// Row edits may optionally carry an inclusive zero-based column range `cols` to support
/// range-scoped row insertions/deletions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisEdit {
    pub axis: Axis,
    pub kind: EditKind,
    pub at: u32,
    pub count: u32,
    pub cols: Option<(u32, u32)>,
}

impl AxisEdit {
    /// Validates and constructs an axis edit within worksheet grid and batch limits.
    pub fn new(axis: Axis, kind: EditKind, at: u32, count: u32) -> Result<Self, EasyOfficeError> {
        let (max_extent, max_batch, label) = match axis {
            Axis::Row => (PackedCellCoordinate::MAX_ROWS, MAX_ROWS_PER_EDIT, "행"),
            Axis::Col => (PackedCellCoordinate::MAX_COLS, MAX_COLS_PER_EDIT, "열"),
        };
        if count == 0 || count > max_batch {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "한 번에 {label} 1~{max_batch}개까지 삽입하거나 삭제할 수 있습니다."
            )));
        }
        if at >= max_extent || (kind == EditKind::Delete && count > max_extent - at) {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "{label} 위치가 시트 범위를 벗어났습니다."
            )));
        }
        Ok(Self {
            axis,
            kind,
            at,
            count,
            cols: None,
        })
    }

    /// Scopes a row edit to inclusive zero-based columns `first..=last`.
    pub fn with_cols(mut self, first: u32, last: u32) -> Result<Self, EasyOfficeError> {
        if self.axis != Axis::Row || first > last || last >= PackedCellCoordinate::MAX_COLS {
            return Err(EasyOfficeError::InvalidArgument(
                "열 범위 지정 행 편집이 올바르지 않습니다.".to_string(),
            ));
        }
        self.cols =
            (!(first == 0 && last + 1 == PackedCellCoordinate::MAX_COLS)).then_some((first, last));
        Ok(self)
    }

    /// Returns `true` when `c0..=c1` falls completely inside the edit's column scope.
    #[inline]
    pub const fn covers_cols(&self, c0: u32, c1: u32) -> bool {
        match self.cols {
            None => true,
            Some((lo, hi)) => c0 >= lo && c1 <= hi,
        }
    }

    /// Returns `true` when `c0..=c1` partially intersects the edit's column scope.
    #[inline]
    pub const fn straddles_cols(&self, c0: u32, c1: u32) -> bool {
        match self.cols {
            None => false,
            Some((lo, hi)) => c0 <= hi && c1 >= lo && !(c0 >= lo && c1 <= hi),
        }
    }

    /// Exclusive upper index limit along `self.axis`.
    #[inline]
    pub const fn limit(&self) -> u32 {
        match self.axis {
            Axis::Row => PackedCellCoordinate::MAX_ROWS,
            Axis::Col => PackedCellCoordinate::MAX_COLS,
        }
    }

    /// Forward-maps zero-based index `idx` after this edit (`None` if deleted or shifted off-grid).
    #[inline]
    pub fn map_index(&self, idx: u32) -> Option<u32> {
        if idx < self.at {
            return Some(idx);
        }
        match self.kind {
            EditKind::Insert => idx
                .checked_add(self.count)
                .filter(|&next| next < self.limit()),
            EditKind::Delete => {
                let del_end = self.at + self.count;
                (idx >= del_end).then(|| idx - self.count)
            }
        }
    }

    /// Reverse-maps post-edit index `idx` back to its pre-edit position (`None` for newly
    /// inserted indices).
    #[inline]
    pub fn unmap_index(&self, idx: u32) -> Option<u32> {
        if idx < self.at {
            return Some(idx);
        }
        match self.kind {
            EditKind::Insert => (idx >= self.at + self.count).then(|| idx - self.count),
            EditKind::Delete => idx
                .checked_add(self.count)
                .filter(|&prev| prev < self.limit()),
        }
    }

    /// Forward-maps a packed cell coordinate (`None` if removed or pushed beyond grid bounds).
    pub fn map_coord(&self, coord: PackedCellCoordinate) -> Option<PackedCellCoordinate> {
        let (row, col) = (coord.row(), coord.col());
        if self.axis == Axis::Row && !self.covers_cols(col, col) {
            return Some(coord);
        }
        let (next_r, next_c) = match self.axis {
            Axis::Row => (self.map_index(row)?, col),
            Axis::Col => (row, self.map_index(col)?),
        };
        PackedCellCoordinate::new(next_r, next_c).ok()
    }

    /// Reverse-maps a packed cell coordinate back to its pre-edit slot (`None` if newly inserted).
    pub fn unmap_coord(&self, coord: PackedCellCoordinate) -> Option<PackedCellCoordinate> {
        let (row, col) = (coord.row(), coord.col());
        if self.axis == Axis::Row && !self.covers_cols(col, col) {
            return Some(coord);
        }
        let (prev_r, prev_c) = match self.axis {
            Axis::Row => (self.unmap_index(row)?, col),
            Axis::Col => (row, self.unmap_index(col)?),
        };
        PackedCellCoordinate::new(prev_r, prev_c).ok()
    }

    /// Transforms an inclusive zero-based interval `[start, end]` along `self.axis`.
    ///
    /// Preserves end-of-sheet anchoring: an interval already reaching `limit() - 1` remains
    /// pinned to `limit() - 1` when shifted.
    pub fn shift_span(&self, start: u32, end: u32) -> Option<(u32, u32)> {
        let last = self.limit() - 1;
        let lo = start.min(end).min(last);
        let hi = start.max(end).min(last);
        match self.kind {
            EditKind::Insert => {
                if lo == 0 && hi == last {
                    return Some((0, last));
                }
                let shifted_hi = if hi < self.at {
                    hi
                } else if hi == last {
                    last
                } else {
                    (hi + self.count).min(last)
                };
                let shifted_lo = if lo < self.at {
                    lo
                } else {
                    let moved = lo + self.count;
                    if moved > last {
                        return None;
                    }
                    moved
                };
                Some((shifted_lo, shifted_hi))
            }
            EditKind::Delete => {
                let del_end = self.at + self.count - 1;
                if lo >= self.at && hi <= del_end {
                    return None;
                }
                let shifted_lo = if lo < self.at {
                    lo
                } else if lo <= del_end {
                    self.at
                } else {
                    lo - self.count
                };
                let shifted_hi = if hi == last {
                    last
                } else if hi < self.at {
                    hi
                } else if hi <= del_end {
                    self.at - 1
                } else {
                    hi - self.count
                };
                Some((shifted_lo, shifted_hi))
            }
        }
    }
}

#[cfg(test)]
mod tests;
