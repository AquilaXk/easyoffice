//! Plain-text and fallback PDF serialization of [`RichDocument`] (split from `rich_writers.rs`).

use crate::pdf_highlight::HighlightPass;
use crate::pdf_image::pdf_image_object;
use crate::pdf_writer::{
    text_entries, PdfImagePage, PdfPageEntry, PdfWriteOptions, PDF_IMAGE_MARGIN_PT,
    PDF_PAGE_HEIGHT_PT, PDF_PAGE_WIDTH_PT,
};
use crate::rich_document::{RichBlock, RichDocument, RichListKind, RichParagraph};
use crate::rich_image::fit_within;
use crate::rich_image_writers::emu_to_points;
use crate::rich_notes::{collect_note_ordinals, is_deleted_run, RichNoteKind};
use crate::{PdfDocumentModel, PdfPageModel, PdfSerializer};

fn paragraph_plain_with_notes(
    p: &RichParagraph,
    ordinals: &std::collections::HashMap<(RichNoteKind, u32), usize>,
) -> String {
    let mut out = String::new();
    for run in &p.runs {
        if is_deleted_run(run) {
            continue;
        }
        if let Some(key) = run.note_ref {
            if let Some(&ord) = ordinals.get(&key) {
                out.push_str(&format!("[{ord}]"));
            }
        } else {
            out.push_str(&run.text);
        }
    }
    out
}

/// Plain-text lines of one block: paragraph text, alt text of a picture, table/chart rows joined by `cell_sep`.
fn push_plain_lines(
    block: &RichBlock,
    cell_sep: &str,
    ordinals: &std::collections::HashMap<(RichNoteKind, u32), usize>,
    lines: &mut Vec<String>,
) {
    match block {
        RichBlock::Paragraph(p) => {
            let text = paragraph_plain_with_notes(p, ordinals);
            if p.list == Some(RichListKind::Task) && !(1..=6).contains(&p.heading_level) {
                let indent = "  ".repeat(usize::from(p.list_level.min(8)));
                let mark = if p.task_checked {
                    "\u{2611}"
                } else {
                    "\u{2610}"
                };
                lines.push(format!("{indent}{mark} {text}"));
            } else {
                lines.push(text);
            }
        }
        RichBlock::Image(img) => lines.push(img.fallback_text().to_string()),
        RichBlock::Table(table) => {
            for row in table.rows.iter().filter(|r| !r.is_empty()) {
                lines.push(row.join(cell_sep));
            }
        }
        RichBlock::Chart(chart) => {
            lines.push(chart.fallback_title().to_string());
            for row in chart.fallback_table().rows.iter().filter(|r| !r.is_empty()) {
                lines.push(row.join(cell_sep));
            }
        }
    }
}

fn push_plain_notes_appendix(ordered: &[(crate::RichNote, usize)], lines: &mut Vec<String>) {
    for (note, ord) in ordered {
        let single_line = note.text.replace('\n', " ");
        lines.push(format!("[{ord}] {single_line}"));
    }
}

/// Ordered plain text: optional title line, paragraph text, table rows joined by `cell_sep`.
pub(crate) fn render_plain_text(doc: &RichDocument, cell_sep: &str, with_title: bool) -> String {
    let (ordered_notes, ordinals) = collect_note_ordinals(doc);
    let mut lines = Vec::with_capacity(doc.blocks.len() + ordered_notes.len() + 1);
    if with_title {
        lines.push(doc.display_title());
    }
    for block in &doc.blocks {
        push_plain_lines(block, cell_sep, &ordinals, &mut lines);
    }
    push_plain_notes_appendix(&ordered_notes, &mut lines);
    lines.join("\n")
}

/// Widest / tallest picture area on a PDF page (A4 minus margins), in points.
const PDF_IMAGE_MAX_WIDTH_PT: u64 = PDF_PAGE_WIDTH_PT - 2 * PDF_IMAGE_MARGIN_PT;
const PDF_IMAGE_MAX_HEIGHT_PT: u64 = PDF_PAGE_HEIGHT_PT - 2 * PDF_IMAGE_MARGIN_PT;

fn flush_pdf_text(
    entries: &mut Vec<PdfPageEntry>,
    lines: &mut Vec<String>,
    stamp: &mut Option<String>,
    pass: &mut Option<HighlightPass<'_>>,
) {
    if lines.is_empty() {
        return;
    }
    let page = PdfPageModel {
        page_number: 0,
        rotation_degrees: 0,
        body_text: lines.join("\n"),
        approval_stamp: stamp.take(),
    };
    lines.clear();
    entries.extend(text_entries(&page, 1, pass.as_mut()));
}

