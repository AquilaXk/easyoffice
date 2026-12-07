//! Cleanroom ISO 32000-1 PDF object value parser (dictionaries, arrays, strings, names,
//! tokens, indirect references) and stream filter pipeline (`/FlateDecode`/`/Fl`,
//! `/ASCIIHexDecode`/`/AHx`, `/ASCII85Decode`/`/A85`) with fail-closed budgets.

use super::{
    apply_flate_decode_parms_at, dict_get, resolve_value, PdfIndirectObject, PdfObjValue,
    MAX_PDF_COLLECTION_LEN, MAX_PDF_NESTING_DEPTH, MAX_PDF_STREAM_DECODE_BYTES,
    MAX_PDF_STRING_BYTES,
};
use crate::pdf_stream_parser::{
    decode_pdf_name, is_pdf_delim_or_ws, is_standalone_pdf_kw, skip_pdf_ws_and_comments,
    step_indexed_non_code_token, step_pdf_non_code_token, ParenJumpTable, PdfNonCodeKind,
};
use crate::EasyOfficeError;
use std::collections::HashMap;

pub(super) const MAX_FILTER_CHAIN_LEN: usize = 4;

type PdfValueParse = Result<Option<(PdfObjValue, usize)>, ()>;

const HEX_WS: u8 = 0xFD;
const HEX_EOD: u8 = 0xFE;
const HEX_BAD: u8 = 0xFF;

/// Static lookup table mapping each byte to its 4-bit hex digit, whitespace marker, or EOD.
const ASCII_HEX_LUT: [u8; 256] = {
    let mut table = [HEX_BAD; 256];
    let mut b = 0usize;
    while b < 256 {
        table[b] = match b as u8 {
            0x00 | 0x09 | 0x0A | 0x0C | 0x0D | 0x20 => HEX_WS,
            b'>' => HEX_EOD,
            b'0'..=b'9' => (b as u8) - b'0',
            b'A'..=b'F' => (b as u8) - b'A' + 10,
            b'a'..=b'f' => (b as u8) - b'a' + 10,
            _ => HEX_BAD,
        };
        b += 1;
    }
    table
};

/// Positional base-85 weights: `85^4, 85^3, 85^2, 85^1, 85^0`.
const POW85: [u64; 5] = [52_200_625, 614_125, 7_225, 85, 1];

struct PdfScanner<'a> {
    bytes: &'a [u8],
    paren_table: Option<&'a ParenJumpTable>,
    limit: usize,
}

impl<'a> PdfScanner<'a> {
    fn new(bytes: &'a [u8], paren_table: Option<&'a ParenJumpTable>, limit: usize) -> Self {
        Self {
            bytes,
            paren_table,
            limit,
        }
    }

    #[inline]
    fn has_dict_close(&self, pos: usize) -> bool {
        pos + 1 < self.limit && self.bytes[pos] == b'>' && self.bytes[pos + 1] == b'>'
    }

    #[inline]
    fn scan_regular_end(&self, from: usize) -> usize {
        let mut cursor = from;
        while cursor < self.limit && !is_pdf_delim_or_ws(self.bytes[cursor]) {
            cursor += 1;
        }
        cursor
    }

    fn read_value(&self, pos: usize, depth: usize) -> PdfValueParse {
        if depth > MAX_PDF_NESTING_DEPTH {
            return Err(());
        }
        let cur = skip_pdf_ws_and_comments(self.bytes, pos, self.limit);
        if cur >= self.limit {
            return Ok(None);
        }
        if cur + 1 < self.limit && self.bytes[cur] == b'<' && self.bytes[cur + 1] == b'<' {
            return self.read_dict(cur + 2, depth);
        }
        if self.has_dict_close(cur) || self.bytes[cur] == b']' {
            return Err(());
        }
        match self.bytes[cur] {
            b'[' => self.read_array(cur + 1, depth),
            b'(' | b'<' => self.read_string(cur),
            b'/' => {
                let end = self.scan_regular_end(cur + 1);
                Ok(Some((
                    PdfObjValue::Name(decode_pdf_name(&self.bytes[cur + 1..end])),
                    end,
                )))
            }
            b if is_pdf_delim_or_ws(b) => Err(()),
            _ => self.read_scalar_or_ref(cur, depth),
        }
    }

