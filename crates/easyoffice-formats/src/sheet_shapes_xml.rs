//! OOXML DrawingML `<xdr:sp>` serialization and incremental XML parsing for worksheet floating
//! shapes and text boxes (`ECMA-376 Part 1 §20.5.2.29`).

use std::fmt::Write;

use super::{
    parse_rgb_hex, SheetFloatingShape, SheetShapeKind, MAX_SHAPE_FONT_PT, MAX_SHAPE_NAME_BYTES,
    MAX_SHAPE_STROKE_CENTIPT, MAX_SHAPE_TEXT_BYTES, MIN_SHAPE_FONT_PT,
};
use crate::rich_image::MAX_ALT_TEXT_BYTES;
use crate::sheet_styling::sheet_anchor_edit::AnchorEdit;
use crate::sheet_styling::sheet_chart::{ChartAnchor, EMU_PER_PX};
use crate::sheet_styling::sheet_equation_omml::{emit_shape_math_paragraph, OmmlCapture};
use crate::sheet_styling::sheet_media_notes::effective_image_two_cell;
use crate::sheet_styling::sheet_object_arrange::{SheetObjectTransform, SheetShapeGradient};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::xml_stream::Attrs;
use crate::{EasyOfficeError, XmlSanitizer};

pub(crate) type ShapeTwoCellBox = (u32, u32, u32, u32, u32, u32, u32, u32);
pub(crate) type ShapeEmuRect = (u64, u64, u64, u64);

