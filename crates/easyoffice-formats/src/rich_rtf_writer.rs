//! RTF writer for [`RichDocument`]: one `\pard\plain ... \par` line per paragraph, so each line
//! starts from default paragraph and character state and a heading's size cannot reach the next
//! paragraph. Paragraph properties written: alignment, outline level and heading size, list
//! (`\lsN\ilvl0` against a `\listtable`), left and first-line indent, and line spacing
//! (`\slN\slmult1`). Run formatting: bold, italic, underline, strike, size, font, color,
//! highlight, and super/subscript. The reader in `rich_read_rtf.rs` parses all of these back.

use std::collections::HashMap;

use crate::rich_defaults::RichDefaults;
use crate::rich_document::{
    RichAlignment, RichBindingKind, RichBlock, RichDocument, RichLineSpacing, RichListKind,
    RichPageMargins, RichPaper, RichParagraph, RichRun, RichScript,
};
use crate::rich_notes::{collect_note_ordinals, is_deleted_run, RichNoteKind};
use crate::rich_rtf_table::rtf_table_lines;
use crate::rich_run_writers::{has_extra_run_format, RtfRunTables};
use crate::rich_writers::heading_half_points;
use crate::RtfCodec;

/// Formatting control words the RTF writer emits (each followed by one delimiter space).
const RTF_FORMAT_WORDS: [&str; 28] = [
    "pard",
    "ql",
    "qc",
    "qr",
    "qj",
    "b",
    "i",
    "ul",
    "ulnone",
    "strike",
    "fs",
    "li",
    "fi",
    "sl",
    "slmult",
    "ls",
    "ilvl",
    "super",
    "sub",
    "nosupersub",
    "pnlvlblt",
    "pnlvlbody",
    "outlinelevel",
    "plain",
    "s",
    "f",
    "cf",
    "highlight",
];

/// Left indent of a list paragraph in twips (the list levels below use the same value).
const LIST_LEFT_INDENT_TWIPS: u32 = 720;
/// Hanging indent of the list levels in twips.
const LIST_HANGING_TWIPS: u32 = 360;
/// `\slN` of single spacing with `\slmult1` (240ths of a line).
const SINGLE_LINE_240THS: u32 = 240;

/// `\lsN` of each list kind: the reader's `\ls2` is the numbered list, any other number a bullet.
const BULLET_LIST_OVERRIDE: u32 = 1;
const ORDERED_LIST_OVERRIDE: u32 = 2;
const TASK_UNCHECKED_OVERRIDE: u32 = 3;
const TASK_CHECKED_OVERRIDE: u32 = 4;

/// Removes the formatting control words written by [`encode_rtf_rich`] (alignment, bold, italic,
/// underline, strike, size, indent, spacing, script, list, outline level) so the line decoder sees
/// escaped text only. Escapes (`\\`, `\{`, `\}`), `\uN?`, and `\line` are kept for the text
/// unescaper.
pub(crate) fn strip_rtf_format_words(input: &str) -> String {
    let rest = input.strip_prefix(' ').unwrap_or(input);
    let bytes = rest.as_bytes();
    let mut out = String::with_capacity(rest.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            let ch = rest[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let word_start = i + 1;
        let mut j = word_start;
        while j < bytes.len() && bytes[j].is_ascii_lowercase() {
            j += 1;
        }
        let word = &rest[word_start..j];
        if word.is_empty() {
            // Control symbol (`\\`, `\{`, `\}`): keep both bytes.
            let end = (i + 2).min(bytes.len());
            out.push_str(&rest[i..end]);
            i = end;
            continue;
        }
        if !RTF_FORMAT_WORDS.contains(&word) {
            out.push_str(&rest[i..j]);
            i = j;
            continue;
        }
        let mut k = j;
        if k < bytes.len() && bytes[k] == b'-' {
            k += 1;
        }
        while k < bytes.len() && bytes[k].is_ascii_digit() {
            k += 1;
        }
        if k < bytes.len() && bytes[k] == b' ' {
            k += 1;
        }
        i = k;
    }
    out
}

fn rtf_alignment_word(a: RichAlignment) -> &'static str {
    match a {
        RichAlignment::Left => "\\ql",
        RichAlignment::Center => "\\qc",
        RichAlignment::Right => "\\qr",
        RichAlignment::Justify => "\\qj",
    }
}

fn is_heading(p: &RichParagraph) -> bool {
    (1..=6).contains(&p.heading_level)
}

