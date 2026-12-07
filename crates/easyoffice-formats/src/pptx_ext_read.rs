//! PresentationML readers for the slide extensions of [`crate::SlideExt`]: background, rotation and
//! flip, outline dash, outer shadow, paragraph format, header/footer fields, groups and the animation
//! timeline. Every list is capped; a slide that exceeds a cap is refused (Fail-Closed).

use std::collections::{HashMap, HashSet};

use crate::pptx_action::jump_of;
use crate::pptx_parity_ext::parse_anim_sound;
use crate::pptx_rich_read::{loc, resolve_rel_entry, SlideCtx};
use crate::pptx_theme_color::{ColorSpecBuilder, PptxClrMap, PptxThemePalette};
use crate::rich_image::RichImage;
use crate::rich_image_layout::RichImageCrop;
use crate::rich_slide::{emu_to_pt, SlideElement, MAX_SLIDE_STROKE_PT};
use crate::rich_slide_ext::{
    canonical_motion_path, clean_face, clean_name, is_valid_src_pad, AnimClass, AnimDir,
    AnimEffect, AnimStart, ElementFx, MediaPlaybackOpts, SlideAnim, SlideAnimSound,
    SlideBackground, SlideBullet, SlideDash, SlideDate, SlideExt, SlideFooter, SlideGroup,
    SlideNumberStyle, SlideOutline, SlideParaFmt, SlideShadow, SlideTextAnchor, SlideTextDir,
    TextColumns, DEFAULT_ANIM_MS, MAX_ANIM_MS, MAX_GROUP_NESTING, MAX_LINE_SPACING_PCT,
    MAX_PARA_SPACE_PT, MAX_SHADOW_PT, MAX_SHAPE_NAME_CHARS, MAX_SLIDE_ANIMS, MAX_SLIDE_GROUPS,
    MAX_SPACING_CPT, MIN_LINE_SPACING_PCT, WHEEL_SPOKES,
};
use crate::xml_stream::{attr, XmlEvent};
use crate::EasyOfficeError;

mod text_fx;
pub(crate) use text_fx::scan_text_fx;

const ANGLE_UNIT: f64 = 60_000.0;

/// What a group member is: an element (by position in the slide) or another group.
#[derive(Clone, Copy)]
pub(crate) enum Member {
    El(usize),
    Group(usize),
}

pub(crate) struct PendingGroup {
    pub name: Option<String>,
    pub members: Vec<Member>,
}

/// One animation as read, still pointing at its target by the file's own shape id.
pub(crate) struct RawAnim {
    pub spid: String,
    pub class: AnimClass,
    pub effect: AnimEffect,
    pub start: AnimStart,
    pub direction: AnimDir,
    pub option: u8,
    pub duration_ms: u32,
    pub delay_ms: u32,
    /// `path` of the `p:animMotion` of a motion path effect, in its canonical text.
    pub path: Option<String>,
    /// Shape id of the trigger (`interactiveSeq`) the effect sits in.
    pub trigger_spid: Option<String>,
    /// Optional animation sound (`p:stSnd`/`p:snd`).
    pub sound: Option<SlideAnimSound>,
}

/// Slide-extension state gathered while the shape tree is walked.
#[derive(Default)]
pub(crate) struct ExtAccum {
    pub fx: Vec<(usize, ElementFx)>,
    pub spids: HashMap<String, Member>,
    pub members: Vec<Member>,
    pub groups: Vec<PendingGroup>,
    pub footer: SlideFooter,
    pub background: Option<SlideBackground>,
    pub anims: Vec<RawAnim>,
    pub bullet_levels: Vec<u8>,
    pub media_opts: HashMap<String, MediaPlaybackOpts>,
}

/// What [`scan_fx`] found on one shape: its drawing id and its effects.
pub(crate) struct FxScan {
    pub spid: Option<String>,
    pub fx: ElementFx,
    /// Outline as written, for elements that keep it in the overlay rather than as a stroke.
    pub line: Option<SlideOutline>,
}

fn resolve(
    builder: ColorSpecBuilder,
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
) -> Option<String> {
    builder
        .finish()
        .and_then(|s| s.resolve_hex(palette, clr_map, None))
}

