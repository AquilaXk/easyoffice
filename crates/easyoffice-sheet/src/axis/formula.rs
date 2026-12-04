//! Lexical A1/3D formula reference scanner and structural axis rewriter.
//!
//! Scans formula source strings according to ECMA-376 Part 1 §18.17 formula syntax, skipping
//! string literals (`"..."`), structured table brackets (`[...]`), error literals (`#...`), and
//! function/identifier prefixes cleanly while resolving sheet prefixes (`Sheet!`, `'A:B'!`),
//! open-ended column/row ranges (`A:C`, `1:5`), and cell ranges (`A1:B2`, `S!A1:S!B2`).

use super::{Axis, AxisEdit, EditKind};
use crate::PackedCellCoordinate;
use std::fmt::Write;
use std::ops::Range;

/// Maximum length in characters accepted for an unquoted or quoted sheet prefix body.
const MAX_COL_LETTERS: usize = 3;

#[inline]
const fn col_to_zero_based(letters: &[u8]) -> Option<u32> {
    if letters.is_empty() || letters.len() > MAX_COL_LETTERS {
        return None;
    }
    let mut acc: u32 = 0;
    let mut i = 0;
    while i < letters.len() {
        let ch = letters[i];
        let upper = if ch >= b'a' && ch <= b'z' {
            ch - 32
        } else if ch >= b'A' && ch <= b'Z' {
            ch
        } else {
            return None;
        };
        acc = acc * 26 + ((upper - b'A') as u32 + 1);
        i += 1;
    }
    if acc == 0 || acc > PackedCellCoordinate::MAX_COLS {
        None
    } else {
        Some(acc - 1)
    }
}

#[inline]
fn write_col_letters(out: &mut String, zero_col: u32) {
    let mut n = zero_col + 1;
    let mut buf = [0u8; 4];
    let mut pos = buf.len();
    while n > 0 {
        n -= 1;
        pos -= 1;
        buf[pos] = b'A' + (n % 26) as u8;
        n /= 26;
    }
    if let Ok(s) = std::str::from_utf8(&buf[pos..]) {
        out.push_str(s);
    }
}

#[inline]
const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[inline]
fn follows_ident(bytes: &[u8], idx: usize) -> bool {
    bytes
        .get(idx)
        .is_some_and(|&b| is_ident_byte(b) || b == b'(' || b == b'!' || b == b'.' || !b.is_ascii())
}

#[derive(Clone, Copy)]
struct Endpoint {
    col: Option<(u32, bool)>,
    row: Option<(u32, bool)>,
    end: usize,
}

impl Endpoint {
    #[inline]
    fn on(&self, axis: Axis) -> Option<(u32, bool)> {
        match axis {
            Axis::Row => self.row,
            Axis::Col => self.col,
        }
    }

    #[inline]
    fn set(&mut self, axis: Axis, val: u32) {
        match axis {
            Axis::Row => {
                if let Some((r, _)) = &mut self.row {
                    *r = val;
                }
            }
            Axis::Col => {
                if let Some((c, _)) = &mut self.col {
                    *c = val;
                }
            }
        }
    }

    fn write_to(self, out: &mut String) {
        if let Some((c, fixed)) = self.col {
            if fixed {
                out.push('$');
            }
            write_col_letters(out, c);
        }
        if let Some((r, fixed)) = self.row {
            if fixed {
                out.push('$');
            }
            let _ = write!(out, "{}", r + 1);
        }
    }
}

fn parse_endpoint(bytes: &[u8], start: usize) -> Option<Endpoint> {
    let mut cur = start;
    let leading_dollar = bytes.get(cur) == Some(&b'$');
    if leading_dollar {
        cur += 1;
    }
    let alpha_start = cur;
    while bytes.get(cur).is_some_and(u8::is_ascii_alphabetic) {
        cur += 1;
    }

    let (col, row_fixed) = if cur > alpha_start {
        let col = (col_to_zero_based(&bytes[alpha_start..cur])?, leading_dollar);
        let row_fixed = bytes.get(cur) == Some(&b'$');
        if row_fixed {
            cur += 1;
        }
        (Some(col), row_fixed)
    } else {
        if bytes.get(cur) == Some(&b'$') {
            return None;
        }
        (None, leading_dollar)
    };

    let digit_start = cur;
    while bytes.get(cur).is_some_and(u8::is_ascii_digit) {
        cur += 1;
    }
    let row = if cur > digit_start {
        if bytes[digit_start] == b'0' || cur - digit_start > 7 {
            return None;
        }
        let mut num = 0u32;
        for &d in &bytes[digit_start..cur] {
            num = num * 10 + u32::from(d - b'0');
        }
        if num == 0 || num > PackedCellCoordinate::MAX_ROWS {
            return None;
        }
        Some((num - 1, row_fixed))
    } else {
        if row_fixed || col.is_none() {
            return None;
        }
        None
    };

    Some(Endpoint { col, row, end: cur })
}

