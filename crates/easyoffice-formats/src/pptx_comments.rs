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
    clean_comment_author, clean_comment_date, CommentLoss, SlideComment, MAX_COMMENT_TEXT_BYTES,
    MAX_DECK_COMMENTS, MAX_SLIDE_COMMENTS,
};
use crate::rtf_xml_helpers::{extract_attr_from_fragment, extract_balanced_elements};
use crate::xml_stream::{attr, local_name, XmlEvent, XmlReader};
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

/// The starting loss of a package: one for each slide that carries modern (threaded) comments (`ppt/comments/modernComment*`),
/// which the editor does not read.
pub(crate) fn comment_loss_of_package(entries: &HashMap<&str, &ZipArchiveEntry>) -> CommentLoss {
    let modern = entries
        .keys()
        .filter(|path| path.starts_with("ppt/comments/modernComment"))
        .count();
    CommentLoss {
        modern_slides: u32::try_from(modern).unwrap_or(u32::MAX),
        ..CommentLoss::default()
    }
}

/// The comment being read: its author and date from `p:cm`, and the text of its `p:text`, kept only up to the limit.
#[derive(Default)]
struct OpenComment {
    author: Option<u32>,
    date: String,
    text: String,
    too_long: bool,
}

impl OpenComment {
    fn push_text(&mut self, piece: &str) {
        for c in piece.chars().filter(|c| !c.is_control() || *c == '\n') {
            if self.text.len() + c.len_utf8() > MAX_COMMENT_TEXT_BYTES {
                self.too_long = true;
                return;
            }
            self.text.push(c);
        }
    }
}

/// Counts a finished comment: kept while the slide and the deck have room, else counted as over the limit (and not stored);
/// one that cannot be shown whole (no known author, no text, a text over the limit) is counted as unreadable.
fn finish_comment(
    open: OpenComment,
    authors: &HashMap<u32, String>,
    out: &mut Vec<SlideComment>,
    loss: &mut CommentLoss,
) {
    if out.len() >= MAX_SLIDE_COMMENTS || loss.kept as usize >= MAX_DECK_COMMENTS {
        loss.over_limit += 1;
        return;
    }
    match open.author.and_then(|id| authors.get(&id)) {
        Some(author) if !open.too_long && !open.text.trim().is_empty() => {
            loss.kept += 1;
            out.push(SlideComment {
                author: author.clone(),
                text: open.text,
                date: clean_comment_date(&open.date),
            });
        }
        _ => loss.unreadable += 1,
    }
}

/// The comments of the part at `path` (a slide's comment relationship), read as a stream so a list of any length costs constant
/// memory: what does not fit the limits is counted in `loss`, not kept. A part the package does not hold gives none.
pub(crate) fn read_comments(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    path: &str,
    authors: &HashMap<u32, String>,
    loss: &mut CommentLoss,
    budget: &mut DecodeBudget,
) -> Result<Vec<SlideComment>, EasyOfficeError> {
    let Some(entry) = entries.get(path) else {
        return Ok(Vec::new());
    };
    let xml = utf8_entry(entry, path)?;
    budget.charge(xml.len(), "PPTX 메모 XML")?;
    let mut reader = XmlReader::unbounded(xml);
    let (mut out, mut open, mut in_text) = (Vec::new(), None::<OpenComment>, false);
    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start { name, attrs } => match (local_name(name), open.as_mut()) {
                ("cm", None) => {
                    let current = OpenComment {
                        author: attr(&attrs, "authorId").and_then(|v| v.trim().parse().ok()),
                        date: attr(&attrs, "dt")
                            .map(|d| d.into_owned())
                            .unwrap_or_default(),
                        ..OpenComment::default()
                    };
                    if reader.last_start_was_empty() {
                        finish_comment(current, authors, &mut out, loss);
                    } else {
                        open = Some(current);
                    }
                }
                ("text", Some(_)) => in_text = !reader.last_start_was_empty(),
                _ => {}
            },
            XmlEvent::Text(piece) if in_text => {
                if let Some(c) = open.as_mut() {
                    c.push_text(&piece);
                }
            }
            XmlEvent::End(name) => match local_name(name) {
                "text" => in_text = false,
                "cm" => {
                    if let Some(c) = open.take() {
                        finish_comment(c, authors, &mut out, loss);
                    }
                }
                _ => {}
            },
            XmlEvent::Text(_) => {}
        }
    }
    Ok(out)
}
