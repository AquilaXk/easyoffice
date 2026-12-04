//! The 동작 of a slide object (삽입 > 링크 > 동작), PD-455: what a click on the object, or the pointer coming over it, does in the
//! slide show. Only a jump to a slide is an action: next, previous, first, last, or one slide by its place. Running a program or
//! a macro, opening a file or an address are not actions here (a document that carries one could run code of its own), so a
//! file that asks for one is read as an object without action.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML actions; (2) the shape writer and reader of the deck
//! take the two attributes in (`pptx_action.rs`); (3) the action names are the ECMA-376 Part 1 `ppaction://` values of
//! `a:hlinkClick` (`hlinkshowjump?jump=` and `hlinksldjump`).

use super::ElementFx;
use crate::EasyOfficeError;

/// Where an action takes the show. `Slide` is the place of a slide in the deck, counted from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideJump {
    Next,
    Previous,
    First,
    Last,
    Slide(u16),
}

impl SlideJump {
    /// The name on the save wire: `next`, `previous`, `first`, `last`, or `slide:N` with N counted from 1.
    pub fn to_wire(self) -> String {
        match self {
            Self::Next => "next".to_string(),
            Self::Previous => "previous".to_string(),
            Self::First => "first".to_string(),
            Self::Last => "last".to_string(),
            Self::Slide(i) => format!("slide:{}", u32::from(i) + 1),
        }
    }

    /// The jump a wire name stands for; `None` for any other text (the slide number has to be plain digits from 1).
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "next" => Some(Self::Next),
            "previous" => Some(Self::Previous),
            "first" => Some(Self::First),
            "last" => Some(Self::Last),
            _ => {
                let n = s.strip_prefix("slide:")?;
                let plain = !n.is_empty() && n.len() <= 5 && n.bytes().all(|b| b.is_ascii_digit());
                let place: u32 = n.parse().ok().filter(|_| plain)?;
                u16::try_from(place.checked_sub(1)?).ok().map(Self::Slide)
            }
        }
    }
}

/// The actions of one object: on a click and when the pointer is over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlideAction {
    pub click: Option<SlideJump>,
    pub hover: Option<SlideJump>,
}

impl SlideAction {
    pub fn is_none(&self) -> bool {
        self.click.is_none() && self.hover.is_none()
    }
}

/// Refuses an action that jumps to a slide the deck does not have.
pub(crate) fn check_actions(fx: &[ElementFx], slide_count: usize) -> Result<(), EasyOfficeError> {
    let bad = fx
        .iter()
        .flat_map(|f| [f.action.click, f.action.hover])
        .flatten()
        .any(|j| matches!(j, SlideJump::Slide(i) if usize::from(i) >= slide_count));
    if bad {
        return Err(EasyOfficeError::InvalidArgument(
            "슬라이드 동작이 덱에 없는 슬라이드로 이동합니다.".to_string(),
        ));
    }
    Ok(())
}
