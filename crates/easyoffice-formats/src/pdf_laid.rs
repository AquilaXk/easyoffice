//! Pages with their own size and placed text, for the engine's own PDF (the one written where no page renderer is
//! available): a document with its page setup, header, footer and page numbers, and a sheet with its page setup
//! (paper, orientation, margins, scale or fit, print area, repeated rows and columns, grid lines, headings, centring)
//! (PD-213). The text is the same two fonts as the plain text pages (`pdf_writer.rs`); a line's width is estimated from
//! the same glyph units as the line breaker, so a line is cut where its column ends and a number sits at the right.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

#[path = "pdf_laid_doc.rs"]
mod doc;
pub(crate) use doc::{has_pictures, laid_document_pdf};
#[path = "pdf_laid_sheet.rs"]
mod sheet;
pub(crate) use sheet::encode_sheet_pdf;
#[path = "pdf_sheet_wrap.rs"]
mod wrap;

use crate::pdf_fixed::{push_numbers, push_path};
use crate::pdf_sheet_icons::{self, IconKey};
use crate::pdf_sheet_rules::{self, plain_cell_numeric, RuleLayer, RuleOps, SheetShown};
use crate::pdf_writer::{char_units, mixed_units, text_ops, PdfLaidPage, PdfPageEntry};
use crate::sheet_page::{PageScale, SheetPage};
use crate::sheet_styling::DEFAULT_COL_PX;
use crate::{EasyOfficeError, HAlign, SheetStyling, VAlign};

const TWIPS_PER_PT: f64 = 20.0;
const PT_PER_MM: f64 = 72.0 / 25.4;
const PT_PER_PX: f64 = 0.75;
const PT_PER_MIL: f64 = 0.072;
/// The row the sheet window draws with (`sheet-grid.js`: `ROW_H`), in CSS px. A column has `SheetStyling::col_px`, so the
/// PDF, the window and the positions of charts and pictures share one width (PD-305).
pub(crate) const ROW_PX: f64 = crate::sheet_styling::GRID_ROW_PX;
const HEADING_COL_PX: f64 = 36.0;
const HEADING_ROW_PX: f64 = 22.0;
pub(crate) const SHEET_FONT_PT: f64 = 10.0;
/// The width of every grid line, in points.
const GRID_WIDTH_PT: f64 = 0.5;
pub(crate) const CELL_PAD_PT: f64 = 4.0;
const DEFAULT_SHEET_MARGIN_MM: f64 = 10.0;
const WIDE_SHEET_COLUMNS: u32 = 8;
const MIN_SCALE: f64 = 0.1;
/// Points per CSS pixel (72 pt/in / 96 px/in).
pub(crate) const PDF_PT_PER_PX: f64 = PT_PER_PX;
/// A fill with a luminance (0..=255) up to this is dark: its automatic text is white (PD-227).
const DARK_FILL_LUMINANCE: u32 = 62;
/// The pages of a sheet whose drawing operators come to this many bytes together are stored deflated: they are
/// repetitive numbers (a sheet of 20,000 cells is 900 KB of them, a seventh of that deflated). A smaller sheet stays plain
/// text, which any editor reads (PD-300).
const MIN_DEFLATED_SHEET_BYTES: usize = 64 * 1024;
/// Pages and printed cells a sheet may make (the page's print caps, `sheet-page-print.js`).
const MAX_SHEET_PAGES: usize = 5_000;
const MAX_SHEET_CELLS: u64 = 200_000;

/// Most copies of a fill character one cell draws (a column cannot be wider in points than this many glyphs).
const MAX_FILL_REPEAT: usize = 512;

