//! Clean-room CommonMark 0.31.2 inline syntax helpers: flanking rules, code-span
//! normalization, known inline HTML tags, autolinks, and bounded link destinations.

pub(super) const MAX_INLINE_LINK_SCAN_BYTES: usize = 8_192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InlineTag {
    Bold,
    Italic,
    Underline,
    Strike,
    Sup,
    Sub,
    Mark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AngleTagAction {
    Open(InlineTag),
    Close(InlineTag),
    HardBreak,
}

#[inline]
pub(super) fn is_cm_ascii_punct(b: u8) -> bool {
    matches!(
        b,
        b'!'..=b'/' | b':'..=b'@' | b'['..=b'`' | b'{'..=b'~'
    )
}

#[inline]
pub(super) fn is_cm_punctuation(c: char) -> bool {
    if c.is_ascii() {
        return is_cm_ascii_punct(c as u8);
    }
    matches!(
        c,
        '\u{00A1}'..='\u{00BF}'
            | '\u{00D7}'
            | '\u{00F7}'
            | '\u{02B0}'..='\u{036F}'
            | '\u{2000}'..='\u{206F}'
            | '\u{20A0}'..='\u{20CF}'
            | '\u{2E00}'..='\u{2E7F}'
            | '\u{3000}'..='\u{303F}'
            | '\u{FE10}'..='\u{FE1F}'
            | '\u{FE30}'..='\u{FE6F}'
            | '\u{FF01}'..='\u{FF0F}'
            | '\u{FF1A}'..='\u{FF20}'
            | '\u{FF3B}'..='\u{FF40}'
            | '\u{FF5B}'..='\u{FF65}'
    )
}

#[inline]
pub(super) fn prev_char_before(src: &str, pos: usize) -> char {
    if pos == 0 {
        return ' ';
    }
    src[..pos].chars().next_back().unwrap_or(' ')
}

#[inline]
pub(super) fn next_char_from(src: &str, pos: usize) -> char {
    if pos >= src.len() {
        return ' ';
    }
    src[pos..].chars().next().unwrap_or(' ')
}

#[inline]
pub(super) fn flanking(before: char, after: char) -> (bool, bool) {
    let left = !after.is_whitespace()
        && (!is_cm_punctuation(after) || before.is_whitespace() || is_cm_punctuation(before));
    let right = !before.is_whitespace()
        && (!is_cm_punctuation(before) || after.is_whitespace() || is_cm_punctuation(after));
    (left, right)
}

pub(super) fn normalize_code_span(raw: &str) -> String {
    let mut s = raw.replace('\n', " ");
    if s.len() >= 2 && s.starts_with(' ') && s.ends_with(' ') && s.bytes().any(|b| b != b' ') {
        s.pop();
        s.remove(0);
    }
    s
}

pub(super) fn parse_known_inline_html_tag(inner: &str) -> Option<AngleTagAction> {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(closing) = trimmed.strip_prefix('/') {
        let name = closing.trim();
        let tag = match_inline_tag_name(name)?;
        return Some(AngleTagAction::Close(tag));
    }
    let self_closing = trimmed.trim_end_matches('/').trim();
    if self_closing.eq_ignore_ascii_case("br") {
        return Some(AngleTagAction::HardBreak);
    }
    if trimmed.contains('/') {
        return None;
    }
    let tag = match_inline_tag_name(trimmed)?;
    Some(AngleTagAction::Open(tag))
}

#[inline]
fn match_inline_tag_name(name: &str) -> Option<InlineTag> {
    if name.eq_ignore_ascii_case("b") || name.eq_ignore_ascii_case("strong") {
        Some(InlineTag::Bold)
    } else if name.eq_ignore_ascii_case("i") || name.eq_ignore_ascii_case("em") {
        Some(InlineTag::Italic)
    } else if name.eq_ignore_ascii_case("u") {
        Some(InlineTag::Underline)
    } else if name.eq_ignore_ascii_case("s") || name.eq_ignore_ascii_case("del") {
        Some(InlineTag::Strike)
    } else if name.eq_ignore_ascii_case("sup") {
        Some(InlineTag::Sup)
    } else if name.eq_ignore_ascii_case("sub") {
        Some(InlineTag::Sub)
    } else if name.eq_ignore_ascii_case("mark") {
        Some(InlineTag::Mark)
    } else {
        None
    }
}

pub(super) fn is_uri_autolink(inner: &str) -> bool {
    let Some(colon) = inner.find(':') else {
        return false;
    };
    let scheme = &inner[..colon];
    if !(2..=32).contains(&scheme.len()) {
        return false;
    }
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return false;
    }
    !inner[colon + 1..]
        .chars()
        .any(|c| c.is_ascii_whitespace() || c.is_ascii_control() || c == '<' || c == '>')
}

