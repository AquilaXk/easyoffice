//! The page color and the page border of a document (design ▸ page background, PD-446), and their DOCX and ODT forms.
//!
//! DOCX: `w:background@w:color` before the body with `w:displayBackgroundShape` in the settings, and `w:pgBorders` in the
//! section properties (ECMA-376 17.6.10; `w:sz` is eighths of a point, 2 to 96, `w:space` points, 0 to 31). ODT: the page
//! layout's `fo:background-color`, `fo:border-*`, `fo:padding-*` and `style:shadow` (ODF 1.2 16.5). The ODT page layout has
//! no "from the page edge" distance, so the border is placed by the margin and the padding: the text keeps its place and
//! the border its distance from the page edge (see [`odt_page_look`] and [`odt_read_page_look`]).

use std::fmt::Write;

use crate::rich_image::EMU_PER_POINT;
use crate::rich_page_setup::RichPageMargins;
use crate::rich_word_blocks::{
    RichBorderLine, RichBorderStyle, RichParaBorders, MAX_BORDER_SPACE_PT,
};
use crate::xml_stream::{attr, Attrs};

/// A page border's added look (the page border tab's 그림자 and 3차원): a shadow, or the frame effect that reverses the line
/// from the edge near the text to the edge far from it (`w:frame`). ODT has the shadow only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RichPageBorderEffect {
    #[default]
    None,
    Shadow,
    ThreeD,
}

impl RichPageBorderEffect {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Shadow => "shadow",
            Self::ThreeD => "threeD",
        }
    }

    pub fn from_wire_name(name: &str) -> Option<Self> {
        [Self::None, Self::Shadow, Self::ThreeD]
            .into_iter()
            .find(|e| e.wire_name() == name)
    }
}

/// The border around every page of a document. `from_text` measures the lines' distance from the text edge (DOCX
/// `w:offsetFrom="text"`); otherwise from the page edge.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RichPageBorder {
    pub borders: RichParaBorders,
    pub from_text: bool,
    pub effect: RichPageBorderEffect,
}

impl RichPageBorder {
    /// The border with every line inside its bounds, or `None` when it has no line or a line is out of bounds.
    pub fn checked(self) -> Option<Self> {
        if self.borders.is_empty() {
            return None;
        }
        let b = self.borders;
        let each = |side: Option<RichBorderLine>| match side {
            None => Some(None),
            Some(line) => line.checked().map(Some),
        };
        Some(Self {
            borders: RichParaBorders {
                top: each(b.top)?,
                right: each(b.right)?,
                bottom: each(b.bottom)?,
                left: each(b.left)?,
            },
            from_text: self.from_text,
            effect: self.effect,
        })
    }
}

/// `RRGGBB` (with or without `#`) as a number; `None` for anything else, `auto` included.
pub fn parse_rgb(raw: &str) -> Option<u32> {
    let hex = crate::normalize_hex_color(raw)?;
    u32::from_str_radix(&hex, 16).ok()
}

fn hex(rgb: u32) -> String {
    format!("{:06X}", rgb & 0xFF_FFFF)
}

// ---------------------------------------------------------------- DOCX

/// The end of the `w:document` start tag and the start of the body: `<w:background/>` comes between them.
pub(crate) fn docx_body_open(color: Option<u32>) -> String {
    let background = color.map_or_else(String::new, |c| {
        format!("<w:background w:color=\"{}\"/>", hex(c))
    });
    format!(">{background}<w:body>")
}

/// `w:pgMar` and, after it, `w:pgBorders` of a section's properties.
pub(crate) fn docx_section_margins_and_border(
    margins: Option<&RichPageMargins>,
    binding: crate::RichBinding,
    border: Option<&RichPageBorder>,
) -> String {
    crate::rich_page_frame::docx_page_margins(margins, binding) + &docx_page_borders_xml(border)
}

