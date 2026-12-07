//! Worksheet floating equation OMML serialization and capture (`ECMA-376 Part 1 §22.1`,
//! `[MS-ODRAWXML] a14:m`, `PD-470`).
//!
//! Reuses `crate::rich_word_blocks::checked_omml` (32 KiB, 2,000 elements, depth 24,
//! allowlisted OMML tag names) so worksheet equations obey the same fail-closed contract
//! as word-processor and presentation equations.

use std::fmt::Write;

use crate::rich_word_blocks::checked_omml;
use crate::xml_stream::Attrs;
use crate::XmlSanitizer;

pub const MAX_SHAPE_OMML_BYTES: usize = 32_768;

const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const A14_NS: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const MATH_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// Returns `(normalized_omml, fallback_text)` iff `omml` satisfies the crate's fail-closed OMML contract.
pub fn validate_sheet_omml(omml: &str) -> Option<(String, String)> {
    if omml.len() > MAX_SHAPE_OMML_BYTES {
        return None;
    }
    checked_omml(omml)
}

/// Emits an `<a:p>` containing `<mc:AlternateContent>` (`a14:m` choice + plain text fallback)
/// inside `<xdr:txBody>`. Returns `true` when valid OMML was emitted.
pub(crate) fn emit_shape_math_paragraph(
    drawing_xml: &mut String,
    omml: &str,
    fallback_text: &str,
    sz_hundredths: u32,
    b_attr: &str,
    i_attr: &str,
    text_hex: &str,
) -> bool {
    let Some((clean_omml, derived_text)) = validate_sheet_omml(omml) else {
        return false;
    };
    let shown = if fallback_text.trim().is_empty() {
        derived_text.as_str()
    } else {
        fallback_text
    };
    let name_end = clean_omml.find([' ', '>']).unwrap_or(clean_omml.len());
    let _ = write!(
        drawing_xml,
        "<a:p><a:pPr algn=\"ctr\"/>\
         <mc:AlternateContent xmlns:mc=\"{MC_NS}\">\
         <mc:Choice Requires=\"a14\" xmlns:a14=\"{A14_NS}\">\
         <a14:m>{} xmlns:m=\"{MATH_NS}\"{}</a14:m>\
         </mc:Choice>\
         <mc:Fallback><a:r><a:rPr lang=\"ko-KR\" sz=\"{sz_hundredths}\"{b_attr}{i_attr}>\
         <a:solidFill><a:srgbClr val=\"{text_hex}\"/></a:solidFill></a:rPr>\
         <a:t>{}</a:t></a:r></mc:Fallback>\
         </mc:AlternateContent></a:p>",
        &clean_omml[..name_end],
        &clean_omml[name_end..],
        XmlSanitizer::escape(shown),
    );
    true
}

/// Streaming `<m:oMath>` / `<m:oMathPara>` capture inside `<xdr:txBody>`.
#[derive(Default)]
pub(crate) struct OmmlCapture {
    depth: usize,
    buf: String,
    overflow: bool,
    done: bool,
}

impl OmmlCapture {
    #[inline]
    pub(crate) const fn is_active(&self) -> bool {
        self.depth > 0
    }

    pub(crate) fn on_start(&mut self, full_name: &str, attrs: &Attrs<'_>) {
        let local = full_name.rsplit(':').next().unwrap_or(full_name);
        if self.depth == 0 {
            if self.done || (local != "oMath" && local != "oMathPara") {
                return;
            }
            self.depth = 1;
        } else {
            self.depth = self.depth.saturating_add(1);
        }
        if self.overflow {
            return;
        }
        let prefixed = if full_name.contains(':') {
            full_name.to_string()
        } else {
            format!("m:{local}")
        };
        if !self.push_bounded("<") || !self.push_bounded(&prefixed) {
            return;
        }
        for (k, v) in attrs.iter_raw() {
            if k == "xmlns" || k.starts_with("xmlns:") {
                continue;
            }
            let attr_name = if k.contains(':') {
                k.to_string()
            } else {
                format!("m:{k}")
            };
            let escaped = XmlSanitizer::escape(&crate::xml_stream::unescape_cow(v));
            if !self.push_bounded(" ")
                || !self.push_bounded(&attr_name)
                || !self.push_bounded("=\"")
                || !self.push_bounded(&escaped)
                || !self.push_bounded("\"")
            {
                return;
            }
        }
        let _ = self.push_bounded(">");
    }

    pub(crate) fn on_text(&mut self, text: &str) {
        if self.depth == 0 || self.overflow {
            return;
        }
        let escaped = XmlSanitizer::escape(text);
        let _ = self.push_bounded(&escaped);
    }

    pub(crate) fn on_end(&mut self, full_name: &str) {
        if self.depth == 0 {
            return;
        }
        let local = full_name.rsplit(':').next().unwrap_or(full_name);
        if !self.overflow {
            let prefixed = if full_name.contains(':') {
                full_name.to_string()
            } else {
                format!("m:{local}")
            };
            let _ = self.push_bounded("</");
            let _ = self.push_bounded(&prefixed);
            let _ = self.push_bounded(">");
        }
        self.depth = self.depth.saturating_sub(1);
        if self.depth == 0 {
            self.done = true;
        }
    }

    pub(crate) fn finish(self) -> Option<(String, String)> {
        if self.overflow || self.buf.is_empty() {
            return None;
        }
        validate_sheet_omml(&self.buf)
    }

    fn push_bounded(&mut self, s: &str) -> bool {
        if self.buf.len().saturating_add(s.len()) > MAX_SHAPE_OMML_BYTES {
            self.overflow = true;
            return false;
        }
        self.buf.push_str(s);
        true
    }
}
