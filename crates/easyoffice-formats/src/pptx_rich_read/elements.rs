//! Shape, picture, graphicFrame, and group subtree parsers for PresentationML, split from `pptx_rich_read.rs`.

use std::collections::HashMap;

use super::math::read_alternate_math;
use crate::decode_budget::DecodeBudget;
use crate::ooxml_presentation::{parse_slide_chart_xml, utf8_entry};
use crate::pptx_ext_read::{
    apply_footer_ph, scan_fx, scan_text_fx, transform_group, ExtAccum, Member, PendingGroup,
};
use crate::pptx_media::read_pic_media;
use crate::pptx_parity_ext::{
    read_pic_trim, read_placeholder_levels, scan_rich_paragraphs, scan_sp_fill_ext,
    scan_wordart_parity,
};
use crate::pptx_shape_read::{parse_cxn_sp, parse_sp, ParsedSp};
use crate::pptx_theme_color::{ColorSpecBuilder, PptxClrMap, PptxThemePalette};
use crate::rich_slide::{
    emu_to_pt, normalize_table_rows, push_checked_slide_element, SlideBox, SlideElement,
    MAX_SLIDE_TOTAL_IMAGE_BYTES,
};
use crate::rich_slide_ext::{ElementFx, MAX_DECK_EQUATIONS};
use crate::rich_slide_media::{ClipReads, MediaClip};
use crate::rich_slide_table::{scan_spans, DRAWINGML};
use crate::xml_stream::{attr, local_name as loc, Attrs, XmlEvent};
use crate::{EasyOfficeError, RichImage, ZipArchiveEntry};

const MAX_GROUP_DEPTH: usize = 16;

fn parse_pt_pair(
    attrs: &Attrs<'_>,
    kx: &str,
    ky: &str,
) -> Result<Option<(f64, f64)>, EasyOfficeError> {
    let (Some(xs), Some(ys)) = (attr(attrs, kx), attr(attrs, ky)) else {
        return Ok(None);
    };
    let (Ok(x), Ok(y)) = (xs.trim().parse::<f64>(), ys.trim().parse::<f64>()) else {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "PPTX 개체 좌표/크기({kx}/{ky})가 숫자가 아닙니다."
        )));
    };
    if !x.is_finite() || !y.is_finite() {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "PPTX 개체 좌표/크기({kx}/{ky})에 유한하지 않은 값이 포함되어 있습니다."
        )));
    }
    Ok(Some((emu_to_pt(x), emu_to_pt(y))))
}

