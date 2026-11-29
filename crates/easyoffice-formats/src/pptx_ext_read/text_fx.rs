//! PresentationML reader of the WordArt of a text body (PD-408): the warp of `a:bodyPr/a:prstTxWarp` and the outline, shadow,
//! reflection and glow of the first run's `a:rPr` (`a:ln`, `a:effectLst`). The text fill is the run's color, which the shape
//! reader already keeps as the element's text color. Element names and units follow ECMA-376 Part 1 20.1.2.2 and 21.1.2.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads these; (2) the color resolver and the event reader of
//! `pptx_ext_read.rs` are used as they are; (3) nothing is ported: the reader is the mirror of `pptx_ext_write/text_fx.rs`.

use super::{color_at, fnum, is_color, loc, ANGLE_UNIT};
use crate::pptx_theme_color::{PptxClrMap, PptxThemePalette};
use crate::rich_slide::{emu_to_pt, MAX_SLIDE_STROKE_PT};
use crate::rich_slide_ext::{
    SlideOutline, SlideShadow, TextEffects, TextGlow, TextReflection, TextWarp, MAX_GLOW_PT,
    MAX_REFLECTION_DIST_PT, MAX_SHADOW_PT,
};
use crate::xml_stream::{attr, XmlEvent};

/// The `val N` of a guide formula (`a:gd fmla="val 10800000"`).
fn gd_value(fmla: &str) -> Option<i32> {
    fmla.strip_prefix("val ")?.trim().parse().ok()
}

/// The text effects of the shape that `events` hold; `None` when it has none the editor keeps. A warp outside the preset list
/// or with a guide past the bounds is left out (the text then runs straight), the rest is read as it is.
pub(crate) fn scan_text_fx(
    events: &[XmlEvent<'_>],
    palette: &PptxThemePalette,
    clr_map: &PptxClrMap,
) -> Option<TextEffects> {
    let mut fx = TextEffects::default();
    let mut stack: Vec<&str> = Vec::new();
    let mut warp: Option<(String, Vec<(String, i32)>)> = None;
    // The first run's `a:rPr`: the depth it opened at while it is open, and whether it has been read (later runs' are not).
    let (mut first_rpr, mut first_done, mut ln_w) = (None::<usize>, false, None::<f64>);
    let mut shadow: Option<SlideShadow> = None;
    for (i, ev) in events.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                let parent = stack.last().copied().unwrap_or("");
                // Only the first run's properties are the text's: `a:rPr` under `a:r`, once.
                let in_rpr = first_rpr.is_some();
                match (ln, parent) {
                    ("prstTxWarp", "bodyPr") if warp.is_none() => {
                        warp = attr(attrs, "prst").map(|p| (p.into_owned(), Vec::new()));
                    }
                    ("gd", "avLst") if stack.contains(&"prstTxWarp") => {
                        let value = attr(attrs, "fmla").as_deref().and_then(gd_value);
                        if let (Some((_, adj)), Some(name), Some(v)) =
                            (warp.as_mut(), attr(attrs, "name"), value)
                        {
                            adj.push((name.into_owned(), v));
                        }
                    }
                    ("rPr", "r") if !first_done && first_rpr.is_none() => {
                        first_rpr = Some(stack.len());
                    }
                    ("ln", "rPr") if in_rpr => {
                        ln_w =
                            fnum(attrs, "w").map(|w| emu_to_pt(w).clamp(0.0, MAX_SLIDE_STROKE_PT));
                    }
                    (c, "solidFill")
                        if in_rpr && is_color(c) && stack.iter().rev().nth(1) == Some(&"ln") =>
                    {
                        if let Some((color, _)) = color_at(events, i, palette, clr_map) {
                            fx.outline = Some(SlideOutline {
                                color,
                                width_pt: ln_w.unwrap_or(0.75),
                            });
                        }
                    }
                    ("outerShdw", "effectLst") if in_rpr => {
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
                    (c, "outerShdw") if in_rpr && is_color(c) => {
                        if let (Some(s), Some((hex, alpha))) =
                            (shadow.as_mut(), color_at(events, i, palette, clr_map))
                        {
                            s.color = hex;
                            s.alpha_pct = alpha.unwrap_or(100);
                        }
                    }
                    ("reflection", "effectLst") if in_rpr => {
                        let pct = |key: &str, default: f64| {
                            (fnum(attrs, key).unwrap_or(default) / 1_000.0)
                                .clamp(0.0, 100.0)
                                .round() as u8
                        };
                        fx.reflection = Some(TextReflection {
                            alpha_pct: pct("stA", 100_000.0),
                            size_pct: pct("endPos", 100_000.0),
                            dist_pt: emu_to_pt(fnum(attrs, "dist").unwrap_or(0.0))
                                .clamp(0.0, MAX_REFLECTION_DIST_PT),
                        });
                    }
                    ("glow", "effectLst") if in_rpr => {
                        fx.glow = Some(TextGlow {
                            color: "000000".to_string(),
                            radius_pt: emu_to_pt(fnum(attrs, "rad").unwrap_or(0.0))
                                .clamp(0.0, MAX_GLOW_PT),
                            alpha_pct: 100,
                        });
                    }
                    (c, "glow") if in_rpr && is_color(c) => {
                        if let (Some(g), Some((hex, alpha))) =
                            (fx.glow.as_mut(), color_at(events, i, palette, clr_map))
                        {
                            g.color = hex;
                            g.alpha_pct = alpha.unwrap_or(100);
                        }
                    }
                    _ => {}
                }
                stack.push(ln);
            }
            XmlEvent::End(_) => {
                stack.pop();
                if first_rpr == Some(stack.len()) {
                    (first_rpr, first_done) = (None, true);
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    fx.shadow = shadow;
    fx.warp = warp.and_then(|(preset, adj)| TextWarp::checked(&preset, &adj));
    Some(fx).filter(|f| !f.is_empty())
}
