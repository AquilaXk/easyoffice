//! Spreadsheet floating image XObjects and cell note indicators for PDF output (`PD-256`).

use std::collections::HashMap;

use crate::pdf_image::PdfImageObject;
use crate::pdf_laid::{fit_text, row_height_pt, width_pt, Canvas, PDF_PT_PER_PX};
use crate::sheet_styling::sheet_chart::{col_left_px, SheetCellIndex, EMU_PER_PX};
use crate::sheet_styling::sheet_media_notes::effective_image_two_cell;
use crate::sheet_styling::sheet_row_offsets::{RowOffsets, SheetGrid};
use crate::{pack_cell_pos, AnchorCells, AnchorEdit, ChartAnchor, OdsUnpacked, SheetStyling};

const NOTE_TRIANGLE_RGB: &str = "0.82 0.14 0.14";
const FALLBACK_BG_RGB: u32 = 0xF8FAFC;
const FALLBACK_BORDER_RGB: u32 = 0x94A3B8;
const FALLBACK_TEXT_RGB: u32 = 0x334155;

fn emu_to_pt(emu: u32, scale: f64) -> f64 {
    (f64::from(emu) / EMU_PER_PX as f64) * PDF_PT_PER_PX * scale
}

fn col_width_pt(styling: &SheetStyling, col: u32, scale: f64) -> f64 {
    if styling
        .hidden_cols
        .iter()
        .any(|&(a, b)| a <= col && col <= b)
    {
        return 0.0;
    }
    f64::from(styling.col_px(col)) * PDF_PT_PER_PX * scale
}

pub(crate) fn x_at_col(
    col: u32,
    page_cols: &[u32],
    col_xs: &[f64],
    styling: &SheetStyling,
    scale: f64,
) -> f64 {
    let pos = page_cols.partition_point(|&c| c < col);
    if let Some(&page_col) = page_cols.get(pos) {
        if page_col == col {
            return col_xs[pos];
        }
        let mut x = col_xs[pos];
        let mut c = col;
        while c < page_col {
            x -= col_width_pt(styling, c, scale);
            c += 1;
        }
        return x;
    }
    let last = *page_cols.last().unwrap();
    let mut x = *col_xs.last().unwrap();
    let mut c = last + 1;
    while c < col {
        x += col_width_pt(styling, c, scale);
        c += 1;
    }
    x
}

#[inline]
fn area_row_height_pt(
    styling: &SheetStyling,
    row: u32,
    area_rows: (u32, &[f64]),
    scale: f64,
) -> f64 {
    if let Some(offset) = row.checked_sub(area_rows.0) {
        if let Some(&h) = area_rows.1.get(offset as usize) {
            return h * scale;
        }
    }
    row_height_pt(styling, row, scale)
}

pub(crate) fn y_at_row(
    row: u32,
    page_rows: &[u32],
    row_ys: &[f64],
    styling: &SheetStyling,
    area_rows: (u32, &[f64]),
    scale: f64,
) -> f64 {
    let pos = page_rows.partition_point(|&r| r < row);
    if let Some(&page_row) = page_rows.get(pos) {
        if page_row == row {
            return row_ys[pos];
        }
        let mut y = row_ys[pos];
        let mut r = row;
        while r < page_row {
            y += area_row_height_pt(styling, r, area_rows, scale);
            r += 1;
        }
        return y;
    }
    let last = *page_rows.last().unwrap();
    let mut y = *row_ys.last().unwrap();
    let mut r = last + 1;
    while r < row {
        y -= area_row_height_pt(styling, r, area_rows, scale);
        r += 1;
    }
    y
}

fn visible_col_left_pt(styling: &SheetStyling, col: u32, scale: f64) -> f64 {
    let mut px = col_left_px(col, &styling.columns, styling.default_col_px());
    for &(a, b) in &styling.hidden_cols {
        if a < col {
            let end = b.min(col - 1);
            for hc in a..=end {
                px = px.saturating_sub(u64::from(styling.col_px(hc)));
            }
        }
    }
    px as f64 * PDF_PT_PER_PX * scale
}

