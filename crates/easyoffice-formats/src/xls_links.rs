//! BIFF8 worksheet hyperlinks (PD-223): clean-room `HLink` (`0x01B8`, MS-XLS §2.4.140),
//! `HLinkTooltip` (`0x0800`, MS-XLS §2.4.141), and `HyperlinkObject` / `URLMoniker`
//! (`MS-OSHARED §2.3.7`).
//!
//! All length prefixes and character counts are validated fail-closed against the containing
//! BIFF8 record slice and `MAX_BIFF8_RECORD_DATA_LEN` before decoding; unsupported moniker types
//! (file/UNC paths) are safely declined without allocation amplification.

use crate::sheet_links::{CellLink, LinkAllowance, LinkCollector, SheetLinks};
use crate::utf16_swar::decode_utf16le_swar;
use crate::{CellBox, EasyOfficeError, MAX_BIFF8_COL, MAX_BIFF8_RECORD_DATA_LEN, MAX_BIFF8_ROW};

/// MS-XLS §2.4.140 `HLink` BIFF8 opcode.
pub(crate) const HLINK: u16 = 0x01B8;
/// MS-XLS §2.4.141 `HLinkTooltip` BIFF8 future-record opcode.
pub(crate) const HLINK_TOOLTIP: u16 = 0x0800;

/// MS-OSHARED §2.3.7.1 standard hyperlink CLSID `{79EAC9D0-BAF9-11CE-8C82-00AA004BA90B}`.
const STD_LINK_CLSID: [u8; 16] = [
    0xD0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B,
];
/// MS-OSHARED §2.3.7.6 URL moniker CLSID `{79EAC9E0-BAF9-11CE-8C82-00AA004BA90B}`.
const URL_MONIKER_CLSID: [u8; 16] = [
    0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0x00, 0xAA, 0x00, 0x4B, 0xA9, 0x0B,
];
/// MS-OSHARED §2.3.7.6 trailing serial GUID + version + default URI flags (`0x0000_ABA5`).
const URL_MONIKER_TAIL: [u8; 24] = [
    0x79, 0x58, 0x81, 0xF4, 0x3B, 0x1D, 0x7F, 0x48, 0xAF, 0x2C, 0x82, 0x5D, 0xC4, 0x85, 0x27, 0x63,
    0x00, 0x00, 0x00, 0x00, 0xA5, 0xAB, 0x00, 0x00,
];

const STREAM_VERSION: u32 = 2;
const HLSTMF_HAS_MONIKER: u32 = 0x0001;
const HLSTMF_IS_ABSOLUTE: u32 = 0x0002;
const HLSTMF_HAS_LOCATION_STR: u32 = 0x0008;
const HLSTMF_HAS_DISPLAY_NAME: u32 = 0x0010;
const HLSTMF_HAS_GUID: u32 = 0x0020;
const HLSTMF_HAS_CREATION_TIME: u32 = 0x0040;
const HLSTMF_HAS_FRAME_NAME: u32 = 0x0080;
const HLSTMF_MONIKER_SAVED_AS_STR: u32 = 0x0100;

/// Fixed `HLink` header length: `Ref8U` (8B) + `CLSID` (16B).
const FIXED_HEADER_LEN: usize = 8 + 16;

// ---- BIFF8 stream reader ----

struct BiffCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BiffCursor<'a> {
    #[inline]
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    #[inline]
    fn read_u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    #[inline]
    fn read_u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Reads an `XLUnicodeStringNoCch` / `HyperlinkString` (`cch` including NUL + UTF-16LE units).
    fn read_hyperlink_string(&mut self) -> Option<String> {
        let char_count = usize::try_from(self.read_u32()?).ok()?;
        let byte_len = char_count.checked_mul(2)?;
        if byte_len > MAX_BIFF8_RECORD_DATA_LEN {
            return None;
        }
        decode_nul_terminated_utf16(self.take(byte_len)?)
    }
}

/// Scans an even-length byte slice up to the first UTF-16LE NUL code unit (`0x0000`), requiring
/// NUL presence, and decodes via SWAR UTF-16LE decoder.
fn decode_nul_terminated_utf16(bytes: &[u8]) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let nul_byte_pos = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .position(|&unit| unit == [0, 0])
        .map(|idx| idx * 2)?;
    decode_utf16le_swar(&bytes[..nul_byte_pos]).ok()
}

