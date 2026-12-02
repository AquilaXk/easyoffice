//! JSON wire serialization and `structure` row/column shifting for worksheet
//! floating shapes and text boxes (`shapes`, `PD-425`).

use std::fmt::Write;

use easyoffice_formats::{
    format_rgb_hex, parse_rgb_hex, EasyOfficeError, SheetFloatingShape, SheetGrid, SheetShapeKind,
    StrictJsonValue, MAX_SHAPE_FONT_PT, MAX_SHAPE_ID_BYTES, MAX_SHAPE_NAME_BYTES,
    MAX_SHAPE_STROKE_CENTIPT, MAX_SHAPE_TEXT_BYTES, MAX_SHEET_SHAPES_PER_SHEET, MIN_SHAPE_FONT_PT,
};
use easyoffice_sheet::AxisEdit;

use crate::sheet_media_notes_json::{parse_image_anchor, shift_floating_anchor, write_anchor_json};
use crate::EasyOfficeIpcRouter;

fn invalid(msg: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(msg.to_string())
}

fn opt_str<'a>(
    entries: &'a [(String, StrictJsonValue)],
    key: &str,
    label: &str,
) -> Result<Option<&'a str>, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, key) {
        None | Some(StrictJsonValue::Null) => Ok(None),
        Some(StrictJsonValue::Str(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(invalid(&format!("{label} 값이 문자열이어야 합니다."))),
    }
}

fn parse_opt_color(
    entries: &[(String, StrictJsonValue)],
    key: &str,
    default: Option<u32>,
) -> Result<Option<u32>, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, key) {
        None => Ok(default),
        Some(StrictJsonValue::Null) => Ok(None),
        Some(StrictJsonValue::Str(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
                Ok(None)
            } else {
                parse_rgb_hex(trimmed)
                    .map(Some)
                    .ok_or_else(|| invalid(&format!("도형 {key} 색상 형식이 올바르지 않습니다.")))
            }
        }
        Some(_) => Err(invalid(&format!("도형 {key} 값이 문자열이어야 합니다."))),
    }
}

fn parse_opt_bool(
    entries: &[(String, StrictJsonValue)],
    key: &str,
) -> Result<bool, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, key) {
        None | Some(StrictJsonValue::Null) => Ok(false),
        Some(StrictJsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(invalid(&format!("도형 {key} 값이 불리언이어야 합니다."))),
    }
}

fn json_num(v: &StrictJsonValue) -> Option<f64> {
    match v {
        StrictJsonValue::Number(raw) => raw.parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn parse_stroke_centipt(
    entries: &[(String, StrictJsonValue)],
    has_stroke: bool,
) -> Result<u16, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, "strokeWidthPt") {
        None | Some(StrictJsonValue::Null) => Ok(if has_stroke { 125 } else { 0 }),
        Some(v) => {
            let Some(pt) = json_num(v).filter(|n| *n >= 0.0) else {
                return Err(invalid("도형 선 두께가 0 이상의 숫자여야 합니다."));
            };
            let cpt = (pt * 100.0).round();
            if cpt > f64::from(MAX_SHAPE_STROKE_CENTIPT) {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "도형 선 두께가 허용 상한(100pt)을 초과했습니다.".to_string(),
                ));
            }
            Ok(cpt as u16)
        }
    }
}

fn parse_font_size_pt(entries: &[(String, StrictJsonValue)]) -> Result<u16, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, "fontSizePt") {
        None | Some(StrictJsonValue::Null) => Ok(11),
        Some(v) => {
            let Some(n) = json_num(v) else {
                return Err(invalid("도형 글꼴 크기가 숫자여야 합니다."));
            };
            let pt = n.round();
            if pt < f64::from(MIN_SHAPE_FONT_PT) || pt > f64::from(MAX_SHAPE_FONT_PT) {
                return Err(invalid(
                    "도형 글꼴 크기가 허용 범위(6..=144pt)를 벗어났습니다.",
                ));
            }
            Ok(pt as u16)
        }
    }
}

