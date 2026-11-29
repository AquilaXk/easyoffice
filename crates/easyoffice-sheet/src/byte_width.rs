//! Byte widths and full-width/half-width conversions for DBCS text functions (`LENB`, `LEFTB`,
//! `MIDB`, `RIGHTB`, `FINDB`, `SEARCHB`, `REPLACEB`, `ASC`, `DBCS`, `JIS`).
//!
//! Assigns 2 bytes to Hangul, Han, Hiragana, Katakana, and full-width forms (`WIDE_RANGES` and
//! `SUPPLEMENTARY_RANGES`) and 1 byte to all other scalar values via a packed compile-time
//! `[u64; 1024]` BMP bitset and an O(1) const katakana reverse LUT.

/// Inclusive code point ranges below U+10000 that count 2 bytes.
const WIDE_RANGES: [(u32, u32); 15] = [
    (0x1100, 0x11FF), // Hangul Jamo
    (0x2E80, 0x2FDF), // CJK radicals, Kangxi radicals
    (0x3000, 0x303E), // CJK symbols and punctuation
    (0x3040, 0x30FF), // Hiragana, Katakana
    (0x3130, 0x318F), // Hangul compatibility Jamo
    (0x31F0, 0x31FF), // Katakana phonetic extensions
    (0x3200, 0x33FF), // enclosed CJK letters, CJK compatibility
    (0x3400, 0x4DBF), // CJK unified ideographs extension A
    (0x4E00, 0x9FFF), // CJK unified ideographs
    (0xA960, 0xA97F), // Hangul Jamo extended A
    (0xAC00, 0xD7A3), // Hangul syllables
    (0xD7B0, 0xD7FF), // Hangul Jamo extended B
    (0xF900, 0xFAFF), // CJK compatibility ideographs
    (0xFF01, 0xFF60), // full-width forms
    (0xFFE0, 0xFFE6), // full-width symbols
];

/// Inclusive ranges above U+FFFF that count 2 bytes (ideograph extensions B to G).
const SUPPLEMENTARY_RANGES: [(u32, u32); 2] = [(0x2_0000, 0x2_FA1F), (0x3_0000, 0x3_134F)];

/// One bit per code point below U+10000, set for the 2-byte ranges for single-load lookup.
static BMP_WIDE: [u64; 1024] = bmp_wide_bits();

const fn bmp_wide_bits() -> [u64; 1024] {
    let mut bits = [0u64; 1024];
    let mut r = 0;
    while r < WIDE_RANGES.len() {
        let (mut cp, last) = WIDE_RANGES[r];
        while cp <= last {
            bits[(cp >> 6) as usize] |= 1 << (cp & 63);
            cp += 1;
        }
        r += 1;
    }
    bits
}

/// Byte width of one Unicode scalar: 2 for East Asian wide ranges, else 1.
#[inline]
pub(crate) fn char_bytes(c: char) -> usize {
    let cp = c as u32;
    if cp < 0x1100 {
        1
    } else if cp < 0x1_0000 {
        1 + ((BMP_WIDE[(cp >> 6) as usize] >> (cp & 63)) & 1) as usize
    } else {
        1 + usize::from(
            SUPPLEMENTARY_RANGES
                .iter()
                .any(|&(lo, hi)| (lo..=hi).contains(&cp)),
        )
    }
}

/// DBCS byte length of `s` (`LENB`).
pub(crate) fn text_bytes(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.chars().map(char_bytes).sum()
    }
}

/// Characters lying inside DBCS byte span `[from, to)` of `s`. Any 2-byte character split on a
/// span boundary turns into `' '` so the output width matches `to - from`.
pub(crate) fn slice_bytes(s: &str, from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut at = 0usize;
    for c in s.chars() {
        let (start, end) = (at, at + char_bytes(c));
        at = end;
        if end <= from {
            continue;
        }
        if start >= to {
            break;
        }
        out.push(if start >= from && end <= to { c } else { ' ' });
    }
    out
}

/// Half-width katakana U+FF61..=U+FF9F mapped to full-width equivalents.
const HALF_KANA_FULL: [char; 63] = [
    '\u{3002}', '\u{300C}', '\u{300D}', '\u{3001}', '\u{30FB}', '\u{30F2}', '\u{30A1}', '\u{30A3}',
    '\u{30A5}', '\u{30A7}', '\u{30A9}', '\u{30E3}', '\u{30E5}', '\u{30E7}', '\u{30C3}', '\u{30FC}',
    '\u{30A2}', '\u{30A4}', '\u{30A6}', '\u{30A8}', '\u{30AA}', '\u{30AB}', '\u{30AD}', '\u{30AF}',
    '\u{30B1}', '\u{30B3}', '\u{30B5}', '\u{30B7}', '\u{30B9}', '\u{30BB}', '\u{30BD}', '\u{30BF}',
    '\u{30C1}', '\u{30C4}', '\u{30C6}', '\u{30C8}', '\u{30CA}', '\u{30CB}', '\u{30CC}', '\u{30CD}',
    '\u{30CE}', '\u{30CF}', '\u{30D2}', '\u{30D5}', '\u{30D8}', '\u{30DB}', '\u{30DE}', '\u{30DF}',
    '\u{30E0}', '\u{30E1}', '\u{30E2}', '\u{30E4}', '\u{30E6}', '\u{30E8}', '\u{30E9}', '\u{30EA}',
    '\u{30EB}', '\u{30EC}', '\u{30ED}', '\u{30EF}', '\u{30F3}', '\u{309B}', '\u{309C}',
];

