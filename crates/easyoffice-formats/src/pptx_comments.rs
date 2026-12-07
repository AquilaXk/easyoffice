//! PresentationML comments — both legacy (`ppt/comments/comment<N>.xml` `p:cmLst`, `ppt/commentAuthors.xml` `p:cmAuthorLst`,
//! ECMA-376 Part 1 §19.4) and modern threaded comments (`ppt/comments/modernComment<N>.xml` `p188:cmLst`, `ppt/authors.xml`
//! `p188:authorLst`, `[MS-PPTX]` §2.5.43–2.5.56), PD-449 & PD-473.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML legacy or modern comments; (2) the XML stream
//! reader, the sanitizer, the decode budget and the relationship writer of the deck are used as they are; (3) element and
//! attribute names follow ECMA-376 Part 1 §19.4 and `[MS-PPTX]` `p188`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::decode_budget::DecodeBudget;
use crate::ooxml_presentation::{utf8_entry, PML_NS};
use crate::rich_slide::RichSlideDeck;
use crate::rich_slide_ext::{
    clean_comment_author, clean_comment_date, clean_iso_comment_date, CommentLoss, SlideComment,
    MAX_COMMENT_TEXT_BYTES, MAX_DECK_COMMENTS, MAX_SLIDE_COMMENTS,
};
use crate::rtf_xml_helpers::{extract_attr_from_fragment, extract_balanced_elements};
use crate::xml_stream::{attr, local_name, Attrs, XmlEvent, XmlReader};
use crate::{EasyOfficeError, XmlSanitizer, ZipArchiveEntry};

pub(crate) const COMMENT_AUTHORS_PATH: &str = "ppt/commentAuthors.xml";
pub(crate) const COMMENT_AUTHORS_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml";
pub(crate) const COMMENTS_CT: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.comments+xml";
pub(crate) const MODERN_AUTHORS_PATH: &str = "ppt/authors.xml";
pub(crate) const MODERN_AUTHORS_CT: &str = "application/vnd.ms-powerpoint.authors+xml";
pub(crate) const MODERN_COMMENTS_CT: &str = "application/vnd.ms-powerpoint.comments+xml";
pub(crate) const MODERN_AUTHORS_REL: &str =
    "http://schemas.microsoft.com/office/2018/10/relationships/authors";
pub(crate) const MODERN_COMMENTS_REL: &str =
    "http://schemas.microsoft.com/office/2018/10/relationships/comments";
const P188_NS: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
const DML_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// Presentation programs colour the authors of a deck by cycling through eight colours (`clrIdx`).
const AUTHOR_COLORS: usize = 8;

/// The content type overrides of the comment parts of `deck`: legacy and modern author lists and each slide's comments.
pub(crate) fn content_types(deck: &RichSlideDeck) -> String {
    let mut ct = String::new();
    if !author_counts(deck).is_empty() {
        let _ = write!(
            ct,
            "<Override PartName=\"/{COMMENT_AUTHORS_PATH}\" ContentType=\"{COMMENT_AUTHORS_CT}\"/><Override PartName=\"/{MODERN_AUTHORS_PATH}\" ContentType=\"{MODERN_AUTHORS_CT}\"/>"
        );
    }
    for (n, _) in slide_comment_parts(deck) {
        let _ = write!(
            ct,
            "<Override PartName=\"/ppt/comments/comment{n}.xml\" ContentType=\"{COMMENTS_CT}\"/><Override PartName=\"/ppt/comments/modernComment{n}.xml\" ContentType=\"{MODERN_COMMENTS_CT}\"/>"
        );
    }
    ct
}

/// The relationships of the presentation to its legacy and modern author lists; none when the deck has no comment.
pub(crate) fn presentation_rels(deck: &RichSlideDeck) -> Vec<(String, &'static str, String)> {
    if author_counts(deck).is_empty() {
        return Vec::new();
    }
    vec![
        (
            "rIdCommentAuthors1".to_string(),
            "commentAuthors",
            "commentAuthors.xml".to_string(),
        ),
        (
            "rIdModernAuthors1".to_string(),
            MODERN_AUTHORS_REL,
            "authors.xml".to_string(),
        ),
    ]
}

/// The legacy and modern author list parts of `deck`, ready for the package; none when the deck has no comment.
pub(crate) fn author_entries(deck: &RichSlideDeck) -> Vec<(String, Vec<u8>)> {
    let mut entries = Vec::new();
    if let Some(xml) = authors_xml(deck) {
        entries.push((COMMENT_AUTHORS_PATH.to_string(), xml.into_bytes()));
    }
    if let Some(xml) = modern_authors_xml(deck) {
        entries.push((MODERN_AUTHORS_PATH.to_string(), xml.into_bytes()));
    }
    entries
}