fn push_pdf_image_page(
    entries: &mut Vec<PdfPageEntry>,
    img: &crate::RichImage,
    image: crate::pdf_image::PdfImageObject,
) {
    let (cx, cy) = img.display_emu();
    let (width_pt, height_pt) = fit_within(
        emu_to_points(cx),
        emu_to_points(cy),
        PDF_IMAGE_MAX_WIDTH_PT,
        PDF_IMAGE_MAX_HEIGHT_PT,
    );
    entries.push(PdfPageEntry::Image(PdfImagePage {
        page_number: 0,
        rotation_degrees: 0,
        image,
        width_pt,
        height_pt,
    }));
}

/// Text pages with every embeddable picture on a page of its own, in document order; pictures
/// the PDF writer cannot embed are printed as alternative text.
fn pdf_entries(
    doc: &RichDocument,
    mut stamp: Option<String>,
    pass: &mut Option<HighlightPass<'_>>,
) -> Vec<PdfPageEntry> {
    let (ordered_notes, ordinals) = collect_note_ordinals(doc);
    let mut entries = Vec::new();
    let mut lines = Vec::new();
    for block in &doc.blocks {
        match block {
            RichBlock::Image(img) => {
                if let Some(image) = pdf_image_object(img) {
                    flush_pdf_text(&mut entries, &mut lines, &mut stamp, pass);
                    push_pdf_image_page(&mut entries, img, image);
                } else {
                    push_plain_lines(block, " | ", &ordinals, &mut lines);
                }
            }
            RichBlock::Table(table) => {
                push_plain_lines(block, " | ", &ordinals, &mut lines);
                for ci in table.validated_cell_images() {
                    if let Some(image) = pdf_image_object(&ci.image) {
                        flush_pdf_text(&mut entries, &mut lines, &mut stamp, pass);
                        push_pdf_image_page(&mut entries, &ci.image, image);
                    } else {
                        lines.push(ci.image.fallback_text().to_string());
                    }
                }
            }
            RichBlock::Paragraph(_) | RichBlock::Chart(_) => {
                push_plain_lines(block, " | ", &ordinals, &mut lines);
            }
        }
    }
    push_plain_notes_appendix(&ordered_notes, &mut lines);
    flush_pdf_text(&mut entries, &mut lines, &mut stamp, pass);
    for (idx, entry) in entries.iter_mut().enumerate() {
        match entry {
            PdfPageEntry::Text(page, _) => page.page_number = idx + 1,
            PdfPageEntry::Image(page) => page.page_number = idx + 1,
            PdfPageEntry::Laid(page) => page.page_number = idx + 1,
        }
    }
    entries
}

/// The PDF of a document, and notes for the caller (a highlight phrase that was not found, or
/// occurrences left out over the annotation limit).
pub(crate) fn serialize_pdf_rich(
    doc: &RichDocument,
    options: &PdfWriteOptions,
) -> (Vec<u8>, Vec<String>) {
    let stamp = options
        .approval_stamp
        .clone()
        .or_else(|| doc.official_agency.clone());
    let highlight = options.highlight.as_ref().filter(|h| !h.text.is_empty());
    let mut pass = highlight.map(HighlightPass::new);
    if crate::pdf_laid::has_pictures(doc) {
        let mut entries = pdf_entries(doc, stamp.clone(), &mut pass);
        if entries.iter().any(|e| matches!(e, PdfPageEntry::Image(_))) {
            options.rotate(&mut entries);
            let bytes = PdfSerializer::serialize_entries(
                &doc.display_title(),
                options.watermark.as_deref(),
                &entries,
            );
            return (bytes, pass.map(|p| p.warnings()).unwrap_or_default());
        }
        pass = highlight.map(HighlightPass::new);
    }
    if highlight.is_none() && stamp.is_none() {
        if let Some(bytes) = crate::pdf_laid::laid_document_pdf(doc, options) {
            return (bytes, Vec::new());
        }
    }
    let page = PdfPageModel {
        page_number: 1,
        rotation_degrees: i32::from(options.rotation_degrees),
        body_text: render_plain_text(doc, " | ", false),
        approval_stamp: stamp,
    };
    if let Some(pass) = pass.as_mut() {
        let entries = text_entries(&page, 1, Some(pass));
        let bytes = PdfSerializer::serialize_entries(
            &doc.display_title(),
            options.watermark.as_deref(),
            &entries,
        );
        return (bytes, pass.warnings());
    }
    let bytes = PdfSerializer::serialize(&PdfDocumentModel {
        title: doc.display_title(),
        pages: vec![page],
        watermark_text: options.watermark.clone(),
    });
    (bytes, Vec::new())
}