/// Color of the element that starts at `events[at]`, with its alpha (0-100) when it has one.
fn color_at(
    events: &[XmlEvent<'_>],
    at: usize,
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
) -> Option<(String, Option<u8>)> {
    let XmlEvent::Start { name, attrs } = events.get(at)? else {
        return None;
    };
    let mut builder = ColorSpecBuilder::from_start(loc(name), attrs)?;
    let (mut depth, mut alpha) = (1usize, None);
    for ev in &events[at + 1..] {
        match ev {
            XmlEvent::Start { name, attrs } => {
                depth += 1;
                let ln = loc(name);
                if ln == "alpha" {
                    alpha = attr(attrs, "val")
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .map(|v| (v / 1_000.0).clamp(0.0, 100.0).round() as u8);
                } else {
                    builder.push_transform(ln, attrs);
                }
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
    resolve(builder, palette, clr_map).map(|c| (c, alpha))
}

fn is_color(name: &str) -> bool {
    matches!(name, "srgbClr" | "schemeClr" | "sysClr" | "prstClr")
}

fn num<T: std::str::FromStr>(attrs: &crate::xml_stream::Attrs<'_>, key: &str) -> Option<T> {
    attr(attrs, key).and_then(|v| v.trim().parse().ok())
}

/// A number attribute; `NaN` and infinity (which `f64` parses from text) read as missing.
fn fnum(attrs: &crate::xml_stream::Attrs<'_>, key: &str) -> Option<f64> {
    num::<f64>(attrs, key).filter(|v| v.is_finite())
}

fn dash_of(val: &str) -> SlideDash {
    match val {
        "dot" | "sysDot" => SlideDash::Dot,
        "solid" => SlideDash::Solid,
        _ => SlideDash::Dash,
    }
}

fn bullet_of(name: &str, attrs: &crate::xml_stream::Attrs<'_>) -> Option<SlideBullet> {
    match name {
        "buNone" => Some(SlideBullet::None),
        "buChar" => attr(attrs, "char")
            .and_then(|c| c.chars().next())
            .map(SlideBullet::Char),
        "buAutoNum" => Some(SlideBullet::Number(
            attr(attrs, "type")
                .and_then(|t| SlideNumberStyle::parse(&t))
                .unwrap_or(SlideNumberStyle::ArabicPeriod),
        )),
        _ => None,
    }
}

/// The typeface a run names itself: not a theme token (`+mn-lt`) and a valid name.
fn own_face(raw: &str) -> Option<String> {
    (!raw.starts_with('+')).then(|| clean_face(raw)).flatten()
}

/// Reads rotation, flips, outline, shadow and the first paragraph's format from one shape subtree.
pub(crate) fn scan_fx(
    events: &[XmlEvent<'_>],
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
    (rels, slides): (&HashMap<String, String>, &[String]),
) -> FxScan {
    let mut out = FxScan {
        spid: None,
        fx: ElementFx::default(),
        line: None,
    };
    let mut stack: Vec<&str> = Vec::new();
    let (mut ppr_seen, mut ln_w, mut ln_color) = (false, None::<f64>, None::<String>);
    let mut rpr_seen = false;
    let mut body_seen = false;
    let mut para = SlideParaFmt::default();
    let mut shadow: Option<SlideShadow> = None;
    for (i, ev) in events.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                let (parent, grand) = (
                    stack.last().copied().unwrap_or(""),
                    stack
                        .len()
                        .checked_sub(2)
                        .and_then(|k| stack.get(k))
                        .copied()
                        .unwrap_or(""),
                );
                match (ln, parent) {
                    ("cNvPr", _) if out.spid.is_none() => {
                        out.spid = attr(attrs, "id").map(|s| s.into_owned());
                        out.fx.hidden =
                            attr(attrs, "hidden").is_some_and(|v| v == "1" || v == "true");
                        if parent != "nvPicPr" {
                            if let Some(d) = attr(attrs, "descr") {
                                let t = d.trim();
                                if !t.is_empty() && !t.starts_with("eo-role:") {
                                    let clean: String =
                                        t.chars().filter(|c| !c.is_control()).collect();
                                    let mut cut =
                                        clean.len().min(crate::rich_image::MAX_ALT_TEXT_BYTES);
                                    while !clean.is_char_boundary(cut) {
                                        cut -= 1;
                                    }
                                    if cut > 0 {
                                        out.fx.alt = Some(clean[..cut].to_string());
                                    }
                                }
                            }
                        }
                    }
                    // The jump of a click or of the pointer coming over the shape (only the listed jumps, `pptx_action.rs`).
                    ("hlinkClick", "cNvPr") if out.fx.action.click.is_none() => {
                        out.fx.action.click = jump_of(attrs, rels, slides);
                    }
                    ("hlinkHover", "cNvPr") if out.fx.action.hover.is_none() => {
                        out.fx.action.hover = jump_of(attrs, rels, slides);
                    }
                    ("xfrm", "spPr") => {
                        let rot = fnum(attrs, "rot").unwrap_or(0.0) / ANGLE_UNIT;
                        out.fx.rotation_deg = rot.rem_euclid(360.0);
                        out.fx.flip_h =
                            attr(attrs, "flipH").is_some_and(|v| v == "1" || v == "true");
                        out.fx.flip_v =
                            attr(attrs, "flipV").is_some_and(|v| v == "1" || v == "true");
                    }
                    // Each side is a whole number of thousandths of a percent and a missing one is 0. Cut sides are a crop; a
                    // rect with a negative side (the picture is padded, not cut) is kept as it is in `src_pad`; anything
                    // else invalid leaves the picture whole.
                    ("srcRect", "blipFill")
                        if out.fx.crop.is_none() && out.fx.src_pad.is_none() =>
                    {
                        let side = |key| match attr(attrs, key) {
                            None => Some(0),
                            Some(v) => v.trim().parse::<i32>().ok(),
                        };
                        if let (Some(l), Some(t), Some(r), Some(b)) =
                            (side("l"), side("t"), side("r"), side("b"))
                        {
                            if let [Ok(left), Ok(top), Ok(right), Ok(bottom)] =
                                [l, t, r, b].map(u32::try_from)
                            {
                                out.fx.crop = Some(RichImageCrop {
                                    left,
                                    top,
                                    right,
                                    bottom,
                                })
                                .filter(|c| !c.is_none() && c.is_valid());
                            } else if is_valid_src_pad([l, t, r, b]) {
                                out.fx.src_pad = Some([l, t, r, b]);
                            }
                        }
                    }
                    ("ln", "spPr") => {
                        ln_w =
                            fnum(attrs, "w").map(|w| emu_to_pt(w).clamp(0.0, MAX_SLIDE_STROKE_PT))
                    }
                    ("prstDash", "ln") if !stack.contains(&"rPr") => {
                        out.fx.dash = attr(attrs, "val").map_or(SlideDash::Solid, |v| dash_of(&v))
                    }
                    // The effects and outline of a run (WordArt, PD-408) are the text's, `text_fx.rs` reads them.
                    ("outerShdw", "effectLst") if !stack.contains(&"rPr") => {
                        shadow = Some(SlideShadow {
                            color: "000000".to_string(),
                            alpha_pct: 100,
                            blur_pt: emu_to_pt(fnum(attrs, "blurRad").unwrap_or(0.0))
                                .clamp(0.0, MAX_SHADOW_PT),
                            dist_pt: emu_to_pt(fnum(attrs, "dist").unwrap_or(0.0))
                                .clamp(0.0, MAX_SHADOW_PT),
                            angle_deg: (fnum(attrs, "dir").unwrap_or(0.0) / ANGLE_UNIT)
                                .rem_euclid(360.0),
                        });
                    }
                    (c, "outerShdw") if is_color(c) && !stack.contains(&"rPr") => {
                        if let (Some(s), Some((hex, alpha))) =
                            (shadow.as_mut(), color_at(events, i, palette, clr_map))
                        {
                            s.color = hex;
                            s.alpha_pct = alpha.unwrap_or(100);
                        }
                    }
                    (c, "solidFill")
                        if is_color(c)
                            && grand == "ln"
                            && ln_color.is_none()
                            && !stack.contains(&"rPr") =>
                    {
                        ln_color = color_at(events, i, palette, clr_map).map(|c| c.0);
                    }
                    ("pPr", "p") if !ppr_seen && stack.contains(&"txBody") => {
                        ppr_seen = true;
                        para.justify = attr(attrs, "algn").is_some_and(|a| a == "just");
                    }
                    ("spcPct", "lnSpc") if ppr_seen => {
                        para.line_spacing_pct = fnum(attrs, "val").map(|v| {
                            (v / 1_000.0).round().clamp(
                                f64::from(MIN_LINE_SPACING_PCT),
                                f64::from(MAX_LINE_SPACING_PCT),
                            ) as u16
                        });
                    }
                    ("spcPts", "spcBef" | "spcAft") if ppr_seen => {
                        let pts =
                            fnum(attrs, "val").map(|v| (v / 100.0).clamp(0.0, MAX_PARA_SPACE_PT));
                        if parent == "spcBef" {
                            para.space_before_pt = pts;
                        } else {
                            para.space_after_pt = pts;
                        }
                    }
                    // The direction and the vertical place of the text; a value the editor does not offer is not kept.
                    ("bodyPr", "txBody") if !body_seen => {
                        body_seen = true;
                        out.fx.text_dir =
                            attr(attrs, "vert").and_then(|v| SlideTextDir::from_ooxml(&v));
                        out.fx.text_anchor =
                            attr(attrs, "anchor").and_then(|v| SlideTextAnchor::from_ooxml(&v));
                        out.fx.text_cols = TextColumns::from_ooxml(
                            attr(attrs, "numCol").as_deref(),
                            attr(attrs, "spcCol").as_deref(),
                        );
                    }
                    // The strikethrough and the character spacing of the first run; a `spc` outside the `ST_TextPoint` range is dropped.
                    ("rPr", "r") if !rpr_seen => {
                        rpr_seen = true;
                        out.fx.strike = attr(attrs, "strike").is_some_and(|v| v == "sngStrike");
                        out.fx.spacing_cpt = attr(attrs, "spc")
                            .and_then(|v| v.trim().parse::<i32>().ok())
                            .filter(|v| {
                                *v != 0 && (-MAX_SPACING_CPT..=MAX_SPACING_CPT).contains(v)
                            });
                    }
                    // The typefaces of the first run; a theme reference (`+mn-lt`, `+mj-ea`) is no face of its own.
                    ("latin", "rPr") if out.fx.font.is_none() => {
                        out.fx.font = attr(attrs, "typeface").and_then(|v| own_face(&v));
                    }
                    ("ea", "rPr") if out.fx.east_font.is_none() => {
                        out.fx.east_font = attr(attrs, "typeface").and_then(|v| own_face(&v));
                    }
                    (b, "pPr") if ppr_seen && para.bullet == SlideBullet::None => {
                        if let Some(bu) = bullet_of(b, attrs) {
                            para.bullet = bu;
                        }
                    }
                    _ => {}
                }
                stack.push(ln);
            }
            XmlEvent::End(_) => {
                stack.pop();
            }
            XmlEvent::Text(_) => {}
        }
    }
    out.fx.shadow = shadow;
    out.fx.para = (!para.is_default()).then_some(para);
    out.line = ln_color.map(|color| SlideOutline {
        color,
        width_pt: ln_w.unwrap_or(0.75),
    });
    out
}

/// Slide background from `p:bg` (`p:bgPr` fill or the theme reference `p:bgRef`).
pub(crate) fn parse_bg(
    events: &[XmlEvent<'_>],
    ctx: &mut SlideCtx<'_>,
) -> Result<Option<SlideBackground>, EasyOfficeError> {
    let (mut stops, mut angle, mut rid) = (Vec::<String>::new(), 0u16, None::<String>);
    let (mut solid, mut kind) = (None::<String>, "");
    let mut stack: Vec<&str> = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                let parent = stack.last().copied().unwrap_or("");
                match (ln, parent) {
                    ("solidFill" | "gradFill" | "blipFill" | "bgRef", _) if kind.is_empty() => {
                        kind = ln
                    }
                    ("lin", "gradFill") => {
                        angle = (fnum(attrs, "ang").unwrap_or(0.0) / ANGLE_UNIT).rem_euclid(360.0)
                            as u16
                    }
                    ("blip", "blipFill") => {
                        rid = attr(attrs, "r:embed")
                            .or_else(|| attr(attrs, "embed"))
                            .map(|s| s.into_owned())
                    }
                    (c, "solidFill" | "bgRef") if is_color(c) && solid.is_none() => {
                        solid = color_at(events, i, ctx.palette, ctx.clr_map).map(|c| c.0);
                    }
                    (c, "gs") if is_color(c) && kind == "gradFill" => {
                        if let Some((hex, _)) = color_at(events, i, ctx.palette, ctx.clr_map) {
                            stops.push(hex);
                        }
                    }
                    _ => {}
                }
                stack.push(ln);
            }
            XmlEvent::End(_) => {
                stack.pop();
            }
            XmlEvent::Text(_) => {}
        }
    }
    Ok(match kind {
        "solidFill" | "bgRef" => solid.map(SlideBackground::Solid),
        "gradFill" => match (stops.first(), stops.last()) {
            (Some(from), Some(to)) => Some(SlideBackground::Gradient {
                from: from.clone(),
                to: to.clone(),
                angle_deg: angle,
            }),
            _ => None,
        },
        "blipFill" => {
            let Some(rid) = rid else { return Ok(None) };
            let (path, entry) = resolve_rel_entry(&rid, "슬라이드 배경 그림", ctx)?;
            let img = match ctx.cache.get(path) {
                Some(c) => c.clone(),
                None => {
                    let built = RichImage::new(entry.data.clone(), "")?;
                    ctx.cache.insert(path.to_string(), built.clone());
                    built
                }
            };
            Some(SlideBackground::Picture(img))
        }
        _ => None,
    })
}

