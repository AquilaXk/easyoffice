//! Laid-out document pages for the engine's own PDF when a document carries a header, footer, or page setup (PD-213).

use std::fmt::Write;

use super::{rgb_ops, width_pt, Canvas, TWIPS_PER_PT};
use crate::pdf_text_wrap::wrap_spans;
use crate::pdf_writer::{PdfPageEntry, PDF_TEXT_FONT_PT};
use crate::rich_document::{
    RichAlignment, RichBindingKind, RichBlock, RichDocument, RichField, RichParagraph,
};
use crate::rich_page_look::parse_rgb;
use crate::rich_word_blocks::{RichBorderLine, RichBorderStyle};
use crate::rich_writers::render_plain_text;
use crate::RichPaper;
use crate::{RichPageBorderEffect, RichPageFrame};

const BODY_LINE_PITCH_PT: f64 = 16.0;
const FRAME_FONT_PT: f64 = 10.0;
const FRAME_LINE_PT: f64 = 12.0;

/// The text of a header or footer paragraph for page `number` of `total`.
fn frame_text(p: &RichParagraph, number: usize, total: usize, title: &str) -> String {
    let mut out = String::new();
    for run in &p.runs {
        if crate::rich_notes::is_deleted_run(run) {
            continue;
        }
        match run.field {
            Some(RichField::PageNumber) => {
                let _ = write!(out, "{number}");
            }
            Some(RichField::TotalPages) => {
                let _ = write!(out, "{total}");
            }
            Some(RichField::FileName) => out.push_str(title),
            None => out.push_str(&run.text),
        }
    }
    out
}

/// Whether the engine's document PDF has to lay the pages out itself: the document has a header, a footer, a page setup, a
/// page color (when the options print it) or a page border.
pub(crate) fn needs_laid_pages(doc: &RichDocument, print_background: bool) -> bool {
    let f = &doc.page_frame;
    !f.is_empty()
        || f.margins.is_some()
        || f.paper.is_some()
        || (print_background && f.page_color.is_some())
        || f.page_border.is_some()
}

/// Whether the engine's PDF puts a picture of the document on a page of its own, which carries no page color or border.
pub(crate) fn has_pictures(doc: &RichDocument) -> bool {
    doc.blocks.iter().any(|b| match b {
        RichBlock::Image(_) => true,
        RichBlock::Table(t) => !t.cell_images.is_empty(),
        RichBlock::Paragraph(_) | RichBlock::Chart(_) => false,
    })
}

/// The shadow of a page border: how far it falls right and down, and its gray.
const BORDER_SHADOW_PT: f64 = 3.0;
const BORDER_SHADOW_RGB: u32 = 0x808080;

/// One side of the page border as the PDF draws it: a solid line, a dashed or dotted one, or two thin lines for a double.
fn border_side(canvas: &mut Canvas, from: (f64, f64), to: (f64, f64), line: &RichBorderLine) {
    let rgb = line.color.as_deref().and_then(parse_rgb).unwrap_or(0);
    let width = f64::from(line.eighths) / 8.0;
    if line.style == RichBorderStyle::Double {
        // Two lines of a third of the width with a third between them, centered on the side.
        let third = width / 3.0;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy).max(f64::EPSILON);
        let (nx, ny) = (-dy / length * third, dx / length * third);
        for k in [-1.0, 1.0] {
            canvas.stroke_line(
                from.0 + nx * k,
                from.1 + ny * k,
                to.0 + nx * k,
                to.1 + ny * k,
                rgb,
                third,
            );
        }
        return;
    }
    let dash = match line.style {
        RichBorderStyle::Dashed => Some((width * 3.0, width * 2.0)),
        RichBorderStyle::Dotted => Some((width, width)),
        _ => None,
    };
    match dash {
        None => canvas.stroke_line(from.0, from.1, to.0, to.1, rgb, width),
        Some((on, off)) => {
            let mut op = String::new();
            let _ = write!(
                op,
                "q [{on:.2} {off:.2}] 0 d {} RG {width:.2} w {:.2} {:.2} m {:.2} {:.2} l S Q",
                rgb_ops(rgb),
                from.0,
                from.1,
                to.0,
                to.1
            );
            canvas.push_raw_op(op);
        }
    }
}

/// The color of the page and the border around it, drawn first so the text is over them (`w`, `h` is the paper in points,
/// `body` the text area as `(left, bottom, right, top)`). From the text edge the lines are `space` pt outside the text area,
/// from the page edge `space` pt inside the paper.
fn draw_page_look(
    canvas: &mut Canvas,
    frame: &RichPageFrame,
    (w, h): (f64, f64),
    body: (f64, f64, f64, f64),
    page_color: Option<u32>,
) {
    if let Some(rgb) = page_color {
        canvas.fill_rect(0.0, 0.0, w, h, rgb);
    }
    let Some(border) = &frame.page_border else {
        return;
    };
    let space =
        |line: &Option<RichBorderLine>| line.as_ref().map_or(0.0, |l| f64::from(l.space_pt));
    let b = &border.borders;
    let (left, bottom, right, top) = if border.from_text {
        (
            body.0 - space(&b.left),
            body.1 - space(&b.bottom),
            body.2 + space(&b.right),
            body.3 + space(&b.top),
        )
    } else {
        (
            space(&b.left),
            space(&b.bottom),
            w - space(&b.right),
            h - space(&b.top),
        )
    };
    if border.effect == RichPageBorderEffect::Shadow {
        canvas.fill_rect(
            left + BORDER_SHADOW_PT,
            bottom - BORDER_SHADOW_PT,
            right - left,
            BORDER_SHADOW_PT,
            BORDER_SHADOW_RGB,
        );
        canvas.fill_rect(
            right,
            bottom - BORDER_SHADOW_PT,
            BORDER_SHADOW_PT,
            top - bottom,
            BORDER_SHADOW_RGB,
        );
    }
    for (line, from, to) in [
        (&b.top, (left, top), (right, top)),
        (&b.bottom, (left, bottom), (right, bottom)),
        (&b.left, (left, bottom), (left, top)),
        (&b.right, (right, bottom), (right, top)),
    ] {
        if let Some(line) = line {
            border_side(canvas, from, to, line);
        }
    }
}

