//! Lossless ECMA-376 Part 1 `§19.3` PresentationML (`.pptx`/`.ppsx`) writer and re-exported
//! reader for [`RichSlideDeck`].

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::ooxml_presentation::{
    build_slide_chart_xml, finish_pptx_package, notes_slide_xml, rels_xml, PML_NS,
};
use crate::ooxml_shared_parts::PML_SP_TREE_HEADER;
use crate::pptx_action::action_children;
use crate::pptx_ext_write::{
    alternate_open, body_pr, math_run, ppr_xml, push_bg, push_effects, push_footer, push_ln,
    push_timing, run_effects, run_outline, xfrm_attrs,
};
use crate::pptx_master::{
    slide_placeholder_specs, slide_placeholder_visibility, split_placeholder_specs, PlaceholderSpec,
};
use crate::pptx_media::{relate_clip, PLAY_ON_CLICK};
use crate::pptx_parity_ext::{
    char_attrs, media_nvpr_with_opts, run_fill_xml, write_body_placeholder_levels,
    write_element_fill, write_rich_paragraphs,
};
pub use crate::pptx_rich_read::unpack_pptx_rich;
use crate::pptx_transition::{sound_xml, transition_xml};
use crate::rich_image_writers::MediaParts;
use crate::rich_slide::{
    pt_to_emu, pt_to_signed_emu, RichSlideDeck, SlideBox, SlideElement, SlideTextAlign,
};
use crate::rich_slide_ext::{
    hex6, is_valid_src_pad, ElementFx, MediaPlaybackOpts, SlideDash, SlideExt, SlideMath,
    SlideNode, SlideParaFmt,
};
use crate::rich_slide_media::{ClipParts, MediaKind};
use crate::rich_slide_table::{cover_map, CellCover};
use crate::{EasyOfficeError, XmlSanitizer};

fn write_xfrm(out: &mut String, tag: &str, r: SlideBox, fx: Option<&ElementFx>) {
    let (x, y, cx, cy) = (
        pt_to_signed_emu(r.x),
        pt_to_signed_emu(r.y),
        pt_to_emu(r.w),
        pt_to_emu(r.h),
    );
    let attrs = xfrm_attrs(fx);
    let _ = write!(
        out,
        "<{tag}{attrs}><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></{tag}>"
    );
}

struct RunStyle<'a> {
    fill_xml: String,
    latin: Option<&'a str>,
    east: Option<&'a str>,
    outline: String,
    effects: String,
    /// `strike` and `spc` attributes of the run (PD-443).
    chars: String,
}

impl<'a> RunStyle<'a> {
    fn from_fx(
        color: Option<&'a str>,
        fx: Option<&'a ElementFx>,
        media: &mut MediaParts,
        rels: &mut Vec<(String, &'static str, String)>,
        next_rel: &mut usize,
    ) -> Self {
        Self {
            fill_xml: run_fill_xml(color, fx, media, rels, next_rel),
            latin: fx.and_then(|f| f.font.as_deref()),
            east: fx.and_then(|f| f.east_font.as_deref()),
            outline: run_outline(fx),
            effects: run_effects(fx),
            chars: char_attrs(fx.is_some_and(|f| f.strike), fx.and_then(|f| f.spacing_cpt)),
        }
    }
}

fn write_paragraphs(
    out: &mut String,
    text: &str,
    pt: f64,
    biu: (bool, bool, bool),
    align: SlideTextAlign,
    style: RunStyle<'_>,
    para: Option<&SlideParaFmt>,
) {
    let sz = (pt * 100.0).round() as u32;
    let (b, i) = (u8::from(biu.0), u8::from(biu.1));
    let u = if biu.2 { "sng" } else { "none" };
    let ppr = ppr_xml(align, para);
    let latin = XmlSanitizer::escape(style.latin.unwrap_or("+mn-lt"));
    let east = XmlSanitizer::escape(style.east.unwrap_or("+mn-ea"));
    let clr = &style.fill_xml;
    let (outline, effects, chars) = (&style.outline, &style.effects, &style.chars);
    for line in text.split('\n') {
        let _ = write!(
            out,
            "<a:p>{ppr}<a:r><a:rPr lang=\"ko-KR\" sz=\"{sz}\" b=\"{b}\" i=\"{i}\" u=\"{u}\"{chars} dirty=\"0\">\
             {outline}{clr}{effects}<a:latin typeface=\"{latin}\"/><a:ea typeface=\"{east}\"/></a:rPr>\
             <a:t>{}</a:t></a:r></a:p>",
            XmlSanitizer::escape(line),
        );
    }
}

fn write_placeholder(out: &mut String, sid: usize, spec: &PlaceholderSpec, lines: &[&str]) {
    let emu = spec.emu;
    let _ = write!(
        out,
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{sid}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr>\
         <p:nvPr>{}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>\
         </p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>",
        spec.name, spec.ph_xml, emu.x, emu.y, emu.cx, emu.cy
    );
    for line in lines {
        let _ = write!(
            out,
            "<a:p><a:r><a:rPr lang=\"ko-KR\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>",
            XmlSanitizer::escape(line)
        );
    }
    if lines.is_empty() {
        out.push_str("<a:p/>");
    }
    out.push_str("</p:txBody></p:sp>");
}

struct SlideShapeEmitter<'a> {
    xml: String,
    sid: usize,
    ids: HashMap<String, usize>,
    text_shapes: HashSet<usize>,
    ext: &'a SlideExt,
    media: &'a mut MediaParts,
    clips: &'a mut ClipParts,
    clip_spids: Vec<(usize, MediaKind, Option<MediaPlaybackOpts>)>,
    charts: &'a mut Vec<(usize, String)>,
    rels: &'a mut Vec<(String, &'static str, String)>,
    next_rel: usize,
}