/// Decodes a `Ref8U` range (`rowFirst`, `rowLast`, `colFirst`, `colLast`) within the BIFF8 grid.
fn read_ref8u(cursor: &mut BiffCursor) -> Option<CellBox> {
    let row0 = cursor.read_u16()?;
    let row1 = cursor.read_u16()?;
    let col0 = cursor.read_u16()?;
    let col1 = cursor.read_u16()?;
    let within_grid = u32::from(row1) <= MAX_BIFF8_ROW && u32::from(col1) <= MAX_BIFF8_COL;
    (row0 <= row1 && col0 <= col1 && within_grid).then(|| CellBox {
        row0: row0.into(),
        col0: col0.into(),
        row1: row1.into(),
        col1: col1.into(),
    })
}

/// Parses an MS-OSHARED §2.3.7.1 `HyperlinkObject` following `Ref8U`.
fn parse_hyperlink_object(cursor: &mut BiffCursor) -> Option<String> {
    if cursor.take(16)? != STD_LINK_CLSID || cursor.read_u32()? != STREAM_VERSION {
        return None;
    }
    let flags = cursor.read_u32()?;
    if flags & HLSTMF_HAS_DISPLAY_NAME != 0 {
        cursor.read_hyperlink_string()?;
    }
    if flags & HLSTMF_HAS_FRAME_NAME != 0 {
        cursor.read_hyperlink_string()?;
    }
    let moniker_url = if flags & HLSTMF_HAS_MONIKER != 0 {
        Some(if flags & HLSTMF_MONIKER_SAVED_AS_STR != 0 {
            cursor.read_hyperlink_string()?
        } else {
            parse_url_moniker(cursor)?
        })
    } else {
        None
    };
    let location = if flags & HLSTMF_HAS_LOCATION_STR != 0 {
        Some(cursor.read_hyperlink_string()?)
    } else {
        None
    };
    if flags & HLSTMF_HAS_GUID != 0 {
        let _ = cursor.take(16)?;
    }
    if flags & HLSTMF_HAS_CREATION_TIME != 0 {
        let _ = cursor.take(8)?;
    }
    match (moniker_url, location) {
        (Some(url), Some(frag)) if !frag.is_empty() => Some(format!("{url}#{frag}")),
        (Some(url), _) => Some(url),
        (None, Some(frag)) => Some(format!("#{frag}")),
        (None, None) => None,
    }
}

/// Parses an MS-OSHARED §2.3.7.6 `URLMoniker`: matching CLSID + bounded byte length + UTF-16LE URL
/// terminated by NUL and optional 24-byte `URL_MONIKER_TAIL`.
fn parse_url_moniker(cursor: &mut BiffCursor) -> Option<String> {
    if cursor.take(16)? != URL_MONIKER_CLSID {
        return None;
    }
    let byte_len = usize::try_from(cursor.read_u32()?).ok()?;
    if byte_len > MAX_BIFF8_RECORD_DATA_LEN {
        return None;
    }
    let moniker = cursor.take(byte_len)?;
    let url_end_with_nul = moniker
        .as_chunks::<2>()
        .0
        .iter()
        .position(|&unit| unit == [0, 0])
        .map(|idx| (idx + 1) * 2)?;
    let tail_len = moniker.len() - url_end_with_nul;
    if tail_len != 0 && tail_len != URL_MONIKER_TAIL.len() {
        return None;
    }
    decode_nul_terminated_utf16(&moniker[..url_end_with_nul])
}

/// Collects worksheet hyperlinks across BIFF8 worksheet substreams, pairing each `HLink`
/// (`0x01B8`) with an immediately following matching `HLinkTooltip` (`0x0800`).
#[derive(Default)]
pub(crate) struct XlsLinkReader {
    allowance: LinkAllowance,
    current: LinkCollector,
    full: bool,
    pending: Option<(CellBox, String)>,
    done: Vec<LinkCollector>,
}

impl XlsLinkReader {
    /// Flushes any pending `HLink` without a tooltip when the next record is not `HLinkTooltip`.
    #[inline]
    pub(crate) fn before(&mut self, opcode: u16) {
        if opcode != HLINK_TOOLTIP {
            self.flush("");
        }
    }

