//! OASIS ODF 1.3 spreadsheet floating shapes (`<table:shapes>`, `<draw:custom-shape>`,
//! `<draw:frame><draw:text-box>`, `<draw:g>`, `<draw:gradient>`) writer and module entry (`PD-468`).

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::sheet_styling::sheet_object_arrange::{
    validate_workbook_object_arrange, SheetObjectGroup, SheetObjectTransform,
    MAX_OBJECT_GROUP_DEPTH,
};
use crate::sheet_styling::sheet_shapes::{
    format_rgb_hex, validate_workbook_sheet_shapes, SheetShapeKind,
};
use crate::{EasyOfficeError, SheetStyling, XmlSanitizer};

#[path = "ods_shapes/reader.rs"]
mod reader;
pub(crate) use reader::read_shapes;

pub const DRAW_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
pub const SVG_NS: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
pub(super) const PX_PER_PT: f64 = 96.0 / 72.0;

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
        validate_workbook_object_arrange(stylings)?;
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
        let mut parent_of: HashMap<&str, &str> = HashMap::new();
        for g in &styling.object_arrange.groups {
            for m in &g.members {
                parent_of.insert(m.as_str(), g.id.as_str());
            }
        }
        let mut emitted_groups: HashSet<&str> = HashSet::new();
        let mut emit_by_id = |out: &mut String, id: &str| {
            let mut cur = id;
            for _ in 0..=MAX_OBJECT_GROUP_DEPTH {
                let Some(&p) = parent_of.get(cur) else {
                    break;
                };
                cur = p;
            }
            if let Some(&g) = group_by_id.get(cur) {
                if emitted_groups.insert(g.id.as_str()) {
                    self.emit_group(
                        out,
                        sheet_idx,
                        styling,
                        g,
                        &idx_by_id,
                        &group_by_id,
                        &mut emitted,
                        1,
                    );
                }
                return;
            }
            if let Some(&idx) = idx_by_id.get(id) {
                if emitted.insert(idx) {
                    self.emit_shape(out, sheet_idx, idx, styling);
                }
            }
        };
        for id in &styling.object_arrange.order {
            emit_by_id(&mut out, id.as_str());
        }
        for g in &styling.object_arrange.groups {
            emit_by_id(&mut out, g.id.as_str());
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
        let desc_xml = if sh.alt.is_empty() {
            String::new()
        } else {
            format!("<svg:desc>{}</svg:desc>", XmlSanitizer::escape(&sh.alt))
        };
        if sh.kind == SheetShapeKind::TextBox {
            let _ = write!(
                out,
                "<draw:frame draw:style-name=\"{sname}\" draw:name=\"{}\" \
                 svg:x=\"{x_pt:.2}pt\" svg:y=\"{y_pt:.2}pt\" svg:width=\"{w_pt:.2}pt\" svg:height=\"{h_pt:.2}pt\"{tf_attr}{disp_attr}>\
                 <draw:text-box>{paras}</draw:text-box>{desc_xml}</draw:frame>",
                XmlSanitizer::escape(name),
            );
        } else {
            let _ = write!(
                out,
                "<draw:custom-shape draw:style-name=\"{sname}\" draw:name=\"{}\" \
                 svg:x=\"{x_pt:.2}pt\" svg:y=\"{y_pt:.2}pt\" svg:width=\"{w_pt:.2}pt\" svg:height=\"{h_pt:.2}pt\"{tf_attr}{disp_attr}>\
                 {paras}<draw:enhanced-geometry draw:type=\"{}\"/>{desc_xml}</draw:custom-shape>",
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
