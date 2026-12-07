//! Structured JSON encoding and strict parsing for document design themes (`docTheme`),
//! edit restrictions (`docProtection`), and picture arrangement/masking (`RichImageArrange`) (`PD-471`).

use std::fmt::Write;

use easyoffice_formats::{
    EasyOfficeError, RichDocTheme, RichDocument, RichDocumentProtection, RichEditRestriction,
    RichImageArrange, RichImageMask, MAX_DOC_IMAGE_Z_INDEX, MAX_DOC_OBJECT_GROUP_ID,
};

use super::{as_array, as_object, field, invalid, opt_bool, opt_bounded, opt_str, JsonObject};
use crate::EasyOfficeIpcRouter;

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    EasyOfficeIpcRouter::escape_json_into(out, s);
    out.push('"');
}

/// Appends image object-layer fields (`maskShape`, `zIndex`, `locked`, `hidden`, `groupId`) when non-default.
pub(crate) fn write_image_arrange_fields(out: &mut String, arrange: RichImageArrange) {
    if let Some(mask) = arrange.mask_shape {
        let _ = write!(out, ",\"maskShape\":\"{}\"", mask.wire_name());
    }
    if let Some(z) = arrange.z_index {
        let _ = write!(out, ",\"zIndex\":{z}");
    }
    if arrange.locked {
        out.push_str(",\"locked\":true");
    }
    if arrange.hidden {
        out.push_str(",\"hidden\":true");
    }
    if let Some(g) = arrange.group_id {
        let _ = write!(out, ",\"groupId\":{g}");
    }
}

/// Parses and validates picture arrangement/masking fields; out-of-range values fail closed.
pub(crate) fn parse_image_arrange(obj: &JsonObject) -> Result<RichImageArrange, EasyOfficeError> {
    let mask_shape = match opt_str(obj, "maskShape")?.filter(|s| !s.is_empty()) {
        None => None,
        Some(name) => Some(
            RichImageMask::from_wire_name(name)
                .ok_or_else(|| invalid(format!("구조화 저장: 알 수 없는 그림 마스크 '{name}'")))?,
        ),
    };
    let z_index = opt_bounded(
        obj,
        "zIndex",
        -i64::from(MAX_DOC_IMAGE_Z_INDEX),
        i64::from(MAX_DOC_IMAGE_Z_INDEX),
    )?
    .map(|v| v as i32)
    .filter(|&v| v != 0);
    let locked = opt_bool(obj, "locked")?;
    let hidden = opt_bool(obj, "hidden")?;
    let group_id =
        opt_bounded(obj, "groupId", 1, i64::from(MAX_DOC_OBJECT_GROUP_ID))?.map(|v| v as u16);
    RichImageArrange {
        mask_shape,
        z_index,
        locked,
        hidden,
        group_id,
    }
    .checked()
    .ok_or_else(|| invalid("구조화 저장: 그림 정렬·마스크 값이 허용 범위를 벗어났습니다."))
}