#[derive(Clone)]
pub(super) struct RefUnit {
    first: Endpoint,
    second: Option<Endpoint>,
    tail_prefix: Range<usize>,
    end: usize,
}

impl RefUnit {
    #[inline]
    pub(super) const fn end(&self) -> usize {
        self.end
    }

    pub(super) fn write_with_tail_prefix(
        &self,
        text: &str,
        out: &mut String,
        new_tail_prefix: Option<&str>,
    ) {
        self.first.write_to(out);
        if let Some(sec) = self.second {
            out.push(':');
            if !self.tail_prefix.is_empty() {
                match new_tail_prefix {
                    Some(pfx) => {
                        out.push_str(pfx);
                        out.push('!');
                    }
                    None => out.push_str(&text[self.tail_prefix.clone()]),
                }
            }
            sec.write_to(out);
        }
    }

    fn write_to(&self, text: &str, out: &mut String) {
        self.write_with_tail_prefix(text, out, None);
    }
}

pub(super) struct SheetPrefix {
    pub(super) len: usize,
    pub(super) start: String,
    pub(super) end: Option<String>,
    pub(super) quoted_whole: Option<String>,
    pub(super) external: bool,
}

fn parse_prefix_atom(text: &str, start: usize) -> Option<(usize, String, bool)> {
    let bytes = text.as_bytes();
    if bytes.get(start) == Some(&b'\'') {
        let mut unescaped = String::new();
        let mut cur = start + 1;
        loop {
            let rel = text[cur..].find('\'')?;
            unescaped.push_str(&text[cur..cur + rel]);
            cur += rel + 1;
            if bytes.get(cur) == Some(&b'\'') {
                unescaped.push('\'');
                cur += 1;
            } else {
                return (!unescaped.is_empty()).then_some((cur - start, unescaped, true));
            }
        }
    }
    let mut cur = start;
    while let Some(ch) = text[cur..].chars().next() {
        if ch.is_alphanumeric() || ch == '_' || ch == '.' {
            cur += ch.len_utf8();
        } else {
            break;
        }
    }
    (cur > start).then(|| (cur - start, text[start..cur].to_string(), false))
}

fn parse_sheet_prefix(text: &str, start: usize) -> Option<SheetPrefix> {
    let bytes = text.as_bytes();
    let (len1, name1, quoted1) = parse_prefix_atom(text, start)?;
    if bytes.get(start + len1) == Some(&b'!') {
        let external = quoted1 && name1.starts_with('[');
        let (sheet_a, sheet_b, quoted_whole) = if quoted1 && !external {
            match crate::sheet_span::split_quoted_sheet_span(&name1) {
                Some((s, e)) => (s.to_string(), Some(e.to_string()), Some(name1)),
                None => (name1, None, None),
            }
        } else {
            (name1, None, None)
        };
        return Some(SheetPrefix {
            len: len1 + 1,
            start: sheet_a,
            end: sheet_b,
            quoted_whole,
            external,
        });
    }
    if bytes.get(start + len1) == Some(&b':') {
        let (len2, name2, quoted2) = parse_prefix_atom(text, start + len1 + 1)?;
        if bytes.get(start + len1 + 1 + len2) == Some(&b'!') {
            let external =
                (quoted1 && name1.starts_with('[')) || (quoted2 && name2.starts_with('['));
            return Some(SheetPrefix {
                len: len1 + 1 + len2 + 1,
                start: name1,
                end: Some(name2),
                quoted_whole: None,
                external,
            });
        }
    }
    None
}

