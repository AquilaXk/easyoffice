//! `p:transition` of a PresentationML slide (`PD-398`, `PD-415`): the effect (`p:fade`, `p:push`, `p:wipe`,
//! `p:split`, `p:cover`, `p:pull`, `p:zoom`, `p:randomBar`), its directional side (`dir`) and slide timing
//! (`advClick`, `advTm`).
//!
//! Clean-room specification (`ECMA-376-1` §19.5):
//! - Side directions follow `ST_TransitionSideDirectionType` (`l`, `u`, `r`, `d`).
//! - Split and random-bar axes follow `ST_Direction` (`horz`, `vert`) and `ST_TransitionInOutDirectionType` (`in`, `out`).
//! - `advTm` is strictly clamped to `MAX_ADVANCE_MS` so malformed values cannot produce runaway timers.

use std::fmt::Write;

use crate::pptx_parity_ext::write_anim_sound;
use crate::rich_slide::SlideTransition;
use crate::rich_slide_ext::{AnimDir, SlideExt, MAX_ADVANCE_MS, MAX_TRANSITION_MS};
use crate::rich_slide_media::ClipParts;
use crate::xml_stream::{attr, Attrs};

fn side(dir: Option<AnimDir>) -> &'static str {
    match dir.unwrap_or(AnimDir::Left) {
        AnimDir::Left => "l",
        AnimDir::Right => "r",
        AnimDir::Top => "u",
        AnimDir::Bottom => "d",
    }
}

fn side_lr(dir: Option<AnimDir>) -> &'static str {
    match dir {
        Some(AnimDir::Right) => "r",
        _ => "l",
    }
}

/// The axis of the split, bars, doors, and window: left and right run across (`vert`), top and bottom down (`horz`).
fn axis(dir: Option<AnimDir>) -> &'static str {
    match dir.unwrap_or(AnimDir::Left) {
        AnimDir::Left | AnimDir::Right => "vert",
        AnimDir::Top | AnimDir::Bottom => "horz",
    }
}

/// `<p:sndAc>` of the transition sound (empty for none); its clip becomes a part of the package with a relationship.
pub(crate) fn sound_xml(
    ext: &SlideExt,
    clips: &mut ClipParts,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) -> String {
    let Some(sound) = &ext.transition_sound else {
        return String::new();
    };
    let mut out = String::from("<p:sndAc>");
    write_anim_sound(&mut out, sound, clips, rels, next_rel);
    out.push_str("</p:sndAc>");
    out
}

const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const P14_NS: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";

/// The `spd` word an older reader gets for a duration (`fast` up to 0.5 s, `med` up to 1 s, else `slow`).
fn speed_word(ms: u32) -> &'static str {
    match ms {
        0..=500 => "fast",
        501..=1000 => "med",
        _ => "slow",
    }
}

/// `<p:transition>` of a slide, or an empty string for a slide with no transition, timing, duration or sound.
///
/// A duration is the `p14:dur` of an `mc:AlternateContent` whose `mc:Fallback` is the same transition with `spd`, as the
/// presentation program writes it. `sound_xml` is the `<p:sndAc>` element (empty for none), written into both.
pub(crate) fn transition_xml(
    transition: SlideTransition,
    ext: &SlideExt,
    sound_xml: &str,
) -> String {
    if transition == SlideTransition::None
        && ext.advance_after_ms.is_none()
        && !ext.no_click_advance
        && ext.transition_ms.is_none()
        && sound_xml.is_empty()
    {
        return String::new();
    }
    let ms = ext.transition_ms.map(|v| v.min(MAX_TRANSITION_MS));
    if ms.is_none() && !transition.is_p14() {
        return transition_element(transition, ext, "", sound_xml);
    }
    let (choice, fallback) = match ms {
        Some(ms) => (
            format!(" spd=\"{}\" p14:dur=\"{ms}\"", speed_word(ms)),
            format!(" spd=\"{}\"", speed_word(ms)),
        ),
        None => (String::new(), String::new()),
    };
    let fb_transition = if transition.is_p14() {
        SlideTransition::Fade
    } else {
        transition
    };
    format!(
        "<mc:AlternateContent xmlns:mc=\"{MC_NS}\"><mc:Choice xmlns:p14=\"{P14_NS}\" Requires=\"p14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        transition_element(transition, ext, &choice, sound_xml),
        transition_element(fb_transition, ext, &fallback, sound_xml),
    )
}

