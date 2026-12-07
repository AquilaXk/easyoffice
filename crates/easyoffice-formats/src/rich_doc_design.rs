//! Document-level design theme (`word/theme/theme1.xml`), edit restriction
//! (`word/settings.xml` `<w:documentProtection>`), and picture object-layer metadata
//! (shape mask `<a:prstGeom>`, z-order `relativeHeight`, lock, visibility, logical group)
//! for DOC and Pages windows (`PD-471`).
//!
//! All untrusted values are bounded and validated Fail-Closed.

use crate::xml_stream::{attr, Attrs, XmlEvent, XmlReader};
use crate::{normalize_hex_color, EasyOfficeError, XmlSanitizer};

pub const MAX_DOC_IMAGE_Z_INDEX: i32 = 10_000;
pub const MAX_DOC_OBJECT_GROUP_ID: u16 = 256;
pub const DOCX_BASE_RELATIVE_HEIGHT: i64 = 251_658_240;
pub const MAX_THEME_NAME_CHARS: usize = 64;
pub const MAX_THEME_FONT_CHARS: usize = 128;
const MAX_PROTECTION_HASH_CHARS: usize = 128;
const MAX_PROTECTION_SALT_CHARS: usize = 64;

pub(crate) const DOCX_THEME_PART: &str = "word/theme/theme1.xml";
pub(crate) const DOCX_THEME_REL_ID: &str = "rIdTheme1";
const DOCX_THEME_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";
const DOCX_THEME_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.theme+xml";

/// DrawingML preset geometry used to mask a picture (`포맷 ▸ 이미지 ▸ 도형으로 마스크`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RichImageMask {
    Ellipse,
    RoundRect,
    Triangle,
    Diamond,
    Star5,
    Hexagon,
    RtTriangle,
}

impl RichImageMask {
    pub const ALL: [Self; 7] = [
        Self::Ellipse,
        Self::RoundRect,
        Self::Triangle,
        Self::Diamond,
        Self::Star5,
        Self::Hexagon,
        Self::RtTriangle,
    ];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Ellipse => "ellipse",
            Self::RoundRect => "roundRect",
            Self::Triangle => "triangle",
            Self::Diamond => "diamond",
            Self::Star5 => "star5",
            Self::Hexagon => "hexagon",
            Self::RtTriangle => "rtTriangle",
        }
    }

    pub const fn ooxml_prst(self) -> &'static str {
        self.wire_name()
    }

    pub fn from_wire_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.wire_name() == name)
    }

    pub fn from_ooxml_prst(prst: &str) -> Option<Self> {
        Self::from_wire_name(prst)
    }
}

/// Object-layer arrangement and shape mask metadata carried by a [`crate::RichImage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RichImageArrange {
    pub mask_shape: Option<RichImageMask>,
    /// Relative stacking delta around [`DOCX_BASE_RELATIVE_HEIGHT`], bounded to `±10_000` (non-zero).
    pub z_index: Option<i32>,
    pub locked: bool,
    pub hidden: bool,
    /// Logical group number (`1..=256`) shared by grouped document objects.
    pub group_id: Option<u16>,
}

impl RichImageArrange {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn checked(self) -> Option<Self> {
        let z_ok = self.z_index.is_none_or(|z| {
            z != 0 && (-MAX_DOC_IMAGE_Z_INDEX..=MAX_DOC_IMAGE_Z_INDEX).contains(&z)
        });
        let grp_ok = self
            .group_id
            .is_none_or(|g| (1..=MAX_DOC_OBJECT_GROUP_ID).contains(&g));
        (z_ok && grp_ok).then_some(self)
    }
}

/// Document theme (`디자인 ▸ 테마·색·글꼴·스타일 집합·단락 간격·효과`) persisted to `word/theme/theme1.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichDocTheme {
    pub name: String,
    /// DrawingML 12-slot color scheme: `[dk1, lt1, dk2, lt2, accent1..6, hlink, folHlink]`.
    pub colors: [String; 12],
    pub major_font: String,
    pub minor_font: String,
    pub style_set: Option<String>,
    pub para_spacing: Option<String>,
    pub effect: Option<String>,
}

pub const ALLOWED_STYLE_SETS: [&str; 5] = ["default", "simple", "modern", "formal", "shaded"];
pub const ALLOWED_PARA_SPACINGS: [&str; 6] =
    ["none", "compact", "tight", "open", "relaxed", "double"];
pub const ALLOWED_THEME_EFFECTS: [&str; 4] = ["office", "subtle", "moderate", "intense"];

const CLR_SLOT_NAMES: [&str; 12] = [
    "a:dk1",
    "a:lt1",
    "a:dk2",
    "a:lt2",
    "a:accent1",
    "a:accent2",
    "a:accent3",
    "a:accent4",
    "a:accent5",
    "a:accent6",
    "a:hlink",
    "a:folHlink",
];