/// A list paragraph (a heading is never a list item).
fn list_kind_of(p: &RichParagraph) -> Option<RichListKind> {
    p.list.filter(|_| !is_heading(p))
}

fn list_override_id(kind: RichListKind, checked: bool) -> u32 {
    match kind {
        RichListKind::Bullet => BULLET_LIST_OVERRIDE,
        RichListKind::Ordered => ORDERED_LIST_OVERRIDE,
        RichListKind::Task if checked => TASK_CHECKED_OVERRIDE,
        RichListKind::Task => TASK_UNCHECKED_OVERRIDE,
    }
}

/// `{\*\listtable ...}` and `{\*\listoverridetable ...}` for the bullet, numbered and task lists.
fn list_table_lines() -> [String; 2] {
    let level = |nfc: u32, text: &str, numbers: &str| {
        format!(
            "{{\\listlevel\\levelnfc{nfc}\\levelstartat1\\leveljc0{{\\leveltext{text};}}{{\\levelnumbers{numbers};}}\\fi-{LIST_HANGING_TWIPS}\\li{LIST_LEFT_INDENT_TWIPS}}}"
        )
    };
    let bullet = level(23, "\\'01\\uc0\\u8226 ", "");
    let ordered = level(0, "\\'02\\'00.", "\\'01");
    let task_unchecked = level(23, "\\'01\\uc0\\u9744 ", "");
    let task_checked = level(23, "\\'01\\uc0\\u9745 ", "");
    [
        format!(
            concat!(
                "{{\\*\\listtable",
                "{{\\list\\listtemplateid{b}{bullet}\\listid{b}}}",
                "{{\\list\\listtemplateid{o}{ordered}\\listid{o}}}",
                "{{\\list\\listtemplateid{tu}{task_unchecked}\\listid{tu}}}",
                "{{\\list\\listtemplateid{tc}{task_checked}\\listid{tc}}}",
                "}}"
            ),
            b = BULLET_LIST_OVERRIDE,
            o = ORDERED_LIST_OVERRIDE,
            tu = TASK_UNCHECKED_OVERRIDE,
            tc = TASK_CHECKED_OVERRIDE,
            bullet = bullet,
            ordered = ordered,
            task_unchecked = task_unchecked,
            task_checked = task_checked,
        ),
        format!(
            concat!(
                "{{\\*\\listoverridetable",
                "{{\\listoverride\\listid{b}\\listoverridecount0\\ls{b}}}",
                "{{\\listoverride\\listid{o}\\listoverridecount0\\ls{o}}}",
                "{{\\listoverride\\listid{tu}\\listoverridecount0\\ls{tu}}}",
                "{{\\listoverride\\listid{tc}\\listoverridecount0\\ls{tc}}}",
                "}}"
            ),
            b = BULLET_LIST_OVERRIDE,
            o = ORDERED_LIST_OVERRIDE,
            tu = TASK_UNCHECKED_OVERRIDE,
            tc = TASK_CHECKED_OVERRIDE,
        ),
    ]
}

/// `\slN` for a percentage of single line spacing (inverse of the reader's rounding).
pub(crate) fn line_spacing_240ths(percent: u16) -> u32 {
    (u32::from(percent) * SINGLE_LINE_240THS + 50) / 100
}

/// `\sl` and `\slmult` of a line spacing. The between-lines rule has no RTF form and is written as
/// its equal multiple.
fn rtf_line_words(spacing: RichLineSpacing) -> String {
    match spacing {
        RichLineSpacing::AtLeast(twips) => format!("\\sl{twips}\\slmult0"),
        RichLineSpacing::Exact(twips) => format!("\\sl-{twips}\\slmult0"),
        other => format!(
            "\\sl{}\\slmult1",
            line_spacing_240ths(other.multiple_percent())
        ),
    }
}