    fn flush(&mut self, tip: &str) {
        if let Some((area, target)) = self.pending.take() {
            if !self
                .current
                .add_area(&mut self.allowance, area, &target, tip)
            {
                self.full = true;
            }
        }
    }

    /// Decodes a BIFF8 `HLink` payload (`0x01B8`).
    pub(crate) fn hlink(&mut self, data: &[u8]) {
        if self.full {
            self.current.rejected = self.current.rejected.saturating_add(1);
            return;
        }
        let mut cursor = BiffCursor::new(data);
        match read_ref8u(&mut cursor).zip(parse_hyperlink_object(&mut cursor)) {
            Some(parsed) => self.pending = Some(parsed),
            None => self.current.rejected = self.current.rejected.saturating_add(1),
        }
    }

    /// Attaches a BIFF8 `HLinkTooltip` (`0x0800`) screen tip if its range matches the pending link.
    pub(crate) fn tooltip(&mut self, data: &[u8]) {
        let Some((area, text)) = parse_tooltip_payload(data) else {
            return;
        };
        if self
            .pending
            .as_ref()
            .is_some_and(|(waiting, _)| *waiting == area)
        {
            self.flush(&text);
        }
    }

    /// Finalizes the current worksheet substream.
    pub(crate) fn end_sheet(&mut self) {
        self.flush("");
        self.full = false;
        self.done.push(std::mem::take(&mut self.current));
    }

    /// Returns per-sheet collectors in sheet order.
    pub(crate) fn finish(mut self) -> Vec<LinkCollector> {
        self.flush("");
        self.done
    }
}

fn parse_tooltip_payload(data: &[u8]) -> Option<(CellBox, String)> {
    let mut cursor = BiffCursor::new(data);
    if cursor.read_u16()? != HLINK_TOOLTIP {
        return None;
    }
    let _grbit_frt = cursor.read_u16()?;
    let area = read_ref8u(&mut cursor)?;
    let tail = &data[cursor.pos..];
    let even = &tail[..tail.len() & !1];
    let nul_pos = even
        .as_chunks::<2>()
        .0
        .iter()
        .position(|&unit| unit == [0, 0])
        .map_or(even.len(), |idx| idx * 2);
    let tip = decode_utf16le_swar(&even[..nul_pos]).ok()?;
    Some((area, tip))
}

// ---- BIFF8 stream writer ----

fn write_hyperlink_string(out: &mut Vec<u8>, text: &str) {
    let char_count = text.encode_utf16().count() + 1;
    out.extend_from_slice(&(char_count as u32).to_le_bytes());
    for unit in text.encode_utf16().chain(std::iter::once(0u16)) {
        out.extend_from_slice(&unit.to_le_bytes());
    }
}

#[inline]
fn write_biff_record(stream: &mut Vec<u8>, opcode: u16, data: &[u8]) {
    stream.extend_from_slice(&opcode.to_le_bytes());
    stream.extend_from_slice(&(data.len() as u16).to_le_bytes());
    stream.extend_from_slice(data);
}

#[inline]
fn write_single_cell_ref8u(out: &mut Vec<u8>, row: u16, col: u16) {
    for unit in [row, row, col, col] {
        out.extend_from_slice(&unit.to_le_bytes());
    }
}