fn sheet_origin(
    page_cols: &[u32],
    page_rows: &[u32],
    col_xs: &[f64],
    row_ys: &[f64],
    styling: &SheetStyling,
    area_rows: (u32, &[f64]),
    scale: f64,
) -> (f64, f64) {
    let last_c_idx = page_cols.len() - 1;
    let ox = col_xs[last_c_idx] - visible_col_left_pt(styling, page_cols[last_c_idx], scale);

    let last_r_idx = page_rows.len() - 1;
    let ref_row = page_rows[last_r_idx];
    let mut oy = row_ys[last_r_idx];
    if ref_row >= area_rows.0 && ref_row - area_rows.0 <= 16_384 {
        for r in area_rows.0..ref_row {
            oy += area_row_height_pt(styling, r, area_rows, scale);
        }
        if area_rows.0 <= 8_192 {
            for r in 0..area_rows.0 {
                oy += row_height_pt(styling, r, scale);
            }
        } else {
            oy += SheetGrid::of(styling).rows().top(area_rows.0) as f64 * PDF_PT_PER_PX * scale;
        }
    } else {
        oy += SheetGrid::of(styling).rows().top(ref_row) as f64 * PDF_PT_PER_PX * scale;
    }
    (ox, oy)
}

/// Resolves the PDF rectangle `(x_left, y_bottom, w, h)` for a floating image or chart on the
/// current page (`TwoCell`, `OneCell`, `Absolute`, or pixel-only anchor).
#[expect(
    clippy::too_many_arguments,
    reason = "PDF sheet overlay resolver takes anchor and page bounds explicitly"
)]
pub(crate) fn resolve_overlay_rect(
    anchor: &ChartAnchor,
    (fc, fr, fce, fre, tc, tr, tce, tre): AnchorCells,
    (min_col, max_col, min_row, max_row): (u32, u32, u32, u32),
    page_cols: &[u32],
    page_rows: &[u32],
    col_xs: &[f64],
    row_ys: &[f64],
    styling: &SheetStyling,
    area_rows: (u32, &[f64]),
    scale: f64,
    (min_span_pt, min_w_pt, min_h_pt): (f64, f64, f64),
) -> Option<(f64, f64, f64, f64)> {
    if fc > max_col || tc < min_col || fr > max_row || tr < min_row {
        return None;
    }
    let fallback_w = (f64::from(anchor.width_px) * PDF_PT_PER_PX * scale).max(min_w_pt);
    let fallback_h = (f64::from(anchor.height_px) * PDF_PT_PER_PX * scale).max(min_h_pt);
    if anchor.edit_as == AnchorEdit::Absolute {
        let (ox, oy) = sheet_origin(
            page_cols, page_rows, col_xs, row_ys, styling, area_rows, scale,
        );
        let x_left = ox + f64::from(anchor.left_px) * PDF_PT_PER_PX * scale;
        let y_top = oy - f64::from(anchor.top_px) * PDF_PT_PER_PX * scale;
        return Some((x_left, y_top - fallback_h, fallback_w, fallback_h));
    }
    let x_left = x_at_col(fc, page_cols, col_xs, styling, scale) + emu_to_pt(fce, scale);
    let y_top = y_at_row(fr, page_rows, row_ys, styling, area_rows, scale) - emu_to_pt(fre, scale);
    let x_right = x_at_col(tc, page_cols, col_xs, styling, scale) + emu_to_pt(tce, scale);
    let y_bot_grid =
        y_at_row(tr, page_rows, row_ys, styling, area_rows, scale) - emu_to_pt(tre, scale);
    let two_cell = anchor.edit_as == AnchorEdit::TwoCell && anchor.has_explicit_grid();
    let w = if two_cell && x_right > x_left + min_span_pt {
        x_right - x_left
    } else {
        fallback_w
    };
    let h = if two_cell && y_top > y_bot_grid + min_span_pt {
        y_top - y_bot_grid
    } else {
        fallback_h
    };
    Some((x_left, y_top - h, w, h))
}

