//! OASIS ODF 1.3 spreadsheet floating shapes reader (`<table:shapes>`, `<draw:custom-shape>`,
//! `<draw:frame><draw:text-box>`, `<draw:g>`, `<draw:gradient>`; `PD-468`).

use std::collections::{HashMap, HashSet};

use super::PX_PER_PT;
use crate::sheet_styling::sheet_chart::ChartAnchor;
use crate::sheet_styling::sheet_media_notes::sync_image_grid_from_px;
use crate::sheet_styling::sheet_object_arrange::{
    SheetObjectGroup, SheetObjectTransform, SheetShapeGradient, MAX_OBJECT_ARRANGE_ENTRIES,
    MAX_OBJECT_GROUPS_PER_SHEET, MAX_OBJECT_GROUP_DEPTH, MAX_OBJECT_GROUP_MEMBERS,
};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::sheet_styling::sheet_shapes::{
    parse_rgb_hex, SheetFloatingShape, SheetShapeKind, DEFAULT_SHAPE_HEIGHT_PX,
    DEFAULT_SHAPE_WIDTH_PX, MAX_SHAPE_DIM_PX, MAX_SHAPE_FONT_PT, MAX_SHAPE_NAME_BYTES,
    MAX_SHAPE_STROKE_CENTIPT, MAX_SHAPE_TEXT_BYTES, MAX_SHEET_SHAPES_PER_SHEET,
    MAX_WORKBOOK_SHAPES, MIN_SHAPE_FONT_PT,
};
use crate::xml_stream::{Attrs, XmlEvent, XmlReader};
use crate::{EasyOfficeError, SheetStyling};

fn kind_from_odf(tag: &str, geom_type: Option<&str>) -> SheetShapeKind {
    if tag == "draw:frame" {
        return SheetShapeKind::TextBox;
    }
    if tag == "draw:ellipse" {
        return SheetShapeKind::Ellipse;
    }
    match geom_type.unwrap_or("rectangle") {
        "round-rectangle" => SheetShapeKind::RoundRect,
        "ellipse" | "oval" | "circle" => SheetShapeKind::Ellipse,
        "isosceles-triangle" | "right-triangle" | "triangle" => SheetShapeKind::Triangle,
        "diamond" => SheetShapeKind::Diamond,
        "right-arrow" | "left-arrow" | "up-arrow" | "down-arrow" | "left-right-arrow" => {
            SheetShapeKind::RightArrow
        }
        "round-rectangular-callout" | "rectangular-callout" | "cloud-callout" | "callout" => {
            SheetShapeKind::Callout
        }
        _ => SheetShapeKind::Rect,
    }
}

fn parse_odf_transform(raw: &str) -> SheetObjectTransform {
    let mut tf = SheetObjectTransform::default();
    let lower = raw.to_ascii_lowercase();
    if let Some(pos) = lower.find("rotate(") {
        let rest = &lower[pos + 7..];
        if let Some(end) = rest.find(')') {
            if let Ok(rad) = rest[..end].trim().parse::<f64>() {
                if rad.is_finite() {
                    let deg = (-rad.to_degrees()).round() as i64;
                    tf.rot_deg = ((deg % 360 + 360) % 360) as u16;
                }
            }
        }
    }
    if let Some(pos) = lower.find("scale(") {
        let rest = &lower[pos + 6..];
        if let Some(end) = rest.find(')') {
            let nums: Vec<f64> = rest[..end]
                .split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if let Some(&sx) = nums.first() {
                if sx < 0.0 {
                    tf.flip_h = true;
                }
            }
            if let Some(&sy) = nums.get(1) {
                if sy < 0.0 {
                    tf.flip_v = true;
                }
            }
        }
    }
    tf
}

fn parse_odf_len_px(raw: &str) -> Option<u32> {
    let s = raw.trim();
    let (num_str, factor) = if let Some(v) = s.strip_suffix("pt") {
        (v, PX_PER_PT)
    } else if let Some(v) = s.strip_suffix("cm") {
        (v, 96.0 / 2.54)
    } else if let Some(v) = s.strip_suffix("mm") {
        (v, 96.0 / 25.4)
    } else if let Some(v) = s.strip_suffix("in") {
        (v, 96.0)
    } else if let Some(v) = s.strip_suffix("px") {
        (v, 1.0)
    } else {
        (s, 1.0)
    };
    let n = num_str.trim().parse::<f64>().ok()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    Some((n * factor).round().clamp(0.0, 50_000_000.0) as u32)
}