pub(crate) fn parse_cnvpr(attrs: &Attrs<'_>, id: &mut String, descr: Option<&mut String>) {
    if let Some(n) = attr(attrs, "name").filter(|s| !s.trim().is_empty()) {
        *id = n.into_owned();
    }
    if let Some(out_d) = descr.filter(|d| d.is_empty()) {
        if let Some(d) = attr(attrs, "descr") {
            *out_d = d.into_owned();
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct GroupFrame {
    gx: f64,
    gy: f64,
    gw: f64,
    gh: f64,
    ch_x: f64,
    ch_y: f64,
    ch_w: f64,
    ch_h: f64,
    rot_deg: f64,
    flip_h: bool,
    flip_v: bool,
}

impl GroupFrame {
    fn apply(self, c: SlideBox) -> SlideBox {
        let sx = if self.ch_w > 0.0 {
            self.gw / self.ch_w
        } else {
            1.0
        };
        let sy = if self.ch_h > 0.0 {
            self.gh / self.ch_h
        } else {
            1.0
        };
        SlideBox {
            x: if self.ch_w > 0.0 {
                self.gx + (c.x - self.ch_x) * sx
            } else {
                c.x - self.ch_x + self.gx
            },
            y: if self.ch_h > 0.0 {
                self.gy + (c.y - self.ch_y) * sy
            } else {
                c.y - self.ch_y + self.gy
            },
            w: c.w * sx,
            h: c.h * sy,
        }
    }
}

pub(crate) struct SlideCtx<'a> {
    pub(crate) sx: f64,
    pub(crate) sy: f64,
    pub(crate) rels: &'a HashMap<String, String>,
    pub(crate) slides: &'a [String],
    pub(crate) map: &'a HashMap<&'a str, &'a ZipArchiveEntry>,
    pub(crate) cache: &'a mut HashMap<String, RichImage>,
    pub(crate) clips: &'a mut ClipReads,
    pub(crate) budget: &'a mut DecodeBudget,
    pub(crate) palette: &'a PptxThemePalette,
    pub(crate) clr_map: &'a PptxClrMap,
}

#[derive(Default)]
pub(super) struct SlideAccum {
    pub(super) t_parts: Vec<String>,
    pub(super) bullets: Vec<String>,
    pub(super) loose: Vec<String>,
    pub(super) els: Vec<SlideElement>,
    pub(super) total_el: usize,
    pub(super) total_img_b: usize,
    /// Equations read so far in the deck; past `MAX_DECK_EQUATIONS` the next ones are left out like any equation not kept.
    pub(super) total_math: usize,
    pub(super) x: ExtAccum,
}

pub(crate) fn resolve_rel_entry<'a>(
    rid: &str,
    kind: &str,
    ctx: &SlideCtx<'a>,
) -> Result<(&'a str, &'a ZipArchiveEntry), EasyOfficeError> {
    let path = ctx.rels.get(rid).ok_or_else(|| {
        EasyOfficeError::CorruptedContainer(format!("{kind} 관계 ID '{rid}'를 찾을 수 없습니다."))
    })?;
    let entry = *ctx.map.get(path.as_str()).ok_or_else(|| {
        EasyOfficeError::CorruptedContainer(format!("{kind} 파트 '{path}'가 누락되었습니다."))
    })?;
    Ok((entry.path.as_str(), entry))
}

pub(crate) fn parse_xfrm(
    events: &[XmlEvent<'_>],
    ignore_tc: bool,
    sx: f64,
    sy: f64,
    groups: &[GroupFrame],
) -> Result<Option<SlideBox>, EasyOfficeError> {
    let (mut off, mut ext, mut in_xfrm, mut in_tc) = (None, None, false, false);
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => match loc(name) {
                "tc" if ignore_tc => in_tc = true,
                "xfrm" if !in_tc => in_xfrm = true,
                "off" if in_xfrm && off.is_none() => off = parse_pt_pair(attrs, "x", "y")?,
                "ext" if in_xfrm && ext.is_none() => ext = parse_pt_pair(attrs, "cx", "cy")?,
                _ => {}
            },
            XmlEvent::End(name) => match loc(name) {
                "tc" if ignore_tc => in_tc = false,
                "xfrm" if in_xfrm => in_xfrm = false,
                _ => {}
            },
            _ => {}
        }
    }
    let Some(((x, y), (w, h))) = off.zip(ext) else {
        return Ok(None);
    };
    if w < 0.0 || h < 0.0 {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 개체 크기({w:.1}x{h:.1})는 음수일 수 없습니다."
        )));
    }
    let mut box_pt = SlideBox { x, y, w, h };
    for frame in groups.iter().rev() {
        box_pt = frame.apply(box_pt);
    }
    box_pt.validate()?;
    let scaled = box_pt.scaled(sx, sy);
    scaled.validate()?;
    Ok(Some(scaled))
}

fn parse_grp_frame(events: &[XmlEvent<'_>]) -> Result<GroupFrame, EasyOfficeError> {
    let (mut off, mut ext, mut ch_off, mut ch_ext, mut in_xfrm) = (None, None, None, None, false);
    let (mut rot_deg, mut flip_h, mut flip_v) = (0.0, false, false);
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => match loc(name) {
                "xfrm" => {
                    in_xfrm = true;
                    let turn = attr(attrs, "rot").and_then(|v| v.trim().parse::<f64>().ok());
                    rot_deg = turn
                        .filter(|v| v.is_finite())
                        .map_or(0.0, |v| (v / 60_000.0).rem_euclid(360.0));
                    flip_h = attr(attrs, "flipH").is_some_and(|v| v == "1" || v == "true");
                    flip_v = attr(attrs, "flipV").is_some_and(|v| v == "1" || v == "true");
                }
                "off" if in_xfrm && off.is_none() => off = parse_pt_pair(attrs, "x", "y")?,
                "ext" if in_xfrm && ext.is_none() => ext = parse_pt_pair(attrs, "cx", "cy")?,
                "chOff" if in_xfrm && ch_off.is_none() => ch_off = parse_pt_pair(attrs, "x", "y")?,
                "chExt" if in_xfrm && ch_ext.is_none() => {
                    ch_ext = parse_pt_pair(attrs, "cx", "cy")?
                }
                _ => {}
            },
            XmlEvent::End(name) if loc(name) == "xfrm" => in_xfrm = false,
            _ => {}
        }
    }
    let (gx, gy) = off.unwrap_or((0.0, 0.0));
    let (gw, gh) = ext.unwrap_or((0.0, 0.0));
    let (ch_x, ch_y) = ch_off.unwrap_or((0.0, 0.0));
    let (ch_w, ch_h) = ch_ext.unwrap_or((0.0, 0.0));
    if gw < 0.0 || gh < 0.0 || ch_w < 0.0 || ch_h < 0.0 {
        return Err(EasyOfficeError::InvalidArgument(
            "PPTX 그룹 크기(ext/chExt)는 음수일 수 없습니다.".to_string(),
        ));
    }
    Ok(GroupFrame {
        gx,
        gy,
        gw,
        gh,
        ch_x,
        ch_y,
        ch_w,
        ch_h,
        rot_deg,
        flip_h,
        flip_v,
    })
}

