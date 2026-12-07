//! Spreadsheet floating picture (`ECMA-376 §20.5`) and cell note (`§18.7`) models
//! with packed `(row, col)` cell keys and fail-closed resource budgets (`PD-256`).

use crate::cell_type::unpack_cell_pos;
use crate::rich_image::{RichImage, MAX_ALT_TEXT_BYTES, MAX_IMAGE_BYTES};
use crate::sheet_styling::sheet_anchor_edit::AnchorCells;
use crate::sheet_styling::sheet_chart::{emu_to_px_rounded, px_to_row_and_emu, ChartAnchor};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::{EasyOfficeError, OoxmlCodec, SheetStyling};

pub const MAX_SHEET_IMAGES_PER_SHEET: usize = 64;
pub const MAX_WORKBOOK_SHEET_IMAGES: usize = 256;
pub const MAX_WORKBOOK_SHEET_IMAGE_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_SHEET_IMAGE_ID_BYTES: usize = 256;
pub const MAX_SHEET_IMAGE_NAME_BYTES: usize = 256;
pub const MAX_SHEET_IMAGE_DIM_PX: u32 = 8_192;

pub const MAX_NOTES_PER_SHEET: usize = 4_096;
pub const MAX_WORKBOOK_NOTES: usize = 16_384;
pub const MAX_NOTE_AUTHOR_BYTES: usize = 256;
pub const MAX_SHEET_NOTE_TEXT_BYTES: usize = 32_768;

/// Floating raster image anchored onto a worksheet (`SheetStyling::images`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetFloatingImage {
    pub id: String,
    pub name: String,
    pub alt: String,
    pub image: RichImage,
    pub anchor: ChartAnchor,
}

impl SheetFloatingImage {
    pub fn within_bounds(&self) -> bool {
        !self.id.trim().is_empty()
            && self.id.len() <= MAX_SHEET_IMAGE_ID_BYTES
            && self.name.len() <= MAX_SHEET_IMAGE_NAME_BYTES
            && self.alt.len() <= MAX_ALT_TEXT_BYTES
            && self.image.bytes().len() <= MAX_IMAGE_BYTES
            && image_anchor_within_bounds(&self.anchor)
    }
}

/// Worksheet cell note keyed by packed `(row, col)` in `SheetStyling::notes`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SheetCellNote {
    pub author: String,
    pub text: String,
    pub visible: bool,
}

impl SheetCellNote {
    #[inline]
    pub fn within_bounds(&self) -> bool {
        self.author.len() <= MAX_NOTE_AUTHOR_BYTES && self.text.len() <= MAX_SHEET_NOTE_TEXT_BYTES
    }
}

/// Validates floating-image anchor bounds without chart minimum dimension clamps.
#[inline]
pub fn image_anchor_within_bounds(anchor: &ChartAnchor) -> bool {
    (1..=MAX_SHEET_IMAGE_DIM_PX).contains(&anchor.width_px)
        && (1..=MAX_SHEET_IMAGE_DIM_PX).contains(&anchor.height_px)
        && anchor.from_col < OoxmlCodec::MAX_XLSX_COLS
        && anchor.to_col < OoxmlCodec::MAX_XLSX_COLS
        && anchor.from_row < OoxmlCodec::MAX_XLSX_ROWS
        && anchor.to_row < OoxmlCodec::MAX_XLSX_ROWS
}

pub fn sync_image_px_from_grid(anchor: &mut ChartAnchor, grid: &SheetGrid<'_>) {
    let rows = grid.rows();
    let x0 = grid
        .col_left(anchor.from_col)
        .saturating_add(emu_to_px_rounded(anchor.col_off_emu));
    let y0 = rows
        .top(anchor.from_row)
        .saturating_add(emu_to_px_rounded(anchor.row_off_emu));
    let x1 = grid
        .col_left(anchor.to_col)
        .saturating_add(emu_to_px_rounded(anchor.to_col_off_emu));
    let y1 = rows
        .top(anchor.to_row)
        .saturating_add(emu_to_px_rounded(anchor.to_row_off_emu));
    anchor.left_px = x0.min(u64::from(u32::MAX)) as u32;
    anchor.top_px = y0.min(u64::from(u32::MAX)) as u32;
    if x1 > x0 {
        anchor.width_px = ((x1 - x0).min(u64::from(MAX_SHEET_IMAGE_DIM_PX)) as u32).max(1);
    }
    if y1 > y0 {
        anchor.height_px = ((y1 - y0).min(u64::from(MAX_SHEET_IMAGE_DIM_PX)) as u32).max(1);
    }
}