fn transition_element(
    transition: SlideTransition,
    ext: &SlideExt,
    extra_attrs: &str,
    sound_xml: &str,
) -> String {
    let (dir, advance_after_ms, no_click_advance) = (
        ext.transition_dir,
        ext.advance_after_ms,
        ext.no_click_advance,
    );
    let mut out = String::with_capacity(96);
    out.push_str("<p:transition");
    out.push_str(extra_attrs);
    if no_click_advance {
        out.push_str(" advClick=\"0\"");
    }
    if let Some(ms) = advance_after_ms {
        let _ = write!(out, " advTm=\"{}\"", ms.min(MAX_ADVANCE_MS));
    }
    out.push('>');
    match transition {
        SlideTransition::None => {}
        SlideTransition::Fade => out.push_str("<p:fade/>"),
        SlideTransition::Zoom => out.push_str("<p:zoom dir=\"in\"/>"),
        SlideTransition::Push => {
            let _ = write!(out, "<p:push dir=\"{}\"/>", side(dir));
        }
        SlideTransition::Wipe => {
            let _ = write!(out, "<p:wipe dir=\"{}\"/>", side(dir));
        }
        SlideTransition::Cover => {
            let _ = write!(out, "<p:cover dir=\"{}\"/>", side(dir));
        }
        SlideTransition::Pull => {
            let _ = write!(out, "<p:pull dir=\"{}\"/>", side(dir));
        }
        SlideTransition::Split => {
            let _ = write!(out, "<p:split orient=\"{}\" dir=\"out\"/>", axis(dir));
        }
        SlideTransition::RandomBar => {
            let _ = write!(out, "<p:randomBar dir=\"{}\"/>", axis(dir));
        }
        SlideTransition::Cube => {
            let _ = write!(
                out,
                "<p14:prism dir=\"{}\" isContent=\"0\" isInverted=\"0\"/>",
                side(dir)
            );
        }
        SlideTransition::Rotate => {
            let _ = write!(
                out,
                "<p14:prism dir=\"{}\" isContent=\"1\" isInverted=\"0\"/>",
                side(dir)
            );
        }
        SlideTransition::Flip => {
            let _ = write!(out, "<p14:flip dir=\"{}\"/>", side_lr(dir));
        }
        SlideTransition::Gallery => {
            let _ = write!(out, "<p14:gallery dir=\"{}\"/>", side_lr(dir));
        }
        SlideTransition::Doors => {
            let _ = write!(out, "<p14:doors dir=\"{}\"/>", axis(dir));
        }
        SlideTransition::Window => {
            let _ = write!(out, "<p14:window dir=\"{}\"/>", axis(dir));
        }
        SlideTransition::Vortex => {
            let _ = write!(out, "<p14:vortex dir=\"{}\"/>", side(dir));
        }
        SlideTransition::Ripple => out.push_str("<p14:ripple dir=\"center\"/>"),
        SlideTransition::Honeycomb => out.push_str("<p14:honeycomb/>"),
        SlideTransition::Flash => out.push_str("<p14:flash/>"),
    }
    out.push_str(sound_xml);
    out.push_str("</p:transition>");
    out
}

fn parse_p14_dur(attrs: &Attrs<'_>) -> Option<u32> {
    attr(attrs, "p14:dur")?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|ms| *ms <= MAX_TRANSITION_MS)
}

fn parse_adv_tm(attrs: &Attrs<'_>) -> Option<u32> {
    attr(attrs, "advTm")?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|ms| *ms <= MAX_ADVANCE_MS)
}

/// What the reader collects from one `p:transition` element (or an `mc:AlternateContent` chain).
#[derive(Default)]
pub(crate) struct TransitionRead {
    pub transition: SlideTransition,
    pub dir: Option<AnimDir>,
    pub advance_after_ms: Option<u32>,
    pub no_click_advance: bool,
    /// `p14:dur` in milliseconds; a value past [`MAX_TRANSITION_MS`] or not a number is dropped.
    pub duration_ms: Option<u32>,
    /// `name` and `r:embed` of the `p:snd` of `p:sndAc > p:stSnd`.
    pub sound: Option<(Option<String>, Option<String>)>,
    /// True after at least one `p:transition` start tag has been read.
    seen_start: bool,
    /// True once any prior branch explicitly specified `advClick`.
    has_adv_click: bool,
    /// True when the current branch encountered an unsupported transition effect element.
    had_unknown_effect: bool,
    /// True once the current branch matched a supported transition effect element.
    matched_effect_in_current: bool,
    /// True when a prior `mc:Choice` succeeded and the current subsequent branch is ignored.
    ignore_current: bool,
    /// Nesting depth inside `<p:extLst>` within the current `p:transition`.
    ext_depth: usize,
}

