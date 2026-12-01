//! Shared ODT and HWPX codecs for Word-style fields and bookmarks (`PD-421`).
//!
//! Keeps format-specific field/bookmark XML mapping and bounded reader state out of
//! `rich_writers.rs`, `rich_read_odt.rs`, and `hwpx_codec.rs`.
//!
//! Standards:
//! - ODF 1.3 Part 3 §6.2–§6.3 (`text:bookmark-start`/`-end`, `text:date`, `text:time`,
//!   `text:bookmark-ref`, `text:sequence`).
//! - KS X 6101 (OWPML) `hp:bookmark` and `hp:fieldBegin`/`hp:fieldEnd` restricted to the
//!   valid OWPML `FieldType` enumeration (`BOOKMARK`, `DATE`, `DOC_DATE`, `CROSSREF`, `FORMULA`).

use std::fmt::Write;

use crate::rich_word_features::{
    field_code_verb, safe_bookmark_name, safe_field_code, MAX_BOOKMARKS,
};
use crate::rich_writers::push_odt_text;
use crate::xml_stream::{attr, Attrs};
use crate::{RichRun, XmlSanitizer};

// ---------------------------------------------------------------- ODT writer

/// Emits `<text:bookmark-start text:name="..."/>` when `name` passes [`safe_bookmark_name`].
pub(crate) fn odt_write_bookmark_start(out: &mut String, name: Option<&str>) {
    if let Some(bm) = name.and_then(safe_bookmark_name) {
        let _ = write!(
            out,
            "<text:bookmark-start text:name=\"{}\"/>",
            XmlSanitizer::escape(&bm)
        );
    }
}

/// Emits `<text:bookmark-end text:name="..."/>` when `name` passes [`safe_bookmark_name`].
pub(crate) fn odt_write_bookmark_end(out: &mut String, name: Option<&str>) {
    if let Some(bm) = name.and_then(safe_bookmark_name) {
        let _ = write!(
            out,
            "<text:bookmark-end text:name=\"{}\"/>",
            XmlSanitizer::escape(&bm)
        );
    }
}

/// Emits an ODF 1.3 field element for `code` (validated via [`safe_field_code`]) around `text`.
/// Returns `true` when emitted, `false` when the caller should fall back to plain text.
pub(crate) fn odt_write_coded_field(
    out: &mut String,
    code: &str,
    text: &str,
    style_id: Option<usize>,
) -> bool {
    let Some(safe) = safe_field_code(code) else {
        return false;
    };
    let verb = field_code_verb(&safe);
    let rest = safe.strip_prefix(verb).unwrap_or("").trim();
    let (open, close): (String, &'static str) = match verb {
        "DATE" => (
            "<text:date text:fixed=\"false\">".to_string(),
            "</text:date>",
        ),
        "TIME" => (
            "<text:time text:fixed=\"false\">".to_string(),
            "</text:time>",
        ),
        "PAGEREF" => {
            let Some(bm) = rest.split(' ').next().and_then(safe_bookmark_name) else {
                return false;
            };
            (
                format!(
                    "<text:bookmark-ref text:reference-format=\"page\" text:ref-name=\"{}\">",
                    XmlSanitizer::escape(&bm)
                ),
                "</text:bookmark-ref>",
            )
        }
        "REF" => {
            let mut parts = rest.split(' ');
            let Some(bm) = parts.next().and_then(safe_bookmark_name) else {
                return false;
            };
            let has_pos = parts.any(|tok| tok == "\\p");
            let fmt = if has_pos { "direction" } else { "text" };
            (
                format!(
                    "<text:bookmark-ref text:reference-format=\"{fmt}\" text:ref-name=\"{}\">",
                    XmlSanitizer::escape(&bm)
                ),
                "</text:bookmark-ref>",
            )
        }
        "SEQ" => {
            let Some(seq) = rest.split(' ').next().filter(|s| {
                !s.is_empty() && s.chars().count() <= 40 && !s.chars().any(char::is_control)
            }) else {
                return false;
            };
            (
                format!(
                    "<text:sequence text:name=\"{}\">",
                    XmlSanitizer::escape(seq)
                ),
                "</text:sequence>",
            )
        }
        _ => return false,
    };
    if let Some(t) = style_id {
        let _ = write!(out, "<text:span text:style-name=\"T{t}\">");
    }
    out.push_str(&open);
    push_odt_text(out, text);
    out.push_str(close);
    if style_id.is_some() {
        out.push_str("</text:span>");
    }
    true
}

// ---------------------------------------------------------------- ODT reader state

/// Tracks non-TOC bookmarks and coded fields while walking ODT `content.xml`.
#[derive(Default)]
pub(crate) struct OdtWordState {
    bookmark_count: usize,
    pub(crate) pending_bookmark_start: Option<String>,
    pub(crate) active_field_code: Option<String>,
}

impl OdtWordState {
    pub(crate) fn on_bookmark_start(&mut self, name: &str, runs: Option<&mut Vec<RichRun>>) {
        if self.bookmark_count >= MAX_BOOKMARKS {
            return;
        }
        if let Some(bm) = safe_bookmark_name(name) {
            self.bookmark_count += 1;
            if let Some(prev) = self.pending_bookmark_start.replace(bm) {
                if let Some(runs) = runs {
                    runs.push(RichRun {
                        bookmark_start: Some(prev),
                        ..RichRun::default()
                    });
                }
            }
        }
    }