/// Parses `sheets[i].shapes` for open/save/structure IPC fail-closed.
pub(crate) fn parse_shapes(
    v: &StrictJsonValue,
    grid: &SheetGrid<'_>,
) -> Result<Vec<SheetFloatingShape>, EasyOfficeError> {
    let Some(items) = v.as_array() else {
        return Err(invalid("시트의 도형 목록이 배열이어야 합니다."));
    };
    if items.len() > MAX_SHEET_SHAPES_PER_SHEET {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "시트 도형 수가 허용 상한({MAX_SHEET_SHAPES_PER_SHEET})을 초과했습니다."
        )));
    }
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            return Err(invalid("도형 항목이 객체여야 합니다."));
        };
        let id = match opt_str(obj, "id", "도형 id")? {
            None => format!("shape-{}", idx + 1),
            Some("") => return Err(invalid("도형 id가 비어 있습니다.")),
            Some(s) if s.len() > MAX_SHAPE_ID_BYTES => {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "도형 id 길이가 허용 상한을 초과했습니다.".to_string(),
                ));
            }
            Some(s) => s.to_string(),
        };
        let kind_str = opt_str(obj, "kind", "도형 종류")?.unwrap_or("rect");
        let kind = SheetShapeKind::parse_json(kind_str)
            .ok_or_else(|| invalid(&format!("지원하지 않는 도형 종류입니다: {kind_str}")))?;
        let name = match opt_str(obj, "name", "도형 이름")? {
            None | Some("") => {
                if kind.is_text_box() {
                    format!("텍스트 상자 {}", idx + 1)
                } else {
                    format!("도형 {}", idx + 1)
                }
            }
            Some(s) if s.len() > MAX_SHAPE_NAME_BYTES => {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "도형 이름 길이가 허용 상한을 초과했습니다.".to_string(),
                ));
            }
            Some(s) => s.to_string(),
        };
        let text = opt_str(obj, "text", "도형 텍스트")?
            .unwrap_or("")
            .to_string();
        if text.len() > MAX_SHAPE_TEXT_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "도형 텍스트 길이가 허용 상한({MAX_SHAPE_TEXT_BYTES}바이트)을 초과했습니다."
            )));
        }
        let default_fill = if kind.is_text_box() {
            Some(0xFFFFFF)
        } else {
            Some(0xD9E1F2)
        };
        let fill_rgb = parse_opt_color(obj, "fill", default_fill)?;
        let stroke_rgb = parse_opt_color(obj, "stroke", Some(0x4472C4))?;
        let stroke_width_centipt = parse_stroke_centipt(obj, stroke_rgb.is_some())?;
        let text_rgb = parse_opt_color(obj, "textColor", Some(0x1F2937))?.unwrap_or(0x1F2937);
        let font_size_pt = parse_font_size_pt(obj)?;
        let bold = parse_opt_bool(obj, "bold")?;
        let italic = parse_opt_bool(obj, "italic")?;
        let anchor = parse_image_anchor(StrictJsonValue::get_field(obj, "anchor"), grid)?;
        out.push(SheetFloatingShape {
            id,
            name,
            kind,
            text,
            fill_rgb,
            stroke_rgb,
            stroke_width_centipt,
            text_rgb,
            font_size_pt,
            bold,
            italic,
            anchor,
        });
    }
    Ok(out)
}

pub(crate) fn write_shapes_json(out: &mut String, shapes: &[SheetFloatingShape]) {
    out.push('[');
    for (i, sh) in shapes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":\"");
        EasyOfficeIpcRouter::escape_json_into(out, &sh.id);
        out.push_str("\",\"name\":\"");
        EasyOfficeIpcRouter::escape_json_into(out, &sh.name);
        let _ = write!(out, "\",\"kind\":\"{}\",\"text\":\"", sh.kind.as_str());
        EasyOfficeIpcRouter::escape_json_into(out, &sh.text);
        out.push('"');
        match sh.fill_rgb {
            Some(rgb) => {
                let _ = write!(out, ",\"fill\":\"{}\"", format_rgb_hex(rgb));
            }
            None => out.push_str(",\"fill\":\"none\""),
        }
        match sh.stroke_rgb {
            Some(rgb) => {
                let _ = write!(out, ",\"stroke\":\"{}\"", format_rgb_hex(rgb));
            }
            None => out.push_str(",\"stroke\":\"none\""),
        }
        let stroke_pt = f64::from(sh.stroke_width_centipt) / 100.0;
        let _ = write!(
            out,
            ",\"strokeWidthPt\":{stroke_pt},\"textColor\":\"{}\",\"fontSizePt\":{},\"bold\":{},\"italic\":{},\"anchor\":",
            format_rgb_hex(sh.text_rgb),
            sh.font_size_pt,
            sh.bold,
            sh.italic
        );
        write_anchor_json(out, &sh.anchor);
        out.push('}');
    }
    out.push(']');
}

pub(crate) fn shapes_json(shapes: &[SheetFloatingShape]) -> String {
    let mut out = String::with_capacity(64 + shapes.len() * 192);
    write_shapes_json(&mut out, shapes);
    out
}

pub(crate) fn shift_shapes(
    shapes: &[SheetFloatingShape],
    edit: &AxisEdit,
    grid: &SheetGrid<'_>,
) -> Vec<SheetFloatingShape> {
    shapes
        .iter()
        .map(|sh| {
            let mut copy = sh.clone();
            copy.anchor = shift_floating_anchor(sh.anchor, edit, grid);
            copy
        })
        .collect()
}
