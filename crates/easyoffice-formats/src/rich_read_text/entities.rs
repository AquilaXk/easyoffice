//! CommonMark 0.31.2 character entity and numeric character reference decoder.
//!
//! Covers numeric decimal (`&#123;`), hexadecimal (`&#x7B;`), and a static sorted table of
//! HTML5 named entities via binary search (`O(log E)` per candidate, zero heap allocations).

const NAMED_ENTITIES: &[(&str, &str)] = &[
    ("Alpha", "\u{0391}"),
    ("Beta", "\u{0392}"),
    ("Dagger", "\u{2021}"),
    ("Delta", "\u{0394}"),
    ("Epsilon", "\u{0395}"),
    ("Eta", "\u{0397}"),
    ("Gamma", "\u{0393}"),
    ("Iota", "\u{0399}"),
    ("Kappa", "\u{039A}"),
    ("Lambda", "\u{039B}"),
    ("Mu", "\u{039C}"),
    ("Nu", "\u{039D}"),
    ("Omega", "\u{03A9}"),
    ("Omicron", "\u{039F}"),
    ("Phi", "\u{03A6}"),
    ("Pi", "\u{03A0}"),
    ("Prime", "\u{2033}"),
    ("Psi", "\u{03A8}"),
    ("Rho", "\u{03A1}"),
    ("Sigma", "\u{03A3}"),
    ("Tau", "\u{03A4}"),
    ("Theta", "\u{0398}"),
    ("Upsilon", "\u{03A5}"),
    ("Xi", "\u{039E}"),
    ("Zeta", "\u{0396}"),
    ("acute", "\u{00B4}"),
    ("alpha", "\u{03B1}"),
    ("amp", "&"),
    ("apos", "'"),
    ("asymp", "\u{2248}"),
    ("beta", "\u{03B2}"),
    ("brvbar", "\u{00A6}"),
    ("bull", "\u{2022}"),
    ("cedil", "\u{00B8}"),
    ("cent", "\u{00A2}"),
    ("copy", "\u{00A9}"),
    ("curren", "\u{00A4}"),
    ("dagger", "\u{2020}"),
    ("darr", "\u{2193}"),
    ("deg", "\u{00B0}"),
    ("delta", "\u{03B4}"),
    ("divide", "\u{00F7}"),
    ("empty", "\u{2205}"),
    ("emsp", "\u{2003}"),
    ("ensp", "\u{2002}"),
    ("epsilon", "\u{03B5}"),
    ("equiv", "\u{2261}"),
    ("eta", "\u{03B7}"),
    ("euro", "\u{20AC}"),
    ("exist", "\u{2203}"),
    ("forall", "\u{2200}"),
    ("frac12", "\u{00BD}"),
    ("frac14", "\u{00BC}"),
    ("frac34", "\u{00BE}"),
    ("gamma", "\u{03B3}"),
    ("ge", "\u{2265}"),
    ("gt", ">"),
    ("hArr", "\u{21D4}"),
    ("harr", "\u{2194}"),
    ("hellip", "\u{2026}"),
    ("iexcl", "\u{00A1}"),
    ("infin", "\u{221E}"),
    ("iota", "\u{03B9}"),
    ("iquest", "\u{00BF}"),
    ("isin", "\u{2208}"),
    ("kappa", "\u{03BA}"),
    ("lArr", "\u{21D0}"),
    ("lambda", "\u{03BB}"),
    ("laquo", "\u{00AB}"),
    ("larr", "\u{2190}"),
    ("ldquo", "\u{201C}"),
    ("le", "\u{2264}"),
    ("lrm", "\u{200E}"),
    ("lsquo", "\u{2018}"),
    ("lt", "<"),
    ("macr", "\u{00AF}"),
    ("mdash", "\u{2014}"),
    ("micro", "\u{00B5}"),
    ("middot", "\u{00B7}"),
    ("minus", "\u{2212}"),
    ("mu", "\u{03BC}"),
    ("nabla", "\u{2207}"),
    ("nbsp", "\u{00A0}"),
    ("ndash", "\u{2013}"),
    ("ne", "\u{2260}"),
    ("not", "\u{00AC}"),
    ("notin", "\u{2209}"),
    ("nsub", "\u{2284}"),
    ("nu", "\u{03BD}"),
    ("omega", "\u{03C9}"),
    ("omicron", "\u{03BF}"),
    ("oplus", "\u{2295}"),
    ("ordf", "\u{00AA}"),
    ("ordm", "\u{00BA}"),
    ("otimes", "\u{2297}"),
    ("para", "\u{00B6}"),
    ("part", "\u{2202}"),
    ("permil", "\u{2030}"),
    ("perp", "\u{22A5}"),
    ("phi", "\u{03C6}"),
    ("pi", "\u{03C0}"),
    ("plusmn", "\u{00B1}"),
    ("pound", "\u{00A3}"),
    ("prime", "\u{2032}"),
    ("prod", "\u{220F}"),
    ("psi", "\u{03C8}"),
    ("quot", "\""),
    ("rArr", "\u{21D2}"),
    ("radic", "\u{221A}"),
    ("raquo", "\u{00BB}"),
    ("rarr", "\u{2192}"),
    ("rdquo", "\u{201D}"),
    ("reg", "\u{00AE}"),
    ("rho", "\u{03C1}"),
    ("rlm", "\u{200F}"),
    ("rsquo", "\u{2019}"),
    ("sdot", "\u{22C5}"),
    ("sect", "\u{00A7}"),
    ("shy", "\u{00AD}"),
    ("sigma", "\u{03C3}"),
    ("sub", "\u{2282}"),
    ("sube", "\u{2286}"),
    ("sum", "\u{2211}"),
    ("sup", "\u{2283}"),
    ("sup1", "\u{00B9}"),
    ("sup2", "\u{00B2}"),
    ("sup3", "\u{00B3}"),
    ("supe", "\u{2287}"),
    ("tau", "\u{03C4}"),
    ("theta", "\u{03B8}"),
    ("thinsp", "\u{2009}"),
    ("times", "\u{00D7}"),
    ("trade", "\u{2122}"),
    ("uarr", "\u{2191}"),
    ("uml", "\u{00A8}"),
    ("upsilon", "\u{03C5}"),
    ("xi", "\u{03BE}"),
    ("yen", "\u{00A5}"),
    ("zeta", "\u{03B6}"),
    ("zwj", "\u{200D}"),
    ("zwnj", "\u{200C}"),
];