fn parse_odf_pt(raw: &str) -> Option<f64> {
    let s = raw.trim();
    let (num_str, factor) = if let Some(v) = s.strip_suffix("pt") {
        (v, 1.0)
    } else if let Some(v) = s.strip_suffix("cm") {
        (v, 72.0 / 2.54)
    } else if let Some(v) = s.strip_suffix("mm") {
        (v, 72.0 / 25.4)
    } else if let Some(v) = s.strip_suffix("in") {
        (v, 72.0)
    } else if let Some(v) = s.strip_suffix("px") {
        (v, 72.0 / 96.0)
    } else {
        (s, 1.0)
    };
    let n = num_str.trim().parse::<f64>().ok()?;
    n.is_finite().then_some(n * factor)
}

fn parse_odf_grad_angle(raw: &str) -> u16 {
    let s = raw.trim();
    if let Some(v) = s.strip_suffix("deg") {
        if let Ok(d) = v.trim().parse::<f64>() {
            if d.is_finite() {
                return ((d.round() as i64 % 360 + 360) % 360) as u16;
            }
        }
    }
    if let Ok(tenths) = s.parse::<i64>() {
        return (((tenths / 10) % 360 + 360) % 360) as u16;
    }
    0
}

#[derive(Default, Clone)]
struct GraphicStyle {
    fill_none: bool,
    fill_rgb: Option<u32>,
    fill_gradient: Option<String>,
    stroke_none: bool,
    stroke_rgb: Option<u32>,
    stroke_width_centipt: Option<u16>,
    text_rgb: Option<u32>,
    font_size_pt: Option<u16>,
    bold: bool,
    italic: bool,
}

