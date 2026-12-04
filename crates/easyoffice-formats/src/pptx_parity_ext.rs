//! PresentationML writers and readers for slide parity extensions (`PD-427` / `PD-428`):
//! - Element gradient/picture fills (`a:gradFill`, `a:blipFill`)
//! - WordArt gradient/picture fills and 3D extrusion (`a:sp3d`)
//! - Per-paragraph / per-run rich slide text and outline indentation levels (`lvl="0..4"`)
//! - Media playback & trim options (`p:cMediaNode`, `p14:trim`)
//! - Animation sound effects (`p:stSnd` / `p:snd`)
//!
//! Reuse (구현 원칙 3단계):
//! (1) No maintained permissive Rust crate handles these PresentationML sub-trees;
//! (2) reuses `XmlEvent`, `ColorSpecBuilder`, `MediaParts`, `ClipParts`, `RichImage`, `MediaClip`;
//! (3) clean-room ECMA-376-1 (§§19.5, 20.1.8, 21.1.2) and `[MS-PPOINT]` `p14:trim` with Fail-Closed caps.

use std::collections::HashMap;
use std::fmt::Write;

use crate::pptx_ext_write::{ppr_xml, run_effects, run_outline};
use crate::pptx_master::PlaceholderSpec;
use crate::pptx_media::ClipRefs;
use crate::pptx_rich_read::{loc, resolve_rel_entry, SlideCtx};
use crate::pptx_theme_color::{ColorSpecBuilder, PptxClrMap, PptxThemePalette};
use crate::rich_image_writers::MediaParts;
use crate::rich_slide::{emu_to_pt, pt_to_emu, SlideTextAlign, MAX_SLIDE_TOTAL_IMAGE_BYTES};
use crate::rich_slide_ext::{
    clean_face, hex6, ElementFx, MediaPlaybackOpts, SlideAnimSound, SlideBullet, SlideElementFill,
    SlideNumberStyle, SlideParaFmt, SlideRichParagraph, SlideTextRun, TextEffects,
    MAX_LINE_SPACING_PCT, MAX_MEDIA_TRIM_MS, MAX_PARA_SPACE_PT, MAX_SLIDE_OUTLINE_LEVEL,
    MAX_SLIDE_RICH_PARAS, MAX_SLIDE_RUNS_PER_PARA, MAX_SPACING_CPT, MAX_TEXT_EXTRUSION_PT,
    MIN_LINE_SPACING_PCT,
};
use crate::rich_slide_media::{ClipParts, MediaClip, MediaFormat, MediaKind};
use crate::xml_stream::{attr, XmlEvent};
use crate::{EasyOfficeError, RichImage, XmlSanitizer};

const ANGLE_UNIT: f64 = 60_000.0;
const P14_MEDIA_EXT_URI: &str = "{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}";
const P14_NS: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const AUDIO_REL: &str = "audio";

fn write_fill_ext(
    out: &mut String,
    fill: &SlideElementFill,
    media: &mut MediaParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) {
    match fill {
        SlideElementFill::Gradient {
            from,
            to,
            angle_deg,
        } => {
            let ang = u64::from(*angle_deg % 360) * 60_000;
            let _ = write!(
                out,
                "<a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"{}\"/></a:gs><a:gs pos=\"100000\"><a:srgbClr val=\"{}\"/></a:gs></a:gsLst><a:lin ang=\"{ang}\" scaled=\"1\"/></a:gradFill>",
                hex6(from),
                hex6(to)
            );
        }
        SlideElementFill::Picture(img) => {
            let mref = media.add("ppt/media", img);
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
                out,
                "<a:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"
            );
        }
    }
}

/// Writes shape/textbox fill (`a:gradFill`, `a:blipFill`, `a:solidFill`, or `a:noFill`).
pub(crate) fn write_element_fill(
    out: &mut String,
    solid: Option<&str>,
    fx: Option<&ElementFx>,
    media: &mut MediaParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) {
    if let Some(fill_ext) = fx.and_then(|f| f.fill_ext.as_ref()) {
        write_fill_ext(out, fill_ext, media, rels, next_rel);
        return;
    }
    match solid {
        Some(h) => {
            let _ = write!(
                out,
                "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
                hex6(h)
            );
        }
        None => out.push_str("<a:noFill/>"),
    }
}