impl SlideShapeEmitter<'_> {
    fn next_sid(&mut self, id: &str) -> usize {
        let sid = self.sid;
        self.sid += 1;
        self.ids.insert(id.to_string(), sid);
        sid
    }

    /// `name="…"` (the object's own name, else its id) and `hidden="1"` of the `p:cNvPr` of element `id`, PD-445.
    fn cnv_attrs(&self, id: &str) -> String {
        let fx = self.ext.fx_of(id);
        let name = XmlSanitizer::escape(fx.and_then(|f| f.name.as_deref()).unwrap_or(id));
        let hidden = if fx.is_some_and(|f| f.hidden) {
            " hidden=\"1\""
        } else {
            ""
        };
        format!("name=\"{name}\"{hidden}")
    }

    /// The end of the `p:cNvPr` of element `id`: `/>`, or the jumps of its action (`a:hlinkClick`, `a:hlinkHover`) and the close
    /// tag; a jump to a slide adds a relationship to that slide's part, PD-455.
    fn cnv_end(&mut self, id: &str) -> String {
        let action = self.ext.fx_of(id).map(|f| f.action).unwrap_or_default();
        if action.is_none() {
            return "/>".to_string();
        }
        let (rels, next_rel) = (&mut *self.rels, &mut self.next_rel);
        let children = action_children(&action, |place| {
            let rid = format!("rId{next_rel}");
            *next_rel += 1;
            rels.push((
                rid.clone(),
                "slide",
                format!("slide{}.xml", usize::from(place) + 1),
            ));
            rid
        });
        format!(">{children}</p:cNvPr>")
    }

    fn open_graphic_frame(&mut self, sid: usize, id: &str, rect: SlideBox, uri: &str) {
        let attrs = self.cnv_attrs(id);
        let descr = self
            .ext
            .fx_of(id)
            .and_then(|f| f.alt.as_deref())
            .filter(|a| !a.is_empty())
            .map(|a| format!(" descr=\"{}\"", XmlSanitizer::escape(a)))
            .unwrap_or_default();
        let end = self.cnv_end(id);
        let _ = write!(
            self.xml,
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{sid}\" {attrs}{descr}{end}\
             <p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>"
        );
        write_xfrm(&mut self.xml, "p:xfrm", rect, None);
        let _ = write!(self.xml, "<a:graphic><a:graphicData uri=\"{uri}\">");
    }

    fn open_shape(&mut self, sid: usize, id: &str, extra: &str, tx_box: &str, rect: SlideBox) {
        let fx = self.ext.fx_of(id);
        let attrs = self.cnv_attrs(id);
        let descr = if extra.contains("descr=") {
            String::new()
        } else {
            fx.and_then(|f| f.alt.as_deref())
                .filter(|a| !a.is_empty())
                .map(|a| format!(" descr=\"{}\"", XmlSanitizer::escape(a)))
                .unwrap_or_default()
        };
        let end = self.cnv_end(id);
        let _ = write!(
            self.xml,
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{sid}\" {attrs}{extra}{descr}{end}<p:cNvSpPr{tx_box}/><p:nvPr/></p:nvSpPr><p:spPr>"
        );
        write_xfrm(&mut self.xml, "a:xfrm", rect, fx);
    }

    fn emit_math_box(
        &mut self,
        sid: usize,
        id: &str,
        rect: SlideBox,
        math: &SlideMath,
        pt: f64,
        fx: Option<&ElementFx>,
    ) {
        let sz = (pt * 100.0).round() as u32;
        self.xml.push_str(&alternate_open());
        self.open_shape(sid, id, "", " txBox=\"1\"", rect);
        let _ = write!(
            self.xml,
            "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
             <p:txBody><a:bodyPr wrap=\"none\" rtlCol=\"0\"/><a:lstStyle/><a:p>{}\
             <a:endParaRPr lang=\"ko-KR\" sz=\"{sz}\" dirty=\"0\"/></a:p></p:txBody></p:sp></mc:Choice><mc:Fallback>",
            math_run(math)
        );
        match &math.fallback {
            Some(image) => {
                let mref = self.media.add("ppt/media", image);
                let rid = format!("rId{}", self.next_rel);
                self.next_rel += 1;
                let target = format!(
                    "../{}",
                    mref.path.strip_prefix("ppt/").unwrap_or(&mref.path)
                );
                self.rels.push((rid.clone(), "image", target));
                let attrs = self.cnv_attrs(id);
                let _ = write!(
                    self.xml,
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"{sid}\" {attrs}/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
                     <p:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>"
                );
                write_xfrm(&mut self.xml, "a:xfrm", rect, fx);
                self.xml
                    .push_str("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>");
            }
            None => {
                self.open_shape(sid, id, "", " txBox=\"1\"", rect);
                self.xml.push_str(
                    "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
                     <p:txBody><a:bodyPr wrap=\"none\"/><a:lstStyle/>",
                );
                write_paragraphs(
                    &mut self.xml,
                    &math.text,
                    pt,
                    (false, false, false),
                    SlideTextAlign::Left,
                    RunStyle::from_fx(None, None, self.media, self.rels, &mut self.next_rel),
                    None,
                );
                self.xml.push_str("</p:txBody></p:sp>");
            }
        }
        self.xml.push_str("</mc:Fallback></mc:AlternateContent>");
    }

    fn emit_element(&mut self, el: &SlideElement) {
        let sid = self.next_sid(el.id());
        let fx = self.ext.fx_of(el.id());
        let para = fx.and_then(|f| f.para.as_ref());
        match el {
            SlideElement::TextBox {
                id,
                rect,
                text,
                font_size_pt,
                bold,
                italic,
                underline,
                align,
                color,
                fill,
                role,
            } => {
                self.text_shapes.insert(sid);
                if let Some(math) = fx.and_then(|f| f.math.as_ref()) {
                    self.emit_math_box(sid, id, *rect, math, *font_size_pt, fx);
                    return;
                }
                let extra = role
                    .map(|r| format!(" descr=\"eo-role:{}\"", r.as_str()))
                    .unwrap_or_default();
                self.open_shape(sid, id, &extra, " txBox=\"1\"", *rect);
                self.xml
                    .push_str("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>");
                write_element_fill(
                    &mut self.xml,
                    fill.as_deref(),
                    fx,
                    self.media,
                    self.rels,
                    &mut self.next_rel,
                );
                match fx.and_then(|f| f.outline.as_ref()) {
                    Some(o) => {
                        push_ln(&mut self.xml, Some(o.width_pt), Some(&o.color), dash_of(fx))
                    }
                    None => self.xml.push_str("<a:ln><a:noFill/></a:ln>"),
                }
                push_effects(&mut self.xml, fx);
                self.xml.push_str("</p:spPr><p:txBody>");
                self.xml.push_str(&body_pr(" wrap=\"square\"", None, fx));
                self.xml.push_str("<a:lstStyle/>");
                if let Some(paras) = fx
                    .filter(|f| !f.paragraphs.is_empty())
                    .map(|f| &f.paragraphs)
                {
                    write_rich_paragraphs(
                        &mut self.xml,
                        paras,
                        *font_size_pt,
                        (*bold, *italic, *underline),
                        *align,
                        color.as_deref(),
                        fx,
                        para,
                        self.media,
                        self.rels,
                        &mut self.next_rel,
                    );
                } else {
                    let style = RunStyle::from_fx(
                        color.as_deref(),
                        fx,
                        self.media,
                        self.rels,
                        &mut self.next_rel,
                    );
                    write_paragraphs(
                        &mut self.xml,
                        text,
                        *font_size_pt,
                        (*bold, *italic, *underline),
                        *align,
                        style,
                        para,
                    );
                }
                self.xml.push_str("</p:txBody></p:sp>");
            }
            SlideElement::Shape {
                id,
                rect,
                shape_type,
                text,
                fill,
                stroke,
                stroke_width_pt,
                color,
                font_size_pt,
                bold,
                italic,
                underline,
                align,
            } => {
                self.text_shapes.insert(sid);
                self.open_shape(sid, id, "", "", *rect);
                let _ = write!(
                    self.xml,
                    "<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>",
                    shape_type.ooxml_prst()
                );
                write_element_fill(
                    &mut self.xml,
                    fill.as_deref(),
                    fx,
                    self.media,
                    self.rels,
                    &mut self.next_rel,
                );
                push_ln(
                    &mut self.xml,
                    Some(*stroke_width_pt),
                    stroke.as_deref(),
                    dash_of(fx),
                );
                push_effects(&mut self.xml, fx);
                self.xml.push_str("</p:spPr><p:txBody>");
                self.xml.push_str(&body_pr("", Some("ctr"), fx));
                self.xml.push_str("<a:lstStyle/>");
                if let Some(paras) = fx
                    .filter(|f| !f.paragraphs.is_empty())
                    .map(|f| &f.paragraphs)
                {
                    write_rich_paragraphs(
                        &mut self.xml,
                        paras,
                        *font_size_pt,
                        (*bold, *italic, *underline),
                        *align,
                        color.as_deref(),
                        fx,
                        para,
                        self.media,
                        self.rels,
                        &mut self.next_rel,
                    );
                } else {
                    let style = RunStyle::from_fx(
                        color.as_deref(),
                        fx,
                        self.media,
                        self.rels,
                        &mut self.next_rel,
                    );
                    write_paragraphs(
                        &mut self.xml,
                        text,
                        *font_size_pt,
                        (*bold, *italic, *underline),
                        *align,
                        style,
                        para,
                    );
                }
                self.xml.push_str("</p:txBody></p:sp>");
            }
            SlideElement::Image {
                id,
                rect,
                image,
                alt,
            } => {
                let mref = self.media.add("ppt/media", image);
                let rid = format!("rId{}", self.next_rel);
                self.next_rel += 1;
                self.rels.push((
                    rid.clone(),
                    "image",
                    format!(
                        "../{}",
                        mref.path.strip_prefix("ppt/").unwrap_or(&mref.path)
                    ),
                ));
                let descr = if alt.is_empty() {
                    image.alt()
                } else {
                    alt.as_str()
                };
                let (click, nvpr) = match fx.and_then(|f| f.media.as_ref()) {
                    Some(clip) => {
                        let refs = relate_clip(self.clips, clip, self.rels, &mut self.next_rel);
                        let opts = fx.and_then(|f| f.media_opts.clone());
                        self.clip_spids.push((sid, clip.kind(), opts.clone()));
                        (
                            PLAY_ON_CLICK,
                            media_nvpr_with_opts(clip.kind(), &refs, opts.as_ref()),
                        )
                    }
                    None => ("", "<p:nvPr/>".to_string()),
                };
                // A picture that plays a clip keeps its play-on-click; any other picture takes the jumps of its action.
                let end = if click.is_empty() {
                    self.cnv_end(id)
                } else {
                    format!(">{click}</p:cNvPr>")
                };
                let attrs = self.cnv_attrs(id);
                let _ = write!(
                    self.xml,
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"{sid}\" {attrs} descr=\"{}\"{end}\
                     <p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr>{nvpr}</p:nvPicPr>\
                     <p:blipFill><a:blip r:embed=\"{rid}\"/>{}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>",
                    XmlSanitizer::escape(descr),
                    src_rect_xml(fx)
                );
                write_xfrm(&mut self.xml, "a:xfrm", *rect, fx);
                self.xml
                    .push_str("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>");
                if let Some(o) = fx.and_then(|f| f.outline.as_ref()) {
                    push_ln(&mut self.xml, Some(o.width_pt), Some(&o.color), dash_of(fx));
                }
                push_effects(&mut self.xml, fx);
                self.xml.push_str("</p:spPr></p:pic>");
            }
            SlideElement::Table {
                id,
                rect,
                rows,
                header_row,
                fill,
            } => self.emit_table(sid, id, *rect, rows, *header_row, fill.as_deref()),
            SlideElement::Chart {
                id,
                rect,
                chart_type,
                title,
                categories,
                series,
                legend,
            } => {
                let num = self.charts.len() + 1;
                self.charts.push((
                    num,
                    build_slide_chart_xml(*chart_type, title, categories, series, *legend),
                ));
                let rid = format!("rId{}", self.next_rel);
                self.next_rel += 1;
                self.rels
                    .push((rid.clone(), "chart", format!("../charts/chart{num}.xml")));
                self.open_graphic_frame(
                    sid,
                    id,
                    *rect,
                    "http://schemas.openxmlformats.org/drawingml/2006/chart",
                );
                let _ = write!(
                    self.xml,
                    "<c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
                     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"{rid}\"/>\
                     </a:graphicData></a:graphic></p:graphicFrame>"
                );
            }
        }
    }

    fn emit_table(
        &mut self,
        sid: usize,
        id: &str,
        rect: SlideBox,
        rows: &[Vec<String>],
        header_row: bool,
        fill: Option<&str>,
    ) {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let spans = self.ext.fx_of(id).map_or(&[][..], |f| f.spans.as_slice());
        let cover = cover_map(spans, rows.len(), cols);
        let col_emu = (pt_to_emu(rect.w) / cols as u64).max(1);
        let row_emu = (pt_to_emu(rect.h) / rows.len().max(1) as u64).max(1);
        self.open_graphic_frame(
            sid,
            id,
            rect,
            "http://schemas.openxmlformats.org/drawingml/2006/table",
        );
        let out = &mut self.xml;
        let _ = write!(
            out,
            "<a:tbl><a:tblPr firstRow=\"{}\" bandRow=\"1\"/><a:tblGrid>",
            u8::from(header_row)
        );
        for _ in 0..cols {
            let _ = write!(out, "<a:gridCol w=\"{col_emu}\"/>");
        }
        out.push_str("</a:tblGrid>");
        for (r_idx, row) in rows.iter().enumerate() {
            let _ = write!(out, "<a:tr h=\"{row_emu}\">");
            let cell_fill = fill.filter(|_| !header_row || r_idx == 0);
            for (c_idx, &covered) in cover[r_idx].iter().enumerate() {
                let cell = row.get(c_idx).map_or("", String::as_str);
                match covered {
                    CellCover::Plain => out.push_str("<a:tc>"),
                    CellCover::Origin(s) => {
                        out.push_str("<a:tc");
                        if s.col_span > 1 {
                            let _ = write!(out, " gridSpan=\"{}\"", s.col_span);
                        }
                        if s.row_span > 1 {
                            let _ = write!(out, " rowSpan=\"{}\"", s.row_span);
                        }
                        out.push('>');
                    }
                    CellCover::Covered { h, v } => {
                        let _ = write!(
                            out,
                            "<a:tc{}{}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></a:txBody><a:tcPr/></a:tc>",
                            if h { " hMerge=\"1\"" } else { "" },
                            if v { " vMerge=\"1\"" } else { "" }
                        );
                        continue;
                    }
                }
                out.push_str("<a:txBody><a:bodyPr/><a:lstStyle/>");
                for line in cell.split('\n') {
                    let _ = write!(
                        out,
                        "<a:p><a:r><a:rPr lang=\"ko-KR\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>",
                        XmlSanitizer::escape(line)
                    );
                }
                match cell_fill {
                    Some(h) => {
                        let h = hex6(h);
                        let _ = write!(
                            out,
                            "</a:txBody><a:tcPr><a:solidFill><a:srgbClr val=\"{h}\"/></a:solidFill></a:tcPr></a:tc>"
                        );
                    }
                    None => out.push_str("</a:txBody><a:tcPr/></a:tc>"),
                }
            }
            out.push_str("</a:tr>");
        }
        out.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
    }

    fn emit_tree(&mut self, elements: &[SlideElement]) {
        for node in self.ext.layout(elements) {
            self.emit_node(&node, elements);
        }
    }

    fn emit_node(&mut self, node: &SlideNode<'_>, elements: &[SlideElement]) {
        let SlideNode::Group { id, children } = node else {
            if let SlideNode::Leaf(i) = node {
                self.emit_element(&elements[*i]);
            }
            return;
        };
        let sid = self.next_sid(id);
        let b = self.ext.node_bounds(node, elements);
        let (x, y, cx, cy) = (
            pt_to_signed_emu(b.x),
            pt_to_signed_emu(b.y),
            pt_to_emu(b.w),
            pt_to_emu(b.h),
        );
        let _ = write!(
            self.xml,
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{sid}\" name=\"{}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
             <p:grpSpPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/>\
             <a:chOff x=\"{x}\" y=\"{y}\"/><a:chExt cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm></p:grpSpPr>",
            XmlSanitizer::escape(id)
        );
        for child in children {
            self.emit_node(child, elements);
        }
        self.xml.push_str("</p:grpSp>");
    }
}

