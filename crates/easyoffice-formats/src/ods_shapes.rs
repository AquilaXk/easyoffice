//! OASIS ODF 1.3 spreadsheet floating shapes (`<table:shapes>`, `<draw:custom-shape>`,
//! `<draw:frame><draw:text-box>`, `<draw:g>`, `<draw:gradient>`) reader and writer (`PD-468`).

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::sheet_styling::sheet_chart::ChartAnchor;
use crate::sheet_styling::sheet_media_notes::sync_image_grid_from_px;
use crate::sheet_styling::sheet_object_arrange::{
    SheetObjectGroup, SheetObjectTransform, SheetShapeGradient, MAX_OBJECT_GROUPS_PER_SHEET,
    MAX_OBJECT_GROUP_DEPTH, MAX_OBJECT_GROUP_MEMBERS,
};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::sheet_styling::sheet_shapes::{
    format_rgb_hex, parse_rgb_hex, validate_workbook_sheet_shapes, SheetFloatingShape,
    SheetShapeKind, DEFAULT_SHAPE_HEIGHT_PX, DEFAULT_SHAPE_WIDTH_PX, MAX_SHAPE_DIM_PX,
    MAX_SHAPE_FONT_PT, MAX_SHAPE_NAME_BYTES, MAX_SHAPE_STROKE_CENTIPT, MAX_SHAPE_TEXT_BYTES,
    MAX_SHEET_SHAPES_PER_SHEET, MAX_WORKBOOK_SHAPES, MIN_SHAPE_FONT_PT,
};
use crate::xml_stream::{Attrs, XmlEvent, XmlReader};
use crate::{EasyOfficeError, SheetStyling, XmlSanitizer};

pub const DRAW_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
pub const SVG_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const MAX_ODS_SHAPE_XML_EVENTS: usize = 65_536;
const PX_PER_PT: f64 = 96.0 / 72.0;

/// Pre-collected automatic graphic styles and `<draw:gradient>` definitions for ODS export.
#[derive(Default)]
pub(crate) struct OdsShapeStyles {
    style_names: HashMap<(usize, usize), String>,
    auto_styles_xml: String,
    gradients_xml: String,
}

impl OdsShapeStyles {
    pub(crate) fn build(stylings: &[SheetStyling]) -> Result<Self, EasyOfficeError> {
        validate_workbook_sheet_shapes(stylings)?;
        let mut out = Self::default();
        let mut style_seq = 0usize;
        let mut grad_seq = 0usize;
        for (sheet_idx, st) in stylings.iter().enumerate() {
            for (shape_idx, sh) in st.shapes.iter().enumerate() {
                style_seq += 1;
                let sname = format!("eoGr{style_seq}");
                out.style_names
                    .insert((sheet_idx, shape_idx), sname.clone());
                let fill_attrs = if let Some(g) = sh.gradient {
                    grad_seq += 1;
                    let gname = format!("eoGrad{grad_seq}");
                    let angle_tenths = u32::from(g.angle_deg % 360) * 10;
                    let _ = write!(
                        out.gradients_xml,
                        "<draw:gradient draw:name=\"{gname}\" draw:style=\"linear\" \
                         draw:start-color=\"{}\" draw:end-color=\"{}\" draw:angle=\"{angle_tenths}\"/>",
                        format_rgb_hex(g.from_rgb),
                        format_rgb_hex(g.to_rgb),
                    );
                    format!(" draw:fill=\"gradient\" draw:fill-gradient-name=\"{gname}\"")
                } else if let Some(rgb) = sh.fill_rgb {
                    format!(
                        " draw:fill=\"solid\" draw:fill-color=\"{}\"",
                        format_rgb_hex(rgb)
                    )
                } else {
                    " draw:fill=\"none\"".to_string()
                };
                let stroke_attrs = match sh.stroke_rgb {
                    Some(rgb) if sh.stroke_width_centipt > 0 => {
                        let pt = f64::from(sh.stroke_width_centipt) / 100.0;
                        format!(
                            " draw:stroke=\"solid\" svg:stroke-color=\"{}\" svg:stroke-width=\"{pt:.2}pt\"",
                            format_rgb_hex(rgb)
                        )
                    }
                    _ => " draw:stroke=\"none\"".to_string(),
                };
                let weight = if sh.bold {
                    " fo:font-weight=\"bold\""
                } else {
                    ""
                };
                let style = if sh.italic {
                    " fo:font-style=\"italic\""
                } else {
                    ""
                };
                let _ = write!(
                    out.auto_styles_xml,
                    "<style:style style:name=\"{sname}\" style:family=\"graphic\">\
                     <style:graphic-properties{fill_attrs}{stroke_attrs}/>\
                     <style:text-properties fo:color=\"{}\" fo:font-size=\"{}pt\"{weight}{style}/>\
                     </style:style>",
                    format_rgb_hex(sh.text_rgb),
                    sh.font_size_pt,
                );
            }
        }
        Ok(out)
    }

