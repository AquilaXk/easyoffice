//! JSON wire serialization and `structure` row/column shifting for worksheet
//! floating shapes and text boxes (`shapes`, `PD-425`).

use std::collections::BTreeMap;
use std::fmt::Write;

use easyoffice_formats::{
    format_rgb_hex, parse_rgb_hex, validate_sheet_omml, EasyOfficeError, SheetFloatingShape,
    SheetGrid, SheetObjectArrange, SheetObjectGroup, SheetObjectTransform, SheetShapeGradient,
    SheetShapeKind, StrictJsonValue, MAX_ALT_TEXT_BYTES, MAX_OBJECT_ARRANGE_ENTRIES,
    MAX_OBJECT_GROUPS_PER_SHEET, MAX_OBJECT_GROUP_MEMBERS, MAX_OBJECT_ID_BYTES, MAX_SHAPE_FONT_PT,
    MAX_SHAPE_ID_BYTES, MAX_SHAPE_NAME_BYTES, MAX_SHAPE_OMML_BYTES, MAX_SHAPE_STROKE_CENTIPT,
    MAX_SHAPE_TEXT_BYTES, MAX_SHEET_SHAPES_PER_SHEET, MIN_SHAPE_FONT_PT,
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

fn parse_deg_360(v: Option<&StrictJsonValue>, label: &str) -> Result<u16, EasyOfficeError> {
    match v {
        None | Some(StrictJsonValue::Null) => Ok(0),
        Some(raw) => {
            let Some(n) = json_num(raw) else {
                return Err(invalid(&format!("{label} 값이 숫자여야 합니다.")));
            };
            let deg = n.round();
            if !(0.0..360.0).contains(&deg) {
                return Err(invalid(&format!(
                    "{label} 값이 허용 범위(0..360)를 벗어났습니다."
                )));
            }
            Ok(deg as u16)
        }
    }
}

fn parse_opt_gradient(
    entries: &[(String, StrictJsonValue)],
) -> Result<Option<SheetShapeGradient>, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, "gradient") {
        None | Some(StrictJsonValue::Null) => Ok(None),
        Some(v) => {
            let Some(obj) = v.as_object() else {
                return Err(invalid("도형 그라데이션 값이 객체여야 합니다."));
            };
            let from_rgb = parse_opt_color(obj, "from", None)?
                .ok_or_else(|| invalid("도형 그라데이션 시작 색이 필요합니다."))?;
            let to_rgb = parse_opt_color(obj, "to", None)?
                .ok_or_else(|| invalid("도형 그라데이션 끝 색이 필요합니다."))?;
            let angle_deg = parse_deg_360(
                StrictJsonValue::get_field(obj, "angleDeg"),
                "도형 그라데이션 각도",
            )?;
            Ok(Some(SheetShapeGradient {
                from_rgb,
                to_rgb,
                angle_deg,
            }))
        }
    }
}