/// `text` with its fill character repeated over the `room` pt the text leaves free.
fn filled_text<'a>(
    text: &'a str,
    fill: Option<(usize, char)>,
    size: f64,
    room: f64,
) -> Cow<'a, str> {
    let Some((at, ch)) = fill.filter(|(at, _)| text.is_char_boundary(*at)) else {
        return Cow::Borrowed(text);
    };
    let glyph = width_pt(ch.encode_utf8(&mut [0u8; 4]), size);
    let free = room - width_pt(text, size);
    let copies = if glyph > 0.0 && free > 0.0 {
        ((free / glyph) as usize).min(MAX_FILL_REPEAT)
    } else {
        0
    };
    let mut out = String::with_capacity(text.len() + copies * ch.len_utf8());
    out.push_str(&text[..at]);
    out.extend(std::iter::repeat_n(ch, copies));
    out.push_str(&text[at..]);
    Cow::Owned(out)
}

/// The height of `row` on the page in points: none for a hidden row, else its height, the sheet's default row height or
/// the grid's row height, times `scale` (PD-287). The rule is `SheetStyling::shown_row_px`, which the position of
/// pictures and charts shares (PD-299).
pub(crate) fn row_height_pt(styling: &SheetStyling, row: u32, scale: f64) -> f64 {
    styling.shown_row_px(row, ROW_PX) * PDF_PT_PER_PX * scale
}

/// Text width in points at `size` pt.
pub(crate) fn width_pt(text: &str, size: f64) -> f64 {
    f64::from(mixed_units(text)) * size / 1000.0
}

/// The three operands of `rg` for `0xRRGGBB`.
pub(crate) fn rgb_ops(rgb: u32) -> String {
    // The text of each channel value, `{:.3}` of its share of 255, made once: a page writes it for every colored cell.
    static CHANNELS: OnceLock<Vec<String>> = OnceLock::new();
    let texts = CHANNELS.get_or_init(|| {
        (0..=255u32)
            .map(|v| format!("{:.3}", f64::from(v) / 255.0))
            .collect()
    });
    let channel = |shift: u32| texts[((rgb >> shift) & 0xFF) as usize].as_str();
    format!("{} {} {}", channel(16), channel(8), channel(0))
}

