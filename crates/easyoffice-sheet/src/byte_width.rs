//! East Asian double-byte character set (DBCS) byte-width and width-conversion utilities
//! for `LENB`, `LEFTB`, `MIDB`, `RIGHTB`, `FINDB`, `SEARCHB`, `REPLACEB`, `ASC`, `DBCS`, and `JIS`.

/// Halfwidth Katakana and CJK punctuation mapping for `U+FF61..=U+FF9F` (JIS X 0201).
const HALF_KANA_TO_FULL: [char; 63] = [
    '。', '「', '」', '、', '・', 'ヲ', 'ァ', 'ィ', 'ゥ', 'ェ', 'ォ', 'ャ', 'ュ', 'ョ', 'ッ', 'ー',
    'ア', 'イ', 'ウ', 'エ', 'オ', 'カ', 'キ', 'ク', 'ケ', 'コ', 'サ', 'シ', 'ス', 'セ', 'ソ', 'タ',
    'チ', 'ツ', 'テ', 'ト', 'ナ', 'ニ', 'ヌ', 'ネ', 'ノ', 'ハ', 'ヒ', 'フ', 'ヘ', 'ホ', 'マ', 'ミ',
    'ム', 'メ', 'モ', 'ヤ', 'ユ', 'ヨ', 'ラ', 'リ', 'ル', 'レ', 'ロ', 'ワ', 'ン', '゛', '゜',
];

/// Display byte width of a single Unicode scalar value under DBCS rules:
/// ASCII (`U+0000..=U+007F`), halfwidth JIS X 0201 / Hangul Jamo / forms (`U+FF61..=U+FFDC`,
/// `U+FFE8..=U+FFEE`) occupy 1 byte; all other wide/non-ASCII characters occupy 2 bytes.
#[inline]
pub(crate) const fn char_bytes(c: char) -> usize {
    let cp = c as u32;
    if cp <= 0x007F || (cp >= 0xFF61 && cp <= 0xFFDC) || (cp >= 0xFFE8 && cp <= 0xFFEE) {
        1
    } else {
        2
    }
}

/// Total DBCS byte length of `s`.
#[inline]
pub(crate) fn text_bytes(s: &str) -> usize {
    if s.is_ascii() {
        return s.len();
    }
    s.chars().map(char_bytes).sum()
}

/// Extracts characters whose full DBCS byte span `[start, end)` fits completely inside
/// `[from, to)` (`start >= from && end <= to`). Whole-byte boundary truncation matches
/// OpenFormula 1.3 `*B` semantics without splitting multi-byte glyphs.
pub(crate) fn slice_bytes(s: &str, from: usize, to: usize) -> String {
    if from >= to || s.is_empty() {
        return String::new();
    }
    if s.is_ascii() {
        let lo = from.min(s.len());
        let hi = to.min(s.len());
        return if lo < hi {
            s[lo..hi].to_string()
        } else {
            String::new()
        };
    }
    let mut out = String::with_capacity(to.saturating_sub(from).min(s.len()));
    let mut pos = 0usize;
    for ch in s.chars() {
        let w = char_bytes(ch);
        let next = pos.saturating_add(w);
        if pos >= from && next <= to {
            out.push(ch);
        }
        pos = next;
        if pos >= to {
            break;
        }
    }
    out
}

/// Finds the 1-based DBCS byte offset of the first character starting at or after 0-based
/// DBCS offset `from`, along with the slice starting from that character.
pub(crate) fn tail_from_byte_offset(s: &str, from: usize) -> Option<(usize, &str)> {
    if s.is_empty() {
        return (from == 0).then_some((0, ""));
    }
    if s.is_ascii() {
        return (from < s.len()).then(|| (from, &s[from..]));
    }
    let mut dbcs_pos = 0usize;
    for (utf8_idx, ch) in s.char_indices() {
        if dbcs_pos >= from {
            return Some((dbcs_pos, &s[utf8_idx..]));
        }
        dbcs_pos = dbcs_pos.saturating_add(char_bytes(ch));
    }
    None
}