/// The document's PDF laid out on its own paper when it has a header, a footer or a page setup (the caller has ruled out a
/// highlight and a stamp, which the plain text pages carry).
pub(crate) fn laid_document_pdf(
    doc: &RichDocument,
    options: &crate::PdfWriteOptions,
) -> Option<Vec<u8>> {
    needs_laid_pages(doc, options.print_background).then(|| {
        let entries = laid_document_pages(doc, options.rotation_degrees, options.print_background);
        crate::PdfSerializer::serialize_entries(
            &doc.display_title(),
            options.watermark.as_deref(),
            &entries,
        )
    })
}

/// The pages of a document on its own paper and margins with its header, footer and page numbers; the page color only with
/// `print_background`, the page border always.
pub(crate) fn laid_document_pages(
    doc: &RichDocument,
    rotation_degrees: u16,
    print_background: bool,
) -> Vec<PdfPageEntry> {
    let frame = &doc.page_frame;
    let paper = frame.paper.unwrap_or(RichPaper::A4);
    let (w, h) = (
        f64::from(paper.width) / TWIPS_PER_PT,
        f64::from(paper.height) / TWIPS_PER_PT,
    );
    let (top, bottom, header, footer, left, right) = frame
        .margins
        .map_or((1701, 1440, 851, 992, 1440, 1440), |m| {
            (m.top, m.bottom, m.header, m.footer, m.left, m.right)
        });
    let gutter = frame.binding.gutter;
    let (side_gutter, top_gutter) = match frame.binding.kind {
        RichBindingKind::Top => (0, gutter),
        _ => (gutter, 0),
    };
    let to_pt = |twips: u32| f64::from(twips) / TWIPS_PER_PT;
    let (body_left, body_right) = (to_pt(left.saturating_add(side_gutter)), w - to_pt(right));
    let (body_top, body_bottom) = (h - to_pt(top.saturating_add(top_gutter)), to_pt(bottom));
    let text_width = (body_right - body_left).max(1.0);
    let units =
        ((text_width / PDF_TEXT_FONT_PT as f64) * 1000.0).clamp(1.0, u32::MAX as f64) as u32;
    let text = render_plain_text(doc, " | ", false);
    let mut lines: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let spans = wrap_spans(line, units.max(1));
        lines.extend(spans.into_iter().map(|r| &line[r]));
    }
    let per_page = ((body_top - body_bottom) / BODY_LINE_PITCH_PT)
        .floor()
        .clamp(1.0, usize::MAX as f64) as usize;
    let chunks: Vec<&[&str]> = if lines.is_empty() {
        vec![&[][..]]
    } else {
        lines.chunks(per_page).collect()
    };
    let total = chunks.len();
    let title = doc.display_title();
    let mut pages = Vec::with_capacity(total);
    for (i, chunk) in chunks.iter().enumerate() {
        let mut canvas = Canvas::new(w, h);
        draw_page_look(
            &mut canvas,
            frame,
            (w, h),
            (body_left, body_bottom, body_right, body_top),
            frame.page_color.filter(|_| print_background),
        );
        for (n, line) in chunk.iter().enumerate() {
            canvas.text(
                body_left,
                body_top - PDF_TEXT_FONT_PT as f64 - n as f64 * BODY_LINE_PITCH_PT,
                PDF_TEXT_FONT_PT as f64,
                line,
            );
        }
        let place = |canvas: &mut Canvas, p: &RichParagraph, y: f64| {
            let t = frame_text(p, i + 1, total, &title);
            let tw = width_pt(&t, FRAME_FONT_PT);
            let x = match p.alignment {
                Some(RichAlignment::Center) => body_left + (text_width - tw) / 2.0,
                Some(RichAlignment::Right) => body_right - tw,
                _ => body_left,
            };
            canvas.text(x, y, FRAME_FONT_PT, &t);
        };
        let (hdr, ftr) = if i == 0 && frame.first_page_different {
            (&frame.first_header, &frame.first_footer)
        } else if (i + 1) % 2 == 0 && frame.even_odd_different {
            (&frame.even_header, &frame.even_footer)
        } else {
            (&frame.header, &frame.footer)
        };
        for (n, p) in hdr.iter().enumerate() {
            place(
                &mut canvas,
                p,
                h - to_pt(header) - FRAME_FONT_PT - n as f64 * FRAME_LINE_PT,
            );
        }
        let last = ftr.len().saturating_sub(1);
        for (n, p) in ftr.iter().enumerate() {
            place(
                &mut canvas,
                p,
                to_pt(footer) + (last - n) as f64 * FRAME_LINE_PT,
            );
        }
        pages.push(canvas.finish(rotation_degrees));
    }
    for (i, page) in pages.iter_mut().enumerate() {
        if let PdfPageEntry::Laid(p) = page {
            p.page_number = i + 1;
        }
    }
    pages
}