    fn read_dict(&self, mut cur: usize, depth: usize) -> PdfValueParse {
        let mut pairs = Vec::new();
        loop {
            cur = skip_pdf_ws_and_comments(self.bytes, cur, self.limit);
            if cur >= self.limit {
                return Err(());
            }
            if self.has_dict_close(cur) {
                return Ok(Some((PdfObjValue::Dict(pairs), cur + 2)));
            }
            if self.bytes[cur] != b'/' || pairs.len() >= MAX_PDF_COLLECTION_LEN {
                return Err(());
            }
            let key_end = self.scan_regular_end(cur + 1);
            let key = decode_pdf_name(&self.bytes[cur + 1..key_end]);
            let Some((val, next)) = self.read_value(key_end, depth + 1)? else {
                return Err(());
            };
            pairs.push((key, val));
            cur = next;
        }
    }

    fn read_array(&self, mut cur: usize, depth: usize) -> PdfValueParse {
        let mut elements = Vec::new();
        loop {
            cur = skip_pdf_ws_and_comments(self.bytes, cur, self.limit);
            if cur >= self.limit {
                return Err(());
            }
            if self.bytes[cur] == b']' {
                return Ok(Some((PdfObjValue::Array(elements), cur + 1)));
            }
            if elements.len() >= MAX_PDF_COLLECTION_LEN {
                return Err(());
            }
            let Some((val, next)) = self.read_value(cur, depth + 1)? else {
                return Err(());
            };
            elements.push(val);
            cur = next;
        }
    }

    fn read_string(&self, pos: usize) -> PdfValueParse {
        let step = match self.paren_table {
            Some(table) => {
                step_indexed_non_code_token(self.bytes, table, pos, self.limit)?.ok_or(())?
            }
            None => step_pdf_non_code_token(&self.bytes[..self.limit], pos)?.ok_or(())?,
        };
        match step.kind {
            PdfNonCodeKind::ParenString {
                inner_start,
                inner_end,
            } => {
                if inner_end.saturating_sub(inner_start) > MAX_PDF_STRING_BYTES {
                    return Err(());
                }
                Ok(Some((
                    PdfObjValue::ParenStr(self.bytes[inner_start..inner_end].to_vec()),
                    step.next_index,
                )))
            }
            PdfNonCodeKind::HexString {
                inner_start,
                inner_end,
            } => {
                if inner_end.saturating_sub(inner_start) > MAX_PDF_STRING_BYTES {
                    return Err(());
                }
                Ok(Some((
                    PdfObjValue::HexStr(self.bytes[inner_start..inner_end].to_vec()),
                    step.next_index,
                )))
            }
            _ => Err(()),
        }
    }

    fn try_read_indirect_ref(
        &self,
        obj_digits: &str,
        after_obj: usize,
    ) -> Result<Option<(PdfObjValue, usize)>, ()> {
        let gen_start = skip_pdf_ws_and_comments(self.bytes, after_obj, self.limit);
        if gen_start <= after_obj
            || gen_start >= self.limit
            || !self.bytes[gen_start].is_ascii_digit()
        {
            return Ok(None);
        }
        let mut gen_end = gen_start;
        while gen_end < self.limit && self.bytes[gen_end].is_ascii_digit() {
            gen_end += 1;
        }
        if gen_end != self.limit && !is_pdf_delim_or_ws(self.bytes[gen_end]) {
            return Ok(None);
        }
        let kw_pos = skip_pdf_ws_and_comments(self.bytes, gen_end, self.limit);
        if kw_pos <= gen_end || !is_standalone_pdf_kw(&self.bytes[..self.limit], kw_pos, b"R") {
            return Ok(None);
        }
        let gen_str = std::str::from_utf8(&self.bytes[gen_start..gen_end]).map_err(|_| ())?;
        Ok(match (obj_digits.parse::<u32>(), gen_str.parse::<u16>()) {
            (Ok(obj_num), Ok(gen_num)) => Some((PdfObjValue::Ref(obj_num, gen_num), kw_pos + 1)),
            _ => None,
        })
    }

    fn read_scalar_or_ref(&self, pos: usize, depth: usize) -> PdfValueParse {
        let end = self.scan_regular_end(pos);
        let tok = &self.bytes[pos..end];
        match tok {
            b"null" => return Ok(Some((PdfObjValue::Null, end))),
            b"true" => return Ok(Some((PdfObjValue::Bool(true), end))),
            b"false" => return Ok(Some((PdfObjValue::Bool(false), end))),
            b"endobj" if depth == 0 => return Ok(None),
            b"endobj" | b"stream" | b"endstream" | b"xref" | b"trailer" | b"startxref" => {
                return Err(())
            }
            _ => {}
        }
        let text = std::str::from_utf8(tok).map_err(|_| ())?;
        if tok.iter().all(u8::is_ascii_digit) {
            if let Some(reference) = self.try_read_indirect_ref(text, end)? {
                return Ok(Some(reference));
            }
        }
        if let Ok(n) = text.parse::<i64>() {
            return Ok(Some((PdfObjValue::Int(n), end)));
        }
        let has_numeric_syntax = tok
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
            && tok.iter().any(u8::is_ascii_digit);
        if has_numeric_syntax {
            if let Ok(v) = text.parse::<f64>() {
                if v.is_finite() {
                    return Ok(Some((PdfObjValue::Real(v), end)));
                }
            }
        }
        Err(())
    }
}

