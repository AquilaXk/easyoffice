//! Slide master text defaults (`p:txStyles`) and master canvas objects (`slideMaster1.xml`)
//! writer & reader (`PD-427`).
//!
//! Reuse (구현 원칙 3단계):
//! (1) No permissive Rust crate reads/writes PresentationML master shape trees and `p:txStyles`;
//! (2) reuses existing `pptx_shape_read::parse_sp`, `parse_xfrm`, `MediaParts`, `XmlReader`, and
//!     `DecodeBudget`; (3) clean-room ECMA-376-1 §19.3.1.42 (`p:sldMaster`) with Fail-Closed caps.

use std::collections::HashMap;
use std::fmt::Write;

use crate::decode_budget::DecodeBudget;
use crate::pptx_master::build_slide_master_xml;
use crate::pptx_rich_read::{loc, parse_cnvpr, parse_xfrm, SlideCtx};
use crate::pptx_shape_read::{parse_sp, ParsedSp};
use crate::pptx_theme_color::{PptxClrMap, PptxThemePalette};
use crate::rich_document::normalize_hex_color;
use crate::rich_image_writers::MediaParts;
use crate::rich_slide::{
    pt_to_emu, pt_to_signed_emu, SlideElement, SlideMasterLayout, MAX_SLIDE_TOTAL_IMAGE_BYTES,
};
use crate::rich_slide_ext::{
    hex6, DeckSettings, MasterTextDefaults, DEFAULT_MASTER_BODY_PT, DEFAULT_MASTER_TITLE_PT,
    MAX_MASTER_ELEMENTS,
};
use crate::rich_slide_media::ClipReads;
use crate::rtf_xml_helpers::{extract_attr, extract_tag_bodies};
use crate::xml_stream::{attr, XmlEvent, XmlReader};
use crate::{EasyOfficeError, RichImage, XmlSanitizer, ZipArchiveEntry};

const MAX_MASTER_XML_EVENTS: usize = 65_536;

