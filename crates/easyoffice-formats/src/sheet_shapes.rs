//! Spreadsheet floating shapes and text boxes (`ECMA-376 Part 1 §20.5.2.29 <xdr:sp>`)
//! with fail-closed resource budgets, XLSX DrawingML serialization/parsing, and PDF rendering (`PD-425`).

use std::fmt::Write;

use crate::pdf_laid::{fit_text, width_pt, Canvas};
use crate::pdf_sheet_media::resolve_overlay_rect;
use crate::sheet_styling::sheet_anchor_edit::AnchorEdit;
use crate::sheet_styling::sheet_chart::{ChartAnchor, EMU_PER_PX};
use crate::sheet_styling::sheet_media_notes::{
    effective_image_two_cell, image_anchor_within_bounds,
};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::xml_stream::Attrs;
use crate::{EasyOfficeError, SheetStyling, XmlSanitizer};

pub const MAX_SHEET_SHAPES_PER_SHEET: usize = 64;
pub const MAX_WORKBOOK_SHAPES: usize = 256;
pub const MAX_SHAPE_ID_BYTES: usize = 128;
pub const MAX_SHAPE_NAME_BYTES: usize = 256;
pub const MAX_SHAPE_TEXT_BYTES: usize = 8_192;
pub const MAX_SHAPE_DIM_PX: u32 = 8_192;
pub const MAX_SHAPE_STROKE_CENTIPT: u16 = 10_000;
pub const MIN_SHAPE_FONT_PT: u16 = 6;
pub const MAX_SHAPE_FONT_PT: u16 = 144;
pub const DEFAULT_SHAPE_WIDTH_PX: u32 = 180;
pub const DEFAULT_SHAPE_HEIGHT_PX: u32 = 96;

/// Preset geometry kind for a worksheet floating shape or text box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SheetShapeKind {
    #[default]
    Rect,
    RoundRect,
    Ellipse,
    Triangle,
    Diamond,
    RightArrow,
    Callout,
    TextBox,
}

impl SheetShapeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::RoundRect => "roundRect",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::Diamond => "diamond",
            Self::RightArrow => "rightArrow",
            Self::Callout => "callout",
            Self::TextBox => "textBox",
        }
    }

    pub const fn ooxml_prst(self) -> &'static str {
        match self {
            Self::Rect | Self::TextBox => "rect",
            Self::RoundRect => "roundRect",
            Self::Ellipse => "ellipse",
            Self::Triangle => "triangle",
            Self::Diamond => "diamond",
            Self::RightArrow => "rightArrow",
            Self::Callout => "wedgeRoundRectCallout",
        }
    }

    pub const fn is_text_box(self) -> bool {
        matches!(self, Self::TextBox)
    }

    pub fn parse_json(raw: &str) -> Option<Self> {
        match raw {
            "rect" => Some(Self::Rect),
            "roundRect" => Some(Self::RoundRect),
            "ellipse" => Some(Self::Ellipse),
            "triangle" => Some(Self::Triangle),
            "diamond" => Some(Self::Diamond),
            "rightArrow" => Some(Self::RightArrow),
            "callout" => Some(Self::Callout),
            "textBox" => Some(Self::TextBox),
            _ => None,
        }
    }

    pub fn from_ooxml(prst: Option<&str>, is_text_box: bool) -> Self {
        if is_text_box {
            return Self::TextBox;
        }
        match prst.unwrap_or("rect") {
            "roundRect" | "snip1Rect" | "round1Rect" | "round2SameRect" => Self::RoundRect,
            "ellipse" => Self::Ellipse,
            "triangle" | "rtTriangle" => Self::Triangle,
            "diamond" => Self::Diamond,
            "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "leftRightArrow" => {
                Self::RightArrow
            }
            "wedgeRoundRectCallout"
            | "wedgeRectCallout"
            | "wedgeEllipseCallout"
            | "cloudCallout" => Self::Callout,
            _ => Self::Rect,
        }
    }
}

