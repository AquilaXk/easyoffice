//! PresentationML reader of the equation of a text box (PD-407): the `mc:AlternateContent` whose `mc:Choice Requires="a14"` holds
//! a `p:sp` with `a14:m` (OMML, ECMA-376 Part 1 22.1 inside MS-ODRAWXML 2.3 `a14:m`), and whose `mc:Fallback` holds the
//! picture that a reader without equations shows. The equation passes the same reader and bounds as the word processor's
//! (`read_math`: 32 KiB, depth 24, 2,000 elements, known OMML names only); one that does not is left out, as before this
//! reader existed. The choice's shape is read by the ordinary shape reader, so its frame, size and text style are the text
//! box's own.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads `a14:m`; (2) the shape reader, the picture reader and the OMML
//! reader of the word processor are used as they are; (3) nothing is ported.

use super::{parse_pic, GroupFrame, SlideCtx};
use crate::pptx_shape_read::{parse_sp, ParsedSp};
use crate::rich_read_ooxml::read_math;
use crate::rich_slide::SlideElement;
use crate::rich_slide_ext::SlideMath;
use crate::xml_stream::{attr, XmlEvent};
use crate::{EasyOfficeError, RichImage};

/// An equation as read: the text box that holds it, the equation and the events of the shape it came from.
pub(super) struct ReadMath<'a, 'e> {
    pub element: SlideElement,
    pub math: SlideMath,
    pub shape: &'a [XmlEvent<'e>],
}

/// Every element named `name` (any prefix when `exact` is false, the whole name when true) as the events from its start to its end.
fn subtrees<'a, 'e>(
    events: &'a [XmlEvent<'e>],
    matches: impl Fn(&str) -> bool,
) -> Vec<&'a [XmlEvent<'e>]> {
    let mut found = Vec::new();
    let (mut depth, mut open_at) = (0usize, None::<(usize, usize)>);
    for (i, ev) in events.iter().enumerate() {
        match ev {
            XmlEvent::Start { name, .. } => {
                if open_at.is_none() && matches(name) {
                    open_at = Some((i, depth));
                }
                depth += 1;
            }
            XmlEvent::End(_) => {
                depth = depth.saturating_sub(1);
                if let Some((start, at)) = open_at {
                    if depth == at {
                        found.push(&events[start..=i]);
                        open_at = None;
                    }
                }
            }
            XmlEvent::Text(_) => {}
        }
    }
    found
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The equation of an `mc:AlternateContent` subtree, or `None` when it holds none the editor keeps.
pub(super) fn read_alternate_math<'a, 'e>(
    events: &'a [XmlEvent<'e>],
    fallback_id: &str,
    ctx: &mut SlideCtx<'_>,
    groups: &[GroupFrame],
) -> Result<Option<ReadMath<'a, 'e>>, EasyOfficeError> {
    let choice = subtrees(events, |n| local(n) == "Choice")
        .into_iter()
        .find(|c| {
            matches!(c.first(), Some(XmlEvent::Start { attrs, .. })
            if attr(attrs, "Requires").is_some_and(|r| r.split_whitespace().any(|p| p == "a14")))
        });
    let Some(shape) = choice.and_then(|c| subtrees(c, |n| local(n) == "sp").into_iter().next())
    else {
        return Ok(None);
    };
    let Some(math_events) = subtrees(shape, |n| n == "a14:m").into_iter().next() else {
        return Ok(None);
    };
    let Some((omml, text)) = read_math(&math_events[1..math_events.len() - 1]) else {
        return Ok(None);
    };
    let ParsedSp::Element(mut element @ SlideElement::TextBox { .. }) =
        parse_sp(shape, fallback_id, ctx, groups)?
    else {
        return Ok(None);
    };
    if let SlideElement::TextBox { text: shown, .. } = &mut element {
        shown.clone_from(&text);
    }
    let mut fallback: Option<RichImage> = None;
    let picture = subtrees(events, |n| local(n) == "Fallback")
        .into_iter()
        .next()
        .and_then(|f| subtrees(f, |n| local(n) == "pic").into_iter().next());
    if let Some(pic) = picture {
        if let Some((SlideElement::Image { image, .. }, _)) =
            parse_pic(pic, fallback_id, ctx, groups)?
        {
            fallback = Some(image);
        }
    }
    Ok(Some(ReadMath {
        element,
        math: SlideMath {
            omml,
            text,
            fallback,
        },
        shape,
    }))
}
