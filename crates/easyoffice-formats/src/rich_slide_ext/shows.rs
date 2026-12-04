//! Object names and visibility, custom slide shows and sections of a slide deck (PD-445).
//!
//! Reuse (구현 원칙 3단계): (1) no maintained permissive Rust crate models PresentationML show lists or sections;
//! (2) the lists hang off the existing [`super::DeckSettings`] and are checked with the same fail-closed budgets as the guides;
//! (3) names and units follow ECMA-376 Part 1 §19.2.1.8 (`p:custShowLst`) and `[MS-PPTX]` `p14:sectionLst`; the object
//! name is `p:cNvPr@name` and the hidden flag `p:cNvPr@hidden`. A slide is named by its place in the deck (0-based), so a list
//! cannot point at a slide the deck lacks: readers drop such references, the checker refuses them.
//! ODF has no standard place for sections and none for a hidden shape: a section list is not saved to ODP, and a hidden object
//! is written as `draw:display="none"` (the attribute ODF 1.2 defines for layers, which some drawing programs also put on shapes).

use std::collections::HashSet;

use crate::EasyOfficeError;

/// Longest object, show or section name (in characters).
pub const MAX_SHAPE_NAME_CHARS: usize = 64;
/// Most custom shows a deck keeps.
pub const MAX_CUSTOM_SHOWS: usize = 64;
/// Most slide references one custom show keeps.
pub const MAX_SHOW_SLIDES: usize = 2_000;
/// Most sections a deck keeps.
pub const MAX_SECTIONS: usize = 128;

/// A named, ordered list of slides the show plays instead of the whole deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomShow {
    pub name: String,
    /// Places of the slides in the deck (0-based), in play order; one slide may appear more than once.
    pub slides: Vec<usize>,
}

/// A section: a named run of slides that starts at slide `first` and goes on to the next section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckSection {
    pub name: String,
    pub first: usize,
}

/// A name a file can carry: one line, trimmed and within `max` characters. `None` when nothing is left.
pub fn clean_name(raw: &str, max: usize) -> Option<String> {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.chars().take(max).collect())
}

/// Name for the entry that has none: `Show 2`.
fn fallback(prefix: &str, n: usize) -> String {
    format!("{prefix} {n}")
}

/// Custom shows as readers and the JSON door produce them: names cleaned and unique, references to slides past `slide_count`
/// dropped and a show left without slides dropped. Too many shows or references is refused (Fail-Closed).
pub fn finish_custom_shows(
    shows: Vec<CustomShow>,
    slide_count: usize,
) -> Result<Vec<CustomShow>, EasyOfficeError> {
    if shows.len() > MAX_CUSTOM_SHOWS || shows.iter().any(|s| s.slides.len() > MAX_SHOW_SLIDES) {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "사용자 지정 쇼 수나 쇼당 슬라이드 수가 상한({MAX_CUSTOM_SHOWS}/{MAX_SHOW_SLIDES})을 초과했습니다."
        )));
    }
    let mut taken = HashSet::new();
    let mut out = Vec::with_capacity(shows.len());
    for (i, show) in shows.into_iter().enumerate() {
        let slides: Vec<usize> = show
            .slides
            .into_iter()
            .filter(|&s| s < slide_count)
            .collect();
        if slides.is_empty() {
            continue;
        }
        let base =
            clean_name(&show.name, MAX_SHAPE_NAME_CHARS).unwrap_or_else(|| fallback("쇼", i + 1));
        let mut name = base.clone();
        let mut n = 2;
        while !taken.insert(name.clone()) {
            let suffix = format!(" ({n})");
            name = base
                .chars()
                .take(MAX_SHAPE_NAME_CHARS - suffix.len())
                .collect::<String>()
                + &suffix;
            n += 1;
        }
        out.push(CustomShow { name, slides });
    }
    Ok(out)
}

/// Sections as readers and the JSON door produce them: ordered by their first slide, one per first slide, those that start past
/// the last slide dropped, and a first section at slide 0 (`기본 구역`) when the first one starts later. Too many is refused.
pub fn finish_sections(
    sections: Vec<DeckSection>,
    slide_count: usize,
) -> Result<Vec<DeckSection>, EasyOfficeError> {
    if sections.len() > MAX_SECTIONS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "구역 수가 상한({MAX_SECTIONS})을 초과했습니다."
        )));
    }
    let mut live: Vec<DeckSection> = sections
        .into_iter()
        .filter(|s| s.first < slide_count)
        .collect();
    live.sort_by_key(|s| s.first);
    live.dedup_by_key(|s| s.first);
    if live.first().is_some_and(|s| s.first > 0) {
        live.insert(
            0,
            DeckSection {
                name: "기본 구역".to_string(),
                first: 0,
            },
        );
        live.truncate(MAX_SECTIONS);
    }
    for (i, s) in live.iter_mut().enumerate() {
        s.name =
            clean_name(&s.name, MAX_SHAPE_NAME_CHARS).unwrap_or_else(|| fallback("구역", i + 1));
    }
    Ok(live)
}