/// Builds `(slideMaster1.xml, slideMaster1.xml.rels)` with all layouts, theme, defaults, and master elements.
pub(crate) fn build_master_part(
    emu_w: u64,
    emu_h: u64,
    settings: &DeckSettings,
    media: &mut MediaParts,
) -> (String, Vec<(String, &'static str, String)>) {
    let mut layout_id_entries = String::new();
    let mut master_rels: Vec<(String, &'static str, String)> = Vec::new();
    for layout in SlideMasterLayout::ALL {
        let k = layout.layout_index();
        let _ = write!(
            layout_id_entries,
            "<p:sldLayoutId id=\"{}\" r:id=\"rId{k}\"/>",
            2_147_483_648u64 + k as u64
        );
        master_rels.push((
            format!("rId{k}"),
            "slideLayout",
            format!("../slideLayouts/slideLayout{k}.xml"),
        ));
    }
    master_rels.push((
        format!("rId{}", SlideMasterLayout::THEME_REL_INDEX),
        "theme",
        "../theme/theme1.xml".into(),
    ));
    let mut next_rel = SlideMasterLayout::THEME_REL_INDEX + 1;
    let extra = write_master_elements_xml(
        &settings.master_elements,
        media,
        &mut master_rels,
        &mut next_rel,
    );
    let xml = build_slide_master_xml(
        emu_w,
        emu_h,
        &layout_id_entries,
        &extra,
        settings.master_defaults.as_ref(),
    );
    (xml, master_rels)
}

/// Builds `<p:txStyles>` for `slideMaster1.xml`, applying custom title/body size & color if provided.
pub(crate) fn master_tx_styles_xml(defaults: Option<&MasterTextDefaults>) -> String {
    let title_sz = defaults
        .map_or(DEFAULT_MASTER_TITLE_PT, |d| d.title_size_pt)
        .clamp(6.0, 144.0);
    let body_sz = defaults
        .map_or(DEFAULT_MASTER_BODY_PT, |d| d.body_size_pt)
        .clamp(6.0, 144.0);
    let title_fill = match defaults.and_then(|d| d.title_color.as_deref()) {
        Some(c) => format!(
            "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
            hex6(c)
        ),
        None => "<a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill>".to_string(),
    };
    let body_fill = match defaults.and_then(|d| d.body_color.as_deref()) {
        Some(c) => format!(
            "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
            hex6(c)
        ),
        None => "<a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill>".to_string(),
    };
    format!(
        concat!(
            "<p:txStyles>",
            "<p:titleStyle><a:lvl1pPr algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" latinLnBrk=\"0\" hangingPunct=\"1\">",
            "<a:defRPr lang=\"ko-KR\" altLang=\"en-US\" sz=\"{ts}\" kern=\"1200\">{tf}",
            "<a:latin typeface=\"+mj-lt\"/><a:ea typeface=\"+mj-ea\"/><a:cs typeface=\"+mj-cs\"/></a:defRPr></a:lvl1pPr></p:titleStyle>",
            "<p:bodyStyle><a:lvl1pPr marL=\"342900\" indent=\"-342900\" algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" latinLnBrk=\"0\" hangingPunct=\"1\">",
            "<a:buFont typeface=\"맑은 고딕\" pitchFamily=\"34\" charset=\"-127\"/><a:buChar char=\"•\"/>",
            "<a:defRPr lang=\"ko-KR\" altLang=\"en-US\" sz=\"{bs}\" kern=\"1200\">{bf}",
            "<a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl1pPr></p:bodyStyle>",
            "<p:otherStyle><a:defPPr><a:defRPr lang=\"ko-KR\"/></a:defPPr>",
            "<a:lvl1pPr marL=\"0\" algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" latinLnBrk=\"0\" hangingPunct=\"1\">",
            "<a:defRPr lang=\"ko-KR\" altLang=\"en-US\" sz=\"1800\" kern=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill>",
            "<a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl1pPr></p:otherStyle>",
            "</p:txStyles>"
        ),
        ts = (title_sz * 100.0).round() as u32,
        tf = title_fill,
        bs = (body_sz * 100.0).round() as u32,
        bf = body_fill,
    )
}

/// Emits non-placeholder master elements into `slideMaster1.xml`'s `<p:spTree>`.
pub(crate) fn write_master_elements_xml(
    elements: &[SlideElement],
    media: &mut MediaParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) -> String {
    let mut xml = String::new();
    let mut sid = 10usize;
    for el in elements.iter().take(MAX_MASTER_ELEMENTS) {
        let r = el.rect();
        let (x, y, cx, cy) = (
            pt_to_signed_emu(r.x),
            pt_to_signed_emu(r.y),
            pt_to_emu(r.w),
            pt_to_emu(r.h),
        );
        match el {
            SlideElement::TextBox {
                id,
                text,
                font_size_pt,
                bold,
                italic,
                underline,
                align,
                color,
                fill,
                ..
            } => {
                let sz = (*font_size_pt * 100.0).round() as u32;
                let fill_xml = fill.as_deref().map_or_else(
                    || "<a:noFill/>".to_string(),
                    |c| {
                        format!(
                            "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
                            hex6(c)
                        )
                    },
                );
                let clr_xml = color.as_deref().map_or_else(String::new, |c| {
                    format!(
                        "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
                        hex6(c)
                    )
                });
                let _ = write!(
                    xml,
                    "<p:sp><p:nvSpPr><p:cNvPr id=\"{sid}\" name=\"{}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr>\
                     <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                     <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{fill_xml}</p:spPr>\
                     <p:txBody><a:bodyPr wrap=\"square\"/><a:lstStyle/>",
                    XmlSanitizer::escape(id),
                );
                let u = if *underline { "sng" } else { "none" };
                for line in text.split('\n') {
                    let _ = write!(
                        xml,
                        "<a:p><a:pPr algn=\"{}\"/><a:r><a:rPr lang=\"ko-KR\" sz=\"{sz}\" b=\"{}\" i=\"{}\" u=\"{u}\" dirty=\"0\">{clr_xml}\
                         <a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/></a:rPr><a:t>{}</a:t></a:r></a:p>",
                        align.ooxml_algn(),
                        u8::from(*bold),
                        u8::from(*italic),
                        XmlSanitizer::escape(line),
                    );
                }
                xml.push_str("</p:txBody></p:sp>");
                sid += 1;
            }
            SlideElement::Shape {
                id,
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
                ..
            } => {
                let sz = (*font_size_pt * 100.0).round() as u32;
                let fill_xml = fill.as_deref().map_or_else(
                    || "<a:noFill/>".to_string(),
                    |c| {
                        format!(
                            "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
                            hex6(c)
                        )
                    },
                );
                let ln_xml = stroke.as_deref().map_or_else(
                    || "<a:ln><a:noFill/></a:ln>".to_string(),
                    |c| {
                        format!(
                            "<a:ln w=\"{}\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill></a:ln>",
                            pt_to_emu(*stroke_width_pt),
                            hex6(c)
                        )
                    },
                );
                let clr_xml = color.as_deref().map_or_else(String::new, |c| {
                    format!(
                        "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
                        hex6(c)
                    )
                });
                let u = if *underline { "sng" } else { "none" };
                let _ = write!(
                    xml,
                    "<p:sp><p:nvSpPr><p:cNvPr id=\"{sid}\" name=\"{}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>\
                     <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                     <a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>{fill_xml}{ln_xml}</p:spPr>\
                     <p:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/>",
                    XmlSanitizer::escape(id),
                    shape_type.ooxml_prst(),
                );
                for line in text.split('\n') {
                    let _ = write!(
                        xml,
                        "<a:p><a:pPr algn=\"{}\"/><a:r><a:rPr lang=\"ko-KR\" sz=\"{sz}\" b=\"{}\" i=\"{}\" u=\"{u}\" dirty=\"0\">{clr_xml}\
                         <a:latin typeface=\"+mn-lt\"/><a:ea typeface=\"+mn-ea\"/></a:rPr><a:t>{}</a:t></a:r></a:p>",
                        align.ooxml_algn(),
                        u8::from(*bold),
                        u8::from(*italic),
                        XmlSanitizer::escape(line),
                    );
                }
                xml.push_str("</p:txBody></p:sp>");
                sid += 1;
            }
            SlideElement::Image { id, image, alt, .. } => {
                let mref = media.add("ppt/media", image);
                let rid = format!("rId{}", *next_rel);
                *next_rel += 1;
                rels.push((
                    rid.clone(),
                    "image",
                    format!(
                        "../{}",
                        mref.path.strip_prefix("ppt/").unwrap_or(&mref.path)
                    ),
                ));
                let _ = write!(
                    xml,
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"{sid}\" name=\"{}\" descr=\"{}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
                     <p:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>\
                     <p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                     <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                    XmlSanitizer::escape(id),
                    XmlSanitizer::escape(alt),
                );
                sid += 1;
            }
            SlideElement::Table { .. } | SlideElement::Chart { .. } => {}
        }
    }
    xml
}

/// Parses `<p:txStyles>` title/body size & color from `slideMaster1.xml`.
pub(crate) fn read_master_defaults(master_xml: &str) -> Option<MasterTextDefaults> {
    let tx_styles = extract_tag_bodies(master_xml, "p:txStyles")
        .into_iter()
        .next()?;
    let parse_style = |tag: &str, def_pt: f64| -> (f64, Option<String>) {
        let Some(body) = extract_tag_bodies(tx_styles, tag).into_iter().next() else {
            return (def_pt, None);
        };
        let sz = extract_attr(body, "<a:defRPr", "sz")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .map(|v| (v / 100.0).clamp(6.0, 144.0))
            .unwrap_or(def_pt);
        let color = extract_attr(body, "<a:srgbClr", "val").and_then(normalize_hex_color);
        (sz, color)
    };
    let (title_size_pt, title_color) = parse_style("p:titleStyle", DEFAULT_MASTER_TITLE_PT);
    let (body_size_pt, body_color) = parse_style("p:bodyStyle", DEFAULT_MASTER_BODY_PT);
    let out = MasterTextDefaults {
        title_size_pt,
        title_color,
        body_size_pt,
        body_color,
    };
    (!out.is_default()).then_some(out)
}

/// Parses non-placeholder shapes, text boxes, and images from `slideMaster1.xml`.
#[expect(
    clippy::too_many_arguments,
    reason = "slide master reader threads XML, rels, ZIP map, scale factors, theme palette, image cache, and budget"
)]
pub(crate) fn read_master_elements(
    master_xml: &str,
    master_rels: &HashMap<String, String>,
    map: &HashMap<&str, &ZipArchiveEntry>,
    sx: f64,
    sy: f64,
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
    total_img_b: &mut usize,
    cache: &mut HashMap<String, RichImage>,
    budget: &mut DecodeBudget,
) -> Result<Vec<SlideElement>, EasyOfficeError> {
    let mut reader = XmlReader::with_budget(master_xml, MAX_MASTER_XML_EVENTS);
    let mut events = Vec::new();
    while let Some(ev) = reader.next_event()? {
        events.push(ev);
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < events.len() {
        let XmlEvent::Start { name, .. } = &events[i] else {
            i += 1;
            continue;
        };
        let ln = loc(name);
        if ln == "sp" || ln == "pic" {
            let start = i;
            let mut depth = 1usize;
            i += 1;
            while i < events.len() && depth > 0 {
                match &events[i] {
                    XmlEvent::Start { .. } => depth += 1,
                    XmlEvent::End(_) => depth -= 1,
                    XmlEvent::Text(_) => {}
                }
                i += 1;
            }
            let slice = &events[start..i];
            if slice
                .iter()
                .any(|e| matches!(e, XmlEvent::Start { name, .. } if loc(name) == "ph"))
            {
                continue;
            }
            if out.len() >= MAX_MASTER_ELEMENTS {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "슬라이드 마스터 개체 수가 상한({MAX_MASTER_ELEMENTS})을 초과했습니다."
                )));
            }
            if ln == "sp" {
                let mut clips = ClipReads::default();
                let ctx = SlideCtx {
                    sx,
                    sy,
                    rels: master_rels,
                    slides: &[],
                    map,
                    cache,
                    clips: &mut clips,
                    budget,
                    palette,
                    clr_map,
                };
                let fid = format!("master-el-{}", out.len() + 1);
                if let ParsedSp::Element(el) = parse_sp(slice, &fid, &ctx, &[])? {
                    out.push(el);
                }
            } else if let Some(el) = parse_master_pic(
                slice,
                out.len() + 1,
                sx,
                sy,
                master_rels,
                map,
                total_img_b,
                cache,
                budget,
            )? {
                out.push(el);
            }
        } else {
            i += 1;
        }
    }
    Ok(out)
}

