use std::collections::HashMap;

use crate::letter_spacing;
use crate::rich_document::{
    highlight_name_to_hex, normalize_hex_color, RichColumns, RichLineSpacing, RichToc,
};
use crate::rich_read_numbering::{Numbering, LIST_LEVELS};
use crate::rich_toc_source::RichTocSource;
use crate::rich_toc_writers::generated_role_from_name;
use crate::rich_xml::{
    heading_level_from_name, take_toc_page, toc_role_from_name, toggle_on, CharFmt,
};
use crate::xml_stream::{attr, Attrs, XmlEvent, XmlReader};
use crate::{
    EasyOfficeError, RichAlignment, RichImage, RichListKind, RichParagraph, RichRun, RichScript,
};

pub(crate) const MAX_STYLE_INHERIT_DEPTH: usize = 16;

#[derive(Default)]
pub(super) struct ParaState {
    pub(super) runs: Vec<RichRun>,
    pub(super) style_id: Option<String>,
    pub(super) jc: Option<String>,
    pub(super) num_id: Option<String>,
    pub(super) ilvl: Option<usize>,
    pub(super) outline: Option<u8>,
    pub(super) images: Vec<RichImage>,
    pub(super) charts: Vec<crate::RichDocChart>,
    pub(super) left_indent: Option<u32>,
    pub(super) right_indent: Option<u32>,
    pub(super) first_line: Option<i32>,
    pub(super) line_spacing: Option<RichLineSpacing>,
    pub(super) space_before: Option<u32>,
    pub(super) space_after: Option<u32>,
    pub(super) bookmark: Option<u32>,
    /// The source of the generated block (table of figures, index) whose field is open in this paragraph.
    pub(super) toc_source: crate::rich_toc_source::RichTocSource,
    pub(super) tab_leader: Option<String>,
    pub(super) page_break_before: bool,
    pub(super) page_break_after: bool,
    pub(super) sect_end: Option<Option<RichColumns>>,
    /// PD-401: the paragraph features read so far, the look of the columns of the section this paragraph ends, a column
    /// break after the paragraph's text, and whether the paragraph mark's run properties are open.
    pub(super) word: crate::rich_word_blocks::RichParagraphWord,
    pub(super) sect_look: Option<crate::rich_word_blocks::RichColumnLook>,
    pub(super) column_break_after: bool,
    pub(super) in_mark_rpr: bool,
    /// Inside the paragraph's `w:pBdr`.
    pub(super) in_pbdr: bool,
    /// The ordinal of the section a `w:sectPr` in this paragraph closed (the section break after it, PD-395).
    pub(super) section_ordinal: Option<usize>,
    pub(super) zones: Vec<(String, Vec<RichRun>)>,
    pub(super) task_checkbox: Option<bool>,
    pub(super) strip_task_space: bool,
    /// Runs before this index are known to hold only blank text (see [`Self::runs_are_blank`]).
    pub(super) blank_prefix: usize,
    /// A run with text was seen, so the paragraph's runs are not all blank.
    pub(super) has_text_run: bool,
}

impl ParaState {
    /// Whether every run so far is blank. Each call scans only the runs added since the last one, so
    /// a page break after each of N blank runs costs O(N), not O(N^2) (PD-262). The last run is never
    /// cached because later text can still be appended to it.
    pub(super) fn runs_are_blank(&mut self) -> bool {
        if self.runs.len() < self.blank_prefix {
            self.blank_prefix = 0;
            self.has_text_run = false;
        }
        if self.has_text_run {
            return false;
        }
        let stable = self.runs.len().saturating_sub(1);
        while self.blank_prefix < stable {
            if !self.runs[self.blank_prefix].text.trim().is_empty() {
                self.has_text_run = true;
                return false;
            }
            self.blank_prefix += 1;
        }
        self.runs.last().is_none_or(|r| r.text.trim().is_empty())
    }

    /// Takes the runs and forgets what was known about them.
    pub(super) fn take_runs(&mut self) -> Vec<RichRun> {
        self.blank_prefix = 0;
        self.has_text_run = false;
        std::mem::take(&mut self.runs)
    }
}

#[inline]
fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

pub(super) struct Resolver<'a> {
    pub(super) styles: &'a HashMap<String, DocxStyle>,
    pub(super) numbering: &'a Numbering,
}

