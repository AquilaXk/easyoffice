//! ECMA-376 Part 1 §18.8.31 number format code compiler and renderer (`TEXT` and cell display).
//!
//! Parses format codes cleanly in a single UTF-8 pass without intermediate character arrays:
//! literals (quoted, backslash-escaped, and bare text), numeric placeholders (`0`, `#`, `?`,
//! `,`, `.`, `%`, `E+`/`E-`, fractions), up to four `;`-separated conditional sections with
//! `[>100]` comparisons, indexed/named colors, locales (`[$sym-LCID]`, Korean `412`),
//! `[DBNum1-4]` East Asian numerals, `_x` spacing, `*x` fill, `@` text substitution, `General`,
//! and calendar/elapsed date-time tokens (`yyyy`, `m`..`mmmmm`, `d`..`dddd`, `aaa`/`aaaa`,
//! `h`/`hh`, `ss`, fractional seconds, `AM/PM`, `[h]`/`[m]`/`[s]`).
//!
//! Compiled codes are cached per thread ([`CompiledFormat`]) so formatting hot paths walk only
//! pre-classified section plans.

mod date;
mod dbnum;
mod num;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::coercion::format_general_number;
use crate::types::FormulaError;

use num::NumKind;

const MAX_FORMAT_BYTES: usize = 8192;
const MAX_FORMAT_SECTIONS: usize = 16;
const MAX_SECTION_TOKENS: usize = 2048;
const MAX_FRACTION_DIGITS: usize = 10;
const MAX_DATE_SERIAL: f64 = 2_958_466.0;
const MAX_CACHED_FORMATS: usize = 256;
const KOREAN_LCID: u32 = 0x412;
const LCID_MASK: u32 = 0xFFFF;
const MAX_COLOR_INDEX: u32 = 56;
const MAX_DBNUM: u32 = 4;

/// The spreadsheet 56-color palette addressed by `[Color1]`..`[Color56]` (0xRRGGBB).
const PALETTE: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000,
    0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366,
    0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00,
    0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900,
    0xFF6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366,
    0x333399, 0x333333,
];
const NAMED_COLORS: [(&str, u32); 8] = [
    ("black", 0x000000),
    ("blue", 0x0000FF),
    ("cyan", 0x00FFFF),
    ("green", 0x00FF00),
    ("magenta", 0xFF00FF),
    ("red", 0xFF0000),
    ("white", 0xFFFFFF),
    ("yellow", 0xFFFF00),
];

/// Section color (`[Red]`, `[Color5]`) as `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatColor(pub u32);

impl FormatColor {
    /// `#rrggbb` CSS notation.
    pub fn hex(self) -> String {
        format!("#{:06x}", self.0)
    }
}

/// Result of rendering a value: display text, section color and the `*x` fill request.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FormattedText {
    pub text: String,
    pub color: Option<FormatColor>,
    /// Byte offset in `text` and the character a `*x` code asks to repeat over the free width.
    pub fill: Option<(usize, char)>,
}

impl FormattedText {
    fn push(&mut self, c: char) {
        self.text.push(c);
    }

    fn push_str(&mut self, s: &str) {
        self.text.push_str(s);
    }