/// Floating vector shape or text box anchored onto a worksheet (`SheetStyling::shapes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetFloatingShape {
    pub id: String,
    pub name: String,
    pub kind: SheetShapeKind,
    pub text: String,
    /// Optional 24-bit RGB fill (`None` = transparent / `a:noFill`).
    pub fill_rgb: Option<u32>,
    /// Optional 24-bit RGB outline (`None` = transparent / `a:noFill`).
    pub stroke_rgb: Option<u32>,
    /// Stroke width in centipoints (100 = 1 pt; 125 = 1.25 pt).
    pub stroke_width_centipt: u16,
    /// 24-bit RGB text color.
    pub text_rgb: u32,
    /// Font size in points (`6..=144`).
    pub font_size_pt: u16,
    pub bold: bool,
    pub italic: bool,
    pub anchor: ChartAnchor,
}

impl Default for SheetFloatingShape {
    fn default() -> Self {
        Self {
            id: "shape-1".to_string(),
            name: "도형 1".to_string(),
            kind: SheetShapeKind::Rect,
            text: String::new(),
            fill_rgb: Some(0xD9E1F2),
            stroke_rgb: Some(0x4472C4),
            stroke_width_centipt: 125,
            text_rgb: 0x1F2937,
            font_size_pt: 11,
            bold: false,
            italic: false,
            anchor: ChartAnchor {
                width_px: DEFAULT_SHAPE_WIDTH_PX,
                height_px: DEFAULT_SHAPE_HEIGHT_PX,
                ..ChartAnchor::default()
            },
        }
    }
}

impl SheetFloatingShape {
    #[inline]
    pub fn within_bounds(&self) -> bool {
        !self.id.trim().is_empty()
            && self.id.len() <= MAX_SHAPE_ID_BYTES
            && self.name.len() <= MAX_SHAPE_NAME_BYTES
            && self.text.len() <= MAX_SHAPE_TEXT_BYTES
            && self.fill_rgb.is_none_or(|c| c <= 0xFF_FFFF)
            && self.stroke_rgb.is_none_or(|c| c <= 0xFF_FFFF)
            && self.text_rgb <= 0xFF_FFFF
            && self.stroke_width_centipt <= MAX_SHAPE_STROKE_CENTIPT
            && (MIN_SHAPE_FONT_PT..=MAX_SHAPE_FONT_PT).contains(&self.font_size_pt)
            && image_anchor_within_bounds(&self.anchor)
    }
}

/// Validates workbook and per-sheet floating shape budgets fail-closed.
pub fn validate_workbook_sheet_shapes(stylings: &[SheetStyling]) -> Result<(), EasyOfficeError> {
    let mut total = 0usize;
    for st in stylings {
        if st.shapes.len() > MAX_SHEET_SHAPES_PER_SHEET {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 도형 수({})가 허용 상한({MAX_SHEET_SHAPES_PER_SHEET})을 초과했습니다.",
                st.shapes.len()
            )));
        }
        total = total.saturating_add(st.shapes.len());
        if total > MAX_WORKBOOK_SHAPES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "통합 문서 전체 도형 수({total})가 허용 상한({MAX_WORKBOOK_SHAPES})을 초과했습니다."
            )));
        }
        for shape in &st.shapes {
            if !shape.within_bounds() {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "시트 도형 '{}'의 크기 또는 속성 예산이 허용 상한을 초과했습니다.",
                    shape.id
                )));
            }
        }
    }
    Ok(())
}

/// Formats `0xRRGGBB` as `"#RRGGBB"`.
#[inline]
pub fn format_rgb_hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// Parses `"#RRGGBB"` or `"RRGGBB"` into 24-bit RGB.
pub fn parse_rgb_hex(raw: &str) -> Option<u32> {
    let trimmed = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(trimmed, 16).ok()
}