/// Emits `<xdr:sp>...</xdr:sp>` with explicit EMU box and optional transform/hidden overrides.
pub(crate) fn emit_shape_sp(
    drawing_xml: &mut String,
    shape: &SheetFloatingShape,
    shape_id: usize,
    (x_emu, y_emu, w_emu, h_emu): (u64, u64, u64, u64),
    hidden_override: bool,
    tf_override: Option<SheetObjectTransform>,
) {
    let disp_name = if shape.name.trim().is_empty() {
        shape.id.as_str()
    } else {
        shape.name.as_str()
    };
    let hidden_attr = if shape.hidden || hidden_override {
        " hidden=\"1\""
    } else {
        ""
    };
    let descr_attr = if shape.alt.is_empty() {
        String::new()
    } else {
        format!(" descr=\"{}\"", XmlSanitizer::escape(&shape.alt))
    };
    let tx_box_attr = if shape.kind.is_text_box() {
        " txBox=\"1\""
    } else {
        ""
    };
    let tf = tf_override.unwrap_or(SheetObjectTransform {
        rot_deg: shape.rot_deg,
        flip_h: shape.flip_h,
        flip_v: shape.flip_v,
    });
    let mut xfrm_attrs = String::new();
    if !tf.rot_deg.is_multiple_of(360) {
        let _ = write!(
            xfrm_attrs,
            " rot=\"{}\"",
            u64::from(tf.rot_deg % 360) * 60_000
        );
    }
    if tf.flip_h {
        xfrm_attrs.push_str(" flipH=\"1\"");
    }
    if tf.flip_v {
        xfrm_attrs.push_str(" flipV=\"1\"");
    }
    let _ = write!(
        drawing_xml,
        "<xdr:sp macro=\"\" textlink=\"\">\
         <xdr:nvSpPr><xdr:cNvPr id=\"{shape_id}\" name=\"{}\"{descr_attr}{hidden_attr}/>\
         <xdr:cNvSpPr{tx_box_attr}/></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm{xfrm_attrs}><a:off x=\"{x_emu}\" y=\"{y_emu}\"/><a:ext cx=\"{w_emu}\" cy=\"{h_emu}\"/></a:xfrm>\
         <a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>",
        XmlSanitizer::escape(disp_name),
        shape.kind.ooxml_prst(),
    );
    if let Some(grad) = shape.gradient {
        let ang_60000 = u64::from(grad.angle_deg % 360) * 60_000;
        let _ = write!(
            drawing_xml,
            "<a:gradFill><a:gsLst>\
             <a:gs pos=\"0\"><a:srgbClr val=\"{:06X}\"/></a:gs>\
             <a:gs pos=\"100000\"><a:srgbClr val=\"{:06X}\"/></a:gs>\
             </a:gsLst><a:lin ang=\"{ang_60000}\" scaled=\"1\"/></a:gradFill>",
            grad.from_rgb & 0xFF_FFFF,
            grad.to_rgb & 0xFF_FFFF,
        );
    } else {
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
    let emitted_math = shape.math_omml.as_deref().is_some_and(|omml| {
        emit_shape_math_paragraph(
            drawing_xml,
            omml,
            &shape.text,
            sz_hundredths,
            b_attr,
            i_attr,
            &text_hex,
        )
    });
    if !emitted_math {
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
    }
    drawing_xml.push_str("</xdr:txBody></xdr:sp>");
}

/// Computes `(cells, emu_rect)` for a shape.
pub(crate) fn shape_emu_box(
    anchor: &ChartAnchor,
    grid: &SheetGrid<'_>,
) -> (ShapeTwoCellBox, ShapeEmuRect) {
    let cells = effective_image_two_cell(anchor, grid);
    let (fc, fr, fce, fre, tc, tr, tce, tre) = cells;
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
    let (w_emu, h_emu) = if anchor.edit_as == AnchorEdit::TwoCell {
        (
            x1_emu.saturating_sub(x_emu).max(EMU_PER_PX),
            y1_emu.saturating_sub(y_emu).max(EMU_PER_PX),
        )
    } else {
        (
            u64::from(anchor.width_px).saturating_mul(EMU_PER_PX),
            u64::from(anchor.height_px).saturating_mul(EMU_PER_PX),
        )
    };
    (cells, (x_emu, y_emu, w_emu, h_emu))
}

/// Emits `<xdr:twoCellAnchor>...<xdr:sp>...</xdr:sp><xdr:clientData/></xdr:twoCellAnchor>`.
pub(crate) fn emit_shape_anchor(
    drawing_xml: &mut String,
    shape: &SheetFloatingShape,
    shape_id: usize,
    grid: &SheetGrid<'_>,
    hidden_override: bool,
    tf_override: Option<SheetObjectTransform>,
) {
    let ((fc, fr, fce, fre, tc, tr, tce, tre), emu_box) = shape_emu_box(&shape.anchor, grid);
    let edit_attr = match shape.anchor.edit_as {
        AnchorEdit::TwoCell => String::new(),
        other => format!(" editAs=\"{}\"", other.as_str()),
    };
    let _ = write!(
        drawing_xml,
        "<xdr:twoCellAnchor{edit_attr}>\
         <xdr:from><xdr:col>{fc}</xdr:col><xdr:colOff>{fce}</xdr:colOff>\
         <xdr:row>{fr}</xdr:row><xdr:rowOff>{fre}</xdr:rowOff></xdr:from>\
         <xdr:to><xdr:col>{tc}</xdr:col><xdr:colOff>{tce}</xdr:colOff>\
         <xdr:row>{tr}</xdr:row><xdr:rowOff>{tre}</xdr:rowOff></xdr:to>",
    );
    emit_shape_sp(
        drawing_xml,
        shape,
        shape_id,
        emu_box,
        hidden_override,
        tf_override,
    );
    drawing_xml.push_str("<xdr:clientData/></xdr:twoCellAnchor>");
}

/// Incremental XML parser accumulator for `<xdr:sp>` inside a worksheet drawing anchor.
#[derive(Default)]
pub(crate) struct RawShapeState {
    pub(crate) has_sp: bool,
    pub(crate) is_text_box: bool,
    pub(crate) prst: Option<String>,
    pub(crate) fill_rgb: Option<u32>,
    pub(crate) fill_none: bool,
    pub(crate) grad_from_rgb: Option<u32>,
    pub(crate) grad_to_rgb: Option<u32>,
    pub(crate) grad_angle_deg: u16,
    pub(crate) stroke_rgb: Option<u32>,
    pub(crate) stroke_none: bool,
    pub(crate) stroke_width_centipt: Option<u16>,
    pub(crate) text_rgb: Option<u32>,
    pub(crate) font_size_pt: Option<u16>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) rot_deg: u16,
    pub(crate) flip_h: bool,
    pub(crate) flip_v: bool,
    pub(crate) hidden: bool,
    pub(crate) descr: Option<String>,
    pub(crate) text: String,
    pub(crate) text_overflow: bool,
    in_sp: bool,
    in_sp_pr: bool,
    in_grad_fill: bool,
    in_ln: bool,
    in_effect_lst: bool,
    in_tx_body: bool,
    in_r_pr: bool,
    in_t: bool,
    para_count: u32,
    styled_run_seen: bool,
    omml: OmmlCapture,
}

impl RawShapeState {
    pub(crate) fn on_start_full(&mut self, full_name: &str, attrs: &Attrs<'_>) {
        let tag = full_name.rsplit(':').next().unwrap_or(full_name);
        if self.in_tx_body && (self.omml.is_active() || tag == "oMath" || tag == "oMathPara") {
            self.omml.on_start(full_name, attrs);
            return;
        }
        self.on_start(tag, attrs);
    }

