//! SpreadsheetML cell and font color resolution (PD-227).
//!
//! Resolves `color`, `fgColor`, and `bgColor` attributes (`rgb`, `theme` with `tint`,
//! `indexed`, and `auto`) according to ECMA-376 Part 1 §18.3.1.15, §18.8.19, and
//! §18.8.27 (`indexedColors` overrides, index 64 system foreground, index 65 system
//! background). Malformed hex values, out-of-range palette indices, and non-finite or
//! out-of-bounds tints fail closed to [`XlsxColor::Unknown`].

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_tag_bodies, extract_tags_or_self_closing_with_attrs,
};
use crate::sheet_styling::xlsx_view::{apply_tint, DEFAULT_THEME};

/// Decoded color attribute state from an XML element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum XlsxColor {
    /// Automatic color (no explicit override, `auto="1"`, or `indexed="64"`).
    Auto,
    /// Explicit 24-bit `0xRRGGBB` color value.
    Rgb(u32),
    /// Malformed attribute value or out-of-range theme/indexed/tint parameter.
    Unknown,
}

impl XlsxColor {
    /// Returns the packed `0xRRGGBB` value when resolved explicitly.
    #[inline]
    pub(crate) const fn rgb(self) -> Option<u32> {
        match self {
            Self::Rgb(rgb) => Some(rgb),
            Self::Auto | Self::Unknown => None,
        }
    }
}

/// ECMA-376 Part 1 §18.8.27 standard 64-entry indexed color palette (`0..=63`).
#[rustfmt::skip]
pub(crate) const DEFAULT_INDEXED: [u32; 64] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF,
    0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080,
    0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF,
    0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF,
    0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99,
    0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696,
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];

const SYSTEM_FOREGROUND: usize = 64;
const SYSTEM_BACKGROUND: usize = 65;
const MAX_PALETTE_ENTRIES: usize = 64;

const HEX_BAD: u8 = 0xFF;

/// Static lookup table mapping ASCII bytes to hex nibble (`0..=15`) or `0xFF`.
const HEX_NIBBLE_LUT: [u8; 256] = {
    let mut table = [HEX_BAD; 256];
    let mut i = 0u8;
    while i < 10 {
        table[(b'0' + i) as usize] = i;
        i += 1;
    }
    let mut a = 0u8;
    while a < 6 {
        table[(b'A' + a) as usize] = 10 + a;
        table[(b'a' + a) as usize] = 10 + a;
        a += 1;
    }
    table
};

/// Parses an `AARRGGBB` (8-digit) or `RRGGBB` (6-digit) hex color string into `0xRRGGBB`.
#[inline]
pub(crate) fn parse_argb(text: &str) -> Option<u32> {
    let raw = text.as_bytes();
    let (alpha_pair, rgb_bytes) = match raw.len() {
        8 => (Some([raw[0], raw[1]]), &raw[2..8]),
        6 => (None, raw),
        _ => return None,
    };
    if let Some([a0, a1]) = alpha_pair {
        let ha0 = HEX_NIBBLE_LUT[a0 as usize];
        let ha1 = HEX_NIBBLE_LUT[a1 as usize];
        if (ha0 | ha1) & 0x80 != 0 {
            return None;
        }
    }
    let mut acc = 0u32;
    let mut invalid = 0u8;
    for &b in rgb_bytes {
        let nib = HEX_NIBBLE_LUT[b as usize];
        invalid |= nib & 0x80;
        acc = (acc << 4) | u32::from(nib & 0x0F);
    }
    (invalid == 0).then_some(acc)
}

/// Theme slot colors and optional workbook indexed palette overrides.
#[derive(Debug, Clone)]
pub(crate) struct ColorScheme {
    theme: [u32; 12],
    indexed: [u32; 64],
}

impl ColorScheme {
    /// Creates a color scheme using `theme` slots and the standard ECMA-376 indexed table.
    pub(crate) const fn new(theme: [u32; 12]) -> Self {
        Self {
            theme,
            indexed: DEFAULT_INDEXED,
        }
    }