pub(super) fn parse_pic(
    events: &[XmlEvent<'_>],
    fallback_id: &str,
    ctx: &mut SlideCtx<'_>,
    groups: &[GroupFrame],
) -> Result<Option<(SlideElement, Option<MediaClip>)>, EasyOfficeError> {
    let (mut id, mut alt, mut rid) = (fallback_id.to_string(), String::new(), None);
    for ev in events {
        if let XmlEvent::Start { name, attrs } = ev {
            match loc(name) {
                "cNvPr" => parse_cnvpr(attrs, &mut id, Some(&mut alt)),
                "blip" if rid.is_none() => {
                    rid = attr(attrs, "r:embed")
                        .or_else(|| attr(attrs, "embed"))
                        .map(|s| s.into_owned())
                }
                _ => {}
            }
        }
    }
    let (Some(rect), Some(rid)) = (parse_xfrm(events, false, ctx.sx, ctx.sy, groups)?, rid) else {
        return Ok(None);
    };
    let (path, entry) = resolve_rel_entry(&rid, "그림", ctx)?;
    let base = if let Some(c) = ctx.cache.get(path) {
        c.clone()
    } else {
        let built = RichImage::new(entry.data.clone(), "")?;
        ctx.cache.insert(path.to_string(), built.clone());
        built
    };
    let clip = read_pic_media(events, ctx);
    let image = SlideElement::Image {
        id,
        rect,
        image: base.with_alt(&alt),
        alt,
    };
    Ok(Some((image, clip)))
}

fn parse_graphic_frame(
    events: &[XmlEvent<'_>],
    fallback_id: &str,
    ctx: &mut SlideCtx<'_>,
    groups: &[GroupFrame],
    loose: &mut Vec<String>,
) -> Result<Option<SlideElement>, EasyOfficeError> {
    let mut id = fallback_id.to_string();
    let (mut chart_rid, mut is_table, mut header_row, mut fill) = (None, false, false, None);
    let (mut rows, mut cur_row, mut cell_paras, mut cur_p) =
        (Vec::new(), Vec::new(), Vec::new(), String::new());
    let (mut d, mut tc_pr_d, mut solid_fill_d, mut color_d) = (0usize, None, None, None);
    let (mut in_tc, mut in_p, mut in_t) = (false, false, false);
    let mut pending_color = None::<ColorSpecBuilder>;

    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => {
                d += 1;
                let ln = loc(name);
                if color_d.is_some_and(|cd| d == cd + 1) {
                    if let Some(b) = pending_color.as_mut() {
                        b.push_transform(ln, attrs);
                    }
                    continue;
                }
                match ln {
                    "cNvPr" => parse_cnvpr(attrs, &mut id, None),
                    "chart" if chart_rid.is_none() => {
                        chart_rid = attr(attrs, "r:id")
                            .or_else(|| attr(attrs, "id"))
                            .map(|s| s.into_owned())
                    }
                    "tbl" => is_table = true,
                    "tblPr" if is_table => {
                        header_row =
                            attr(attrs, "firstRow").is_some_and(|v| v == "1" || v == "true")
                    }
                    "tr" if is_table => cur_row.clear(),
                    "tc" if is_table => {
                        in_tc = true;
                        cell_paras.clear();
                    }
                    "tcPr" if in_tc && tc_pr_d.is_none() => tc_pr_d = Some(d),
                    "solidFill" if tc_pr_d.is_some_and(|td| d == td + 1) && fill.is_none() => {
                        solid_fill_d = Some(d);
                    }
                    "srgbClr" | "schemeClr" | "sysClr" | "prstClr"
                        if color_d.is_none()
                            && fill.is_none()
                            && solid_fill_d.is_some_and(|fd| d == fd + 1) =>
                    {
                        if let Some(b) = ColorSpecBuilder::from_start(ln, attrs) {
                            color_d = Some(d);
                            pending_color = Some(b);
                        }
                    }
                    "p" if in_tc => {
                        in_p = true;
                        cur_p.clear();
                    }
                    "t" if in_p => in_t = true,
                    _ => {}
                }
            }
            XmlEvent::Text(t) if in_t => cur_p.push_str(t),
            XmlEvent::End(name) => {
                let ln = loc(name);
                if color_d == Some(d) {
                    color_d = None;
                    if fill.is_none() {
                        if let Some(spec) = pending_color.take().and_then(ColorSpecBuilder::finish)
                        {
                            fill = spec.resolve_hex(ctx.palette, ctx.clr_map, None);
                        }
                    }
                }
                if solid_fill_d == Some(d) {
                    solid_fill_d = None;
                }
                if tc_pr_d == Some(d) {
                    tc_pr_d = None;
                }
                match ln {
                    "t" if in_t => in_t = false,
                    "p" if in_tc && in_p => {
                        in_p = false;
                        cell_paras.push(std::mem::take(&mut cur_p));
                    }
                    "tc" if is_table => {
                        in_tc = false;
                        cur_row.push(cell_paras.join("\n"));
                    }
                    "tr" if is_table => rows.push(std::mem::take(&mut cur_row)),
                    _ => {}
                }
                d = d.saturating_sub(1);
            }
            _ => {}
        }
    }
    let Some(rect) = parse_xfrm(events, true, ctx.sx, ctx.sy, groups)? else {
        if is_table {
            for r in rows {
                let cleaned: Vec<String> = r.into_iter().map(|c| c.replace('\n', " ")).collect();
                if cleaned.iter().any(|c| !c.is_empty()) {
                    loose.push(cleaned.join("\t"));
                }
            }
        }
        return Ok(None);
    };
    if is_table && !rows.is_empty() {
        return Ok(Some(SlideElement::Table {
            id,
            rect,
            rows: normalize_table_rows(rows)?,
            header_row,
            fill,
        }));
    }
    if let Some(rid) = chart_rid {
        let (path, entry) = resolve_rel_entry(&rid, "차트", ctx)?;
        let chart_xml = utf8_entry(entry, path)?;
        ctx.budget.charge(chart_xml.len(), "PPTX 차트 XML")?;
        let (chart_type, title, categories, series, legend) = parse_slide_chart_xml(chart_xml)?;
        return Ok(Some(SlideElement::Chart {
            id,
            rect,
            chart_type,
            title,
            categories,
            series,
            legend,
        }));
    }
    Ok(None)
}

