//! Spreadsheet floating shapes and text boxes (`ECMA-376 Part 1 §20.5.2.29 <xdr:sp>`)
//! with fail-closed resource budgets, XLSX DrawingML serialization/parsing, and PDF rendering (`PD-425`).

#[path = "sheet_shapes_pdf.rs"]
mod pdf;
#[path = "sheet_shapes_xml.rs"]
mod xml;

pub(crate) use pdf::draw_sheet_floating_shapes;
pub(crate) use xml::{emit_shape_anchor, emit_shape_sp, shape_emu_box, RawShapeState};

use crate::rich_image::MAX_ALT_TEXT_BYTES;
use crate::sheet_styling::sheet_chart::ChartAnchor;
use crate::sheet_styling::sheet_equation_omml::validate_sheet_omml;
use crate::sheet_styling::sheet_media_notes::image_anchor_within_bounds;
use crate::sheet_styling::sheet_object_arrange::SheetShapeGradient;
use crate::{EasyOfficeError, SheetStyling};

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
    /// Accessibility alternative text (`<xdr:cNvPr descr="...">`).
    pub alt: String,
    pub kind: SheetShapeKind,
    pub text: String,
    /// Optional 24-bit RGB fill (`None` = transparent / `a:noFill`).
    pub fill_rgb: Option<u32>,
    /// Optional linear gradient fill (takes precedence over `fill_rgb` when `Some`, `PD-468`).
    pub gradient: Option<SheetShapeGradient>,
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
    /// Clockwise rotation in degrees (`0..360`, `PD-468`).
    pub rot_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub hidden: bool,
    /// Optional enclosing group id (`PD-468`).
    pub group_id: Option<String>,
    /// Optional validated OMML equation body (`<m:oMath>...</m:oMath>`, `PD-470`).
    pub math_omml: Option<String>,
    pub anchor: ChartAnchor,
}

impl Default for SheetFloatingShape {
    fn default() -> Self {
        Self {
            id: "shape-1".to_string(),
            name: "도형 1".to_string(),
            alt: String::new(),
            kind: SheetShapeKind::Rect,
            text: String::new(),
            fill_rgb: Some(0xD9E1F2),
            gradient: None,
            stroke_rgb: Some(0x4472C4),
            stroke_width_centipt: 125,
            text_rgb: 0x1F2937,
            font_size_pt: 11,
            bold: false,
            italic: false,
            rot_deg: 0,
            flip_h: false,
            flip_v: false,
            hidden: false,
            group_id: None,
            math_omml: None,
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
            && self.alt.len() <= MAX_ALT_TEXT_BYTES
            && !self.alt.chars().any(char::is_control)
            && self.text.len() <= MAX_SHAPE_TEXT_BYTES
            && self.fill_rgb.is_none_or(|c| c <= 0xFF_FFFF)
            && self.gradient.is_none_or(SheetShapeGradient::within_bounds)
            && self.stroke_rgb.is_none_or(|c| c <= 0xFF_FFFF)
            && self.text_rgb <= 0xFF_FFFF
            && self.stroke_width_centipt <= MAX_SHAPE_STROKE_CENTIPT
            && (MIN_SHAPE_FONT_PT..=MAX_SHAPE_FONT_PT).contains(&self.font_size_pt)
            && self.rot_deg < 360
            && self
                .group_id
                .as_deref()
                .is_none_or(|g| !g.trim().is_empty() && g.len() <= MAX_SHAPE_ID_BYTES)
            && self
                .math_omml
                .as_deref()
                .is_none_or(|m| validate_sheet_omml(m).is_some())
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