fn clean_label(raw: &str, max_chars: usize) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_string())
}

impl RichDocTheme {
    pub fn checked(self) -> Option<Self> {
        let name = clean_label(&self.name, MAX_THEME_NAME_CHARS)?;
        let major_font = clean_label(&self.major_font, MAX_THEME_FONT_CHARS)?;
        let minor_font = clean_label(&self.minor_font, MAX_THEME_FONT_CHARS)?;
        let mut colors: [String; 12] = Default::default();
        for (idx, raw) in self.colors.iter().enumerate() {
            colors[idx] = normalize_hex_color(raw)?;
        }
        let style_set = match self.style_set {
            None => None,
            Some(s) if ALLOWED_STYLE_SETS.contains(&s.as_str()) => Some(s),
            Some(_) => return None,
        };
        let para_spacing = match self.para_spacing {
            None => None,
            Some(s) if ALLOWED_PARA_SPACINGS.contains(&s.as_str()) => Some(s),
            Some(_) => return None,
        };
        let effect = match self.effect {
            None => None,
            Some(s) if ALLOWED_THEME_EFFECTS.contains(&s.as_str()) => Some(s),
            Some(_) => return None,
        };
        Some(Self {
            name,
            colors,
            major_font,
            minor_font,
            style_set,
            para_spacing,
            effect,
        })
    }

    /// Generates `word/theme/theme1.xml`, its relationship, and content-type override.
    pub(crate) fn docx_parts(&self) -> (String, String, String) {
        let name_esc = XmlSanitizer::escape(&self.name);
        let major_esc = XmlSanitizer::escape(&self.major_font);
        let minor_esc = XmlSanitizer::escape(&self.minor_font);
        let mut clr = String::with_capacity(512);
        for (tag, hex) in CLR_SLOT_NAMES.iter().zip(self.colors.iter()) {
            let h = normalize_hex_color(hex).unwrap_or_else(|| "000000".to_string());
            clr.push_str(&format!("<{tag}><a:srgbClr val=\"{h}\"/></{tag}>"));
        }
        let ext_lst = if self.style_set.is_some()
            || self.para_spacing.is_some()
            || self.effect.is_some()
        {
            let mut attrs = String::new();
            if let Some(ref s) = self.style_set {
                attrs.push_str(&format!(" styleSet=\"{}\"", XmlSanitizer::escape(s)));
            }
            if let Some(ref s) = self.para_spacing {
                attrs.push_str(&format!(" paraSpacing=\"{}\"", XmlSanitizer::escape(s)));
            }
            if let Some(ref s) = self.effect {
                attrs.push_str(&format!(" effect=\"{}\"", XmlSanitizer::escape(s)));
            }
            format!(
                "<a:extLst><a:ext uri=\"urn:easyoffice:doc-design:1\"><eoDocDesign xmlns=\"urn:easyoffice:doc-design:1\"{attrs}/></a:ext></a:extLst>"
            )
        } else {
            String::new()
        };
        let xml = format!(
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
                "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"{name}\">",
                "<a:themeElements>",
                "<a:clrScheme name=\"{name}\">{clr}</a:clrScheme>",
                "<a:fontScheme name=\"{name}\">",
                "<a:majorFont><a:latin typeface=\"{major}\"/><a:ea typeface=\"{major}\"/><a:cs typeface=\"{major}\"/></a:majorFont>",
                "<a:minorFont><a:latin typeface=\"{minor}\"/><a:ea typeface=\"{minor}\"/><a:cs typeface=\"{minor}\"/></a:minorFont>",
                "</a:fontScheme>",
                "<a:fmtScheme name=\"{name}\">",
                "<a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:fillStyleLst>",
                "<a:lnStyleLst><a:ln w=\"6350\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"12700\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln></a:lnStyleLst>",
                "<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>",
                "<a:bgFillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:bgFillStyleLst>",
                "</a:fmtScheme>",
                "</a:themeElements>",
                "{ext_lst}",
                "</a:theme>"
            ),
            name = name_esc,
            clr = clr,
            major = major_esc,
            minor = minor_esc,
            ext_lst = ext_lst,
        );
        let rel = format!(
            "<Relationship Id=\"{DOCX_THEME_REL_ID}\" Type=\"{DOCX_THEME_REL_TYPE}\" Target=\"theme/theme1.xml\"/>"
        );
        let ct = format!(
            "<Override PartName=\"/{DOCX_THEME_PART}\" ContentType=\"{DOCX_THEME_CONTENT_TYPE}\"/>"
        );
        (xml, rel, ct)
    }
}

