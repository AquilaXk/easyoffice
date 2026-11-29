//! PresentationML writers of PD-407: the warp of the text body (`a:bodyPr/a:prstTxWarp`), the outline and effects of a run
//! (`a:rPr`: `a:ln`, `a:effectLst` with `a:glow`, `a:outerShdw`, `a:reflection`) and the equation of a text box
//! (`mc:AlternateContent` with `a14:m`). Element order follows the schemas (ECMA-376 Part 1 20.1.2.2, 21.1.2.2.7 and
//! MS-ODRAWXML `a14:m`): `a:ln`, the fill, `a:effectLst`, then the typefaces; in `a:effectLst` the glow, the shadow, the reflection.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate writes these; (2) the existing writers of the line (`push_ln`) and the
//! outer shadow are used; (3) nothing is ported. The equation is the OMML the engine already checked, so only its namespace
//! declaration is added.

use std::fmt::Write;

use super::{hex6, push_ln, push_outer_shadow};
use crate::rich_slide::pt_to_emu;
use crate::rich_slide_ext::{ElementFx, SlideDash, SlideMath, TextEffects};

const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const A14_NS: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const MATH_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

fn effects_of(fx: Option<&ElementFx>) -> Option<&TextEffects> {
    fx.and_then(|f| f.text_fx.as_ref())
}

/// `a:bodyPr` with `attrs` (already written as ` name="value"` pairs) and the warp of the text when it has one.
pub(crate) fn body_pr(attrs: &str, fx: Option<&ElementFx>) -> String {
    let Some(w) = effects_of(fx).and_then(|t| t.warp.as_ref()) else {
        return format!("<a:bodyPr{attrs}/>");
    };
    let mut s = format!(
        "<a:bodyPr{attrs}><a:prstTxWarp prst=\"{}\"><a:avLst>",
        w.preset
    );
    for (name, v) in &w.adj {
        let _ = write!(s, "<a:gd name=\"{name}\" fmla=\"val {v}\"/>");
    }
    s.push_str("</a:avLst></a:prstTxWarp></a:bodyPr>");
    s
}

/// The `a:ln` (text outline) a run of the element carries, before its fill.
pub(crate) fn run_outline(fx: Option<&ElementFx>) -> String {
    let mut s = String::new();
    if let Some(o) = effects_of(fx).and_then(|t| t.outline.as_ref()) {
        push_ln(&mut s, Some(o.width_pt), Some(&o.color), SlideDash::Solid);
    }
    s
}

/// The `a:effectLst` of a run (glow, shadow, reflection), after its fill.
pub(crate) fn run_effects(fx: Option<&ElementFx>) -> String {
    let Some(t) = effects_of(fx) else {
        return String::new();
    };
    if t.glow.is_none() && t.shadow.is_none() && t.reflection.is_none() {
        return String::new();
    }
    let mut s = String::from("<a:effectLst>");
    if let Some(g) = &t.glow {
        let _ = write!(
            s,
            "<a:glow rad=\"{}\"><a:srgbClr val=\"{}\"><a:alpha val=\"{}\"/></a:srgbClr></a:glow>",
            pt_to_emu(g.radius_pt),
            hex6(&g.color),
            u32::from(g.alpha_pct) * 1_000
        );
    }
    if let Some(sh) = &t.shadow {
        push_outer_shadow(&mut s, sh);
    }
    if let Some(r) = &t.reflection {
        let _ = write!(
            s,
            "<a:reflection blurRad=\"6350\" stA=\"{}\" endA=\"300\" endPos=\"{}\" dist=\"{}\" dir=\"5400000\" sy=\"-100000\" algn=\"bl\" rotWithShape=\"0\"/>",
            u32::from(r.alpha_pct) * 1_000,
            u32::from(r.size_pct) * 1_000,
            pt_to_emu(r.dist_pt)
        );
    }
    s.push_str("</a:effectLst>");
    s
}

/// The equation inside its `a14:m`, with the math namespace declared on its root.
pub(crate) fn math_run(math: &SlideMath) -> String {
    let omml = &math.omml;
    let name_end = omml.find([' ', '>']).unwrap_or(omml.len());
    format!(
        "<a14:m>{} xmlns:m=\"{MATH_NS}\"{}</a14:m>",
        &omml[..name_end],
        &omml[name_end..]
    )
}

/// Opening of the `mc:AlternateContent` of an equation, up to the start of the shape of its choice.
pub(crate) fn alternate_open() -> String {
    format!("<mc:AlternateContent xmlns:mc=\"{MC_NS}\"><mc:Choice xmlns:a14=\"{A14_NS}\" Requires=\"a14\">")
}
