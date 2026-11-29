//! Explicit spreadsheet cell value kinds and sparse override helpers (`PD-241`).
//!
//! Models explicit cell data types across OOXML (`ECMA-376 Part 1 §18.18.11 ST_CellType`),
//! OASIS ODF 1.3 (`§19.385 office:value-type`), and MS-XLS BIFF8 (`§2.4.24 BoolErr` /
//! `§2.5.97 BErr`).
//!
//! Storage optimization: [`CellValueKind`] occupies 1 byte (`#[repr(u8)]`), and
//! [`crate::SheetStyling::cell_types`] records sparse overrides keyed by bit-packed
//! `(row << 32) | col` keys only when a cell's declared type differs from default inference.

use crate::cell_numbers::numeric_cell_value;

/// Explicit value category of a populated spreadsheet cell.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellValueKind {
    Number = 1,
    Text = 2,
    Boolean = 3,
    Error = 4,
    Formula = 5,
}

impl CellValueKind {
    /// Short OOXML-aligned wire tag (`"n"`, `"s"`, `"b"`, `"e"`, `"f"`).
    #[inline]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Number => "n",
            Self::Text => "s",
            Self::Boolean => "b",
            Self::Error => "e",
            Self::Formula => "f",
        }
    }

    /// Parses a short wire tag into [`CellValueKind`]; fails closed (`None`) on unknown tags.
    #[inline]
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag.as_bytes() {
            b"n" => Some(Self::Number),
            b"s" => Some(Self::Text),
            b"b" => Some(Self::Boolean),
            b"e" => Some(Self::Error),
            b"f" => Some(Self::Formula),
            _ => None,
        }
    }

    /// Infers the default [`CellValueKind`] from raw cell text using a 1-byte prefix dispatch
    /// so non-numeric, non-formula text skips floating-point scanning.
    #[inline]
    pub fn infer(raw: &str) -> Self {
        let bytes = raw.as_bytes();
        let Some(&lead) = bytes.first() else {
            return Self::Text;
        };
        match lead {
            b'=' => Self::Formula,
            b'#' if is_error_literal(raw) => Self::Error,
            b'T' | b'F' if raw == "TRUE" || raw == "FALSE" => Self::Boolean,
            b'-' | b'.' | b'0'..=b'9' if numeric_cell_value(raw).is_some() => Self::Number,
            _ => Self::Text,
        }
    }
}

/// Bit-packs zero-based `(row, col)` coordinates into a `u64` lookup key.
#[inline]
pub const fn pack_cell_pos(row: u32, col: u32) -> u64 {
    ((row as u64) << 32) | (col as u64)
}

/// Unpacks a `u64` key produced by [`pack_cell_pos`] into `(row, col)`.
#[inline]
pub const fn unpack_cell_pos(packed: u64) -> (u32, u32) {
    ((packed >> 32) as u32, packed as u32)
}

/// Returns `true` if `raw` matches one of the standard spreadsheet error literals.
#[inline]
pub fn is_error_literal(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.first() != Some(&b'#') || !(4..=13).contains(&bytes.len()) {
        return false;
    }
    matches!(
        raw,
        "#NULL!"
            | "#DIV/0!"
            | "#VALUE!"
            | "#REF!"
            | "#NAME?"
            | "#NUM!"
            | "#N/A"
            | "#SPILL!"
            | "#CALC!"
            | "#CONNECT!"
            | "#BLOCKED!"
            | "#GETTING_DATA"
            | "#ERROR!"
    )
}

/// MS-XLS `§2.5.97 BErr` constant pairs ordered by binary error code.
const BIFF8_ERR_TABLE: [(u8, &str); 8] = [
    (0x00, "#NULL!"),
    (0x07, "#DIV/0!"),
    (0x0F, "#VALUE!"),
    (0x17, "#REF!"),
    (0x1D, "#NAME?"),
    (0x24, "#NUM!"),
    (0x2A, "#N/A"),
    (0x2B, "#GETTING_DATA"),
];

/// Returns the MS-XLS `§2.5.97 BErr` code for a BIFF8-representable error string.
#[inline]
pub(crate) fn biff8_error_code(raw: &str) -> Option<u8> {
    if !raw.starts_with('#') {
        return None;
    }
    let mut i = 0;
    while i < BIFF8_ERR_TABLE.len() {
        if raw == BIFF8_ERR_TABLE[i].1 {
            return Some(BIFF8_ERR_TABLE[i].0);
        }
        i += 1;
    }
    None
}

/// Decodes an MS-XLS `§2.5.97 BErr` byte into its canonical error string (`"#ERROR!"` fallback).
#[inline]
pub(crate) const fn biff8_error_str(code: u8) -> &'static str {
    match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        0x2B => "#GETTING_DATA",
        _ => "#ERROR!",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infer_classifies_canonical_literals_and_rejects_ambiguous_text() {
        assert_eq!(CellValueKind::infer(""), CellValueKind::Text);
        assert_eq!(CellValueKind::infer("42"), CellValueKind::Number);
        assert_eq!(CellValueKind::infer("-0.25"), CellValueKind::Number);
        assert_eq!(CellValueKind::infer("03045"), CellValueKind::Text);
        assert_eq!(CellValueKind::infer("+821012345678"), CellValueKind::Text);
        assert_eq!(CellValueKind::infer("TRUE"), CellValueKind::Boolean);
        assert_eq!(CellValueKind::infer("FALSE"), CellValueKind::Boolean);
        assert_eq!(CellValueKind::infer("true"), CellValueKind::Text);
        assert_eq!(CellValueKind::infer("#N/A"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#DIV/0!"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#SPILL!"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#CALC!"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#BLOCKED!"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#CONNECT!"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#GETTING_DATA"), CellValueKind::Error);
        assert_eq!(CellValueKind::infer("#TAG"), CellValueKind::Text);
        assert_eq!(CellValueKind::infer("=SUM(A1:A3)"), CellValueKind::Formula);
        assert_eq!(CellValueKind::infer(" 42"), CellValueKind::Text);
    }

    #[test]
    fn biff8_error_lut_roundtrips_all_spec_codes_and_fallbacks() {
        for (code, literal) in BIFF8_ERR_TABLE {
            assert_eq!(biff8_error_str(code), literal);
            assert_eq!(biff8_error_code(literal), Some(code));
        }
        assert_eq!(biff8_error_code("#SPILL!"), None);
        assert_eq!(biff8_error_str(0xFE), "#ERROR!");
    }

    #[test]
    fn tags_and_packed_positions_roundtrip() {
        for kind in [
            CellValueKind::Number,
            CellValueKind::Text,
            CellValueKind::Boolean,
            CellValueKind::Error,
            CellValueKind::Formula,
        ] {
            assert_eq!(CellValueKind::from_tag(kind.tag()), Some(kind));
        }
        assert_eq!(CellValueKind::from_tag("str"), None);
        assert_eq!(
            unpack_cell_pos(pack_cell_pos(1_048_575, 16_383)),
            (1_048_575, 16_383)
        );
    }
}
