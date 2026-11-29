//! Slide model parts of PD-407: the equation of a text box (`SlideMath`), the text effects of WordArt (`TextEffects`) and the
//! motion path of an animation. Each is bounded and validated fail-closed, so a hostile PPTX or save request cannot carry
//! an unbounded equation, an unknown warp preset, a path with thousands of commands or a number that is not finite.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML equations or text warps, and the formats crate
//! already holds the equation reader of the word processor (`checked_omml`, ECMA-376 Part 1 22.1 and MS-ODRAWXML `a14:m`);
//! (2) the dependencies already in use cover the XML and the image budget; (3) the warp preset names are the ECMA-376 Part 1
//! 20.1.10.76 `ST_TextShapeType` values (`presetTextWarpDefinitions.xml`), the path grammar is ECMA-376 Part 1 19.5.80
//! `p:animMotion` (`M`, `L`, `C`, `Z`, `E`, in fractions of the slide size).

use super::{check_range, SlideOutline, SlideShadow};
use crate::rich_document::normalize_hex_color;
use crate::{EasyOfficeError, RichImage};

/// `ST_TextShapeType` values the editor offers, in the order of the gallery (`textNoShape` is "no warp").
pub const TEXT_WARP_PRESETS: [&str; 40] = [
    "textPlain",
    "textStop",
    "textTriangle",
    "textTriangleInverted",
    "textChevron",
    "textChevronInverted",
    "textRingInside",
    "textRingOutside",
    "textArchUp",
    "textArchDown",
    "textCircle",
    "textButton",
    "textArchUpPour",
    "textArchDownPour",
    "textCirclePour",
    "textButtonPour",
    "textCurveUp",
    "textCurveDown",
    "textCanUp",
    "textCanDown",
    "textWave1",
    "textWave2",
    "textDoubleWave1",
    "textWave4",
    "textInflate",
    "textDeflate",
    "textInflateBottom",
    "textDeflateBottom",
    "textInflateTop",
    "textDeflateTop",
    "textDeflateInflate",
    "textDeflateInflateDeflate",
    "textFadeRight",
    "textFadeLeft",
    "textFadeUp",
    "textFadeDown",
    "textSlantUp",
    "textSlantDown",
    "textCascadeUp",
    "textCascadeDown",
];

/// Guide values of a warp are angles (60000ths of a degree, below one turn) or ratios (100000 is the whole); this bounds both.
pub const MAX_WARP_ADJ: i32 = 21_600_000;
/// A warp has at most two adjust values (`adj` or `adj1`, `adj2`).
pub const MAX_WARP_ADJUSTS: usize = 2;
pub const MAX_GLOW_PT: f64 = 150.0;
pub const MAX_REFLECTION_DIST_PT: f64 = 100.0;

/// The warp of the text (`a:prstTxWarp`): a preset and its adjust values by name.
#[derive(Debug, Clone, PartialEq)]
pub struct TextWarp {
    pub preset: String,
    pub adj: Vec<(String, i32)>,
}

/// Reflection under the text (`a:reflection`): the start opacity and the part of the text that is mirrored.
#[derive(Debug, Clone, PartialEq)]
pub struct TextReflection {
    pub alpha_pct: u8,
    pub size_pct: u8,
    pub dist_pt: f64,
}

/// Glow around the text (`a:glow`).
#[derive(Debug, Clone, PartialEq)]
pub struct TextGlow {
    pub color: String,
    pub radius_pt: f64,
    pub alpha_pct: u8,
}

/// WordArt: the text outline and effects of the run properties (`a:rPr`) and the warp of the body (`a:bodyPr`); the text
/// fill is the element's text color.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextEffects {
    pub warp: Option<TextWarp>,
    pub outline: Option<SlideOutline>,
    pub shadow: Option<SlideShadow>,
    pub reflection: Option<TextReflection>,
    pub glow: Option<TextGlow>,
}

impl TextWarp {
    /// A preset the editor knows, with only the adjust values that name one of its guides.
    pub fn checked(preset: &str, adj: &[(String, i32)]) -> Option<Self> {
        if !TEXT_WARP_PRESETS.contains(&preset) || adj.len() > MAX_WARP_ADJUSTS {
            return None;
        }
        let known = |n: &str| matches!(n, "adj" | "adj1" | "adj2");
        adj.iter()
            .all(|(n, v)| known(n) && v.abs() <= MAX_WARP_ADJ)
            .then(|| Self {
                preset: preset.to_string(),
                adj: adj.to_vec(),
            })
    }
}

impl TextEffects {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Every bound the writers and the readers rely on: a known warp, colors, and numbers in range.
    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        let bad = |what: &str| {
            EasyOfficeError::InvalidArgument(format!(
                "슬라이드 글자 효과 {what}이(가) 올바르지 않습니다."
            ))
        };
        if let Some(w) = &self.warp {
            if TextWarp::checked(&w.preset, &w.adj).is_none() {
                return Err(bad("변환"));
            }
        }
        for color in self
            .outline
            .as_ref()
            .map(|o| &o.color)
            .into_iter()
            .chain(self.glow.as_ref().map(|g| &g.color))
        {
            if normalize_hex_color(color).is_none() {
                return Err(bad("색"));
            }
        }
        if let Some(o) = &self.outline {
            check_range(o.width_pt, 24.0, "슬라이드 글자 윤곽선 두께")?;
        }
        if let Some(s) = &self.shadow {
            check_range(s.blur_pt, super::MAX_SHADOW_PT, "슬라이드 글자 그림자 흐림")?;
            check_range(s.dist_pt, super::MAX_SHADOW_PT, "슬라이드 글자 그림자 거리")?;
            if s.alpha_pct > 100 || !s.angle_deg.is_finite() || !(0.0..360.0).contains(&s.angle_deg)
            {
                return Err(bad("그림자"));
            }
        }
        if let Some(r) = &self.reflection {
            check_range(r.dist_pt, MAX_REFLECTION_DIST_PT, "슬라이드 글자 반사 거리")?;
            if r.alpha_pct > 100 || r.size_pct > 100 {
                return Err(bad("반사"));
            }
        }
        if let Some(g) = &self.glow {
            check_range(g.radius_pt, MAX_GLOW_PT, "슬라이드 글자 네온 크기")?;
            if g.alpha_pct > 100 {
                return Err(bad("네온"));
            }
        }
        Ok(())
    }
}