/// Emits `<xdr:twoCellAnchor>...<xdr:sp>...</xdr:sp><xdr:clientData/></xdr:twoCellAnchor>`.
pub(crate) fn emit_shape_anchor(
    drawing_xml: &mut String,
    shape: &SheetFloatingShape,
    shape_id: usize,
    grid: &SheetGrid<'_>,
) {
    let (fc, fr, fce, fre, tc, tr, tce, tre) = effective_image_two_cell(&shape.anchor, grid);
    let x_emu = grid
        .col_left(fc)
        .saturating_mul(EMU_PER_PX)
        .saturating_add(u64::from(fce));
    let y_emu = grid
        .rows()
        .top(fr)
        .saturating_mul(EMU_PER_PX)
        .saturating_add(u64::from(fre));
    let x1_emu = grid
        .col_left(tc)
        .saturating_mul(EMU_PER_PX)
        .saturating_add(u64::from(tce));
    let y1_emu = grid
        .rows()
        .top(tr)
        .saturating_mul(EMU_PER_PX)
        .saturating_add(u64::from(tre));
    let (w_emu, h_emu) = if shape.anchor.edit_as == AnchorEdit::TwoCell {
        (
            x1_emu.saturating_sub(x_emu).max(EMU_PER_PX),
            y1_emu.saturating_sub(y_emu).max(EMU_PER_PX),
        )
    } else {
        (
            u64::from(shape.anchor.width_px).saturating_mul(EMU_PER_PX),
            u64::from(shape.anchor.height_px).saturating_mul(EMU_PER_PX),
        )
    };
    let edit_attr = match shape.anchor.edit_as {
        AnchorEdit::TwoCell => String::new(),
        other => format!(" editAs=\"{}\"", other.as_str()),
    };
    let disp_name = if shape.name.trim().is_empty() {
        shape.id.as_str()
    } else {
        shape.name.as_str()
    };
    let tx_box_attr = if shape.kind.is_text_box() {
        " txBox=\"1\""
    } else {
        ""
    };
    let _ = write!(
        drawing_xml,
        "<xdr:twoCellAnchor{edit_attr}>\
         <xdr:from><xdr:col>{fc}</xdr:col><xdr:colOff>{fce}</xdr:colOff>\
         <xdr:row>{fr}</xdr:row><xdr:rowOff>{fre}</xdr:rowOff></xdr:from>\
         <xdr:to><xdr:col>{tc}</xdr:col><xdr:colOff>{tce}</xdr:colOff>\
         <xdr:row>{tr}</xdr:row><xdr:rowOff>{tre}</xdr:rowOff></xdr:to>\
         <xdr:sp macro=\"\" textlink=\"\">\
         <xdr:nvSpPr><xdr:cNvPr id=\"{shape_id}\" name=\"{}\"/>\
         <xdr:cNvSpPr{tx_box_attr}/></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm><a:off x=\"{x_emu}\" y=\"{y_emu}\"/><a:ext cx=\"{w_emu}\" cy=\"{h_emu}\"/></a:xfrm>\
         <a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>",
        XmlSanitizer::escape(disp_name),
        shape.kind.ooxml_prst(),
    );
    match shape.fill_rgb {
        Some(rgb) => {
            let _ = write!(
                drawing_xml,
                "<a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill>",
                rgb & 0xFF_FFFF
            );
        }
        None => drawing_xml.push_str("<a:noFill/>"),
    }
    let ln_w_emu = u64::from(shape.stroke_width_centipt).saturating_mul(127);
    match shape.stroke_rgb {
        Some(rgb) if shape.stroke_width_centipt > 0 => {
            let _ = write!(
                drawing_xml,
                "<a:ln w=\"{ln_w_emu}\"><a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill></a:ln>",
                rgb & 0xFF_FFFF
            );
        }
        _ => drawing_xml.push_str("<a:ln><a:noFill/></a:ln>"),
    }
    drawing_xml.push_str("</xdr:spPr><xdr:txBody><a:bodyPr vertOverflow=\"clip\" horzOverflow=\"clip\" wrap=\"square\" anchor=\"ctr\"/><a:lstStyle/>");
    let sz_hundredths = u32::from(shape.font_size_pt).saturating_mul(100);
    let b_attr = if shape.bold { " b=\"1\"" } else { "" };
    let i_attr = if shape.italic { " i=\"1\"" } else { "" };
    let text_hex = format!("{:06X}", shape.text_rgb & 0xFF_FFFF);
    let lines: Vec<&str> = if shape.text.is_empty() {
        vec![""]
    } else {
        shape.text.split('\n').collect()
    };
    for line in lines {
        if line.is_empty() {
            let _ = write!(
                drawing_xml,
                "<a:p><a:pPr algn=\"ctr\"/><a:endParaRPr lang=\"ko-KR\" sz=\"{sz_hundredths}\"{b_attr}{i_attr}>\
                 <a:solidFill><a:srgbClr val=\"{text_hex}\"/></a:solidFill></a:endParaRPr></a:p>"
            );
        } else {
            let _ = write!(
                drawing_xml,
                "<a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"ko-KR\" sz=\"{sz_hundredths}\"{b_attr}{i_attr}>\
                 <a:solidFill><a:srgbClr val=\"{text_hex}\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
                XmlSanitizer::escape(line),
            );
        }
    }
    drawing_xml.push_str("</xdr:txBody></xdr:sp><xdr:clientData/></xdr:twoCellAnchor>");
}

