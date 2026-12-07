//! PDF vector rendering for worksheet floating shapes and text boxes (`PD-425`).

use std::fmt::Write;

use super::SheetShapeKind;
use crate::pdf_laid::{fit_text, width_pt, Canvas};
use crate::pdf_sheet_media::resolve_overlay_rect;
use crate::sheet_styling::sheet_media_notes::effective_image_two_cell;
use crate::sheet_styling::sheet_object_arrange::SheetObjectTransform;
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::SheetStyling;

fn blend_rgb(a: u32, b: u32, t: f64) -> u32 {
    let lerp = |ca: u32, cb: u32| -> u32 {
        (f64::from(ca) + (f64::from(cb) - f64::from(ca)) * t)
            .round()
            .clamp(0.0, 255.0) as u32
    };
    (lerp((a >> 16) & 0xFF, (b >> 16) & 0xFF) << 16)
        | (lerp((a >> 8) & 0xFF, (b >> 8) & 0xFF) << 8)
        | lerp(a & 0xFF, b & 0xFF)
}

fn rgb_pdf_triplet(rgb: u32) -> String {
    let r = f64::from((rgb >> 16) & 0xFF) / 255.0;
    let g = f64::from((rgb >> 8) & 0xFF) / 255.0;
    let b = f64::from(rgb & 0xFF) / 255.0;
    format!("{r:.4} {g:.4} {b:.4}")
}

fn build_shape_path_ops(kind: SheetShapeKind, x: f64, y: f64, w: f64, h: f64) -> String {
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    match kind {
        SheetShapeKind::Rect | SheetShapeKind::TextBox | SheetShapeKind::RoundRect => {
            format!("{x:.2} {y:.2} {w:.2} {h:.2} re")
        }
        SheetShapeKind::Ellipse => {
            let (rx, ry) = (w * 0.5, h * 0.5);
            let (kx, ky) = (rx * 0.55228475, ry * 0.55228475);
            format!(
                "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                 {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                 {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c \
                 {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c h",
                cx,
                y + h,
                cx + kx,
                y + h,
                x + w,
                cy + ky,
                x + w,
                cy,
                x + w,
                cy - ky,
                cx + kx,
                y,
                cx,
                y,
                cx - kx,
                y,
                x,
                cy - ky,
                x,
                cy,
                x,
                cy + ky,
                cx - kx,
                y + h,
                cx,
                y + h,
            )
        }
        SheetShapeKind::Triangle => format!(
            "{cx:.2} {:.2} m {:.2} {y:.2} l {x:.2} {y:.2} l h",
            y + h,
            x + w
        ),
        SheetShapeKind::Diamond => format!(
            "{cx:.2} {:.2} m {:.2} {cy:.2} l {cx:.2} {y:.2} l {x:.2} {cy:.2} l h",
            y + h,
            x + w
        ),
        SheetShapeKind::RightArrow => {
            let shaft_x = x + w * 0.62;
            let y_lo = y + h * 0.25;
            let y_hi = y + h * 0.75;
            format!(
                "{x:.2} {y_hi:.2} m {shaft_x:.2} {y_hi:.2} l {shaft_x:.2} {:.2} l {:.2} {cy:.2} l {shaft_x:.2} {y:.2} l {shaft_x:.2} {y_lo:.2} l {x:.2} {y_lo:.2} l h",
                y + h,
                x + w
            )
        }
        SheetShapeKind::Callout => {
            let box_y = y + h * 0.22;
            format!(
                "{x:.2} {:.2} m {:.2} {:.2} l {:.2} {box_y:.2} l {:.2} {box_y:.2} l {:.2} {y:.2} l {:.2} {box_y:.2} l {x:.2} {box_y:.2} l h",
                y + h,
                x + w,
                y + h,
                x + w,
                x + w * 0.36,
                x + w * 0.18,
                x + w * 0.22
            )
        }
    }
}

