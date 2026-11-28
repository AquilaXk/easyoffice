//! Windows code pages for legacy 8-bit text: the single-byte pages 874 and 1250..=1258, and the
//! double-byte pages 932 (Shift_JIS), 936 (GBK), 949 (UHC, see [`crate::cp949`]) and 950 (Big5).
//!
//! Thin adapter over the workspace dependency `encoding_rs` ((Apache-2.0 OR MIT) AND
//! BSD-3-Clause WHATWG Encoding Standard table data; see `THIRD_PARTY_NOTICES.md`), matching
//! the Windows BMP pair space (`<= U+FFFF`) and RTF fallback rules without bundled binary tables.

use encoding_rs::{
    Encoding, BIG5, GBK, SHIFT_JIS, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252, WINDOWS_1253,
    WINDOWS_1254, WINDOWS_1255, WINDOWS_1256, WINDOWS_1257, WINDOWS_1258, WINDOWS_874,
};

use crate::cp949::decode_cp949_pair;

/// Single-byte encodings in the order of [`CodePage::from_number`]: 874, then 1250..=1258.
static SBCS_ENCODINGS: [&Encoding; 10] = [
    WINDOWS_874,
    WINDOWS_1250,
    WINDOWS_1251,
    WINDOWS_1252,
    WINDOWS_1253,
    WINDOWS_1254,
    WINDOWS_1255,
    WINDOWS_1256,
    WINDOWS_1257,
    WINDOWS_1258,
];

/// A code page supported by the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodePage {
    /// 874 and 1250..=1258: index into [`SBCS_ENCODINGS`].
    SingleByte(u8),
    /// 932
    ShiftJis,
    /// 936
    Gbk,
    /// 949
    Uhc,
    /// 950
    Big5,
}

#[inline]
fn decode_exact_bmp(encoding: &'static Encoding, input: &[u8]) -> Option<char> {
    let text = encoding.decode_without_bom_handling_and_without_replacement(input)?;
    let mut chars = text.chars();
    let ch = chars.next()?;
    (chars.next().is_none() && ch <= '\u{FFFF}').then_some(ch)
}

impl CodePage {
    /// The page for a Windows code page number (`\ansicpgN`), if supported.
    pub(crate) fn from_number(number: u32) -> Option<Self> {
        Some(match number {
            874 => Self::SingleByte(0),
            1250..=1258 => Self::SingleByte((number - 1249) as u8),
            932 => Self::ShiftJis,
            936 => Self::Gbk,
            949 => Self::Uhc,
            950 => Self::Big5,
            _ => return None,
        })
    }

    /// The page of an RTF `\fcharsetN` (RTF 1.9.1 font table), for the charsets that name one.
    /// ANSI (0), default (1), symbol (2) and the Mac and OEM charsets have no page of their own.
    pub(crate) fn from_rtf_charset(charset: u8) -> Option<Self> {
        let number = match charset {
            128 => 932,
            129 => 949,
            134 => 936,
            136 => 950,
            161 => 1253,
            162 => 1254,
            163 => 1258,
            177 => 1255,
            178 => 1256,
            186 => 1257,
            204 => 1251,
            222 => 874,
            238 => 1250,
            _ => return None,
        };
        Self::from_number(number)
    }

    /// Whether `byte` starts a two-byte character of this page.
    #[inline]
    pub(crate) fn is_lead(self, byte: u8) -> bool {
        match self {
            Self::SingleByte(_) => false,
            Self::ShiftJis => matches!(byte, 0x81..=0x9F | 0xE0..=0xFC),
            Self::Gbk | Self::Big5 | Self::Uhc => matches!(byte, 0x81..=0xFE),
        }
    }

    /// The character of a byte that stands alone: ASCII everywhere; 0x80..=0xFF through
    /// `encoding_rs` for single-byte pages, 0x80 and half-width katakana 0xA1..=0xDF for 932,
    /// and euro 0x80 for 936. 949 keeps the Latin-1 reading of a lone high byte.
    pub(crate) fn decode_single(self, byte: u8) -> Option<char> {
        if byte < 0x80 {
            return Some(char::from(byte));
        }
        match self {
            Self::SingleByte(page) => {
                let enc = *SBCS_ENCODINGS.get(usize::from(page))?;
                let input = [byte];
                decode_exact_bmp(enc, &input)
            }
            Self::ShiftJis => match byte {
                0x80 => Some('\u{80}'),
                0xA1..=0xDF => char::from_u32(0xFF61 + u32::from(byte - 0xA1)),
                _ => None,
            },
            Self::Gbk => (byte == 0x80).then_some('\u{20AC}'),
            Self::Uhc => Some(char::from(byte)),
            Self::Big5 => None,
        }
    }