    pub(crate) fn on_start(&mut self, tag: &str, attrs: &Attrs<'_>) {
        match tag {
            "sp" => {
                self.has_sp = true;
                self.in_sp = true;
            }
            "cNvPr" if self.in_sp => {
                if attrs
                    .get("hidden")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                {
                    self.hidden = true;
                }
                if self.descr.is_none() {
                    if let Some(d) = attrs.get("descr").filter(|s| !s.is_empty()) {
                        self.descr = Some(d.into_owned());
                    }
                }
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
            "xfrm" if self.in_sp_pr => {
                let rot_60000 = attrs
                    .get("rot")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                let fh = attrs
                    .get("flipH")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                let fv = attrs
                    .get("flipV")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                let tf = SheetObjectTransform::from_ooxml_rot(rot_60000, fh, fv);
                self.rot_deg = tf.rot_deg;
                self.flip_h = tf.flip_h;
                self.flip_v = tf.flip_v;
            }
            "prstGeom" if self.in_sp_pr => {
                if let Some(p) = attrs.get("prst").filter(|s| !s.is_empty()) {
                    self.prst = Some(p.into_owned());
                }
            }
            "gradFill" if self.in_sp_pr && !self.in_ln && !self.in_effect_lst => {
                self.in_grad_fill = true;
                self.fill_none = false;
            }
            "lin" if self.in_grad_fill => {
                if let Some(ang) = attrs.get("ang").and_then(|v| v.trim().parse::<i64>().ok()) {
                    self.grad_angle_deg = (((ang.div_euclid(60_000)) % 360 + 360) % 360) as u16;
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
                    self.grad_from_rgb = None;
                    self.grad_to_rgb = None;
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
                    } else if self.in_grad_fill {
                        if self.grad_from_rgb.is_none() {
                            self.grad_from_rgb = Some(rgb);
                        } else {
                            self.grad_to_rgb = Some(rgb);
                        }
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
        if self.omml.is_active() {
            self.omml.on_text(text);
            return;
        }
        if !self.in_t || self.text_overflow {
            return;
        }
        if self.text.len().saturating_add(text.len()) > MAX_SHAPE_TEXT_BYTES {
            self.text_overflow = true;
            return;
        }
        self.text.push_str(text);
    }

    pub(crate) fn on_end_full(&mut self, full_name: &str) {
        if self.omml.is_active() {
            self.omml.on_end(full_name);
            return;
        }
        self.on_end(full_name.rsplit(':').next().unwrap_or(full_name));
    }

    pub(crate) fn on_end(&mut self, tag: &str) {
        match tag {
            "sp" => {
                self.in_sp = false;
                self.in_sp_pr = false;
                self.in_grad_fill = false;
                self.in_ln = false;
                self.in_effect_lst = false;
                self.in_tx_body = false;
                self.in_r_pr = false;
                self.in_t = false;
            }
            "spPr" => {
                self.in_sp_pr = false;
                self.in_grad_fill = false;
                self.in_ln = false;
                self.in_effect_lst = false;
            }
            "gradFill" => self.in_grad_fill = false,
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
        descr_opt: Option<&str>,
        anchor: ChartAnchor,
        group_id: Option<String>,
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
        let gradient = self.grad_from_rgb.map(|from_rgb| SheetShapeGradient {
            from_rgb,
            to_rgb: self.grad_to_rgb.unwrap_or(from_rgb),
            angle_deg: self.grad_angle_deg % 360,
        });
        let fill_rgb = if self.fill_none {
            None
        } else if let Some(g) = gradient {
            Some(g.from_rgb)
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
        let (math_omml, text) = match self.omml.finish() {
            Some((clean, derived)) => (
                Some(clean),
                if self.text.trim().is_empty() {
                    derived
                } else {
                    self.text
                },
            ),
            None => (None, self.text),
        };
        let alt = self
            .descr
            .as_deref()
            .or(descr_opt)
            .map(|s| {
                let clean: String = s.trim().chars().filter(|c| !c.is_control()).collect();
                truncate_utf8(&clean, MAX_ALT_TEXT_BYTES)
            })
            .unwrap_or_default();
        Ok(SheetFloatingShape {
            id: format!("shape-{}", idx + 1),
            name,
            alt,
            kind,
            text,
            fill_rgb,
            gradient,
            stroke_rgb,
            stroke_width_centipt,
            text_rgb: self.text_rgb.unwrap_or(0x1F2937),
            font_size_pt: self.font_size_pt.unwrap_or(11),
            bold: self.bold,
            italic: self.italic,
            rot_deg: self.rot_deg % 360,
            flip_h: self.flip_h,
            flip_v: self.flip_v,
            hidden: self.hidden,
            group_id,
            math_omml,
            anchor,
        })
    }
}

pub(crate) fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut cut = max_bytes;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}