/// One RTF paragraph line (`\pard\plain ... \par`).
fn rtf_paragraph_line(
    p: &RichParagraph,
    tables: &RtfRunTables,
    ordinals: &HashMap<(RichNoteKind, u32), usize>,
) -> String {
    let mut line = String::from("\\pard\\plain");
    if let Some(a) = p.alignment {
        line.push_str(rtf_alignment_word(a));
    }
    // Character words every run restores after its own `\plain`.
    let mut base = String::new();
    let list = list_kind_of(p);
    if is_heading(p) {
        let size = heading_half_points(p.heading_level);
        line.push_str(&format!("\\outlinelevel{}\\fs{size}", p.heading_level - 1));
        base = format!("\\fs{size} ");
    } else if let Some(kind) = list {
        line.push_str(&format!(
            "\\ls{}\\ilvl0",
            list_override_id(kind, p.task_checked)
        ));
    }
    let left = p
        .left_indent_twips
        .filter(|v| *v > 0)
        .or_else(|| list.map(|_| LIST_LEFT_INDENT_TWIPS));
    if let Some(left) = left {
        line.push_str(&format!("\\li{left}"));
    }
    if let Some(right) = p.right_indent_twips.filter(|v| *v > 0) {
        line.push_str(&format!("\\ri{right}"));
    }
    if let Some(first) = p.first_line_indent_twips.filter(|v| *v != 0) {
        line.push_str(&format!("\\fi{first}"));
    }
    if let Some(spacing) = p.line_spacing {
        line.push_str(&rtf_line_words(spacing));
    }
    line.push(' ');
    for run in &p.runs {
        if is_deleted_run(run) {
            continue;
        }
        if let Some(key) = run.note_ref {
            let ord = ordinals.get(&key).copied().unwrap_or(1);
            let note_run = RichRun {
                text: format!("[{ord}]"),
                bold: run.bold,
                italic: run.italic,
                underline: run.underline,
                strike: run.strike,
                size_half_pt: run.size_half_pt,
                font: run.font.clone(),
                font_east_asia: run.font_east_asia.clone(),
                color: run.color.clone(),
                highlight: run.highlight.clone(),
                script: RichScript::Superscript,
                letter_spacing_twips: run.letter_spacing_twips,
                advanced: run.advanced,
                ..RichRun::default()
            };
            push_rtf_run(&mut line, &note_run, tables, &base);
            continue;
        }
        push_rtf_run(&mut line, run, tables, &base);
    }
    line.push_str("\\par");
    line
}

/// One run. A run with size, font, color, highlight, or script ends with `\plain` (which also
/// drops the paragraph's own character words), so `base` is written again after it.
fn push_rtf_run(line: &mut String, run: &RichRun, tables: &RtfRunTables, base: &str) {
    let toggles = [
        (run.bold, "\\b ", "\\b0 "),
        (run.italic, "\\i ", "\\i0 "),
        (run.underline, "\\ul ", "\\ulnone "),
        (run.strike, "\\strike ", "\\strike0 "),
    ];
    for (on, open, _) in toggles {
        if on {
            line.push_str(open);
        }
    }
    match run.script {
        RichScript::Normal => {}
        RichScript::Superscript => line.push_str("\\super "),
        RichScript::Subscript => line.push_str("\\sub "),
    }
    line.push_str(&tables.run_words(run));
    line.push_str(&RtfCodec::escape_rtf_text(&run.text));
    if has_extra_run_format(run) {
        line.push_str("\\plain ");
        line.push_str(base);
        return;
    }
    for (on, _, close) in toggles {
        if on {
            line.push_str(close);
        }
    }
}

/// The paragraph control words of the default paragraph: alignment, spacing and line height.
fn rtf_default_paragraph(defaults: &RichDefaults) -> String {
    let align = match defaults.alignment {
        Some(RichAlignment::Justify) => "\\qj",
        Some(RichAlignment::Center) => "\\qc",
        Some(RichAlignment::Right) => "\\qr",
        Some(RichAlignment::Left) | None => "\\ql",
    };
    let before = match defaults.space_before_twips {
        0 => String::new(),
        twips => format!("\\sb{twips}"),
    };
    format!(
        "{align}{before}\\sa{}\\sl{}\\slmult1",
        defaults.space_after_twips, defaults.line_240ths
    )
}