#[inline]
const fn voiced_katakana(base: char) -> Option<char> {
    match base {
        'カ' => Some('ガ'),
        'キ' => Some('ギ'),
        'ク' => Some('グ'),
        'ケ' => Some('ゲ'),
        'コ' => Some('ゴ'),
        'サ' => Some('ザ'),
        'シ' => Some('ジ'),
        'ス' => Some('ズ'),
        'セ' => Some('ゼ'),
        'ソ' => Some('ゾ'),
        'タ' => Some('ダ'),
        'チ' => Some('ヂ'),
        'ツ' => Some('ヅ'),
        'テ' => Some('デ'),
        'ト' => Some('ド'),
        'ハ' => Some('バ'),
        'ヒ' => Some('ビ'),
        'フ' => Some('ブ'),
        'ヘ' => Some('ベ'),
        'ホ' => Some('ボ'),
        'ウ' => Some('ヴ'),
        'ワ' => Some('ヷ'),
        'ヲ' => Some('ヺ'),
        _ => None,
    }
}

#[inline]
const fn semivoiced_katakana(base: char) -> Option<char> {
    match base {
        'ハ' => Some('パ'),
        'ヒ' => Some('ピ'),
        'フ' => Some('プ'),
        'ヘ' => Some('ペ'),
        'ホ' => Some('ポ'),
        _ => None,
    }
}

/// Converts fullwidth ASCII, symbols, spaces, and Katakana to halfwidth (`ASC`).
pub(crate) fn to_half_width(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{3000}' => out.push(' '),
            '\u{FF01}'..='\u{FF5E}' => {
                if let Some(ascii) = char::from_u32((ch as u32) - 0xFEE0) {
                    out.push(ascii);
                }
            }
            '\u{FFE0}' => out.push('¢'),
            '\u{FFE1}' => out.push('£'),
            '\u{FFE2}' => out.push('¬'),
            '\u{FFE3}' => out.push('¯'),
            '\u{FFE4}' => out.push('¦'),
            '\u{FFE5}' => out.push('¥'),
            '\u{FFE6}' => out.push('₩'),
            '。' => out.push('｡'),
            '「' => out.push('｢'),
            '」' => out.push('｣'),
            '、' => out.push('､'),
            '・' => out.push('･'),
            'ー' => out.push('ｰ'),
            '゛' => out.push('ﾞ'),
            '゜' => out.push('ﾟ'),
            'ヴ' => out.push_str("ｳﾞ"),
            'ヷ' => out.push_str("ﾜﾞ"),
            'ヺ' => out.push_str("ｦﾞ"),
            _ => {
                if let Some(hw) = full_katakana_to_half(ch) {
                    out.push_str(hw);
                } else {
                    out.push(ch);
                }
            }
        }
    }
    out
}

