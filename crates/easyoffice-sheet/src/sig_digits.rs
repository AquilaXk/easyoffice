//! ECMA-376 / OpenFormula 15-significant-digit IEEE-754 decimal normalization.

use core::fmt::{self, Write};

/// Spreadsheet engines round binary floating-point intermediates to 15 significant
/// decimal digits before applying positional rounding or ceiling/floor quotients.
pub(crate) const EXCEL_PRECISION: usize = 15;

/// Fixed-capacity stack buffer borrowing `&mut [u8]` for zero-allocation `core::fmt` formatting.
struct StackFmtBuf<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl Write for StackFmtBuf<'_> {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let next = self.len.checked_add(bytes.len()).ok_or(fmt::Error)?;
        if next > self.buf.len() {
            return Err(fmt::Error);
        }
        self.buf[self.len..next].copy_from_slice(bytes);
        self.len = next;
        Ok(())
    }
}

/// Formats `value` in lower-exponential scientific notation with `frac_digits` decimal
/// places after the leading digit into `buf`, returning the populated ASCII slice.
#[inline]
pub(crate) fn format_scientific_stack(
    value: f64,
    frac_digits: usize,
    buf: &mut [u8; 64],
) -> Option<&str> {
    let clamped = frac_digits.min(24);
    let mut out = StackFmtBuf { buf, len: 0 };
    write!(out, "{value:.*e}", clamped).ok()?;
    let len = out.len;
    core::str::from_utf8(&buf[..len]).ok()
}

/// Formats `value` with `precision` significant digits into a stack buffer and
/// parses it back to `f64`, eliminating trailing binary representation noise
/// without heap allocation.
pub(crate) fn to_precision(value: f64, precision: usize) -> f64 {
    if !value.is_finite() || precision == 0 {
        return value;
    }
    if value == 0.0 {
        return 0.0;
    }
    let mut raw = [0u8; 64];
    let Some(s) = format_scientific_stack(value, precision.saturating_sub(1), &mut raw) else {
        return value;
    };
    s.parse::<f64>().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_binary_noise_at_15_digits() {
        assert_eq!(to_precision(1.005 * 100.0, EXCEL_PRECISION), 100.5);
        assert_eq!(to_precision((0.1 + 0.7) * 10.0, EXCEL_PRECISION), 8.0);
        assert_eq!(
            to_precision(-0.0, EXCEL_PRECISION).to_bits(),
            0.0f64.to_bits()
        );
        assert!(to_precision(f64::NAN, EXCEL_PRECISION).is_nan());
        assert_eq!(to_precision(f64::INFINITY, EXCEL_PRECISION), f64::INFINITY);
        assert_eq!(to_precision(1.23, 0), 1.23);
    }
}