fn src_rect_xml(fx: Option<&ElementFx>) -> String {
    let sides = fx
        .and_then(|f| f.crop)
        .filter(|c| !c.is_none() && c.is_valid())
        .map(|c| [c.left as i32, c.top as i32, c.right as i32, c.bottom as i32])
        .or_else(|| fx.and_then(|f| f.src_pad).filter(|p| is_valid_src_pad(*p)));
    sides.map_or_else(String::new, |[l, t, r, b]| {
        format!("<a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>")
    })
}

fn dash_of(fx: Option<&ElementFx>) -> SlideDash {
    fx.map_or(SlideDash::Solid, |f| f.dash)
}

/// Packs a [`RichSlideDeck`] into a `.pptx` or `.ppsx` OOXML package.
pub fn pack_pptx_rich(
    deck: &RichSlideDeck,
    is_slideshow: bool,
) -> Result<Vec<u8>, EasyOfficeError> {
    deck.validate()?;
    let slideshow = is_slideshow || deck.is_slideshow;
    let (emu_w, emu_h) = deck.stage_dimensions_emu();
    let mut media = MediaParts::new();
    let mut clips = ClipParts::new("ppt/media");
    let mut charts: Vec<(usize, String)> = Vec::new();
    let mut slide_entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(deck.slides.len() * 4);
    let mut comment_parts: HashMap<usize, String> = crate::pptx_comments::slide_comment_parts(deck)
        .into_iter()
        .collect();
    let mut modern_comment_parts: HashMap<usize, String> =
        crate::pptx_comments::slide_modern_comment_parts(deck)
            .into_iter()
            .collect();

    for (idx, slide) in deck.slides.iter().enumerate() {
        let n = idx + 1;
        let mut s_rels = vec![(
            "rId1".to_string(),
            "slideLayout",
            format!(
                "../slideLayouts/slideLayout{}.xml",
                slide.layout.layout_index()
            ),
        )];
        let mut next_rel = 2usize;
        let show = if slide.ext.hidden { " show=\"0\"" } else { "" };
        let mut s_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:sld {PML_NS}{show}><p:cSld>"
        );
        if let Some(bg) = &slide.ext.background {
            push_bg(&mut s_xml, bg, &mut media, &mut s_rels, &mut next_rel);
        }
        let _ = write!(s_xml, "<p:spTree>{PML_SP_TREE_HEADER}");
        let mut sid = 2usize;
        let (t_spec, b_spec) = slide_placeholder_specs(slide.layout, emu_w, emu_h);
        let (emit_title, emit_body) = slide_placeholder_visibility(slide);

        if emit_title {
            let lines: Vec<&str> = if slide.title.is_empty() {
                vec![]
            } else {
                slide.title.split('\n').collect()
            };
            write_placeholder(&mut s_xml, sid, &t_spec, &lines);
            sid += 1;
        }
        if emit_body {
            if let Some((left_spec, right_spec)) =
                split_placeholder_specs(slide.layout, emu_w, emu_h)
            {
                let mid = slide.bullets.len().div_ceil(2);
                let left: Vec<&str> = slide.bullets[..mid].iter().map(String::as_str).collect();
                let right: Vec<&str> = slide.bullets[mid..].iter().map(String::as_str).collect();
                if slide.ext.bullet_levels.is_empty() {
                    write_placeholder(&mut s_xml, sid, &left_spec, &left);
                    sid += 1;
                    write_placeholder(&mut s_xml, sid, &right_spec, &right);
                    sid += 1;
                } else {
                    let left_lvls =
                        &slide.ext.bullet_levels[..mid.min(slide.ext.bullet_levels.len())];
                    let right_lvls = if mid < slide.ext.bullet_levels.len() {
                        &slide.ext.bullet_levels[mid..]
                    } else {
                        &[]
                    };
                    write_body_placeholder_levels(&mut s_xml, sid, &left_spec, &left, left_lvls);
                    sid += 1;
                    write_body_placeholder_levels(&mut s_xml, sid, &right_spec, &right, right_lvls);
                    sid += 1;
                }
            } else {
                let lines: Vec<&str> = slide.bullets.iter().map(String::as_str).collect();
                if slide.ext.bullet_levels.is_empty() {
                    write_placeholder(&mut s_xml, sid, &b_spec, &lines);
                } else {
                    write_body_placeholder_levels(
                        &mut s_xml,
                        sid,
                        &b_spec,
                        &lines,
                        &slide.ext.bullet_levels,
                    );
                }
                sid += 1;
            }
        }
        let mut emitter = SlideShapeEmitter {
            xml: s_xml,
            sid,
            ids: HashMap::new(),
            text_shapes: HashSet::new(),
            ext: &slide.ext,
            media: &mut media,
            clips: &mut clips,
            clip_spids: Vec::new(),
            charts: &mut charts,
            rels: &mut s_rels,
            next_rel,
        };
        emitter.emit_tree(&slide.elements);
        let used = push_footer(&mut emitter.xml, &slide.ext, emitter.sid, emu_w, emu_h);
        emitter.sid += used;
        let (mut s_xml, ids, text_shapes, mut next_rel, clip_spids) = (
            emitter.xml,
            emitter.ids,
            emitter.text_shapes,
            emitter.next_rel,
            emitter.clip_spids,
        );
        s_xml.push_str("</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>");
        let snd = sound_xml(&slide.ext, &mut clips, &mut s_rels, &mut next_rel);
        s_xml.push_str(&transition_xml(slide.transition, &slide.ext, &snd));
        push_timing(
            &mut s_xml,
            &slide.ext.anims,
            &ids,
            &text_shapes,
            &clip_spids,
            &mut clips,
            &mut s_rels,
            &mut next_rel,
        );
        s_xml.push_str("</p:sld>");
        slide_entries.push((format!("ppt/slides/slide{n}.xml"), s_xml.into_bytes()));

        if !slide.notes.is_empty() {
            s_rels.push((
                format!("rId{next_rel}"),
                "notesSlide",
                format!("../notesSlides/notesSlide{n}.xml"),
            ));
            next_rel += 1;
            slide_entries.push((
                format!("ppt/notesSlides/notesSlide{n}.xml"),
                notes_slide_xml(&slide.notes).into_bytes(),
            ));
            slide_entries.push((
                format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"),
                rels_xml(&[
                    (
                        "rId1",
                        "notesMaster",
                        "../notesMasters/notesMaster1.xml".into(),
                    ),
                    ("rId2", "slide", format!("../slides/slide{n}.xml")),
                ]),
            ));
        }
        if let Some(xml) = comment_parts.remove(&n) {
            s_rels.push((
                format!("rId{next_rel}"),
                "comments",
                format!("../comments/comment{n}.xml"),
            ));
            next_rel += 1;
            slide_entries.push((format!("ppt/comments/comment{n}.xml"), xml.into_bytes()));
        }
        if let Some(mxml) = modern_comment_parts.remove(&n) {
            s_rels.push((
                format!("rId{next_rel}"),
                crate::pptx_comments::MODERN_COMMENTS_REL,
                format!("../comments/modernComment{n}.xml"),
            ));
            slide_entries.push((
                format!("ppt/comments/modernComment{n}.xml"),
                mxml.into_bytes(),
            ));
        }
        slide_entries.push((
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels_xml(&s_rels),
        ));
    }
    finish_pptx_package(deck, slideshow, slide_entries, media, clips, charts)
}