impl Resolver<'_> {
    pub(super) fn resolve_style_chain(&self, start_id: &str) -> (u8, Option<RichListKind>) {
        let mut heading = heading_level_from_name(start_id);
        let mut list_from_style = None;
        let mut cursor = Some(start_id);
        for _ in 0..MAX_STYLE_INHERIT_DEPTH {
            let Some(style_id) = cursor else {
                break;
            };
            if heading == 0 {
                heading = heading_level_from_name(style_id);
            }
            let Some(style) = self.styles.get(style_id) else {
                break;
            };
            if let Some(style_name) = style.name.as_deref() {
                if heading == 0 {
                    heading = heading_level_from_name(style_name);
                }
                list_from_style = list_from_style.or_else(|| {
                    if starts_with_ignore_ascii_case(style_name, "list bullet") {
                        Some(RichListKind::Bullet)
                    } else if starts_with_ignore_ascii_case(style_name, "list number") {
                        Some(RichListKind::Ordered)
                    } else {
                        None
                    }
                });
            }
            if heading == 0 {
                if let Some(lvl) = style.outline_lvl.filter(|&l| l < 9) {
                    heading = (lvl + 1).min(6);
                }
            }
            cursor = style.based_on.as_deref();
        }
        (heading, list_from_style)
    }

    /// The role of a paragraph in a generated block: the `TOC` styles in a table of contents, the styles of the captions
    /// list and of the index inside the field of one (a style of one of them outside its field is a plain paragraph).
    fn toc_role(&self, style_id: &str, source: &RichTocSource) -> Option<RichToc> {
        let role = |name: &str| match source {
            RichTocSource::Headings => toc_role_from_name(name),
            _ => generated_role_from_name(name, source),
        };
        role(style_id).or_else(|| role(self.styles.get(style_id)?.name.as_deref()?))
    }

    pub(super) fn finish(&self, mut p: ParaState) -> RichParagraph {
        let toc = p
            .style_id
            .as_deref()
            .and_then(|id| self.toc_role(id, &p.toc_source));
        let toc_source = if toc.is_some() {
            std::mem::take(&mut p.toc_source)
        } else {
            RichTocSource::Headings
        };
        let (mut heading, style_list) = p
            .style_id
            .as_deref()
            .map_or((0, None), |id| self.resolve_style_chain(id));
        if toc.is_some() {
            heading = 0;
        } else if heading == 0 {
            if let Some(level) = p.outline.filter(|l| *l < 9) {
                heading = (level + 1).min(6);
            }
        }
        let level = p.ilvl.unwrap_or(0).min(LIST_LEVELS - 1);
        let numbered = p
            .num_id
            .as_deref()
            .filter(|id| *id != "0")
            .map(|id| self.numbering.level(id, level));
        let (mut list, mut list_number) = match (heading, style_list, numbered) {
            (1.., ..) => (None, None),
            (_, Some(kind), def) => (
                Some(kind),
                def.filter(|d| d.kind == kind).and_then(|d| d.number),
            ),
            (_, None, Some(def)) => (Some(def.kind), def.number),
            (_, None, None) => (None, None),
        };
        let mut task_checked = false;
        let mut list_level = if list.is_some() { level as u8 } else { 0 };
        if heading == 0 && toc.is_none() {
            if let Some(checked) = p.task_checkbox {
                list = Some(RichListKind::Task);
                task_checked = checked;
                list_number = None;
                list_level = if p.ilvl.is_some() {
                    level as u8
                } else if p.first_line == Some(-360)
                    && p.left_indent
                        .is_some_and(|l| (720..=6480).contains(&l) && l % 720 == 0)
                {
                    let recovered = ((p.left_indent.unwrap_or(720) / 720) - 1) as u8;
                    p.left_indent = None;
                    p.first_line = None;
                    recovered
                } else {
                    0
                };
            }
        }
        // The page numbers of an index are text of the entry (a list of pages), so only the other blocks split one off.
        let toc_page = match toc {
            Some(RichToc::Entry(_))
                if !matches!(
                    toc_source,
                    RichTocSource::Index { .. } | RichTocSource::Bibliography { .. }
                ) =>
            {
                take_toc_page(&mut p.runs)
            }
            _ => None,
        };
        let custom = p
            .style_id
            .as_deref()
            .and_then(|id| self.styles.get(id))
            .and_then(|st| st.custom.as_ref())
            .map(|(_, def)| def);
        let word = super::word_blocks::finish_word(std::mem::take(&mut p.word), toc.is_some());
        let mut paragraph = RichParagraph {
            word,
            list_level,
            list_number,
            task_checked,
            alignment: p.jc.as_deref().and_then(RichAlignment::parse),
            runs: p.runs,
            heading_level: heading,
            list,
            left_indent_twips: p.left_indent,
            right_indent_twips: p.right_indent,
            first_line_indent_twips: p.first_line,
            line_spacing: p.line_spacing,
            space_before_twips: p.space_before,
            space_after_twips: p.space_after,
            toc,
            toc_source: (toc_source != RichTocSource::Headings).then(|| Box::new(toc_source)),
            bookmark: p.bookmark,
            toc_page,
            toc_dots: toc_page.is_some() && p.tab_leader.as_deref().is_none_or(|l| l == "dot"),
            page_break_before: p.page_break_before,
            caption: heading == 0
                && toc.is_none()
                && p.style_id
                    .as_deref()
                    .is_some_and(|id| self.is_caption_style(id)),
            ..RichParagraph::default()
        };
        if let Some(def) = custom.filter(|_| heading == 0 && toc.is_none()) {
            super::word_blocks::apply_style_def(&mut paragraph, def);
        }
        paragraph
    }

    /// Whether a style is the built-in caption style (`Caption`, or a style named `caption`).
    fn is_caption_style(&self, style_id: &str) -> bool {
        style_id.eq_ignore_ascii_case("caption")
            || self
                .styles
                .get(style_id)
                .and_then(|st| st.name.as_deref())
                .is_some_and(|name| name.eq_ignore_ascii_case("caption"))
    }
}