pub(in crate::text_pdf_codecs) fn parse_pdf_value_with_table(
    bytes: &[u8],
    paren_table: Option<&ParenJumpTable>,
    pos: usize,
    limit: usize,
    depth: usize,
) -> PdfValueParse {
    PdfScanner::new(bytes, paren_table, limit).read_value(pos, depth)
}

#[inline]
fn is_pdf_filter_ws(b: u8) -> bool {
    matches!(b, 0x00 | 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

fn decode_ascii_hex_stream(input: &[u8], max_out: usize) -> Result<Vec<u8>, EasyOfficeError> {
    let mut out = Vec::with_capacity((input.len() / 2).min(max_out).min(65_536));
    let mut pending_hi: Option<u8> = None;
    for &b in input {
        match ASCII_HEX_LUT[usize::from(b)] {
            HEX_WS => {}
            HEX_EOD => break,
            HEX_BAD => {
                return Err(EasyOfficeError::CorruptedContainer(
                    "PDF ASCIIHexDecode 스트림에 유효하지 않은 16진수 바이트가 있습니다."
                        .to_string(),
                ));
            }
            nibble => match pending_hi.take() {
                Some(hi) => {
                    if out.len() >= max_out {
                        return Err(EasyOfficeError::ResourceBudgetExceeded(
                            "PDF ASCIIHexDecode 스트림 바이트 예산을 초과했습니다.".to_string(),
                        ));
                    }
                    out.push((hi << 4) | nibble);
                }
                None => pending_hi = Some(nibble),
            },
        }
    }
    if let Some(hi) = pending_hi {
        if out.len() >= max_out {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "PDF ASCIIHexDecode 스트림 바이트 예산을 초과했습니다.".to_string(),
            ));
        }
        out.push(hi << 4);
    }
    Ok(out)
}

fn push_ascii85_group(
    digits: [u8; 5],
    emit_len: usize,
    max_out: usize,
    out: &mut Vec<u8>,
) -> Result<(), EasyOfficeError> {
    let sum = digits
        .iter()
        .zip(POW85.iter())
        .map(|(&d, &w)| u64::from(d) * w)
        .sum::<u64>();
    let Ok(word) = u32::try_from(sum) else {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF ASCII85Decode 5-튜플 값이 32비트 상한을 초과했습니다.".to_string(),
        ));
    };
    if out.len().saturating_add(emit_len) > max_out {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "PDF ASCII85Decode 스트림 바이트 예산을 초과했습니다.".to_string(),
        ));
    }
    out.extend_from_slice(&word.to_be_bytes()[..emit_len]);
    Ok(())
}

fn decode_ascii85_stream(input: &[u8], max_out: usize) -> Result<Vec<u8>, EasyOfficeError> {
    let mut out = Vec::with_capacity((input.len() * 4 / 5).min(max_out).min(65_536));
    let mut group = [b'u' - b'!'; 5];
    let mut count = 0usize;
    let mut idx = 0usize;
    while idx < input.len() {
        let b = input[idx];
        idx += 1;
        if is_pdf_filter_ws(b) {
            continue;
        }
        if b == b'~' {
            while idx < input.len() && is_pdf_filter_ws(input[idx]) {
                idx += 1;
            }
            if input.get(idx) != Some(&b'>') {
                return Err(EasyOfficeError::CorruptedContainer(
                    "PDF ASCII85Decode EOD 마커('~>')가 손상되었습니다.".to_string(),
                ));
            }
            break;
        }
        if b == b'z' {
            if count != 0 {
                return Err(EasyOfficeError::CorruptedContainer(
                    "PDF ASCII85Decode 5-튜플 내부에 'z'가 위치할 수 없습니다.".to_string(),
                ));
            }
            if out.len().saturating_add(4) > max_out {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "PDF ASCII85Decode 스트림 바이트 예산을 초과했습니다.".to_string(),
                ));
            }
            out.extend_from_slice(&[0u8; 4]);
            continue;
        }
        if !(b'!'..=b'u').contains(&b) {
            return Err(EasyOfficeError::CorruptedContainer(
                "PDF ASCII85Decode 스트림에 유효하지 않은 바이트가 있습니다.".to_string(),
            ));
        }
        group[count] = b - b'!';
        count += 1;
        if count == 5 {
            push_ascii85_group(group, 4, max_out, &mut out)?;
            group = [b'u' - b'!'; 5];
            count = 0;
        }
    }
    if count == 1 {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF ASCII85Decode 마지막 튜플 바이트 수가 1일 수 없습니다.".to_string(),
        ));
    }
    if count > 1 {
        push_ascii85_group(group, count - 1, max_out, &mut out)?;
    }
    Ok(out)
}

