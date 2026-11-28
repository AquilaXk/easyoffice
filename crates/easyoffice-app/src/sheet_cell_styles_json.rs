//! Named cell styles in the save payload and the open payload (PD-404): a workbook-level `cellStyles` list
//! `[{"name":"강조","builtin":26,"parts":63,"style":{...}}]` and a cell's `"cs"`, the 1-based entry of it that the cell is made from.
//!
//! `parts` is the bit set of the groups the style carries (1 number format, 2 alignment, 4 font, 8 border, 16 fill, 32 protection).
//! `style` holds the flags, `sizePt`, the format code as `nf` text, the font family as `font` text, and the look keys of
//! `sheet_look_json` (`ha`, `va`, `wrap`, `rot`, `bd`, `fill`, `fc`, protection). A value outside the bounds refuses the payload.

use std::fmt::Write;
use std::sync::Arc;

use easyoffice_formats::{
    check_cell_styles, CellStyle, EasyOfficeError, NamedCellStyle, SheetStyling, StrictJsonValue,
    MAX_CELL_STYLES, MAX_SIZE_PT, MIN_SIZE_PT,
};

use crate::convert_structured::{as_array, as_object, field, invalid, opt_str, JsonObject};
use crate::sheet_look_json::{parse_look, write_look};

fn flag(obj: &JsonObject, key: &str) -> Result<bool, EasyOfficeError> {
    field(obj, key).map_or(Ok(false), |v| {
        v.as_bool().ok_or_else(|| {
            invalid(format!(
                "구조화 저장: 셀 스타일의 '{key}'는 true/false여야 합니다."
            ))
        })
    })
}

fn parse_style(obj: &JsonObject, name: &str) -> Result<NamedCellStyle, EasyOfficeError> {
    let style_obj = field(obj, "style")
        .map(|v| as_object(v, "style"))
        .transpose()?
        .unwrap_or(&[]);
    let size_pt = match field(style_obj, "sizePt") {
        None => None,
        Some(StrictJsonValue::Number(raw)) => raw
            .parse::<f64>()
            .ok()
            .filter(|pt| (MIN_SIZE_PT..=MAX_SIZE_PT).contains(pt))
            .map(|pt| (pt * 100.0).round() / 100.0)
            .map(Some)
            .ok_or_else(|| invalid("구조화 저장: 셀 스타일의 'sizePt'가 범위를 벗어났습니다."))?,
        Some(_) => {
            return Err(invalid(
                "구조화 저장: 셀 스타일의 'sizePt'는 숫자여야 합니다.",
            ))
        }
    };
    let mut style = CellStyle {
        bold: flag(style_obj, "bold")?,
        italic: flag(style_obj, "italic")?,
        underline: flag(style_obj, "underline")?,
        strike: flag(style_obj, "strike")?,
        size_pt,
        ..CellStyle::default()
    };
    parse_look(style_obj, &mut style)?;
    let builtin_id = match field(obj, "builtin") {
        None => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(|| invalid("구조화 저장: 셀 스타일의 'builtin'은 정수여야 합니다."))?,
        ),
    };
    let parts = match field(obj, "parts") {
        None => easyoffice_formats::ALL_PARTS,
        Some(v) => v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| invalid("구조화 저장: 셀 스타일의 'parts'는 정수여야 합니다."))?,
    };
    Ok(NamedCellStyle {
        name: name.to_string(),
        builtin_id,
        parts,
        style,
        num_fmt_code: opt_str(style_obj, "nf")?.map(str::to_string),
        font_name: opt_str(style_obj, "font")?.map(str::to_string),
    })
}

/// The workbook's `cellStyles` (none when the payload has no list), checked as a whole: the count, the names and every style.
pub(crate) fn parse_cell_styles(
    entries: &JsonObject,
) -> Result<Arc<Vec<NamedCellStyle>>, EasyOfficeError> {
    let Some(v) = field(entries, "cellStyles") else {
        return Ok(Arc::default());
    };
    let items = as_array(v, "cellStyles")?;
    if items.len() > MAX_CELL_STYLES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "셀 스타일 수가 상한({MAX_CELL_STYLES})을 초과했습니다."
        )));
    }
    let list = items
        .iter()
        .map(|item| {
            let obj = as_object(item, "cellStyles[]")?;
            let name = opt_str(obj, "name")?
                .ok_or_else(|| invalid("구조화 저장: 셀 스타일에 'name'이 필요합니다."))?;
            parse_style(obj, name)
        })
        .collect::<Result<Vec<_>, _>>()?;
    check_cell_styles(&list)?;
    Ok(Arc::new(list))
}

/// The `cs` of a cell's style object: `0` when it has none; a number past the list of `count` styles refuses the payload.
pub(crate) fn parse_cell_style_ref(obj: &JsonObject, count: usize) -> Result<u16, EasyOfficeError> {
    let Some(v) = field(obj, "cs") else {
        return Ok(0);
    };
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n <= count)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| invalid("구조화 저장: 'cs'가 'cellStyles' 범위를 벗어났습니다."))
}

/// `,"cellStyles":[...]` of the open answer: the workbook's list, from the first sheet (nothing when it is empty).
pub(crate) fn write_cell_styles(
    out: &mut String,
    styling: Option<&SheetStyling>,
    push_str: fn(&mut String, &str),
) {
    let Some(list) = styling.map(|s| &s.cell_styles).filter(|l| !l.is_empty()) else {
        return;
    };
    out.push_str(",\"cellStyles\":[");
    for (i, named) in list.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_str(out, &named.name);
        if let Some(id) = named.builtin_id {
            let _ = write!(out, ",\"builtin\":{id}");
        }
        let _ = write!(out, ",\"parts\":{},\"style\":{{", named.parts);
        let mut wrote = false;
        let s = &named.style;
        for (on, key) in [
            (s.bold, "bold"),
            (s.italic, "italic"),
            (s.underline, "underline"),
            (s.strike, "strike"),
        ] {
            if on {
                out.push_str(if wrote { "," } else { "" });
                wrote = true;
                let _ = write!(out, "\"{key}\":true");
            }
        }
        if let Some(size) = s.size_pt {
            out.push_str(if wrote { "," } else { "" });
            wrote = true;
            let _ = write!(out, "\"sizePt\":{size}");
        }
        for (key, text) in [("nf", &named.num_fmt_code), ("font", &named.font_name)] {
            if let Some(text) = text {
                out.push_str(if wrote { "," } else { "" });
                wrote = true;
                let _ = write!(out, "\"{key}\":");
                push_str(out, text);
            }
        }
        write_look(out, s, &mut wrote);
        out.push_str("}}");
    }
    out.push(']');
}
