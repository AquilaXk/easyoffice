//! Run-time reference log for dynamic-reference functions (`OFFSET`, `INDIRECT`).
//!
//! Because dynamically computed targets cannot be known statically before formula evaluation,
//! each pass records the resolved target rectangles per caller coordinate (capped per formula
//! with an overflow fallback flag) so subsequent recalculation passes wire dependency edges.

use crate::{FastMap, PackedCellCoordinate, PackedWorkbookCoord};

/// Distinct ranges kept for one formula; a formula past it is calculated again whenever a round filled cells.
pub(crate) const MAX_RECTS_PER_READER: usize = 32;

/// A rectangle on a sheet, as sheet id and zero-based inclusive rows and columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DynRect {
    pub(crate) sheet_id: u16,
    pub(crate) r0: u32,
    pub(crate) r1: u32,
    pub(crate) c0: u32,
    pub(crate) c1: u32,
}

/// What one formula read through `OFFSET` and `INDIRECT`.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    pub(crate) rects: Vec<DynRect>,
    /// More ranges than [`MAX_RECTS_PER_READER`]: the formula is treated as reading anything.
    pub(crate) overflow: bool,
}

/// The reads of the formulas a pass calculated, by the formula's sheet id and cell.
#[derive(Debug, Default)]
pub(crate) struct DynReads {
    by_reader: FastMap<u64, Reads>,
}

impl DynReads {
    /// Notes that the formula at `coord` of the sheet `reader_sheet` read `rect`.
    pub(crate) fn record(
        &mut self,
        reader_sheet: u16,
        reader: PackedCellCoordinate,
        rect: DynRect,
    ) {
        let reads = self
            .by_reader
            .entry(PackedWorkbookCoord::new(reader_sheet, reader).0)
            .or_default();
        if reads.overflow || reads.rects.contains(&rect) {
            return;
        }
        if reads.rects.len() >= MAX_RECTS_PER_READER {
            reads.overflow = true;
            reads.rects = Vec::new();
        } else {
            reads.rects.push(rect);
        }
    }

    pub(crate) fn take(
        &mut self,
        reader_sheet: u16,
        reader: PackedCellCoordinate,
    ) -> Option<Reads> {
        self.by_reader
            .remove(&PackedWorkbookCoord::new(reader_sheet, reader).0)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.by_reader.is_empty()
    }
}