pub(crate) fn draw_sheet_notes_indicators(
    canvas: &mut Canvas,
    styling: &SheetStyling,
    page_cols: &[u32],
    page_rows: &[u32],
    col_xs: &[f64],
    row_ys: &[f64],
    scale: f64,
) {
    if styling.notes.is_empty()
        || page_cols.is_empty()
        || page_rows.is_empty()
        || col_xs.len() != page_cols.len() + 1
        || row_ys.len() != page_rows.len() + 1
    {
        return;
    }
    let min_col = page_cols.iter().copied().min().unwrap_or(0);
    let max_col = page_cols.iter().copied().max().unwrap_or(0);
    let mut col_lookup: HashMap<u32, usize> = HashMap::with_capacity(page_cols.len());
    for (idx, &c) in page_cols.iter().enumerate() {
        col_lookup.entry(c).or_insert(idx);
    }

    for (r_idx, &r) in page_rows.iter().enumerate() {
        let start = pack_cell_pos(r, min_col);
        let end = pack_cell_pos(r, max_col);
        for (&packed, _) in styling.notes.range(start..=end) {
            let c = (packed & 0xFFFF_FFFF) as u32;
            let Some(&c_idx) = col_lookup.get(&c) else {
                continue;
            };
            let right = col_xs[c_idx + 1];
            let left = col_xs[c_idx];
            let top = row_ys[r_idx];
            let bot = row_ys[r_idx + 1];
            let tri = (4.5 * scale)
                .min((right - left) * 0.45)
                .min((top - bot) * 0.45);
            if tri >= 1.0 {
                canvas.push_raw_op(format!(
                    "q {NOTE_TRIANGLE_RGB} rg {right:.2} {top:.2} m {:.2} {top:.2} l {right:.2} {:.2} l h f Q",
                    right - tri,
                    top - tri
                ));
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "PDF sheet media draws with explicit bounds and stream"
)]
pub(crate) fn draw_sheet_floating_images(
    canvas: &mut Canvas,
    styling: &SheetStyling,
    grid: &SheetGrid<'_>,
    page_cols: &[u32],
    page_rows: &[u32],
    col_xs: &[f64],
    row_ys: &[f64],
    area_rows: (u32, &[f64]),
    scale: f64,
) -> Vec<(String, PdfImageObject)> {
    let mut xobjects = Vec::new();
    if styling.images.is_empty()
        || page_cols.is_empty()
        || page_rows.is_empty()
        || col_xs.len() != page_cols.len() + 1
        || row_ys.len() != page_rows.len() + 1
    {
        return xobjects;
    }
    let page_bounds = (
        page_cols.iter().copied().min().unwrap_or(0),
        page_cols.iter().copied().max().unwrap_or(0),
        page_rows.iter().copied().min().unwrap_or(0),
        page_rows.iter().copied().max().unwrap_or(0),
    );

    for img in &styling.images {
        if styling.object_arrange.is_hidden(&img.id) {
            continue;
        }
        let cells = effective_image_two_cell(&img.anchor, grid);
        let Some((x_left, y_bottom, w, h)) = resolve_overlay_rect(
            &img.anchor,
            cells,
            page_bounds,
            page_cols,
            page_rows,
            col_xs,
            row_ys,
            styling,
            area_rows,
            scale,
            (scale, 4.0 * scale, 4.0 * scale),
        ) else {
            continue;
        };

        if let Some(pdf_obj) = crate::pdf_image::pdf_image_object(&img.image) {
            let res_name = format!("Im{}", xobjects.len() + 1);
            canvas.push_raw_op(format!(
                "q {w:.2} 0 0 {h:.2} {x_left:.2} {y_bottom:.2} cm /{res_name} Do Q"
            ));
            xobjects.push((res_name, pdf_obj));
        } else {
            canvas.fill_rect(x_left, y_bottom, w, h, FALLBACK_BG_RGB);
            canvas.stroke_rect(x_left, y_bottom, w, h, FALLBACK_BORDER_RGB, 0.75 * scale);
            let label = if img.alt.is_empty() {
                &img.name
            } else {
                &img.alt
            };
            let font_sz = (9.0 * scale).clamp(5.0, h * 0.45);
            let fitted = fit_text(label, (w - 6.0 * scale).max(4.0), font_sz);
            if !fitted.is_empty() {
                let lw = width_pt(&fitted, font_sz);
                let tx = x_left + ((w - lw) / 2.0).max(3.0 * scale);
                let ty = y_bottom + (h - font_sz) / 2.0;
                canvas.colored_text(tx, ty, font_sz, &fitted, FALLBACK_TEXT_RGB);
            }
        }
    }
    xobjects
}

fn expand_bounds(
    used: Option<(u32, u32, u32, u32)>,
    (r1, c1, r2, c2): (u32, u32, u32, u32),
    max_cells: u64,
) -> Option<(u32, u32, u32, u32)> {
    let next = used.map_or((r1, c1, r2, c2), |(ar1, ac1, ar2, ac2)| {
        (ar1.min(r1), ac1.min(c1), ar2.max(r2), ac2.max(c2))
    });
    let rows = u64::from(next.2.saturating_sub(next.0)).saturating_add(1);
    let cols = u64::from(next.3.saturating_sub(next.1)).saturating_add(1);
    if rows.saturating_mul(cols) <= max_cells {
        Some(next)
    } else {
        used
    }
}

pub(crate) fn extend_used_bounds(
    mut used: Option<(u32, u32, u32, u32)>,
    styling: &SheetStyling,
    max_cells: u64,
) -> Option<(u32, u32, u32, u32)> {
    let grid = SheetGrid::of(styling);
    for ch in &styling.charts {
        if styling.object_arrange.is_hidden(&ch.id) {
            continue;
        }
        let (fc, fr, _, _, tc, tr, _, _) = ch.anchor.effective_two_cell(&grid);
        used = expand_bounds(used, (fr, fc, tr, tc), max_cells);
    }
    for img in &styling.images {
        if styling.object_arrange.is_hidden(&img.id) {
            continue;
        }
        let (fc, fr, _, _, tc, tr, _, _) = effective_image_two_cell(&img.anchor, &grid);
        used = expand_bounds(used, (fr, fc, tr, tc), max_cells);
    }
    for shape in &styling.shapes {
        if shape.hidden || styling.object_arrange.is_hidden(&shape.id) {
            continue;
        }
        let (fc, fr, _, _, tc, tr, _, _) = effective_image_two_cell(&shape.anchor, &grid);
        used = expand_bounds(used, (fr, fc, tr, tc), max_cells);
    }
    for &packed in styling.notes.keys() {
        let r = (packed >> 32) as u32;
        let c = (packed & 0xFFFF_FFFF) as u32;
        used = expand_bounds(used, (r, c, r, c), max_cells);
    }
    for group in &styling.sparklines.groups {
        for sp in &group.sparklines {
            used = expand_bounds(used, (sp.row, sp.col, sp.row, sp.col), max_cells);
        }
    }
    used
}

#[expect(
    clippy::too_many_arguments,
    reason = "PDF sheet media draws with explicit bounds and stream"
)]
pub(crate) fn render_sheet_overlays(
    canvas: &mut Canvas,
    sheet_name: &str,
    sheets: &[OdsUnpacked],
    cell_index: &SheetCellIndex<'_>,
    styling: &SheetStyling,
    page_cols: &[u32],
    page_rows: &[u32],
    xs: &[f64],
    ys: &[f64],
    area_rows: (u32, &[f64]),
    head_w: f64,
    head_h: f64,
    scale: f64,
) -> Vec<(String, PdfImageObject)> {
    let col_xs = if head_w > 0.0 && xs.len() > 1 {
        &xs[1..]
    } else {
        xs
    };
    let row_ys = if head_h > 0.0 && ys.len() > 1 {
        &ys[1..]
    } else {
        ys
    };
    draw_sheet_notes_indicators(canvas, styling, page_cols, page_rows, col_xs, row_ys, scale);
    if !styling.sparklines.groups.is_empty() {
        crate::pdf_sheet_sparkline::draw_sheet_sparklines(
            canvas, sheet_name, cell_index, styling, page_cols, page_rows, col_xs, row_ys, scale,
        );
    }
    if styling.charts.is_empty() && styling.images.is_empty() && styling.shapes.is_empty() {
        return Vec::new();
    }
    let grid = match RowOffsets::of_with_area_pt(styling, area_rows.0, area_rows.1) {
        Some(offsets) => SheetGrid::new(&styling.columns, styling.default_col_px(), offsets),
        None => SheetGrid::of(styling),
    };
    if !styling.charts.is_empty() {
        crate::pdf_chart::draw_sheet_charts(
            canvas, sheet_name, sheets, cell_index, styling, &grid, page_cols, page_rows, col_xs,
            row_ys, area_rows, scale,
        );
    }
    let xobjects = draw_sheet_floating_images(
        canvas, styling, &grid, page_cols, page_rows, col_xs, row_ys, area_rows, scale,
    );
    if !styling.shapes.is_empty() {
        crate::sheet_styling::sheet_shapes::draw_sheet_floating_shapes(
            canvas, styling, &grid, page_cols, page_rows, col_xs, row_ys, area_rows, scale,
        );
    }
    xobjects
}
