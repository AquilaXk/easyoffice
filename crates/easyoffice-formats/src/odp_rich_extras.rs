//! ODF 1.3 Presentation (`.odp`) parity helpers for slide comments (`office:annotation`),
//! interactive actions (`office:event-listeners` / `presentation:event-listener`), text body
//! properties (`style:writing-mode`, `draw:textarea-vertical-align`, `style:columns`),
//! per-run rich paragraphs (`text:span`), and Fontwork text warp (`draw:enhanced-geometry`).
//!
//! Reuse (구현 원칙 3단계):
//! (1) No maintained permissive Rust crate models these ODF presentation sub-trees;
//! (2) reuses `XmlEvent`, `XmlSanitizer`, `parse_length_pt`, `SlideComment`, `CommentLoss`,
//!     `SlideAction`, `SlideJump`, `SlideTextDir`, `SlideTextAnchor`, `TextColumns`,
//!     `SlideRichParagraph`, `SlideTextRun`, `TextWarp`, and `OdfTextStyle`;
//! (3) attribute and element names follow ODF 1.3 (§§10.6.2, 10.9.3, 14.1, 17.12, 20.165, 20.404)
//!     with Fail-Closed bounds.

use std::collections::HashMap;
use std::fmt::Write;

use crate::odp_ext_read::OdpExtStyles;
use crate::odp_text_style::OdfTextStyle;
use crate::rich_slide::{parse_length_pt, RichSlide, SlideTextAlign, MAX_SLIDE_TEXT_BYTES};
use crate::rich_slide_ext::{
    clean_comment_author, clean_iso_comment_date, CommentLoss, ElementFx, SlideAction,
    SlideComment, SlideJump, SlideParaFmt, SlideRichParagraph, SlideTextAnchor, SlideTextDir,
    SlideTextRun, TextColumns, TextWarp, MAX_COLUMN_SPACING_CPT, MAX_COMMENT_TEXT_BYTES,
    MAX_DECK_COMMENTS, MAX_SLIDE_COMMENTS, MAX_SLIDE_OUTLINE_LEVEL, MAX_SLIDE_RICH_PARAS,
    MAX_SLIDE_RUNS_PER_PARA, MAX_TEXT_COLUMNS,
};
use crate::xml_stream::{attr, local_name as loc, Attrs, XmlEvent};
use crate::XmlSanitizer;

/// Pending ODP action jump before slide page names are resolved to indices.
#[derive(Debug, Clone)]
pub(crate) enum RawOdpJump {
    Resolved(SlideJump),
    PageName(String),
}

/// Pending click/hover actions read from one element's `<office:event-listeners>`.
#[derive(Debug, Clone, Default)]
pub(crate) struct RawOdpAction {
    pub click: Option<RawOdpJump>,
    pub hover: Option<RawOdpJump>,
}

impl RawOdpAction {
    pub(crate) fn is_none(&self) -> bool {
        self.click.is_none() && self.hover.is_none()
    }
}

fn attr_of(attrs: &Attrs<'_>, qualified: &str) -> Option<String> {
    attr(attrs, qualified)
        .or_else(|| attr(attrs, loc(qualified)))
        .map(|s| s.into_owned())
}

/// Space count of an ODF `<text:s text:c="N"/>` element (defaults to 1, capped at 64 Fail-Closed).
fn space_count(attrs: &Attrs<'_>) -> usize {
    attr_of(attrs, "text:c")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(1, |n| n.clamp(1, 64))
}

// ---- Comments (`office:annotation`) ---------------------------------------------------------

/// Emits `<office:annotation>` elements inside `<draw:page>` for a slide's comments.
pub(crate) fn write_annotations(out: &mut String, comments: &[SlideComment]) {
    for c in comments {
        let _ = write!(
            out,
            "<office:annotation svg:x=\"10pt\" svg:y=\"10pt\"><dc:creator>{}</dc:creator>",
            XmlSanitizer::escape(&c.author)
        );
        if !c.date.is_empty() {
            let _ = write!(out, "<dc:date>{}</dc:date>", XmlSanitizer::escape(&c.date));
        }
        for line in c.text.split('\n') {
            let _ = write!(out, "<text:p>{}</text:p>", XmlSanitizer::escape(line));
        }
        out.push_str("</office:annotation>");
    }
}

const MAX_ANNOTATION_CREATOR_BYTES: usize = 512;
const MAX_ANNOTATION_DATE_BYTES: usize = 64;