/// Footer field (`dt`, `ftr`, `sldNum` placeholder) of a slide.
pub(crate) fn apply_footer_ph(
    footer: &mut SlideFooter,
    ph_type: &str,
    text: &str,
    field: Option<&str>,
) {
    match ph_type {
        "sldNum" => footer.number = true,
        "dt" if field.is_some_and(|t| t.starts_with("datetime")) => footer.date = SlideDate::Auto,
        "dt" if !text.is_empty() => {
            footer.date = SlideDate::Fixed(crate::rich_slide_ext::clamp_footer_text(text))
        }
        "ftr" if !text.is_empty() => {
            footer.text = Some(crate::rich_slide_ext::clamp_footer_text(text))
        }
        _ => {}
    }
}

/// The effect and its option for a preset of the file (`presetID`, `presetSubtype`); a preset the editor does not play, or a
/// subtype an effect with an option does not know, gives the default option of the effect.
fn effect_of(preset: u32, class: AnimClass, subtype: u32) -> Option<(AnimEffect, u8)> {
    let plain = |e: AnimEffect| Some((e, 0));
    match (class, preset) {
        (AnimClass::Emphasis, 8) => plain(AnimEffect::Spin),
        (AnimClass::Emphasis, 6) => plain(AnimEffect::GrowShrink),
        (AnimClass::Emphasis, 26) => plain(AnimEffect::Pulse),
        (AnimClass::Emphasis, 7) => plain(AnimEffect::LineColor),
        (AnimClass::Emphasis, 32) => plain(AnimEffect::Teeter),
        (AnimClass::Emphasis, _) => None,
        // Every preset of the path class (lines, shapes, the custom path) carries its path in `p:animMotion`.
        (AnimClass::Path, _) => plain(AnimEffect::MotionPath),
        (_, 1) => plain(AnimEffect::Appear),
        (_, 10) => plain(AnimEffect::Fade),
        (_, 2) => plain(AnimEffect::Fly),
        (_, 22) => plain(AnimEffect::Wipe),
        (_, 53) => plain(AnimEffect::Zoom),
        (_, 42) => plain(AnimEffect::Float),
        (_, 6) => Some((AnimEffect::Shape, 0)),
        (_, 4) => Some((AnimEffect::Shape, 1)),
        (_, 8) => Some((AnimEffect::Shape, 2)),
        (_, 13) => Some((AnimEffect::Shape, 3)),
        (_, 21) => {
            let spokes = u8::try_from(subtype)
                .ok()
                .filter(|s| WHEEL_SPOKES.contains(s));
            Some((AnimEffect::Wheel, spokes.unwrap_or(4)))
        }
        (_, 16) => {
            let way = match subtype {
                26 => 0,
                42 => 1,
                21 => 2,
                37 => 3,
                _ => AnimEffect::Split.default_option(class),
            };
            Some((AnimEffect::Split, way))
        }
        _ => None,
    }
}