/// `w:pgBorders` for a section's properties (after `w:pgMar`). The sides come in the schema's order.
pub(crate) fn docx_page_borders_xml(border: Option<&RichPageBorder>) -> String {
    let Some(border) = border.filter(|b| !b.borders.is_empty()) else {
        return String::new();
    };
    let from = if border.from_text { "text" } else { "page" };
    let mut xml = format!("<w:pgBorders w:offsetFrom=\"{from}\">");
    let flag = match border.effect {
        RichPageBorderEffect::None => "",
        RichPageBorderEffect::Shadow => " w:shadow=\"1\"",
        RichPageBorderEffect::ThreeD => " w:frame=\"1\"",
    };
    for (tag, side) in [
        ("w:top", &border.borders.top),
        ("w:left", &border.borders.left),
        ("w:bottom", &border.borders.bottom),
        ("w:right", &border.borders.right),
    ] {
        if let Some(line) = side {
            let _ = write!(
                xml,
                "<{tag} w:val=\"{}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{}\"{flag}/>",
                line.style.wire_name(),
                line.eighths,
                line.space_pt,
                line.color.as_deref().unwrap_or("auto")
            );
        }
    }
    xml.push_str("</w:pgBorders>");
    xml
}

/// The page look of a DOCX as it is read: the color (`w:background`) and each section's
/// `w:pgBorders` (bounded by `MAX_SECTION_BREAKS + 1`; PD-474).
#[derive(Default)]
pub(crate) struct DocxPageBorderReader {
    color: Option<u32>,
    /// A `w:background` with no usable color, or a fill of it (`v:background`): not carried.
    fill_lost: bool,
    open: Option<RichPageBorder>,
    section: Option<RichPageBorder>,
    section_borders: Vec<Option<RichPageBorder>>,
    sections_overflowed: bool,
}