    /// Loads `<colors><indexedColors>` overrides from `styles.xml` over [`DEFAULT_INDEXED`],
    /// bounded to the first 64 `rgbColor` entries. Malformed entries preserve the default slot.
    pub(crate) fn from_styles(theme: [u32; 12], styles_xml: &str) -> Self {
        let mut scheme = Self::new(theme);
        let Some(colors) = extract_tag_bodies(styles_xml, "colors").into_iter().next() else {
            return scheme;
        };
        let Some(list) = extract_tag_bodies(colors, "indexedColors")
            .into_iter()
            .next()
        else {
            return scheme;
        };
        let entries = extract_tags_or_self_closing_with_attrs(list, "rgbColor");
        for (slot, (attrs, _)) in scheme
            .indexed
            .iter_mut()
            .zip(entries.into_iter().take(MAX_PALETTE_ENTRIES))
        {
            if let Some(rgb) = extract_attr_from_fragment(attrs, "rgb").and_then(parse_argb) {
                *slot = rgb;
            }
        }
        scheme
    }

    /// Resolves color element attributes using ECMA-376 precedence: `rgb` > `theme` (+ `tint`) > `indexed` > `auto`.
    pub(crate) fn resolve(&self, attrs: &str) -> XlsxColor {
        if let Some(rgb) = extract_attr_from_fragment(attrs, "rgb") {
            return parse_argb(rgb).map_or(XlsxColor::Unknown, XlsxColor::Rgb);
        }
        if let Some(index) = extract_attr_from_fragment(attrs, "theme") {
            let tint = extract_attr_from_fragment(attrs, "tint")
                .map_or(Some(0.0), |t| t.trim().parse::<f64>().ok())
                .filter(|t| t.is_finite() && (-1.0..=1.0).contains(t));
            let base = index
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|i| self.theme.get(i));
            return match (base, tint) {
                (Some(&base), Some(tint)) => XlsxColor::Rgb(apply_tint(base, tint)),
                _ => XlsxColor::Unknown,
            };
        }
        if let Some(index) = extract_attr_from_fragment(attrs, "indexed") {
            return match index.trim().parse::<usize>() {
                Ok(SYSTEM_FOREGROUND) => XlsxColor::Auto,
                Ok(SYSTEM_BACKGROUND) => XlsxColor::Rgb(0xFFFFFF),
                Ok(i) => self
                    .indexed
                    .get(i)
                    .map_or(XlsxColor::Unknown, |&rgb| XlsxColor::Rgb(rgb)),
                Err(_) => XlsxColor::Unknown,
            };
        }
        XlsxColor::Auto
    }

    /// Returns theme slot 10 (`hlink`), used for hyperlinks.
    #[inline]
    pub(crate) const fn hyperlink(&self) -> u32 {
        self.theme[10]
    }
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self::new(DEFAULT_THEME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scheme() -> ColorScheme {
        ColorScheme::default()
    }

    #[test]
    fn rgb_theme_tint_and_indexed_colours_resolve() {
        let s = scheme();
        assert_eq!(s.resolve("rgb=\"FF112233\""), XlsxColor::Rgb(0x112233));
        assert_eq!(s.resolve("rgb=\"abcdef\""), XlsxColor::Rgb(0xABCDEF));
        assert_eq!(s.resolve("theme=\"4\""), XlsxColor::Rgb(0x4472C4));
        assert_eq!(
            s.resolve("theme=\"0\" tint=\"-0.5\""),
            XlsxColor::Rgb(0x808080)
        );
        assert_eq!(s.resolve("indexed=\"10\""), XlsxColor::Rgb(0xFF0000));
        assert_eq!(s.resolve("indexed=\"2\""), XlsxColor::Rgb(0xFF0000));
        assert_eq!(s.resolve("indexed=\"64\""), XlsxColor::Auto);
        assert_eq!(s.resolve("indexed=\"65\""), XlsxColor::Rgb(0xFFFFFF));
        assert_eq!(s.resolve("auto=\"1\""), XlsxColor::Auto);
        assert_eq!(s.resolve(""), XlsxColor::Auto);
    }

    #[test]
    fn a_lightened_accent_colour_is_within_a_step_of_the_spreadsheet_value() {
        // ECMA-376 §18.3.1.15 theme color tint: 80% lighter accent 4 in default 2007 palette.
        let accent = ColorScheme::new([
            0xFFFFFF, 0x000000, 0xEEECE1, 0x1F497D, 0x4F81BD, 0xC0504D, 0x9BBB59, 0x8064A2,
            0x4BACC6, 0xF79646, 0x0000FF, 0x800080,
        ]);
        let XlsxColor::Rgb(got) = accent.resolve("theme=\"7\" tint=\"0.79998168889431442\"") else {
            panic!("a theme colour resolves");
        };
        for (shift, want) in [(16, 0xE5), (8, 0xE0), (0, 0xEC)] {
            let channel = (got >> shift) & 0xFF;
            assert!(channel.abs_diff(want) <= 1, "{got:06X}");
        }
    }

    #[test]
    fn bad_values_are_unknown_and_never_panic() {
        let s = scheme();
        for attrs in [
            "rgb=\"12345\"",
            "rgb=\"GGGGGG\"",
            "rgb=\"ZZ112233\"",
            "rgb=\"aéxxxxx\"",
            "rgb=\"éééé\"",
            "theme=\"12\"",
            "theme=\"-1\"",
            "theme=\"4\" tint=\"1.5\"",
            "theme=\"4\" tint=\"NaN\"",
            "theme=\"4\" tint=\"x\"",
            "indexed=\"66\"",
            "indexed=\"-1\"",
            "indexed=\"99999999999999999999\"",
        ] {
            assert_eq!(s.resolve(attrs), XlsxColor::Unknown, "{attrs}");
        }
    }

    #[test]
    fn the_palette_override_replaces_entries_in_order_and_keeps_the_rest() {
        let xml = concat!(
            "<styleSheet><colors><indexedColors>",
            "<rgbColor rgb=\"FF000000\"/><rgbColor rgb=\"FFFFFFFF\"/><rgbColor rgb=\"FF010203\"/>",
            "<rgbColor rgb=\"bad\"/><rgbColor rgb=\"040506\"/>",
            "</indexedColors></colors></styleSheet>"
        );
        let s = ColorScheme::from_styles(DEFAULT_THEME, xml);
        assert_eq!(s.resolve("indexed=\"2\""), XlsxColor::Rgb(0x010203));
        assert_eq!(
            s.resolve("indexed=\"3\""),
            XlsxColor::Rgb(0x00FF00),
            "malformed keeps the default"
        );
        assert_eq!(s.resolve("indexed=\"4\""), XlsxColor::Rgb(0x040506));
        assert_eq!(s.resolve("indexed=\"5\""), XlsxColor::Rgb(0xFFFF00));
        assert_eq!(s.resolve("indexed=\"63\""), XlsxColor::Rgb(0x333333));
    }

    #[test]
    fn a_huge_palette_override_is_cut_at_64_entries() {
        let mut xml = String::from("<styleSheet><colors><indexedColors>");
        for _ in 0..100_000 {
            xml.push_str("<rgbColor rgb=\"FF123456\"/>");
        }
        xml.push_str("</indexedColors></colors></styleSheet>");
        let s = ColorScheme::from_styles(DEFAULT_THEME, &xml);
        assert_eq!(s.resolve("indexed=\"63\""), XlsxColor::Rgb(0x123456));
        assert_eq!(s.resolve("indexed=\"65\""), XlsxColor::Rgb(0xFFFFFF));
    }
}