    pub(crate) fn on_point_bookmark(&mut self, name: &str, runs: &mut Vec<RichRun>) {
        if self.bookmark_count >= MAX_BOOKMARKS {
            return;
        }
        if let Some(bm) = safe_bookmark_name(name) {
            self.bookmark_count += 1;
            runs.push(RichRun {
                bookmark_start: Some(bm.clone()),
                bookmark_end: Some(bm),
                ..RichRun::default()
            });
        }
    }

    pub(crate) fn on_bookmark_end(&mut self, name: &str, runs: &mut Vec<RichRun>) {
        let Some(bm) = safe_bookmark_name(name) else {
            return;
        };
        if self.pending_bookmark_start.as_deref() == Some(bm.as_str()) {
            let start = self.pending_bookmark_start.take();
            runs.push(RichRun {
                bookmark_start: start,
                bookmark_end: Some(bm),
                ..RichRun::default()
            });
        } else if let Some(last) = runs.last_mut().filter(|r| r.bookmark_end.is_none()) {
            last.bookmark_end = Some(bm);
        } else {
            runs.push(RichRun {
                bookmark_end: Some(bm),
                ..RichRun::default()
            });
        }
    }

    /// Recognizes ODF coded field elements (`text:date`, `text:time`, `text:bookmark-ref`, `text:sequence`).
    pub(crate) fn on_field_start(&mut self, tag: &str, attrs: &Attrs<'_>) -> bool {
        let code = match tag {
            "text:date" => Some("DATE".to_string()),
            "text:time" => Some("TIME".to_string()),
            "text:bookmark-ref" => {
                let bm = attr(attrs, "text:ref-name")
                    .as_deref()
                    .and_then(safe_bookmark_name);
                bm.and_then(
                    |name| match attr(attrs, "text:reference-format").as_deref() {
                        Some("page") => safe_field_code(&format!("PAGEREF {name}")),
                        Some("direction") => safe_field_code(&format!("REF {name} \\p")),
                        _ => safe_field_code(&format!("REF {name}")),
                    },
                )
            }
            "text:sequence" => attr(attrs, "text:name")
                .as_deref()
                .and_then(|name| safe_field_code(&format!("SEQ {name}"))),
            _ => return false,
        };
        self.active_field_code = code;
        true
    }

    pub(crate) fn on_field_end(&mut self, tag: &str) -> bool {
        if matches!(
            tag,
            "text:date" | "text:time" | "text:bookmark-ref" | "text:sequence"
        ) {
            self.active_field_code = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn take_pending_start(&mut self) -> Option<String> {
        self.pending_bookmark_start.take()
    }

    pub(crate) fn finish_paragraph(&mut self, runs: &mut Vec<RichRun>) {
        if let Some(bm) = self.pending_bookmark_start.take() {
            runs.push(RichRun {
                bookmark_start: Some(bm),
                ..RichRun::default()
            });
        }
        self.active_field_code = None;
    }
}

// ---------------------------------------------------------------- HWPX writer & reader helpers

/// `<hp:fieldBegin type="BOOKMARK">` opening a named bookmark range in HWPX (KS X 6101).
pub(crate) fn hwpx_bookmark_begin(field_id: u32, name: &str) -> Option<String> {
    let bm = safe_bookmark_name(name)?;
    Some(format!(
        "<hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldBegin id=\"{field_id}\" type=\"BOOKMARK\" name=\"{}\" editable=\"0\" dirty=\"0\"/></hp:ctrl></hp:run>",
        XmlSanitizer::escape(&bm)
    ))
}

/// `<hp:fieldBegin>` opening a coded field in HWPX using strictly valid OWPML `FieldType` values.
pub(crate) fn hwpx_coded_field_begin(field_id: u32, code: &str) -> Option<String> {
    let safe = safe_field_code(code)?;
    let field_type = match field_code_verb(&safe) {
        "DATE" | "TIME" => "DATE",
        "REF" | "PAGEREF" => "CROSSREF",
        "SEQ" => "FORMULA",
        _ => return None,
    };
    Some(format!(
        "<hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldBegin id=\"{field_id}\" type=\"{field_type}\" name=\"\" editable=\"0\" dirty=\"0\"><hp:parameters cnt=\"1\" name=\"\"><hp:stringParam name=\"Command\">{}</hp:stringParam></hp:parameters></hp:fieldBegin></hp:ctrl></hp:run>",
        XmlSanitizer::escape(&safe)
    ))
}

/// `<hp:fieldEnd>` closing an open HWPX field or bookmark range.
pub(crate) fn hwpx_field_end(field_id: u32) -> String {
    format!(
        "<hp:run charPrIDRef=\"0\"><hp:ctrl><hp:fieldEnd beginIDRef=\"{field_id}\"/></hp:ctrl></hp:run>"
    )
}

/// Validates and recovers a safe field code from an HWPX `hp:fieldBegin` type and `Command` param.
pub(crate) fn hwpx_field_code_from_begin(field_type: &str, command: &str) -> Option<String> {
    if !matches!(field_type, "DATE" | "DOC_DATE" | "CROSSREF" | "FORMULA") {
        return None;
    }
    safe_field_code(command).or_else(|| {
        (matches!(field_type, "DATE" | "DOC_DATE") && command.trim().is_empty())
            .then(|| "DATE".to_string())
    })
}