/// Decodes a PDF stream's `/Filter` pipeline (up to [`MAX_FILTER_CHAIN_LEN`] stages).
/// Returns `Ok(None)` when the stream has no `/Filter`.
pub(in crate::text_pdf_codecs) fn decode_pdf_stream_filters(
    raw_stream: &[u8],
    entries: &[(String, PdfObjValue)],
    objects: &HashMap<(u32, u16), PdfIndirectObject>,
    remaining_budget: &mut usize,
) -> Result<Option<Vec<u8>>, EasyOfficeError> {
    let Some(raw_filter) = dict_get(entries, "/Filter") else {
        return Ok(None);
    };
    let Some(filter_val) = resolve_value(raw_filter, objects) else {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF 스트림 /Filter 간접 참조를 해석할 수 없습니다.".to_string(),
        ));
    };
    let filters: Vec<&str> = match filter_val {
        PdfObjValue::Null => return Ok(None),
        PdfObjValue::Name(n) => vec![n.as_str()],
        PdfObjValue::Array(arr) if arr.is_empty() => return Ok(None),
        PdfObjValue::Array(arr) => {
            if arr.len() > MAX_FILTER_CHAIN_LEN {
                return Err(EasyOfficeError::ResourceBudgetExceeded(
                    "PDF 스트림 /Filter 체인 길이가 상한(4)을 초과했습니다.".to_string(),
                ));
            }
            let mut names = Vec::with_capacity(arr.len());
            for item in arr {
                match resolve_value(item, objects) {
                    Some(PdfObjValue::Name(n)) => names.push(n.as_str()),
                    None => {
                        return Err(EasyOfficeError::CorruptedContainer(
                            "PDF 스트림 /Filter 배열 원소 간접 참조를 해석할 수 없습니다."
                                .to_string(),
                        ))
                    }
                    _ => {
                        return Err(EasyOfficeError::CorruptedContainer(
                            "지원하지 않는 PDF 스트림 필터 배열입니다.".to_string(),
                        ))
                    }
                }
            }
            names
        }
        _ => {
            return Err(EasyOfficeError::CorruptedContainer(
                "지원하지 않는 PDF 스트림 필터입니다.".to_string(),
            ))
        }
    };
    let mut current: Option<Vec<u8>> = None;
    for (stage_idx, &filter_name) in filters.iter().enumerate() {
        let cap = MAX_PDF_STREAM_DECODE_BYTES.min(*remaining_budget);
        let input: &[u8] = current.as_deref().unwrap_or(raw_stream);
        match filter_name {
            "/FlateDecode" | "/Fl" => {
                let inflated = match crate::deflate::inflate_auto(input, cap) {
                    Ok(d) => d,
                    Err(e @ EasyOfficeError::ResourceBudgetExceeded(_)) => return Err(e),
                    Err(_) => {
                        return Err(EasyOfficeError::CorruptedContainer(
                            "PDF FlateDecode 스트림 압축 해제에 실패했습니다.".to_string(),
                        ))
                    }
                };
                *remaining_budget = remaining_budget.saturating_sub(inflated.len());
                let decoded = apply_flate_decode_parms_at(
                    inflated,
                    entries,
                    stage_idx,
                    filters.len(),
                    objects,
                )
                .map_err(|detail| EasyOfficeError::CorruptedContainer(detail.to_string()))?;
                current = Some(decoded);
            }
            "/ASCIIHexDecode" | "/AHx" => {
                let decoded = decode_ascii_hex_stream(input, cap)?;
                *remaining_budget = remaining_budget.saturating_sub(decoded.len());
                current = Some(decoded);
            }
            "/ASCII85Decode" | "/A85" => {
                let decoded = decode_ascii85_stream(input, cap)?;
                *remaining_budget = remaining_budget.saturating_sub(decoded.len());
                current = Some(decoded);
            }
            _ => {
                return Err(EasyOfficeError::CorruptedContainer(
                    "지원하지 않는 PDF 스트림 필터입니다.".to_string(),
                ))
            }
        }
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_hex_ascii85_and_chained_filter_pipeline() {
        let objects = HashMap::new();
        let mut budget = 1024 * 1024;
        let ahx_entries = vec![(
            "/Filter".to_string(),
            PdfObjValue::Name("/ASCIIHexDecode".to_string()),
        )];
        let decoded_hex =
            decode_pdf_stream_filters(b"48 65 6C 6C 6F 21>", &ahx_entries, &objects, &mut budget)
                .unwrap()
                .unwrap();
        assert_eq!(decoded_hex, b"Hello!");

        let a85_entries = vec![(
            "/Filter".to_string(),
            PdfObjValue::Name("/ASCII85Decode".to_string()),
        )];
        let decoded_a85 =
            decode_pdf_stream_filters(b"87cURD]i,\"Ebo80~>", &a85_entries, &objects, &mut budget)
                .unwrap()
                .unwrap();
        assert_eq!(decoded_a85, b"Hello World!");

        // 'z' zero-group expansion
        let decoded_z = decode_pdf_stream_filters(b"z~>", &a85_entries, &objects, &mut budget)
            .unwrap()
            .unwrap();
        assert_eq!(decoded_z, &[0, 0, 0, 0]);

        // Multi-stage [/ASCIIHexDecode /FlateDecode] pipeline
        let compressed = crate::deflate::deflate_zlib(b"BT (FilterChainOK) Tj ET");
        let hex_encoded: String = compressed.iter().map(|b| format!("{b:02X}")).collect();
        let chain_entries = vec![(
            "/Filter".to_string(),
            PdfObjValue::Array(vec![
                PdfObjValue::Name("/AHx".to_string()),
                PdfObjValue::Name("/Fl".to_string()),
            ]),
        )];
        let chained = decode_pdf_stream_filters(
            hex_encoded.as_bytes(),
            &chain_entries,
            &objects,
            &mut budget,
        )
        .unwrap()
        .unwrap();
        assert_eq!(chained, b"BT (FilterChainOK) Tj ET");

        // Multi-stage [/ASCII85Decode /FlateDecode] pipeline
        let mut a85_buf = Vec::new();
        for chunk in compressed.chunks(4) {
            let mut block = [0u8; 4];
            block[..chunk.len()].copy_from_slice(chunk);
            let mut val = u32::from_be_bytes(block) as u64;
            let mut digits = [0u8; 5];
            for d in digits.iter_mut().rev() {
                *d = (val % 85) as u8 + b'!';
                val /= 85;
            }
            a85_buf.extend_from_slice(&digits[..chunk.len() + 1]);
        }
        a85_buf.extend_from_slice(b"~>");
        let a85_flate_entries = vec![(
            "/Filter".to_string(),
            PdfObjValue::Array(vec![
                PdfObjValue::Name("/ASCII85Decode".to_string()),
                PdfObjValue::Name("/FlateDecode".to_string()),
            ]),
        )];
        let chained_a85 =
            decode_pdf_stream_filters(&a85_buf, &a85_flate_entries, &objects, &mut budget)
                .unwrap()
                .unwrap();
        assert_eq!(chained_a85, b"BT (FilterChainOK) Tj ET");

        // Reject filter chains longer than MAX_FILTER_CHAIN_LEN (4)
        let too_long_entries = vec![(
            "/Filter".to_string(),
            PdfObjValue::Array(vec![
                PdfObjValue::Name("/AHx".to_string()),
                PdfObjValue::Name("/AHx".to_string()),
                PdfObjValue::Name("/AHx".to_string()),
                PdfObjValue::Name("/AHx".to_string()),
                PdfObjValue::Name("/AHx".to_string()),
            ]),
        )];
        assert!(matches!(
            decode_pdf_stream_filters(b"30>", &too_long_entries, &objects, &mut budget),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
    }

    #[test]
    fn hostile_pdf_collection_len_and_string_bytes_fail_closed() {
        let huge_arr = format!("[{}]", "0 ".repeat(16_385));
        assert!(
            parse_pdf_value_with_table(huge_arr.as_bytes(), None, 0, huge_arr.len(), 0).is_err()
        );

        let huge_dict = format!("<<{}>>", "/A 0 ".repeat(16_385));
        assert!(
            parse_pdf_value_with_table(huge_dict.as_bytes(), None, 0, huge_dict.len(), 0).is_err()
        );

        let mut huge_str = Vec::with_capacity((1024 * 1024) + 3);
        huge_str.push(b'(');
        huge_str.resize((1024 * 1024) + 2, b'A');
        huge_str.push(b')');
        assert!(parse_pdf_value_with_table(&huge_str, None, 0, huge_str.len(), 0).is_err());
    }
}