/// Decodes an ASCII character entity or numeric reference at the start of `src` (`src.starts_with('&')`).
/// Returns `(decoded_str, bytes_consumed)` or `None` when not a valid CommonMark entity.
pub(super) fn decode_entity_str_at(src: &str) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if bytes.first() != Some(&b'&') {
        return None;
    }
    let max_end = bytes.len().min(36);
    let semi = (1..max_end).find(|&k| bytes[k] == b';')?;
    let body = &bytes[1..semi];
    if body.is_empty() || !body.iter().all(|b| b.is_ascii()) {
        return None;
    }
    let consumed = semi + 1;
    if body[0] == b'#' {
        if body.len() < 2 {
            return None;
        }
        let code = if body[1] == b'x' || body[1] == b'X' {
            let digits = &body[2..];
            if digits.is_empty()
                || digits.len() > 6
                || !digits.iter().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            let s = std::str::from_utf8(digits).ok()?;
            u32::from_str_radix(s, 16).ok()?
        } else {
            let digits = &body[1..];
            if digits.len() > 7 || !digits.iter().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let s = std::str::from_utf8(digits).ok()?;
            s.parse::<u32>().ok()?
        };
        let ch = if code == 0 {
            '\u{FFFD}'
        } else {
            char::from_u32(code).unwrap_or('\u{FFFD}')
        };
        return Some((ch.to_string(), consumed));
    }
    if body.len() < 2
        || body.len() > 32
        || !body[0].is_ascii_alphabetic()
        || !body.iter().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    let name = std::str::from_utf8(body).ok()?;
    let idx = NAMED_ENTITIES
        .binary_search_by_key(&name, |&(k, _)| k)
        .ok()?;
    Some((NAMED_ENTITIES[idx].1.to_string(), consumed))
}