    /// The character of a lead byte and a trail byte, `None` when the pair is not assigned.
    #[inline]
    pub(crate) fn decode_pair(self, lead: u8, trail: u8) -> Option<char> {
        match self {
            Self::SingleByte(_) => None,
            Self::Uhc => decode_cp949_pair(lead, trail),
            Self::ShiftJis => {
                if !matches!(lead, 0x81..=0x9F | 0xE0..=0xFC)
                    || !matches!(trail, 0x40..=0x7E | 0x80..=0xFC)
                {
                    return None;
                }
                let input = [lead, trail];
                decode_exact_bmp(SHIFT_JIS, &input)
            }
            Self::Gbk => {
                if !matches!(lead, 0x81..=0xFE) || !matches!(trail, 0x40..=0x7E | 0x80..=0xFE) {
                    return None;
                }
                let input = [lead, trail];
                decode_exact_bmp(GBK, &input)
            }
            Self::Big5 => {
                if !matches!(lead, 0x81..=0xFE) || !matches!(trail, 0x40..=0x7E | 0xA1..=0xFE) {
                    return None;
                }
                let input = [lead, trail];
                decode_exact_bmp(BIG5, &input)
            }
        }
    }

    /// Decodes whole bytes; a byte or pair that is not assigned becomes U+FFFD.
    pub(crate) fn decode_bytes_lossy(self, bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len() + bytes.len() / 2);
        let mut i = 0usize;
        while i < bytes.len() {
            let byte = bytes[i];
            if self.is_lead(byte) {
                if let Some(ch) = bytes
                    .get(i + 1)
                    .and_then(|trail| self.decode_pair(byte, *trail))
                {
                    out.push(ch);
                    i += 2;
                    continue;
                }
            }
            out.push(self.decode_single(byte).unwrap_or('\u{FFFD}'));
            i += 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(number: u32) -> CodePage {
        CodePage::from_number(number).unwrap()
    }

    #[test]
    fn pages_are_found_by_number_and_by_rtf_charset() {
        for number in [
            874, 932, 936, 949, 950, 1250, 1251, 1252, 1253, 1254, 1255, 1256, 1257, 1258,
        ] {
            assert!(CodePage::from_number(number).is_some(), "{number}");
        }
        for number in [0, 437, 850, 1249, 1259, 1361, 10000, 65001, u32::MAX] {
            assert!(CodePage::from_number(number).is_none(), "{number}");
        }
        assert_eq!(CodePage::from_rtf_charset(128), Some(CodePage::ShiftJis));
        assert_eq!(CodePage::from_rtf_charset(129), Some(CodePage::Uhc));
        assert_eq!(CodePage::from_rtf_charset(134), Some(CodePage::Gbk));
        assert_eq!(CodePage::from_rtf_charset(136), Some(CodePage::Big5));
        assert_eq!(CodePage::from_rtf_charset(204), Some(page(1251)));
        for charset in [0, 1, 2, 77, 130, 254, 255] {
            assert_eq!(CodePage::from_rtf_charset(charset), None, "{charset}");
        }
    }

    #[test]
    fn single_byte_pages_decode_their_high_half() {
        let cases = [
            (874, 0xA1, '\u{0E01}'),
            (1250, 0xE8, '\u{010D}'),
            (1251, 0xC0, '\u{0410}'),
            (1252, 0x80, '\u{20AC}'),
            (1252, 0xE9, 'é'),
            (1253, 0xE1, '\u{03B1}'),
            (1254, 0xF0, '\u{011F}'),
            (1255, 0xE0, '\u{05D0}'),
            (1256, 0xC7, '\u{0627}'),
            (1257, 0xE4, 'ä'),
            (1258, 0xC3, '\u{0102}'),
        ];
        for (number, byte, expected) in cases {
            assert_eq!(page(number).decode_single(byte), Some(expected), "{number}");
        }
        assert_eq!(page(1252).decode_single(b'A'), Some('A'));
        // Unassigned cells stay unassigned.
        assert_eq!(page(874).decode_single(0xDB), None);
        assert_eq!(page(1257).decode_single(0xA1), None);
    }

    #[test]
    fn shift_jis_decodes_pairs_katakana_and_user_defined_rows() {
        let sjis = page(932);
        assert_eq!(sjis.decode_pair(0x82, 0xA0), Some('\u{3042}'));
        assert_eq!(sjis.decode_pair(0x83, 0x5C), Some('\u{30BD}'));
        assert_eq!(sjis.decode_pair(0x88, 0x9F), Some('\u{4E9C}'));
        assert_eq!(sjis.decode_pair(0x81, 0x40), Some('\u{3000}'));
        assert_eq!(sjis.decode_pair(0xF0, 0x40), Some('\u{E000}'));
        assert_eq!(sjis.decode_single(0xB1), Some('\u{FF71}'));
        assert_eq!(sjis.decode_single(0xDF), Some('\u{FF9F}'));
        assert_eq!(sjis.decode_single(0xA0), None);
        assert_eq!(sjis.decode_pair(0x82, 0x7F), None);
        assert_eq!(sjis.decode_pair(0x82, 0xFD), None);
        assert_eq!(sjis.decode_pair(0xA1, 0x40), None);
        assert!(
            sjis.is_lead(0x81) && sjis.is_lead(0x9F) && sjis.is_lead(0xE0) && sjis.is_lead(0xFC)
        );
        assert!(!sjis.is_lead(0xA0) && !sjis.is_lead(0xDF) && !sjis.is_lead(0x7F));
    }

    #[test]
    fn gbk_and_big5_decode_pairs() {
        let gbk = page(936);
        assert_eq!(gbk.decode_pair(0xB0, 0xA1), Some('\u{554A}'));
        assert_eq!(gbk.decode_pair(0x81, 0x40), Some('\u{4E02}'));
        assert_eq!(gbk.decode_pair(0xFE, 0xFE), Some('\u{E4C5}'));
        assert_eq!(gbk.decode_single(0x80), Some('\u{20AC}'));
        assert_eq!(gbk.decode_pair(0x81, 0x7F), None);
        assert_eq!(gbk.decode_pair(0x80, 0x40), None);
        assert_eq!(gbk.decode_pair(0xFF, 0x40), None);
        let big5 = page(950);
        assert_eq!(big5.decode_pair(0xA4, 0x40), Some('\u{4E00}'));
        assert_eq!(big5.decode_pair(0xA4, 0x41), Some('\u{4E59}'));
        assert_eq!(big5.decode_pair(0xA1, 0x40), Some('\u{3000}'));
        assert_eq!(big5.decode_pair(0xA4, 0x7F), None);
        assert_eq!(big5.decode_pair(0xA4, 0xA0), None);
        assert_eq!(big5.decode_pair(0xFF, 0x40), None);
        assert_eq!(big5.decode_single(0x80), None);
    }

    #[test]
    fn assigned_cell_counts_pin_the_tables() {
        let mut fnv_sbcs = 0xcbf2_9ce4_8422_2325u64;
        let mut sbcs_unassigned = 0usize;
        for p in 0..SBCS_ENCODINGS.len() as u8 {
            for b in 0x80u8..=0xFF {
                let decoded = CodePage::SingleByte(p).decode_single(b);
                if decoded.is_none() {
                    sbcs_unassigned += 1;
                }
                fnv_sbcs = (fnv_sbcs ^ u64::from(decoded.map_or(0, u32::from)))
                    .wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(sbcs_unassigned, 23);
        assert_eq!(fnv_sbcs, 0xc669_18af_1960_4a15);

        let mut fnv_sjis = 0xcbf2_9ce4_8422_2325u64;
        let mut sjis_assigned = 0usize;
        for b1 in (0x81u8..=0x9F).chain(0xE0..=0xFC) {
            for b2 in (0x40u8..=0x7E).chain(0x80..=0xFC) {
                let decoded = CodePage::ShiftJis.decode_pair(b1, b2);
                sjis_assigned += usize::from(decoded.is_some());
                fnv_sjis = (fnv_sjis ^ u64::from(decoded.map_or(0, u32::from)))
                    .wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(sjis_assigned, 9_604);
        assert_eq!(fnv_sjis, 0xe928_13c5_e7f2_0b79);

        let mut fnv_gbk = 0xcbf2_9ce4_8422_2325u64;
        let mut gbk_assigned = 0usize;
        for b1 in 0x81u8..=0xFE {
            for b2 in (0x40u8..=0x7E).chain(0x80..=0xFE) {
                let decoded = CodePage::Gbk.decode_pair(b1, b2);
                gbk_assigned += usize::from(decoded.is_some());
                fnv_gbk = (fnv_gbk ^ u64::from(decoded.map_or(0, u32::from)))
                    .wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(gbk_assigned, 23_940);
        assert_eq!(fnv_gbk, 0xdc39_08ae_7431_70f1);

        let mut fnv_big5 = 0xcbf2_9ce4_8422_2325u64;
        let mut big5_assigned = 0usize;
        for b1 in 0x81u8..=0xFE {
            for b2 in (0x40u8..=0x7E).chain(0xA1..=0xFE) {
                let decoded = CodePage::Big5.decode_pair(b1, b2);
                big5_assigned += usize::from(decoded.is_some());
                fnv_big5 = (fnv_big5 ^ u64::from(decoded.map_or(0, u32::from)))
                    .wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(big5_assigned, 16_877);
        assert_eq!(fnv_big5, 0x93b2_889c_bbde_d20e);
    }

    #[test]
    fn whole_byte_strings_decode_with_replacement_for_bad_input() {
        let sjis = page(932);
        assert_eq!(
            sjis.decode_bytes_lossy(b"a\x82\xa0\xb1b"),
            "a\u{3042}\u{FF71}b"
        );
        // A lead byte at the end, and a lead followed by an invalid trail.
        assert_eq!(sjis.decode_bytes_lossy(b"a\x82"), "a\u{FFFD}");
        assert_eq!(sjis.decode_bytes_lossy(b"\x82\x20x"), "\u{FFFD} x");
        assert_eq!(page(1252).decode_bytes_lossy(b"caf\xe9"), "café");
        assert_eq!(
            page(950).decode_bytes_lossy(b"\xa4\x40\xa4"),
            "\u{4E00}\u{FFFD}"
        );
    }
}