fn collect_gradients(
    xml: &str,
    out: &mut HashMap<String, SheetShapeGradient>,
) -> Result<(), EasyOfficeError> {
    if !xml.contains("draw:gradient") {
        return Ok(());
    }
    let mut reader = XmlReader::unbounded(xml);
    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start {
                name: "office:body",
                ..
            } => {
                reader.skip_subtree()?;
            }
            XmlEvent::Start {
                name: "draw:gradient",
                attrs,
            } => {
                if let (Some(gname), Some(from), Some(to)) = (
                    attrs.get("draw:name"),
                    attrs
                        .get("draw:start-color")
                        .and_then(|v| parse_rgb_hex(&v)),
                    attrs.get("draw:end-color").and_then(|v| parse_rgb_hex(&v)),
                ) {
                    let angle_deg = attrs
                        .get("draw:angle")
                        .map_or(0, |v| parse_odf_grad_angle(&v));
                    if out.len() < MAX_WORKBOOK_SHAPES {
                        out.insert(
                            gname.into_owned(),
                            SheetShapeGradient {
                                from_rgb: from,
                                to_rgb: to,
                                angle_deg,
                            },
                        );
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn collect_graphic_styles(
    xml: &str,
    out: &mut HashMap<String, GraphicStyle>,
) -> Result<(), EasyOfficeError> {
    if !xml.contains("style:family=\"graphic\"") {
        return Ok(());
    }
    let mut reader = XmlReader::unbounded(xml);
    let mut cur_name: Option<String> = None;
    let mut cur = GraphicStyle::default();
    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start {
                name: "office:body",
                ..
            } => {
                reader.skip_subtree()?;
            }
            XmlEvent::Start {
                name: "style:style",
                attrs,
            } => {
                if attrs.get("style:family").as_deref() == Some("graphic") {
                    cur_name = attrs.get("style:name").map(|s| s.into_owned());
                    cur = GraphicStyle::default();
                } else {
                    reader.skip_subtree()?;
                }
            }
            XmlEvent::Start {
                name: "style:graphic-properties",
                attrs,
            } if cur_name.is_some() => {
                match attrs.get("draw:fill").as_deref() {
                    Some("none") => cur.fill_none = true,
                    Some("gradient") => {
                        cur.fill_gradient =
                            attrs.get("draw:fill-gradient-name").map(|s| s.into_owned());
                    }
                    _ => {}
                }
                if let Some(rgb) = attrs.get("draw:fill-color").and_then(|v| parse_rgb_hex(&v)) {
                    cur.fill_rgb = Some(rgb);
                }
                if attrs.get("draw:stroke").as_deref() == Some("none") {
                    cur.stroke_none = true;
                }
                if let Some(rgb) = attrs
                    .get("svg:stroke-color")
                    .and_then(|v| parse_rgb_hex(&v))
                {
                    cur.stroke_rgb = Some(rgb);
                }
                if let Some(pt) = attrs.get("svg:stroke-width").and_then(|v| parse_odf_pt(&v)) {
                    let cpt = (pt * 100.0)
                        .round()
                        .clamp(0.0, f64::from(MAX_SHAPE_STROKE_CENTIPT))
                        as u16;
                    cur.stroke_width_centipt = Some(cpt);
                }
            }
            XmlEvent::Start {
                name: "style:text-properties",
                attrs,
            } if cur_name.is_some() => {
                if let Some(rgb) = attrs.get("fo:color").and_then(|v| parse_rgb_hex(&v)) {
                    cur.text_rgb = Some(rgb);
                }
                if let Some(pt) = attrs.get("fo:font-size").and_then(|v| parse_odf_pt(&v)) {
                    cur.font_size_pt = Some(
                        pt.round()
                            .clamp(f64::from(MIN_SHAPE_FONT_PT), f64::from(MAX_SHAPE_FONT_PT))
                            as u16,
                    );
                }
                if attrs
                    .get("fo:font-weight")
                    .is_some_and(|w| w == "bold" || w == "700")
                {
                    cur.bold = true;
                }
                if attrs
                    .get("fo:font-style")
                    .is_some_and(|s| s == "italic" || s == "oblique")
                {
                    cur.italic = true;
                }
            }
            XmlEvent::End("style:style") => {
                if let Some(name) = cur_name.take() {
                    if out.len() < MAX_WORKBOOK_SHAPES * 2 {
                        out.insert(name, std::mem::take(&mut cur));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

struct ActiveOdsShape {
    tag: &'static str,
    name: Option<String>,
    style_name: Option<String>,
    geom_type: Option<String>,
    x_px: u32,
    y_px: u32,
    w_px: u32,
    h_px: u32,
    tf: SheetObjectTransform,
    hidden: bool,
    has_text_box: bool,
    in_p: bool,
    in_desc: bool,
    para_count: u32,
    text: String,
    alt: String,
}

impl ActiveOdsShape {
    fn from_attrs(tag: &'static str, attrs: &Attrs<'_>) -> Self {
        let is_tb = tag == "draw:frame";
        let def_w = if is_tb { 200 } else { DEFAULT_SHAPE_WIDTH_PX };
        let def_h = if is_tb { 76 } else { DEFAULT_SHAPE_HEIGHT_PX };
        Self {
            tag,
            name: attrs.get("draw:name").map(|s| s.into_owned()),
            style_name: attrs.get("draw:style-name").map(|s| s.into_owned()),
            geom_type: None,
            x_px: attrs
                .get("svg:x")
                .and_then(|v| parse_odf_len_px(&v))
                .unwrap_or(0),
            y_px: attrs
                .get("svg:y")
                .and_then(|v| parse_odf_len_px(&v))
                .unwrap_or(0),
            w_px: attrs
                .get("svg:width")
                .and_then(|v| parse_odf_len_px(&v))
                .unwrap_or(def_w)
                .clamp(1, MAX_SHAPE_DIM_PX),
            h_px: attrs
                .get("svg:height")
                .and_then(|v| parse_odf_len_px(&v))
                .unwrap_or(def_h)
                .clamp(1, MAX_SHAPE_DIM_PX),
            tf: attrs
                .get("draw:transform")
                .map_or_else(SheetObjectTransform::default, |v| parse_odf_transform(&v)),
            hidden: attrs.get("draw:display").as_deref() == Some("none"),
            has_text_box: false,
            in_p: false,
            in_desc: false,
            para_count: 0,
            text: String::new(),
            alt: String::new(),
        }
    }
}

fn alloc_ods_group_id(raw: Option<String>, seq: &mut usize, used: &mut HashSet<String>) -> String {
    *seq = seq.saturating_add(1);
    let hint = *seq;
    if let Some(n) = raw {
        if used.insert(n.clone()) {
            return n;
        }
        let cand = truncate_utf8(&format!("{n}-{hint}"), MAX_SHAPE_NAME_BYTES);
        if used.insert(cand.clone()) {
            return cand;
        }
    }
    loop {
        let fb = format!("grp-{}", *seq);
        if used.insert(fb.clone()) {
            return fb;
        }
        *seq = seq.saturating_add(1);
    }
}

/// Reads `<table:shapes>` (`<draw:custom-shape>`, `<draw:frame><draw:text-box>`, `<draw:g>`)
/// from an ODS workbook fail-closed into `stylings[i].shapes` and `object_arrange`.
pub(crate) fn read_shapes(
    content_xml: &str,
    styles_xml: Option<&str>,
    stylings: &mut [(String, SheetStyling)],
) -> Result<(), EasyOfficeError> {
    if !content_xml.contains("<table:shapes")
        && !content_xml.contains("<draw:custom-shape")
        && !content_xml.contains("<draw:frame")
    {
        return Ok(());
    }
    let mut gradients = HashMap::new();
    if let Some(sxml) = styles_xml {
        collect_gradients(sxml, &mut gradients)?;
    }
    collect_gradients(content_xml, &mut gradients)?;
    let mut gstyles = HashMap::new();
    if let Some(sxml) = styles_xml {
        collect_graphic_styles(sxml, &mut gstyles)?;
    }
    collect_graphic_styles(content_xml, &mut gstyles)?;

    let sheet_index: HashMap<String, usize> = stylings
        .iter()
        .enumerate()
        .map(|(i, (name, _))| (name.clone(), i))
        .collect();
    let mut reader = XmlReader::unbounded(content_xml);
    let mut cur_sheet: Option<usize> = None;
    let mut in_table_shapes = false;
    let mut group_stack: Vec<(String, Vec<String>)> = Vec::new();
    let mut used_group_ids: HashSet<String> = HashSet::new();
    let mut sheet_group_count = 0usize;
    let mut group_id_seq = 0usize;
    let mut active: Option<ActiveOdsShape> = None;
    let mut wb_shapes = 0usize;

    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start {
                name:
                    "office:automatic-styles"
                    | "office:styles"
                    | "office:font-face-decls"
                    | "office:scripts"
                    | "office:meta",
                ..
            } if cur_sheet.is_none() => {
                reader.skip_subtree()?;
            }
            XmlEvent::Start {
                name: "table:table",
                attrs,
            } => {
                cur_sheet = attrs
                    .get("table:name")
                    .and_then(|n| sheet_index.get(n.as_ref()).copied());
                in_table_shapes = false;
                group_stack.clear();
                used_group_ids.clear();
                sheet_group_count = 0;
                group_id_seq = 0;
                active = None;
            }
            XmlEvent::End("table:table") => {
                cur_sheet = None;
                in_table_shapes = false;
                group_stack.clear();
                used_group_ids.clear();
                sheet_group_count = 0;
                group_id_seq = 0;
                active = None;
            }
            XmlEvent::Start {
                name:
                    "table:table-row"
                    | "table:table-rows"
                    | "table:table-column"
                    | "table:table-columns"
                    | "table:table-header-rows"
                    | "table:table-header-columns"
                    | "table:table-row-group"
                    | "table:table-column-group"
                    | "table:named-expressions"
                    | "table:database-ranges"
                    | "table:content-validations",
                ..
            } if !in_table_shapes => {
                reader.skip_subtree()?;
            }
            XmlEvent::Start {
                name: "table:shapes",
                ..
            } if cur_sheet.is_some() => {
                in_table_shapes = true;
            }
            XmlEvent::End("table:shapes") => {
                in_table_shapes = false;
                group_stack.clear();
                active = None;
            }
            XmlEvent::Start {
                name: "draw:g",
                attrs,
            } if in_table_shapes && active.is_none() => {
                if group_stack.len() >= MAX_OBJECT_GROUP_DEPTH {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "ODS 개체 그룹 중첩 깊이가 허용 상한({MAX_OBJECT_GROUP_DEPTH})을 초과했습니다."
                    )));
                }
                sheet_group_count += 1;
                if sheet_group_count > MAX_OBJECT_GROUPS_PER_SHEET {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "ODS 개체 그룹 수가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다."
                    )));
                }
                let raw_name = attrs
                    .get("draw:name")
                    .map(|s| s.trim().to_string())
                    .filter(|s| {
                        !s.is_empty()
                            && s.len() <= MAX_SHAPE_NAME_BYTES
                            && !s.starts_with("shape-")
                            && !s.starts_with("pic-")
                            && !s.starts_with("chart-")
                            && s != "__proto__"
                    });
                let gid = alloc_ods_group_id(raw_name, &mut group_id_seq, &mut used_group_ids);
                group_stack.push((gid, Vec::new()));
            }
            XmlEvent::End("draw:g") if in_table_shapes && active.is_none() => {
                if let (Some(sh_idx), Some((gid, members))) = (cur_sheet, group_stack.pop()) {
                    if !members.is_empty() {
                        if members.len() > MAX_OBJECT_GROUP_MEMBERS {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "ODS 개체 그룹 구성원 수가 허용 상한({MAX_OBJECT_GROUP_MEMBERS})을 초과했습니다."
                            )));
                        }
                        if let Some((_, parent_members)) = group_stack.last_mut() {
                            parent_members.push(gid.clone());
                        }
                        stylings[sh_idx]
                            .1
                            .object_arrange
                            .groups
                            .push(SheetObjectGroup { id: gid, members });
                    }
                }
            }
            XmlEvent::Start { name, attrs }
                if in_table_shapes
                    && active.is_none()
                    && matches!(
                        name,
                        "draw:custom-shape" | "draw:frame" | "draw:rect" | "draw:ellipse"
                    ) =>
            {
                let static_tag = match name {
                    "draw:custom-shape" => "draw:custom-shape",
                    "draw:frame" => "draw:frame",
                    "draw:rect" => "draw:rect",
                    _ => "draw:ellipse",
                };
                active = Some(ActiveOdsShape::from_attrs(static_tag, &attrs));
            }
            XmlEvent::Start {
                name: "draw:text-box",
                ..
            } => {
                if let Some(a) = active.as_mut() {
                    a.has_text_box = true;
                }
            }
            XmlEvent::Start {
                name: "draw:enhanced-geometry",
                attrs,
            } => {
                if let Some(a) = active.as_mut() {
                    a.geom_type = attrs.get("draw:type").map(|s| s.into_owned());
                }
            }
            XmlEvent::Start { name: "text:p", .. } => {
                if let Some(a) = active.as_mut() {
                    if a.para_count > 0 {
                        if a.text.len() + 1 > MAX_SHAPE_TEXT_BYTES {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "ODS 도형 텍스트 길이가 허용 상한({MAX_SHAPE_TEXT_BYTES}바이트)을 초과했습니다."
                            )));
                        }
                        a.text.push('\n');
                    }
                    a.para_count += 1;
                    a.in_p = true;
                }
            }
            XmlEvent::Start {
                name: "svg:desc", ..
            } => {
                if let Some(a) = active.as_mut() {
                    a.in_desc = true;
                    a.alt.clear();
                }
            }
            XmlEvent::End("svg:desc") => {
                if let Some(a) = active.as_mut() {
                    a.in_desc = false;
                }
            }
            XmlEvent::Text(t) => {
                if let Some(a) = active.as_mut() {
                    if a.in_p {
                        if a.text.len().saturating_add(t.len()) > MAX_SHAPE_TEXT_BYTES {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "ODS 도형 텍스트 길이가 허용 상한({MAX_SHAPE_TEXT_BYTES}바이트)을 초과했습니다."
                            )));
                        }
                        a.text.push_str(&t);
                    } else if a.in_desc {
                        let clean: String = t.chars().filter(|c| !c.is_control()).collect();
                        let remain =
                            crate::rich_image::MAX_ALT_TEXT_BYTES.saturating_sub(a.alt.len());
                        if remain > 0 && !clean.is_empty() {
                            a.alt.push_str(&truncate_utf8(&clean, remain));
                        }
                    }
                }
            }
            XmlEvent::End("text:p") => {
                if let Some(a) = active.as_mut() {
                    a.in_p = false;
                }
            }
            XmlEvent::End(name) if active.as_ref().is_some_and(|a| a.tag == name) => {
                let Some(a) = active.take() else { continue };
                let Some(sh_idx) = cur_sheet else { continue };
                if a.tag == "draw:frame" && !a.has_text_box {
                    continue;
                }
                let st = &mut stylings[sh_idx].1;
                if st.shapes.len() >= MAX_SHEET_SHAPES_PER_SHEET {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "시트 도형 수가 허용 상한({MAX_SHEET_SHAPES_PER_SHEET})을 초과했습니다."
                    )));
                }
                wb_shapes += 1;
                if wb_shapes > MAX_WORKBOOK_SHAPES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "통합 문서 전체 도형 수가 허용 상한({MAX_WORKBOOK_SHAPES})을 초과했습니다."
                    )));
                }
                let kind = kind_from_odf(a.tag, a.geom_type.as_deref());
                let gs = a
                    .style_name
                    .as_deref()
                    .and_then(|n| gstyles.get(n))
                    .cloned()
                    .unwrap_or_default();
                let gradient = gs
                    .fill_gradient
                    .as_deref()
                    .and_then(|gn| gradients.get(gn).copied());
                let default_fill = if kind.is_text_box() {
                    Some(0xFFFFFF)
                } else {
                    Some(0xD9E1F2)
                };
                let fill_rgb = if gs.fill_none {
                    None
                } else if let Some(g) = gradient {
                    Some(g.from_rgb)
                } else {
                    gs.fill_rgb.or(default_fill)
                };
                let stroke_rgb = if gs.stroke_none {
                    None
                } else {
                    gs.stroke_rgb.or(Some(0x4472C4))
                };
                let stroke_width_centipt = if stroke_rgb.is_none() {
                    0
                } else {
                    gs.stroke_width_centipt.unwrap_or(125)
                };
                let seq = st.shapes.len() + 1;
                let id = format!("shape-{seq}");
                let shape_name = a
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| truncate_utf8(s, MAX_SHAPE_NAME_BYTES))
                    .unwrap_or_else(|| {
                        if kind.is_text_box() {
                            format!("텍스트 상자 {seq}")
                        } else {
                            format!("도형 {seq}")
                        }
                    });
                let grid = SheetGrid::of(st);
                let mut anchor = ChartAnchor {
                    left_px: a.x_px,
                    top_px: a.y_px,
                    width_px: a.w_px,
                    height_px: a.h_px,
                    ..ChartAnchor::default()
                };
                sync_image_grid_from_px(&mut anchor, &grid);
                let group_id = group_stack.last().map(|(gid, _)| gid.clone());
                if let Some((_, members)) = group_stack.last_mut() {
                    members.push(id.clone());
                }
                if a.hidden && st.object_arrange.hidden_ids.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                    st.object_arrange.hidden_ids.push(id.clone());
                }
                if !a.tf.is_identity()
                    && st.object_arrange.transforms.len() < MAX_OBJECT_ARRANGE_ENTRIES
                {
                    st.object_arrange.transforms.insert(id.clone(), a.tf);
                }
                if st.object_arrange.order.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                    st.object_arrange.order.push(id.clone());
                }
                st.shapes.push(SheetFloatingShape {
                    id,
                    name: shape_name,
                    alt: a.alt.trim().to_string(),
                    kind,
                    text: a.text,
                    fill_rgb,
                    gradient,
                    stroke_rgb,
                    stroke_width_centipt,
                    text_rgb: gs.text_rgb.unwrap_or(0x1F2937),
                    font_size_pt: gs.font_size_pt.unwrap_or(11),
                    bold: gs.bold,
                    italic: gs.italic,
                    rot_deg: a.tf.rot_deg,
                    flip_h: a.tf.flip_h,
                    flip_v: a.tf.flip_v,
                    hidden: a.hidden,
                    group_id,
                    math_omml: None,
                    anchor,
                });
            }
            _ => {}
        }
    }
    for (_, st) in stylings.iter() {
        if !st.object_arrange.is_empty() {
            st.object_arrange.validate()?;
        }
    }
    Ok(())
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