/// An equation of a text box: the checked OMML (`m:oMath` or `m:oMathPara`, `checked_omml`), its linear text and, when the
/// file came with one, the picture a reader without equations shows (`mc:Fallback`).
#[derive(Debug, Clone, PartialEq)]
pub struct SlideMath {
    pub omml: String,
    pub text: String,
    pub fallback: Option<RichImage>,
}

impl SlideMath {
    /// The equation of `omml` when it passes every bound of the word processor's reader; its text is the one the reader found.
    pub fn checked(omml: &str, fallback: Option<RichImage>) -> Option<Self> {
        crate::rich_word_blocks::checked_omml(omml).map(|(omml, text)| Self {
            omml,
            text,
            fallback,
        })
    }

    pub(super) fn validate(&self) -> Result<(), EasyOfficeError> {
        match crate::rich_word_blocks::checked_omml(&self.omml) {
            Some((omml, text)) if omml == self.omml && text == self.text => Ok(()),
            _ => Err(EasyOfficeError::InvalidArgument(
                "슬라이드 수식(OMML)이 올바르지 않거나 허용 범위를 벗어났습니다.".to_string(),
            )),
        }
    }
}

/// Most commands, characters and absolute coordinate of a motion path.
pub const MAX_PATH_COMMANDS: usize = 256;
pub const MAX_PATH_CHARS: usize = 8192;
pub const MAX_PATH_COORD: f64 = 20.0;

/// The motion path of `p:animMotion` in its canonical text: `M x y`, then `L x y` and `C x1 y1 x2 y2 x y` segments with
/// `Z` for closing and a final `E`; coordinates are fractions of the slide width and height with at most six decimals. The
/// whole path has to be well formed (a segment per its argument count, a `M` first, no coordinate beyond [`MAX_PATH_COORD`]),
/// else it is `None` and the animation is not kept.
pub fn canonical_motion_path(raw: &str) -> Option<String> {
    if raw.len() > MAX_PATH_CHARS {
        return None;
    }
    let mut out = String::new();
    let mut tokens = raw.split_ascii_whitespace().peekable();
    let (mut commands, mut moved) = (0usize, false);
    while let Some(cmd) = tokens.next() {
        let args = match cmd {
            "M" => 2,
            "L" => 2,
            "C" => 6,
            "Z" | "E" => 0,
            _ => return None,
        };
        commands += 1;
        if commands > MAX_PATH_COMMANDS || (!moved && cmd != "M") {
            return None;
        }
        moved = true;
        if cmd == "E" {
            break;
        }
        out.push_str(cmd);
        for _ in 0..args {
            let v: f64 = tokens.next()?.parse().ok()?;
            if !v.is_finite() || v.abs() > MAX_PATH_COORD {
                return None;
            }
            let v = (v * 1e6).round() / 1e6;
            out.push(' ');
            out.push_str(&format!("{}", if v == 0.0 { 0.0 } else { v }));
        }
        out.push(' ');
    }
    // Anything after `E` is not a path of this animation.
    if tokens.next().is_some() || !moved || !out.starts_with("M ") {
        return None;
    }
    out.push('E');
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_canonical_and_bounded() {
        assert_eq!(
            canonical_motion_path("M 0 0 L 0.25 -0.5 E").as_deref(),
            Some("M 0 0 L 0.25 -0.5 E")
        );
        assert_eq!(
            canonical_motion_path("M 0 0 C 0.1 0.1 0.2 0.2 0.3 0.3 Z").as_deref(),
            Some("M 0 0 C 0.1 0.1 0.2 0.2 0.3 0.3 Z E")
        );
        for bad in [
            "",
            "L 0 0 E",
            "M 0 E",
            "M 0 0 X 1 1 E",
            "M 0 0 L nan 0 E",
            "M 0 0 L 99 0 E",
            "M 0 0 E M 1 1",
            "m 0 0 E",
        ] {
            assert_eq!(canonical_motion_path(bad), None, "{bad}");
        }
        let long = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(MAX_PATH_COMMANDS));
        assert_eq!(canonical_motion_path(&long), None);
    }

    #[test]
    fn warp_presets_and_adjusts_are_checked() {
        assert!(TextWarp::checked("textArchUp", &[("adj".into(), 10_800_000)]).is_some());
        assert!(TextWarp::checked("textArchUp", &[("adj".into(), 30_000_000)]).is_none());
        assert!(TextWarp::checked("textEvil", &[]).is_none());
        assert!(TextWarp::checked("textWave1", &[("x".into(), 1)]).is_none());
    }
}