#[expect(
    clippy::too_many_arguments,
    reason = "slide master picture parser threads XML events, scale factors, rels, ZIP map, image cache, and budget"
)]
fn parse_master_pic(
    events: &[XmlEvent<'_>],
    seq: usize,
    sx: f64,
    sy: f64,
    rels: &HashMap<String, String>,
    map: &HashMap<&str, &ZipArchiveEntry>,
    total_img_b: &mut usize,
    cache: &mut HashMap<String, RichImage>,
    budget: &mut DecodeBudget,
) -> Result<Option<SlideElement>, EasyOfficeError> {
    let mut id = format!("master-pic-{seq}");
    let mut alt = String::new();
    let mut rid = None::<String>;
    for ev in events {
        if let XmlEvent::Start { name, attrs } = ev {
            match loc(name) {
                "cNvPr" => parse_cnvpr(attrs, &mut id, Some(&mut alt)),
                "blip" => {
                    if rid.is_none() {
                        rid = attr(attrs, "r:embed")
                            .or_else(|| attr(attrs, "embed"))
                            .map(|s| s.into_owned());
                    }
                }
                _ => {}
            }
        }
    }
    let Some(rid) = rid else { return Ok(None) };
    let Some(rect) = parse_xfrm(events, false, sx, sy, &[])? else {
        return Ok(None);
    };
    let Some(path) = rels.get(&rid) else {
        return Ok(None);
    };
    let Some(entry) = map.get(path.as_str()) else {
        return Ok(None);
    };
    budget.charge(entry.data.len(), "PPTX 마스터 그림")?;
    let image = if let Some(existing) = cache.get(path) {
        existing.clone()
    } else {
        *total_img_b = total_img_b.saturating_add(entry.data.len());
        if *total_img_b > MAX_SLIDE_TOTAL_IMAGE_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "슬라이드 전체 이미지 크기가 상한(128 MiB)을 초과했습니다.".to_string(),
            ));
        }
        let img = RichImage::new(entry.data.clone(), &alt)?;
        cache.insert(path.clone(), img.clone());
        img
    };
    Ok(Some(SlideElement::Image {
        id,
        rect,
        image,
        alt,
    }))
}