/// Appends `src` to `dst` without exceeding `max_bytes`, stopping on a UTF-8 character boundary.
/// Returns `true` when all of `src` fit, or `false` when truncation occurred.
fn push_bounded(dst: &mut String, src: &str, max_bytes: usize) -> bool {
    if src.is_empty() {
        return true;
    }
    let rem = max_bytes.saturating_sub(dst.len());
    if rem == 0 {
        return false;
    }
    if src.len() <= rem {
        dst.push_str(src);
        return true;
    }
    let mut cut = rem;
    while cut > 0 && !src.is_char_boundary(cut) {
        cut -= 1;
    }
    dst.push_str(&src[..cut]);
    false
}

/// Reads one `<office:annotation>` subtree into `out`, applying the same Fail-Closed bounds
/// and `CommentLoss` accounting as the PPTX comment reader.
pub(crate) fn read_annotation(
    sub: &[XmlEvent<'_>],
    out: &mut Vec<SlideComment>,
    loss: &mut CommentLoss,
) {
    if out.len() >= MAX_SLIDE_COMMENTS || loss.kept as usize >= MAX_DECK_COMMENTS {
        loss.over_limit += 1;
        return;
    }
    let (mut in_creator, mut in_date, mut in_p) = (false, false, false);
    let (mut creator, mut date, mut text) = (String::new(), String::new(), String::new());
    let (mut para_count, mut too_long, mut date_too_long) = (0usize, false, false);
    let mut push_text = |piece: &str| {
        for c in piece.chars().filter(|c| !c.is_control() || *c == '\n') {
            if text.len() + c.len_utf8() > MAX_COMMENT_TEXT_BYTES {
                too_long = true;
                return;
            }
            text.push(c);
        }
    };
    for ev in sub {
        match ev {
            XmlEvent::Start { name, attrs } => match loc(name) {
                "creator" => in_creator = true,
                "date" => in_date = true,
                "p" => {
                    if para_count > 0 {
                        push_text("\n");
                    }
                    para_count += 1;
                    in_p = true;
                }
                "s" if in_p => {
                    for _ in 0..space_count(attrs) {
                        push_text(" ");
                    }
                }
                "tab" if in_p => push_text("\t"),
                "line-break" if in_p => push_text("\n"),
                _ => {}
            },
            XmlEvent::Text(t) => {
                if in_creator {
                    let _ = push_bounded(&mut creator, t, MAX_ANNOTATION_CREATOR_BYTES);
                } else if in_date {
                    if !push_bounded(&mut date, t, MAX_ANNOTATION_DATE_BYTES) {
                        date_too_long = true;
                    }
                } else if in_p {
                    push_text(t);
                }
            }
            XmlEvent::End(name) => match loc(name) {
                "creator" => in_creator = false,
                "date" => in_date = false,
                "p" => in_p = false,
                _ => {}
            },
        }
    }
    match clean_comment_author(&creator) {
        Some(author) if !too_long && !text.trim().is_empty() => {
            loss.kept += 1;
            out.push(SlideComment {
                author,
                text,
                date: if date_too_long {
                    String::new()
                } else {
                    clean_iso_comment_date(&date)
                },
            });
        }
        _ => loss.unreadable += 1,
    }
}

// ---- Interactive Actions (`office:event-listeners` / `presentation:event-listener`) ---------

/// Emits `<office:event-listeners>` for a slide object's click/hover actions (empty if none).
pub(crate) fn write_action_listeners(out: &mut String, action: SlideAction, pages: &[String]) {
    if action.is_none() {
        return;
    }
    let mut inner = String::new();
    for (event_name, jump) in [("dom:click", action.click), ("dom:mouseover", action.hover)] {
        let Some(jump) = jump else { continue };
        match jump {
            SlideJump::Next => {
                let _ = write!(
                    inner,
                    "<presentation:event-listener script:event-name=\"{event_name}\" presentation:action=\"next-page\"/>"
                );
            }
            SlideJump::Previous => {
                let _ = write!(
                    inner,
                    "<presentation:event-listener script:event-name=\"{event_name}\" presentation:action=\"previous-page\"/>"
                );
            }
            SlideJump::First => {
                let _ = write!(
                    inner,
                    "<presentation:event-listener script:event-name=\"{event_name}\" presentation:action=\"first-page\"/>"
                );
            }
            SlideJump::Last => {
                let _ = write!(
                    inner,
                    "<presentation:event-listener script:event-name=\"{event_name}\" presentation:action=\"last-page\"/>"
                );
            }
            SlideJump::Slide(idx) => {
                if let Some(page_name) = pages.get(usize::from(idx)) {
                    let _ = write!(
                        inner,
                        "<presentation:event-listener script:event-name=\"{event_name}\" presentation:action=\"show\" xlink:href=\"#{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onRequest\"/>",
                        XmlSanitizer::escape(page_name)
                    );
                }
            }
        }
    }
    if !inner.is_empty() {
        out.push_str("<office:event-listeners>");
        out.push_str(&inner);
        out.push_str("</office:event-listeners>");
    }
}

/// Reads `<presentation:event-listener>` elements from an object's XML subtree (Fail-Closed).
/// Only fixed slide-navigation actions are accepted; `execute`, `sound`, `verb`, and external URLs are dropped.
pub(crate) fn read_action_listeners(sub: &[XmlEvent<'_>]) -> RawOdpAction {
    let mut action = RawOdpAction::default();
    for ev in sub {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        if loc(name) != "event-listener" {
            continue;
        }
        let Some(ev_name) = attr_of(attrs, "script:event-name") else {
            continue;
        };
        let slot = match ev_name.as_str() {
            "dom:click" | "click" => &mut action.click,
            "dom:mouseover" | "mouseover" => &mut action.hover,
            _ => continue,
        };
        if slot.is_some() {
            continue;
        }
        let Some(act) = attr_of(attrs, "presentation:action") else {
            continue;
        };
        let jump = match act.as_str() {
            "next-page" => Some(RawOdpJump::Resolved(SlideJump::Next)),
            "previous-page" => Some(RawOdpJump::Resolved(SlideJump::Previous)),
            "first-page" => Some(RawOdpJump::Resolved(SlideJump::First)),
            "last-page" => Some(RawOdpJump::Resolved(SlideJump::Last)),
            "show" => attr_of(attrs, "xlink:href")
                .and_then(|h| h.strip_prefix('#').map(str::to_string))
                .filter(|name| !name.is_empty())
                .map(RawOdpJump::PageName),
            _ => None,
        };
        if jump.is_some() {
            *slot = jump;
        }
    }
    action
}

/// Resolves all deferred ODP object actions once the full list of page names is known.
pub(crate) fn resolve_odp_actions(
    slides: &mut [RichSlide],
    pending: Vec<(usize, usize, RawOdpAction)>,
    page_names: &[String],
) {
    if pending.is_empty() {
        return;
    }
    let mut first_page: HashMap<&str, u16> = HashMap::with_capacity(page_names.len());
    for (idx, name) in page_names.iter().enumerate() {
        if let Ok(place) = u16::try_from(idx) {
            first_page.entry(name.as_str()).or_insert(place);
        }
    }
    let resolve = |j: Option<RawOdpJump>| -> Option<SlideJump> {
        match j? {
            RawOdpJump::Resolved(jump) => Some(jump),
            RawOdpJump::PageName(name) => {
                first_page.get(name.as_str()).copied().map(SlideJump::Slide)
            }
        }
    };
    for (slide_idx, el_idx, raw) in pending {
        let resolved = SlideAction {
            click: resolve(raw.click),
            hover: resolve(raw.hover),
        };
        if !resolved.is_none() {
            if let Some(slide) = slides.get_mut(slide_idx) {
                if let Some(el_id) = slide.elements.get(el_idx).map(|e| e.id().to_string()) {
                    slide.ext.fx_mut(&el_id).action = resolved;
                }
            }
        }
    }
}

// ---- Text Body Properties (`style:writing-mode`, `draw:textarea-vertical-align`, `style:columns`) ---

/// Emits `style:writing-mode`/`loext:writing-mode` and `draw:textarea-vertical-align` attributes.
pub(crate) fn text_body_attrs(fx: Option<&ElementFx>) -> String {
    let Some(fx) = fx else {
        return String::new();
    };
    let mut out = String::new();
    if let Some(dir) = fx.text_dir {
        match dir {
            SlideTextDir::Rotate90 => out.push_str(" style:writing-mode=\"tb-rl\""),
            SlideTextDir::Rotate270 => out.push_str(" loext:writing-mode=\"bt-lr\""),
            SlideTextDir::Stacked => out.push_str(" style:writing-mode=\"tb-lr\""),
        }
    }
    if let Some(anchor) = fx.text_anchor {
        let val = match anchor {
            SlideTextAnchor::Top => "top",
            SlideTextAnchor::Middle => "middle",
            SlideTextAnchor::Bottom => "bottom",
        };
        let _ = write!(out, " draw:textarea-vertical-align=\"{val}\"");
    }
    out
}

/// Emits `<style:columns fo:column-count="..." fo:column-gap="..."/>` child inside `<style:graphic-properties>`.
pub(crate) fn text_cols_child(fx: Option<&ElementFx>) -> String {
    let Some(cols) = fx.and_then(|f| f.text_cols).filter(|c| c.is_valid()) else {
        return String::new();
    };
    if cols.spacing_cpt > 0 {
        format!(
            "<style:columns fo:column-count=\"{}\" fo:column-gap=\"{:.2}pt\"/>",
            cols.count,
            f64::from(cols.spacing_cpt) / 100.0
        )
    } else {
        format!("<style:columns fo:column-count=\"{}\"/>", cols.count)
    }
}

/// Reads `SlideTextDir` from `<style:graphic-properties>` attributes (Fail-Closed).
pub(crate) fn read_text_dir(attrs: &Attrs<'_>) -> Option<SlideTextDir> {
    if let Some(lo) = attr(attrs, "loext:writing-mode") {
        if lo == "bt-lr" {
            return Some(SlideTextDir::Rotate270);
        }
    }
    match attr_of(attrs, "style:writing-mode").as_deref() {
        Some("tb-rl") => Some(SlideTextDir::Rotate90),
        Some("bt-lr") => Some(SlideTextDir::Rotate270),
        Some("tb-lr") => Some(SlideTextDir::Stacked),
        _ => None,
    }
}

/// Reads `SlideTextAnchor` from `<style:graphic-properties>` attributes (Fail-Closed).
pub(crate) fn read_text_anchor(attrs: &Attrs<'_>) -> Option<SlideTextAnchor> {
    match attr_of(attrs, "draw:textarea-vertical-align").as_deref() {
        Some("top") => Some(SlideTextAnchor::Top),
        Some("middle") => Some(SlideTextAnchor::Middle),
        Some("bottom") => Some(SlideTextAnchor::Bottom),
        _ => None,
    }
}

/// Reads `TextColumns` from `<style:columns>` attributes (Fail-Closed).
pub(crate) fn read_text_cols(attrs: &Attrs<'_>) -> Option<TextColumns> {
    let count = attr_of(attrs, "fo:column-count")?
        .trim()
        .parse::<u8>()
        .ok()?;
    if !(2..=MAX_TEXT_COLUMNS).contains(&count) {
        return None;
    }
    let spacing_cpt = attr_of(attrs, "fo:column-gap")
        .and_then(|v| parse_length_pt(&v))
        .filter(|pt| pt.is_finite() && *pt >= 0.0)
        .map(|pt| (pt * 100.0).round())
        .filter(|cpt| *cpt >= 0.0 && *cpt <= f64::from(MAX_COLUMN_SPACING_CPT))
        .map_or(0, |cpt| cpt as u32);
    let cols = TextColumns { count, spacing_cpt };
    cols.is_valid().then_some(cols)
}

// ---- Per-Run / Per-Paragraph Rich Text Scanner ---------------------------------------------

const MAX_SPAN_STYLE_DEPTH: usize = 64;

fn effective_style(
    para_style: Option<&str>,
    span_stack: &[Option<String>],
    text_styles: &HashMap<String, OdfTextStyle>,
) -> Option<OdfTextStyle> {
    let mut acc: Option<OdfTextStyle> = para_style.and_then(|n| text_styles.get(n)).cloned();
    for name in span_stack.iter().flatten() {
        if let Some(child) = text_styles.get(name) {
            acc = Some(match acc {
                Some(prev) => prev.overlay(child),
                None => child.clone(),
            });
        }
    }
    acc
}

fn run_from_style(text: String, ts: Option<&OdfTextStyle>) -> SlideTextRun {
    match ts {
        Some(s) => SlideTextRun {
            text,
            bold: s.bold_opt,
            italic: s.italic_opt,
            underline: s.underline_opt,
            color: s.color.clone(),
            font_size_pt: s.font_size_pt.map(|pt| pt.clamp(6.0, 144.0)),
            font: s.font.clone(),
            east_font: s.east_font.clone(),
            strike: Some(s.strike),
            spacing_cpt: Some(s.spacing_cpt.unwrap_or(0)),
        },
        None => SlideTextRun {
            text,
            ..SlideTextRun::default()
        },
    }
}

/// Scans per-paragraph and per-run rich formatting from an ODP text box or shape subtree.
/// Returns empty when every paragraph and run matches the element's uniform base formatting.
#[expect(
    clippy::too_many_arguments,
    reason = "ODP rich paragraph scanner threads XML events, style maps, and base element look for uniformity comparison"
)]
pub(crate) fn scan_odp_rich_paragraphs(
    sub: &[XmlEvent<'_>],
    paras_align: &HashMap<String, SlideTextAlign>,
    ext_styles: &OdpExtStyles,
    text_styles: &HashMap<String, OdfTextStyle>,
    base_pt: f64,
    base_biu: (bool, bool, bool),
    base_align: SlideTextAlign,
    base_color: Option<&str>,
    base_fx: &ElementFx,
) -> Vec<SlideRichParagraph> {
    let mut paras: Vec<SlideRichParagraph> = Vec::new();
    let mut list_stack: Vec<Option<String>> = Vec::new();
    let mut cur_p: Option<SlideRichParagraph> = None;
    let mut cur_para_style: Option<String> = None;
    let mut span_stack: Vec<Option<String>> = Vec::new();
    let mut span_depth = 0usize;
    let mut cur_span_text = String::new();
    let mut skip_depth = 0usize;

    let flush_text = |p: &mut SlideRichParagraph,
                      buf: &mut String,
                      para_st: Option<&str>,
                      stack: &[Option<String>]| {
        if buf.is_empty() || p.runs.len() >= MAX_SLIDE_RUNS_PER_PARA {
            buf.clear();
            return;
        }
        let s = std::mem::take(buf);
        let ts = effective_style(para_st, stack, text_styles);
        p.runs.push(run_from_style(s, ts.as_ref()));
    };

    for ev in sub {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                if skip_depth > 0 || matches!(ln, "desc" | "event-listeners" | "annotation") {
                    skip_depth += 1;
                    continue;
                }
                match ln {
                    "list" => {
                        list_stack.push(attr_of(attrs, "text:style-name"));
                    }
                    "p" | "h" if cur_p.is_none() && paras.len() < MAX_SLIDE_RICH_PARAS => {
                        let p_style = attr_of(attrs, "text:style-name");
                        let level = if ln == "h" {
                            attr_of(attrs, "text:outline-level")
                                .and_then(|v| v.trim().parse::<u8>().ok())
                                .map_or(0, |n| n.saturating_sub(1).min(MAX_SLIDE_OUTLINE_LEVEL))
                        } else {
                            0
                        };
                        let align = p_style.as_deref().and_then(|n| paras_align.get(n)).copied();
                        let pfx = ext_styles.para(p_style.as_deref());
                        let list_style = list_stack.last().and_then(|s| s.as_deref());
                        let bullet = ext_styles.bullet(list_style);
                        let fmt = SlideParaFmt {
                            justify: pfx.justify,
                            bullet,
                            line_spacing_pct: pfx.line_pct,
                            space_before_pt: pfx.before,
                            space_after_pt: pfx.after,
                        };
                        cur_p = Some(SlideRichParagraph {
                            level,
                            align,
                            para: (!fmt.is_default()).then_some(fmt),
                            runs: Vec::new(),
                        });
                        cur_para_style = p_style;
                        span_stack.clear();
                        span_depth = 0;
                        cur_span_text.clear();
                    }
                    "span" if cur_p.is_some() => {
                        if let Some(p) = cur_p.as_mut() {
                            flush_text(
                                p,
                                &mut cur_span_text,
                                cur_para_style.as_deref(),
                                &span_stack,
                            );
                        }
                        span_depth += 1;
                        if span_depth <= MAX_SPAN_STYLE_DEPTH {
                            span_stack.push(attr_of(attrs, "text:style-name"));
                        }
                    }
                    "s" if cur_p.is_some() => {
                        for _ in 0..space_count(attrs) {
                            if cur_span_text.len() < MAX_SLIDE_TEXT_BYTES {
                                cur_span_text.push(' ');
                            }
                        }
                    }
                    "tab" if cur_p.is_some() => {
                        if cur_span_text.len() < MAX_SLIDE_TEXT_BYTES {
                            cur_span_text.push('\t');
                        }
                    }
                    "line-break" if cur_p.is_some() => {
                        if cur_span_text.len() < MAX_SLIDE_TEXT_BYTES {
                            cur_span_text.push('\n');
                        }
                    }
                    _ => {}
                }
            }
            XmlEvent::Text(t) if skip_depth == 0 && cur_p.is_some() => {
                let _ = push_bounded(&mut cur_span_text, t, MAX_SLIDE_TEXT_BYTES);
            }
            XmlEvent::End(name) => {
                let ln = loc(name);
                if skip_depth > 0 {
                    skip_depth -= 1;
                    continue;
                }
                match ln {
                    "list" => {
                        list_stack.pop();
                    }
                    "span" if cur_p.is_some() && span_depth > 0 => {
                        if let Some(p) = cur_p.as_mut() {
                            flush_text(
                                p,
                                &mut cur_span_text,
                                cur_para_style.as_deref(),
                                &span_stack,
                            );
                        }
                        if span_depth <= MAX_SPAN_STYLE_DEPTH {
                            span_stack.pop();
                        }
                        span_depth -= 1;
                    }
                    "p" | "h" if cur_p.is_some() => {
                        if let Some(mut p) = cur_p.take() {
                            flush_text(
                                &mut p,
                                &mut cur_span_text,
                                cur_para_style.as_deref(),
                                &span_stack,
                            );
                            paras.push(p);
                        }
                        cur_para_style = None;
                        span_stack.clear();
                        span_depth = 0;
                    }
                    _ => {}
                }
            }
            XmlEvent::Text(_) => {}
        }
    }

    let char_of = |r: &SlideTextRun| (r.strike.unwrap_or(false), r.spacing_cpt.unwrap_or(0));
    let base_char = (base_fx.strike, base_fx.spacing_cpt.unwrap_or(0));
    let has_rich_diff = paras.iter().any(|p| {
        p.level > 0
            || p.align.is_some_and(|a| a != base_align)
            || p.para.as_ref() != base_fx.para.as_ref()
            || p.runs.len() > 1
            || p.runs.iter().any(|r| {
                char_of(r) != base_char
                    || r.bold.is_some_and(|b| b != base_biu.0)
                    || r.italic.is_some_and(|i| i != base_biu.1)
                    || r.underline.is_some_and(|u| u != base_biu.2)
                    || r.font_size_pt.is_some_and(|s| (s - base_pt).abs() > 0.05)
                    || r.color.as_deref() != base_color
                    || r.font.as_deref() != base_fx.font.as_deref()
                    || r.east_font.as_deref() != base_fx.east_font.as_deref()
            })
    });
    if has_rich_diff {
        paras
    } else {
        Vec::new()
    }
}