impl TransitionRead {
    /// The `p:transition` start tag: the timing attributes. A value past [`MAX_ADVANCE_MS`] or not a number is dropped.
    /// Once a `mc:Choice` branch completes without an unsupported effect element (whether it carries a supported effect
    /// or is a timing-only `SlideTransition::None`), any subsequent `mc:Fallback` / `p:transition` is ignored completely.
    /// If a prior `mc:Choice` contained an unsupported effect (e.g. `p159:morph` or `p14:unknownAlien`), the next branch
    /// is read to supply a supported effect and any timing attributes not already set by the prior branch.
    pub(crate) fn on_start(&mut self, attrs: &Attrs<'_>) {
        self.ext_depth = 0;
        if self.seen_start {
            if !self.had_unknown_effect {
                self.ignore_current = true;
                return;
            }
            self.ignore_current = false;
            self.had_unknown_effect = false;
            self.matched_effect_in_current = false;
            if self.duration_ms.is_none() {
                self.duration_ms = parse_p14_dur(attrs);
            }
            if !self.has_adv_click {
                if let Some(v) = attr(attrs, "advClick") {
                    self.has_adv_click = true;
                    self.no_click_advance = v == "0" || v == "false";
                }
            }
            if self.advance_after_ms.is_none() {
                self.advance_after_ms = parse_adv_tm(attrs);
            }
            return;
        }
        self.seen_start = true;
        self.ignore_current = false;
        self.had_unknown_effect = false;
        self.matched_effect_in_current = false;
        self.duration_ms = parse_p14_dur(attrs);
        if let Some(v) = attr(attrs, "advClick") {
            self.has_adv_click = true;
            self.no_click_advance = v == "0" || v == "false";
        } else {
            self.has_adv_click = false;
            self.no_click_advance = false;
        }
        self.advance_after_ms = parse_adv_tm(attrs);
    }

    /// A child of `p:transition`: the effect and its side. An unsupported effect marks the branch for fallback.
    pub(crate) fn on_child(&mut self, local: &str, attrs: &Attrs<'_>) {
        if self.ignore_current {
            return;
        }
        if self.ext_depth > 0 || local == "extLst" {
            self.ext_depth += 1;
            return;
        }
        if local == "snd" {
            if self.sound.is_none() {
                self.sound = Some((
                    attr(attrs, "name").map(|v| v.into_owned()),
                    attr(attrs, "r:embed").map(|v| v.into_owned()),
                ));
            }
            return;
        }
        if matches!(local, "sndAc" | "stSnd" | "endSnd") || self.matched_effect_in_current {
            return;
        }
        let next = match local {
            "cut" => SlideTransition::None,
            "fade" => SlideTransition::Fade,
            "zoom" => SlideTransition::Zoom,
            "push" => SlideTransition::Push,
            "wipe" => SlideTransition::Wipe,
            "cover" => SlideTransition::Cover,
            "pull" => SlideTransition::Pull,
            "split" => SlideTransition::Split,
            "randomBar" => SlideTransition::RandomBar,
            "prism" => {
                if attr(attrs, "isContent").is_some_and(|v| v == "1" || v == "true") {
                    SlideTransition::Rotate
                } else {
                    SlideTransition::Cube
                }
            }
            "flip" => SlideTransition::Flip,
            "gallery" => SlideTransition::Gallery,
            "doors" => SlideTransition::Doors,
            "window" => SlideTransition::Window,
            "vortex" => SlideTransition::Vortex,
            "ripple" => SlideTransition::Ripple,
            "honeycomb" => SlideTransition::Honeycomb,
            "flash" => SlideTransition::Flash,
            _ => {
                self.had_unknown_effect = true;
                return;
            }
        };
        self.transition = next;
        self.matched_effect_in_current = true;
        let dir = attr(attrs, "dir");
        self.dir = match self.transition {
            SlideTransition::Split => axis_dir(attr(attrs, "orient").as_deref()),
            SlideTransition::RandomBar | SlideTransition::Doors | SlideTransition::Window => {
                axis_dir(dir.as_deref())
            }
            SlideTransition::Flip | SlideTransition::Gallery => match dir.as_deref() {
                Some("r") => Some(AnimDir::Right),
                Some("l") => Some(AnimDir::Left),
                _ => None,
            },
            t if t.has_side() => dir.as_deref().and_then(side_dir),
            _ => None,
        };
    }

