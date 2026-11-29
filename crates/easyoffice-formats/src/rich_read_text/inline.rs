//! Clean-room CommonMark 0.31.2 + GFM + EasyOffice inline parser (`O(N)` linear worst-case).
//!
//! Pre-indexes backtick runs for O(1) amortized code-span matching, uses an explicit
//! CommonMark bracket stack with bounded destination scans, resolves emphasis/GFM strike
//! (`~~`)/EasyOffice sub (`~`), sup (`^`), and highlight (`==`) delimiters in O(N) via an
//! `openers_bottom` table, and emits `RichRun` slices using depth counters in one final pass.

use super::entities::{decode_entity_str_at, unescape_link_text};
use super::inline_syntax::{
    flanking, is_cm_ascii_punct, is_cm_punctuation, is_email_autolink, is_uri_autolink,
    next_char_from, normalize_code_span, parse_inline_link_dest, parse_known_inline_html_tag,
    prev_char_before, AngleTagAction, InlineTag, MAX_INLINE_LINK_SCAN_BYTES,
};
use crate::rich_xml::{push_linked_run, CharFmt};
use crate::{safe_link_target, EasyOfficeError, RichRun, RichScript};
use std::collections::HashMap;

/// Fail-Closed upper bound on bytes scanned inside a single inline span/paragraph.
pub(crate) const MAX_INLINE_BYTES: usize = 2 * 1024 * 1024;
/// Fail-Closed upper bound on delimiter tokens inside one inline span/paragraph.
pub(crate) const MAX_INLINE_DELIMS: usize = 65_536;
/// Fail-Closed upper bound on total delimiter characters inside one inline span/paragraph.
pub(crate) const MAX_INLINE_DELIM_CHARS: usize = 32_768;
/// Fail-Closed upper bound on emitted inline atoms inside one inline span/paragraph.
pub(crate) const MAX_INLINE_NODES: usize = 65_536;
/// Fail-Closed upper bound on links/images per whole Markdown document.
pub(crate) const MAX_LINKS_PER_DOC: usize = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DelimKind {
    Star = 0,
    Under = 1,
    Tilde2 = 2,
    Tilde1 = 3,
    Caret = 4,
    Eq2 = 5,
}

impl DelimKind {
    const COUNT: usize = 6;

    #[inline]
    const fn unit(self) -> &'static str {
        match self {
            Self::Star => "*",
            Self::Under => "_",
            Self::Tilde2 => "~~",
            Self::Tilde1 => "~",
            Self::Caret => "^",
            Self::Eq2 => "==",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FmtOp {
    Bold,
    Italic,
    Strike,
    Sub,
    Sup,
    Mark,
}

#[derive(Clone, Debug)]
enum Atom {
    Text(String),
    SoftBreak,
    HardBreak,
    TagOpen(InlineTag),
    TagClose(InlineTag),
    LinkOpen {
        url: String,
    },
    LinkClose,
    Delim {
        unit: &'static str,
        rem_units: usize,
        /// Opening format layers applied at this delimiter (innermost first -> emitted `.rev()`).
        open_ops: Vec<FmtOp>,
        /// Closing format layers applied at this delimiter (innermost first -> emitted forward).
        close_ops: Vec<FmtOp>,
    },
    BracketMarker {
        text: String,
    },
}

#[derive(Clone, Copy, Debug)]
struct DelimEntry {
    atom_idx: usize,
    kind: DelimKind,
    orig_units: usize,
    rem_units: usize,
    can_open: bool,
    can_close: bool,
    active: bool,
}

#[derive(Clone, Debug)]
struct BracketEntry {
    atom_idx: usize,
    delim_idx: usize,
    is_image: bool,
    active: bool,
}

struct InlineParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    bt_runs: Vec<(usize, u32)>,
    bt_by_len: HashMap<u32, Vec<usize>>,
    bt_cursor: HashMap<u32, usize>,
    atoms: Vec<Atom>,
    delims: Vec<DelimEntry>,
    brackets: Vec<BracketEntry>,
    total_delim_chars: usize,
    links_remaining: &'a mut usize,
}

/// Parses inline Markdown/GFM formatting under strict Fail-Closed resource bounds.
pub(crate) fn try_parse_md_inline_with_budget(
    text: &str,
    links_remaining: &mut usize,
) -> Result<Vec<RichRun>, EasyOfficeError> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    if text.len() > MAX_INLINE_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "Markdown 인라인 텍스트 길이({} bytes)가 상한({MAX_INLINE_BYTES} bytes)을 초과했습니다.",
            text.len()
        )));
    }

    let bt_index = index_backtick_runs(text.as_bytes());
    let mut parser = InlineParser {
        src: text,
        bytes: text.as_bytes(),
        bt_runs: bt_index.runs,
        bt_by_len: bt_index.by_len,
        bt_cursor: HashMap::new(),
        atoms: Vec::with_capacity(16),
        delims: Vec::new(),
        brackets: Vec::new(),
        total_delim_chars: 0,
        links_remaining,
    };
    parser.tokenize()?;
    parser.process_emphasis(0);
    parser.emit_runs()
}

