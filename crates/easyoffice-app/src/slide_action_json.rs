//! JSON form of the 동작 of a slide object (PD-455): `"actionClick"` and `"actionHover"` on an element object, each `next`,
//! `previous`, `first`, `last` or `slide:N` (N counted from 1). Parsing is Fail-Closed: any other text, or a value that is not a
//! string, refuses the save; a jump to a slide the deck does not have is refused by the deck validator.

use std::fmt::Write;

use easyoffice_formats::{EasyOfficeError, SlideAction, SlideJump};

use crate::convert_structured::{invalid, opt_str, JsonObject};

fn jump(obj: &JsonObject, key: &str) -> Result<Option<SlideJump>, EasyOfficeError> {
    opt_str(obj, key)?
        .map(|s| {
            SlideJump::from_wire(s)
                .ok_or_else(|| invalid(format!("지원하지 않는 슬라이드 동작 '{key}': {s}")))
        })
        .transpose()
}

/// The action an element object asks for; none when it has neither key.
pub(crate) fn parse_action(obj: &JsonObject) -> Result<SlideAction, EasyOfficeError> {
    Ok(SlideAction {
        click: jump(obj, "actionClick")?,
        hover: jump(obj, "actionHover")?,
    })
}

/// `,"actionClick":"…","actionHover":"…"` of an element object; nothing for an object without action.
pub(crate) fn write_action(out: &mut String, action: &SlideAction) {
    for (key, jump) in [("actionClick", action.click), ("actionHover", action.hover)] {
        if let Some(jump) = jump {
            let _ = write!(out, ",\"{key}\":\"{}\"", jump.to_wire());
        }
    }
}