fn dir_of(subtype: u32) -> AnimDir {
    match subtype {
        1 => AnimDir::Top,
        2 => AnimDir::Right,
        8 => AnimDir::Left,
        _ => AnimDir::Bottom,
    }
}

/// Effects of `p:timing` the editor can play (appear, fade, fly, wipe, zoom, spin, grow/shrink); other
/// presets are left out. More than [`MAX_SLIDE_ANIMS`] effects refuse the slide.
pub(crate) fn parse_timing(
    events: &[XmlEvent<'_>],
    out: &mut Vec<RawAnim>,
    ctx: &mut SlideCtx<'_>,
) -> Result<(), EasyOfficeError> {
    let mut stack: Vec<&str> = Vec::new();
    let mut cur: Option<(usize, RawAnim, bool)> = None;
    // The trigger sequence being read (`nodeType="interactiveSeq"`): the depth of its `p:cTn` and the shape its click starts.
    let mut trigger: Option<(usize, String)> = None;
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                if ln == "cTn" {
                    if let Some((_, a, _)) = cur.as_mut() {
                        let dur = attr(attrs, "dur").and_then(|v| v.trim().parse::<u32>().ok());
                        if let Some(d) = dur.filter(|&d| d > 1) {
                            a.duration_ms = a.duration_ms.max(d.min(MAX_ANIM_MS));
                        }
                    } else if attr(attrs, "nodeType").as_deref() == Some("interactiveSeq") {
                        trigger = Some((stack.len(), String::new()));
                    } else if let Some(class) = match attr(attrs, "presetClass").as_deref() {
                        Some("entr") => Some(AnimClass::Entrance),
                        Some("emph") => Some(AnimClass::Emphasis),
                        Some("exit") => Some(AnimClass::Exit),
                        Some("path") => Some(AnimClass::Path),
                        _ => None,
                    } {
                        let node = attr(attrs, "nodeType");
                        let start = match node.as_deref() {
                            Some("clickEffect") => Some(AnimStart::OnClick),
                            Some("withEffect") => Some(AnimStart::WithPrevious),
                            Some("afterEffect") => Some(AnimStart::AfterPrevious),
                            _ => None,
                        };
                        let subtype = num::<u32>(attrs, "presetSubtype").unwrap_or(4);
                        let effect = num::<u32>(attrs, "presetID")
                            .and_then(|p| effect_of(p, class, subtype));
                        if let (Some(start), Some((effect, option))) = (start, effect) {
                            let direction = dir_of(subtype);
                            let raw = RawAnim {
                                spid: String::new(),
                                class,
                                effect,
                                start,
                                direction,
                                option,
                                duration_ms: 0,
                                delay_ms: 0,
                                path: None,
                                trigger_spid: trigger
                                    .as_ref()
                                    .map(|(_, spid)| spid.clone())
                                    .filter(|spid| !spid.is_empty()),
                                sound: None,
                            };
                            cur = Some((stack.len(), raw, false));
                        }
                    }
                } else if ln == "spTgt" && cur.is_none() {
                    // The first target of the trigger's start condition is the shape whose click starts it.
                    if let Some((_, spid)) = trigger.as_mut().filter(|(_, s)| s.is_empty()) {
                        *spid = attr(attrs, "spid")
                            .map(|s| s.into_owned())
                            .unwrap_or_default();
                    }
                } else if ln == "animMotion" && cur.is_some() {
                    if let Some((_, a, _)) = cur.as_mut() {
                        a.path = attr(attrs, "path").and_then(|p| canonical_motion_path(&p));
                    }
                } else if ln == "snd" && stack.last() == Some(&"stSnd") {
                    if let Some((_, a, _)) = cur.as_mut() {
                        let name_attr = attr(attrs, "name");
                        let rid = attr(attrs, "r:embed").or_else(|| attr(attrs, "embed"));
                        a.sound = parse_anim_sound(name_attr.as_deref(), rid.as_deref(), ctx);
                    }
                } else if let Some((depth, a, delayed)) = cur.as_mut() {
                    if ln == "cond"
                        && !*delayed
                        && stack.len() == *depth + 2
                        && stack.last() == Some(&"stCondLst")
                    {
                        a.delay_ms = num::<u32>(attrs, "delay").unwrap_or(0).min(MAX_ANIM_MS);
                        *delayed = true;
                    } else if ln == "spTgt" && a.spid.is_empty() {
                        a.spid = attr(attrs, "spid")
                            .map(|s| s.into_owned())
                            .unwrap_or_default();
                    }
                }
                stack.push(ln);
            }
            XmlEvent::End(_) => {
                stack.pop();
                if trigger
                    .as_ref()
                    .is_some_and(|(depth, _)| stack.len() == *depth)
                {
                    trigger = None;
                }
                if cur
                    .as_ref()
                    .is_some_and(|(depth, _, _)| stack.len() == *depth)
                {
                    if let Some((_, mut a, _)) = cur.take() {
                        if a.duration_ms == 0 {
                            a.duration_ms = DEFAULT_ANIM_MS;
                        }
                        // A path effect without a usable path (or any other effect that carries none) is left out, as is
                        // an effect that sits in a trigger sequence whose shape the file does not name.
                        let in_bad_trigger =
                            trigger.as_ref().is_some_and(|(_, spid)| spid.is_empty());
                        let path_ok = (a.effect == AnimEffect::MotionPath) == a.path.is_some();
                        if !a.spid.is_empty() && path_ok && !in_bad_trigger {
                            if out.len() >= MAX_SLIDE_ANIMS {
                                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                    "PPTX 슬라이드 애니메이션 수가 상한({MAX_SLIDE_ANIMS})을 초과했습니다."
                                )));
                            }
                            out.push(a);
                        }
                    }
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    Ok(())
}

