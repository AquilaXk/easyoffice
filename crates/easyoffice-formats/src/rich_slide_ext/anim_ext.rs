//! Which animation effects the editor offers for each class, and the effect option each of them takes (PD-455).
//!
//! The effect options are the ones the standard presentation menus put under `효과 옵션`: the shape of a `도형` (원, 상자,
//! 마름모, 더하기), the number of spokes of a `바퀴` (1, 2, 3, 4, 8) and the way a `분할` opens (세로 안쪽, 세로 바깥쪽, 가로
//! 안쪽, 가로 바깥쪽). The other effects take none (`option` is 0). `도형` goes in with an entrance and out with an exit.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML timing; (2) the animation model, the timing writer
//! and the reader of the deck are extended as they are; (3) the preset numbers are the `TimeEffectID` values of the binary
//! presentation format specification (MS-PPT 2.8.23), which the OOXML `presetID` shares.

use super::{AnimClass, AnimEffect};

/// Spokes a wheel can have.
pub const WHEEL_SPOKES: [u8; 5] = [1, 2, 3, 4, 8];
/// Shapes of the `도형` effect, in the order of `option`: circle, box, diamond, plus.
pub const SHAPE_FILTERS: [&str; 4] = ["circle", "box", "diamond", "plus"];
/// Ways a `분할` opens, in the order of `option`: horizontal in, horizontal out, vertical in, vertical out.
pub const SPLIT_FILTERS: [&str; 4] = [
    "barn(inHorizontal)",
    "barn(outHorizontal)",
    "barn(inVertical)",
    "barn(outVertical)",
];

impl AnimClass {
    /// Effects the standard presentation menus offer for the class: appear, fade, fly, wipe, zoom, shape, wheel, split and float
    /// for entrance and exit; spin, grow/shrink, pulse, line color and teeter for emphasis.
    pub fn allows(self, effect: AnimEffect) -> bool {
        match self {
            Self::Emphasis => effect.is_emphasis(),
            Self::Path => effect == AnimEffect::MotionPath,
            _ => !effect.is_emphasis() && effect != AnimEffect::MotionPath,
        }
    }
}

impl AnimEffect {
    /// An effect of the emphasis class.
    pub const fn is_emphasis(self) -> bool {
        matches!(
            self,
            Self::Spin | Self::GrowShrink | Self::Pulse | Self::LineColor | Self::Teeter
        )
    }

    /// True when `option` is one the effect takes.
    pub fn option_ok(self, option: u8) -> bool {
        match self {
            Self::Shape | Self::Split => usize::from(option) < SHAPE_FILTERS.len(),
            Self::Wheel => WHEEL_SPOKES.contains(&option),
            _ => option == 0,
        }
    }

    /// The option an effect gets when it is added: a four spoke wheel, a circle, and a split that opens in (out for an exit).
    pub fn default_option(self, class: AnimClass) -> u8 {
        match (self, class) {
            (Self::Wheel, _) => 4,
            (Self::Split, AnimClass::Exit) => 3,
            (Self::Split, _) => 2,
            _ => 0,
        }
    }

    /// An effect an ODP can hold (the presentation preset names of the ODF animation vocabulary the editor writes); the others
    /// are left out of an ODP save, which says so.
    pub const fn in_odp(self) -> bool {
        matches!(
            self,
            Self::Appear
                | Self::Fade
                | Self::Fly
                | Self::Wipe
                | Self::Zoom
                | Self::Spin
                | Self::GrowShrink
                | Self::MotionPath
        )
    }
}