/// Writes run fill (WordArt gradient/picture fill or solid run color).
pub(crate) fn run_fill_xml(
    solid: Option<&str>,
    fx: Option<&ElementFx>,
    media: &mut MediaParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) -> String {
    if let Some(fill) = fx
        .and_then(|f| f.text_fx.as_ref())
        .and_then(|t| t.fill.as_ref())
    {
        let mut s = String::new();
        write_fill_ext(&mut s, fill, media, rels, next_rel);
        return s;
    }
    solid
        .map(|h| {
            format!(
                "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>",
                hex6(h)
            )
        })
        .unwrap_or_default()
}

/// Writes `<a:sp3d>` extrusion XML inside `<a:bodyPr>` when WordArt 3D depth is set.
pub(crate) fn body_pr_3d_xml(fx: Option<&ElementFx>) -> String {
    match fx
        .and_then(|f| f.text_fx.as_ref())
        .and_then(|t| t.extrusion_pt)
    {
        Some(pt) if pt > 0.0 => format!("<a:sp3d extrusionH=\"{}\"/>", pt_to_emu(pt)),
        _ => String::new(),
    }
}

/// Writes rich paragraphs (`ElementFx::paragraphs`) with per-paragraph levels/formatting and per-run styling.
#[expect(
    clippy::too_many_arguments,
    reason = "rich paragraph XML writer threads output buffer, default run and paragraph styles, media parts, and rels"
)]
pub(crate) fn write_rich_paragraphs(
    out: &mut String,
    paragraphs: &[SlideRichParagraph],
    default_pt: f64,
    default_biu: (bool, bool, bool),
    default_align: SlideTextAlign,
    default_color: Option<&str>,
    fx: Option<&ElementFx>,
    default_para: Option<&SlideParaFmt>,
    media: &mut MediaParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) {
    let outline = run_outline(fx);
    let effects = run_effects(fx);
    let default_latin = fx.and_then(|f| f.font.as_deref()).unwrap_or("+mn-lt");
    let default_east = fx.and_then(|f| f.east_font.as_deref()).unwrap_or("+mn-ea");
    for para in paragraphs {
        let align = para.align.unwrap_or(default_align);
        let p_fmt = para.para.as_ref().or(default_para);
        let mut ppr = ppr_xml(align, p_fmt);
        if para.level > 0 {
            let lvl = para.level.min(MAX_SLIDE_OUTLINE_LEVEL);
            if let Some(pos) = ppr.find("<a:pPr") {
                ppr.insert_str(pos + 6, &format!(" lvl=\"{lvl}\""));
            }
        }
        let _ = write!(out, "<a:p>{ppr}");
        if para.runs.is_empty() {
            out.push_str("<a:endParaRPr lang=\"ko-KR\" dirty=\"0\"/>");
        } else {
            for run in &para.runs {
                let sz = (run.font_size_pt.unwrap_or(default_pt) * 100.0).round() as u32;
                let b = u8::from(run.bold.unwrap_or(default_biu.0));
                let i = u8::from(run.italic.unwrap_or(default_biu.1));
                let u = if run.underline.unwrap_or(default_biu.2) {
                    "sng"
                } else {
                    "none"
                };
                let fill = run_fill_xml(
                    run.color.as_deref().or(default_color),
                    fx,
                    media,
                    rels,
                    next_rel,
                );
                let latin = XmlSanitizer::escape(run.font.as_deref().unwrap_or(default_latin));
                let east = XmlSanitizer::escape(run.east_font.as_deref().unwrap_or(default_east));
                let chars = char_attrs(
                    run.strike.unwrap_or(fx.is_some_and(|f| f.strike)),
                    run.spacing_cpt.or(fx.and_then(|f| f.spacing_cpt)),
                );
                let _ = write!(
                    out,
                    "<a:r><a:rPr lang=\"ko-KR\" sz=\"{sz}\" b=\"{b}\" i=\"{i}\" u=\"{u}\"{chars} dirty=\"0\">\
                     {outline}{fill}{effects}<a:latin typeface=\"{latin}\"/><a:ea typeface=\"{east}\"/></a:rPr>\
                     <a:t>{}</a:t></a:r>",
                    XmlSanitizer::escape(&run.text),
                );
            }
        }
        out.push_str("</a:p>");
    }
}