pub(super) fn is_email_autolink(inner: &str) -> bool {
    let Some((local, domain)) = inner.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return false;
    }
    let local_ok = local
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~.-".contains(&b));
    if !local_ok {
        return false;
    }
    let mut labels = domain.split('.');
    let mut count = 0usize;
    for label in &mut labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b'-' == b)
        {
            return false;
        }
        count += 1;
    }
    count >= 2
}

/// Parses `(destination)` or `(destination "title")` immediately following `]`.
pub(super) fn parse_inline_link_dest(after_bracket: &str) -> Option<(String, usize)> {
    let rest = after_bracket.strip_prefix('(')?;
    let bytes = rest.as_bytes();
    let limit = bytes.len().min(MAX_INLINE_LINK_SCAN_BYTES);
    let mut i = 0usize;
    while i < limit && matches!(bytes[i], b' ' | b'\t' | b'\n') {
        i += 1;
    }
    if i >= limit {
        return None;
    }

    let dest = if bytes[i] == b'<' {
        i += 1;
        let d_start = i;
        while i < limit && bytes[i] != b'>' {
            if bytes[i] == b'\\' && i + 1 < limit && is_cm_ascii_punct(bytes[i + 1]) {
                i += 2;
            } else if bytes[i] == b'<' || bytes[i] == b'\n' {
                return None;
            } else {
                i += 1;
            }
        }
        if i >= limit || bytes[i] != b'>' {
            return None;
        }
        let d = &rest[d_start..i];
        i += 1;
        d.to_string()
    } else {
        let d_start = i;
        let mut paren_depth = 0usize;
        while i < limit {
            let b = bytes[i];
            if b == b'\\' && i + 1 < limit && is_cm_ascii_punct(bytes[i + 1]) {
                i += 2;
            } else if b == b'(' {
                paren_depth += 1;
                if paren_depth > 32 {
                    return None;
                }
                i += 1;
            } else if b == b')' {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                i += 1;
            } else if b.is_ascii_whitespace() || b.is_ascii_control() {
                break;
            } else {
                i += 1;
            }
        }
        if i >= limit && bytes.get(i).copied() != Some(b')') {
            return None;
        }
        rest[d_start..i].to_string()
    };

    let ws_before = i;
    while i < limit && matches!(bytes[i], b' ' | b'\t' | b'\n') {
        i += 1;
    }
    if i > ws_before && i < limit && matches!(bytes[i], b'"' | b'\'' | b'(') {
        let close_ch = if bytes[i] == b'(' { b')' } else { bytes[i] };
        i += 1;
        while i < limit && bytes[i] != close_ch {
            if bytes[i] == b'\\' && i + 1 < limit && is_cm_ascii_punct(bytes[i + 1]) {
                i += 2;
            } else {
                i += 1;
            }
        }
        if i >= limit || bytes[i] != close_ch {
            return None;
        }
        i += 1;
        while i < limit && matches!(bytes[i], b' ' | b'\t' | b'\n') {
            i += 1;
        }
    }

    if i < bytes.len() && bytes[i] == b')' {
        Some((dest, 1 + i + 1))
    } else {
        None
    }
}
