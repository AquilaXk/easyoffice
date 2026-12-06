//! Sheet PDF page layout and rendering, split from `pdf_laid.rs`.

use super::*;

fn col_name(col: u32) -> String {
    let mut buf = [0u8; 4];
    crate::rtf_xml_helpers::write_col_letters(&mut buf, col as usize).to_string()
}

fn in_runs(runs: &[(u32, u32)], i: u32) -> bool {
    runs.iter().any(|&(a, b)| a <= i && i <= b)
}

/// The PDF of a workbook as its page setups print it. `sheets` are the displayed cells of each sheet (zero-based row and
/// column); a sheet without a setup prints its used range on A4 with 10 mm margins, turned when it is wide.
pub(crate) fn encode_sheet_pdf(
    title: &str,
    sheets: &[crate::OdsUnpacked],
    stylings: &[SheetStyling],
    shown: &[SheetShown],
) -> Result<Vec<u8>, EasyOfficeError> {
    // A height the file formats cannot hold would make a row (or a page of them) of any size.
    if !stylings.iter().all(|s| {
        crate::row_heights_within_bounds(
            &s.row_heights,
            s.default_row_height,
            crate::OoxmlCodec::MAX_XLSX_ROWS,
        )
    }) {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 행 높이가 허용 범위를 초과하여 저장할 수 없습니다.".to_string(),
        ));
    }
    crate::sheet_styling::sheet_chart::validate_workbook_charts(stylings)?;
    crate::sheet_styling::sheet_media_notes::validate_workbook_sheet_images(stylings)?;
    crate::sheet_styling::sheet_media_notes::validate_workbook_notes(stylings)?;
    let cell_index = crate::sheet_styling::sheet_chart::SheetCellIndex::build(sheets);
    let mut entries: Vec<PdfLaidPage> = Vec::new();
    let mut printed_cells = 0u64;
    for (index, (sheet_name, cells)) in sheets.iter().enumerate() {
        let styling = stylings.get(index);
        let page = styling.map(|s| s.page.clone()).unwrap_or_default();
        let by_cell: HashMap<(u32, u32), &str> = cells
            .iter()
            .map(|(r, c, t)| ((*r, *c), t.as_str()))
            .collect();
        let mut used = cells.iter().fold(None, |acc: Option<Area>, &(r, c, _)| {
            Some(acc.map_or(
                Area {
                    r1: r,
                    c1: c,
                    r2: r,
                    c2: c,
                },
                |a| Area {
                    r1: a.r1.min(r),
                    c1: a.c1.min(c),
                    r2: a.r2.max(r),
                    c2: a.c2.max(c),
                },
            ))
        });
        if page.print_area.is_empty() {
            if let Some(st) = styling {
                let tuple_used = used.map(|a| (a.r1, a.c1, a.r2, a.c2));
                used = crate::pdf_sheet_media::extend_used_bounds(tuple_used, st, MAX_SHEET_CELLS)
                    .map(|(r1, c1, r2, c2)| Area { r1, c1, r2, c2 });
            }
        }
        let areas: Vec<Area> = if page.print_area.is_empty() {
            used.into_iter().collect()
        } else {
            page.print_area
                .iter()
                .map(|b| Area {
                    r1: b.row0,
                    c1: b.col0,
                    r2: b.row1,
                    c2: b.col1,
                })
                .collect()
        };
        let wide = used.is_some_and(|u| {
            u.c2.checked_sub(u.c1)
                .and_then(|d| d.checked_add(1))
                .is_some_and(|w| w > WIDE_SHEET_COLUMNS)
        });
        let setup = if page.is_default() && wide {
            SheetPage {
                landscape: true,
                ..SheetPage::default()
            }
        } else {
            page.clone()
        };
        for area in areas {
            let (Some(rows), Some(cols)) = (
                area.r2.checked_sub(area.r1).and_then(|d| d.checked_add(1)),
                area.c2.checked_sub(area.c1).and_then(|d| d.checked_add(1)),
            ) else {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "인쇄 범위가 올바르지 않아 PDF로 저장할 수 없습니다.".to_string(),
                ));
            };
            let Some(next_cells) = u64::from(rows)
                .checked_mul(u64::from(cols))
                .and_then(|n| printed_cells.checked_add(n))
            else {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "인쇄 범위가 너무 커서 PDF로 저장할 수 없습니다.".to_string(),
                ));
            };
            printed_cells = next_cells;
            if printed_cells > MAX_SHEET_CELLS {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "인쇄 범위가 너무 커서 PDF로 저장할 수 없습니다.".to_string(),
                ));
            }
            sheet_area_pages(
                &mut entries,
                area,
                &setup,
                sheet_name,
                sheets,
                &cell_index,
                (styling, shown.get(index)),
                &by_cell,
                page.is_default(),
            )?;
        }
    }
    if entries.is_empty() {
        entries.push(Canvas::new(595.0, 842.0).into_laid(0));
    }
    let deflate =
        entries.iter().map(|e| e.content.len()).sum::<usize>() >= MIN_DEFLATED_SHEET_BYTES;
    for (i, entry) in entries.iter_mut().enumerate() {
        entry.page_number = i + 1;
        entry.deflate = deflate;
    }
    let entries: Vec<PdfPageEntry> = entries.into_iter().map(PdfPageEntry::Laid).collect();
    Ok(crate::PdfSerializer::serialize_entries(
        title, None, &entries,
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "explicit PDF page layout parameters"
)]
fn sheet_area_pages(
    entries: &mut Vec<PdfLaidPage>,
    area: Area,
    page: &SheetPage,
    sheet_name: &str,
    sheets: &[crate::OdsUnpacked],
    cell_index: &crate::sheet_styling::sheet_chart::SheetCellIndex<'_>,
    (styling, shown): (Option<&SheetStyling>, Option<&SheetShown>),
    cells: &HashMap<(u32, u32), &str>,
    unset: bool,
) -> Result<(), EasyOfficeError> {
    let (pw, ph) = page.paper_mm();
    let (paper_w, paper_h) = if page.landscape { (ph, pw) } else { (pw, ph) };
    let (paper_w, paper_h) = (paper_w * PT_PER_MM, paper_h * PT_PER_MM);
    let (m_top, m_bottom, m_left, m_right) = match (page.margins, unset) {
        (Some(m), _) => (
            f64::from(m.top) * PT_PER_MIL,
            f64::from(m.bottom) * PT_PER_MIL,
            f64::from(m.left) * PT_PER_MIL,
            f64::from(m.right) * PT_PER_MIL,
        ),
        _ => {
            let d = DEFAULT_SHEET_MARGIN_MM * PT_PER_MM;
            (d, d, d, d)
        }
    };
    let box_w = paper_w - m_left - m_right;
    let box_h = paper_h - m_top - m_bottom;
    if !box_w.is_finite() || box_w <= 0.0 || !box_h.is_finite() || box_h <= 0.0 {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 여백이 용지 크기를 초과하여 저장할 수 없습니다.".to_string(),
        ));
    }
    let hidden_rows = styling.map_or(&[][..], |s| &s.hidden_rows[..]);
    let hidden_cols = styling.map_or(&[][..], |s| &s.hidden_cols[..]);
    let col_sizes: Vec<f64> = (area.c1..=area.c2)
        .map(|c| {
            if in_runs(hidden_cols, c) {
                0.0
            } else {
                f64::from(styling.map_or(DEFAULT_COL_PX, |s| s.col_px(c))) * PT_PER_PX
            }
        })
        .collect();
    let mut row_sizes: Vec<f64> = (area.r1..=area.r2)
        .map(|r| {
            if styling.is_some_and(|s| s.row_hidden(r)) || in_runs(hidden_rows, r) {
                0.0
            } else {
                styling.map_or(ROW_PX, |s| s.row_height_px(r, ROW_PX)) * PT_PER_PX
            }
        })
        .collect();
    wrap::expand_wrapped_row_heights(area, &mut row_sizes, &col_sizes, styling, cells, shown);
    let (head_w, head_h) = if page.headings {
        (HEADING_COL_PX * PT_PER_PX, HEADING_ROW_PX * PT_PER_PX)
    } else {
        (0.0, 0.0)
    };
    let total_w = col_sizes.iter().sum::<f64>() + head_w;
    let total_h = row_sizes.iter().sum::<f64>() + head_h;
    let scale = match page.scale {
        PageScale::Percent(0) => {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "PDF 인쇄 배율은 0보다 커야 합니다.".to_string(),
            ));
        }
        PageScale::Percent(p) => (f64::from(p) / 100.0).max(MIN_SCALE),
        PageScale::Fit { width, height } => {
            let mut fit: f64 = 1.0;
            if width > 0 && total_w > 0.0 {
                fit = fit.min(f64::from(width) * box_w / total_w);
            }
            if height > 0 && total_h > 0.0 {
                fit = fit.min(f64::from(height) * box_h / total_h);
            }
            fit.max(MIN_SCALE)
        }
    };
    let title = |run: Option<(u32, u32)>, first: u32, len: usize| {
        run.filter(|&(a, b)| b >= a && a >= first)
            .and_then(|(a, b)| {
                let end = b.checked_sub(first)? as usize;
                (end < len).then_some(((a - first) as usize, end))
            })
    };
    let title_rows = title(page.title_rows, area.r1, row_sizes.len());
    let title_cols = title(page.title_cols, area.c1, col_sizes.len());
    let avail_w = box_w / scale - head_w;
    let avail_h = box_h / scale - head_h;
    if !avail_w.is_finite() || avail_w <= 0.0 || !avail_h.is_finite() || avail_h <= 0.0 {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF 인쇄 영역이 너무 좁아 저장할 수 없습니다.".to_string(),
        ));
    }
    // The manual breaks inside the printed range, as indexes into its lines.
    let breaks_in = |breaks: &[u32], first: u32, len: usize| -> Vec<usize> {
        breaks
            .iter()
            .filter_map(|&b| b.checked_sub(first).map(|at| at as usize))
            .filter(|&at| at > 0 && at < len)
            .collect()
    };
    let col_groups = cut(
        &col_sizes,
        avail_w,
        title_cols,
        &breaks_in(&page.col_breaks, area.c1, col_sizes.len()),
    );
    let row_groups = cut(
        &row_sizes,
        avail_h,
        title_rows,
        &breaks_in(&page.row_breaks, area.r1, row_sizes.len()),
    );
    let Some(total_pages) = col_groups
        .len()
        .checked_mul(row_groups.len())
        .and_then(|n| entries.len().checked_add(n))
    else {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "인쇄 범위가 너무 커서 PDF로 저장할 수 없습니다.".to_string(),
        ));
    };
    if total_pages > MAX_SHEET_PAGES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "인쇄 범위가 너무 커서 PDF로 저장할 수 없습니다.".to_string(),
        ));
    }
    for cg in &col_groups {
        let cols = lines_of(*cg, title_cols);
        for rg in &row_groups {
            let rows = lines_of(*rg, title_rows);
            let content_w = (cols.iter().map(|&i| col_sizes[i]).sum::<f64>() + head_w) * scale;
            let content_h = (rows.iter().map(|&i| row_sizes[i]).sum::<f64>() + head_h) * scale;
            let x0 = m_left
                + if page.center_horizontal {
                    (box_w - content_w) / 2.0
                } else {
                    0.0
                };
            let y_top = paper_h
                - m_top
                - if page.center_vertical {
                    (box_h - content_h) / 2.0
                } else {
                    0.0
                };
            let mut canvas = Canvas::new(paper_w, paper_h);
            let font = SHEET_FONT_PT * scale;
            let pad = CELL_PAD_PT * scale;
            let mut y = y_top;
            // The edges the cells share are drawn once: one line per row edge and per column edge, across the whole page.
            let mut xs = vec![x0];
            let mut ys = vec![y_top];
            let mut xs_done = false;
            if head_w > 0.0 {
                xs.push(x0 + head_w * scale);
            }
            if head_h > 0.0 {
                let h = head_h * scale;
                let mut x = x0 + head_w * scale;
                for &i in &cols {
                    let w = col_sizes[i] * scale;
                    if w <= 0.0 {
                        continue;
                    }
                    let name = col_name(area.c1 + i as u32);
                    canvas.text(
                        x + (w - width_pt(&name, font)) / 2.0,
                        y - h + (h - font) / 2.0 + scale,
                        font,
                        &name,
                    );
                    x += w;
                }
                y -= h;
                ys.push(y);
            }
            // What the conditional formats paint goes under the text (their boxes) or over the grid lines (their edges).
            let mut rule_layer = RuleLayer::new(scale);
            let layer_at = canvas.mark();
            let mut page_cols: Vec<u32> = Vec::with_capacity(cols.len());
            let mut page_rows: Vec<u32> = Vec::with_capacity(rows.len());
            for &i in &rows {
                let h = row_sizes[i] * scale;
                if h <= 0.0 {
                    continue;
                }
                let r = area.r1 + i as u32;
                page_rows.push(r);
                let mut x = x0;
                if head_w > 0.0 {
                    let label = (r + 1).to_string();
                    canvas.text(
                        x + (head_w * scale - width_pt(&label, font)) / 2.0,
                        y - h + (h - font) / 2.0 + scale,
                        font,
                        &label,
                    );
                    x += head_w * scale;
                }
                for &k in &cols {
                    let w = col_sizes[k] * scale;
                    if w <= 0.0 {
                        continue;
                    }
                    let c = area.c1 + k as u32;
                    if !xs_done {
                        page_cols.push(c);
                    }
                    let at = (r, c);
                    let look = styling.and_then(|s| s.cells.get(&at));
                    let how_opt = shown.and_then(|m| m.get(&at)).copied();
                    let rule = how_opt.and_then(|cell| cell.rule);
                    let fill = rule
                        .and_then(|rule| rule.bg)
                        .or_else(|| look.and_then(|style| style.fill));
                    let cell_box = (x, y - h, w, h);
                    match (rule, fill) {
                        (Some(_), Some(rgb)) => rule_layer.fill(cell_box, rgb),
                        (None, Some(rgb)) => canvas.fill_rect(x, y - h, w, h, rgb),
                        _ => {}
                    }
                    let (icon_key, hidden) = pdf_sheet_rules::effective_rule_icon(rule);
                    if let Some(rule) = rule {
                        if let Some(bar) = rule.bar {
                            rule_layer.bar(cell_box, bar, fill);
                        }
                        rule_layer.edges(cell_box, rule.border);
                    }
                    let icon_inset = if let Some(key) = icon_key {
                        if let Some(slot) = pdf_sheet_icons::icon_slot(cell_box, scale, hidden) {
                            rule_layer.icon(slot, key);
                            slot.text_inset
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };
                    if let Some(text) = cells.get(&at).filter(|_| !hidden) {
                        let how = how_opt.unwrap_or_default();
                        let cell_font = pdf_sheet_rules::cell_font_pt(look, font, scale);
                        let right_aligned = match how_opt {
                            Some(cell) => cell.numeric,
                            None => plain_cell_numeric(styling, at, text),
                        };
                        let h_align = look.map_or(HAlign::General, |style| style.h_align);
                        let color = how
                            .color
                            .or_else(|| rule.and_then(|rule| rule.fg))
                            .or_else(|| look.and_then(|style| style.font_color))
                            .or_else(|| auto_text_color(fill));
                        let flags = look.map_or(0, crate::CellStyle::flags)
                            | rule.map_or(0, |rule| rule.flags);
                        if look.is_some_and(|style| style.wrap) {
                            let v_align = look.map_or(VAlign::Bottom, |style| style.v_align);
                            let icon_inset_unscaled = if icon_inset > 0.0 {
                                icon_key
                                    .and_then(|_| {
                                        pdf_sheet_icons::icon_slot(
                                            (
                                                0.0,
                                                0.0,
                                                col_sizes[k],
                                                row_sizes[i].max(22.0 * PDF_PT_PER_PX),
                                            ),
                                            1.0,
                                            false,
                                        )
                                    })
                                    .map_or(0.0, |slot| slot.text_inset)
                            } else {
                                0.0
                            };
                            let wrap_room =
                                (col_sizes[k] - 2.0 * CELL_PAD_PT - icon_inset_unscaled).max(0.0);
                            let wrap_font = pdf_sheet_rules::cell_font_pt(look, SHEET_FONT_PT, 1.0);
                            wrap::draw_wrapped_cell(
                                &mut canvas,
                                cell_box,
                                (pad, icon_inset, scale),
                                cell_font,
                                (wrap_room, wrap_font),
                                text,
                                (h_align, v_align, right_aligned),
                                (color, flags),
                            );
                        } else {
                            let room = (w - 2.0 * pad - icon_inset).max(0.0);
                            let filled = filled_text(text, how.fill, cell_font, room);
                            let (drawn, tw) = fit_text_with_width(&filled, cell_font, room);
                            let tx =
                                wrap::cell_tx(x, w, pad, icon_inset, tw, h_align, right_aligned);
                            let ty = y - h + (h - cell_font) / 2.0 + scale;
                            pdf_sheet_rules::draw_cell_text(
                                &mut canvas,
                                cell_box,
                                (tx, ty),
                                cell_font,
                                drawn,
                                tw,
                                (color, flags),
                            );
                        }
                    }
                    x += w;
                    if !xs_done {
                        xs.push(x);
                    }
                }
                xs_done = true;
                y -= h;
                ys.push(y);
            }
            canvas.grid(&xs, &ys, page.grid_lines, page.headings);
            let RuleOps {
                under,
                over,
                gradients,
                icons,
            } = rule_layer.into_ops();
            canvas.insert_ops(layer_at, under, gradients, icons);
            for op in over {
                canvas.push_raw_op(op);
            }
            let xobjects = if let Some(st) = styling {
                crate::pdf_sheet_media::render_sheet_overlays(
                    &mut canvas,
                    sheet_name,
                    sheets,
                    cell_index,
                    st,
                    &page_cols,
                    &page_rows,
                    &xs,
                    &ys,
                    (area.r1, &row_sizes),
                    head_w,
                    head_h,
                    scale,
                )
            } else {
                Vec::new()
            };
            let mut laid = canvas.into_laid(0);
            laid.xobjects = xobjects;
            entries.push(laid);
        }
    }
    Ok(())
}
