//! Vector PDF sparkline renderer for spreadsheet cells (`PD-428`).
//! Draws `Line`, `Column`, and `WinLoss` sparkline groups inside each visible sparkline cell box.

use crate::pdf_laid::{row_height_pt, Canvas, PDF_PT_PER_PX};
use crate::sheet_styling::sheet_chart::SheetCellIndex;
use crate::sheet_styling::sheet_sparkline::{
    AxisBound, EmptyCells, Sparkline, SparklineGroup, SparklineKind, MAX_SPARKLINE_DATA_CELLS,
};
use crate::SheetStyling;

fn parse_data_ref<'a>(
    raw: &'a str,
    fallback_sheet: &'a str,
) -> Option<(&'a str, u32, u32, u32, u32)> {
    let (sheet, range_part) = match raw.rsplit_once('!') {
        Some((s, r)) => (s.trim().trim_matches('\''), r.trim()),
        None => (fallback_sheet, raw.trim()),
    };
    let clean = range_part.replace('$', "");
    let b = crate::CellBox::parse(&clean)?;
    let count =
        u64::from(b.row1.saturating_sub(b.row0) + 1) * u64::from(b.col1.saturating_sub(b.col0) + 1);
    if count == 0 || count > MAX_SPARKLINE_DATA_CELLS {
        return None;
    }
    Some((sheet, b.row0, b.col0, b.row1, b.col1))
}

fn read_values(
    spark: &Sparkline,
    sheet_name: &str,
    cell_index: &SheetCellIndex<'_>,
    empty: EmptyCells,
    rtl: bool,
) -> Vec<Option<f64>> {
    let Some((target_sheet, r0, c0, r1, c1)) = parse_data_ref(&spark.data, sheet_name) else {
        return Vec::new();
    };
    let mut vals = Vec::new();
    for r in r0..=r1 {
        for c in c0..=c1 {
            let raw = cell_index.get(target_sheet, r, c).unwrap_or("");
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                vals.push(match empty {
                    EmptyCells::Zero => Some(0.0),
                    EmptyCells::Gap | EmptyCells::Span => None,
                });
            } else {
                let parsed = trimmed
                    .replace(',', "")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite());
                vals.push(parsed.or(match empty {
                    EmptyCells::Zero => Some(0.0),
                    EmptyCells::Gap | EmptyCells::Span => None,
                }));
            }
        }
    }
    if rtl {
        vals.reverse();
    }
    vals
}

fn bounds_of(
    vals: &[Option<f64>],
    group_min: Option<f64>,
    group_max: Option<f64>,
    min_bound: AxisBound,
    max_bound: AxisBound,
) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for v in vals.iter().flatten().copied() {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if !lo.is_finite() || !hi.is_finite() {
        return (0.0, 1.0);
    }
    let eff_min = match min_bound {
        AxisBound::Individual => lo,
        AxisBound::Group => group_min.unwrap_or(lo),
        AxisBound::Custom(v) => v,
    };
    let eff_max = match max_bound {
        AxisBound::Individual => hi,
        AxisBound::Group => group_max.unwrap_or(hi),
        AxisBound::Custom(v) => v,
    };
    if (eff_max - eff_min).abs() < 1e-12 {
        (eff_min - 1.0, eff_max + 1.0)
    } else if eff_max < eff_min {
        (eff_max, eff_min)
    } else {
        (eff_min, eff_max)
    }
}