/// Registers `word/theme/theme1.xml` rel/content-type when `theme` is valid and returns its XML.
pub(crate) fn register_docx_theme(
    theme: Option<&RichDocTheme>,
    rels: &mut String,
    content_types: &mut String,
) -> Option<String> {
    let (xml, rel, ct) = theme.and_then(|t| t.clone().checked())?.docx_parts();
    rels.push_str(&rel);
    content_types.push_str(&ct);
    Some(xml)
}

/// Reads color and font scheme from `word/theme/theme1.xml` when all 12 slots are present.
pub fn read_docx_theme(xml: &str) -> Result<Option<RichDocTheme>, EasyOfficeError> {
    let mut name = String::new();
    let mut colors: [Option<String>; 12] = Default::default();
    let mut in_theme_elements = false;
    let mut in_primary_clr_scheme = false;
    let mut clr_scheme_done = false;
    let mut active_slot: Option<usize> = None;
    let mut in_major = false;
    let mut in_minor = false;
    let mut major_ea = String::new();
    let mut major_hang = String::new();
    let mut major_latin = String::new();
    let mut minor_ea = String::new();
    let mut minor_hang = String::new();
    let mut minor_latin = String::new();
    let mut style_set: Option<String> = None;
    let mut para_spacing: Option<String> = None;
    let mut effect: Option<String> = None;

    for event in XmlReader::new(xml) {
        match event? {
            XmlEvent::Start { name: tag, attrs } => {
                if tag == "a:theme" && name.is_empty() {
                    if let Some(n) = attr(&attrs, "name") {
                        name = n.into_owned();
                    }
                } else if tag == "a:themeElements" {
                    in_theme_elements = true;
                } else if tag == "a:clrScheme" && in_theme_elements && !clr_scheme_done {
                    in_primary_clr_scheme = true;
                } else if in_primary_clr_scheme {
                    if let Some(slot) = CLR_SLOT_NAMES.iter().position(|&t| t == tag) {
                        active_slot = Some(slot);
                    } else if let Some(slot) = active_slot {
                        if tag == "a:srgbClr" || tag == "a:sysClr" {
                            let raw = if tag == "a:srgbClr" {
                                attr(&attrs, "val")
                            } else {
                                attr(&attrs, "lastClr")
                            };
                            if let Some(hex) = raw.as_deref().and_then(normalize_hex_color) {
                                colors[slot] = Some(hex);
                            }
                        }
                    }
                } else if tag == "a:majorFont" && in_theme_elements {
                    in_major = true;
                } else if tag == "a:minorFont" && in_theme_elements {
                    in_minor = true;
                } else if (in_major || in_minor)
                    && (tag == "a:ea" || tag == "a:latin" || tag == "a:font")
                {
                    if let Some(tf) = attr(&attrs, "typeface").filter(|v| !v.trim().is_empty()) {
                        match (in_major, tag) {
                            (true, "a:ea") if major_ea.is_empty() => major_ea = tf.into_owned(),
                            (true, "a:font")
                                if major_hang.is_empty()
                                    && attr(&attrs, "script").as_deref() == Some("Hang") =>
                            {
                                major_hang = tf.into_owned()
                            }
                            (true, "a:latin") if major_latin.is_empty() => {
                                major_latin = tf.into_owned()
                            }
                            (false, "a:ea") if minor_ea.is_empty() => minor_ea = tf.into_owned(),
                            (false, "a:font")
                                if minor_hang.is_empty()
                                    && attr(&attrs, "script").as_deref() == Some("Hang") =>
                            {
                                minor_hang = tf.into_owned()
                            }
                            (false, "a:latin") if minor_latin.is_empty() => {
                                minor_latin = tf.into_owned()
                            }
                            _ => {}
                        }
                    }
                } else if tag == "eoDocDesign" {
                    style_set = attr(&attrs, "styleSet")
                        .map(std::borrow::Cow::into_owned)
                        .filter(|s| ALLOWED_STYLE_SETS.contains(&s.as_str()));
                    para_spacing = attr(&attrs, "paraSpacing")
                        .map(std::borrow::Cow::into_owned)
                        .filter(|s| ALLOWED_PARA_SPACINGS.contains(&s.as_str()));
                    effect = attr(&attrs, "effect")
                        .map(std::borrow::Cow::into_owned)
                        .filter(|s| ALLOWED_THEME_EFFECTS.contains(&s.as_str()));
                }
            }
            XmlEvent::End(tag) => {
                if tag == "a:themeElements" {
                    in_theme_elements = false;
                } else if tag == "a:clrScheme" && in_primary_clr_scheme {
                    in_primary_clr_scheme = false;
                    clr_scheme_done = true;
                    active_slot = None;
                } else if CLR_SLOT_NAMES.contains(&tag) {
                    active_slot = None;
                } else if tag == "a:majorFont" {
                    in_major = false;
                } else if tag == "a:minorFont" {
                    in_minor = false;
                }
            }
            XmlEvent::Text(_) => {}
        }
    }

    if !colors.iter().all(Option::is_some) {
        return Ok(None);
    }
    let resolved: [String; 12] = std::array::from_fn(|i| colors[i].clone().unwrap_or_default());
    let major_font = if !major_ea.is_empty() {
        major_ea
    } else if !major_hang.is_empty() {
        major_hang
    } else if !major_latin.is_empty() {
        major_latin
    } else {
        "맑은 고딕".to_string()
    };
    let minor_font = if !minor_ea.is_empty() {
        minor_ea
    } else if !minor_hang.is_empty() {
        minor_hang
    } else if !minor_latin.is_empty() {
        minor_latin
    } else {
        major_font.clone()
    };
    let theme_name = if name.trim().is_empty() {
        "Office".to_string()
    } else {
        name
    };
    Ok(RichDocTheme {
        name: theme_name,
        colors: resolved,
        major_font,
        minor_font,
        style_set,
        para_spacing,
        effect,
    }
    .checked())
}

