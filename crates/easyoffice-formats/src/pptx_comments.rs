//! PresentationML comments (`ppt/comments/comment<N>.xml` with `p:cmLst`, `ppt/commentAuthors.xml` with `p:cmAuthorLst`) of the
//! 메모 of a slide, PD-449. The writer plans the author list of the whole deck and the `idx` each author's comments carry; the
//! reader keeps what the editor can hold: a comment with an author that is not in the author list, an empty text or a text over
//! the limit is left out (it cannot be shown whole), and a list over the limits refuses the file (Fail-Closed).
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML comments; (2) the element scanner, the sanitizer and
//! the relationship writer of the deck are used as they are; (3) the element and attribute names are ECMA-376 Part 1 19.4
//! (`p:cm`, `p:cmAuthor`, `p:pos`, `p:text`), the legacy format every presentation program reads.

use std::collections::HashMap;
use std::fmt::Write;

use crate::decode_budget::DecodeBudget;
use crate::ooxml_presentation::{utf8_entry, PML_NS};
use crate::rich_slide::RichSlideDeck;
use crate::rich_slide_ext::{
    clean_comment_author, clean_comment_date, SlideComment, MAX_COMMENT_TEXT_BYTES,
    MAX_DECK_COMMENTS, MAX_SLIDE_COMMENTS,
};
use crate::rtf_xml_helpers::{extract_attr_from_fragment, extract_balanced_elements};
use crate::{EasyOfficeError, XmlSanitizer, ZipArchiveEntry};

pub(crate) const COMMENT_AUTHORS_PATH: &str = "ppt/commentAuthors.xml";
pub(crate) const COMMENT_AUTHORS_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml";
pub(crate) const COMMENTS_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.comments+xml";
/// Presentation programs colour the authors of a deck by cycling through eight colours (`clrIdx`).
const AUTHOR_COLORS: usize = 8;

/// The content type overrides of the comment parts of `deck`: the author list and each slide's comments.
pub(crate) fn content_types(deck: &RichSlideDeck) -> String {
    let mut ct = String::new();
    if !author_counts(deck).is_empty() {
        let _ = write!(
            ct,
            "<Override PartName=\"/{COMMENT_AUTHORS_PATH}\" ContentType=\"{COMMENT_AUTHORS_CT}\"/>"
        );
    }
    for (n, _) in slide_comment_parts(deck) {
        let _ = write!(
            ct,
            "<Override PartName=\"/ppt/comments/comment{n}.xml\" ContentType=\"{COMMENTS_CT}\"/>"
        );
    }
    ct
}

/// The relationship of the presentation to its author list; none when the deck has no comment.
pub(crate) fn presentation_rels(deck: &RichSlideDeck) -> Vec<(String, &'static str, String)> {
    authors_xml(deck)
        .map(|_| {
            vec![(
                "rIdCommentAuthors1".to_string(),
                "commentAuthors",
                "commentAuthors.xml".to_string(),
            )]
        })
        .unwrap_or_default()
}

/// The author list part of `deck`, ready for the package; none when the deck has no comment.
pub(crate) fn author_entries(deck: &RichSlideDeck) -> Vec<(String, Vec<u8>)> {
    authors_xml(deck)
        .map(|xml| vec![(COMMENT_AUTHORS_PATH.to_string(), xml.into_bytes())])
        .unwrap_or_default()
}

/// The authors of a deck in the order they first appear, with how many comments each wrote.
fn author_counts(deck: &RichSlideDeck) -> Vec<(&str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for c in deck.slides.iter().flat_map(|s| &s.ext.comments) {
        match counts.iter_mut().find(|(name, _)| *name == c.author) {
            Some((_, n)) => *n += 1,
            None => counts.push((c.author.as_str(), 1)),
        }
    }
    counts
}

fn initials(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .take(2)
        .collect()
}

/// `ppt/commentAuthors.xml`, or `None` when the deck has no comment.
pub(crate) fn authors_xml(deck: &RichSlideDeck) -> Option<String> {
    let counts = author_counts(deck);
    if counts.is_empty() {
        return None;
    }
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:cmAuthorLst {PML_NS}>"
    );
    for (id, (name, n)) in counts.iter().enumerate() {
        let _ = write!(
            xml,
            "<p:cmAuthor id=\"{id}\" name=\"{}\" initials=\"{}\" lastIdx=\"{n}\" clrIdx=\"{}\"/>",
            XmlSanitizer::escape(name),
            XmlSanitizer::escape(&initials(name)),
            id % AUTHOR_COLORS
        );
    }
    xml.push_str("</p:cmAuthorLst>");
    Some(xml)
}