// ---- Fontwork Text Warp (`draw:enhanced-geometry draw:text-path="true"`) --------------------

/// 1-to-1 mapping between ECMA-376 `ST_TextShapeType` (`a:prstTxWarp`) and ODF Fontwork types.
const FONTWORK_TABLE: [(&str, &str); 40] = [
    ("textPlain", "fontwork-plain-text"),
    ("textStop", "fontwork-stop"),
    ("textTriangle", "fontwork-triangle-up"),
    ("textTriangleInverted", "fontwork-triangle-down"),
    ("textChevron", "fontwork-chevron-up"),
    ("textChevronInverted", "fontwork-chevron-down"),
    ("textRingInside", "fontwork-ring-inside"),
    ("textRingOutside", "fontwork-ring-outside"),
    ("textArchUp", "fontwork-arch-up-curve"),
    ("textArchDown", "fontwork-arch-down-curve"),
    ("textCircle", "fontwork-circle-curve"),
    ("textButton", "fontwork-open-circle-curve"),
    ("textArchUpPour", "fontwork-arch-up-pour"),
    ("textArchDownPour", "fontwork-arch-down-pour"),
    ("textCirclePour", "fontwork-circle-pour"),
    ("textButtonPour", "fontwork-open-circle-pour"),
    ("textCurveUp", "fontwork-curve-up"),
    ("textCurveDown", "fontwork-curve-down"),
    ("textCanUp", "fontwork-can-up"),
    ("textCanDown", "fontwork-can-down"),
    ("textWave1", "fontwork-wave"),
    ("textWave2", "fontwork-wave2"),
    ("textDoubleWave1", "fontwork-double-wave-1"),
    ("textWave4", "fontwork-wave4"),
    ("textInflate", "fontwork-inflate"),
    ("textDeflate", "fontwork-deflate"),
    ("textInflateBottom", "fontwork-inflate-bottom"),
    ("textDeflateBottom", "fontwork-deflate-bottom"),
    ("textInflateTop", "fontwork-inflate-top"),
    ("textDeflateTop", "fontwork-deflate-top"),
    ("textDeflateInflate", "fontwork-deflate-inflate"),
    (
        "textDeflateInflateDeflate",
        "fontwork-deflate-inflate-deflate",
    ),
    ("textFadeRight", "fontwork-fade-right"),
    ("textFadeLeft", "fontwork-fade-left"),
    ("textFadeUp", "fontwork-fade-up"),
    ("textFadeDown", "fontwork-fade-down"),
    ("textSlantUp", "fontwork-slant-up"),
    ("textSlantDown", "fontwork-slant-down"),
    ("textCascadeUp", "fontwork-cascade-up"),
    ("textCascadeDown", "fontwork-cascade-down"),
];