const HALF_KANA_FIRST: u32 = 0xFF61;
const HALF_VOICED_MARK: u32 = 0xFF9E;
const HALF_SEMI_VOICED_MARK: u32 = 0xFF9F;
/// Full-width symbols U+FFE0..=U+FFE6 and their half-width counterparts.
const FULL_SYMBOLS: [char; 7] = [
    '\u{A2}', '\u{A3}', '\u{AC}', '\u{AF}', '\u{A6}', '\u{A5}', '\u{20A9}',
];
const ASCII_TO_FULL_SHIFT: u32 = 0xFEE0;

/// Reverse O(1) LUT from U+3000..=U+30FF -> half-width katakana code unit (`0` when unmapped).
static FULL_TO_HALF_KANA_LUT: [u16; 256] = build_full_to_half_kana_lut();

const fn build_full_to_half_kana_lut() -> [u16; 256] {
    let mut lut = [0u16; 256];
    let mut i = 0;
    while i < HALF_KANA_FULL.len() {
        let cp = HALF_KANA_FULL[i] as u32;
        if cp >= 0x3000 && cp <= 0x30FF {
            lut[(cp - 0x3000) as usize] = (HALF_KANA_FIRST + i as u32) as u16;
        }
        i += 1;
    }
    lut
}

fn voiced_base(cp: u32) -> Option<(u32, u32)> {
    match cp {
        0x30AC | 0x30AE | 0x30B0 | 0x30B2 | 0x30B4 | 0x30B6 | 0x30B8 | 0x30BA | 0x30BC | 0x30BE
        | 0x30C0 | 0x30C2 | 0x30C5 | 0x30C7 | 0x30C9 | 0x30D0 | 0x30D3 | 0x30D6 | 0x30D9
        | 0x30DC => Some((cp - 1, HALF_VOICED_MARK)),
        0x30D1 | 0x30D4 | 0x30D7 | 0x30DA | 0x30DD => Some((cp - 2, HALF_SEMI_VOICED_MARK)),
        0x30F4 => Some((0x30A6, HALF_VOICED_MARK)),
        _ => None,
    }
}

#[inline]
fn half_of_full_kana(cp: u32) -> Option<char> {
    if !(0x3000..=0x30FF).contains(&cp) {
        return None;
    }
    let mapped = FULL_TO_HALF_KANA_LUT[(cp - 0x3000) as usize];
    (mapped != 0)
        .then(|| char::from_u32(u32::from(mapped)))
        .flatten()
}

/// `ASC`: converts full-width ASCII, symbols, ideographic spaces, and katakana to half-width.
pub(crate) fn to_half_width(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let cp = c as u32;
        match cp {
            0x3000 => out.push(' '),
            0xFF01..=0xFF5E => out.push(char::from_u32(cp - ASCII_TO_FULL_SHIFT).unwrap_or(c)),
            0xFFE0..=0xFFE6 => out.push(FULL_SYMBOLS[(cp - 0xFFE0) as usize]),
            _ => {
                if let Some((base, mark)) = voiced_base(cp) {
                    out.extend(half_of_full_kana(base));
                    out.extend(char::from_u32(mark));
                } else {
                    out.push(half_of_full_kana(cp).unwrap_or(c));
                }
            }
        }
    }
    out
}

fn compose_kana(base: u32, mark: u32) -> Option<char> {
    let full = HALF_KANA_FULL[(base - HALF_KANA_FIRST) as usize] as u32;
    let composed = match (mark, base) {
        (HALF_VOICED_MARK, 0xFF73) => 0x30F4,
        (HALF_VOICED_MARK, 0xFF76..=0xFF84 | 0xFF8A..=0xFF8E) => full + 1,
        (HALF_SEMI_VOICED_MARK, 0xFF8A..=0xFF8E) => full + 2,
        _ => return None,
    };
    char::from_u32(composed)
}

/// `DBCS` / `JIS`: converts half-width ASCII, symbols, spaces, and katakana to full-width forms.
pub(crate) fn to_full_width(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let cp = c as u32;
        match cp {
            0x20 => out.push('\u{3000}'),
            0x21..=0x7E => out.extend(char::from_u32(cp + ASCII_TO_FULL_SHIFT)),
            0xA2 | 0xA3 | 0xAC | 0xAF | 0xA6 | 0xA5 | 0x20A9 => {
                let at = FULL_SYMBOLS.iter().position(|&h| h == c).unwrap_or(0) as u32;
                out.extend(char::from_u32(0xFFE0 + at));
            }
            HALF_KANA_FIRST..=HALF_SEMI_VOICED_MARK => {
                let composed = chars.peek().and_then(|&next| compose_kana(cp, next as u32));
                if let Some(full) = composed {
                    chars.next();
                    out.push(full);
                } else {
                    out.push(HALF_KANA_FULL[(cp - HALF_KANA_FIRST) as usize]);
                }
            }
            _ => out.push(c),
        }
    }
    out
}