/// Moves the elements from `first` on as one body turned and flipped about `(cx, cy)`.
pub(crate) fn transform_group(
    els: &mut [SlideElement],
    fxs: &mut Vec<(usize, ElementFx)>,
    first: usize,
    center: (f64, f64),
    (rot_deg, flip_h, flip_v): (f64, bool, bool),
) {
    if rot_deg == 0.0 && !flip_h && !flip_v {
        return;
    }
    let (sin, cos) = rot_deg.to_radians().sin_cos();
    for (i, el) in els.iter_mut().enumerate().skip(first) {
        let mut r = el.rect();
        let (mut dx, mut dy) = (r.x + r.w / 2.0 - center.0, r.y + r.h / 2.0 - center.1);
        if flip_h {
            dx = -dx;
        }
        if flip_v {
            dy = -dy;
        }
        let (nx, ny) = (
            center.0 + dx * cos - dy * sin,
            center.1 + dx * sin + dy * cos,
        );
        r.x = nx - r.w / 2.0;
        r.y = ny - r.h / 2.0;
        // A turned group can carry an element past the coordinate limit; it stays at the edge.
        el.set_rect(r.scaled(1.0, 1.0));
        let pos = fxs.iter().position(|(k, _)| *k == i).unwrap_or_else(|| {
            fxs.push((i, ElementFx::default()));
            fxs.len() - 1
        });
        let fx = &mut fxs[pos].1;
        // A single mirror negates the element's own turn; two mirrors make a half turn and keep it.
        let own = if flip_h ^ flip_v {
            -fx.rotation_deg
        } else {
            fx.rotation_deg
        };
        fx.flip_h ^= flip_h;
        fx.flip_v ^= flip_v;
        fx.rotation_deg = (own + rot_deg).rem_euclid(360.0);
    }
}