pub(crate) fn odf_fontwork_type(preset: &str) -> Option<&'static str> {
    FONTWORK_TABLE
        .iter()
        .find(|(p, _)| *p == preset)
        .map(|(_, odf)| *odf)
}

fn preset_from_odf_fontwork(raw: &str) -> Option<&'static str> {
    FONTWORK_TABLE
        .iter()
        .find(|(p, odf)| *odf == raw || *p == raw)
        .map(|(p, _)| *p)
}

fn format_warp_adj(adj: &[(String, i32)]) -> String {
    if adj.is_empty() {
        return String::new();
    }
    let body: Vec<String> = adj
        .iter()
        .map(|(k, v)| format!("{}={v}", XmlSanitizer::escape(k)))
        .collect();
    format!(" loext:text-warp-adj=\"{}\"", body.join(";"))
}

/// Attributes added onto a `<draw:enhanced-geometry>` of a custom shape that also carries a text warp.
pub(crate) fn shape_warp_attrs(warp: Option<&TextWarp>) -> String {
    let Some(w) = warp else {
        return String::new();
    };
    let Some(odf) = odf_fontwork_type(&w.preset) else {
        return String::new();
    };
    format!(
        " draw:text-path=\"true\" loext:text-warp=\"{odf}\"{}",
        format_warp_adj(&w.adj)
    )
}