pub(super) fn dispatch_shape_subtree(
    kind: &str,
    sub: &[XmlEvent<'_>],
    ctx: &mut SlideCtx<'_>,
    groups: &[GroupFrame],
    acc: &mut SlideAccum,
) -> Result<(), EasyOfficeError> {
    let fid = format!("el-{}", acc.els.len() + 1);
    let mut clip = None;
    // An equation (PD-408) is read from the shape of its `mc:Choice`; its fx are that shape's.
    let mut equation = None;
    let mut fx_events = sub;
    let maybe = match kind {
        "AlternateContent" if acc.total_math >= MAX_DECK_EQUATIONS => None,
        "AlternateContent" => match read_alternate_math(sub, &fid, ctx, groups)? {
            Some(read) => {
                acc.total_math += 1;
                let fallback_bytes = read.math.fallback.as_ref().map_or(0, |i| i.bytes().len());
                if acc.total_img_b.saturating_add(fallback_bytes) > MAX_SLIDE_TOTAL_IMAGE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(
                        "슬라이드 전체 이미지 크기가 상한(128 MiB)을 초과했습니다.".to_string(),
                    ));
                }
                fx_events = read.shape;
                equation = Some(read.math);
                Some(read.element)
            }
            None => None,
        },
        "sp" => match parse_sp(sub, &fid, ctx, groups)? {
            ParsedSp::Ignore => None,
            ParsedSp::Placeholder {
                is_title,
                paragraphs,
            } => {
                let ne: Vec<String> = paragraphs.into_iter().filter(|s| !s.is_empty()).collect();
                if is_title {
                    acc.t_parts.extend(ne);
                } else {
                    let mut lvls = read_placeholder_levels(sub);
                    lvls.resize(ne.len(), 0);
                    acc.x.bullet_levels.extend(lvls);
                    acc.bullets.extend(ne);
                }
                None
            }
            ParsedSp::LooseText(p) => {
                acc.loose.extend(p.into_iter().filter(|s| !s.is_empty()));
                None
            }
            ParsedSp::Footer {
                ph_type,
                text,
                field,
            } => {
                apply_footer_ph(&mut acc.x.footer, &ph_type, &text, field.as_deref());
                None
            }
            ParsedSp::Element(el) => Some(el),
        },
        "cxnSp" => parse_cxn_sp(sub, &fid, ctx, groups)?,
        "pic" => parse_pic(sub, &fid, ctx, groups)?.map(|(el, c)| {
            clip = c;
            el
        }),
        "graphicFrame" => parse_graphic_frame(sub, &fid, ctx, groups, &mut acc.loose)?,
        _ => None,
    };
    if let Some(el) = maybe {
        let kind = el_fx_kind(&el);
        push_checked_slide_element(el, &mut acc.els, &mut acc.total_el, &mut acc.total_img_b)?;
        let idx = acc.els.len() - 1;
        let scan = scan_fx(fx_events, ctx.palette, ctx.clr_map, (ctx.rels, ctx.slides));
        let mut fx = scan.fx;
        let hidden = fx.hidden;
        let alt = fx.alt.take();
        if matches!(kind, FxKind::Overlay | FxKind::Shape) {
            fx.text_fx = scan_text_fx(fx_events, ctx.palette, ctx.clr_map);
            fx.fill_ext = scan_sp_fill_ext(fx_events, ctx, &mut acc.total_img_b)?;
            scan_wordart_parity(fx_events, ctx, &mut acc.total_img_b, &mut fx.text_fx)?;
            match &acc.els[idx] {
                SlideElement::TextBox {
                    font_size_pt,
                    bold,
                    italic,
                    underline,
                    align,
                    color,
                    ..
                }
                | SlideElement::Shape {
                    font_size_pt,
                    bold,
                    italic,
                    underline,
                    align,
                    color,
                    ..
                } => {
                    fx.paragraphs = scan_rich_paragraphs(
                        fx_events,
                        ctx.palette,
                        ctx.clr_map,
                        *font_size_pt,
                        (*bold, *italic, *underline),
                        *align,
                        color.as_deref(),
                        fx.font.as_deref(),
                        fx.east_font.as_deref(),
                        fx.para.as_ref(),
                    );
                }
                _ => {}
            }
        }
        fx.math = equation;
        match kind {
            FxKind::None => {
                fx = ElementFx::default();
                if let SlideElement::Table { rows, .. } = &acc.els[idx] {
                    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
                    fx.spans = scan_spans(sub, &DRAWINGML, rows.len(), cols);
                }
            }
            FxKind::Shape => {
                fx.outline = None;
                (fx.crop, fx.src_pad) = (None, None);
            }
            FxKind::Overlay => {
                fx.outline = scan.line;
                (fx.crop, fx.src_pad) = (None, None);
            }
            FxKind::Picture => {
                fx.outline = scan.line;
                fx.para = None;
                fx.media = clip;
                if let Some((st, end)) = read_pic_trim(fx_events) {
                    fx.media_opts = Some(crate::rich_slide_ext::MediaPlaybackOpts {
                        trim_start_ms: st,
                        trim_end_ms: end,
                        ..crate::rich_slide_ext::MediaPlaybackOpts::default()
                    });
                }
            }
        }
        // The `hidden` and `alt` fields of the object apply across every kind (tables and charts keep no other effect).
        fx.hidden = hidden;
        fx.alt = alt;
        if !fx.is_default() {
            acc.x.fx.push((idx, fx));
        }
        if let Some(spid) = scan.spid {
            acc.x.spids.insert(spid, Member::El(idx));
        }
        acc.x.members.push(Member::El(idx));
    }
    Ok(())
}

