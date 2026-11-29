//! BIFF8 `BOUNDSHEET` (`BoundSheet8`, opcode `0x0085`) record codec (MS-XLS §2.4.27).
//!
//! Clean-room implementation directly from MS-XLS §2.4.27 (`BoundSheet8`: 4-byte `lbPlyPos`,
//! 1-byte `hsState`, 1-byte `dt` sheet kind, and `ShortXLUnicodeString` `stName` per MS-XLS §2.5.240).

use crate::sheet_styling::SheetState;

/// MS-XLS §2.4.27 `BoundSheet8` BIFF8 record opcode.
pub(crate) const BOUNDSHEET: u16 = 0x0085;

/// MS-XLS sheet name limit (`ShortXLUnicodeString` `cch` <= 31 characters).
const MAX_SHEET_NAME_UNITS: usize = 31;

/// Appends a BIFF8 `BoundSheet8` record (`0x0085`) for a worksheet named `name` (capped at 31
/// UTF-16 code units per MS-XLS §2.5.240) with visibility `state`.
/// Returns the byte offset in `stream` where the 4-byte `lbPlyPos` offset field starts so the
/// caller can back-patch the worksheet `BOF` position once written.
pub(crate) fn push(stream: &mut Vec<u8>, name: &str, state: SheetState) -> usize {
    let mut wide_buf = [0u16; MAX_SHEET_NAME_UNITS];
    let mut unit_count = 0usize;
    let mut ascii_only = true;
    for unit in name.encode_utf16().take(MAX_SHEET_NAME_UNITS) {
        wide_buf[unit_count] = unit;
        ascii_only &= unit <= 0x007F;
        unit_count += 1;
    }

    let name_bytes = if ascii_only {
        unit_count
    } else {
        unit_count * 2
    };
    let payload_len = (8 + name_bytes) as u16;

    stream.extend_from_slice(&BOUNDSHEET.to_le_bytes());
    stream.extend_from_slice(&payload_len.to_le_bytes());

    let lb_ply_pos_offset = stream.len();
    stream.extend_from_slice(&0u32.to_le_bytes()); // lbPlyPos (patched after Globals EOF)
    stream.push(state.biff()); // hsState: bits 0..1 visibility
    stream.push(0x00); // dt: 0x00 = worksheet / dialog sheet
    stream.push(unit_count as u8); // ShortXLUnicodeString.cch
    if ascii_only {
        stream.push(0x00); // grbit: fHighByte = 0 (compressed 8-bit)
        for &unit in &wide_buf[..unit_count] {
            stream.push(unit as u8);
        }
    } else {
        stream.push(0x01); // grbit: fHighByte = 1 (UTF-16LE)
        for &unit in &wide_buf[..unit_count] {
            stream.extend_from_slice(&unit.to_le_bytes());
        }
    }
    lb_ply_pos_offset
}

/// Returns `true` iff `payload` is a well-formed fixed-header `BoundSheet8` representing a
/// worksheet (`dt == 0x00`). Truncated payloads (`len < 8`) fail closed (`false`).
#[inline]
pub(crate) fn is_worksheet(payload: &[u8]) -> bool {
    payload.len() >= 8 && payload[5] == 0x00
}

/// Extracts `hsState` from a `BoundSheet8` record payload, failing safe to `Visible` if short.
#[inline]
pub(crate) fn state_of(payload: &[u8]) -> SheetState {
    payload
        .get(4)
        .copied()
        .map_or(SheetState::Visible, SheetState::from_biff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_worksheet_state_patch_offset_and_unicode_or_ascii_name() {
        for state in [
            SheetState::Visible,
            SheetState::Hidden,
            SheetState::VeryHidden,
        ] {
            let mut stream = vec![0xAA];
            let at = push(&mut stream, "시트1", state);
            assert_eq!(at, 5);
            assert_eq!(u16::from_le_bytes([stream[1], stream[2]]), BOUNDSHEET);
            let len = u16::from_le_bytes([stream[3], stream[4]]) as usize;
            assert_eq!(stream.len(), 5 + len);
            let payload = &stream[5..];
            assert!(is_worksheet(payload));
            assert_eq!(state_of(payload), state);
            assert_eq!(payload[6], 3);
            assert_eq!(payload[7], 0x01);

            let mut ascii_stream = Vec::new();
            let ascii_at = push(&mut ascii_stream, "Sheet1", state);
            assert_eq!(ascii_at, 4);
            let ascii_payload = &ascii_stream[4..];
            assert!(is_worksheet(ascii_payload));
            assert_eq!(state_of(ascii_payload), state);
            assert_eq!(ascii_payload[6], 6);
            assert_eq!(ascii_payload[7], 0x00);
            assert_eq!(&ascii_payload[8..], b"Sheet1");
        }
    }

    #[test]
    fn truncated_or_non_worksheet_boundsheet_fails_closed() {
        assert!(!is_worksheet(&[]));
        assert!(!is_worksheet(&[0u8; 7]));
        assert!(!is_worksheet(&[0, 0, 0, 0, 0, 0x02, 1, 0])); // chart sheet
        assert_eq!(state_of(&[0, 0, 0]), SheetState::Visible);
    }
}