/// Parses inline Markdown/GFM formatting using default single-block bounds.
#[cfg(test)]
pub(crate) fn try_parse_md_inline(text: &str) -> Result<Vec<RichRun>, EasyOfficeError> {
    let mut links_remaining = MAX_LINKS_PER_DOC;
    try_parse_md_inline_with_budget(text, &mut links_remaining)
}

/// Infallible convenience wrapper preserving the crate-internal `parse_md_inline` signature.
#[cfg(test)]
pub(crate) fn parse_md_inline(text: &str) -> Vec<RichRun> {
    try_parse_md_inline(text).unwrap_or_default()
}

struct BacktickIndex {
    runs: Vec<(usize, u32)>,
    by_len: HashMap<u32, Vec<usize>>,
}

fn index_backtick_runs(bytes: &[u8]) -> BacktickIndex {
    let mut runs = Vec::new();
    let mut by_len: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let run_len = (i - start) as u32;
            let idx = runs.len();
            runs.push((start, run_len));
            by_len.entry(run_len).or_default().push(idx);
        } else {
            i += 1;
        }
    }
    BacktickIndex { runs, by_len }
}

impl<'a> InlineParser<'a> {
    fn check_node_budget(&self) -> Result<(), EasyOfficeError> {
        if self.atoms.len() >= MAX_INLINE_NODES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "Markdown 인라인 노드 수가 상한({MAX_INLINE_NODES})을 초과했습니다."
            )));
        }
        Ok(())
    }

    fn push_text(&mut self, s: &str) -> Result<(), EasyOfficeError> {
        if s.is_empty() {
            return Ok(());
        }
        if let Some(Atom::Text(last)) = self.atoms.last_mut() {
            last.push_str(s);
            return Ok(());
        }
        self.check_node_budget()?;
        self.atoms.push(Atom::Text(s.to_string()));
        Ok(())
    }

    fn push_char(&mut self, ch: char) -> Result<(), EasyOfficeError> {
        if let Some(Atom::Text(last)) = self.atoms.last_mut() {
            last.push(ch);
            return Ok(());
        }
        self.check_node_budget()?;
        let mut s = String::with_capacity(ch.len_utf8());
        s.push(ch);
        self.atoms.push(Atom::Text(s));
        Ok(())
    }

    fn find_closing_backticks(&mut self, need_len: u32, after_pos: usize) -> Option<usize> {
        let list = self.bt_by_len.get(&need_len)?;
        let cursor = self.bt_cursor.entry(need_len).or_insert(0);
        while *cursor < list.len() {
            let run_start = self.bt_runs[list[*cursor]].0;
            if run_start >= after_pos {
                let found = run_start;
                *cursor += 1;
                return Some(found);
            }
            *cursor += 1;
        }
        None
    }

    fn tokenize(&mut self) -> Result<(), EasyOfficeError> {
        let mut i = 0usize;
        let len = self.bytes.len();
        while i < len {
            let b = self.bytes[i];
            match b {
                b'\\' => {
                    if i + 1 < len {
                        let next = self.bytes[i + 1];
                        if next == b'\n' {
                            self.check_node_budget()?;
                            self.atoms.push(Atom::HardBreak);
                            i += 2;
                            // Strip leading spaces/tabs on continuation line per CommonMark §6.7.
                            while i < len && matches!(self.bytes[i], b' ' | b'\t') {
                                i += 1;
                            }
                            continue;
                        }
                        if is_cm_ascii_punct(next) {
                            self.push_char(next as char)?;
                            i += 2;
                            if next == b'`' && i < len && self.bytes[i] == b'`' {
                                // Escaped first backtick leaves a code-span opener of length k - 1.
                                let start = i;
                                while i < len && self.bytes[i] == b'`' {
                                    i += 1;
                                }
                                let rem = (i - start) as u32;
                                if let Some(close_pos) = self.find_closing_backticks(rem, i) {
                                    let raw = &self.src[i..close_pos];
                                    let code = normalize_code_span(raw);
                                    self.push_text(&code)?;
                                    i = close_pos + rem as usize;
                                } else {
                                    self.push_text(&self.src[start..i])?;
                                }
                            }
                            continue;
                        }
                    }
                    self.push_char('\\')?;
                    i += 1;
                }
                b'\n' => {
                    let hard = if let Some(Atom::Text(last)) = self.atoms.last_mut() {
                        let space_count = last.bytes().rev().take_while(|&c| c == b' ').count();
                        if space_count >= 2 {
                            last.truncate(last.len() - space_count);
                            true
                        } else if space_count == 1 {
                            last.pop();
                            false
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    self.check_node_budget()?;
                    self.atoms.push(if hard {
                        Atom::HardBreak
                    } else {
                        Atom::SoftBreak
                    });
                    i += 1;
                    while i < len && matches!(self.bytes[i], b' ' | b'\t') {
                        i += 1;
                    }
                }
                b'`' => {
                    let start = i;
                    while i < len && self.bytes[i] == b'`' {
                        i += 1;
                    }
                    let open_len = (i - start) as u32;
                    if let Some(close_pos) = self.find_closing_backticks(open_len, i) {
                        let raw = &self.src[i..close_pos];
                        let code = normalize_code_span(raw);
                        self.push_text(&code)?;
                        i = close_pos + open_len as usize;
                    } else {
                        self.push_text(&self.src[start..i])?;
                    }
                }
                b'<' => {
                    if let Some((consumed, consumed_atom)) = self.try_angle_tag_or_autolink(i)? {
                        self.atoms.push(consumed_atom);
                        i += consumed;
                    } else {
                        self.push_char('<')?;
                        i += 1;
                    }
                }
                b'&' => {
                    if let Some((decoded, consumed)) = decode_entity_str_at(&self.src[i..]) {
                        self.push_text(&decoded)?;
                        i += consumed;
                    } else {
                        self.push_char('&')?;
                        i += 1;
                    }
                }
                b'*' | b'_' | b'~' | b'^' | b'=' => {
                    let start = i;
                    while i < len && self.bytes[i] == b {
                        i += 1;
                    }
                    let run_len = i - start;
                    let before = prev_char_before(self.src, start);
                    let after = next_char_from(self.src, i);
                    self.handle_delim_run(b, run_len, start, i, before, after)?;
                }
                b'!' => {
                    if i + 1 < len && self.bytes[i + 1] == b'[' {
                        self.check_node_budget()?;
                        let atom_idx = self.atoms.len();
                        self.atoms.push(Atom::BracketMarker {
                            text: "![".to_string(),
                        });
                        self.brackets.push(BracketEntry {
                            atom_idx,
                            delim_idx: self.delims.len(),
                            is_image: true,
                            active: true,
                        });
                        i += 2;
                    } else {
                        self.push_char('!')?;
                        i += 1;
                    }
                }
                b'[' => {
                    self.check_node_budget()?;
                    let atom_idx = self.atoms.len();
                    self.atoms.push(Atom::BracketMarker {
                        text: "[".to_string(),
                    });
                    self.brackets.push(BracketEntry {
                        atom_idx,
                        delim_idx: self.delims.len(),
                        is_image: false,
                        active: true,
                    });
                    i += 1;
                }
                b']' => {
                    i = self.handle_close_bracket(i)?;
                }
                _ => {
                    let start = i;
                    i += 1;
                    while i < len
                        && !matches!(
                            self.bytes[i],
                            b'\\'
                                | b'\n'
                                | b'`'
                                | b'<'
                                | b'&'
                                | b'*'
                                | b'_'
                                | b'~'
                                | b'^'
                                | b'='
                                | b'!'
                                | b'['
                                | b']'
                        )
                    {
                        i += 1;
                    }
                    self.push_text(&self.src[start..i])?;
                }
            }
        }
        Ok(())
    }

    fn push_delim(
        &mut self,
        kind: DelimKind,
        raw: &str,
        units: usize,
        can_open: bool,
        can_close: bool,
    ) -> Result<(), EasyOfficeError> {
        if !can_open && !can_close {
            return self.push_text(raw);
        }
        let unit = kind.unit();
        self.total_delim_chars += units * unit.len();
        if self.delims.len() >= MAX_INLINE_DELIMS || self.total_delim_chars > MAX_INLINE_DELIM_CHARS
        {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "Markdown 인라인 구분자 수가 상한({MAX_INLINE_DELIMS}/{MAX_INLINE_DELIM_CHARS})을 초과했습니다."
            )));
        }
        self.check_node_budget()?;
        let atom_idx = self.atoms.len();
        self.atoms.push(Atom::Delim {
            unit,
            rem_units: units,
            open_ops: Vec::new(),
            close_ops: Vec::new(),
        });
        self.delims.push(DelimEntry {
            atom_idx,
            kind,
            orig_units: units,
            rem_units: units,
            can_open,
            can_close,
            active: true,
        });
        Ok(())
    }

    fn handle_delim_run(
        &mut self,
        ch: u8,
        run_len: usize,
        start: usize,
        _end: usize,
        before: char,
        after: char,
    ) -> Result<(), EasyOfficeError> {
        let (left, right) = flanking(before, after);
        let raw = &self.src[start..start + run_len];
        match ch {
            b'*' => self.push_delim(DelimKind::Star, raw, run_len, left, right),
            b'_' => {
                let can_open = left && (!right || is_cm_punctuation(before));
                let can_close = right && (!left || is_cm_punctuation(after));
                self.push_delim(DelimKind::Under, raw, run_len, can_open, can_close)
            }
            b'~' => {
                if run_len == 1 {
                    let can_open = !after.is_whitespace();
                    let can_close = !before.is_whitespace();
                    self.push_delim(DelimKind::Tilde1, raw, 1, can_open, can_close)
                } else if run_len == 2 {
                    self.push_delim(DelimKind::Tilde2, raw, 1, left, right)
                } else {
                    self.push_text(raw)
                }
            }
            b'^' => {
                if run_len == 1 {
                    let can_open = !after.is_whitespace();
                    let can_close = !before.is_whitespace();
                    self.push_delim(DelimKind::Caret, raw, 1, can_open, can_close)
                } else {
                    self.push_text(raw)
                }
            }
            b'=' => {
                if run_len == 2 {
                    let can_open = !after.is_whitespace();
                    let can_close = !before.is_whitespace();
                    self.push_delim(DelimKind::Eq2, raw, 1, can_open, can_close)
                } else {
                    self.push_text(raw)
                }
            }
            _ => unreachable!(),
        }
    }

    fn try_angle_tag_or_autolink(
        &mut self,
        start: usize,
    ) -> Result<Option<(usize, Atom)>, EasyOfficeError> {
        let rest = &self.src[start + 1..];
        let mut limit = rest.len().min(MAX_INLINE_LINK_SCAN_BYTES);
        while !rest.is_char_boundary(limit) {
            limit -= 1;
        }
        let window = &rest[..limit];
        let Some(gt) = window.find('>') else {
            return Ok(None);
        };
        let inner = &window[..gt];
        if inner.contains('<') || inner.contains('\n') {
            return Ok(None);
        }
        let consumed = gt + 2;

        // Check known inline HTML tags first (preserve exact case-insensitive semantics).
        if let Some(action) = parse_known_inline_html_tag(inner) {
            self.check_node_budget()?;
            let atom = match action {
                AngleTagAction::Open(tag) => Atom::TagOpen(tag),
                AngleTagAction::Close(tag) => Atom::TagClose(tag),
                AngleTagAction::HardBreak => Atom::HardBreak,
            };
            return Ok(Some((consumed, atom)));
        }

        // CommonMark §6.7 URI autolink: `<scheme:...>`.
        if is_uri_autolink(inner) {
            if let Some(safe) = safe_link_target(inner) {
                self.consume_link_budget()?;
                self.check_node_budget()?;
                self.atoms.push(Atom::LinkOpen {
                    url: safe.to_string(),
                });
                self.check_node_budget()?;
                self.atoms.push(Atom::Text(inner.to_string()));
                self.check_node_budget()?;
                return Ok(Some((consumed, Atom::LinkClose)));
            }
        }

        // CommonMark §6.7 email autolink: `<user@host>`.
        if is_email_autolink(inner) {
            let candidate = format!("mailto:{inner}");
            if let Some(safe) = safe_link_target(&candidate) {
                self.consume_link_budget()?;
                self.check_node_budget()?;
                self.atoms.push(Atom::LinkOpen {
                    url: safe.to_string(),
                });
                self.check_node_budget()?;
                self.atoms.push(Atom::Text(inner.to_string()));
                self.check_node_budget()?;
                return Ok(Some((consumed, Atom::LinkClose)));
            }
        }

        Ok(None)
    }

    fn consume_link_budget(&mut self) -> Result<(), EasyOfficeError> {
        if *self.links_remaining == 0 {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "Markdown 링크 수가 문서 상한({MAX_LINKS_PER_DOC})을 초과했습니다."
            )));
        }
        *self.links_remaining -= 1;
        Ok(())
    }

    fn handle_close_bracket(&mut self, close_pos: usize) -> Result<usize, EasyOfficeError> {
        let Some(opener) = self.brackets.pop() else {
            self.push_char(']')?;
            return Ok(close_pos + 1);
        };
        if !opener.active {
            self.push_char(']')?;
            return Ok(close_pos + 1);
        }

        if let Some((dest, after_link)) = parse_inline_link_dest(&self.src[close_pos + 1..]) {
            let abs_after = close_pos + 1 + after_link;
            if opener.is_image {
                // Convert `![alt...](src)` into clean alt text (CommonMark fallback without link).
                self.process_emphasis(opener.delim_idx);
                for d in &mut self.delims[opener.delim_idx..] {
                    d.active = false;
                }
                if let Atom::BracketMarker { text } = &mut self.atoms[opener.atom_idx] {
                    text.clear();
                }
                return Ok(abs_after);
            }

            let decoded = unescape_link_text(&dest);
            if let Some(safe) = safe_link_target(&decoded) {
                self.consume_link_budget()?;
                let safe_url = safe.to_string();
                self.process_emphasis(opener.delim_idx);
                for d in &mut self.delims[opener.delim_idx..] {
                    d.active = false;
                }
                // Deactivate ancestor `[` brackets so nested links cannot occur (CommonMark §6.3).
                for b in self.brackets.iter_mut().rev() {
                    if !b.is_image {
                        if !b.active {
                            break;
                        }
                        b.active = false;
                    }
                }
                self.atoms[opener.atom_idx] = Atom::LinkOpen { url: safe_url };
                self.check_node_budget()?;
                self.atoms.push(Atom::LinkClose);
                return Ok(abs_after);
            }
        }

        self.push_char(']')?;
        Ok(close_pos + 1)
    }

    /// CommonMark §6.2 linear-time `openers_bottom` delimiter matcher.
    fn process_emphasis(&mut self, stack_bottom: usize) {
        if stack_bottom >= self.delims.len() {
            return;
        }
        let mut openers_bottom = [[[stack_bottom; 2]; 3]; DelimKind::COUNT];
        let mut cur = stack_bottom;

        while cur < self.delims.len() {
            let closer = self.delims[cur];
            if !closer.active || !closer.can_close || closer.rem_units == 0 {
                cur += 1;
                continue;
            }
            let k_idx = closer.kind as usize;
            let len_mod = match closer.kind {
                DelimKind::Star | DelimKind::Under => closer.orig_units % 3,
                _ => 0,
            };
            let open_flag = usize::from(closer.can_open);
            let bottom = openers_bottom[k_idx][len_mod][open_flag];

            let mut matched_opener: Option<usize> = None;
            let mut o_idx = cur;
            while o_idx > bottom {
                o_idx -= 1;
                let opener = self.delims[o_idx];
                if !opener.active || !opener.can_open || opener.rem_units == 0 {
                    continue;
                }
                if opener.kind != closer.kind {
                    continue;
                }
                if matches!(closer.kind, DelimKind::Star | DelimKind::Under)
                    && (opener.can_close || closer.can_open)
                    && (opener.orig_units + closer.orig_units).is_multiple_of(3)
                    && (!opener.orig_units.is_multiple_of(3)
                        || !closer.orig_units.is_multiple_of(3))
                {
                    continue;
                }
                matched_opener = Some(o_idx);
                break;
            }

            if let Some(o) = matched_opener {
                let take = if matches!(closer.kind, DelimKind::Star | DelimKind::Under) {
                    if self.delims[o].rem_units >= 2 && self.delims[cur].rem_units >= 2 {
                        2
                    } else {
                        1
                    }
                } else {
                    1
                };
                let op = match (closer.kind, take) {
                    (DelimKind::Star | DelimKind::Under, 2) => FmtOp::Bold,
                    (DelimKind::Star | DelimKind::Under, _) => FmtOp::Italic,
                    (DelimKind::Tilde2, _) => FmtOp::Strike,
                    (DelimKind::Tilde1, _) => FmtOp::Sub,
                    (DelimKind::Caret, _) => FmtOp::Sup,
                    (DelimKind::Eq2, _) => FmtOp::Mark,
                };
                self.delims[o].rem_units -= take;
                self.delims[cur].rem_units -= take;

                let o_atom = self.delims[o].atom_idx;
                let c_atom = self.delims[cur].atom_idx;
                if let Atom::Delim {
                    rem_units,
                    open_ops,
                    ..
                } = &mut self.atoms[o_atom]
                {
                    *rem_units -= take;
                    open_ops.push(op);
                }
                if let Atom::Delim {
                    rem_units,
                    close_ops,
                    ..
                } = &mut self.atoms[c_atom]
                {
                    *rem_units -= take;
                    close_ops.push(op);
                }

                // Deactivate trapped delimiters strictly between `o` and `cur`.
                for d in &mut self.delims[o + 1..cur] {
                    d.active = false;
                }

                if self.delims[o].rem_units == 0 {
                    self.delims[o].active = false;
                }
                if self.delims[cur].rem_units == 0 {
                    self.delims[cur].active = false;
                    cur += 1;
                }
            } else {
                openers_bottom[k_idx][len_mod][open_flag] = cur;
                if !closer.can_open {
                    self.delims[cur].active = false;
                }
                cur += 1;
            }
        }

        for d in &mut self.delims[stack_bottom..] {
            d.active = false;
        }
    }

    fn emit_runs(self) -> Result<Vec<RichRun>, EasyOfficeError> {
        let mut runs = Vec::new();
        let mut bold_d = 0usize;
        let mut italic_d = 0usize;
        let mut under_d = 0usize;
        let mut strike_d = 0usize;
        let mut sup_d = 0usize;
        let mut sub_d = 0usize;
        let mut mark_d = 0usize;
        let mut link_stack: Vec<String> = Vec::new();

        let make_fmt = |b: usize, i: usize, u: usize, s: usize, sp: usize, sb: usize, m: usize| {
            let script = if sp > 0 && sb == 0 {
                RichScript::Superscript
            } else if sb > 0 && sp == 0 {
                RichScript::Subscript
            } else {
                RichScript::Normal
            };
            CharFmt {
                bold: b > 0,
                italic: i > 0,
                underline: u > 0,
                strike: s > 0,
                size_half_pt: None,
                font: None,
                font_east_asia: None,
                color: None,
                highlight: (m > 0).then(|| "FFFF00".to_string()),
                script,
                letter_spacing_twips: None,
                advanced: crate::CharAdvanced::default(),
            }
        };

        for atom in self.atoms {
            match atom {
                Atom::Text(t) => {
                    let fmt = make_fmt(bold_d, italic_d, under_d, strike_d, sup_d, sub_d, mark_d);
                    let link = link_stack.last().map(String::as_str);
                    push_linked_run(&mut runs, &t, &fmt, link);
                }
                Atom::BracketMarker { text } => {
                    if !text.is_empty() {
                        let fmt =
                            make_fmt(bold_d, italic_d, under_d, strike_d, sup_d, sub_d, mark_d);
                        let link = link_stack.last().map(String::as_str);
                        push_linked_run(&mut runs, &text, &fmt, link);
                    }
                }
                Atom::SoftBreak => {
                    let fmt = make_fmt(bold_d, italic_d, under_d, strike_d, sup_d, sub_d, mark_d);
                    let link = link_stack.last().map(String::as_str);
                    push_linked_run(&mut runs, " ", &fmt, link);
                }
                Atom::HardBreak => {
                    let fmt = make_fmt(bold_d, italic_d, under_d, strike_d, sup_d, sub_d, mark_d);
                    let link = link_stack.last().map(String::as_str);
                    push_linked_run(&mut runs, "\n", &fmt, link);
                }
                Atom::TagOpen(tag) => match tag {
                    InlineTag::Bold => bold_d += 1,
                    InlineTag::Italic => italic_d += 1,
                    InlineTag::Underline => under_d += 1,
                    InlineTag::Strike => strike_d += 1,
                    InlineTag::Sup => sup_d += 1,
                    InlineTag::Sub => sub_d += 1,
                    InlineTag::Mark => mark_d += 1,
                },
                Atom::TagClose(tag) => match tag {
                    InlineTag::Bold => bold_d = bold_d.saturating_sub(1),
                    InlineTag::Italic => italic_d = italic_d.saturating_sub(1),
                    InlineTag::Underline => under_d = under_d.saturating_sub(1),
                    InlineTag::Strike => strike_d = strike_d.saturating_sub(1),
                    InlineTag::Sup => sup_d = sup_d.saturating_sub(1),
                    InlineTag::Sub => sub_d = sub_d.saturating_sub(1),
                    InlineTag::Mark => mark_d = mark_d.saturating_sub(1),
                },
                Atom::LinkOpen { url } => {
                    link_stack.push(url);
                }
                Atom::LinkClose => {
                    link_stack.pop();
                }
                Atom::Delim {
                    unit,
                    rem_units,
                    open_ops,
                    close_ops,
                } => {
                    for op in close_ops {
                        match op {
                            FmtOp::Bold => bold_d = bold_d.saturating_sub(1),
                            FmtOp::Italic => italic_d = italic_d.saturating_sub(1),
                            FmtOp::Strike => strike_d = strike_d.saturating_sub(1),
                            FmtOp::Sub => sub_d = sub_d.saturating_sub(1),
                            FmtOp::Sup => sup_d = sup_d.saturating_sub(1),
                            FmtOp::Mark => mark_d = mark_d.saturating_sub(1),
                        }
                    }

                    if rem_units > 0 {
                        let fmt =
                            make_fmt(bold_d, italic_d, under_d, strike_d, sup_d, sub_d, mark_d);
                        let link = link_stack.last().map(String::as_str);
                        let lit = unit.repeat(rem_units);
                        push_linked_run(&mut runs, &lit, &fmt, link);
                    }

                    for op in open_ops.into_iter().rev() {
                        match op {
                            FmtOp::Bold => bold_d += 1,
                            FmtOp::Italic => italic_d += 1,
                            FmtOp::Strike => strike_d += 1,
                            FmtOp::Sub => sub_d += 1,
                            FmtOp::Sup => sup_d += 1,
                            FmtOp::Mark => mark_d += 1,
                        }
                    }
                }
            }
        }
        Ok(runs)
    }
}
