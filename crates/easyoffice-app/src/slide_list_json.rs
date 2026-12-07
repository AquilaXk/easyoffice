//! JSON form of the object names and hidden flags, custom slide shows and sections of a deck (PD-445).
//!
//! An element carries `name` (at most [`MAX_SHAPE_NAME_CHARS`] characters, cut when longer) and `hidden`; the deck carries
//! `customShows` (`[{ "name", "slides": [place…] }]`) and `sections` (`[{ "name", "first" }]`). A place is a 0-based slide
//! number: one past the last slide is dropped, a list past its limit or a value that is not a whole number is refused.

use std::fmt::Write;

use easyoffice_formats::{
    clean_name, finish_custom_shows, finish_sections, CustomShow, DeckSection, DeckSettings,
    EasyOfficeError, ElementFx, StrictJsonValue, MAX_ALT_TEXT_BYTES, MAX_CUSTOM_SHOWS,
    MAX_SECTIONS, MAX_SHAPE_NAME_CHARS, MAX_SHOW_SLIDES,
};

use crate::convert_structured::{as_array, as_object, field, invalid, opt_str, JsonObject};

/// The `name`, `alt` (for non-image objects), and `hidden` of an element object as an effect entry.
pub(crate) fn parse_object_look(
    obj: &JsonObject,
    id: &str,
    is_image: bool,
) -> Result<Option<ElementFx>, EasyOfficeError> {
    let name = opt_str(obj, "name")?.and_then(|n| clean_name(n, MAX_SHAPE_NAME_CHARS));
    let alt = if is_image {
        None
    } else {
        match opt_str(obj, "alt")? {
            None => None,
            Some(s) if s.len() > MAX_ALT_TEXT_BYTES => {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "슬라이드 대체 텍스트 길이가 허용 상한({MAX_ALT_TEXT_BYTES}바이트)을 초과했습니다."
                )));
            }
            Some(s) => {
                let cleaned: String = s.trim().chars().filter(|c| !c.is_control()).collect();
                (!cleaned.is_empty()).then_some(cleaned)
            }
        }
    };
    let hidden = match field(obj, "hidden") {
        None => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| invalid("슬라이드 개체 'hidden'은 true/false여야 합니다."))?,
    };
    if name.is_none() && alt.is_none() && !hidden {
        return Ok(None);
    }
    let mut fx = ElementFx::new(id);
    fx.name = name;
    fx.alt = alt;
    fx.hidden = hidden;
    Ok(Some(fx))
}

/// Puts the name, alt, and hidden flag of `look` on the entry of `fxs` for the same element.
pub(crate) fn merge_object_look(fxs: &mut Vec<ElementFx>, look: ElementFx) {
    match fxs.iter_mut().find(|f| f.id == look.id) {
        Some(f) => {
            f.name = look.name;
            f.alt = look.alt;
            f.hidden = look.hidden;
        }
        None => fxs.push(look),
    }
}

/// `,"name":…,"alt":…,"hidden":true` of an element, each only when set.
pub(crate) fn write_object_look(out: &mut String, fx: &ElementFx, push_str: fn(&mut String, &str)) {
    if let Some(name) = &fx.name {
        out.push_str(",\"name\":");
        push_str(out, name);
    }
    if let Some(alt) = &fx.alt {
        out.push_str(",\"alt\":");
        push_str(out, alt);
    }
    if fx.hidden {
        out.push_str(",\"hidden\":true");
    }
}

fn place(v: &StrictJsonValue) -> Result<Option<usize>, EasyOfficeError> {
    let StrictJsonValue::Number(raw) = v else {
        return Err(invalid("슬라이드 번호는 숫자여야 합니다."));
    };
    let n = raw
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && n.fract() == 0.0 && *n >= 0.0)
        .ok_or_else(|| invalid("슬라이드 번호는 0 이상의 정수여야 합니다."))?;
    Ok((n < 1e9).then_some(n as usize))
}

/// `customShows` and `sections` of the deck object for a deck of `slide_count` slides, checked as the file readers do.
pub(crate) fn parse_show_lists(
    obj: &JsonObject,
    slide_count: usize,
) -> Result<(Vec<CustomShow>, Vec<DeckSection>), EasyOfficeError> {
    let mut shows = Vec::new();
    if let Some(v) = field(obj, "customShows") {
        let list = as_array(v, "customShows")?;
        if list.len() > MAX_CUSTOM_SHOWS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "사용자 지정 쇼 수가 상한({MAX_CUSTOM_SHOWS})을 초과했습니다."
            )));
        }
        for item in list {
            let o = as_object(item, "customShows")?;
            let refs = as_array(
                field(o, "slides")
                    .ok_or_else(|| invalid("사용자 지정 쇼에 'slides'가 필요합니다."))?,
                "slides",
            )?;
            if refs.len() > MAX_SHOW_SLIDES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "사용자 지정 쇼의 슬라이드 수가 상한({MAX_SHOW_SLIDES})을 초과했습니다."
                )));
            }
            shows.push(CustomShow {
                name: opt_str(o, "name")?.unwrap_or("").to_string(),
                slides: refs
                    .iter()
                    .map(place)
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .flatten()
                    .collect(),
            });
        }
    }
    let mut sections = Vec::new();
    if let Some(v) = field(obj, "sections") {
        let list = as_array(v, "sections")?;
        if list.len() > MAX_SECTIONS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "구역 수가 상한({MAX_SECTIONS})을 초과했습니다."
            )));
        }
        for item in list {
            let o = as_object(item, "sections")?;
            let first = field(o, "first").ok_or_else(|| invalid("구역에 'first'가 필요합니다."))?;
            if let Some(first) = place(first)? {
                sections.push(DeckSection {
                    name: opt_str(o, "name")?.unwrap_or("").to_string(),
                    first,
                });
            }
        }
    }
    Ok((
        finish_custom_shows(shows, slide_count)?,
        finish_sections(sections, slide_count)?,
    ))
}

/// `,"customShows":[…],"sections":[…]` of the deck settings, each only when the deck has some.
pub(crate) fn write_show_lists(
    out: &mut String,
    settings: &DeckSettings,
    push_str: fn(&mut String, &str),
) {
    if !settings.custom_shows.is_empty() {
        out.push_str(",\"customShows\":[");
        for (i, show) in settings.custom_shows.iter().enumerate() {
            out.push_str(if i > 0 { ",{\"name\":" } else { "{\"name\":" });
            push_str(out, &show.name);
            out.push_str(",\"slides\":[");
            for (k, s) in show.slides.iter().enumerate() {
                let _ = write!(out, "{}{s}", if k > 0 { "," } else { "" });
            }
            out.push_str("]}");
        }
        out.push(']');
    }
    if !settings.sections.is_empty() {
        out.push_str(",\"sections\":[");
        for (i, sec) in settings.sections.iter().enumerate() {
            out.push_str(if i > 0 { ",{\"name\":" } else { "{\"name\":" });
            push_str(out, &sec.name);
            let _ = write!(out, ",\"first\":{}}}", sec.first);
        }
        out.push(']');
    }
}