/// Checks the lists of a deck of `slide_count` slides as [`finish_custom_shows`] and [`finish_sections`] leave them.
pub(crate) fn validate_lists(
    shows: &[CustomShow],
    sections: &[DeckSection],
    slide_count: usize,
) -> Result<(), EasyOfficeError> {
    let bad = |msg: &str| Err(EasyOfficeError::InvalidArgument(msg.to_string()));
    if shows.len() > MAX_CUSTOM_SHOWS || sections.len() > MAX_SECTIONS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "사용자 지정 쇼나 구역 수가 상한을 초과했습니다.".to_string(),
        ));
    }
    let mut names = HashSet::new();
    for s in shows {
        if s.slides.is_empty() || s.slides.len() > MAX_SHOW_SLIDES {
            return bad("사용자 지정 쇼의 슬라이드는 1개 이상 상한 이하여야 합니다.");
        }
        if s.slides.iter().any(|&i| i >= slide_count) {
            return bad("사용자 지정 쇼가 없는 슬라이드를 가리킵니다.");
        }
        if clean_name(&s.name, MAX_SHAPE_NAME_CHARS).as_deref() != Some(s.name.as_str())
            || !names.insert(s.name.as_str())
        {
            return bad("사용자 지정 쇼 이름이 비었거나 중복이거나 너무 깁니다.");
        }
    }
    let mut prev = None;
    for s in sections {
        let ordered = prev.is_none_or(|p| s.first > p) && (prev.is_some() || s.first == 0);
        if !ordered || s.first >= slide_count {
            return bad("구역은 0번 슬라이드에서 시작해 순서대로 있어야 합니다.");
        }
        if clean_name(&s.name, MAX_SHAPE_NAME_CHARS).as_deref() != Some(s.name.as_str()) {
            return bad("구역 이름이 비었거나 너무 깁니다.");
        }
        prev = Some(s.first);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(name: &str, slides: &[usize]) -> CustomShow {
        CustomShow {
            name: name.to_string(),
            slides: slides.to_vec(),
        }
    }

    #[test]
    fn finish_drops_unknown_slides_and_empty_shows_and_uniquifies_names() {
        let out = finish_custom_shows(
            vec![show("A", &[0, 9, 1]), show("A", &[2]), show("B", &[7])],
            3,
        )
        .unwrap();
        assert_eq!(out, vec![show("A", &[0, 1]), show("A (2)", &[2])]);
    }

    #[test]
    fn finish_refuses_more_shows_or_references_than_the_limits() {
        let many = (0..=MAX_CUSTOM_SHOWS)
            .map(|i| show(&format!("s{i}"), &[0]))
            .collect();
        assert!(finish_custom_shows(many, 1).is_err());
        let long = vec![show("x", &vec![0; MAX_SHOW_SLIDES + 1])];
        assert!(finish_custom_shows(long, 1).is_err());
        let sections = (0..=MAX_SECTIONS)
            .map(|i| DeckSection {
                name: "s".into(),
                first: i,
            })
            .collect();
        assert!(finish_sections(sections, 1_000).is_err());
    }

    #[test]
    fn sections_are_ordered_deduplicated_and_start_at_the_first_slide() {
        let s = |n: &str, first| DeckSection {
            name: n.to_string(),
            first,
        };
        let out =
            finish_sections(vec![s("b", 3), s("a", 1), s("dup", 3), s("far", 99)], 5).unwrap();
        let firsts: Vec<usize> = out.iter().map(|x| x.first).collect();
        assert_eq!(firsts, vec![0, 1, 3]);
        assert_eq!(out[0].name, "기본 구역");
        assert!(validate_lists(&[], &out, 5).is_ok());
        assert!(validate_lists(&[], &[s("x", 2)], 5).is_err());
    }

    #[test]
    fn names_lose_control_characters_and_are_cut() {
        assert_eq!(clean_name(" a\u{0}b\n ", 64).as_deref(), Some("ab"));
        assert_eq!(clean_name("\n\t", 64), None);
        assert_eq!(
            clean_name(&"가".repeat(200), 64).unwrap().chars().count(),
            64
        );
    }
}
