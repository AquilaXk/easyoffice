//! JSON of the text columns of a slide text box or shape (`textCols`, PD-465): `{"count":2,"spacingCpt":3600}`, the number of
//! columns and the gap between them in hundredths of a point. Both are bounds of the file engine; a value outside them refuses
//! the save (Fail-Closed).

use std::fmt::Write;

use easyoffice_formats::{EasyOfficeError, TextColumns, MAX_COLUMN_SPACING_CPT, MAX_TEXT_COLUMNS};

use crate::convert_structured::{as_object, field, invalid, JsonObject};
use crate::slide_ext_json::num;

/// A whole number of `obj[key]` within `range`; `default` when the key is absent.
fn whole(
    obj: &JsonObject,
    key: &str,
    range: std::ops::RangeInclusive<u32>,
    default: Option<u32>,
) -> Result<u32, EasyOfficeError> {
    let out_of_range = || {
        invalid(format!(
            "슬라이드 텍스트 열 '{key}'는 {}~{}의 정수여야 합니다.",
            range.start(),
            range.end()
        ))
    };
    match num(obj, key)? {
        Some(v)
            if v.is_finite()
                && v.fract() == 0.0
                && v >= f64::from(*range.start())
                && v <= f64::from(*range.end()) =>
        {
            Ok(v as u32)
        }
        Some(_) => Err(out_of_range()),
        None => default.ok_or_else(out_of_range),
    }
}

/// `textCols` of an element: `None` when it has none.
pub(crate) fn parse_text_cols(obj: &JsonObject) -> Result<Option<TextColumns>, EasyOfficeError> {
    let Some(v) = field(obj, "textCols") else {
        return Ok(None);
    };
    let o = as_object(v, "textCols")?;
    let count = whole(o, "count", 2..=u32::from(MAX_TEXT_COLUMNS), None)?;
    let spacing_cpt = whole(o, "spacingCpt", 0..=MAX_COLUMN_SPACING_CPT, Some(0))?;
    Ok(Some(TextColumns {
        count: count as u8,
        spacing_cpt,
    }))
}

pub(crate) fn write_text_cols(out: &mut String, cols: Option<TextColumns>) {
    if let Some(c) = cols {
        let _ = write!(
            out,
            ",\"textCols\":{{\"count\":{},\"spacingCpt\":{}}}",
            c.count, c.spacing_cpt
        );
    }
}