/// The comment part of every slide that has comments, as `(slide number, xml)`. An author's comments are numbered `1..` in
/// the order of the deck, which is what `lastIdx` of the author list counts up to.
pub(crate) fn slide_comment_parts(deck: &RichSlideDeck) -> Vec<(usize, String)> {
    let ids: HashMap<&str, usize> = author_counts(deck)
        .into_iter()
        .enumerate()
        .map(|(id, (name, _))| (name, id))
        .collect();
    let mut next_idx = vec![0usize; ids.len()];
    let mut parts = Vec::new();
    for (i, slide) in deck.slides.iter().enumerate() {
        if slide.ext.comments.is_empty() {
            continue;
        }
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:cmLst {PML_NS}>"
        );
        for c in &slide.ext.comments {
            let id = ids[c.author.as_str()];
            next_idx[id] += 1;
            let dt = if c.date.is_empty() {
                String::new()
            } else {
                format!(" dt=\"{}\"", c.date)
            };
            let _ = write!(
                xml,
                "<p:cm authorId=\"{id}\"{dt} idx=\"{}\"><p:pos x=\"10\" y=\"10\"/><p:text>{}</p:text></p:cm>",
                next_idx[id],
                XmlSanitizer::escape(&c.text)
            );
        }
        xml.push_str("</p:cmLst>");
        parts.push((i + 1, xml));
    }
    parts
}

/// The authors of the package by id; none when it has no `ppt/commentAuthors.xml`.
pub(crate) fn read_authors(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    budget: &mut DecodeBudget,
) -> Result<HashMap<u32, String>, EasyOfficeError> {
    let Some(entry) = entries.get(COMMENT_AUTHORS_PATH) else {
        return Ok(HashMap::new());
    };
    let xml = utf8_entry(entry, COMMENT_AUTHORS_PATH)?;
    budget.charge(xml.len(), "PPTX 메모 작성자 XML")?;
    Ok(authors_of(xml))
}

fn authors_of(xml: &str) -> HashMap<u32, String> {
    extract_balanced_elements(xml, "p:cmAuthor")
        .into_iter()
        .filter_map(|(attrs, _)| {
            let id = extract_attr_from_fragment(attrs, "id")?
                .trim()
                .parse()
                .ok()?;
            let name = clean_comment_author(&XmlSanitizer::unescape(extract_attr_from_fragment(
                attrs, "name",
            )?))?;
            Some((id, name))
        })
        .collect()
}

/// The comments of the part at `path` (a slide's comment relationship); `deck_total` counts the comments read so far and is
/// checked against the deck limit. A part the package does not hold gives none.
pub(crate) fn read_comments(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    path: &str,
    authors: &HashMap<u32, String>,
    deck_total: &mut usize,
    budget: &mut DecodeBudget,
) -> Result<Vec<SlideComment>, EasyOfficeError> {
    let Some(entry) = entries.get(path) else {
        return Ok(Vec::new());
    };
    let xml = utf8_entry(entry, path)?;
    budget.charge(xml.len(), "PPTX 메모 XML")?;
    let mut out = Vec::new();
    for (attrs, inner) in extract_balanced_elements(xml, "p:cm") {
        *deck_total += 1;
        if out.len() >= MAX_SLIDE_COMMENTS || *deck_total > MAX_DECK_COMMENTS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "PPTX 메모 수가 상한(슬라이드당 {MAX_SLIDE_COMMENTS}, 덱 {MAX_DECK_COMMENTS})을 초과했습니다."
            )));
        }
        let author = extract_attr_from_fragment(attrs, "authorId")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .and_then(|id| authors.get(&id));
        let text = extract_balanced_elements(inner, "p:text")
            .first()
            .map(|(_, t)| XmlSanitizer::unescape(t))
            .map(|t| {
                t.chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .collect::<String>()
            })
            .filter(|t| !t.trim().is_empty() && t.len() <= MAX_COMMENT_TEXT_BYTES);
        if let (Some(author), Some(text)) = (author, text) {
            out.push(SlideComment {
                author: author.clone(),
                text,
                date: extract_attr_from_fragment(attrs, "dt")
                    .map(clean_comment_date)
                    .unwrap_or_default(),
            });
        }
    }
    Ok(out)
}