fn parse_opt_group_id(
    entries: &[(String, StrictJsonValue)],
) -> Result<Option<String>, EasyOfficeError> {
    match opt_str(entries, "groupId", "도형 groupId")? {
        None => Ok(None),
        Some(s) if s.trim().is_empty() => Ok(None),
        Some(s) if s.len() > MAX_OBJECT_ID_BYTES => Err(EasyOfficeError::ResourceBudgetExceeded(
            "도형 groupId 길이가 허용 상한을 초과했습니다.".to_string(),
        )),
        Some(s) => Ok(Some(s.to_string())),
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
            Some(s) if s.trim().is_empty() => return Err(invalid("도형 id가 비어 있습니다.")),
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
        let alt = match opt_str(obj, "alt", "도형 대체 텍스트")? {
            None => String::new(),
            Some(s) if s.len() > MAX_ALT_TEXT_BYTES => {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "도형 대체 텍스트 길이가 허용 상한({MAX_ALT_TEXT_BYTES}바이트)을 초과했습니다."
                )));
            }
            Some(s) => s.trim().chars().filter(|c| !c.is_control()).collect(),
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
        let gradient = parse_opt_gradient(obj)?;
        let stroke_rgb = parse_opt_color(obj, "stroke", Some(0x4472C4))?;
        let stroke_width_centipt = parse_stroke_centipt(obj, stroke_rgb.is_some())?;
        let text_rgb = parse_opt_color(obj, "textColor", Some(0x1F2937))?.unwrap_or(0x1F2937);
        let font_size_pt = parse_font_size_pt(obj)?;
        let bold = parse_opt_bool(obj, "bold")?;
        let italic = parse_opt_bool(obj, "italic")?;
        let rot_deg = parse_deg_360(StrictJsonValue::get_field(obj, "rot"), "도형 회전 각도")?;
        let flip_h = parse_opt_bool(obj, "flipH")?;
        let flip_v = parse_opt_bool(obj, "flipV")?;
        let hidden = parse_opt_bool(obj, "hidden")?;
        let group_id = parse_opt_group_id(obj)?;
        let math_omml = match opt_str(obj, "mathOmml", "수식 OMML")? {
            None => None,
            Some(s) if s.trim().is_empty() => None,
            Some(s) if s.len() > MAX_SHAPE_OMML_BYTES => {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "수식 OMML 길이가 허용 상한({MAX_SHAPE_OMML_BYTES}바이트)을 초과했습니다."
                )));
            }
            Some(s) => Some(
                validate_sheet_omml(s)
                    .ok_or_else(|| invalid("유효하지 않은 수식 OMML입니다."))?
                    .0,
            ),
        };
        let anchor = parse_image_anchor(StrictJsonValue::get_field(obj, "anchor"), grid)?;
        out.push(SheetFloatingShape {
            id,
            name,
            alt,
            kind,
            text,
            fill_rgb,
            gradient,
            stroke_rgb,
            stroke_width_centipt,
            text_rgb,
            font_size_pt,
            bold,
            italic,
            rot_deg,
            flip_h,
            flip_v,
            hidden,
            group_id,
            math_omml,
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
        if !sh.alt.is_empty() {
            out.push_str(",\"alt\":\"");
            EasyOfficeIpcRouter::escape_json_into(out, &sh.alt);
            out.push('"');
        }
        match sh.fill_rgb {
            Some(rgb) => {
                let _ = write!(out, ",\"fill\":\"{}\"", format_rgb_hex(rgb));
            }
            None => out.push_str(",\"fill\":\"none\""),
        }
        if let Some(g) = sh.gradient {
            let _ = write!(
                out,
                ",\"gradient\":{{\"from\":\"{}\",\"to\":\"{}\",\"angleDeg\":{}}}",
                format_rgb_hex(g.from_rgb),
                format_rgb_hex(g.to_rgb),
                g.angle_deg
            );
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
            ",\"strokeWidthPt\":{stroke_pt},\"textColor\":\"{}\",\"fontSizePt\":{},\"bold\":{},\"italic\":{}",
            format_rgb_hex(sh.text_rgb),
            sh.font_size_pt,
            sh.bold,
            sh.italic
        );
        if sh.rot_deg != 0 {
            let _ = write!(out, ",\"rot\":{}", sh.rot_deg);
        }
        if sh.flip_h {
            out.push_str(",\"flipH\":true");
        }
        if sh.flip_v {
            out.push_str(",\"flipV\":true");
        }
        if sh.hidden {
            out.push_str(",\"hidden\":true");
        }
        if let Some(gid) = &sh.group_id {
            out.push_str(",\"groupId\":\"");
            EasyOfficeIpcRouter::escape_json_into(out, gid);
            out.push('"');
        }
        if let Some(omml) = &sh.math_omml {
            out.push_str(",\"mathOmml\":\"");
            EasyOfficeIpcRouter::escape_json_into(out, omml);
            out.push('"');
        }
        out.push_str(",\"anchor\":");
        write_anchor_json(out, &sh.anchor);
        out.push('}');
    }
    out.push(']');
}

fn parse_id_list(
    v: &StrictJsonValue,
    label: &str,
    limit: usize,
) -> Result<Vec<String>, EasyOfficeError> {
    let Some(items) = v.as_array() else {
        return Err(invalid(&format!("{label} 값이 배열이어야 합니다.")));
    };
    if items.len() > limit {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "{label} 항목 수({})가 허용 상한({limit})을 초과했습니다.",
            items.len()
        )));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(s) = item.as_str() else {
            return Err(invalid(&format!("{label} 항목이 문자열이어야 합니다.")));
        };
        if s.trim().is_empty() {
            return Err(invalid(&format!("{label} 항목이 비어 있습니다.")));
        }
        if s.len() > MAX_OBJECT_ID_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "{label} 항목 길이가 허용 상한({MAX_OBJECT_ID_BYTES}바이트)을 초과했습니다."
            )));
        }
        out.push(s.to_string());
    }
    Ok(out)
}

