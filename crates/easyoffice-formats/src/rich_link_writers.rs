//! Hyperlink markup of the DOCX, ODT and HWPX writers: runs of one link are grouped, and each format
//! wraps a group in its own element. Only addresses that pass [`safe_link_target`] are written; any
//! other run is written as plain text.

use std::collections::HashMap;

use crate::rich_document::safe_link_target;
use crate::{RichRun, XmlSanitizer};

/// Consecutive non-empty runs (and field runs) split into groups that share one safe link (`None` for plain text)
/// for a format without bookmarks (HWPX): an in-document `#_Toc` target is plain text.
pub(crate) fn external_link_groups(runs: &[RichRun]) -> Vec<(Option<&str>, Vec<&RichRun>)> {
    groups_by(runs, |raw| {
        safe_link_target(raw).filter(|url| !url.starts_with('#'))
    })
}

fn groups_by<'a>(
    runs: &'a [RichRun],
    accept: impl Fn(&'a str) -> Option<&'a str>,
) -> Vec<(Option<&'a str>, Vec<&'a RichRun>)> {
    let mut groups: Vec<(Option<&str>, Vec<&RichRun>)> = Vec::new();
    for run in runs.iter().filter(|r| {
        !r.text.is_empty()
            || r.field.is_some()
            || r.field_code.is_some()
            || r.bookmark_start.is_some()
            || r.bookmark_end.is_some()
            || r.note_ref.is_some()
            || r.comment_id.is_some()
    }) {
        let link = run.link.as_deref().and_then(&accept);
        match groups.last_mut() {
            Some((last, members)) if *last == link => members.push(run),
            _ => groups.push((link, vec![run])),
        }
    }
    groups
}

/// Character style of a DOCX run inside a link (`word/styles.xml` defines it).
pub(crate) const DOCX_LINK_STYLE_XML: &str = "<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/></w:rPr></w:style>";

const DOCX_HYPERLINK_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

/// External relationships of a DOCX body: one per distinct address, `rIdLink1`, `rIdLink2`, ...
#[derive(Default)]
pub(crate) struct DocxLinks {
    urls: Vec<String>,
    index: HashMap<String, usize>,
    /// The ids of the bookmarks that started, by name (`w:bookmarkStart` and `w:bookmarkEnd` pair by id).
    bookmarks: HashMap<String, usize>,
    /// The text boxes written so far (the shape ids of their `v:shape` differ).
    text_boxes: usize,
}

/// Bookmark ids start here, above the ids of the table-of-contents bookmarks (their heading numbers).
const DOCX_BOOKMARK_ID_BASE: usize = 100_000;

impl DocxLinks {
    /// The number of the next text box of the document.
    pub(crate) fn next_text_box(&mut self) -> usize {
        self.text_boxes += 1;
        self.text_boxes
    }

    /// The id of a bookmark that starts here: `None` for a name that already started (Word needs unique names) and
    /// past [`crate::rich_word_features::MAX_BOOKMARKS`].
    pub(crate) fn start_bookmark(&mut self, name: &str) -> Option<usize> {
        if self.bookmarks.contains_key(name)
            || self.bookmarks.len() >= crate::rich_word_features::MAX_BOOKMARKS
        {
            return None;
        }
        let id = DOCX_BOOKMARK_ID_BASE + self.bookmarks.len();
        self.bookmarks.insert(name.to_string(), id);
        Some(id)
    }

    /// The id of the bookmark an end closes, when it started.
    pub(crate) fn bookmark_id(&self, name: &str) -> Option<usize> {
        self.bookmarks.get(name).copied()
    }

    pub(crate) fn rel_id(&mut self, url: &str) -> String {
        let idx = if let Some(&at) = self.index.get(url) {
            at
        } else {
            let at = self.urls.len();
            self.urls.push(url.to_string());
            self.index.insert(url.to_string(), at);
            at
        };
        format!("rIdLink{}", idx + 1)
    }

    pub(crate) fn relationships(&self) -> String {
        self.urls
            .iter()
            .enumerate()
            .map(|(i, url)| {
                format!(
                    "<Relationship Id=\"rIdLink{}\" Type=\"{DOCX_HYPERLINK_REL_TYPE}\" Target=\"{}\" TargetMode=\"External\"/>",
                    i + 1,
                    XmlSanitizer::escape(url)
                )
            })
            .collect()
    }
}

/// `<w:rPr>` of a run inside a link: the run's own properties after the link's character style.
pub(crate) fn docx_linked_run_properties(properties: &str) -> String {
    const STYLE: &str = "<w:rStyle w:val=\"Hyperlink\"/>";
    match properties.strip_prefix("<w:rPr>") {
        Some(rest) => format!("<w:rPr>{STYLE}{rest}"),
        None => format!("<w:rPr>{STYLE}</w:rPr>"),
    }
}

/// `<hp:fieldBegin>` run that opens a hyperlink field (the address is the `Command` parameter, as the
/// reference editor's HWPX serializer writes it), and the `<hp:fieldEnd>` run that closes it.
pub(crate) fn hwpx_link_begin(field_id: u32, url: &str) -> String {
    let url = XmlSanitizer::escape(url);
    format!(
        "<hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldBegin id=\"{field_id}\" type=\"HYPERLINK\" name=\"\" editable=\"0\"><hp:parameters cnt=\"1\" name=\"\"><hp:stringParam name=\"Command\">{url}</hp:stringParam></hp:parameters></hp:fieldBegin></hp:ctrl></hp:run>"
    )
}

pub(crate) fn hwpx_link_end(field_id: u32) -> String {
    format!(
        "<hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldEnd beginIDRef=\"{field_id}\"/></hp:ctrl></hp:run>"
    )
}