/// Renders worksheet floating shapes and text boxes onto the PDF page canvas (`PD-425`).
#[expect(
    clippy::too_many_arguments,
    reason = "PDF floating shape renderer takes canvas, styling, grid geometry, page axes, and scale explicitly"
)]
pub(crate) fn draw_sheet_floating_shapes(
    canvas: &mut Canvas,
    styling: &SheetStyling,
    grid: &SheetGrid<'_>,
    page_cols: &[u32],
    page_rows: &[u32],
    col_xs: &[f64],
    row_ys: &[f64],
    area_rows: (u32, &[f64]),
    scale: f64,
) {
    if styling.shapes.is_empty()
        || page_cols.is_empty()
        || page_rows.is_empty()
        || col_xs.len() != page_cols.len() + 1
        || row_ys.len() != page_rows.len() + 1
    {
        return;
    }
    let page_bounds = (
        page_cols.iter().copied().min().unwrap_or(0),
        page_cols.iter().copied().max().unwrap_or(0),
        page_rows.iter().copied().min().unwrap_or(0),
        page_rows.iter().copied().max().unwrap_or(0),
    );
    for shape in &styling.shapes {
        if shape.hidden || styling.object_arrange.is_hidden(&shape.id) {
            continue;
        }
        let cells = effective_image_two_cell(&shape.anchor, grid);
        let Some((x, y, w, h)) = resolve_overlay_rect(
            &shape.anchor,
            cells,
            page_bounds,
            page_cols,
            page_rows,
            col_xs,
            row_ys,
            styling,
            area_rows,
            scale,
            (scale, 6.0 * scale, 6.0 * scale),
        ) else {
            continue;
        };
        let path = build_shape_path_ops(shape.kind, x, y, w, h);
        let has_fill = shape.gradient.is_some() || shape.fill_rgb.is_some();
        let has_stroke = shape.stroke_rgb.is_some() && shape.stroke_width_centipt > 0;
        let tf = styling
            .object_arrange
            .transforms
            .get(&shape.id)
            .copied()
            .unwrap_or(SheetObjectTransform {
                rot_deg: shape.rot_deg,
                flip_h: shape.flip_h,
                flip_v: shape.flip_v,
            });
        let ctm = if tf.is_identity() {
            String::new()
        } else {
            let (cx, cy) = (x + w * 0.5, y + h * 0.5);
            let rad = -(f64::from(tf.rot_deg % 360)).to_radians();
            let (c, s) = (rad.cos(), rad.sin());
            let sx = if tf.flip_h { -1.0 } else { 1.0 };
            let sy = if tf.flip_v { -1.0 } else { 1.0 };
            let (a, b, cc, d) = (c * sx, s * sx, -s * sy, c * sy);
            let e = cx - a * cx - cc * cy;
            let f = cy - b * cx - d * cy;
            format!("{a:.5} {b:.5} {cc:.5} {d:.5} {e:.2} {f:.2} cm ")
        };
        if has_fill || has_stroke {
            let mut op = format!("q {ctm}");
            if let Some(grad) = shape.gradient {
                let mid = blend_rgb(grad.from_rgb, grad.to_rgb, 0.5);
                let _ = write!(op, "{} rg ", rgb_pdf_triplet(mid));
            } else if let Some(fill) = shape.fill_rgb {
                let _ = write!(op, "{} rg ", rgb_pdf_triplet(fill));
            }
            if let Some(stroke) = shape.stroke_rgb.filter(|_| has_stroke) {
                let lw = (f64::from(shape.stroke_width_centipt) / 100.0 * scale).max(0.25);
                let _ = write!(op, "{} RG {lw:.2} w ", rgb_pdf_triplet(stroke));
            }
            let paint = match (has_fill, has_stroke) {
                (true, true) => "B",
                (true, false) => "f",
                (false, true) => "S",
                (false, false) => "n",
            };
            let _ = write!(op, "{path} {paint} Q");
            canvas.push_raw_op(op);
        }
        if !shape.text.trim().is_empty() {
            let font_sz = (f64::from(shape.font_size_pt) * scale).clamp(5.0, (h * 0.45).max(5.0));
            let line_h = font_sz * 1.25;
            let lines: Vec<&str> = shape.text.split('\n').take(16).collect();
            let total_h = line_h * lines.len() as f64;
            let start_y = y + (h + total_h) * 0.5 - font_sz;
            for (i, line) in lines.iter().enumerate() {
                let fitted = fit_text(line, (w - 8.0 * scale).max(4.0), font_sz);
                if fitted.is_empty() {
                    continue;
                }
                let lw = width_pt(&fitted, font_sz);
                let tx = x + ((w - lw) * 0.5).max(4.0 * scale);
                let ty = start_y - (i as f64) * line_h;
                if ty >= y + 1.0 && ty <= y + h - 1.0 {
                    canvas.colored_text(tx, ty, font_sz, &fitted, shape.text_rgb);
                }
            }
        }
    }
}