pub(crate) fn encode_rtf_rich(doc: &RichDocument) -> String {
    let (notes, ordinals) = collect_note_ordinals(doc);
    let mut lines: Vec<String> = Vec::with_capacity(doc.blocks.len() + notes.len() + 10);
    lines.push("{\\rtf1\\ansi\\ansicpg949\\deff0".to_string());
    lines.push(format!(
        "{{\\info{{\\title {}}}}}",
        RtfCodec::escape_rtf_text(&doc.display_title())
    ));
    let tables = RtfRunTables::collect(
        doc.blocks
            .iter()
            .flat_map(|b| match b {
                RichBlock::Paragraph(p) => p.runs.as_slice(),
                RichBlock::Table(_) | RichBlock::Image(_) | RichBlock::Chart(_) => &[],
            })
            .filter(|r| !is_deleted_run(r)),
    );
    let defaults = RichDefaults::of(doc);
    lines.extend(tables.header_lines(&defaults));
    let (para, half_pt) = (rtf_default_paragraph(&defaults), defaults.size_half_points);
    lines.push(format!(
        "{{\\*\\defchp \\fs{half_pt}}}{{\\*\\defpap {para}}}"
    ));
    lines.push(format!(
        "{{\\stylesheet{{\\s0{para}\\f0\\fs{half_pt} Normal;}}}}"
    ));
    let has_list = doc
        .blocks
        .iter()
        .any(|b| matches!(b, RichBlock::Paragraph(p) if list_kind_of(p).is_some()));
    if has_list {
        lines.extend(list_table_lines());
    }
    let paper = doc.page_frame.paper.unwrap_or(RichPaper::A4);
    let m = doc
        .page_frame
        .margins
        .unwrap_or(RichPageMargins::DOC_DEFAULT);
    let orient = if paper.width > paper.height {
        "\\lndscpsxn"
    } else {
        ""
    };
    let facing = if matches!(
        doc.page_frame.binding.kind,
        RichBindingKind::Duplex | RichBindingKind::BookFold
    ) {
        "\\facingp"
    } else {
        ""
    };
    let gutter = if doc.page_frame.binding.gutter > 0 {
        format!("\\gutter{}", doc.page_frame.binding.gutter)
    } else {
        String::new()
    };
    lines.push(format!(
        "\\paperw{}\\paperh{}{orient}\\margl{}\\margr{}\\margt{}\\margb{}\\headery{}\\footery{}{gutter}{facing}\\deftab{}",
        paper.width,
        paper.height,
        m.left,
        m.right,
        m.top,
        m.bottom,
        m.header,
        m.footer,
        defaults.tab_stop_twips
    ));
    let mut table_idx = 0usize;
    for block in &doc.blocks {
        match block {
            RichBlock::Paragraph(p) => {
                if !p.runs.is_empty() && p.runs.iter().all(is_deleted_run) {
                    continue;
                }
                lines.push(rtf_paragraph_line(p, &tables, &ordinals));
            }
            RichBlock::Image(img) => {
                let stand_in = RichParagraph {
                    runs: vec![RichRun::plain(img.fallback_text())],
                    ..RichParagraph::default()
                };
                lines.push(rtf_paragraph_line(&stand_in, &tables, &ordinals));
            }
            RichBlock::Table(table) => {
                lines.extend(rtf_table_lines(table, table_idx));
                table_idx += 1;
            }
            RichBlock::Chart(chart) => {
                let stand_in = RichParagraph {
                    runs: vec![RichRun::plain(chart.fallback_title())],
                    ..RichParagraph::default()
                };
                lines.push(rtf_paragraph_line(&stand_in, &tables, &ordinals));
                lines.extend(rtf_table_lines(&chart.fallback_table(), table_idx));
                table_idx += 1;
            }
        }
    }
    for (note, ord) in notes {
        let note_para = RichParagraph {
            runs: vec![RichRun::plain(format!(
                "[{ord}] {}",
                note.text.replace('\n', " ")
            ))],
            ..RichParagraph::default()
        };
        lines.push(rtf_paragraph_line(&note_para, &tables, &ordinals));
    }
    lines.push("}".to_string());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtf_format_word_stripping_keeps_escapes_and_unicode() {
        assert_eq!(
            strip_rtf_format_words("\\qc\\outlinelevel0\\fs32 \\b A\\\\b\\b0 \\u-21504?\\line x"),
            "A\\\\b\\u-21504?\\line x"
        );
        assert_eq!(strip_rtf_format_words(" plain"), "plain");
    }

    #[test]
    fn paragraph_property_words_are_stripped_with_their_numbers() {
        assert_eq!(
            strip_rtf_format_words(
                "\\plain\\ls2\\ilvl0\\li720\\fi-360\\sl360\\slmult1 \\super 2\\plain x"
            ),
            "2x"
        );
    }

    #[test]
    fn line_spacing_percent_survives_the_reader_rounding() {
        for percent in 1..=1000u16 {
            let sl = i64::from(line_spacing_240ths(percent));
            assert_eq!((sl * 100 + 120) / 240, i64::from(percent), "{percent}%");
        }
    }
}