/// Allowed edit kind for `검토 ▸ 보호 ▸ 편집 제한` (`w:documentProtection@w:edit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RichEditRestriction {
    ReadOnly,
    Comments,
    TrackedChanges,
    Forms,
}

impl RichEditRestriction {
    pub const ALL: [Self; 4] = [
        Self::ReadOnly,
        Self::Comments,
        Self::TrackedChanges,
        Self::Forms,
    ];

    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::ReadOnly => "readOnly",
            Self::Comments => "comments",
            Self::TrackedChanges => "trackedChanges",
            Self::Forms => "forms",
        }
    }

    pub fn from_wire_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.wire_name() == name)
    }
}

/// Document edit restriction (`w:documentProtection` in `word/settings.xml`).
/// Plaintext passwords are never stored; only optional hash/salt strings are persisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichDocumentProtection {
    pub edit: RichEditRestriction,
    pub enforcement: bool,
    pub password_hash: Option<String>,
    pub salt: Option<String>,
}

fn valid_token(s: &str, max_len: usize) -> bool {
    !s.is_empty()
        && s.len() <= max_len
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
}

impl RichDocumentProtection {
    pub fn checked(self) -> Option<Self> {
        let hash_ok = self
            .password_hash
            .as_deref()
            .is_none_or(|h| valid_token(h, MAX_PROTECTION_HASH_CHARS));
        let salt_ok = self
            .salt
            .as_deref()
            .is_none_or(|s| valid_token(s, MAX_PROTECTION_SALT_CHARS));
        let pair_ok = self.password_hash.is_some() == self.salt.is_some()
            || (self.password_hash.is_some() && self.salt.is_none());
        (hash_ok && salt_ok && pair_ok).then_some(self)
    }

    /// Serializes `<w:documentProtection .../>` for `word/settings.xml`.
    pub(crate) fn docx_settings_xml(&self) -> String {
        let enf = u8::from(self.enforcement);
        let mut out = format!(
            "<w:documentProtection w:edit=\"{}\" w:enforcement=\"{enf}\"",
            self.edit.wire_name()
        );
        if let Some(hash) = &self.password_hash {
            out.push_str(&format!(
                " w:cryptProviderType=\"rsaAES\" w:cryptAlgorithmClass=\"hash\" w:cryptAlgorithmType=\"typeAny\" w:cryptAlgorithmSid=\"12\" w:cryptSpinCount=\"100000\" w:hash=\"{}\"",
                XmlSanitizer::escape(hash)
            ));
            if let Some(salt) = &self.salt {
                out.push_str(&format!(" w:salt=\"{}\"", XmlSanitizer::escape(salt)));
            }
        }
        out.push_str("/>");
        out
    }

    /// Parses `<w:documentProtection .../>` attributes from `word/settings.xml`.
    /// Malformed `w:hash`/`w:salt` attributes fail closed (`None`) instead of stripping the password hash.
    pub(crate) fn from_docx_attrs(attrs: &Attrs<'_>) -> Option<Self> {
        let edit = attr(attrs, "w:edit").and_then(|v| RichEditRestriction::from_wire_name(&v))?;
        let enforcement = attr(attrs, "w:enforcement")
            .as_deref()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let password_hash = match attr(attrs, "w:hash") {
            None => None,
            Some(raw) if valid_token(&raw, MAX_PROTECTION_HASH_CHARS) => Some(raw.into_owned()),
            Some(_) => return None,
        };
        let salt = match attr(attrs, "w:salt") {
            None => None,
            Some(raw) if valid_token(&raw, MAX_PROTECTION_SALT_CHARS) => Some(raw.into_owned()),
            Some(_) => return None,
        };
        Self {
            edit,
            enforcement,
            password_hash,
            salt,
        }
        .checked()
    }
}