impl DocxPageBorderReader {
    /// An element that starts: `w:background`, its `v:background` fill, `w:pgBorders` of a section's properties and the sides
    /// of an open `w:pgBorders` (`parse_side` reads the line of a side's attributes).
    pub(crate) fn on_start(
        &mut self,
        name: &str,
        attrs: &Attrs<'_>,
        in_sect_pr: bool,
        parse_side: fn(&Attrs<'_>) -> Option<RichBorderLine>,
    ) {
        match name {
            "w:background" => self.set_color(attrs),
            "v:background" => self.note_fill(),
            "w:pgBorders" if in_sect_pr => self.begin(attrs),
            "w:top" | "w:left" | "w:bottom" | "w:right" => self.side(name, attrs, parse_side),
            _ => {}
        }
    }

    /// An element that ends: `w:pgBorders` closes the border of the section, `w:sectPr` the section.
    pub(crate) fn on_end(&mut self, name: &str) {
        match name {
            "w:pgBorders" => self.section = self.open.take().and_then(RichPageBorder::checked),
            "w:sectPr" => self.end_section(),
            _ => {}
        }
    }

    /// Records the closed section's page border (up to `MAX_SECTION_BREAKS + 1` sections).
    fn end_section(&mut self) {
        let section = self.section.take();
        if self.section_borders.len() <= crate::rich_word_features::MAX_SECTION_BREAKS {
            self.section_borders.push(section);
        } else {
            self.sections_overflowed = true;
        }
    }

    /// Returns per-section borders collected across all `w:sectPr` elements.
    pub(crate) fn take_section_borders(&mut self) -> Vec<Option<RichPageBorder>> {
        std::mem::take(&mut self.section_borders)
    }

    /// `v:background` inside `w:background`: a picture, gradient or pattern fill, which the page color does not hold.
    fn note_fill(&mut self) {
        self.fill_lost = true;
    }

    /// The page color and section-0 border at the end of the file, and what was left out. A color shows only when the settings ask for
    /// the background (`w:displayBackgroundShape`), as the reference app does; a file without it has a hidden color.
    pub(crate) fn finish_look(
        &mut self,
        frame: &mut crate::RichPageFrame,
        display_background: bool,
    ) -> Vec<String> {
        let mut notes = Vec::new();
        if self.fill_lost {
            notes.push("페이지 배경의 테마 색·그림 채우기는 가져오지 않았습니다.".to_string());
        }
        if self.sections_overflowed {
            notes.push(
                "구역 수가 한도를 넘어 일부 구역의 페이지 테두리는 가져오지 않았습니다."
                    .to_string(),
            );
        }
        frame.page_color = self.color.filter(|_| display_background);
        frame.page_border = self.section_borders.first().cloned().flatten();
        notes
    }

    /// `w:pgBorders` starts. The reference defaults to the text when `w:offsetFrom` is absent.
    fn begin(&mut self, attrs: &Attrs<'_>) {
        self.open = Some(RichPageBorder {
            borders: RichParaBorders::default(),
            from_text: attr(attrs, "w:offsetFrom").as_deref() != Some("page"),
            effect: RichPageBorderEffect::None,
        });
    }

    /// `w:background`: a color that is not six hex digits (`auto` included) is no color.
    fn set_color(&mut self, attrs: &Attrs<'_>) {
        self.color = attr(attrs, "w:color").as_deref().and_then(parse_rgb);
        self.fill_lost |= self.color.is_none();
    }

    /// One side of the open border (a side element outside `w:pgBorders` is not ours). A side that is not a line (`nil`,
    /// `none`) or is out of bounds is no side. `parse` reads the line of the side's attributes.
    fn side(
        &mut self,
        name: &str,
        attrs: &Attrs<'_>,
        parse: fn(&Attrs<'_>) -> Option<RichBorderLine>,
    ) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let line = parse(attrs).and_then(RichBorderLine::checked);
        let on = |key: &str| matches!(attr(attrs, key).as_deref(), Some("1" | "true" | "on"));
        if line.is_some() {
            if on("w:shadow") {
                open.effect = RichPageBorderEffect::Shadow;
            } else if on("w:frame") && open.effect == RichPageBorderEffect::None {
                open.effect = RichPageBorderEffect::ThreeD;
            }
        }
        match name {
            "w:top" => open.borders.top = line,
            "w:left" => open.borders.left = line,
            "w:bottom" => open.borders.bottom = line,
            _ => open.borders.right = line,
        }
    }
}

// ---------------------------------------------------------------- ODT

fn odt_line(line: &RichBorderLine) -> String {
    // The width of a line is eighths of a point: 8 is 1 pt, 12 is 1.5 pt.
    let w = f64::from(line.eighths) / 8.0;
    let style = match line.style {
        RichBorderStyle::Single => "solid",
        RichBorderStyle::Double => "double",
        RichBorderStyle::Dotted => "dotted",
        RichBorderStyle::Dashed => "dashed",
    };
    let width = format!("{w:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string();
    format!(
        "{width}pt {style} #{}",
        line.color.as_deref().unwrap_or("000000")
    )
}

/// The distance of the line inside the margin, in twips (a line is half a point wide at the narrowest).
fn line_twips(line: &RichBorderLine) -> u32 {
    u32::from(line.eighths) * 20 / 8
}

/// The page layout properties of the look: `(margins as the page layout holds them, attributes)`. With the border from the
/// text, the margin shrinks by the line and the padding (the padding is the line's distance from the text); from the page
/// edge, the margin is that distance and the padding fills the rest of the page margin. The text stays where the page
/// setup put it either way.
pub(crate) fn odt_page_look(
    margins: &RichPageMargins,
    color: Option<u32>,
    border: Option<&RichPageBorder>,
) -> (RichPageMargins, String) {
    let mut attrs = String::new();
    if let Some(c) = color {
        let _ = write!(attrs, " fo:background-color=\"#{}\"", hex(c));
    }
    let Some(border) = border.filter(|b| !b.borders.is_empty()) else {
        return (*margins, attrs);
    };
    let mut layout = *margins;
    for (side, name, margin, line) in [
        ("top", "top", &mut layout.top, &border.borders.top),
        ("right", "right", &mut layout.right, &border.borders.right),
        (
            "bottom",
            "bottom",
            &mut layout.bottom,
            &border.borders.bottom,
        ),
        ("left", "left", &mut layout.left, &border.borders.left),
    ] {
        let Some(line) = line else { continue };
        let whole = *margin;
        let space = u32::from(line.space_pt) * 20;
        let (outer, padding) = if border.from_text {
            (whole.saturating_sub(space + line_twips(line)), space)
        } else {
            (space, whole.saturating_sub(space + line_twips(line)))
        };
        *margin = outer;
        let _ = write!(
            attrs,
            " fo:border-{side}=\"{}\" fo:padding-{name}=\"{}\"",
            odt_line(line),
            crate::rich_page_frame::odt_pt(padding)
        );
    }
    if border.effect == RichPageBorderEffect::Shadow {
        attrs.push_str(" style:shadow=\"#808080 0.07in 0.07in\"");
    }
    (layout, attrs)
}

/// The page layout's own values of one side: margin and padding in twips, and the line.
#[derive(Default, Clone, Copy)]
pub(crate) struct OdtSide {
    pub margin: Option<i32>,
    pub padding: i32,
    pub line: Option<OdtLine>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct OdtLine {
    pub eighths: u8,
    pub style: RichBorderStyle,
    pub rgb: Option<u32>,
}

/// `1pt dashed #336699` as a line (a width over the bounds is clamped; `none` and `hidden` are no line).
pub(crate) fn parse_odt_line(raw: &str) -> Option<OdtLine> {
    let mut width_pt: Option<f64> = None;
    let mut style = RichBorderStyle::Single;
    let mut rgb = None;
    for tok in raw.split_whitespace() {
        match tok.to_ascii_lowercase().as_str() {
            "none" | "hidden" => return None,
            "solid" => style = RichBorderStyle::Single,
            "double" => style = RichBorderStyle::Double,
            "dotted" => style = RichBorderStyle::Dotted,
            "dashed" => style = RichBorderStyle::Dashed,
            t => {
                // The width is any ODF length (`pt`, `mm`, `cm`, `in`, `px`), by the reader's own length parser.
                if let Some(c) = t.strip_prefix('#').and_then(parse_rgb) {
                    rgb = Some(c);
                } else if let Some(emu) = crate::rich_read_odt::length_emu(t) {
                    width_pt = Some(emu / EMU_PER_POINT as f64);
                }
            }
        }
    }
    let eighths = (width_pt.unwrap_or(0.75).max(0.0) * 8.0)
        .round()
        .clamp(2.0, 96.0) as u8;
    Some(OdtLine {
        eighths,
        style,
        rgb: rgb.filter(|c| *c != 0),
    })
}

/// The page border of a layout from its four sides, and the text margins it leaves: `(border, margins)`. A border is read
/// as from the text unless its padding is wider than a page border may be (31 pt) and the margin fits one, which is what
/// [`odt_page_look`] writes for a border measured from the page edge.
pub(crate) fn odt_read_page_look(
    sides: [OdtSide; 4],
    shadow: bool,
) -> (Option<RichPageBorder>, [Option<i32>; 4]) {
    let widest = i32::from(MAX_BORDER_SPACE_PT) * 20;
    let any_line = sides.iter().any(|s| s.line.is_some());
    let from_page = any_line
        && sides
            .iter()
            .filter(|s| s.line.is_some())
            .all(|s| s.padding > widest && s.margin.is_some_and(|m| m <= widest));
    let mut lines = [None, None, None, None];
    let mut margins = [None; 4];
    for (i, side) in sides.iter().enumerate() {
        margins[i] = match (side.margin, side.line) {
            (Some(m), Some(l)) => Some(
                m.saturating_add(i32::from(l.eighths) * 20 / 8)
                    .saturating_add(side.padding),
            ),
            (m, _) => m,
        };
        lines[i] = side.line.map(|l| {
            let distance = if from_page {
                side.margin.unwrap_or(0)
            } else {
                side.padding
            };
            RichBorderLine {
                style: l.style,
                eighths: l.eighths,
                color: l.rgb.map(hex),
                space_pt: (distance.max(0) / 20).min(i32::from(MAX_BORDER_SPACE_PT)) as u8,
            }
        });
    }
    let [top, right, bottom, left] = lines;
    let border = RichPageBorder {
        borders: RichParaBorders {
            top,
            right,
            bottom,
            left,
        },
        from_text: !from_page,
        effect: if shadow {
            RichPageBorderEffect::Shadow
        } else {
            RichPageBorderEffect::None
        },
    }
    .checked();
    (border, margins)
}