    pub(crate) fn automatic_styles_xml(&self) -> &str {
        &self.auto_styles_xml
    }

    pub(crate) fn gradients_xml(&self) -> &str {
        &self.gradients_xml
    }

    pub(crate) fn table_shapes_xml(&self, sheet_idx: usize, styling: &SheetStyling) -> String {
        if styling.shapes.is_empty() {
            return String::new();
        }
        let mut out = String::from("<table:shapes>");
        let idx_by_id: HashMap<&str, usize> = styling
            .shapes
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.as_str(), i))
            .collect();
        let mut emitted: HashSet<usize> = HashSet::new();
        let group_by_id: HashMap<&str, &SheetObjectGroup> = styling
            .object_arrange
            .groups
            .iter()
            .map(|g| (g.id.as_str(), g))
            .collect();
        let mut child_groups: HashSet<&str> = HashSet::new();
        for g in &styling.object_arrange.groups {
            for m in &g.members {
                if group_by_id.contains_key(m.as_str()) {
                    child_groups.insert(m.as_str());
                }
            }
        }
        for g in &styling.object_arrange.groups {
            if !child_groups.contains(g.id.as_str()) {
                self.emit_group(
                    &mut out,
                    sheet_idx,
                    styling,
                    g,
                    &idx_by_id,
                    &group_by_id,
                    &mut emitted,
                    1,
                );
            }
        }
        // Emit any shapes grouped only via `shape.group_id` (without explicit `groups` entry).
        let mut by_legacy_gid: Vec<(&str, Vec<usize>)> = Vec::new();
        let mut legacy_pos: HashMap<&str, usize> = HashMap::new();
        for (i, sh) in styling.shapes.iter().enumerate() {
            if emitted.contains(&i) {
                continue;
            }
            if let Some(gid) = sh.group_id.as_deref().filter(|s| !s.trim().is_empty()) {
                if let Some(&pos) = legacy_pos.get(gid) {
                    by_legacy_gid[pos].1.push(i);
                } else {
                    legacy_pos.insert(gid, by_legacy_gid.len());
                    by_legacy_gid.push((gid, vec![i]));
                }
            }
        }
        for (gid, members) in by_legacy_gid {
            if members.len() >= 2 {
                let _ = write!(out, "<draw:g draw:name=\"{}\">", XmlSanitizer::escape(gid));
                for idx in members {
                    if emitted.insert(idx) {
                        self.emit_shape(&mut out, sheet_idx, idx, styling);
                    }
                }
                out.push_str("</draw:g>");
            }
        }
        for id in &styling.object_arrange.order {
            if let Some(&idx) = idx_by_id.get(id.as_str()) {
                if emitted.insert(idx) {
                    self.emit_shape(&mut out, sheet_idx, idx, styling);
                }
            }
        }
        for idx in 0..styling.shapes.len() {
            if emitted.insert(idx) {
                self.emit_shape(&mut out, sheet_idx, idx, styling);
            }
        }
        out.push_str("</table:shapes>");
        out
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "recursive ODF group emitter threads index maps and emitted set explicitly"
    )]
    fn emit_group(
        &self,
        out: &mut String,
        sheet_idx: usize,
        styling: &SheetStyling,
        group: &SheetObjectGroup,
        idx_by_id: &HashMap<&str, usize>,
        group_by_id: &HashMap<&str, &SheetObjectGroup>,
        emitted: &mut HashSet<usize>,
        depth: usize,
    ) {
        if depth > MAX_OBJECT_GROUP_DEPTH {
            return;
        }
        let mut inner = String::new();
        for m in &group.members {
            if let Some(&sub) = group_by_id.get(m.as_str()) {
                self.emit_group(
                    &mut inner,
                    sheet_idx,
                    styling,
                    sub,
                    idx_by_id,
                    group_by_id,
                    emitted,
                    depth + 1,
                );
            } else if let Some(&idx) = idx_by_id.get(m.as_str()) {
                if emitted.insert(idx) {
                    self.emit_shape(&mut inner, sheet_idx, idx, styling);
                }
            }
        }
        if !inner.is_empty() {
            let _ = write!(
                out,
                "<draw:g draw:name=\"{}\">{inner}</draw:g>",
                XmlSanitizer::escape(&group.id)
            );
        }
    }

    fn emit_shape(&self, out: &mut String, sheet_idx: usize, idx: usize, styling: &SheetStyling) {
        let sh = &styling.shapes[idx];
        let sname = self
            .style_names
            .get(&(sheet_idx, idx))
            .map(String::as_str)
            .unwrap_or("eoGr1");
        let x_pt = f64::from(sh.anchor.left_px) / PX_PER_PT;
        let y_pt = f64::from(sh.anchor.top_px) / PX_PER_PT;
        let w_pt = f64::from(sh.anchor.width_px) / PX_PER_PT;
        let h_pt = f64::from(sh.anchor.height_px) / PX_PER_PT;
        let tf = styling
            .object_arrange
            .transforms
            .get(&sh.id)
            .copied()
            .unwrap_or(SheetObjectTransform {
                rot_deg: sh.rot_deg,
                flip_h: sh.flip_h,
                flip_v: sh.flip_v,
            });
        let tf_attr = format_odf_transform(tf);
        let disp_attr = if sh.hidden || styling.object_arrange.is_hidden(&sh.id) {
            " draw:display=\"none\""
        } else {
            ""
        };
        let name = if sh.name.trim().is_empty() {
            sh.id.as_str()
        } else {
            sh.name.as_str()
        };
        let mut paras = String::new();
        for line in sh.text.split('\n') {
            let _ = write!(paras, "<text:p>{}</text:p>", XmlSanitizer::escape(line));
        }
        if sh.kind == SheetShapeKind::TextBox {
            let _ = write!(
                out,
                "<draw:frame draw:style-name=\"{sname}\" draw:name=\"{}\" \
                 svg:x=\"{x_pt:.2}pt\" svg:y=\"{y_pt:.2}pt\" svg:width=\"{w_pt:.2}pt\" svg:height=\"{h_pt:.2}pt\"{tf_attr}{disp_attr}>\
                 <draw:text-box>{paras}</draw:text-box></draw:frame>",
                XmlSanitizer::escape(name),
            );
        } else {
            let _ = write!(
                out,
                "<draw:custom-shape draw:style-name=\"{sname}\" draw:name=\"{}\" \
                 svg:x=\"{x_pt:.2}pt\" svg:y=\"{y_pt:.2}pt\" svg:width=\"{w_pt:.2}pt\" svg:height=\"{h_pt:.2}pt\"{tf_attr}{disp_attr}>\
                 {paras}<draw:enhanced-geometry draw:type=\"{}\"/></draw:custom-shape>",
                XmlSanitizer::escape(name),
                odf_shape_type(sh.kind),
            );
        }
    }
}

