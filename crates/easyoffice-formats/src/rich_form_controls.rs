//! WordprocessingML form controls (`ECMA-376 Part 1 §17.16.17 <w:ffData>`) and `.dotx` template
//! packing (`application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml`) (`PD-426`).

use std::fmt::Write;

use crate::xml_stream::{attr, XmlEvent};
use crate::{EasyOfficeError, RichDocument, XmlSanitizer, ZipArchiveCodec};

pub const MAX_FORM_CONTROLS_PER_DOC: usize = 256;
pub const MAX_FORM_DROPDOWN_OPTIONS: usize = 64;
pub const MAX_FORM_FIELD_BYTES: usize = 1_024;

const DOCX_MAIN_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const DOTX_TEMPLATE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";

/// Legacy WordprocessingML inline form field (`FORMCHECKBOX`, `FORMDROPDOWN`, `FORMTEXT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichFormControl {
    CheckBox {
        name: String,
        checked: bool,
        label: String,
    },
    DropDown {
        name: String,
        options: Vec<String>,
        selected: usize,
    },
    TextInput {
        name: String,
        value: String,
        default_text: String,
    },
}

impl RichFormControl {
    /// Validates control bounds fail-closed; rejects control chars in names and oversized lists.
    pub fn checked(self) -> Option<Self> {
        let valid_name =
            |s: &str| s.len() <= MAX_FORM_FIELD_BYTES && !s.chars().any(char::is_control);
        match &self {
            Self::CheckBox { name, label, .. } => {
                (valid_name(name) && label.len() <= MAX_FORM_FIELD_BYTES).then_some(self)
            }
            Self::DropDown {
                name,
                options,
                selected,
            } => {
                if !valid_name(name)
                    || options.is_empty()
                    || options.len() > MAX_FORM_DROPDOWN_OPTIONS
                    || *selected >= options.len()
                    || options.iter().any(|o| o.len() > MAX_FORM_FIELD_BYTES)
                {
                    return None;
                }
                Some(self)
            }
            Self::TextInput {
                name,
                value,
                default_text,
            } => (valid_name(name)
                && value.len() <= MAX_FORM_FIELD_BYTES
                && default_text.len() <= MAX_FORM_FIELD_BYTES)
                .then_some(self),
        }
    }

    /// Plain-text representation for PDF / plain / non-DOCX fallbacks.
    pub fn display_text(&self) -> String {
        match self {
            Self::CheckBox { checked, label, .. } => {
                let mark = if *checked { "\u{2612}" } else { "\u{2610}" };
                if label.is_empty() {
                    mark.to_string()
                } else {
                    format!("{mark} {label}")
                }
            }
            Self::DropDown {
                options, selected, ..
            } => options
                .get(*selected)
                .or_else(|| options.first())
                .cloned()
                .unwrap_or_default(),
            Self::TextInput {
                value,
                default_text,
                ..
            } => {
                if value.is_empty() {
                    default_text.clone()
                } else {
                    value.clone()
                }
            }
        }
    }
}