    fn set_fill(&mut self, c: char) {
        if self.fill.is_none() {
            self.fill = Some((self.text.len(), c));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CondOp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

/// `[>100]`-style section condition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cond {
    op: CondOp,
    rhs: f64,
}

impl Cond {
    fn matches(self, v: f64) -> bool {
        match self.op {
            CondOp::Lt => v < self.rhs,
            CondOp::Le => v <= self.rhs,
            CondOp::Gt => v > self.rhs,
            CondOp::Ge => v >= self.rhs,
            CondOp::Eq => v == self.rhs,
            CondOp::Ne => v != self.rhs,
        }
    }

    fn parse(content: &str) -> Option<Self> {
        let (op, rest) = ["<=", ">=", "<>", "<", ">", "="]
            .iter()
            .find_map(|p| content.strip_prefix(p).map(|r| (*p, r)))?;
        let op = match op {
            "<=" => CondOp::Le,
            ">=" => CondOp::Ge,
            "<>" => CondOp::Ne,
            "<" => CondOp::Lt,
            ">" => CondOp::Gt,
            _ => CondOp::Eq,
        };
        let rhs: f64 = rest.trim().parse().ok().filter(|v: &f64| v.is_finite())?;
        Some(Self { op, rhs })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok {
    Lit(String),
    Digit(char),
    Dot,
    Comma,
    Percent,
    At,
    General,
    Exp(bool),
    Slash,
    Year(usize),
    Month(usize),
    Day(usize),
    /// `aaa` / `aaaa`: Korean weekday name (short / long).
    KoDay(usize),
    Hour(usize),
    Second(usize),
    AmPm(bool, bool),
    Elapsed(char, usize),
    Fill(char),
    Color(FormatColor),
    Cond(Cond),
    DbNum(u8),
    Locale(u32),
}

#[inline]
fn ascii_run_len(bytes: &[u8], target_lower: u8) -> usize {
    bytes
        .iter()
        .take_while(|&&b| b.to_ascii_lowercase() == target_lower)
        .count()
}

#[inline]
fn starts_with_ascii_ci(bytes: &[u8], pat: &[u8]) -> bool {
    bytes.len() >= pat.len() && bytes[..pat.len()].eq_ignore_ascii_case(pat)
}

#[inline]
fn next_utf8_char(s: &str, pos: usize) -> Option<(char, usize)> {
    let ch = s.get(pos..)?.chars().next()?;
    Some((ch, ch.len_utf8()))
}

fn parse_locale(text: &str) -> Option<u32> {
    if text.eq_ignore_ascii_case("ko-kr") || text.eq_ignore_ascii_case("ko") {
        return Some(KOREAN_LCID);
    }
    u32::from_str_radix(text, 16).ok()
}

fn parse_color(bracket: &str) -> Option<FormatColor> {
    if let Some((_, rgb)) = NAMED_COLORS
        .iter()
        .find(|(name, _)| bracket.eq_ignore_ascii_case(name))
    {
        return Some(FormatColor(*rgb));
    }
    let suffix = bracket
        .get(..5)
        .filter(|prefix| prefix.eq_ignore_ascii_case("color"))
        .and_then(|_| bracket.get(5..))?;
    let index: u32 = suffix.parse().ok()?;
    (1..=MAX_COLOR_INDEX)
        .contains(&index)
        .then(|| FormatColor(PALETTE[index as usize - 1]))
}

/// Decodes a `[...]` attribute group per ECMA-376 §18.8.31; unrecognized tags are ignored.
fn push_bracket(content: &str, toks: &mut Vec<Tok>) {
    if let Some(code) = content
        .as_bytes()
        .first()
        .copied()
        .map(|b| b.to_ascii_lowercase())
        .filter(|b| matches!(b, b'h' | b'm' | b's'))
    {
        if ascii_run_len(content.as_bytes(), code) == content.len() {
            toks.push(Tok::Elapsed(code as char, content.len()));
            return;
        }
    }
    if let Some(rest) = content.strip_prefix('$') {
        let (symbol, locale) = rest.split_once('-').unwrap_or((rest, ""));
        if !symbol.is_empty() {
            toks.push(Tok::Lit(symbol.to_string()));
        }
        if let Some(lcid) = parse_locale(locale) {
            toks.push(Tok::Locale(lcid));
        }
    } else if let Some(color) = parse_color(content) {
        toks.push(Tok::Color(color));
    } else if let Some(cond) = Cond::parse(content) {
        toks.push(Tok::Cond(cond));
    } else if content.len() == 6
        && content[..5].eq_ignore_ascii_case("dbnum")
        && (b'1'..=b'0' + MAX_DBNUM as u8).contains(&content.as_bytes()[5])
    {
        toks.push(Tok::DbNum(content.as_bytes()[5] - b'0'));
    }
}

/// Scans `fmt` directly as UTF-8 bytes into bounded section token vectors per ECMA-376 §18.8.31.
/// Formats exceeding safety limits (`MAX_FORMAT_BYTES`, `MAX_FORMAT_SECTIONS`, `MAX_SECTION_TOKENS`)
/// return empty sections so untrusted inputs cannot cause unbounded work.
fn parse_sections(fmt: &str) -> Vec<Vec<Tok>> {
    if fmt.len() > MAX_FORMAT_BYTES {
        return Vec::new();
    }
    let bytes = fmt.as_bytes();
    let mut sections: Vec<Vec<Tok>> = vec![Vec::new()];
    let mut pos = 0usize;

    while pos < bytes.len() {
        let cur = match sections.last_mut() {
            Some(s) => s,
            None => break,
        };
        if cur.len() >= MAX_SECTION_TOKENS {
            return Vec::new();
        }

        let b = bytes[pos];
        if b >= 0x80 {
            if let Some((ch, len)) = next_utf8_char(fmt, pos) {
                cur.push(Tok::Lit(ch.to_string()));
                pos += len;
            } else {
                break;
            }
            continue;
        }

        let rest = &bytes[pos..];
        match b {
            b'"' => {
                let start = pos + 1;
                if let Some(close) = bytes[start..].iter().position(|&c| c == b'"') {
                    cur.push(Tok::Lit(fmt[start..start + close].to_string()));
                    pos = start + close + 1;
                } else {
                    cur.push(Tok::Lit(fmt[start..].to_string()));
                    pos = bytes.len();
                }
            }
            b'\\' => {
                if let Some((ch, len)) = next_utf8_char(fmt, pos + 1) {
                    cur.push(Tok::Lit(ch.to_string()));
                    pos += 1 + len;
                } else {
                    pos = bytes.len();
                }
            }
            b'_' => {
                cur.push(Tok::Lit(" ".to_string()));
                pos += 1 + next_utf8_char(fmt, pos + 1).map_or(0, |(_, len)| len);
            }
            b'*' => {
                if let Some((ch, len)) = next_utf8_char(fmt, pos + 1) {
                    cur.push(Tok::Fill(ch));
                    pos += 1 + len;
                } else {
                    pos = bytes.len();
                }
            }
            b'[' => {
                if let Some(close) = bytes[pos + 1..].iter().position(|&c| c == b']') {
                    push_bracket(&fmt[pos + 1..pos + 1 + close], cur);
                    pos += close + 2;
                } else {
                    cur.push(Tok::Lit("[".to_string()));
                    pos += 1;
                }
            }
            b';' => {
                if sections.len() >= MAX_FORMAT_SECTIONS {
                    return Vec::new();
                }
                sections.push(Vec::new());
                pos += 1;
            }
            b'0' | b'#' | b'?' => {
                cur.push(Tok::Digit(b as char));
                pos += 1;
            }
            b'.' => {
                cur.push(Tok::Dot);
                pos += 1;
            }
            b',' => {
                cur.push(Tok::Comma);
                pos += 1;
            }
            b'%' => {
                cur.push(Tok::Percent);
                pos += 1;
            }
            b'@' => {
                cur.push(Tok::At);
                pos += 1;
            }
            b'/' => {
                cur.push(Tok::Slash);
                pos += 1;
            }
            b'E' | b'e' if matches!(bytes.get(pos + 1), Some(b'+' | b'-')) => {
                cur.push(Tok::Exp(bytes[pos + 1] == b'+'));
                pos += 2;
            }
            _ if starts_with_ascii_ci(rest, b"am/pm") => {
                cur.push(Tok::AmPm(true, b.is_ascii_lowercase()));
                pos += 5;
            }
            _ if starts_with_ascii_ci(rest, b"a/p") => {
                cur.push(Tok::AmPm(false, b.is_ascii_lowercase()));
                pos += 3;
            }
            _ if starts_with_ascii_ci(rest, b"general") => {
                cur.push(Tok::General);
                pos += 7;
            }
            b'a' | b'A' if starts_with_ascii_ci(rest, b"aa") => {
                let n = ascii_run_len(rest, b'a');
                if n >= 3 {
                    cur.push(Tok::KoDay(n));
                } else {
                    cur.push(Tok::Lit(fmt[pos..pos + n].to_string()));
                }
                pos += n;
            }
            b'y' | b'Y' | b'm' | b'M' | b'd' | b'D' | b'h' | b'H' | b's' | b'S' => {
                let lower = b.to_ascii_lowercase();
                let n = ascii_run_len(rest, lower);
                cur.push(match lower {
                    b'y' => Tok::Year(n),
                    b'm' => Tok::Month(n),
                    b'd' => Tok::Day(n),
                    b'h' => Tok::Hour(n),
                    _ => Tok::Second(n),
                });
                pos += n;
            }
            _ => {
                cur.push(Tok::Lit(fmt[pos..pos + 1].to_string()));
                pos += 1;
            }
        }
    }
    sections
}

fn is_date_tok(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Year(_)
            | Tok::Month(_)
            | Tok::Day(_)
            | Tok::KoDay(_)
            | Tok::Hour(_)
            | Tok::Second(_)
            | Tok::AmPm(..)
            | Tok::Elapsed(..)
    )
}

enum SectionKind {
    Date,
    Number(NumKind),
}

/// One `;`-separated section with its attributes and pre-computed layout.
struct Section {
    toks: Vec<Tok>,
    color: Option<FormatColor>,
    cond: Option<Cond>,
    dbnum: Option<u8>,
    korean: bool,
    has_text: bool,
    kind: SectionKind,
}

impl Section {
    fn new(raw: Vec<Tok>) -> Self {
        let mut section = Self {
            toks: Vec::with_capacity(raw.len()),
            color: None,
            cond: None,
            dbnum: None,
            korean: false,
            has_text: false,
            kind: SectionKind::Date,
        };
        for tok in raw {
            match tok {
                Tok::Color(c) => section.color = section.color.or(Some(c)),
                Tok::Cond(c) => section.cond = section.cond.or(Some(c)),
                Tok::DbNum(k) => section.dbnum = Some(k),
                Tok::Locale(l) => section.korean |= l & LCID_MASK == KOREAN_LCID,
                other => section.toks.push(other),
            }
        }
        section.has_text = section.toks.contains(&Tok::At);
        section.kind = if section.toks.iter().any(is_date_tok) {
            SectionKind::Date
        } else {
            SectionKind::Number(num::classify(&section.toks))
        };
        section
    }
}

/// A parsed format code, reusable for any number of values.
pub struct CompiledFormat {
    sections: Vec<Section>,
    /// Index of the text section (`@`), when the code has one.
    text_idx: Option<usize>,
    /// Number of sections that apply to numbers (the text section excluded).
    numeric_count: usize,
}

impl CompiledFormat {
    pub fn compile(fmt: &str) -> Self {
        let sections: Vec<Section> = parse_sections(fmt).into_iter().map(Section::new).collect();
        let text_idx = if sections.len() >= 4 {
            Some(3)
        } else {
            sections.iter().position(|s| s.has_text)
        };
        let numeric_count = match text_idx {
            Some(i) if i + 1 == sections.len() && i > 0 => i,
            _ => sections.len(),
        };
        Self {
            sections,
            text_idx,
            numeric_count,
        }
    }

    /// Selects `(section_index, suppress_negative_sign)` for `num` per ECMA-376 Part 1 §18.8.31.
    /// Explicit section conditions (`[>...]`, `[<...]`, etc.) are evaluated left-to-right; when
    /// none match, unmatched values route to the catch-all section, and section 1 suppresses the
    /// unary `-` sign. Without explicit conditions, 1-section applies everywhere, 2-section splits
    /// at `< 0`, and 3+-section partitions into (`> 0`, `< 0`, `== 0`).
    fn select_section_for_number(&self, num: f64) -> (usize, bool) {
        let count = self.numeric_count;
        let guard_at = |i: usize| {
            self.sections
                .get(i)
                .filter(|_| i < count)
                .and_then(|s| s.cond)
        };
        let (g0, g1) = (guard_at(0), guard_at(1));
        if g0.is_none() && g1.is_none() {
            return match count {
                0 | 1 => (0, false),
                2 => (usize::from(num < 0.0), num < 0.0),
                _ if num < 0.0 => (1, true),
                _ if num == 0.0 => (2, false),
                _ => (0, false),
            };
        }
        let idx = if g0.is_some_and(|g| g.matches(num)) || count < 2 {
            0
        } else if g1.is_some_and(|g| g.matches(num)) {
            1
        } else {
            match (g0.is_some(), g1.is_some()) {
                (true, true) => usize::from(count > 2) + 1,
                (true, false) => {
                    if count > 2 && num >= 0.0 {
                        2
                    } else {
                        1
                    }
                }
                (false, _) => {
                    if count > 2 && num <= 0.0 {
                        2
                    } else {
                        0
                    }
                }
            }
        };
        (idx, idx == 1)
    }

    /// Renders a number; date/time codes reject serials outside `0..=2958465.99999` with `#VALUE!`.
    pub fn render_number(&self, num: f64) -> Result<FormattedText, FormulaError> {
        if !num.is_finite() {
            return Err(FormulaError::Num);
        }
        let (idx, abs) = self.select_section_for_number(num);
        let section = self.sections.get(idx).ok_or(FormulaError::Value)?;
        let mut out = FormattedText {
            color: section.color,
            ..FormattedText::default()
        };
        let value = if abs { num.abs() } else { num };
        match &section.kind {
            SectionKind::Date => {
                if !(0.0..MAX_DATE_SERIAL).contains(&value) {
                    return Err(FormulaError::Value);
                }
                date::render(section, value, &mut out);
            }
            SectionKind::Number(kind) => {
                if value < 0.0 {
                    out.push('-');
                }
                num::render(section, kind, value.abs(), &mut out)?;
            }
        }
        Ok(out)
    }

    /// Whether the code is the text format alone (`@`): every value shows as typed.
    pub fn is_text_only(&self) -> bool {
        self.sections.len() == 1 && self.text_idx == Some(0)
    }

    /// Whether the code has a section for text values.
    pub fn has_text_section(&self) -> bool {
        self.text_idx.is_some()
    }

    /// Applies the text section (`@`) to a text value; without one the text is unchanged.
    pub fn render_text(&self, text: &str) -> FormattedText {
        let Some(section) = self.text_idx.and_then(|i| self.sections.get(i)) else {
            return FormattedText {
                text: text.to_string(),
                ..FormattedText::default()
            };
        };
        let mut out = FormattedText {
            color: section.color,
            ..FormattedText::default()
        };
        for t in &section.toks {
            match t {
                Tok::At | Tok::General => out.push_str(text),
                Tok::Lit(s) => out.push_str(s),
                Tok::Fill(c) => out.set_fill(*c),
                _ => {}
            }
        }
        out
    }
}

thread_local! {
    static FORMAT_CACHE: RefCell<HashMap<String, Rc<CompiledFormat>>> = RefCell::new(HashMap::new());
}

/// Parsed form of `fmt`, compiled once per distinct code (bounded thread-local cache).
pub fn compiled_format(fmt: &str) -> Rc<CompiledFormat> {
    FORMAT_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(hit) = cache.get(fmt) {
            return Rc::clone(hit);
        }
        if cache.len() >= MAX_CACHED_FORMATS {
            cache.clear();
        }
        let compiled = Rc::new(CompiledFormat::compile(fmt));
        cache.insert(fmt.to_string(), Rc::clone(&compiled));
        compiled
    })
}

/// Formats `num` with a spreadsheet number format code. Invalid date serials fall back to
/// `General` so callers that need a plain string never fail.
pub fn format_text_pattern(num: f64, fmt_str: &str) -> String {
    format_number_with_code(num, fmt_str).unwrap_or_else(|_| format_general_number(num))
}

/// Applies the text section (`@`) of a format code to a text value, mirroring `TEXT("abc", fmt)`.
pub fn format_text_value_with_code(text: &str, fmt_str: &str) -> String {
    compiled_format(fmt_str).render_text(text).text
}

/// Formats `num` with a spreadsheet number format code, returning `#VALUE!` for date/time codes
/// applied to serials outside `0..=2958465.99999`.
pub fn format_number_with_code(num: f64, fmt_str: &str) -> Result<String, FormulaError> {
    format_number_styled(num, fmt_str).map(|f| f.text)
}

/// Like [`format_number_with_code`] but also reports the section color and `*x` fill request.
pub fn format_number_styled(num: f64, fmt_str: &str) -> Result<FormattedText, FormulaError> {
    compiled_format(fmt_str).render_number(num)
}

/// Whether the number `num` shows as a date or a time under the format `code`: the section the
/// number takes holds a date or time part (PD-226, the date tree of an auto filter).
pub fn code_shows_date(code: &str, num: f64) -> bool {
    compiled_format(code).shows_date(num)
}

impl CompiledFormat {
    #[inline]
    pub(crate) fn shows_date(&self, num: f64) -> bool {
        if self.is_text_only() || !num.is_finite() {
            return false;
        }
        let (idx, _) = self.select_section_for_number(num);
        self.sections
            .get(idx)
            .is_some_and(|s| matches!(s.kind, SectionKind::Date))
    }
}

/// Display of a cell's stored value `raw` under the cell format `code` (PD-193): a number goes
/// through the number sections, text through the text section. `None` when the cell keeps its
/// General display: the value is text and the code has no text section, or a date/time code
/// cannot show the number.
pub fn format_cell_value(code: &str, raw: &str) -> Option<FormattedText> {
    format_cell_with(&compiled_format(code), raw).map(|(shown, _)| shown)
}

/// [`format_cell_value`] honoring the cell's [`easyoffice_formats::CellValueKind`] (PD-241):
/// text-typed cells (`'123`, `t="s"`) apply only the text section (`@`), never numeric/date sections.
pub fn format_typed_cell_value(
    code: &str,
    raw: &str,
    kind: easyoffice_formats::CellValueKind,
) -> Option<FormattedText> {
    format_typed_cell_with(&compiled_format(code), raw, kind).map(|(shown, _)| shown)
}

pub(crate) fn format_typed_cell_with(
    compiled: &CompiledFormat,
    raw: &str,
    kind: easyoffice_formats::CellValueKind,
) -> Option<(FormattedText, bool)> {
    match kind {
        easyoffice_formats::CellValueKind::Text => {
            if compiled.is_text_only() || compiled.has_text_section() {
                Some((compiled.render_text(raw), false))
            } else {
                None
            }
        }
        easyoffice_formats::CellValueKind::Boolean | easyoffice_formats::CellValueKind::Error => {
            None
        }
        easyoffice_formats::CellValueKind::Number | easyoffice_formats::CellValueKind::Formula => {
            // A number in a text-format cell shows the way `TEXT(n, "@")` writes it, not as the stored text (`1e10`).
            match raw.trim().parse::<f64>() {
                Ok(num) if num.is_finite() && compiled.is_text_only() => {
                    compiled.render_number(num).ok().map(|s| (s, false))
                }
                _ => format_cell_with(compiled, raw),
            }
        }
    }
}

/// [`format_cell_value`] for a code that is already compiled, plus whether the cell formatted as a
/// finite number (`true`) rather than through a text section (`false`).
pub(crate) fn format_cell_with(
    compiled: &CompiledFormat,
    raw: &str,
) -> Option<(FormattedText, bool)> {
    if compiled.is_text_only() {
        return Some((compiled.render_text(raw), false));
    }
    match raw.trim().parse::<f64>() {
        Ok(num) if num.is_finite() => compiled.render_number(num).ok().map(|s| (s, true)),
        _ => compiled
            .has_text_section()
            .then(|| (compiled.render_text(raw), false)),
    }
}

/// Derives `(format_code, has_negative_color, has_positive_parens)` for `CELL("format"|"color"|"parentheses")`.
pub(crate) fn cell_format_descriptors(code: Option<&str>) -> (String, bool, bool) {
    let Some(trimmed) = code.map(str::trim).filter(|s| !s.is_empty()) else {
        return ("G".to_string(), false, false);
    };
    if trimmed.eq_ignore_ascii_case("General") {
        return ("G".to_string(), false, false);
    }
    let compiled = compiled_format(trimmed);
    if compiled.is_text_only() {
        return ("G".to_string(), false, false);
    }
    let Some(sec0) = compiled.sections.first() else {
        return ("G".to_string(), false, false);
    };
    let neg_color = compiled
        .sections
        .iter()
        .enumerate()
        .filter(|&(idx, sec)| Some(idx) != compiled.text_idx && sec.color.is_some())
        .any(|(idx, sec)| match sec.cond {
            Some(c) => c.matches(-1.0) && !c.matches(1.0),
            None => idx == 1 && compiled.numeric_count >= 2,
        });
    let pos_parens = compiled.text_idx != Some(0) && section_has_parens(&sec0.toks);
    let mut base = if compiled.text_idx == Some(0) {
        "G".to_string()
    } else {
        classify_section_code(sec0)
    };
    if neg_color {
        base.push('-');
    }
    if pos_parens {
        base.push_str("()");
    }
    (base, neg_color, pos_parens)
}

fn section_has_parens(toks: &[Tok]) -> bool {
    let mut saw_open = false;
    for tok in toks {
        if let Tok::Lit(lit) = tok {
            for ch in lit.chars() {
                if ch == '(' {
                    saw_open = true;
                } else if ch == ')' && saw_open {
                    return true;
                }
            }
        }
    }
    false
}

fn classify_section_code(sec: &Section) -> String {
    match sec.kind {
        SectionKind::Date => classify_date_section(&sec.toks),
        SectionKind::Number(_) => classify_number_section(&sec.toks),
    }
}

fn classify_date_section(toks: &[Tok]) -> String {
    let mut has_year = false;
    let mut month_max = 0usize;
    let mut has_day = false;
    let mut has_time = false;
    let mut has_sec = false;
    let mut has_ampm = false;
    for tok in toks {
        match *tok {
            Tok::Year(_) => has_year = true,
            Tok::Month(n) => month_max = month_max.max(n),
            Tok::Day(_) | Tok::KoDay(_) => has_day = true,
            Tok::Hour(_) | Tok::Elapsed(..) => has_time = true,
            Tok::Second(_) => {
                has_time = true;
                has_sec = true;
            }
            Tok::AmPm(..) => {
                has_time = true;
                has_ampm = true;
            }
            _ => {}
        }
    }
    if has_time && !has_year && !has_day && month_max < 3 {
        return match (has_ampm, has_sec) {
            (true, true) => "D6",
            (true, false) => "D7",
            (false, true) => "D8",
            (false, false) => "D9",
        }
        .to_string();
    }
    if !has_time {
        if has_day && month_max >= 3 && has_year {
            return "D1".to_string();
        }
        if has_day && month_max >= 3 && !has_year {
            return "D2".to_string();
        }
        if !has_day && month_max >= 3 && has_year {
            return "D3".to_string();
        }
        if has_day && (1..=2).contains(&month_max) && !has_year {
            return "D5".to_string();
        }
    }
    "D4".to_string()
}

fn classify_number_section(toks: &[Tok]) -> String {
    let mut has_digit = false;
    let mut has_general = false;
    let mut has_slash = false;
    let mut has_exp = false;
    let mut has_percent = false;
    let mut has_currency = false;
    let mut in_fraction = false;
    let mut decimals = 0usize;
    let mut int_commas = Vec::new();
    let mut last_int_digit = None;

    for (idx, tok) in toks.iter().enumerate() {
        match tok {
            Tok::General => has_general = true,
            Tok::Slash => has_slash = true,
            Tok::Percent => has_percent = true,
            Tok::Exp(_) => has_exp = true,
            Tok::Dot if !in_fraction && !has_exp => in_fraction = true,
            Tok::Digit(_) => {
                has_digit = true;
                if in_fraction && !has_exp {
                    decimals += 1;
                } else if !has_exp {
                    last_int_digit = Some(idx);
                }
            }
            Tok::Comma if !in_fraction && !has_exp => {
                if has_digit {
                    int_commas.push(idx);
                }
            }
            Tok::Lit(lit)
                if lit
                    .chars()
                    .any(|c| matches!(c, '$' | '₩' | '￦' | '¥' | '￥' | '€' | '£')) =>
            {
                has_currency = true;
            }
            _ => {}
        }
    }
    if has_general || has_slash || (!has_digit && !has_percent && !has_exp) {
        return "G".to_string();
    }
    let has_grouping = last_int_digit.is_some_and(|last| int_commas.iter().any(|&c| c < last));
    let prefix = if has_exp {
        "S"
    } else if has_percent {
        "P"
    } else if has_currency {
        "C"
    } else if has_grouping {
        ","
    } else {
        "F"
    };
    format!("{prefix}{decimals}")
}