fn author_guid(id: usize) -> String {
    format!("{{00000000-0000-4000-8000-{:012X}}}", id + 1)
}

/// `ppt/authors.xml` (`p188:authorLst`), or `None` when the deck has no comment.
pub(crate) fn modern_authors_xml(deck: &RichSlideDeck) -> Option<String> {
    let counts = author_counts(deck);
    if counts.is_empty() {
        return None;
    }
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p188:authorLst xmlns:p188=\"{P188_NS}\">"
    );
    for (id, (name, _)) in counts.iter().enumerate() {
        let guid = author_guid(id);
        let _ = write!(
            xml,
            "<p188:author id=\"{guid}\" name=\"{}\" initials=\"{}\" userId=\"author{id}@easyoffice.local\" providerId=\"None\"/>",
            XmlSanitizer::escape(name),
            XmlSanitizer::escape(&initials(name)),
        );
    }
    xml.push_str("</p188:authorLst>");
    Some(xml)
}

/// The modern comment part (`p188:cmLst`) of every slide that has comments, as `(slide number, xml)`.
pub(crate) fn slide_modern_comment_parts(deck: &RichSlideDeck) -> Vec<(usize, String)> {
    let ids: HashMap<&str, usize> = author_counts(deck)
        .into_iter()
        .enumerate()
        .map(|(id, (name, _))| (name, id))
        .collect();
    let mut seq = 0usize;
    let mut parts = Vec::new();
    for (i, slide) in deck.slides.iter().enumerate() {
        if slide.ext.comments.is_empty() {
            continue;
        }
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p188:cmLst xmlns:a=\"{DML_NS}\" xmlns:p188=\"{P188_NS}\">"
        );
        for c in &slide.ext.comments {
            seq += 1;
            let cid = format!("{{00000000-0000-4000-9000-{seq:012X}}}");
            let aid = author_guid(ids[c.author.as_str()]);
            let created = if c.date.is_empty() {
                String::new()
            } else {
                format!(" created=\"{}\"", XmlSanitizer::escape(&c.date))
            };
            let _ = write!(
                xml,
                "<p188:cm id=\"{cid}\" authorId=\"{aid}\"{created}><p188:pos x=\"10\" y=\"10\"/><p188:txBody><a:bodyPr/><a:lstStyle/>"
            );
            for line in c.text.split('\n') {
                let _ = write!(
                    xml,
                    "<a:p><a:r><a:t>{}</a:t></a:r></a:p>",
                    XmlSanitizer::escape(line)
                );
            }
            xml.push_str("</p188:txBody></p188:cm>");
        }
        xml.push_str("</p188:cmLst>");
        parts.push((i + 1, xml));
    }
    parts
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
                format!(" dt=\"{}\"", XmlSanitizer::escape(&c.date))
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

/// The modern authors of the package (`ppt/authors.xml` or custom rel target) by string id (`{GUID}`).
pub(crate) fn read_modern_authors(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    authors_path: Option<&str>,
    budget: &mut DecodeBudget,
) -> Result<HashMap<String, String>, EasyOfficeError> {
    let path = authors_path.unwrap_or(MODERN_AUTHORS_PATH);
    let Some(entry) = entries
        .get(path)
        .or_else(|| entries.get(MODERN_AUTHORS_PATH))
    else {
        return Ok(HashMap::new());
    };
    let xml = utf8_entry(entry, path)?;
    budget.charge(xml.len(), "PPTX 현대식 메모 작성자 XML")?;
    let mut reader = XmlReader::unbounded(xml);
    let mut authors = HashMap::new();
    while let Some(event) = reader.next_event()? {
        let XmlEvent::Start { name, attrs } = event else {
            continue;
        };
        if local_name(name) != "author" || authors.len() >= MAX_DECK_COMMENTS {
            continue;
        }
        let Some(id) = attr(&attrs, "id")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.len() <= 128)
        else {
            continue;
        };
        let Some(name) = attr(&attrs, "name").and_then(|v| clean_comment_author(&v)) else {
            continue;
        };
        authors.insert(id, name);
    }
    Ok(authors)
}

/// Counts `ppt/comments/modernComment*` parts that were not consumed by any slide (unlinked or foreign schema).
pub(crate) fn unconsumed_modern_slides(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    consumed: &HashSet<String>,
) -> u32 {
    let unconsumed = entries
        .keys()
        .filter(|path| path.starts_with("ppt/comments/modernComment") && !consumed.contains(**path))
        .count();
    u32::try_from(unconsumed).unwrap_or(u32::MAX)
}