/// Parses optional `docTheme` object from a document save payload.
pub(crate) fn parse_doc_theme(
    entries: &JsonObject,
) -> Result<Option<RichDocTheme>, EasyOfficeError> {
    let Some(value) = field(entries, "docTheme") else {
        return Ok(None);
    };
    let obj = as_object(value, "docTheme")?;
    let name = opt_str(obj, "name")?
        .ok_or_else(|| invalid("구조화 저장: 'docTheme.name'이 필요합니다."))?
        .to_string();
    let major_font = opt_str(obj, "majorFont")?
        .ok_or_else(|| invalid("구조화 저장: 'docTheme.majorFont'가 필요합니다."))?
        .to_string();
    let minor_font = opt_str(obj, "minorFont")?
        .ok_or_else(|| invalid("구조화 저장: 'docTheme.minorFont'가 필요합니다."))?
        .to_string();
    let raw_colors = field(obj, "colors")
        .ok_or_else(|| invalid("구조화 저장: 'docTheme.colors'가 필요합니다."))?;
    let list = as_array(raw_colors, "docTheme.colors")?;
    if list.len() != 12 {
        return Err(invalid(
            "구조화 저장: 'docTheme.colors'는 12색이어야 합니다.",
        ));
    }
    let mut colors: [String; 12] = Default::default();
    for (idx, item) in list.iter().enumerate() {
        let s = item
            .as_str()
            .ok_or_else(|| invalid("구조화 저장: 'docTheme.colors' 항목은 문자열이어야 합니다."))?;
        colors[idx] = s.to_string();
    }
    let style_set = opt_str(obj, "styleSet")?
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let para_spacing = opt_str(obj, "paraSpacing")?
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let effect = opt_str(obj, "effect")?
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    RichDocTheme {
        name,
        colors,
        major_font,
        minor_font,
        style_set,
        para_spacing,
        effect,
    }
    .checked()
    .map(Some)
    .ok_or_else(|| invalid("구조화 저장: 'docTheme' 값이 허용 범위를 벗어났습니다."))
}

/// Parses optional `docProtection` object from a document save payload.
pub(crate) fn parse_doc_protection(
    entries: &JsonObject,
) -> Result<Option<RichDocumentProtection>, EasyOfficeError> {
    let Some(value) = field(entries, "docProtection") else {
        return Ok(None);
    };
    let obj = as_object(value, "docProtection")?;
    let edit_raw = opt_str(obj, "edit")?
        .ok_or_else(|| invalid("구조화 저장: 'docProtection.edit'이 필요합니다."))?;
    let edit = RichEditRestriction::from_wire_name(edit_raw).ok_or_else(|| {
        invalid(format!(
            "구조화 저장: 알 수 없는 편집 제한 유형 '{edit_raw}'"
        ))
    })?;
    let enforcement = opt_bool(obj, "enforcement")?;
    let password_hash = opt_str(obj, "passwordHash")?
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let salt = opt_str(obj, "salt")?
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    RichDocumentProtection {
        edit,
        enforcement,
        password_hash,
        salt,
    }
    .checked()
    .map(Some)
    .ok_or_else(|| invalid("구조화 저장: 'docProtection' 값이 허용 범위를 벗어났습니다."))
}

/// Appends `,"docTheme":{…}` and `,"docProtection":{…}` to an open JSON response when present.
pub(crate) fn write_doc_design(out: &mut String, doc: &RichDocument) {
    if let Some(theme) = &doc.theme {
        out.push_str(",\"docTheme\":{\"name\":");
        push_json_str(out, &theme.name);
        out.push_str(",\"colors\":[");
        for (idx, hex) in theme.colors.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            push_json_str(out, hex);
        }
        out.push_str("],\"majorFont\":");
        push_json_str(out, &theme.major_font);
        out.push_str(",\"minorFont\":");
        push_json_str(out, &theme.minor_font);
        if let Some(ref s) = theme.style_set {
            out.push_str(",\"styleSet\":");
            push_json_str(out, s);
        }
        if let Some(ref s) = theme.para_spacing {
            out.push_str(",\"paraSpacing\":");
            push_json_str(out, s);
        }
        if let Some(ref s) = theme.effect {
            out.push_str(",\"effect\":");
            push_json_str(out, s);
        }
        out.push('}');
    }
    if let Some(prot) = &doc.protection {
        let _ = write!(
            out,
            ",\"docProtection\":{{\"edit\":\"{}\",\"enforcement\":{}",
            prot.edit.wire_name(),
            prot.enforcement
        );
        if let Some(ref h) = prot.password_hash {
            out.push_str(",\"passwordHash\":");
            push_json_str(out, h);
        }
        if let Some(ref s) = prot.salt {
            out.push_str(",\"salt\":");
            push_json_str(out, s);
        }
        out.push('}');
    }
}