fn parse_ref_unit(text: &str, start: usize, head_sheet: Option<&str>) -> Option<RefUnit> {
    let bytes = text.as_bytes();
    let first = parse_endpoint(bytes, start)?;
    if bytes.get(first.end) == Some(&b':') {
        let mut at = first.end + 1;
        let mut tail_prefix = at..at;
        if let (Some(head), Some(pfx)) = (head_sheet, parse_sheet_prefix(text, at)) {
            let same_head = (pfx.end.is_none() && pfx.start.eq_ignore_ascii_case(head))
                || pfx
                    .quoted_whole
                    .as_deref()
                    .is_some_and(|w| w.eq_ignore_ascii_case(head));
            if same_head {
                tail_prefix = at..at + pfx.len;
                at += pfx.len;
            }
        }
        if let Some(second) = parse_endpoint(bytes, at) {
            if !follows_ident(bytes, second.end)
                && first.col.is_some() == second.col.is_some()
                && first.row.is_some() == second.row.is_some()
            {
                return Some(RefUnit {
                    first,
                    second: Some(second),
                    tail_prefix,
                    end: second.end,
                });
            }
        }
    }
    if first.col.is_none()
        || first.row.is_none()
        || follows_ident(bytes, first.end)
        || bytes.get(first.end) == Some(&b':')
    {
        return None;
    }
    Some(RefUnit {
        first,
        second: None,
        tail_prefix: first.end..first.end,
        end: first.end,
    })
}

enum ShiftOutcome {
    Unchanged,
    InvalidRef,
    Updated,
}

fn shift_ref_unit(unit: &mut RefUnit, edit: &AxisEdit, collapse: bool) -> ShiftOutcome {
    if edit.cross.is_some() {
        // A scoped edit moves a reference only when the whole reference lies in its block.
        let across = edit.axis.other();
        let c0 = unit.first.on(across);
        let c1 = unit.second.as_ref().map_or(c0, |s| s.on(across));
        let (Some((u0, _)), Some((u1, _))) = (c0, c1) else {
            return ShiftOutcome::Unchanged;
        };
        if !edit.covers_cross(u0.min(u1), u0.max(u1)) {
            return ShiftOutcome::Unchanged;
        }
    }

    let (Some((a, _)), b_opt) = (
        unit.first.on(edit.axis),
        unit.second.and_then(|s| s.on(edit.axis)),
    ) else {
        return ShiftOutcome::Unchanged;
    };

    let lo = b_opt.map_or(a, |(b, _)| a.min(b));
    let hi = b_opt.map_or(a, |(b, _)| a.max(b));
    let shifted = edit.shift_span(lo, hi).or_else(|| {
        (collapse && unit.second.is_none() && edit.kind == EditKind::Delete)
            .then_some((edit.at.min(edit.limit() - 1), edit.at.min(edit.limit() - 1)))
    });
    let Some((new_lo, new_hi)) = shifted else {
        return ShiftOutcome::InvalidRef;
    };
    if new_lo == lo && new_hi == hi {
        return ShiftOutcome::Unchanged;
    }

    match b_opt {
        None => unit.first.set(edit.axis, new_lo),
        Some((b, _)) if a <= b => {
            unit.first.set(edit.axis, new_lo);
            if let Some(sec) = &mut unit.second {
                sec.set(edit.axis, new_hi);
            }
        }
        Some(_) => {
            unit.first.set(edit.axis, new_hi);
            if let Some(sec) = &mut unit.second {
                sec.set(edit.axis, new_lo);
            }
        }
    }
    ShiftOutcome::Updated
}

pub(super) struct RefSite {
    pub(super) start: usize,
    pub(super) prefix_len: usize,
    pub(super) sheet: Option<String>,
    pub(super) end_sheet: Option<String>,
    pub(super) quoted_whole: Option<String>,
    pub(super) unit: Option<RefUnit>,
}

impl RefSite {
    #[inline]
    pub(super) const fn unit_start(&self) -> usize {
        self.start + self.prefix_len
    }

    #[inline]
    pub(super) fn end(&self) -> usize {
        self.unit.as_ref().map_or(self.unit_start(), RefUnit::end)
    }
}

#[inline]
fn skip_quoted_literal(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            i += 1;
            if bytes.get(i) != Some(&quote) {
                break;
            }
        }
        i += 1;
    }
    i
}

fn skip_external_prefix_end(text: &str, start: usize) -> usize {
    let Some(prefix) = parse_sheet_prefix(text, start) else {
        return start;
    };
    let after = start + prefix.len;
    parse_ref_unit(text, after, None).map_or(after, |u| u.end())
}