fn unique_name(base: &str, taken: &mut HashSet<String>) -> String {
    let mut name = base.to_string();
    let mut n = 1usize;
    while !taken.insert(name.clone()) {
        n += 1;
        name = format!("{base}-{n}");
    }
    name
}

/// Opens groups beyond the model's limits into their members, so a file that nests deeper than the editor
/// keeps every element instead of being refused: the groups past the count limit first (the outermost come
/// last), then the outermost group of any chain nested too deep.
fn flatten_excess_groups(mut groups: Vec<SlideGroup>) -> Vec<SlideGroup> {
    fn dissolve(groups: &mut Vec<SlideGroup>, at: usize) {
        let gone = groups.remove(at);
        for g in groups.iter_mut() {
            if let Some(p) = g.members.iter().position(|m| *m == gone.id) {
                g.members.splice(p..=p, gone.members.iter().cloned());
            }
        }
    }
    while groups.len() > MAX_SLIDE_GROUPS {
        let last = groups.len() - 1;
        dissolve(&mut groups, last);
    }
    loop {
        let top_of_deep_chain = {
            let parent: HashMap<&str, &str> = groups
                .iter()
                .flat_map(|g| g.members.iter().map(|m| (m.as_str(), g.id.as_str())))
                .collect();
            let chain = |start: &str| {
                let (mut cur, mut depth) = (start, 0usize);
                while let Some(&p) = parent.get(cur) {
                    (cur, depth) = (p, depth + 1);
                }
                (cur.to_string(), depth)
            };
            groups
                .iter()
                .map(|g| chain(&g.id))
                .find(|(_, depth)| *depth > MAX_GROUP_NESTING)
        };
        let Some((top, _)) = top_of_deep_chain else {
            return groups;
        };
        let Some(at) = groups.iter().position(|g| g.id == top) else {
            return groups;
        };
        dissolve(&mut groups, at);
    }
}