/// Decodes a character entity or numeric reference starting at `chars[pos] == '&'`.
/// Returns `(decoded_str, chars_consumed)` or `None` when not a valid reference.
pub(super) fn decode_entity_at(chars: &[char], pos: usize) -> Option<(String, usize)> {
    if chars.get(pos) != Some(&'&') {
        return None;
    }
    let max_end = (pos + 35).min(chars.len());
    let semi = (pos + 1..max_end).find(|&k| chars[k] == ';')?;
    let body = &chars[pos + 1..semi];
    if body.is_empty() {
        return None;
    }
    let consumed = semi - pos + 1;
    if body[0] == '#' {
        if body.len() < 2 {
            return None;
        }
        let code = if body[1] == 'x' || body[1] == 'X' {
            let digits = &body[2..];
            if digits.is_empty()
                || digits.len() > 6
                || !digits.iter().all(|c| c.is_ascii_hexdigit())
            {
                return None;
            }
            let mut val = 0u32;
            for &d in digits {
                val = val * 16 + d.to_digit(16)?;
            }
            val
        } else {
            let digits = &body[1..];
            if digits.len() > 7 || !digits.iter().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let mut val = 0u32;
            for &d in digits {
                val = val * 10 + d.to_digit(10)?;
            }
            val
        };
        let ch = if code == 0 {
            '\u{FFFD}'
        } else {
            char::from_u32(code).unwrap_or('\u{FFFD}')
        };
        return Some((ch.to_string(), consumed));
    }
    if body.len() < 2
        || body.len() > 32
        || !body[0].is_ascii_alphabetic()
        || !body.iter().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    let mut name_buf = [0u8; 32];
    for (idx, &ch) in body.iter().enumerate() {
        name_buf[idx] = ch as u8;
    }
    let name = std::str::from_utf8(&name_buf[..body.len()]).ok()?;
    let idx = NAMED_ENTITIES
        .binary_search_by_key(&name, |&(k, _)| k)
        .ok()?;
    Some((NAMED_ENTITIES[idx].1.to_string(), consumed))
}

/// Unescapes CommonMark backslash escapes and HTML entities in link destinations and titles.
pub(super) fn unescape_link_text(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            out.push(chars[i + 1]);
            i += 2;
        } else if chars[i] == '&' {
            if let Some((decoded, len)) = decode_entity_at(&chars, i) {
                out.push_str(&decoded);
                i += len;
            } else {
                out.push('&');
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_entity_table_is_strictly_sorted() {
        assert!(NAMED_ENTITIES.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn numeric_and_named_entities_follow_commonmark_rules() {
        let decode = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            decode_entity_at(&chars, 0)
        };
        assert_eq!(decode("&amp;"), Some(("&".to_string(), 5)));
        assert_eq!(decode("&mdash;"), Some(("\u{2014}".to_string(), 7)));
        assert_eq!(decode("&#65;"), Some(("A".to_string(), 5)));
        assert_eq!(decode("&#x1F600;"), Some(("\u{1F600}".to_string(), 9)));
        assert_eq!(decode("&#0;"), Some(("\u{FFFD}".to_string(), 4)));
        assert_eq!(decode("&#xD800;"), Some(("\u{FFFD}".to_string(), 8)));
        assert_eq!(decode("&#9999999;"), Some(("\u{FFFD}".to_string(), 10)));
        assert_eq!(decode("&#12345678;"), None);
        assert_eq!(decode("&unknown;"), None);
    }
}