/// Invokes `replace` on each formula reference site outside string literals and structured table
/// references, lazily allocating a rewritten string only when `replace` modifies at least one site.
pub(super) fn scan_refs(
    text: &str,
    mut replace: impl FnMut(&RefSite) -> Option<String>,
) -> Option<String> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out: Option<String> = None;
    let mut copied = 0usize;
    let mut i = 0usize;

    while i < len {
        match bytes[i] {
            b'"' => {
                i = skip_quoted_literal(bytes, i, b'"');
                continue;
            }
            b'#' => {
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric()
                        || matches!(bytes[i], b'/' | b'_' | b'!' | b'?'))
                {
                    i += 1;
                }
                continue;
            }
            b'[' => {
                if let Some(end_bracket) = easyoffice_formats::group_end(text, i) {
                    i = skip_external_prefix_end(text, end_bracket);
                } else {
                    i += 1;
                }
                continue;
            }
            _ => {}
        }

        let boundary = match text[..i].chars().next_back() {
            None => true,
            Some(ch) => !ch.is_alphanumeric() && ch != '_' && ch != '.' && ch != '$',
        };
        if !boundary {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }

        if let Some(prefix) = parse_sheet_prefix(text, i) {
            let body_start = i + prefix.len;
            if prefix.external {
                i = parse_ref_unit(text, body_start, None).map_or(body_start, |u| u.end());
                continue;
            }
            let head_sheet = prefix
                .quoted_whole
                .as_deref()
                .or_else(|| prefix.end.is_none().then_some(prefix.start.as_str()));
            let unit = parse_ref_unit(text, body_start, head_sheet);
            let site = RefSite {
                start: i,
                prefix_len: prefix.len,
                sheet: Some(prefix.start),
                end_sheet: prefix.end,
                quoted_whole: prefix.quoted_whole,
                unit,
            };
            let site_end = site.end();
            if let Some(replacement) = replace(&site) {
                let buf = out.get_or_insert_with(|| String::with_capacity(text.len()));
                buf.push_str(&text[copied..site.start]);
                buf.push_str(&replacement);
                copied = site_end;
            }
            i = site_end;
            continue;
        }

        let mut cur = i;
        let is_unprefixed = bytes[cur] == b'$' || bytes[cur].is_ascii_alphanumeric();
        if is_unprefixed {
            if let Some(unit) = parse_ref_unit(text, i, None) {
                let site = RefSite {
                    start: i,
                    prefix_len: 0,
                    sheet: None,
                    end_sheet: None,
                    quoted_whole: None,
                    unit: Some(unit),
                };
                let site_end = site.end();
                if let Some(replacement) = replace(&site) {
                    let buf = out.get_or_insert_with(|| String::with_capacity(text.len()));
                    buf.push_str(&text[copied..site.start]);
                    buf.push_str(&replacement);
                    copied = site_end;
                }
                i = site_end;
                continue;
            }
            cur += 1;
            while cur < len && is_ident_byte(bytes[cur]) {
                cur += 1;
            }
            i = cur;
            continue;
        }

        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }

    if let Some(mut buf) = out {
        buf.push_str(&text[copied..]);
        Some(buf)
    } else {
        None
    }
}

/// Rewrites references inside `text` targeting `target_sheet` (interpreted relative to
/// `own_sheet`) under `edit`. Returns `None` if no reference changed.
pub fn rewrite_formula_refs(
    text: &str,
    own_sheet: &str,
    target_sheet: &str,
    edit: &AxisEdit,
    collapse: bool,
) -> Option<String> {
    let sheet_matches = |name: &str| {
        if name.is_ascii() && target_sheet.is_ascii() {
            name.eq_ignore_ascii_case(target_sheet)
        } else {
            name.to_lowercase() == target_sheet.to_lowercase()
        }
    };
    scan_refs(text, |site| {
        let mut unit = site.unit.clone()?;
        let points_to_target = if let Some(whole) = site.quoted_whole.as_deref() {
            sheet_matches(whole)
        } else if let Some(s) = site.sheet.as_deref() {
            site.end_sheet.is_none() && sheet_matches(s)
        } else {
            sheet_matches(own_sheet)
        };
        if !points_to_target {
            return None;
        }
        match shift_ref_unit(&mut unit, edit, collapse) {
            ShiftOutcome::Unchanged => None,
            ShiftOutcome::InvalidRef => Some("#REF!".to_string()),
            ShiftOutcome::Updated => {
                let mut out = String::with_capacity(site.end() - site.start + 4);
                out.push_str(&text[site.start..site.unit_start()]);
                unit.write_to(text, &mut out);
                Some(out)
            }
        }
    })
}