#[inline]
const fn full_katakana_to_half(ch: char) -> Option<&'static str> {
    match ch {
        'ヲ' => Some("ｦ"),
        'ァ' => Some("ｧ"),
        'ィ' => Some("ｨ"),
        'ゥ' => Some("ｩ"),
        'ェ' => Some("ｪ"),
        'ォ' => Some("ｫ"),
        'ャ' => Some("ｬ"),
        'ュ' => Some("ｭ"),
        'ョ' => Some("ｮ"),
        'ッ' => Some("ｯ"),
        'ア' => Some("ｱ"),
        'イ' => Some("ｲ"),
        'ウ' => Some("ｳ"),
        'エ' => Some("ｴ"),
        'オ' => Some("ｵ"),
        'カ' => Some("ｶ"),
        'ガ' => Some("ｶﾞ"),
        'キ' => Some("ｷ"),
        'ギ' => Some("ｷﾞ"),
        'ク' => Some("ｸ"),
        'グ' => Some("ｸﾞ"),
        'ケ' => Some("ｹ"),
        'ゲ' => Some("ｹﾞ"),
        'コ' => Some("ｺ"),
        'ゴ' => Some("ｺﾞ"),
        'サ' => Some("ｻ"),
        'ザ' => Some("ｻﾞ"),
        'シ' => Some("ｼ"),
        'ジ' => Some("ｼﾞ"),
        'ス' => Some("ｽ"),
        'ズ' => Some("ｽﾞ"),
        'セ' => Some("ｾ"),
        'ゼ' => Some("ｾﾞ"),
        'ソ' => Some("ｿ"),
        'ゾ' => Some("ｿﾞ"),
        'タ' => Some("ﾀ"),
        'ダ' => Some("ﾀﾞ"),
        'チ' => Some("ﾁ"),
        'ヂ' => Some("ﾁﾞ"),
        'ツ' => Some("ﾂ"),
        'ヅ' => Some("ﾂﾞ"),
        'テ' => Some("ﾃ"),
        'デ' => Some("ﾃﾞ"),
        'ト' => Some("ﾄ"),
        'ド' => Some("ﾄﾞ"),
        'ナ' => Some("ﾅ"),
        'ニ' => Some("ﾆ"),
        'ヌ' => Some("ﾇ"),
        'ネ' => Some("ﾈ"),
        'ノ' => Some("ﾉ"),
        'ハ' => Some("ﾊ"),
        'バ' => Some("ﾊﾞ"),
        'パ' => Some("ﾊﾟ"),
        'ヒ' => Some("ﾋ"),
        'ビ' => Some("ﾋﾞ"),
        'ピ' => Some("ﾋﾟ"),
        'フ' => Some("ﾌ"),
        'ブ' => Some("ﾌﾞ"),
        'プ' => Some("ﾌﾟ"),
        'ヘ' => Some("ﾍ"),
        'ベ' => Some("ﾍﾞ"),
        'ペ' => Some("ﾍﾟ"),
        'ホ' => Some("ﾎ"),
        'ボ' => Some("ﾎﾞ"),
        'ポ' => Some("ﾎﾟ"),
        'マ' => Some("ﾏ"),
        'ミ' => Some("ﾐ"),
        'ム' => Some("ﾑ"),
        'メ' => Some("ﾒ"),
        'モ' => Some("ﾓ"),
        'ヤ' => Some("ﾔ"),
        'ユ' => Some("ﾕ"),
        'ヨ' => Some("ﾖ"),
        'ラ' => Some("ﾗ"),
        'リ' => Some("ﾘ"),
        'ル' => Some("ﾙ"),
        'レ' => Some("ﾚ"),
        'ロ' => Some("ﾛ"),
        'ワ' => Some("ﾜ"),
        'ン' => Some("ﾝ"),
        _ => None,
    }
}

/// Converts halfwidth ASCII, symbols, spaces, and JIS X 0201 Katakana (combining dakuten /
/// handakuten) to fullwidth (`DBCS`, `JIS`).
pub(crate) fn to_full_width(s: &str) -> String {
    let mut out = String::with_capacity(s.len().saturating_mul(2));
    let mut iter = s.chars().peekable();
    while let Some(ch) = iter.next() {
        match ch {
            ' ' => out.push('\u{3000}'),
            '!'..='~' => {
                if let Some(fw) = char::from_u32((ch as u32) + 0xFEE0) {
                    out.push(fw);
                }
            }
            '¢' => out.push('\u{FFE0}'),
            '£' => out.push('\u{FFE1}'),
            '¬' => out.push('\u{FFE2}'),
            '¯' => out.push('\u{FFE3}'),
            '¦' => out.push('\u{FFE4}'),
            '¥' => out.push('\u{FFE5}'),
            '₩' => out.push('\u{FFE6}'),
            '\u{FF61}'..='\u{FF9F}' => {
                let mapped = HALF_KANA_TO_FULL[(ch as u32 - 0xFF61) as usize];
                let combined = match iter.peek().copied() {
                    Some('ﾞ') => voiced_katakana(mapped),
                    Some('ﾟ') => semivoiced_katakana(mapped),
                    _ => None,
                };
                if let Some(composed) = combined {
                    iter.next();
                    out.push(composed);
                } else {
                    out.push(mapped);
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbcs_widths_slice_and_kana_roundtrip() {
        assert_eq!(text_bytes("A가B"), 4);
        assert_eq!(text_bytes("ｶﾞ"), 2);
        assert_eq!(slice_bytes("A가B", 0, 3), "A가");
        assert_eq!(slice_bytes("A가B", 1, 3), "가");
        assert_eq!(slice_bytes("A가B", 0, 2), "A");
        assert_eq!(to_full_width("ｶﾞﾊﾟ 12₩"), "ガパ\u{3000}１２￦");
        assert_eq!(to_half_width("ガパ\u{3000}１２￦"), "ｶﾞﾊﾟ 12₩");
        assert_eq!(to_half_width("ＡＢＣ"), "ABC");
    }
}