/// Applies a run-property element (`w:b`, `w:sz`, ...) to `fmt`.
pub(super) fn apply_run_property(
    fmt: &mut CharFmt,
    w14_ctx: &mut u8,
    name: &str,
    attrs: &Attrs<'_>,
) {
    let val = attr(attrs, "w:val");
    let val = val.as_deref();
    match name {
        "w:b" => fmt.bold = toggle_on(val),
        "w:i" => fmt.italic = toggle_on(val),
        "w:strike" => fmt.strike = toggle_on(val),
        "w:dstrike" | "w:caps" | "w:smallCaps" | "w:vanish" | "w:em" => {
            fmt.advanced.fx.apply_docx_property(name, attrs);
        }
        "w:u" => {
            fmt.underline = toggle_on(val);
            fmt.advanced.fx.apply_docx_property(name, attrs);
        }
        "w:rFonts" => {
            // The Latin face is `ascii`, `hAnsi` or `cs` (the first named); `eastAsia` is the East Asian one.
            let keys: (&[&str], &[&str]) = (&["w:ascii", "w:hAnsi", "w:cs"], &["w:eastAsia"]);
            fmt.set_fonts_from_attrs(attrs, keys, false);
        }
        "w:sz" => fmt.size_half_pt = val.and_then(|v| v.parse::<u16>().ok()).filter(|v| *v > 0),
        "w:spacing" => {
            fmt.letter_spacing_twips = val
                .and_then(|v| v.trim().parse::<i64>().ok())
                .and_then(letter_spacing);
        }
        "w:w" | "w:kern" | "w:position" | "w:snapToGrid" => {
            fmt.advanced.apply_docx_property(name, val);
        }
        _ if name.starts_with("w14:") => {
            fmt.advanced.fx.apply_docx_w14(w14_ctx, name, attrs);
            fmt.advanced.open_type.apply_docx_property(name, attrs);
        }
        "w:color" => fmt.color = val.and_then(normalize_hex_color),
        "w:highlight" => fmt.highlight = val.and_then(highlight_name_to_hex),
        "w:vertAlign" => {
            fmt.script = match val {
                Some("superscript") => RichScript::Superscript,
                Some("subscript") => RichScript::Subscript,
                _ => RichScript::Normal,
            };
        }
        "w:shd" => {
            if let Some(fill) = attr(attrs, "w:fill")
                .as_deref()
                .and_then(normalize_hex_color)
            {
                fmt.highlight = Some(fill);
            }
        }
        _ => {}
    }
}