/// Turns what the shape tree gathered into the slide's [`SlideExt`]: element ids are made unique, group
/// members and animation targets are resolved to ids, and entries that point at nothing are dropped.
pub(crate) fn finish_ext(
    mut acc: ExtAccum,
    els: &mut [SlideElement],
    hidden: bool,
) -> Result<SlideExt, EasyOfficeError> {
    let mut taken = HashSet::new();
    // Two objects with one name keep it as their own name; only their ids (which must differ) get a suffix, PD-445.
    let mut renamed: Vec<(usize, String)> = Vec::new();
    for (i, el) in els.iter_mut().enumerate() {
        let id = unique_name(el.id(), &mut taken);
        if id != el.id() {
            renamed.push((i, el.id().to_string()));
        }
        el.set_id(id);
    }
    for (i, raw) in renamed {
        let Some(name) = clean_name(&raw, MAX_SHAPE_NAME_CHARS) else {
            continue;
        };
        match acc.fx.iter_mut().find(|(k, _)| *k == i) {
            Some((_, fx)) => fx.name = Some(name),
            None => acc.fx.push((
                i,
                ElementFx {
                    name: Some(name),
                    ..ElementFx::default()
                },
            )),
        }
    }
    let group_ids: Vec<String> = acc
        .groups
        .iter()
        .enumerate()
        .map(|(n, g)| {
            unique_name(
                g.name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&format!("grp-{}", n + 1)),
                &mut taken,
            )
        })
        .collect();
    let id_of = |m: Member| match m {
        Member::El(i) => els[i].id().to_string(),
        Member::Group(g) => group_ids[g].clone(),
    };
    let groups: Vec<SlideGroup> = flatten_excess_groups(
        acc.groups
            .iter()
            .zip(&group_ids)
            .map(|(g, id)| SlideGroup {
                id: id.clone(),
                members: g.members.iter().map(|&m| id_of(m)).collect(),
            })
            .collect(),
    );
    let live: HashSet<String> = groups.iter().map(|g| g.id.clone()).collect();
    let mut ext = SlideExt {
        hidden,
        background: acc.background.take(),
        footer: acc.footer,
        groups,
        bullet_levels: if acc.bullet_levels.iter().any(|&l| l > 0) {
            acc.bullet_levels
        } else {
            Vec::new()
        },
        ..SlideExt::default()
    };
    acc.fx.sort_by_key(|(i, _)| *i);
    for (i, mut fx) in acc.fx {
        fx.id = els[i].id().to_string();
        // A shape is written centered when it has no place of its own, so the middle is its default and is not kept.
        if matches!(els[i], SlideElement::Shape { .. })
            && fx.text_anchor == Some(SlideTextAnchor::Middle)
        {
            fx.text_anchor = None;
        }
        if !fx.is_default() {
            ext.fx.push(fx);
        }
    }
    for (spid, opts) in acc.media_opts {
        if let Some(&Member::El(idx)) = acc.spids.get(&spid) {
            let fx = ext.fx_mut(els[idx].id());
            if let Some(existing) = fx.media_opts.as_mut() {
                existing.auto_play |= opts.auto_play;
                existing.loop_playback |= opts.loop_playback;
                existing.volume_pct = opts.volume_pct;
                existing.hide_during_show |= opts.hide_during_show;
            } else {
                fx.media_opts = Some(opts);
            }
        }
    }
    for raw in acc.anims {
        let Some(&m) = acc.spids.get(&raw.spid) else {
            continue;
        };
        let target = id_of(m);
        // A group that was opened into its members no longer has an id to animate.
        if matches!(m, Member::Group(_)) && !live.contains(&target) {
            continue;
        }
        // The shape a trigger names has to be one of the slide's; an effect whose trigger is gone would start with the
        // slide's own clicks, so it is left out.
        let trigger = match &raw.trigger_spid {
            None => None,
            Some(spid) => match acc.spids.get(spid) {
                Some(&t) if !matches!(t, Member::Group(_)) || live.contains(&id_of(t)) => {
                    Some(id_of(t))
                }
                _ => continue,
            },
        };
        ext.anims.push(SlideAnim {
            target,
            class: raw.class,
            effect: raw.effect,
            start: raw.start,
            duration_ms: raw.duration_ms,
            delay_ms: raw.delay_ms,
            direction: raw.direction,
            option: raw.option,
            path: raw.path,
            trigger,
            sound: raw.sound,
        });
    }
    Ok(ext)
}