    /// Closing tag of a child inside `p:transition` (tracks `<p:extLst>` depth).
    pub(crate) fn on_child_end(&mut self) {
        self.ext_depth = self.ext_depth.saturating_sub(1);
    }
}

fn side_dir(v: &str) -> Option<AnimDir> {
    match v {
        "l" => Some(AnimDir::Left),
        "r" => Some(AnimDir::Right),
        "u" => Some(AnimDir::Top),
        "d" => Some(AnimDir::Bottom),
        _ => None,
    }
}

/// The side that stands for an axis: `vert` is left, `horz` is top.
fn axis_dir(v: Option<&str>) -> Option<AnimDir> {
    match v {
        Some("vert") => Some(AnimDir::Left),
        Some("horz") => Some(AnimDir::Top),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext(dir: Option<AnimDir>, adv: Option<u32>, no_click: bool) -> SlideExt {
        SlideExt {
            transition_dir: dir,
            advance_after_ms: adv,
            no_click_advance: no_click,
            ..SlideExt::default()
        }
    }

    #[test]
    fn writes_each_effect_with_its_side_and_timing() {
        let x = |t, e: &SlideExt| transition_xml(t, e, "");
        assert_eq!(x(SlideTransition::None, &ext(None, None, false)), "");
        assert_eq!(
            x(SlideTransition::Push, &ext(None, None, false)),
            "<p:transition><p:push dir=\"l\"/></p:transition>"
        );
        assert_eq!(
            x(
                SlideTransition::Wipe,
                &ext(Some(AnimDir::Bottom), Some(3000), true)
            ),
            "<p:transition advClick=\"0\" advTm=\"3000\"><p:wipe dir=\"d\"/></p:transition>"
        );
        assert_eq!(
            x(
                SlideTransition::Split,
                &ext(Some(AnimDir::Top), None, false)
            ),
            "<p:transition><p:split orient=\"horz\" dir=\"out\"/></p:transition>"
        );
        assert_eq!(
            x(SlideTransition::None, &ext(None, Some(500), false)),
            "<p:transition advTm=\"500\"></p:transition>"
        );
        assert!(x(SlideTransition::Fade, &ext(None, Some(u32::MAX), false))
            .contains("advTm=\"86400000\""));
    }

    #[test]
    fn a_duration_is_a_p14_choice_with_a_fallback_and_is_clamped() {
        let mut e = ext(None, None, false);
        e.transition_ms = Some(2000);
        let xml = transition_xml(SlideTransition::Fade, &e, "");
        assert!(
            xml.contains("Requires=\"p14\"><p:transition spd=\"slow\" p14:dur=\"2000\"><p:fade/>")
        );
        assert!(xml.contains("<mc:Fallback><p:transition spd=\"slow\"><p:fade/>"));
        e.transition_ms = Some(u32::MAX);
        assert!(transition_xml(SlideTransition::Fade, &e, "").contains("p14:dur=\"60000\""));
    }

    #[test]
    fn the_reader_keeps_the_duration_across_the_fallback_copy() {
        let doc = "<p:sld xmlns:p=\"p\" xmlns:p14=\"q\"><mc:AlternateContent><mc:Choice><p:transition p14:dur=\"1500\"><p:wipe dir=\"d\"/></p:transition></mc:Choice><mc:Fallback><p:transition spd=\"slow\"><p:wipe dir=\"d\"/></p:transition></mc:Fallback></mc:AlternateContent></p:sld>";
        let mut reader = crate::xml_stream::XmlReader::new(doc);
        let mut tr = TransitionRead::default();
        let mut inside = false;
        while let Some(ev) = reader.next_event().expect("well formed") {
            match ev {
                crate::xml_stream::XmlEvent::Start { name, attrs } => {
                    let local = crate::xml_stream::local_name(name);
                    if local == "transition" {
                        inside = true;
                        tr.on_start(&attrs);
                    } else if inside {
                        tr.on_child(local, &attrs);
                    }
                }
                crate::xml_stream::XmlEvent::End(name)
                    if crate::xml_stream::local_name(name) == "transition" =>
                {
                    inside = false;
                }
                _ => {}
            }
        }
        assert_eq!(tr.duration_ms, Some(1500));
        assert_eq!(tr.transition, SlideTransition::Wipe);
        assert_eq!(tr.dir, Some(AnimDir::Bottom));
    }

    #[test]
    fn choice_timing_and_effect_survive_minimal_or_conflicting_fallback() {
        let doc = concat!(
            "<p:sld xmlns:p=\"p\" xmlns:p14=\"q\">",
            "<mc:AlternateContent>",
            "<mc:Choice><p:transition p14:dur=\"1500\" advClick=\"0\" advTm=\"4000\"><p:fade/></p:transition></mc:Choice>",
            "<mc:Fallback><p:transition spd=\"slow\" p14:dur=\"500\"><p:push dir=\"r\"/></p:transition></mc:Fallback>",
            "</mc:AlternateContent></p:sld>"
        );
        let mut reader = crate::xml_stream::XmlReader::new(doc);
        let mut tr = TransitionRead::default();
        let mut inside = false;
        while let Some(ev) = reader.next_event().expect("well formed") {
            match ev {
                crate::xml_stream::XmlEvent::Start { name, attrs } => {
                    let local = crate::xml_stream::local_name(name);
                    if local == "transition" {
                        inside = true;
                        tr.on_start(&attrs);
                    } else if inside {
                        tr.on_child(local, &attrs);
                    }
                }
                crate::xml_stream::XmlEvent::End(name) => {
                    if crate::xml_stream::local_name(name) == "transition" {
                        inside = false;
                    } else if inside {
                        tr.on_child_end();
                    }
                }
                _ => {}
            }
        }
        assert_eq!(tr.transition, SlideTransition::Fade);
        assert_eq!(tr.dir, None);
        assert_eq!(tr.duration_ms, Some(1500));
        assert!(tr.no_click_advance);
        assert_eq!(tr.advance_after_ms, Some(4000));
    }

    #[test]
    fn multi_choice_keeps_supported_choice_timing_and_explicit_adv_click() {
        // Explicit advClick="1" on an unsupported first Choice is preserved over Fallback's advClick="0",
        // while missing advTm is still filled from the fallback branch.
        let doc = concat!(
            "<p:sld xmlns:p=\"p\" xmlns:p14=\"q\">",
            "<mc:AlternateContent>",
            "<mc:Choice><p:transition p14:dur=\"1200\" advClick=\"1\"><p14:unknownAlien/></p:transition></mc:Choice>",
            "<mc:Fallback><p:transition spd=\"slow\" advClick=\"0\" advTm=\"3000\"><p:fade/></p:transition></mc:Fallback>",
            "</mc:AlternateContent></p:sld>"
        );
        let mut reader = crate::xml_stream::XmlReader::new(doc);
        let mut tr = TransitionRead::default();
        let mut inside = false;
        while let Some(ev) = reader.next_event().expect("well formed") {
            match ev {
                crate::xml_stream::XmlEvent::Start { name, attrs } => {
                    let local = crate::xml_stream::local_name(name);
                    if local == "transition" {
                        inside = true;
                        tr.on_start(&attrs);
                    } else if inside {
                        tr.on_child(local, &attrs);
                    }
                }
                crate::xml_stream::XmlEvent::End(name) => {
                    if crate::xml_stream::local_name(name) == "transition" {
                        inside = false;
                    } else if inside {
                        tr.on_child_end();
                    }
                }
                _ => {}
            }
        }
        assert_eq!(tr.transition, SlideTransition::Fade);
        assert_eq!(tr.duration_ms, Some(1200));
        assert!(!tr.no_click_advance);
        assert_eq!(tr.advance_after_ms, Some(3000));
    }

    #[test]
    fn hostile_durations_are_dropped() {
        for hostile in ["60001", "-5", "1e3", "abc", "4294967296"] {
            let doc = format!("<p:transition xmlns:p14=\"q\" p14:dur=\"{hostile}\"/>");
            let mut reader = crate::xml_stream::XmlReader::new(&doc);
            let mut tr = TransitionRead::default();
            if let Some(crate::xml_stream::XmlEvent::Start { attrs, .. }) =
                reader.next_event().expect("well formed")
            {
                tr.on_start(&attrs);
            }
            assert_eq!(tr.duration_ms, None, "{hostile}");
        }
    }
}