/// Parses `sheets[i].objectArrange` fail-closed (`PD-468`).
pub(crate) fn parse_object_arrange(
    v: &StrictJsonValue,
) -> Result<SheetObjectArrange, EasyOfficeError> {
    let Some(obj) = v.as_object() else {
        return Err(invalid("objectArrange 값이 객체여야 합니다."));
    };
    let mut arrange = SheetObjectArrange::default();
    if let Some(raw) =
        StrictJsonValue::get_field(obj, "order").filter(|x| !matches!(x, StrictJsonValue::Null))
    {
        arrange.order = parse_id_list(raw, "objectArrange.order", MAX_OBJECT_ARRANGE_ENTRIES)?;
    }
    if let Some(raw) =
        StrictJsonValue::get_field(obj, "hiddenIds").filter(|x| !matches!(x, StrictJsonValue::Null))
    {
        arrange.hidden_ids =
            parse_id_list(raw, "objectArrange.hiddenIds", MAX_OBJECT_ARRANGE_ENTRIES)?;
    }
    if let Some(raw) = StrictJsonValue::get_field(obj, "transforms")
        .filter(|x| !matches!(x, StrictJsonValue::Null))
    {
        let Some(entries) = raw.as_object() else {
            return Err(invalid("objectArrange.transforms 값이 객체여야 합니다."));
        };
        if entries.len() > MAX_OBJECT_ARRANGE_ENTRIES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "objectArrange.transforms 수({})가 허용 상한({MAX_OBJECT_ARRANGE_ENTRIES})을 초과했습니다.",
                entries.len()
            )));
        }
        let mut map = BTreeMap::new();
        for (id, tf_val) in entries {
            if id.trim().is_empty() {
                return Err(invalid("개체 변형 id가 비어 있습니다."));
            }
            if id.len() > MAX_OBJECT_ID_BYTES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "개체 변형 id 길이가 허용 상한({MAX_OBJECT_ID_BYTES}바이트)을 초과했습니다."
                )));
            }
            let Some(tf_obj) = tf_val.as_object() else {
                return Err(invalid("개체 변형 항목이 객체여야 합니다."));
            };
            let rot_deg =
                parse_deg_360(StrictJsonValue::get_field(tf_obj, "rot"), "개체 회전 각도")?;
            let flip_h = parse_opt_bool(tf_obj, "flipH")?;
            let flip_v = parse_opt_bool(tf_obj, "flipV")?;
            let tf = SheetObjectTransform {
                rot_deg,
                flip_h,
                flip_v,
            };
            if !tf.is_identity() {
                map.insert(id.clone(), tf);
            }
        }
        arrange.transforms = map;
    }
    if let Some(raw) =
        StrictJsonValue::get_field(obj, "groups").filter(|x| !matches!(x, StrictJsonValue::Null))
    {
        let Some(items) = raw.as_array() else {
            return Err(invalid("objectArrange.groups 값이 배열이어야 합니다."));
        };
        if items.len() > MAX_OBJECT_GROUPS_PER_SHEET {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "objectArrange.groups 수({})가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다.",
                items.len()
            )));
        }
        let mut groups = Vec::with_capacity(items.len());
        for item in items {
            let Some(g_obj) = item.as_object() else {
                return Err(invalid("개체 그룹 항목이 객체여야 합니다."));
            };
            let id = opt_str(g_obj, "id", "그룹 id")?
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| invalid("그룹 id가 비어 있습니다."))?
                .to_string();
            let members_val = StrictJsonValue::get_field(g_obj, "members")
                .ok_or_else(|| invalid("그룹 members가 필요합니다."))?;
            let members = parse_id_list(members_val, "그룹 members", MAX_OBJECT_GROUP_MEMBERS)?;
            groups.push(SheetObjectGroup { id, members });
        }
        arrange.groups = groups;
    }
    arrange.validate()?;
    Ok(arrange)
}

pub(crate) fn write_object_arrange_json(out: &mut String, arrange: &SheetObjectArrange) {
    out.push('{');
    let mut need_comma = false;
    let push_comma = |buf: &mut String, flag: &mut bool| {
        if *flag {
            buf.push(',');
        }
        *flag = true;
    };
    if !arrange.order.is_empty() {
        push_comma(out, &mut need_comma);
        out.push_str("\"order\":[");
        for (i, id) in arrange.order.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            EasyOfficeIpcRouter::escape_json_into(out, id);
            out.push('"');
        }
        out.push(']');
    }
    if !arrange.hidden_ids.is_empty() {
        push_comma(out, &mut need_comma);
        out.push_str("\"hiddenIds\":[");
        for (i, id) in arrange.hidden_ids.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            EasyOfficeIpcRouter::escape_json_into(out, id);
            out.push('"');
        }
        out.push(']');
    }
    if !arrange.transforms.is_empty() {
        push_comma(out, &mut need_comma);
        out.push_str("\"transforms\":{");
        for (i, (id, tf)) in arrange.transforms.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            EasyOfficeIpcRouter::escape_json_into(out, id);
            let _ = write!(
                out,
                "\":{{\"rot\":{},\"flipH\":{},\"flipV\":{}}}",
                tf.rot_deg, tf.flip_h, tf.flip_v
            );
        }
        out.push('}');
    }
    if !arrange.groups.is_empty() {
        push_comma(out, &mut need_comma);
        out.push_str("\"groups\":[");
        for (i, g) in arrange.groups.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"id\":\"");
            EasyOfficeIpcRouter::escape_json_into(out, &g.id);
            out.push_str("\",\"members\":[");
            for (j, m) in g.members.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                out.push('"');
                EasyOfficeIpcRouter::escape_json_into(out, m);
                out.push('"');
            }
            out.push_str("]}");
        }
        out.push(']');
    }
    out.push('}');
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