/// The colour of text with no colour of its own on `fill`: white on a dark fill, none (black) otherwise.
fn auto_text_color(fill: Option<u32>) -> Option<u32> {
    let rgb = fill?;
    let (r, g, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
    ((r * 76 + g * 151 + b * 29) / 256 <= DARK_FILL_LUMINANCE).then_some(0xFFFFFF)
}

/// Bytes an operator of a box, a line or a clip starts with: the colour and four or five numbers fit in it.
const OP_CAPACITY: usize = 96;

/// One page being drawn: the content stream in PDF user space (origin bottom left).
pub(crate) struct Canvas {
    width: f64,
    height: f64,
    ops: Vec<String>,
    /// The gradient forms the operators draw by name (`PdfLaidPage::gradients`).
    gradients: Vec<(String, u32, u32)>,
    /// The icon forms the operators draw by name (`PdfLaidPage::icons`).
    icons: Vec<(String, IconKey)>,
}

impl Canvas {
    fn new(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            ops: Vec::new(),
            gradients: Vec::new(),
            icons: Vec::new(),
        }
    }

    pub(crate) fn text(&mut self, x: f64, y: f64, size: f64, text: &str) {
        if text.is_empty() {
            return;
        }
        self.ops.push(text_ops(x, y, size, text));
    }

    /// Text in the colour `rgb` (the fill colour of the path state stays as it was after it).
    pub(crate) fn colored_text(&mut self, x: f64, y: f64, size: f64, text: &str, rgb: u32) {
        if text.is_empty() {
            return;
        }
        self.ops.push(format!(
            "q {} rg {} Q",
            rgb_ops(rgb),
            text_ops(x, y, size, text)
        ));
    }

    /// A filled box with the corner `(x, y)` at the bottom left.
    pub(crate) fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64, rgb: u32) {
        let mut op = String::with_capacity(OP_CAPACITY);
        op.push_str("q ");
        op.push_str(&rgb_ops(rgb));
        op.push_str(" rg ");
        push_numbers(&mut op, &[x, y, w, h]);
        op.push_str(" re f Q");
        self.ops.push(op);
    }

    pub(crate) fn stroke_rect(&mut self, x: f64, y: f64, w: f64, h: f64, rgb: u32, width: f64) {
        let mut op = String::with_capacity(OP_CAPACITY);
        op.push_str("q ");
        push_numbers(&mut op, &[width]);
        op.push_str(" w ");
        op.push_str(&rgb_ops(rgb));
        op.push_str(" RG ");
        push_numbers(&mut op, &[x, y, w, h]);
        op.push_str(" re S Q");
        self.ops.push(op);
    }

    pub(crate) fn stroke_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, rgb: u32, width: f64) {
        let mut op = String::with_capacity(OP_CAPACITY);
        op.push_str("q ");
        push_numbers(&mut op, &[width]);
        op.push_str(" w ");
        op.push_str(&rgb_ops(rgb));
        op.push_str(" RG ");
        push_numbers(&mut op, &[x1, y1]);
        op.push_str(" m ");
        push_numbers(&mut op, &[x2, y2]);
        op.push_str(" l S Q");
        self.ops.push(op);
    }

    pub(crate) fn stroke_polyline(&mut self, pts: &[(f64, f64)], rgb: u32, width: f64) {
        if pts.len() < 2 {
            return;
        }
        let mut op = String::with_capacity(OP_CAPACITY + pts.len() * 16);
        op.push_str("q ");
        push_numbers(&mut op, &[width]);
        op.push_str(" w 1 J 1 j ");
        op.push_str(&rgb_ops(rgb));
        op.push_str(" RG ");
        push_path(&mut op, pts);
        op.push_str(" S Q");
        self.ops.push(op);
    }

    pub(crate) fn fill_polygon(&mut self, pts: &[(f64, f64)], rgb: u32) {
        if pts.len() < 3 {
            return;
        }
        let mut op = String::with_capacity(OP_CAPACITY + pts.len() * 16);
        op.push_str("q ");
        op.push_str(&rgb_ops(rgb));
        op.push_str(" rg ");
        push_path(&mut op, pts);
        op.push_str(" h f Q");
        self.ops.push(op);
    }

    /// Where the next operator will go, for [`Self::insert_ops`].
    pub(crate) fn mark(&self) -> usize {
        self.ops.len()
    }

    /// Puts `ops` at the place `mark` named, before everything drawn since, and the gradient and icon forms they draw with.
    pub(crate) fn insert_ops(
        &mut self,
        at: usize,
        ops: Vec<String>,
        gradients: Vec<(String, u32, u32)>,
        icons: Vec<(String, IconKey)>,
    ) {
        self.ops.splice(at..at, ops);
        self.gradients.extend(gradients);
        self.icons.extend(icons);
    }

    pub(crate) fn push_raw_op(&mut self, op: String) {
        self.ops.push(op);
    }

    pub(crate) fn push_clip_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let mut op = String::with_capacity(OP_CAPACITY);
        op.push_str("q ");
        push_numbers(&mut op, &[x, y, w, h]);
        op.push_str(" re W n");
        self.ops.push(op);
    }

    pub(crate) fn pop_clip(&mut self) {
        self.ops.push("Q".to_string());
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        let mut op = String::with_capacity(OP_CAPACITY);
        push_numbers(&mut op, &[x1, y1]);
        op.push_str(" m ");
        push_numbers(&mut op, &[x2, y2]);
        op.push_str(" l S");
        self.ops.push(op);
    }

    /// The grid lines of one page at one width: every row edge and column edge once, or, without grid lines, the box of the
    /// headings alone.
    fn grid(&mut self, xs: &[f64], ys: &[f64], all: bool, headings: bool) {
        let (Some(&left), Some(&right), Some(&top), Some(&bottom)) =
            (xs.first(), xs.last(), ys.first(), ys.last())
        else {
            return;
        };
        let (cols, rows): (&[f64], &[f64]) = if all {
            (xs, ys)
        } else if headings && xs.len() > 1 && ys.len() > 1 {
            (&xs[..2], &ys[..2])
        } else {
            return;
        };
        self.ops.push(format!("{GRID_WIDTH_PT} w"));
        for &y in rows {
            self.line(left, y, right, y);
        }
        for &x in cols {
            self.line(x, top, x, bottom);
        }
    }

    fn into_laid(self, rotation_degrees: u16) -> PdfLaidPage {
        PdfLaidPage {
            page_number: 0,
            rotation_degrees,
            width_pt: self.width,
            height_pt: self.height,
            content: pdf_sheet_rules::merge_styled(self.ops).join("\n"),
            xobjects: Vec::new(),
            gradients: self.gradients,
            icons: self.icons,
            deflate: false,
        }
    }

    fn finish(self, rotation_degrees: u16) -> PdfPageEntry {
        PdfPageEntry::Laid(self.into_laid(rotation_degrees))
    }
}