fn draw_sparkline_cell(
    canvas: &mut Canvas,
    group: &SparklineGroup,
    vals: &[Option<f64>],
    (g_min, g_max): (Option<f64>, Option<f64>),
    (x, y, w, h): (f64, f64, f64, f64),
    scale: f64,
) {
    if vals.is_empty() || w < 4.0 || h < 4.0 {
        return;
    }
    let pad_x = (2.0 * scale).min(w * 0.15);
    let pad_y = (2.0 * scale).min(h * 0.18);
    let ix = x + pad_x;
    let iy = y + pad_y;
    let iw = (w - 2.0 * pad_x).max(1.0);
    let ih = (h - 2.0 * pad_y).max(1.0);
    let (lo, hi) = bounds_of(vals, g_min, g_max, group.min, group.max);
    let span = (hi - lo).max(1e-12);
    let y_of = |v: f64| iy + ((v - lo) / span).clamp(0.0, 1.0) * ih;
    let n = vals.len();

    if group.display_x_axis && lo <= 0.0 && hi >= 0.0 {
        let ay = y_of(0.0);
        canvas.stroke_line(
            ix,
            ay,
            ix + iw,
            ay,
            group.colors.axis,
            (0.5 * scale).max(0.35),
        );
    }

    let mut max_idx = None;
    let mut min_idx = None;
    let mut max_v = f64::NEG_INFINITY;
    let mut min_v = f64::INFINITY;
    for (i, v) in vals.iter().enumerate() {
        if let Some(val) = *v {
            if val > max_v {
                max_v = val;
                max_idx = Some(i);
            }
            if val < min_v {
                min_v = val;
                min_idx = Some(i);
            }
        }
    }

    match group.kind {
        SparklineKind::Line => {
            let lw = (group.line_weight * scale).clamp(0.4, 3.0);
            let mut seg: Vec<(f64, f64)> = Vec::with_capacity(n);
            for (i, v) in vals.iter().enumerate() {
                let px = if n == 1 {
                    ix + iw * 0.5
                } else {
                    ix + (i as f64 / (n - 1) as f64) * iw
                };
                match v {
                    Some(val) => seg.push((px, y_of(*val))),
                    None if group.empty_cells == EmptyCells::Gap => {
                        if seg.len() >= 2 {
                            canvas.stroke_polyline(&seg, group.colors.series, lw);
                        }
                        seg.clear();
                    }
                    None => {}
                }
            }
            if seg.len() >= 2 {
                canvas.stroke_polyline(&seg, group.colors.series, lw);
            }
            if group.markers
                || group.high
                || group.low
                || group.first
                || group.last
                || group.negative
            {
                let dot = (1.6 * scale).clamp(1.0, 3.0);
                for (i, v) in vals.iter().enumerate() {
                    let Some(val) = *v else { continue };
                    let color = if group.high && max_idx == Some(i) {
                        Some(group.colors.high)
                    } else if group.low && min_idx == Some(i) {
                        Some(group.colors.low)
                    } else if group.first && i == 0 {
                        Some(group.colors.first)
                    } else if group.last && i + 1 == n {
                        Some(group.colors.last)
                    } else if group.negative && val < 0.0 {
                        Some(group.colors.negative)
                    } else if group.markers {
                        Some(group.colors.markers)
                    } else {
                        None
                    };
                    if let Some(rgb) = color {
                        let px = if n == 1 {
                            ix + iw * 0.5
                        } else {
                            ix + (i as f64 / (n - 1) as f64) * iw
                        };
                        let py = y_of(val);
                        canvas.fill_rect(px - dot * 0.5, py - dot * 0.5, dot, dot, rgb);
                    }
                }
            }
        }
        SparklineKind::Column | SparklineKind::WinLoss => {
            let slot = iw / n as f64;
            let bar_w = (slot * 0.72).max(0.8);
            let gap = (slot - bar_w) * 0.5;
            let base_y = if group.kind == SparklineKind::WinLoss {
                iy + ih * 0.5
            } else {
                y_of(0.0)
            };
            for (i, v) in vals.iter().enumerate() {
                let Some(val) = *v else { continue };
                let bx = ix + i as f64 * slot + gap;
                let (by, bh) = if group.kind == SparklineKind::WinLoss {
                    if val > 0.0 {
                        (base_y, ih * 0.45)
                    } else if val < 0.0 {
                        (base_y - ih * 0.45, ih * 0.45)
                    } else {
                        continue;
                    }
                } else {
                    let py = y_of(val);
                    (py.min(base_y), (py - base_y).abs().max(0.6))
                };
                let rgb = if group.high && max_idx == Some(i) {
                    group.colors.high
                } else if group.low && min_idx == Some(i) {
                    group.colors.low
                } else if group.first && i == 0 {
                    group.colors.first
                } else if group.last && i + 1 == n {
                    group.colors.last
                } else if group.negative && val < 0.0 {
                    group.colors.negative
                } else {
                    group.colors.series
                };
                canvas.fill_rect(bx, by, bar_w, bh, rgb);
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "PDF sparkline renderer takes canvas, sheet cell index, styling, and page axis coordinates explicitly"
)]
pub(crate) fn draw_sheet_sparklines(
    canvas: &mut Canvas,
    sheet_name: &str,
    cell_index: &SheetCellIndex<'_>,
    styling: &SheetStyling,
    page_cols: &[u32],
    page_rows: &[u32],
    col_xs: &[f64],
    row_ys: &[f64],
    scale: f64,
) {
    if styling.sparklines.groups.is_empty() || page_cols.is_empty() || page_rows.is_empty() {
        return;
    }
    for group in &styling.sparklines.groups {
        let need_group_bounds =
            matches!(group.min, AxisBound::Group) || matches!(group.max, AxisBound::Group);
        let (mut g_min, mut g_max) = (f64::INFINITY, f64::NEG_INFINITY);
        let series: Vec<(&Sparkline, Vec<Option<f64>>)> = group
            .sparklines
            .iter()
            .filter_map(|sp| {
                let on_page = page_rows.binary_search(&sp.row).is_ok()
                    && page_cols.binary_search(&sp.col).is_ok();
                if !on_page && !need_group_bounds {
                    return None;
                }
                let vals = read_values(
                    sp,
                    sheet_name,
                    cell_index,
                    group.empty_cells,
                    group.right_to_left,
                );
                if need_group_bounds {
                    for v in vals.iter().flatten().copied() {
                        g_min = g_min.min(v);
                        g_max = g_max.max(v);
                    }
                }
                on_page.then_some((sp, vals))
            })
            .collect();
        let g_bounds = (
            g_min.is_finite().then_some(g_min),
            g_max.is_finite().then_some(g_max),
        );
        for (sp, vals) in series {
            let Ok(r_idx) = page_rows.binary_search(&sp.row) else {
                continue;
            };
            let Ok(c_idx) = page_cols.binary_search(&sp.col) else {
                continue;
            };
            let x = col_xs[c_idx];
            let y_top = row_ys[r_idx];
            let w = f64::from(styling.col_px(sp.col)) * PDF_PT_PER_PX * scale;
            let h = row_height_pt(styling, sp.row, scale);
            draw_sparkline_cell(canvas, group, &vals, g_bounds, (x, y_top - h, w, h), scale);
        }
    }
}