/// `strike` and `spc` attributes of an `a:rPr` (empty for no strikethrough and no spacing), PD-443.
pub(crate) fn char_attrs(strike: bool, spacing_cpt: Option<i32>) -> String {
    let mut attrs = String::new();
    if strike {
        attrs.push_str(" strike=\"sngStrike\"");
    }
    if let Some(v) = spacing_cpt.filter(|v| *v != 0) {
        let _ = write!(
            attrs,
            " spc=\"{}\"",
            v.clamp(-MAX_SPACING_CPT, MAX_SPACING_CPT)
        );
    }
    attrs
}

/// Writes body placeholder paragraphs with optional outline indentation levels (`0..=4`).
pub(crate) fn write_body_placeholder_levels(
    out: &mut String,
    sid: usize,
    spec: &PlaceholderSpec,
    lines: &[&str],
    levels: &[u8],
) {
    let emu = spec.emu;
    let _ = write!(
        out,
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{sid}\" name=\"{}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr>\
         <p:nvPr>{}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>\
         </p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>",
        spec.name, spec.ph_xml, emu.x, emu.y, emu.cx, emu.cy
    );
    for (idx, line) in lines.iter().enumerate() {
        let lvl = levels
            .get(idx)
            .copied()
            .unwrap_or(0)
            .min(MAX_SLIDE_OUTLINE_LEVEL);
        let ppr = if lvl > 0 {
            format!("<a:pPr lvl=\"{lvl}\"/>")
        } else {
            String::new()
        };
        let _ = write!(
            out,
            "<a:p>{ppr}<a:r><a:rPr lang=\"ko-KR\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>",
            XmlSanitizer::escape(line)
        );
    }
    if lines.is_empty() {
        out.push_str("<a:p/>");
    }
    out.push_str("</p:txBody></p:sp>");
}

/// Reads paragraph `lvl` attributes (`0..=4`) from a body placeholder shape's events.
pub(crate) fn read_placeholder_levels(events: &[XmlEvent<'_>]) -> Vec<u8> {
    let mut levels = Vec::new();
    let mut in_p = false;
    let mut cur_lvl = 0u8;
    let mut has_text = false;
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => match loc(name) {
                "p" => {
                    in_p = true;
                    cur_lvl = 0;
                    has_text = false;
                }
                "pPr" if in_p => {
                    if let Some(v) = attr(attrs, "lvl").and_then(|s| s.trim().parse::<u8>().ok()) {
                        cur_lvl = v.min(MAX_SLIDE_OUTLINE_LEVEL);
                    }
                }
                _ => {}
            },
            XmlEvent::Text(t) if in_p && !t.is_empty() => has_text = true,
            XmlEvent::End(name) if loc(name) == "p" => {
                if has_text {
                    levels.push(cur_lvl);
                }
                in_p = false;
            }
            _ => {}
        }
    }
    levels
}

/// Media `p:nvPr` with optional `<p14:trim st="..." end="..."/>`.
pub(crate) fn media_nvpr_with_opts(
    kind: MediaKind,
    refs: &ClipRefs,
    opts: Option<&MediaPlaybackOpts>,
) -> String {
    let tag = match kind {
        MediaKind::Video => "a:videoFile",
        MediaKind::Audio => "a:audioFile",
    };
    let trim_xml = match opts {
        Some(o) if o.trim_start_ms > 0 || o.trim_end_ms.is_some() => {
            let mut t = String::from("<p14:trim");
            if o.trim_start_ms > 0 {
                let _ = write!(t, " st=\"{}\"", o.trim_start_ms);
            }
            if let Some(end) = o.trim_end_ms {
                let _ = write!(t, " end=\"{end}\"");
            }
            t.push_str("/>");
            t
        }
        _ => String::new(),
    };
    let inner = if trim_xml.is_empty() {
        format!(
            "<p14:media xmlns:p14=\"{P14_NS}\" r:embed=\"{}\"/>",
            refs.embed
        )
    } else {
        format!(
            "<p14:media xmlns:p14=\"{P14_NS}\" r:embed=\"{}\">{trim_xml}</p14:media>",
            refs.embed
        )
    };
    format!(
        "<p:nvPr><{tag} r:link=\"{}\"/><p:extLst><p:ext uri=\"{P14_MEDIA_EXT_URI}\">{inner}</p:ext></p:extLst></p:nvPr>",
        refs.link
    )
}

