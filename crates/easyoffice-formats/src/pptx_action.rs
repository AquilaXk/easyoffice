//! PresentationML actions of a slide object (`a:hlinkClick` and `a:hlinkHover` inside `p:cNvPr`), PD-455. Only the jumps of
//! [`SlideJump`] are read and written. The `action` of a file is matched against a fixed list, never interpreted: a program
//! (`ppaction://program`), a macro, a file or an address, a hyperlink to a slide that is not in the deck, or any other text gives
//! no action. Names follow ECMA-376 Part 1 20.1.2.2.23 `a:hlinkClick` (`hlinkshowjump?jump=` and `hlinksldjump`).
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML actions; (2) the slide relationships and the
//! element scanner of the deck are used as they are; (3) nothing is ported.

use std::collections::HashMap;
use std::fmt::Write;

use crate::rich_slide_ext::{SlideAction, SlideJump};
use crate::xml_stream::{attr, Attrs};

const SHOW_JUMP: &str = "ppaction://hlinkshowjump?jump=";
const SLIDE_JUMP: &str = "ppaction://hlinksldjump";

/// `<a:hlinkClick/>` and `<a:hlinkHover/>` for an action, to go inside `p:cNvPr`; `slide_rel(place)` gives the relationship id of
/// the slide at `place`. Empty for an object without action.
pub(crate) fn action_children(
    action: &SlideAction,
    mut slide_rel: impl FnMut(u16) -> String,
) -> String {
    let mut out = String::new();
    for (tag, jump) in [("hlinkClick", action.click), ("hlinkHover", action.hover)] {
        let Some(jump) = jump else { continue };
        let (rid, target) = match jump {
            SlideJump::Next => (String::new(), format!("{SHOW_JUMP}nextslide")),
            SlideJump::Previous => (String::new(), format!("{SHOW_JUMP}previousslide")),
            SlideJump::First => (String::new(), format!("{SHOW_JUMP}firstslide")),
            SlideJump::Last => (String::new(), format!("{SHOW_JUMP}lastslide")),
            SlideJump::Slide(place) => (slide_rel(place), SLIDE_JUMP.to_string()),
        };
        let _ = write!(out, "<a:{tag} r:id=\"{rid}\" action=\"{target}\"/>");
    }
    out
}

/// The jump an `a:hlinkClick` or `a:hlinkHover` asks for. `rels` maps relationship ids to part paths and `slides` lists the part
/// paths of the deck in order.
pub(crate) fn jump_of(
    attrs: &Attrs<'_>,
    rels: &HashMap<String, String>,
    slides: &[String],
) -> Option<SlideJump> {
    let action = attr(attrs, "action")?;
    match action.strip_prefix(SHOW_JUMP) {
        Some("nextslide") => Some(SlideJump::Next),
        Some("previousslide") => Some(SlideJump::Previous),
        Some("firstslide") => Some(SlideJump::First),
        Some("lastslide") => Some(SlideJump::Last),
        Some(_) => None,
        None if action == SLIDE_JUMP => {
            let rid = attr(attrs, "r:id").or_else(|| attr(attrs, "id"))?;
            let path = rels.get(rid.as_ref())?;
            let place = slides.iter().position(|s| s == path)?;
            u16::try_from(place).ok().map(SlideJump::Slide)
        }
        None => None,
    }
}