/// Incremental XML parser accumulator for `<xdr:sp>` inside a worksheet drawing anchor.
#[derive(Default)]
pub(crate) struct RawShapeState {
    pub(crate) has_sp: bool,
    pub(crate) is_text_box: bool,
    pub(crate) prst: Option<String>,
    pub(crate) fill_rgb: Option<u32>,
    pub(crate) fill_none: bool,
    pub(crate) stroke_rgb: Option<u32>,
    pub(crate) stroke_none: bool,
    pub(crate) stroke_width_centipt: Option<u16>,
    pub(crate) text_rgb: Option<u32>,
    pub(crate) font_size_pt: Option<u16>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) text: String,
    pub(crate) text_overflow: bool,
    in_sp: bool,
    in_sp_pr: bool,
    in_ln: bool,
    in_effect_lst: bool,
    in_tx_body: bool,
    in_r_pr: bool,
    in_t: bool,
    para_count: u32,
    styled_run_seen: bool,
}

impl RawShapeState {
    pub(crate) fn on_start(&mut self, tag: &str, attrs: &Attrs<'_>) {
        match tag {
            "sp" => {
                self.has_sp = true;
                self.in_sp = true;
            }
            "cNvSpPr" if self.in_sp => {
                if attrs
                    .get("txBox")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                {
                    self.is_text_box = true;
                }
            }
            "spPr" if self.in_sp => self.in_sp_pr = true,
            "prstGeom" if self.in_sp_pr => {
                if let Some(p) = attrs.get("prst").filter(|s| !s.is_empty()) {
                    self.prst = Some(p.into_owned());
                }
            }
            "ln" if self.in_sp_pr => {
                self.in_ln = true;
                if let Some(w_emu) = attrs.get("w").and_then(|v| v.trim().parse::<u64>().ok()) {
                    let cpt = w_emu
                        .saturating_add(63)
                        .saturating_div(127)
                        .min(u64::from(MAX_SHAPE_STROKE_CENTIPT))
                        as u16;
                    self.stroke_width_centipt = Some(cpt);
                }
            }
            "effectLst" if self.in_sp => self.in_effect_lst = true,
            "noFill" if self.in_sp_pr && !self.in_effect_lst => {
                if self.in_ln {
                    self.stroke_none = true;
                } else {
                    self.fill_none = true;
                }
            }
            "srgbClr" if self.in_sp && !self.in_effect_lst => {
                if let Some(rgb) = attrs.get("val").and_then(|v| parse_rgb_hex(&v)) {
                    if self.in_r_pr {
                        if self.text_rgb.is_none() {
                            self.text_rgb = Some(rgb);
                        }
                    } else if self.in_ln {
                        self.stroke_rgb = Some(rgb);
                        self.stroke_none = false;
                    } else if self.in_sp_pr {
                        self.fill_rgb = Some(rgb);
                        self.fill_none = false;
                    }
                }
            }
            "txBody" if self.in_sp => self.in_tx_body = true,
            "p" if self.in_tx_body => {
                if self.para_count > 0 && !self.text_overflow {
                    if self.text.len() < MAX_SHAPE_TEXT_BYTES {
                        self.text.push('\n');
                    } else {
                        self.text_overflow = true;
                    }
                }
                self.para_count = self.para_count.saturating_add(1);
            }
            "rPr" | "endParaRPr" if self.in_tx_body => {
                self.in_r_pr = true;
                if !self.styled_run_seen {
                    self.styled_run_seen = true;
                    if let Some(sz) = attrs.get("sz").and_then(|v| v.trim().parse::<u32>().ok()) {
                        let pt = ((sz + 50) / 100)
                            .clamp(u32::from(MIN_SHAPE_FONT_PT), u32::from(MAX_SHAPE_FONT_PT))
                            as u16;
                        self.font_size_pt = Some(pt);
                    }
                    if attrs
                        .get("b")
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    {
                        self.bold = true;
                    }
                    if attrs
                        .get("i")
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    {
                        self.italic = true;
                    }
                }
            }
            "t" if self.in_tx_body => self.in_t = true,
            _ => {}
        }
    }