/// Emits an ECMA-376 §17.16.17 `<w:fldChar><w:ffData>...</w:ffData></w:fldChar>` sequence.
pub(crate) fn push_docx_form_control(out: &mut String, ctrl: &RichFormControl) {
    match ctrl {
        RichFormControl::CheckBox {
            name,
            checked,
            label,
        } => {
            let nm = XmlSanitizer::escape(if name.is_empty() { "Check1" } else { name });
            let cval = if *checked { "1" } else { "0" };
            let _ = write!(
                out,
                "<w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData><w:name w:val=\"{nm}\"/><w:enabled/>\
                 <w:checkBox><w:sizeAuto/><w:default w:val=\"{cval}\"/><w:checked w:val=\"{cval}\"/></w:checkBox>\
                 </w:ffData></w:fldChar></w:r>\
                 <w:r><w:instrText xml:space=\"preserve\"> FORMCHECKBOX </w:instrText></w:r>\
                 <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
                 <w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>\
                 <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
                XmlSanitizer::escape(label),
            );
        }
        RichFormControl::DropDown {
            name,
            options,
            selected,
        } => {
            let nm = XmlSanitizer::escape(if name.is_empty() { "Dropdown1" } else { name });
            let idx = (*selected).min(options.len().saturating_sub(1));
            let _ = write!(
                out,
                "<w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData><w:name w:val=\"{nm}\"/><w:enabled/>\
                 <w:ddList><w:result w:val=\"{idx}\"/><w:default w:val=\"0\"/>",
            );
            for opt in options.iter().take(MAX_FORM_DROPDOWN_OPTIONS) {
                let _ = write!(
                    out,
                    "<w:listEntry w:val=\"{}\"/>",
                    XmlSanitizer::escape(opt)
                );
            }
            let shown = options.get(idx).map_or("", String::as_str);
            let _ = write!(
                out,
                "</w:ddList></w:ffData></w:fldChar></w:r>\
                 <w:r><w:instrText xml:space=\"preserve\"> FORMDROPDOWN </w:instrText></w:r>\
                 <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
                 <w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>\
                 <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
                XmlSanitizer::escape(shown),
            );
        }
        RichFormControl::TextInput {
            name,
            value,
            default_text,
        } => {
            let nm = XmlSanitizer::escape(if name.is_empty() { "Text1" } else { name });
            let def = XmlSanitizer::escape(default_text);
            let val = XmlSanitizer::escape(if value.is_empty() {
                default_text
            } else {
                value
            });
            let _ = write!(
                out,
                "<w:r><w:fldChar w:fldCharType=\"begin\"><w:ffData><w:name w:val=\"{nm}\"/><w:enabled/>\
                 <w:textInput><w:default w:val=\"{def}\"/></w:textInput></w:ffData></w:fldChar></w:r>\
                 <w:r><w:instrText xml:space=\"preserve\"> FORMTEXT </w:instrText></w:r>\
                 <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
                 <w:r><w:t xml:space=\"preserve\">{val}</w:t></w:r>\
                 <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
            );
        }
    }
}