pub fn sync_image_grid_from_px(anchor: &mut ChartAnchor, grid: &SheetGrid<'_>) {
    let rows = grid.rows();
    let w = u64::from(anchor.width_px.clamp(1, MAX_SHEET_IMAGE_DIM_PX));
    let h = u64::from(anchor.height_px.clamp(1, MAX_SHEET_IMAGE_DIM_PX));
    let left = u64::from(anchor.left_px);
    let top = u64::from(anchor.top_px);
    (anchor.from_col, anchor.col_off_emu) = grid.col_at(left);
    (anchor.from_row, anchor.row_off_emu) = px_to_row_and_emu(top, rows);
    (anchor.to_col, anchor.to_col_off_emu) = grid.col_at(left.saturating_add(w));
    (anchor.to_row, anchor.to_row_off_emu) = px_to_row_and_emu(top.saturating_add(h), rows);
}

pub fn effective_image_two_cell(anchor: &ChartAnchor, grid: &SheetGrid<'_>) -> AnchorCells {
    let mut copy = *anchor;
    copy.settle(grid, sync_image_grid_from_px);
    copy.cells()
}

/// Validates workbook and per-sheet floating image resource budgets fail-closed.
pub fn validate_workbook_sheet_images(stylings: &[SheetStyling]) -> Result<(), EasyOfficeError> {
    let mut total_count = 0usize;
    let mut total_bytes = 0usize;
    for st in stylings {
        if st.images.len() > MAX_SHEET_IMAGES_PER_SHEET {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 그림 수({})가 허용 상한({MAX_SHEET_IMAGES_PER_SHEET})을 초과했습니다.",
                st.images.len()
            )));
        }
        total_count = total_count.saturating_add(st.images.len());
        if total_count > MAX_WORKBOOK_SHEET_IMAGES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "통합 문서 전체 그림 수({total_count})가 허용 상한({MAX_WORKBOOK_SHEET_IMAGES})을 초과했습니다."
            )));
        }
        for img in &st.images {
            total_bytes = total_bytes.saturating_add(img.image.bytes().len());
            if total_bytes > MAX_WORKBOOK_SHEET_IMAGE_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "통합 문서 그림 총 크기({total_bytes}바이트)가 허용 상한({MAX_WORKBOOK_SHEET_IMAGE_BYTES}바이트)을 초과했습니다."
                )));
            }
            if !img.within_bounds() {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "시트 그림 '{}'의 메타데이터 또는 크기 예산이 허용 상한을 초과했습니다.",
                    img.id
                )));
            }
        }
        if let Some(bg) = st.background.as_ref() {
            if bg.bytes().len() > MAX_IMAGE_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "시트 배경 그림 크기({}바이트)가 허용 상한({MAX_IMAGE_BYTES}바이트)을 초과했습니다.",
                    bg.bytes().len()
                )));
            }
            total_bytes = total_bytes.saturating_add(bg.bytes().len());
            if total_bytes > MAX_WORKBOOK_SHEET_IMAGE_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "통합 문서 그림 총 크기({total_bytes}바이트)가 허용 상한({MAX_WORKBOOK_SHEET_IMAGE_BYTES}바이트)을 초과했습니다."
                )));
            }
        }
    }
    Ok(())
}

/// Validates workbook and per-sheet cell note budgets and cell bounds fail-closed.
pub fn validate_workbook_notes(stylings: &[SheetStyling]) -> Result<(), EasyOfficeError> {
    let mut total_notes = 0usize;
    for st in stylings {
        if st.notes.len() > MAX_NOTES_PER_SHEET {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 메모 수({})가 허용 상한({MAX_NOTES_PER_SHEET})을 초과했습니다.",
                st.notes.len()
            )));
        }
        total_notes = total_notes.saturating_add(st.notes.len());
        if total_notes > MAX_WORKBOOK_NOTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "통합 문서 전체 메모 수({total_notes})가 허용 상한({MAX_WORKBOOK_NOTES})을 초과했습니다."
            )));
        }
        for (&packed, note) in &st.notes {
            let (row, col) = unpack_cell_pos(packed);
            if row >= OoxmlCodec::MAX_XLSX_ROWS || col >= OoxmlCodec::MAX_XLSX_COLS {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "시트 메모 좌표({row}, {col})가 XLSX 허용 범위를 초과했습니다."
                )));
            }
            if !note.within_bounds() {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "시트 메모 작성자 또는 본문 길이가 허용 상한을 초과했습니다.".to_string(),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell_type::pack_cell_pos;

    #[test]
    fn note_coordinate_and_length_overflows_fail_closed() {
        let mut st = SheetStyling::default();
        st.notes.insert(
            pack_cell_pos(OoxmlCodec::MAX_XLSX_ROWS, 0),
            SheetCellNote::default(),
        );
        assert!(matches!(
            validate_workbook_notes(&[st]),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));

        let mut st2 = SheetStyling::default();
        st2.notes.insert(
            pack_cell_pos(0, 0),
            SheetCellNote {
                author: "a".repeat(MAX_NOTE_AUTHOR_BYTES + 1),
                text: String::new(),
                visible: false,
            },
        );
        assert!(matches!(
            validate_workbook_notes(&[st2]),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
    }
}