    pub(crate) fn on_text(&mut self, text: &str) {
        if !self.in_t || self.text_overflow {
            return;
        }
        if self.text.len().saturating_add(text.len()) > MAX_SHAPE_TEXT_BYTES {
            self.text_overflow = true;
            return;
        }
        self.text.push_str(text);
    }

    pub(crate) fn on_end(&mut self, tag: &str) {
        match tag {
            "sp" => {
                self.in_sp = false;
                self.in_sp_pr = false;
                self.in_ln = false;
                self.in_effect_lst = false;
                self.in_tx_body = false;
                self.in_r_pr = false;
                self.in_t = false;
            }
            "spPr" => {
                self.in_sp_pr = false;
                self.in_ln = false;
                self.in_effect_lst = false;
            }
            "ln" => self.in_ln = false,
            "effectLst" => self.in_effect_lst = false,
            "txBody" => {
                self.in_tx_body = false;
                self.in_r_pr = false;
                self.in_t = false;
            }
            "rPr" | "endParaRPr" => self.in_r_pr = false,
            "t" => self.in_t = false,
            _ => {}
        }
    }

    pub(crate) fn into_shape(
        self,
        idx: usize,
        name_opt: Option<&str>,
        anchor: ChartAnchor,
    ) -> Result<SheetFloatingShape, EasyOfficeError> {
        if self.text_overflow {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 도형 텍스트 길이가 허용 상한({MAX_SHAPE_TEXT_BYTES}바이트)을 초과했습니다."
            )));
        }
        let kind = SheetShapeKind::from_ooxml(self.prst.as_deref(), self.is_text_box);
        let default_fill = if kind.is_text_box() {
            Some(0xFFFFFF)
        } else {
            Some(0xD9E1F2)
        };
        let fill_rgb = if self.fill_none {
            None
        } else {
            self.fill_rgb.or(default_fill)
        };
        let stroke_rgb = if self.stroke_none {
            None
        } else {
            self.stroke_rgb.or(Some(0x4472C4))
        };
        let stroke_width_centipt = if stroke_rgb.is_none() {
            0
        } else {
            self.stroke_width_centipt.unwrap_or(125)
        };
        let name = name_opt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| truncate_utf8(s, MAX_SHAPE_NAME_BYTES))
            .unwrap_or_else(|| {
                if kind.is_text_box() {
                    format!("텍스트 상자 {}", idx + 1)
                } else {
                    format!("도형 {}", idx + 1)
                }
            });
        Ok(SheetFloatingShape {
            id: format!("shape-{}", idx + 1),
            name,
            kind,
            text: self.text,
            fill_rgb,
            stroke_rgb,
            stroke_width_centipt,
            text_rgb: self.text_rgb.unwrap_or(0x1F2937),
            font_size_pt: self.font_size_pt.unwrap_or(11),
            bold: self.bold,
            italic: self.italic,
            anchor,
        })
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut cut = max_bytes;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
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
        let has_fill = shape.fill_rgb.is_some();
        let has_stroke = shape.stroke_rgb.is_some() && shape.stroke_width_centipt > 0;
        if has_fill || has_stroke {
            let mut op = String::from("q ");
            if let Some(fill) = shape.fill_rgb {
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