/// Parses a `<w:ffData>...</w:ffData>` subtree into a validated [`RichFormControl`].
pub(crate) fn parse_docx_ff_data(events: &[XmlEvent<'_>]) -> Option<RichFormControl> {
    let mut name = String::new();
    let mut kind: u8 = 0; // 1 = checkbox, 2 = dropdown, 3 = textInput
    let mut cb_default = false;
    let mut cb_checked: Option<bool> = None;
    let mut dd_result: Option<usize> = None;
    let mut dd_default: usize = 0;
    let mut dd_options: Vec<String> = Vec::new();
    let mut text_default = String::new();

    for ev in events {
        let XmlEvent::Start { name: tag, attrs } = ev else {
            continue;
        };
        match *tag {
            "w:name" => {
                if let Some(v) = attr(attrs, "w:val") {
                    name = v.into_owned();
                }
            }
            "w:checkBox" => kind = 1,
            "w:ddList" => kind = 2,
            "w:textInput" => kind = 3,
            "w:checked" if kind == 1 => {
                cb_checked = Some(
                    attr(attrs, "w:val")
                        .as_deref()
                        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false")),
                );
            }
            "w:default" => match kind {
                1 => {
                    cb_default = attr(attrs, "w:val")
                        .as_deref()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                }
                2 => {
                    dd_default = attr(attrs, "w:val")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                }
                3 => {
                    if let Some(v) = attr(attrs, "w:val") {
                        text_default = v.into_owned();
                    }
                }
                _ => {}
            },
            "w:result" if kind == 2 => {
                dd_result = attr(attrs, "w:val").and_then(|v| v.parse::<usize>().ok());
            }
            "w:listEntry" if kind == 2 && dd_options.len() < MAX_FORM_DROPDOWN_OPTIONS => {
                if let Some(v) = attr(attrs, "w:val") {
                    dd_options.push(v.into_owned());
                }
            }
            _ => {}
        }
    }

    let ctrl = match kind {
        1 => RichFormControl::CheckBox {
            name,
            checked: cb_checked.unwrap_or(cb_default),
            label: String::new(),
        },
        2 => {
            if dd_options.is_empty() {
                return None;
            }
            let selected = dd_result
                .unwrap_or(dd_default)
                .min(dd_options.len().saturating_sub(1));
            RichFormControl::DropDown {
                name,
                options: dd_options,
                selected,
            }
        }
        3 => RichFormControl::TextInput {
            name,
            value: String::new(),
            default_text: text_default,
        },
        _ => return None,
    };
    ctrl.checked()
}

/// Incremental state held by `DocxWalker` while reading a `<w:fldChar><w:ffData>` field.
#[derive(Default)]
pub(crate) struct DocxFormReaderState {
    pending: Option<RichFormControl>,
    pub(crate) in_result: bool,
    result_text: String,
    pub(crate) count: usize,
}

impl DocxFormReaderState {
    pub(crate) fn on_ff_data(&mut self, events: &[XmlEvent<'_>]) {
        if self.count >= MAX_FORM_CONTROLS_PER_DOC {
            return;
        }
        if let Some(ctrl) = parse_docx_ff_data(events) {
            self.pending = Some(ctrl);
            self.in_result = false;
            self.result_text.clear();
        }
    }

    #[inline]
    pub(crate) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn push_result_text(&mut self, text: &str) {
        if self.result_text.len().saturating_add(text.len()) <= MAX_FORM_FIELD_BYTES {
            self.result_text.push_str(text);
        }
    }

    pub(crate) fn finish(&mut self) -> Option<RichFormControl> {
        self.in_result = false;
        let mut ctrl = self.pending.take()?;
        let res = std::mem::take(&mut self.result_text);
        match &mut ctrl {
            RichFormControl::CheckBox { label, .. } => {
                let cleaned = res.trim_start_matches(['\u{2610}', '\u{2611}', '\u{2612}', ' ']);
                if !cleaned.is_empty() && cleaned.len() <= MAX_FORM_FIELD_BYTES {
                    *label = cleaned.to_string();
                }
            }
            RichFormControl::TextInput { value, .. } => {
                if !res.is_empty() && res.len() <= MAX_FORM_FIELD_BYTES {
                    *value = res;
                }
            }
            RichFormControl::DropDown { .. } => {}
        }
        self.count += 1;
        ctrl.checked()
    }
}

/// Converts an already-packed DOCX archive into a `.dotx` WordprocessingML template archive.
pub fn docx_bytes_to_dotx(docx: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    let entries = ZipArchiveCodec::unpack(docx, &crate::ZipSecurityPolicy::default())?;
    let packed: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|entry| {
            if entry.path == "[Content_Types].xml" {
                let xml = String::from_utf8_lossy(&entry.data);
                let replaced = xml
                    .replacen(DOCX_MAIN_CONTENT_TYPE, DOTX_TEMPLATE_CONTENT_TYPE, 1)
                    .into_bytes();
                (entry.path, replaced)
            } else {
                (entry.path, entry.data)
            }
        })
        .collect();
    ZipArchiveCodec::pack_compressed(&packed)
}

/// Packs a [`RichDocument`] as a WordprocessingML template (`.dotx`), setting the main part
/// content type to `wordprocessingml.template.main+xml` (`PD-426`).
pub fn pack_dotx_rich(doc: &RichDocument) -> Result<Vec<u8>, EasyOfficeError> {
    let mut entries = crate::rich_writers::docx_rich_entries(doc)?;
    for (name, bytes) in &mut entries {
        if name == "[Content_Types].xml" {
            let xml = String::from_utf8_lossy(bytes);
            *bytes = xml
                .replacen(DOCX_MAIN_CONTENT_TYPE, DOTX_TEMPLATE_CONTENT_TYPE, 1)
                .into_bytes();
            break;
        }
    }
    ZipArchiveCodec::pack_compressed(&entries)
}