// ---- sheet ------------------------------------------------------------------------------------------

/// A zero-based inclusive range of a sheet to print.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    r1: u32,
    c1: u32,
    r2: u32,
    c2: u32,
}

/// Cuts `sizes` into groups of at most `budget`; a line wider than the budget has a group of its own. The groups after the
/// first carry the repeated lines `title` (indexes into `sizes`) when those lie before the group (the page's cut). A group
/// never runs over a manual break: `breaks` are the indexes into `sizes` that start a page, sorted.
fn cut(
    sizes: &[f64],
    budget: f64,
    title: Option<(usize, usize)>,
    breaks: &[usize],
) -> Vec<(usize, usize, bool)> {
    let mut prefix = Vec::with_capacity(sizes.len() + 1);
    prefix.push(0.0);
    for s in sizes {
        prefix.push(prefix.last().copied().unwrap_or(0.0) + s);
    }
    let title_size = title.map_or(0.0, |(a, b)| prefix[b + 1] - prefix[a]);
    let mut groups = Vec::new();
    let mut i = 0;
    while i < sizes.len() {
        let repeated = !groups.is_empty() && title.is_some_and(|(_, b)| i > b);
        let room = budget - if repeated { title_size } else { 0.0 };
        let stop = breaks
            .iter()
            .copied()
            .find(|&b| b > i)
            .unwrap_or(sizes.len());
        let mut j = i + 1;
        while j < sizes.len() && j < stop && prefix[j + 1] - prefix[i] <= room {
            j += 1;
        }
        groups.push((i, j - 1, repeated));
        i = j;
    }
    groups
}

fn lines_of(group: (usize, usize, bool), title: Option<(usize, usize)>) -> Vec<usize> {
    let mut out = Vec::new();
    if let (true, Some((a, b))) = (group.2, title) {
        out.extend(a..=b);
    }
    out.extend(group.0..=group.1);
    out
}

/// Single-pass prefix of `text` fitting within `width` pt at `size` pt, and its exact width.
fn fit_text_with_width(text: &str, size: f64, width: f64) -> (&str, f64) {
    if !width.is_finite() || width <= 0.0 || !size.is_finite() || size <= 0.0 {
        return ("", 0.0);
    }
    let mut units = 0u32;
    let mut end = 0usize;
    for (idx, c) in text.char_indices() {
        let next = units.saturating_add(char_units(c));
        if f64::from(next) * size / 1000.0 > width {
            break;
        }
        units = next;
        end = idx + c.len_utf8();
    }
    (&text[..end], f64::from(units) * size / 1000.0)
}

/// `text` cut at the end so that it is at most `width` pt wide.
pub(crate) fn fit_text(text: &str, size: f64, width: f64) -> String {
    fit_text_with_width(text, size, width).0.to_string()
}