/// Media `p:video`/`p:audio` timing node carrying volume, mute, loop, auto-play, and hide-during-show.
pub(crate) fn media_timing_with_opts(
    out: &mut String,
    cond_id: usize,
    spid: usize,
    kind: MediaKind,
    opts: Option<&MediaPlaybackOpts>,
) {
    let tag = match kind {
        MediaKind::Video => "p:video",
        MediaKind::Audio => "p:audio",
    };
    let o = opts.cloned().unwrap_or_default();
    let vol = u32::from(o.volume_pct) * 1_000;
    let mute = if o.volume_pct == 0 { " mute=\"1\"" } else { "" };
    let show_stopped = if o.hide_during_show { "0" } else { "1" };
    let repeat = if o.loop_playback {
        " repeatCount=\"indefinite\""
    } else {
        ""
    };
    let start_delay = if o.auto_play { "0" } else { "indefinite" };
    let _ = write!(
        out,
        "<{tag}><p:cMediaNode vol=\"{vol}\"{mute} showWhenStopped=\"{show_stopped}\"><p:cTn id=\"{cond_id}\" fill=\"hold\" display=\"0\"{repeat}><p:stCondLst><p:cond delay=\"{start_delay}\"/></p:stCondLst><p:endCondLst><p:cond evt=\"onStopAudio\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:endCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"{spid}\"/></p:tgtEl></p:cMediaNode></{tag}>"
    );
}

/// Minimal valid 48-byte RIFF/WAVE cue clip used when an animation names a built-in sound preset.
fn preset_wav_clip() -> MediaClip {
    let mut buf = Vec::with_capacity(48);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&8000u32.to_le_bytes()); // 8 kHz
    buf.extend_from_slice(&16000u32.to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&4u32.to_le_bytes());
    buf.extend_from_slice(&[0u8; 4]);
    MediaClip::new(buf, MediaFormat::Wav).expect("valid preset wav")
}

/// Emits `<p:stSnd><p:snd r:embed="..." name="..."/></p:stSnd>` inside an animation's `<p:cTn>`.
pub(crate) fn write_anim_sound(
    out: &mut String,
    sound: &SlideAnimSound,
    clips: &mut ClipParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) {
    let owned_clip;
    let clip = match &sound.audio {
        Some(c) => c,
        None => {
            owned_clip = preset_wav_clip();
            &owned_clip
        }
    };
    let path = clips.add(clip);
    let rid = format!("rId{}", *next_rel);
    *next_rel += 1;
    rels.push((
        rid.clone(),
        AUDIO_REL,
        format!("../{}", path.strip_prefix("ppt/").unwrap_or(&path)),
    ));
    let _ = write!(
        out,
        "<p:stSnd><p:snd r:embed=\"{rid}\" name=\"{}\"/></p:stSnd>",
        XmlSanitizer::escape(&sound.name)
    );
}

fn color_at_ev(
    events: &[XmlEvent<'_>],
    at: usize,
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
) -> Option<String> {
    let XmlEvent::Start { name, attrs } = events.get(at)? else {
        return None;
    };
    let mut b = ColorSpecBuilder::from_start(loc(name), attrs)?;
    let mut depth = 1usize;
    for ev in &events[at + 1..] {
        match ev {
            XmlEvent::Start { name, attrs } => {
                depth += 1;
                b.push_transform(loc(name), attrs);
            }
            XmlEvent::End(_) => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    b.finish()?.resolve_hex(palette, clr_map, None)
}

fn is_clr(tag: &str) -> bool {
    matches!(tag, "srgbClr" | "schemeClr" | "sysClr" | "prstClr")
}

fn load_image_rel(
    rid: &str,
    ctx: &mut SlideCtx<'_>,
    total_img_b: &mut usize,
) -> Result<Option<RichImage>, EasyOfficeError> {
    let Ok((path, entry)) = resolve_rel_entry(rid, "그림 채우기", ctx) else {
        return Ok(None);
    };
    if let Some(cached) = ctx.cache.get(path) {
        return Ok(Some(cached.clone()));
    }
    ctx.budget.charge(entry.data.len(), "PPTX 그림 채우기")?;
    *total_img_b = total_img_b.saturating_add(entry.data.len());
    if *total_img_b > MAX_SLIDE_TOTAL_IMAGE_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "슬라이드 전체 이미지 크기가 상한(128 MiB)을 초과했습니다.".to_string(),
        ));
    }
    let img = RichImage::new(entry.data.clone(), "")?;
    ctx.cache.insert(path.to_string(), img.clone());
    Ok(Some(img))
}