/// Child `<draw:enhanced-geometry>` element emitted inside `<draw:frame>` for a warped text box.
pub(crate) fn textbox_warp_xml(warp: Option<&TextWarp>) -> String {
    let Some(w) = warp else {
        return String::new();
    };
    let Some(odf) = odf_fontwork_type(&w.preset) else {
        return String::new();
    };
    format!(
        "<draw:enhanced-geometry svg:viewBox=\"0 0 21600 21600\" draw:text-path=\"true\" draw:type=\"{odf}\"{}/>",
        format_warp_adj(&w.adj)
    )
}

/// Reads a validated [`TextWarp`] from `<draw:enhanced-geometry draw:text-path="true">` (Fail-Closed).
pub(crate) fn read_fontwork_warp(sub: &[XmlEvent<'_>]) -> Option<TextWarp> {
    for ev in sub {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        if loc(name) != "enhanced-geometry" {
            continue;
        }
        if attr_of(attrs, "draw:text-path").as_deref() != Some("true") {
            continue;
        }
        let raw_type = attr(attrs, "loext:text-warp")
            .map(|s| s.into_owned())
            .or_else(|| attr_of(attrs, "draw:type"))?;
        let preset = preset_from_odf_fontwork(&raw_type)?;
        let mut adj = Vec::new();
        if let Some(raw_adj) = attr(attrs, "loext:text-warp-adj") {
            for pair in raw_adj.split(';').take(4) {
                if let Some((k, v)) = pair.split_once('=') {
                    if let Ok(n) = v.trim().parse::<i32>() {
                        adj.push((k.trim().to_string(), n));
                    }
                }
            }
        }
        if let Some(w) = TextWarp::checked(preset, &adj) {
            return Some(w);
        }
        return TextWarp::checked(preset, &[]);
    }
    None
}

/// Populates text-body attributes (`text_dir`, `text_anchor`, `text_cols`), Fontwork text warp,
/// and per-run rich paragraphs onto `fx` for an ODP text box or shape.
pub(crate) fn apply_odp_text_extras(
    fx: &mut ElementFx,
    sub: &[XmlEvent<'_>],
    el: &crate::rich_slide::SlideElement,
    g: &crate::odp_ext_read::GraphicFx,
    paras_align: &HashMap<String, SlideTextAlign>,
    ext_styles: &OdpExtStyles,
    text_styles: &HashMap<String, OdfTextStyle>,
) {
    fx.text_dir = g.text_dir;
    fx.text_anchor = g.text_anchor;
    fx.text_cols = g.text_cols;
    if let Some(warp) = read_fontwork_warp(sub) {
        fx.text_fx = Some(crate::rich_slide_ext::TextEffects {
            warp: Some(warp),
            ..crate::rich_slide_ext::TextEffects::default()
        });
    }
    let (base_pt, base_biu, base_align, base_color) = match el {
        crate::rich_slide::SlideElement::TextBox {
            font_size_pt,
            bold,
            italic,
            underline,
            align,
            color,
            ..
        }
        | crate::rich_slide::SlideElement::Shape {
            font_size_pt,
            bold,
            italic,
            underline,
            align,
            color,
            ..
        } => (
            *font_size_pt,
            (*bold, *italic, *underline),
            *align,
            color.as_deref(),
        ),
        _ => return,
    };
    fx.paragraphs = scan_odp_rich_paragraphs(
        sub,
        paras_align,
        ext_styles,
        text_styles,
        base_pt,
        base_biu,
        base_align,
        base_color,
        fx,
    );
}

/// Extracts paragraph plain text, first paragraph alignment, and first run text style from an ODP text container.
pub(crate) fn parse_text_runs(
    events: &[XmlEvent<'_>],
    paras_align: &HashMap<String, SlideTextAlign>,
    text_styles: &HashMap<String, OdfTextStyle>,
) -> (Vec<String>, Option<SlideTextAlign>, OdfTextStyle) {
    let (mut paras, mut cur, mut align, mut ts, mut ts_set) = (
        Vec::new(),
        String::new(),
        None,
        OdfTextStyle::default(),
        false,
    );
    let mut in_p = false;
    let mut skip_depth = 0usize;
    for ev in events {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let ln = loc(name);
                if skip_depth > 0 || matches!(ln, "desc" | "event-listeners" | "annotation") {
                    skip_depth += 1;
                    continue;
                }
                match ln {
                    "p" | "h" => {
                        in_p = true;
                        cur.clear();
                        if align.is_none() {
                            if let Some(pn) = attr_of(attrs, "text:style-name") {
                                align = paras_align.get(&pn).copied();
                            }
                        }
                        if !ts_set {
                            if let Some(tn) = attr_of(attrs, "text:style-name") {
                                if let Some(s) = text_styles.get(&tn) {
                                    ts = s.clone();
                                    ts_set = true;
                                }
                            }
                        }
                    }
                    "span" if in_p && !ts_set => {
                        if let Some(tn) = attr_of(attrs, "text:style-name") {
                            if let Some(s) = text_styles.get(&tn) {
                                ts = s.clone();
                                ts_set = true;
                            }
                        }
                    }
                    "s" if in_p => {
                        for _ in 0..space_count(attrs) {
                            if cur.len() < MAX_SLIDE_TEXT_BYTES {
                                cur.push(' ');
                            }
                        }
                    }
                    "tab" if in_p && cur.len() < MAX_SLIDE_TEXT_BYTES => cur.push('\t'),
                    "line-break" if in_p && cur.len() < MAX_SLIDE_TEXT_BYTES => cur.push('\n'),
                    _ => {}
                }
            }
            XmlEvent::Text(t) if skip_depth == 0 && in_p => {
                let _ = push_bounded(&mut cur, t, MAX_SLIDE_TEXT_BYTES);
            }
            XmlEvent::End(name) => {
                if skip_depth > 0 {
                    skip_depth -= 1;
                    continue;
                }
                if matches!(loc(name), "p" | "h") && in_p {
                    in_p = false;
                    paras.push(std::mem::take(&mut cur));
                }
            }
            _ => {}
        }
    }
    (paras, align, ts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_bounded_cuts_at_utf8_char_boundary() {
        let mut dst = String::new();
        assert!(!push_bounded(&mut dst, "가나다라", 5));
        assert_eq!(dst, "가");
        assert!(!push_bounded(&mut dst, "마", 5));
        assert_eq!(dst, "가");
        assert!(push_bounded(&mut dst, "ab", 5));
        assert_eq!(dst, "가ab");
        assert!(!push_bounded(&mut dst, "c", 5));
        assert_eq!(dst, "가ab");
        assert!(push_bounded(&mut dst, "", 5));
        let mut emoji = String::new();
        assert!(!push_bounded(&mut emoji, "a🦀", 4));
        assert_eq!(emoji, "a");
    }

    #[test]
    fn read_annotation_bounds_oversized_creator_and_date_nodes() {
        let huge_creator = "작".repeat(500);
        let huge_date = format!("2026-12-07T10:00:00.{}", "0".repeat(500));
        let xml = format!(
            "<office:annotation><dc:creator>{huge_creator}</dc:creator><dc:date>{huge_date}</dc:date><text:p>본문</text:p></office:annotation>"
        );
        let mut reader = crate::xml_stream::XmlReader::new(&xml);
        let start = reader.next_event().expect("start").expect("event");
        let sub = reader.collect_subtree(start).expect("subtree");
        let mut out = Vec::new();
        let mut loss = CommentLoss::default();
        read_annotation(&sub, &mut out, &mut loss);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].author.chars().count(), 64);
        assert_eq!(out[0].text, "본문");
        assert_eq!(out[0].date, "");
    }

    #[test]
    fn read_annotation_rejects_corrupted_date_tail_past_byte_limit() {
        let corrupt_date = format!("2026-12-07T10:00:00.{}INVALID", "0".repeat(50));
        let xml = format!(
            "<office:annotation><dc:creator>작성자</dc:creator><dc:date>{corrupt_date}</dc:date><text:p>본문</text:p></office:annotation>"
        );
        let mut reader = crate::xml_stream::XmlReader::new(&xml);
        let start = reader.next_event().expect("start").expect("event");
        let sub = reader.collect_subtree(start).expect("subtree");
        let mut out = Vec::new();
        let mut loss = CommentLoss::default();
        read_annotation(&sub, &mut out, &mut loss);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].author, "작성자");
        assert_eq!(out[0].text, "본문");
        assert_eq!(out[0].date, "");
    }
}
