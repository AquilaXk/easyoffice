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
pub(crate) use layout::shift_runs_on_axis;
pub use layout::{shift_boxes, shift_row_heights, shift_runs, shift_widths};
pub use links::{follow_sheet_change_links, shift_link_targets};
pub use names::{follow_sheet_change_names, shift_names};
pub use outline::{shift_levels, shift_outline};
pub use sheet_ref::{quote_sheet_name, rewrite_sheet_names, SheetChange};
pub use tables::{shift_table, shift_tables};

use crate::PackedCellCoordinate;
use easyoffice_formats::{CellBox, EasyOfficeError};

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
/// An edit may carry an inclusive zero-based `cross` range on the other axis to scope it to a block of
/// cells: a row edit to some columns (cells shift down or up) and a column edit to some rows (cells shift
/// right or left).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisEdit {
    pub axis: Axis,
    pub kind: EditKind,
    pub at: u32,
    pub count: u32,
    pub cross: Option<(u32, u32)>,
}

impl Axis {
    /// The other axis.
    pub const fn other(self) -> Self {
        match self {
            Self::Row => Self::Col,
            Self::Col => Self::Row,
        }
    }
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
            cross: None,
        })
    }

    /// Scopes a row edit to inclusive zero-based columns `first..=last`.
    pub fn with_cols(self, first: u32, last: u32) -> Result<Self, EasyOfficeError> {
        self.scoped(Axis::Row, first, last, PackedCellCoordinate::MAX_COLS)
    }

    /// Scopes a column edit to inclusive zero-based rows `first..=last`.
    pub fn with_rows(self, first: u32, last: u32) -> Result<Self, EasyOfficeError> {
        self.scoped(Axis::Col, first, last, PackedCellCoordinate::MAX_ROWS)
    }

    fn scoped(
        mut self,
        axis: Axis,
        first: u32,
        last: u32,
        cross_extent: u32,
    ) -> Result<Self, EasyOfficeError> {
        if self.axis != axis || first > last || last >= cross_extent {
            return Err(EasyOfficeError::InvalidArgument(
                "범위를 지정한 행·열 편집이 올바르지 않습니다.".to_string(),
            ));
        }
        self.cross = (!(first == 0 && last + 1 == cross_extent)).then_some((first, last));
        Ok(self)
    }

    /// The `cross` index range of `b`: its columns for a row edit, its rows for a column edit.
    #[inline]
    const fn cross_of(&self, b: &CellBox) -> (u32, u32) {
        match self.axis {
            Axis::Row => (b.col0, b.col1),
            Axis::Col => (b.row0, b.row1),
        }
    }

    /// Returns `true` when `lo..=hi` on the cross axis falls completely inside the edit's scope.
    #[inline]
    pub const fn covers_cross(&self, lo: u32, hi: u32) -> bool {
        match self.cross {
            None => true,
            Some((from, to)) => lo >= from && hi <= to,
        }
    }

    /// Returns `true` when `b` lies completely inside the edit's scope.
    #[inline]
    pub const fn covers_box(&self, b: &CellBox) -> bool {
        let (lo, hi) = self.cross_of(b);
        self.covers_cross(lo, hi)
    }

    /// Returns `true` when `b` reaches the edit and only partly overlaps its scope, so the edit would tear it.
    #[inline]
    pub const fn straddles_box(&self, b: &CellBox) -> bool {
        let Some((from, to)) = self.cross else {
            return false;
        };
        let (lo, hi) = self.cross_of(b);
        let along_end = match self.axis {
            Axis::Row => b.row1,
            Axis::Col => b.col1,
        };
        along_end >= self.at && lo <= to && hi >= from && !(lo >= from && hi <= to)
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

    /// Whether the cell at `row`, `col` lies outside the block a scoped edit moves.
    #[inline]
    const fn outside_scope(&self, row: u32, col: u32) -> bool {
        let across = match self.axis {
            Axis::Row => col,
            Axis::Col => row,
        };
        !self.covers_cross(across, across)
    }

    /// Forward-maps a packed cell coordinate (`None` if removed or pushed beyond grid bounds).
    pub fn map_coord(&self, coord: PackedCellCoordinate) -> Option<PackedCellCoordinate> {
        let (row, col) = (coord.row(), coord.col());
        if self.outside_scope(row, col) {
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
        if self.outside_scope(row, col) {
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