fn scan_fill_in_scope(
    events: &[XmlEvent<'_>],
    scope_parent: &str,
    ctx: &mut SlideCtx<'_>,
    total_img_b: &mut usize,
) -> Result<Option<SlideElementFill>, EasyOfficeError> {
    let mut stack: Vec<&str> = Vec::new();
    let mut in_scope = false;
    let (mut stops, mut angle, mut rid) = (Vec::<String>::new(), 0u16, None::<String>);
    let mut kind = "";
    for (i, ev) in events.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                let parent = stack.last().copied().unwrap_or("");
                if ln == scope_parent && !in_scope {
                    in_scope = true;
                } else if in_scope
                    && parent == scope_parent
                    && matches!(ln, "gradFill" | "blipFill")
                {
                    kind = ln;
                } else if in_scope && !kind.is_empty() {
                    if kind == "gradFill" && ln == "lin" && parent == "gradFill" {
                        if let Some(a) =
                            attr(attrs, "ang").and_then(|v| v.trim().parse::<f64>().ok())
                        {
                            if a.is_finite() {
                                angle = (a / ANGLE_UNIT).rem_euclid(360.0) as u16 % 360;
                            }
                        }
                    } else if kind == "gradFill" && is_clr(ln) && parent == "gs" {
                        if let Some(c) = color_at_ev(events, i, ctx.palette, ctx.clr_map) {
                            stops.push(c);
                        }
                    } else if kind == "blipFill" && ln == "blip" && parent == "blipFill" {
                        rid = attr(attrs, "r:embed")
                            .or_else(|| attr(attrs, "embed"))
                            .map(|s| s.into_owned());
                    }
                }
                stack.push(ln);
            }
            XmlEvent::End(name) => {
                stack.pop();
                if loc(name) == scope_parent && in_scope {
                    break;
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    match kind {
        "gradFill" if stops.len() >= 2 => Ok(Some(SlideElementFill::Gradient {
            from: stops[0].clone(),
            to: stops.last().cloned().unwrap_or_default(),
            angle_deg: angle,
        })),
        "blipFill" => match rid {
            Some(r) => Ok(load_image_rel(&r, ctx, total_img_b)?.map(SlideElementFill::Picture)),
            None => Ok(None),
        },
        _ => Ok(None),
    }
}

/// Scans `<p:spPr>` for `<a:gradFill>` or `<a:blipFill>` on shapes and text boxes.
pub(crate) fn scan_sp_fill_ext(
    events: &[XmlEvent<'_>],
    ctx: &mut SlideCtx<'_>,
    total_img_b: &mut usize,
) -> Result<Option<SlideElementFill>, EasyOfficeError> {
    scan_fill_in_scope(events, "spPr", ctx, total_img_b)
}

/// Scans WordArt gradient/picture fill inside first `<a:rPr>` and 3D extrusion (`<a:sp3d>`) inside `<a:bodyPr>`.
pub(crate) fn scan_wordart_parity(
    events: &[XmlEvent<'_>],
    ctx: &mut SlideCtx<'_>,
    total_img_b: &mut usize,
    text_fx: &mut Option<TextEffects>,
) -> Result<(), EasyOfficeError> {
    let run_fill = scan_fill_in_scope(events, "rPr", ctx, total_img_b)?;
    let mut extrusion_pt = None::<f64>;
    let mut in_body_pr = false;
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => match loc(name) {
                "bodyPr" => in_body_pr = true,
                "sp3d" if in_body_pr => {
                    if let Some(h) = attr(attrs, "extrusionH")
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v > 0.0)
                    {
                        extrusion_pt = Some(emu_to_pt(h).clamp(0.0, MAX_TEXT_EXTRUSION_PT));
                    }
                }
                _ => {}
            },
            XmlEvent::End(name) if loc(name) == "bodyPr" => in_body_pr = false,
            _ => {}
        }
    }
    if run_fill.is_some() || extrusion_pt.is_some() {
        let fx = text_fx.get_or_insert_with(TextEffects::default);
        fx.fill = run_fill;
        fx.extrusion_pt = extrusion_pt;
    }
    Ok(())
}

/// Scans per-paragraph & per-run rich formatting from `<p:txBody>`; returns empty when uniform.
#[expect(
    clippy::too_many_arguments,
    reason = "rich paragraph XML scanner threads events, theme palette, and inherited run and paragraph defaults"
)]
pub(crate) fn scan_rich_paragraphs(
    events: &[XmlEvent<'_>],
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
    base_pt: f64,
    base_biu: (bool, bool, bool),
    base_align: SlideTextAlign,
    base_color: Option<&str>,
    base_font: Option<&str>,
    base_east: Option<&str>,
    base_para: Option<&SlideParaFmt>,
) -> Vec<SlideRichParagraph> {
    let mut paras: Vec<SlideRichParagraph> = Vec::new();
    let mut stack: Vec<&str> = Vec::new();
    let mut in_tx = false;
    let mut cur_p: Option<SlideRichParagraph> = None;
    let mut cur_r: Option<SlideTextRun> = None;
    let mut in_t = false;
    for (i, ev) in events.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                let parent = stack.last().copied().unwrap_or("");
                if ln == "txBody" {
                    in_tx = true;
                } else if in_tx {
                    match (ln, parent) {
                        ("p", "txBody") if paras.len() < MAX_SLIDE_RICH_PARAS => {
                            cur_p = Some(SlideRichParagraph::default());
                        }
                        ("pPr", "p") => {
                            if let Some(p) = cur_p.as_mut() {
                                if let Some(lvl) =
                                    attr(attrs, "lvl").and_then(|v| v.trim().parse::<u8>().ok())
                                {
                                    p.level = lvl.min(MAX_SLIDE_OUTLINE_LEVEL);
                                }
                                if let Some(a) = attr(attrs, "algn") {
                                    match a.as_ref() {
                                        "ctr" => p.align = Some(SlideTextAlign::Center),
                                        "r" => p.align = Some(SlideTextAlign::Right),
                                        "l" => p.align = Some(SlideTextAlign::Left),
                                        "just" => {
                                            p.para
                                                .get_or_insert_with(SlideParaFmt::default)
                                                .justify = true;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        ("spcPct", "lnSpc") => {
                            if let (Some(p), Some(v)) = (
                                cur_p.as_mut(),
                                attr(attrs, "val").and_then(|s| s.trim().parse::<f64>().ok()),
                            ) {
                                if v.is_finite() {
                                    p.para
                                        .get_or_insert_with(SlideParaFmt::default)
                                        .line_spacing_pct = Some((v / 1_000.0).round().clamp(
                                        f64::from(MIN_LINE_SPACING_PCT),
                                        f64::from(MAX_LINE_SPACING_PCT),
                                    )
                                        as u16);
                                }
                            }
                        }
                        ("spcPts", "spcBef" | "spcAft") => {
                            if let (Some(p), Some(v)) = (
                                cur_p.as_mut(),
                                attr(attrs, "val").and_then(|s| s.trim().parse::<f64>().ok()),
                            ) {
                                if v.is_finite() {
                                    let pts = (v / 100.0).clamp(0.0, MAX_PARA_SPACE_PT);
                                    let pf = p.para.get_or_insert_with(SlideParaFmt::default);
                                    if parent == "spcBef" {
                                        pf.space_before_pt = Some(pts);
                                    } else {
                                        pf.space_after_pt = Some(pts);
                                    }
                                }
                            }
                        }
                        ("buChar", "pPr") => {
                            if let (Some(p), Some(ch)) = (
                                cur_p.as_mut(),
                                attr(attrs, "char").and_then(|c| c.chars().next()),
                            ) {
                                p.para.get_or_insert_with(SlideParaFmt::default).bullet =
                                    SlideBullet::Char(ch);
                            }
                        }
                        ("buAutoNum", "pPr") => {
                            if let Some(p) = cur_p.as_mut() {
                                let style = attr(attrs, "type")
                                    .and_then(|t| SlideNumberStyle::parse(&t))
                                    .unwrap_or(SlideNumberStyle::ArabicPeriod);
                                p.para.get_or_insert_with(SlideParaFmt::default).bullet =
                                    SlideBullet::Number(style);
                            }
                        }
                        ("r", "p") => {
                            cur_r = Some(SlideTextRun::default());
                        }
                        ("rPr", "r") => {
                            if let Some(r) = cur_r.as_mut() {
                                if let Some(b) = attr(attrs, "b") {
                                    r.bold = Some(b == "1" || b == "true");
                                }
                                if let Some(it) = attr(attrs, "i") {
                                    r.italic = Some(it == "1" || it == "true");
                                }
                                if let Some(u) = attr(attrs, "u") {
                                    r.underline = Some(u != "none");
                                }
                                // A run names its own strikethrough and spacing: one without the attribute has none, whatever the
                                // first run (the element's) has.
                                r.strike =
                                    Some(attr(attrs, "strike").is_some_and(|s| s == "sngStrike"));
                                r.spacing_cpt = Some(
                                    attr(attrs, "spc")
                                        .and_then(|v| v.trim().parse::<i32>().ok())
                                        .filter(|v| {
                                            (-MAX_SPACING_CPT..=MAX_SPACING_CPT).contains(v)
                                        })
                                        .unwrap_or(0),
                                );
                                if let Some(sz) =
                                    attr(attrs, "sz").and_then(|v| v.trim().parse::<f64>().ok())
                                {
                                    if sz.is_finite() {
                                        r.font_size_pt = Some((sz / 100.0).clamp(6.0, 144.0));
                                    }
                                }
                            }
                        }
                        (c, "solidFill")
                            if is_clr(c) && stack.len() >= 2 && stack[stack.len() - 2] == "rPr" =>
                        {
                            if let (Some(r), Some(hex)) =
                                (cur_r.as_mut(), color_at_ev(events, i, palette, clr_map))
                            {
                                r.color = Some(hex);
                            }
                        }
                        ("latin", "rPr") => {
                            if let (Some(r), Some(tf)) = (cur_r.as_mut(), attr(attrs, "typeface")) {
                                if !tf.starts_with('+') {
                                    r.font = clean_face(&tf);
                                }
                            }
                        }
                        ("ea", "rPr") => {
                            if let (Some(r), Some(tf)) = (cur_r.as_mut(), attr(attrs, "typeface")) {
                                if !tf.starts_with('+') {
                                    r.east_font = clean_face(&tf);
                                }
                            }
                        }
                        ("t", "r") => in_t = true,
                        _ => {}
                    }
                }
                stack.push(ln);
            }
            XmlEvent::Text(t) if in_t => {
                if let Some(r) = cur_r.as_mut() {
                    r.text.push_str(t);
                }
            }
            XmlEvent::End(name) => {
                let ln = loc(name);
                stack.pop();
                match ln {
                    "t" => in_t = false,
                    "r" => {
                        if let (Some(p), Some(r)) = (cur_p.as_mut(), cur_r.take()) {
                            if p.runs.len() < MAX_SLIDE_RUNS_PER_PARA {
                                p.runs.push(r);
                            }
                        }
                    }
                    "p" if in_tx => {
                        if let Some(mut p) = cur_p.take() {
                            if p.para.as_ref().is_some_and(SlideParaFmt::is_default) {
                                p.para = None;
                            }
                            paras.push(p);
                        }
                    }
                    "txBody" => in_tx = false,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    // The element's own strikethrough and spacing are the first run's (`scan_fx`); a run that differs from it is rich text.
    let char_of = |r: &SlideTextRun| (r.strike.unwrap_or(false), r.spacing_cpt.unwrap_or(0));
    let base_char = paras.first().and_then(|p| p.runs.first()).map(char_of);
    let has_rich_diff = paras.iter().any(|p| {
        p.runs.iter().any(|r| Some(char_of(r)) != base_char)
            || p.level > 0
            || p.align.is_some_and(|a| a != base_align)
            || p.para.as_ref() != base_para
            || p.runs.len() > 1
            || p.runs.iter().any(|r| {
                r.bold.is_some_and(|b| b != base_biu.0)
                    || r.italic.is_some_and(|i| i != base_biu.1)
                    || r.underline.is_some_and(|u| u != base_biu.2)
                    || r.font_size_pt.is_some_and(|s| (s - base_pt).abs() > 0.05)
                    || r.color.as_deref().is_some_and(|c| Some(c) != base_color)
                    || r.font.as_deref().is_some_and(|f| Some(f) != base_font)
                    || r.east_font.as_deref().is_some_and(|f| Some(f) != base_east)
            })
    });
    if has_rich_diff {
        paras
    } else {
        Vec::new()
    }
}

/// Reads `<p14:trim st="..." end="..."/>` from a media picture's XML events.
pub(crate) fn read_pic_trim(events: &[XmlEvent<'_>]) -> Option<(u32, Option<u32>)> {
    for ev in events {
        if let XmlEvent::Start { name, attrs } = ev {
            if loc(name) == "trim" {
                let st = attr(attrs, "st")
                    .and_then(|v| v.trim().parse::<u32>().ok())
                    .unwrap_or(0)
                    .min(MAX_MEDIA_TRIM_MS);
                let end = attr(attrs, "end")
                    .and_then(|v| v.trim().parse::<u32>().ok())
                    .map(|v| v.min(MAX_MEDIA_TRIM_MS))
                    .filter(|&e| e >= st);
                return Some((st, end));
            }
        }
    }
    None
}

/// Reads `<p:cMediaNode>` playback options per `spid` from a slide's `<p:timing>` subtree.
pub(crate) fn read_timing_media_opts(
    events: &[XmlEvent<'_>],
) -> HashMap<String, MediaPlaybackOpts> {
    let mut map = HashMap::new();
    let mut in_media = false;
    let mut cur = MediaPlaybackOpts::default();
    let mut cur_spid = None::<String>;
    let mut in_st_cond = false;
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => match loc(name) {
                "cMediaNode" => {
                    in_media = true;
                    cur = MediaPlaybackOpts::default();
                    cur_spid = None;
                    if let Some(v) = attr(attrs, "vol").and_then(|s| s.trim().parse::<u32>().ok()) {
                        cur.volume_pct = (v / 1_000).min(100) as u8;
                    }
                    if attr(attrs, "mute").is_some_and(|v| v == "1" || v == "true") {
                        cur.volume_pct = 0;
                    }
                    if attr(attrs, "showWhenStopped").is_some_and(|v| v == "0" || v == "false") {
                        cur.hide_during_show = true;
                    }
                }
                "cTn" if in_media => {
                    if attr(attrs, "repeatCount").is_some_and(|v| v == "indefinite") {
                        cur.loop_playback = true;
                    }
                }
                "stCondLst" if in_media => in_st_cond = true,
                "cond" if in_media && in_st_cond => {
                    if attr(attrs, "delay").is_some_and(|v| v == "0") {
                        cur.auto_play = true;
                    }
                }
                "spTgt" if in_media && cur_spid.is_none() => {
                    cur_spid = attr(attrs, "spid").map(|s| s.into_owned());
                }
                _ => {}
            },
            XmlEvent::End(name) => match loc(name) {
                "stCondLst" => in_st_cond = false,
                "cMediaNode" => {
                    if let Some(spid) = cur_spid.take() {
                        if !cur.is_default() {
                            map.insert(spid, cur.clone());
                        }
                    }
                    in_media = false;
                }
                _ => {}
            },
            _ => {}
        }
    }
    map
}

/// Resolves `<p:stSnd><p:snd name="..." r:embed="..."/>` for animation sound playback.
pub(crate) fn parse_anim_sound(
    name_attr: Option<&str>,
    rid: Option<&str>,
    ctx: &mut SlideCtx<'_>,
) -> Option<SlideAnimSound> {
    let name = SlideAnimSound::checked_name(name_attr?)?;
    let audio = rid.and_then(|r| {
        let path = ctx.rels.get(r)?;
        let bytes = ctx.map.get(path.as_str()).map(|e| e.data.as_slice());
        let clip = ctx.clips.get(path, bytes)?;
        // Built-in 48-byte placeholder wave keeps `audio: None` so preset roundtrip matches cleanly.
        (clip.bytes().len() > 48).then_some(clip)
    });
    Some(SlideAnimSound { name, audio })
}