fn odf_shape_type(kind: SheetShapeKind) -> &'static str {
    match kind {
        SheetShapeKind::Rect | SheetShapeKind::TextBox => "rectangle",
        SheetShapeKind::RoundRect => "round-rectangle",
        SheetShapeKind::Ellipse => "ellipse",
        SheetShapeKind::Triangle => "isosceles-triangle",
        SheetShapeKind::Diamond => "diamond",
        SheetShapeKind::RightArrow => "right-arrow",
        SheetShapeKind::Callout => "round-rectangular-callout",
    }
}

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

fn format_odf_transform(tf: SheetObjectTransform) -> String {
    if tf.is_identity() {
        return String::new();
    }
    let mut parts = Vec::new();
    if !tf.rot_deg.is_multiple_of(360) {
        let rad = -(f64::from(tf.rot_deg % 360)).to_radians();
        parts.push(format!("rotate({rad:.6})"));
    }
    if tf.flip_h || tf.flip_v {
        let sx = if tf.flip_h { -1 } else { 1 };
        let sy = if tf.flip_v { -1 } else { 1 };
        parts.push(format!("scale({sx} {sy})"));
    }
    format!(" draw:transform=\"{}\"", parts.join(" "))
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
    let mut reader = XmlReader::with_budget(xml, MAX_ODS_SHAPE_XML_EVENTS);
    while let Some(ev) = reader.next_event()? {
        if let XmlEvent::Start {
            name: "draw:gradient",
            attrs,
        } = ev
        {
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
    let mut reader = XmlReader::with_budget(xml, MAX_ODS_SHAPE_XML_EVENTS);
    let mut cur_name: Option<String> = None;
    let mut cur = GraphicStyle::default();
    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start {
                name: "style:style",
                attrs,
            } => {
                if attrs.get("style:family").as_deref() == Some("graphic") {
                    cur_name = attrs.get("style:name").map(|s| s.into_owned());
                    cur = GraphicStyle::default();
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
    para_count: u32,
    text: String,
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
            para_count: 0,
            text: String::new(),
        }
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
    let mut reader = XmlReader::with_budget(content_xml, MAX_ODS_SHAPE_XML_EVENTS);
    let mut cur_sheet: Option<usize> = None;
    let mut in_table_shapes = false;
    let mut group_stack: Vec<(String, Vec<String>)> = Vec::new();
    let mut active: Option<ActiveOdsShape> = None;
    let mut wb_shapes = 0usize;

    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start {
                name: "table:table",
                attrs,
            } => {
                cur_sheet = attrs
                    .get("table:name")
                    .and_then(|n| sheet_index.get(n.as_ref()).copied());
                in_table_shapes = false;
                group_stack.clear();
                active = None;
            }
            XmlEvent::End("table:table") => {
                cur_sheet = None;
                in_table_shapes = false;
                group_stack.clear();
                active = None;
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
                let idx = cur_sheet.unwrap_or(0);
                let gcount = stylings[idx].1.object_arrange.groups.len() + group_stack.len() + 1;
                if gcount > MAX_OBJECT_GROUPS_PER_SHEET {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "ODS 개체 그룹 수가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다."
                    )));
                }
                let gid = attrs
                    .get("draw:name")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s.len() <= MAX_SHAPE_NAME_BYTES)
                    .unwrap_or_else(|| format!("grp-{gcount}"));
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
            XmlEvent::Text(t) => {
                if let Some(a) = active.as_mut().filter(|a| a.in_p) {
                    if a.text.len().saturating_add(t.len()) > MAX_SHAPE_TEXT_BYTES {
                        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                            "ODS 도형 텍스트 길이가 허용 상한({MAX_SHAPE_TEXT_BYTES}바이트)을 초과했습니다."
                        )));
                    }
                    a.text.push_str(&t);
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
                if a.hidden {
                    st.object_arrange.hidden_ids.push(id.clone());
                }
                if !a.tf.is_identity() {
                    st.object_arrange.transforms.insert(id.clone(), a.tf);
                }
                st.object_arrange.order.push(id.clone());
                st.shapes.push(SheetFloatingShape {
                    id,
                    name: shape_name,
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
                    anchor,
                });
            }
            _ => {}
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