/// Merges a slide's modern comment part (`p188:cmLst`) into `out` when legacy comments were already read.
/// Returns `true` when the part used the `p188` schema and was consumed.
/// Identical `(author, text)` mirrors from dual-written files are deduplicated 1-for-1; when `merge_extras`
/// is true (legacy part was clean), any modern-only comments or replies are appended within limits.
pub(crate) fn merge_modern_comments(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    path: &str,
    authors: &HashMap<String, String>,
    out: &mut Vec<SlideComment>,
    loss: &mut CommentLoss,
    merge_extras: bool,
    budget: &mut DecodeBudget,
) -> Result<bool, EasyOfficeError> {
    let mut modern = Vec::new();
    let mut modern_loss = CommentLoss::default();
    if !read_modern_comments(
        entries,
        path,
        authors,
        &mut modern,
        &mut modern_loss,
        budget,
    )? {
        return Ok(false);
    }
    if !merge_extras {
        return Ok(true);
    }
    let mut seen: HashMap<(String, String), usize> = HashMap::with_capacity(out.len());
    for c in out.iter() {
        *seen.entry((c.author.clone(), c.text.clone())).or_insert(0) += 1;
    }
    for c in modern {
        let key = (c.author.clone(), c.text.clone());
        if let Some(count) = seen.get_mut(&key).filter(|n| **n > 0) {
            *count -= 1;
            continue;
        }
        if out.len() >= MAX_SLIDE_COMMENTS || loss.kept as usize >= MAX_DECK_COMMENTS {
            loss.over_limit += 1;
        } else {
            loss.kept += 1;
            out.push(c);
        }
    }
    loss.over_limit += modern_loss.over_limit;
    loss.unreadable += modern_loss.unreadable;
    Ok(true)
}