#[cfg(test)]
#[path = "pdf_laid_ops_tests.rs"]
mod ops_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet_page::PageMargins;
    use crate::{
        CellBox, RichBinding, RichBindingKind, RichDocument, RichPageFrame, RichPageMargins,
    };

    fn one_cell_sheet() -> Vec<crate::OdsUnpacked> {
        vec![("S1".to_string(), vec![(0, 0, "a".to_string())])]
    }

    #[test]
    fn a_manual_break_starts_a_page_even_when_more_lines_would_fit() {
        let sizes = [10.0; 6];
        assert_eq!(cut(&sizes, 100.0, None, &[]), vec![(0, 5, false)]);
        assert_eq!(
            cut(&sizes, 100.0, None, &[2, 4]),
            vec![(0, 1, false), (2, 3, false), (4, 5, false)]
        );
        assert_eq!(
            cut(&sizes, 25.0, None, &[3]),
            vec![(0, 1, false), (2, 2, false), (3, 4, false), (5, 5, false)]
        );
    }

    #[test]
    fn hostile_zero_percent_scale_and_excess_margins_fail_closed() {
        let mut st = SheetStyling::default();
        st.page.scale = PageScale::Percent(0);
        assert!(encode_sheet_pdf("t", &one_cell_sheet(), &[st], &[]).is_err());

        let mut st_margin = SheetStyling::default();
        st_margin.page.margins = Some(PageMargins {
            left: 10_000,
            right: 10_000,
            top: 1_000,
            bottom: 1_000,
            header: 0,
            footer: 0,
        });
        assert!(encode_sheet_pdf("t", &one_cell_sheet(), &[st_margin], &[]).is_err());
    }

    #[test]
    fn hostile_inverted_or_max_print_area_and_title_fail_closed_without_panic() {
        let mut inverted = SheetStyling::default();
        inverted.page.print_area = vec![CellBox {
            row0: 5,
            col0: 0,
            row1: 2,
            col1: 0,
        }];
        assert!(encode_sheet_pdf("t", &one_cell_sheet(), &[inverted], &[]).is_err());

        let mut max_row = SheetStyling::default();
        max_row.page.print_area = vec![CellBox {
            row0: 0,
            col0: 0,
            row1: u32::MAX,
            col1: 0,
        }];
        assert!(encode_sheet_pdf("t", &one_cell_sheet(), &[max_row], &[]).is_err());

        let mut bad_title = SheetStyling::default();
        bad_title.page.print_area = vec![CellBox {
            row0: 5,
            col0: 0,
            row1: 10,
            col1: 2,
        }];
        bad_title.page.title_rows = Some((10, 2));
        let res = encode_sheet_pdf("t", &one_cell_sheet(), &[bad_title], &[]);
        assert!(res.is_ok());

        let doc = RichDocument {
            page_frame: RichPageFrame {
                margins: Some(RichPageMargins {
                    top: u32::MAX,
                    bottom: 0,
                    header: 0,
                    footer: 0,
                    left: u32::MAX,
                    right: 0,
                }),
                binding: RichBinding {
                    gutter: 100,
                    kind: RichBindingKind::Single,
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let pages = doc::laid_document_pages(&doc, 0, false);
        assert_eq!(pages.len(), 1);
    }

    #[test]
    fn fit_text_with_width_matches_mixed_units_and_filled_text_borrows_plain() {
        let sample = "가·나 ABCDEF";
        for width in [0.0, 5.0, 20.0, 45.0, 200.0] {
            let (slice, w) = fit_text_with_width(sample, 14.0, width);
            assert_eq!(w, width_pt(slice, 14.0));
            assert!(w <= width || slice.is_empty());
        }
        assert!(matches!(
            filled_text(sample, None, 14.0, 100.0),
            Cow::Borrowed(_)
        ));
    }
}