/// Which effects an element kind keeps: its stroke is on the element for shapes, in the overlay for text
/// boxes and pictures; tables and charts take none.
enum FxKind {
    None,
    Shape,
    Overlay,
    Picture,
}

fn el_fx_kind(el: &SlideElement) -> FxKind {
    match el {
        SlideElement::Shape { .. } => FxKind::Shape,
        SlideElement::TextBox { .. } => FxKind::Overlay,
        SlideElement::Image { .. } => FxKind::Picture,
        SlideElement::Table { .. } | SlideElement::Chart { .. } => FxKind::None,
    }
}

pub(super) fn walk_grp_sp(
    events: &[XmlEvent<'_>],
    depth: usize,
    groups: &mut Vec<GroupFrame>,
    ctx: &mut SlideCtx<'_>,
    acc: &mut SlideAccum,
) -> Result<(), EasyOfficeError> {
    if depth > MAX_GROUP_DEPTH {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "PPTX 그룹 중첩 깊이({depth})가 상한({MAX_GROUP_DEPTH})을 초과했습니다."
        )));
    }
    if events.len() < 2 {
        return Ok(());
    }
    let inner = &events[1..events.len() - 1];
    let mut children: Vec<(&str, usize, usize)> = Vec::new();
    let (mut rel_d, mut c_start, mut c_name) = (0usize, 0usize, "");
    let mut frame = None;

    for (idx, ev) in inner.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, .. } => {
                if rel_d == 0 {
                    c_start = idx;
                    c_name = loc(name);
                }
                rel_d += 1;
            }
            XmlEvent::End(_) => {
                rel_d = rel_d.saturating_sub(1);
                if rel_d == 0 {
                    if c_name == "grpSpPr" && frame.is_none() {
                        frame = Some(parse_grp_frame(&inner[c_start..=idx])?);
                    } else if matches!(
                        c_name,
                        "sp" | "pic" | "graphicFrame" | "cxnSp" | "grpSp" | "AlternateContent"
                    ) {
                        children.push((c_name, c_start, idx));
                    }
                }
            }
            XmlEvent::Text(_) => {}
        }
    }

    let frame = frame.unwrap_or_default();
    let (first_el, mark) = (acc.els.len(), acc.x.members.len());
    groups.push(frame);
    let res = (|| -> Result<(), EasyOfficeError> {
        for (kind, s, e) in children {
            let sub = &inner[s..=e];
            if kind == "grpSp" {
                walk_grp_sp(sub, depth + 1, groups, ctx, acc)?;
            } else {
                dispatch_shape_subtree(kind, sub, ctx, groups, acc)?;
            }
        }
        Ok(())
    })();
    groups.pop();
    res?;
    let mut bounds = SlideBox {
        x: frame.gx,
        y: frame.gy,
        w: frame.gw,
        h: frame.gh,
    };
    for outer in groups.iter().rev() {
        bounds = outer.apply(bounds);
    }
    let bounds = bounds.scaled(ctx.sx, ctx.sy);
    transform_group(
        &mut acc.els,
        &mut acc.x.fx,
        first_el,
        (bounds.x + bounds.w / 2.0, bounds.y + bounds.h / 2.0),
        (frame.rot_deg, frame.flip_h, frame.flip_v),
    );
    let members: Vec<Member> = acc.x.members.drain(mark..).collect();
    if members.len() < 2 {
        acc.x.members.extend(members);
        return Ok(());
    }
    let (mut name, mut spid) = (None, None);
    if let Some(XmlEvent::Start { attrs, .. }) = events
        .iter()
        .find(|e| matches!(e, XmlEvent::Start { name, .. } if loc(name) == "cNvPr"))
    {
        name = attr(attrs, "name").map(|s| s.into_owned());
        spid = attr(attrs, "id").map(|s| s.into_owned());
    }
    acc.x.groups.push(PendingGroup { name, members });
    let member = Member::Group(acc.x.groups.len() - 1);
    if let Some(spid) = spid {
        acc.x.spids.insert(spid, member);
    }
    acc.x.members.push(member);
    Ok(())
}