fn is_p188_cm_lst(xml: &str) -> bool {
    if !xml.contains(P188_NS) {
        return false;
    }
    let mut reader = XmlReader::unbounded(xml);
    while let Ok(Some(ev)) = reader.next_event() {
        if let XmlEvent::Start { name, .. } = ev {
            return local_name(name) == "cmLst";
        }
    }
    false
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

/// One modern comment or reply (`p188:cm` / `p188:reply`) being streamed.
#[derive(Default)]
struct OpenModernComment {
    author_id: Option<String>,
    date: String,
    text: String,
    para_count: usize,
    too_long: bool,
    replies: Vec<SlideComment>,
}

impl OpenModernComment {
    fn from_attrs(attrs: &Attrs<'_>) -> Self {
        Self {
            author_id: attr(attrs, "authorId")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            date: attr(attrs, "created")
                .map(|d| d.into_owned())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    fn push_text(&mut self, piece: &str) {
        for c in piece.chars().filter(|c| !c.is_control() || *c == '\n') {
            if self.text.len() + c.len_utf8() > MAX_COMMENT_TEXT_BYTES {
                self.too_long = true;
                return;
            }
            self.text.push(c);
        }
    }

    fn into_comment(self, authors: &HashMap<String, String>) -> Option<SlideComment> {
        let author = self.author_id.as_deref().and_then(|id| authors.get(id))?;
        if self.too_long || self.text.trim().is_empty() {
            return None;
        }
        Some(SlideComment {
            author: author.clone(),
            text: self.text,
            date: clean_iso_comment_date(&self.date),
        })
    }

    fn finish(
        self,
        authors: &HashMap<String, String>,
        out: &mut Vec<SlideComment>,
        loss: &mut CommentLoss,
    ) {
        if out.len() >= MAX_SLIDE_COMMENTS || loss.kept as usize >= MAX_DECK_COMMENTS {
            loss.over_limit += 1;
            return;
        }
        match self.into_comment(authors) {
            Some(comment) => {
                loss.kept += 1;
                out.push(comment);
            }
            None => loss.unreadable += 1,
        }
    }
}

fn push_slide_comment(comment: SlideComment, out: &mut Vec<SlideComment>, loss: &mut CommentLoss) {
    if out.len() >= MAX_SLIDE_COMMENTS || loss.kept as usize >= MAX_DECK_COMMENTS {
        loss.over_limit += 1;
    } else {
        loss.kept += 1;
        out.push(comment);
    }
}

fn push_modern_reply(
    open_cm: &mut Option<OpenModernComment>,
    reply: OpenModernComment,
    authors: &HashMap<String, String>,
    out: &mut Vec<SlideComment>,
    loss: &mut CommentLoss,
) {
    if let Some(cm) = open_cm.as_mut() {
        let remaining = MAX_SLIDE_COMMENTS
            .saturating_sub(out.len())
            .min(MAX_DECK_COMMENTS.saturating_sub(loss.kept as usize));
        if cm.replies.len() >= remaining {
            loss.over_limit += 1;
            return;
        }
        match reply.into_comment(authors) {
            Some(comment) => cm.replies.push(comment),
            None => loss.unreadable += 1,
        }
    } else {
        reply.finish(authors, out, loss);
    }
}

/// Streams a `p188:cmLst` modern comment part into `out` (appending comments and replies in order).
/// Returns `true` when the part used the `p188` modern comments schema and was consumed.
pub(crate) fn read_modern_comments(
    entries: &HashMap<&str, &ZipArchiveEntry>,
    path: &str,
    authors: &HashMap<String, String>,
    out: &mut Vec<SlideComment>,
    loss: &mut CommentLoss,
    budget: &mut DecodeBudget,
) -> Result<bool, EasyOfficeError> {
    let Some(entry) = entries.get(path) else {
        return Ok(false);
    };
    let xml = utf8_entry(entry, path)?;
    budget.charge(xml.len(), "PPTX 현대식 메모 XML")?;
    if !is_p188_cm_lst(xml) {
        return Ok(false);
    }
    let mut reader = XmlReader::unbounded(xml);
    let mut open_cm: Option<OpenModernComment> = None;
    let mut open_reply: Option<OpenModernComment> = None;
    let (mut nested_cm, mut nested_reply) = (0usize, 0usize);
    let (mut in_tx, mut in_t) = (false, false);
    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start { name, attrs } => match local_name(name) {
                "cm" => {
                    if open_cm.is_none() {
                        let cur = OpenModernComment::from_attrs(&attrs);
                        if reader.last_start_was_empty() {
                            cur.finish(authors, out, loss);
                        } else {
                            open_cm = Some(cur);
                        }
                    } else {
                        nested_cm += 1;
                    }
                }
                "reply" if nested_cm == 0 => {
                    if open_reply.is_none() {
                        let cur = OpenModernComment::from_attrs(&attrs);
                        if reader.last_start_was_empty() {
                            push_modern_reply(&mut open_cm, cur, authors, out, loss);
                        } else {
                            open_reply = Some(cur);
                        }
                    } else {
                        nested_reply += 1;
                    }
                }
                "txBody"
                    if nested_cm == 0
                        && nested_reply == 0
                        && (open_reply.is_some() || open_cm.is_some()) =>
                {
                    in_tx = !reader.last_start_was_empty();
                }
                "p" if in_tx && nested_cm == 0 && nested_reply == 0 => {
                    if let Some(cur) = open_reply.as_mut().or(open_cm.as_mut()) {
                        if cur.para_count > 0 {
                            cur.push_text("\n");
                        }
                        cur.para_count += 1;
                    }
                }
                "br" if in_tx && nested_cm == 0 && nested_reply == 0 => {
                    if let Some(cur) = open_reply.as_mut().or(open_cm.as_mut()) {
                        cur.push_text("\n");
                    }
                }
                "t" if in_tx && nested_cm == 0 && nested_reply == 0 => {
                    in_t = !reader.last_start_was_empty();
                }
                _ => {}
            },
            XmlEvent::Text(piece) if in_t && nested_cm == 0 && nested_reply == 0 => {
                if let Some(cur) = open_reply.as_mut().or(open_cm.as_mut()) {
                    cur.push_text(&piece);
                }
            }
            XmlEvent::End(name) => match local_name(name) {
                "t" if nested_cm == 0 && nested_reply == 0 => in_t = false,
                "txBody" if nested_cm == 0 && nested_reply == 0 => {
                    in_tx = false;
                    in_t = false;
                }
                "reply" if nested_cm == 0 => {
                    if nested_reply > 0 {
                        nested_reply -= 1;
                    } else {
                        in_tx = false;
                        in_t = false;
                        if let Some(r) = open_reply.take() {
                            push_modern_reply(&mut open_cm, r, authors, out, loss);
                        }
                    }
                }
                "cm" => {
                    if nested_cm > 0 {
                        nested_cm -= 1;
                    } else {
                        in_tx = false;
                        in_t = false;
                        nested_reply = 0;
                        if let Some(r) = open_reply.take() {
                            push_modern_reply(&mut open_cm, r, authors, out, loss);
                        }
                        if let Some(mut c) = open_cm.take() {
                            let replies = std::mem::take(&mut c.replies);
                            c.finish(authors, out, loss);
                            for r in replies {
                                push_slide_comment(r, out, loss);
                            }
                        }
                    }
                }
                _ => {}
            },
            XmlEvent::Text(_) => {}
        }
    }
    Ok(true)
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