fn build_hlink_payload(row: u16, col: u16, target: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(FIXED_HEADER_LEN + 64 + target.len() * 2);
    write_single_cell_ref8u(&mut out, row, col);
    out.extend_from_slice(&STD_LINK_CLSID);
    out.extend_from_slice(&STREAM_VERSION.to_le_bytes());
    match target.strip_prefix('#') {
        Some(location) => {
            out.extend_from_slice(&HLSTMF_HAS_LOCATION_STR.to_le_bytes());
            write_hyperlink_string(&mut out, location);
        }
        None => {
            out.extend_from_slice(&(HLSTMF_HAS_MONIKER | HLSTMF_IS_ABSOLUTE).to_le_bytes());
            out.extend_from_slice(&URL_MONIKER_CLSID);
            let unit_count = target.encode_utf16().count() + 1;
            let moniker_len = (unit_count * 2 + URL_MONIKER_TAIL.len()) as u32;
            out.extend_from_slice(&moniker_len.to_le_bytes());
            for unit in target.encode_utf16().chain(std::iter::once(0u16)) {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out.extend_from_slice(&URL_MONIKER_TAIL);
        }
    }
    out
}

fn build_tooltip_payload(row: u16, col: u16, tip: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + tip.len() * 2 + 2);
    out.extend_from_slice(&HLINK_TOOLTIP.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    write_single_cell_ref8u(&mut out, row, col);
    for unit in tip.encode_utf16().chain(std::iter::once(0u16)) {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Checks whether a single `CellLink`'s `HLink` and optional `HLinkTooltip` fit inside BIFF8's
/// 8,224-byte single-record ceiling (`MAX_BIFF8_RECORD_DATA_LEN`).
pub(crate) fn fits(link: &CellLink) -> bool {
    let units = |s: &str| s.encode_utf16().count() + 1;
    let link_len = match link.target.strip_prefix('#') {
        Some(location) => FIXED_HEADER_LEN + 4 + 4 + 4 + units(location) * 2,
        None => {
            FIXED_HEADER_LEN
                + 4
                + 4
                + URL_MONIKER_CLSID.len()
                + 4
                + units(&link.target) * 2
                + URL_MONIKER_TAIL.len()
        }
    };
    let tip_len = if link.tip.is_empty() {
        0
    } else {
        12 + units(&link.tip) * 2
    };
    link_len.max(tip_len) <= MAX_BIFF8_RECORD_DATA_LEN
}

/// Serializes all hyperlinks in `links` into a BIFF8 worksheet substream.
pub(crate) fn write_links(stream: &mut Vec<u8>, links: &SheetLinks) -> Result<(), EasyOfficeError> {
    for (&(row, col), link) in links {
        if row > MAX_BIFF8_ROW || col > MAX_BIFF8_COL {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "BIFF8 하이퍼링크 칸(row={row}, col={col})이 명세 상한(row<={MAX_BIFF8_ROW}, col<={MAX_BIFF8_COL})을 초과했습니다."
            )));
        }
        if !fits(link) {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "BIFF8 하이퍼링크 칸(row={row}, col={col})의 레코드가 {MAX_BIFF8_RECORD_DATA_LEN}바이트를 넘습니다."
            )));
        }
        let (r16, c16) = (row as u16, col as u16);
        write_biff_record(stream, HLINK, &build_hlink_payload(r16, c16, &link.target));
        if !link.tip.is_empty() {
            write_biff_record(
                stream,
                HLINK_TOOLTIP,
                &build_tooltip_payload(r16, c16, &link.tip),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlink_parses_optional_guid_and_creation_time_and_rejects_bad_moniker() {
        let mut payload = Vec::new();
        write_single_cell_ref8u(&mut payload, 2, 3);
        payload.extend_from_slice(&STD_LINK_CLSID);
        payload.extend_from_slice(&STREAM_VERSION.to_le_bytes());
        payload.extend_from_slice(
            &(HLSTMF_HAS_LOCATION_STR | HLSTMF_HAS_GUID | HLSTMF_HAS_CREATION_TIME).to_le_bytes(),
        );
        write_hyperlink_string(&mut payload, "Sheet2!B4");
        payload.extend_from_slice(&[0x55; 16]); // GUID
        payload.extend_from_slice(&[0x77; 8]); // FILETIME

        let mut reader = XlsLinkReader::default();
        reader.hlink(&payload);
        reader.end_sheet();
        let done = reader.finish();
        assert_eq!(done[0].rejected, 0);
        assert_eq!(done[0].links[&(2, 3)].target, "#Sheet2!B4");

        // Wrong moniker CLSID fails closed cleanly.
        let mut bad = Vec::new();
        write_single_cell_ref8u(&mut bad, 0, 0);
        bad.extend_from_slice(&STD_LINK_CLSID);
        bad.extend_from_slice(&STREAM_VERSION.to_le_bytes());
        bad.extend_from_slice(&HLSTMF_HAS_MONIKER.to_le_bytes());
        bad.extend_from_slice(&[0xFF; 16]);
        bad.extend_from_slice(&4u32.to_le_bytes());
        bad.extend_from_slice(&[0, 0, 0, 0]);
        let mut reader = XlsLinkReader::default();
        reader.hlink(&bad);
        reader.end_sheet();
        assert_eq!(reader.finish()[0].rejected, 1);
    }
}