#[derive(Default, Clone, Debug)]
pub(crate) struct DocxStyle {
    pub(crate) name: Option<String>,
    pub(crate) based_on: Option<String>,
    pub(crate) outline_lvl: Option<u8>,
    /// The look of a paragraph style the user made (`w:customStyle`) and its place among the styles of the file.
    pub(crate) custom: Option<(usize, crate::rich_word_blocks::RichStyleDef)>,
}

/// Maps OOXML `w:style/@w:styleId` to its metadata (`w:name`, `w:basedOn`, `w:outlineLvl`, custom style)
/// per ECMA-376 Part 1 §17.7.4.17.
#[cfg(test)]
pub(crate) fn read_styles(xml: &str) -> Result<HashMap<String, DocxStyle>, EasyOfficeError> {
    read_styles_with_notes(xml).map(|(styles, _)| styles)
}

/// What reading the styles of the user left out (PD-401): a style past the bound of the reader, and a style that holds more
/// than the look the editor keeps (a next or linked style, a base other than the normal one, other paragraph or run properties).
#[derive(Default, Clone, Copy)]
pub(super) struct StyleNotes {
    pub(super) overflow: bool,
    pub(super) lossy: bool,
}

/// [`read_styles`] with what it left out.
pub(super) fn read_styles_with_notes(
    xml: &str,
) -> Result<(HashMap<String, DocxStyle>, StyleNotes), EasyOfficeError> {
    let mut styles: HashMap<String, DocxStyle> = HashMap::new();
    let mut notes = StyleNotes::default();
    let mut active: Option<(String, DocxStyle)> = None;
    let mut builder: Option<super::word_blocks::StyleBuilder> = None;
    let (mut seen, mut custom_seen) = (0usize, 0usize);
    for ev in XmlReader::new(xml) {
        let ev = ev?;
        match &ev {
            XmlEvent::Start { name, attrs } => {
                if let Some(b) = builder.as_mut() {
                    b.on_start(name, attrs);
                }
            }
            XmlEvent::End(name) => {
                if let Some(b) = builder.as_mut() {
                    b.on_end(name);
                }
            }
            XmlEvent::Text(_) => {}
        }
        match ev {
            XmlEvent::Start {
                name: "w:style",
                attrs,
            } => {
                if let Some((prev_id, prev_style)) = active.take() {
                    styles.insert(prev_id, prev_style);
                }
                seen += 1;
                builder = super::word_blocks::StyleBuilder::start(&attrs);
                if builder.is_some() {
                    custom_seen += 1;
                    if custom_seen > crate::rich_word_blocks::MAX_CUSTOM_STYLES * 8 {
                        builder = None;
                        notes.overflow = true;
                    }
                }
                if let Some(id) = attr(&attrs, "w:styleId") {
                    let key = id.into_owned();
                    let base = styles.remove(&key).unwrap_or_default();
                    active = Some((key, base));
                }
            }
            XmlEvent::Start {
                name: "w:name",
                attrs,
            } => {
                if let (Some((_, st)), Some(val)) = (active.as_mut(), attr(&attrs, "w:val")) {
                    st.name = Some(val.into_owned());
                }
            }
            XmlEvent::Start {
                name: "w:basedOn",
                attrs,
            } => {
                if let (Some((_, st)), Some(val)) = (active.as_mut(), attr(&attrs, "w:val")) {
                    st.based_on = Some(val.into_owned());
                }
            }
            XmlEvent::Start {
                name: "w:outlineLvl",
                attrs,
            } => {
                if let (Some((_, st)), Some(val)) = (active.as_mut(), attr(&attrs, "w:val")) {
                    if let Ok(lvl) = val.parse::<u8>() {
                        st.outline_lvl = Some(lvl);
                    }
                }
            }
            XmlEvent::End("w:style") => {
                let built = builder.take();
                notes.lossy |= built.as_ref().is_some_and(|b| b.lossy);
                let def = built.and_then(super::word_blocks::StyleBuilder::finish);
                if let Some((id, mut st)) = active.take() {
                    if let Some(def) = def {
                        st.custom = Some((seen, def));
                    }
                    styles.insert(id, st);
                }
            }
            _ => {}
        }
    }
    if let Some((id, st)) = active {
        styles.insert(id, st);
    }
    Ok((styles, notes))
}
