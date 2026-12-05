//! PresentationML writers of PD-408 (`PD-415`): the warp of the text body (`a:bodyPr/a:prstTxWarp`),
//! the outline and effects of a run (`a:rPr`: `a:ln`, `a:effectLst` with `a:glow`, `a:outerShdw`,
//! `a:reflection`), and the equation of a text box (`mc:AlternateContent` with `a14:m`).
//!
//! Clean-room specification (`ECMA-376-1` §§20.1.2.2, 21.1.2.2.7 and `[MS-ODRAWXML]` `a14:m`):
//! element order is `a:ln`, fill, `a:effectLst` (`a:glow`, `a:outerShdw`, `a:reflection`), then typefaces.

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

/// `a:bodyPr` with `attrs` (already written as ` name="value"` pairs), the direction and the vertical place of the text
/// (`default_anchor` when the element has none of its own), warp, and 3D extrusion when present.
pub(crate) fn body_pr(attrs: &str, default_anchor: Option<&str>, fx: Option<&ElementFx>) -> String {
    let mut attrs = attrs.to_string();
    if let Some(dir) = fx.and_then(|f| f.text_dir) {
        let _ = write!(attrs, " vert=\"{}\"", dir.ooxml_vert());
    }
    if let Some(cols) = fx.and_then(|f| f.text_cols) {
        let _ = write!(attrs, " numCol=\"{}\"", cols.count);
        if cols.spacing_cpt > 0 {
            let _ = write!(attrs, " spcCol=\"{}\"", cols.spacing_emu());
        }
    }
    let anchor = fx
        .and_then(|f| f.text_anchor)
        .map(|a| a.ooxml_anchor())
        .or(default_anchor);
    if let Some(anchor) = anchor {
        let _ = write!(attrs, " anchor=\"{anchor}\"");
    }
    let attrs = attrs.as_str();
    let warp = effects_of(fx).and_then(|t| t.warp.as_ref());
    let sp3d = crate::pptx_parity_ext::body_pr_3d_xml(fx);
    if warp.is_none() && sp3d.is_empty() {
        let mut s = String::with_capacity(11 + attrs.len());
        s.push_str("<a:bodyPr");
        s.push_str(attrs);
        s.push_str("/>");
        return s;
    }
    let mut s = String::with_capacity(64 + attrs.len() + sp3d.len());
    let _ = write!(s, "<a:bodyPr{attrs}>");
    if let Some(w) = warp {
        let _ = write!(s, "<a:prstTxWarp prst=\"{}\"><a:avLst>", w.preset);
        for (name, v) in &w.adj {
            let _ = write!(s, "<a:gd name=\"{name}\" fmla=\"val {v}\"/>");
        }
        s.push_str("</a:avLst></a:prstTxWarp>");
    }
    s.push_str(&sp3d);
    s.push_str("</a:bodyPr>");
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
