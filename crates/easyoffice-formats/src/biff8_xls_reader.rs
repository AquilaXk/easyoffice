//! MS-XLS BIFF8 binary workbook stream reader (`Workbook` / `Book` OLE2 substreams).
//!
//! Decodes workbook globals (`BOUNDSHEET 0x0085`, `SST 0x00FC` + `CONTINUE 0x003C`, `FILEPASS`)
//! and worksheet cell records (`LABELSST`, `LABEL`, `NUMBER`, `RK`, `MULRK`, `BOOLERR`, `FORMULA`,
//! `STRING`) directly from `[MS-XLS]`, maintaining sparse [`CellValueKind`] deltas on
//! [`SheetStyling`] and bounded decoded byte totals (`DecodeBudget`).

use crate::biff8_formula::{formula_text, FORMULA_FIXED_LEN};
use crate::biff8_xls_codec::LegacyXlsPayload;
use crate::cell_type::{biff8_error_code, biff8_error_str, pack_cell_pos, CellValueKind};
use crate::decode_budget::DecodeBudget;
use crate::ole2_codec::{
    decode_utf16le, read_u16_le, read_u32_le, read_u64_le, Ole2ContainerCodec,
};
use crate::pages_proto::FastU64Map;
use crate::sheet_links::xls_links::{self, XlsLinkReader};
use crate::sheet_links::LinkCollector;
use crate::sheet_styling::{SheetState, SheetStyling, MAX_STYLED_CELLS};
use crate::xls_boundsheet;
use crate::xls_layout::{RawXlsSheetLayout, XlsLayoutReader};
use crate::xls_sst_cursor::SstContinueCursor;
use crate::xls_styles::{XlsStyleReader, XlsStyles};
use crate::{DocumentFormat, EasyOfficeError, LegacyOle2Codec};

const XLS_BUDGET_WHAT: &str = "XLS 셀 텍스트";
const XLS_SUBSTREAM_WORKSHEET: u16 = 0x0010;
const MAX_SST_STRINGS: usize = 262_144;

/// Payload slice bounds of a single BIFF8 record inside the `Workbook` stream.
#[derive(Clone, Copy)]
struct BiffSpan {
    start: usize,
    end: usize,
}

impl BiffSpan {
    #[inline]
    fn len(self) -> usize {
        self.end - self.start
    }
}

#[derive(Default)]
struct WorkbookScanner {
    boundsheet_names: Vec<String>,
    boundsheet_states: Vec<SheetState>,
    sst_strings: Vec<String>,
    sheets: Vec<LegacyXlsPayload>,
    sheet_cell_types: Vec<FastU64Map<CellValueKind>>,
    current_cells: Vec<(u32, u32, String)>,
    current_types: FastU64Map<CellValueKind>,
    in_worksheet: bool,
    last_formula_cell_idx: Option<usize>,
    budget: DecodeBudget,
    links: XlsLinkReader,
    styles: XlsStyleReader,
    layout: XlsLayoutReader,
}

type XlsWalkOutput = (
    Vec<LegacyXlsPayload>,
    Vec<LinkCollector>,
    XlsStyles,
    Vec<SheetState>,
    Vec<FastU64Map<CellValueKind>>,
    Vec<RawXlsSheetLayout>,
);

impl WorkbookScanner {
    fn record_kind(&mut self, row: u32, col: u32, raw: &str, kind: CellValueKind) {
        if raw.is_empty() {
            return;
        }
        // BIFF8 `BErr` lacks modern dynamic errors (`#SPILL!`, `#CALC!`, `#CONNECT!`, `#BLOCKED!`),
        // which are serialized as `LABELSST` and preserved as inferred `Error` on readback.
        if kind == CellValueKind::Text
            && CellValueKind::infer(raw) == CellValueKind::Error
            && biff8_error_code(raw).is_none()
        {
            return;
        }
        let packed = pack_cell_pos(row, col);
        if kind == CellValueKind::infer(raw) {
            self.current_types.remove(&packed);
        } else if self.current_types.len() < MAX_STYLED_CELLS
            || self.current_types.contains_key(&packed)
        {
            self.current_types.insert(packed, kind);
        }
    }

    fn push_typed_cell(
        &mut self,
        row: u32,
        col: u32,
        text: String,
        kind: CellValueKind,
    ) -> Result<(), EasyOfficeError> {
        self.budget.charge_cell(text.len(), XLS_BUDGET_WHAT)?;
        self.record_kind(row, col, &text, kind);
        self.current_cells.push((row, col, text));
        self.last_formula_cell_idx = None;
        Ok(())
    }

    fn end_substream(&mut self) {
        self.last_formula_cell_idx = None;
        if !self.in_worksheet {
            return;
        }
        let sheet_idx = self.sheets.len();
        let name = self
            .boundsheet_names
            .get(sheet_idx)
            .cloned()
            .unwrap_or_else(|| format!("Sheet{}", sheet_idx + 1));
        self.sheets.push(LegacyXlsPayload {
            sheet_name: name,
            cells: std::mem::take(&mut self.current_cells),
        });
        self.sheet_cell_types
            .push(std::mem::take(&mut self.current_types));
        self.links.end_sheet();
        self.styles.end_sheet();
        self.layout.end_sheet();
        self.in_worksheet = false;
    }

    fn finish(mut self) -> XlsWalkOutput {
        if self.sheets.is_empty()
            && (!self.current_cells.is_empty() || !self.boundsheet_names.is_empty())
        {
            let name = self
                .boundsheet_names
                .into_iter()
                .next()
                .unwrap_or_else(|| "Sheet1".to_string());
            self.sheets.push(LegacyXlsPayload {
                sheet_name: name,
                cells: self.current_cells,
            });
            self.sheet_cell_types.push(self.current_types);
            self.links.end_sheet();
            self.styles.end_sheet();
            self.layout.end_sheet();
        }
        let mut states = self.boundsheet_states;
        states.resize(self.sheets.len(), SheetState::Visible);
        if states.iter().all(|&s| s != SheetState::Visible) && !states.is_empty() {
            states[0] = SheetState::Visible;
        }
        (
            self.sheets,
            self.links.finish(),
            self.styles.finish(),
            states,
            self.sheet_cell_types,
            self.layout.finish(),
        )
    }
}

impl LegacyOle2Codec {
    fn parse_sst_chunks(chunks: &[&[u8]]) -> Result<Vec<String>, EasyOfficeError> {
        if chunks.is_empty() || chunks[0].len() < 8 {
            return Ok(Vec::new());
        }
        let unique_count = read_u32_le(chunks[0], 4)? as usize;
        let mut cursor = SstContinueCursor::new(chunks, 8);
        let mut sst_strings = Vec::with_capacity(unique_count.min(65_536));

        for _ in 0..unique_count.min(MAX_SST_STRINGS) {
            let Some(char_count_u16) = cursor.read_u16() else {
                break;
            };
            let Some(flags) = cursor.read_u8() else {
                break;
            };
            let rich_runs = if (flags & 0x08) != 0 {
                let Some(r) = cursor.read_u16() else {
                    break;
                };
                r as usize
            } else {
                0
            };
            let ext_rst_len = if (flags & 0x04) != 0 {
                let Some(ext) = cursor.read_u32() else {
                    break;
                };
                ext as usize
            } else {
                0
            };
            let is_utf16 = (flags & 0x01) != 0;
            let text = cursor.read_biff8_chars(char_count_u16 as usize, is_utf16)?;
            sst_strings.push(text);
            let skip_extra = rich_runs.saturating_mul(4).saturating_add(ext_rst_len);
            if !cursor.skip_raw_bytes(skip_extra) {
                break;
            }
        }
        Ok(sst_strings)
    }

    pub fn unpack_xls(bytes: &[u8]) -> Result<LegacyXlsPayload, EasyOfficeError> {
        let mut sheets = Self::unpack_xls_multi(bytes)?;
        if sheets.is_empty() {
            Ok(LegacyXlsPayload {
                sheet_name: "Sheet1".to_string(),
                cells: Vec::new(),
            })
        } else {
            Ok(sheets.remove(0))
        }
    }

    pub fn unpack_xls_multi(bytes: &[u8]) -> Result<Vec<LegacyXlsPayload>, EasyOfficeError> {
        Ok(Self::unpack_xls_walk(bytes)?.0)
    }

    /// Reads every BIFF8 worksheet alongside its styling, hyperlinks, formats, and layouts.
    pub fn unpack_xls_with_styling(
        bytes: &[u8],
    ) -> Result<(crate::OdsMultiUnpacked, Vec<(String, SheetStyling)>), EasyOfficeError> {
        let (payloads, collectors, styles, states, cell_types, layouts) =
            Self::unpack_xls_walk(bytes)?;
        let mut sheets = Vec::with_capacity(payloads.len());
        let mut stylings = Vec::with_capacity(payloads.len());
        let (num_fmts, rejected) = (styles.num_fmts, styles.num_fmts_rejected);
        let (fonts, fonts_rejected) = (styles.fonts, styles.fonts_rejected);
        let default_font = styles.default_font;
        let digit_px = default_font
            .as_ref()
            .map_or(crate::STANDARD_DIGIT_PX, crate::DefaultFont::digit_px);
        let date1904 = styles.date1904;
        let mut colors = styles.sheets.into_iter();
        let mut states = states.into_iter();
        let mut types = cell_types.into_iter();
        let mut layouts = layouts.into_iter();

        for (index, (payload, links)) in payloads.into_iter().zip(collectors).enumerate() {
            let mut styling = SheetStyling {
                cells: colors.next().unwrap_or_default(),
                cell_types: types.next().unwrap_or_default(),
                num_fmts: std::sync::Arc::clone(&num_fmts),
                num_fmts_rejected: if index == 0 { rejected } else { 0 },
                fonts: std::sync::Arc::clone(&fonts),
                fonts_rejected: if index == 0 { fonts_rejected } else { 0 },
                default_font: default_font.clone(),
                links: links.links,
                links_rejected: links.rejected,
                date1904: index == 0 && date1904,
                ..SheetStyling::default()
            };
            if let Some(layout) = layouts.next() {
                layout.resolve(default_font.as_ref(), digit_px, &mut styling);
            }
            states.next().unwrap_or_default().apply(&mut styling);
            stylings.push((payload.sheet_name.clone(), styling));
            sheets.push((payload.sheet_name, payload.cells));
        }
        Ok((sheets, stylings))
    }

    fn unpack_xls_walk(bytes: &[u8]) -> Result<XlsWalkOutput, EasyOfficeError> {
        let streams = Ole2ContainerCodec::unpack(bytes)?;
        let wb = streams
            .iter()
            .find(|s| s.name == "Workbook" || s.name == "Book")
            .ok_or_else(|| {
                EasyOfficeError::CorruptedContainer(
                    "BIFF8 필수 스트림 'Workbook'이 누락되었습니다.".to_string(),
                )
            })?;
        let data = wb.data.as_slice();
        if data.len() < 4 || read_u16_le(data, 0)? != Self::BIFF8_BOF {
            return Err(EasyOfficeError::CorruptedContainer(
                "BIFF8 BOF(0x0809) 시그니처 불일치".to_string(),
            ));
        }

        let mut scanner = WorkbookScanner::default();
        let mut offset = 0usize;
        while offset + 4 <= data.len() {
            let opcode = read_u16_le(data, offset)?;
            let rec_len = read_u16_le(data, offset + 2)? as usize;
            let start = offset + 4;
            let end = start.checked_add(rec_len).ok_or_else(|| {
                EasyOfficeError::CorruptedContainer("BIFF8 레코드 길이 오버플로".to_string())
            })?;
            if end > data.len() {
                return Err(EasyOfficeError::CorruptedContainer(
                    "BIFF8 레코드가 스트림 경계를 초과합니다.".to_string(),
                ));
            }
            offset = Self::apply_xls_record(&mut scanner, data, opcode, BiffSpan { start, end })?;
        }
        Ok(scanner.finish())
    }

    fn apply_xls_record(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        opcode: u16,
        rec: BiffSpan,
    ) -> Result<usize, EasyOfficeError> {
        let payload = &data[rec.start..rec.end];
        if scanner.in_worksheet {
            scanner.links.before(opcode);
            scanner.layout.record(opcode, payload);
        } else if scanner.sheets.is_empty() {
            scanner.layout.global_calc_record(opcode, payload);
        }
        scanner.styles.record(opcode, payload, scanner.in_worksheet);

        match opcode {
            Self::BIFF8_FILEPASS => {
                return Err(EasyOfficeError::EncryptedDocumentUnsupported(
                    DocumentFormat::Xls,
                ));
            }
            Self::BIFF8_BOF => Self::xls_bof(scanner, data, rec)?,
            Self::BIFF8_BOUNDSHEET => Self::xls_boundsheet(scanner, data, rec)?,
            Self::BIFF8_SST => return Self::xls_sst(scanner, data, rec),
            Self::BIFF8_LABELSST => Self::xls_labelsst(scanner, data, rec)?,
            Self::BIFF8_NUMBER => Self::xls_number(scanner, data, rec)?,
            Self::BIFF8_RK => Self::xls_rk(scanner, data, rec)?,
            Self::BIFF8_MULRK => Self::xls_mulrk(scanner, data, rec)?,
            Self::BIFF8_FORMULA => Self::xls_formula(scanner, data, rec)?,
            Self::BIFF8_STRING => Self::xls_string(scanner, data, rec)?,
            Self::BIFF8_LABEL => Self::xls_label(scanner, data, rec)?,
            Self::BIFF8_BOOLERR => Self::xls_boolerr(scanner, data, rec)?,
            xls_links::HLINK if scanner.in_worksheet => scanner.links.hlink(payload),
            xls_links::HLINK_TOOLTIP if scanner.in_worksheet => scanner.links.tooltip(payload),
            Self::BIFF8_EOF => scanner.end_substream(),
            _ => {}
        }
        Ok(rec.end)
    }

    fn xls_boolerr(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 8 {
            return Ok(());
        }
        let s = rec.start;
        let row = u32::from(read_u16_le(data, s)?);
        let col = u32::from(read_u16_le(data, s + 2)?);
        // `[MS-XLS] §2.4.24 BoolErr`: offset 6 is `bBoolErr`, offset 7 is `fError` (`0`=bool, `1`=err).
        let b_val = data[s + 6];
        let f_err = data[s + 7];
        let (text, kind) = match f_err {
            0 => (
                if b_val == 0 { "FALSE" } else { "TRUE" },
                CellValueKind::Boolean,
            ),
            1 => (biff8_error_str(b_val), CellValueKind::Error),
            _ if b_val == 1 => (biff8_error_str(f_err), CellValueKind::Error),
            _ => ("TRUE", CellValueKind::Boolean),
        };
        scanner.push_typed_cell(row, col, text.to_string(), kind)
    }

    fn xls_bof(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() >= 4 && read_u16_le(data, rec.start + 2)? == XLS_SUBSTREAM_WORKSHEET {
            scanner.in_worksheet = true;
            scanner.current_cells.clear();
            scanner.current_types.clear();
            scanner.last_formula_cell_idx = None;
        }
        Ok(())
    }

    fn xls_boundsheet(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        let BiffSpan { start, end } = rec;
        if rec.len() < 8 || !xls_boundsheet::is_worksheet(&data[start..end]) {
            return Ok(());
        }
        let cch_u8 = data[start + 6] as usize;
        let grbit = data[start + 7];
        let is_utf16 = (grbit & 0x01) != 0;
        let std_bytes = if is_utf16 { cch_u8 * 2 } else { cch_u8 };
        let parsed = if (grbit & 0xFE) == 0 && start + 8 + std_bytes == end {
            Some(Self::decode_biff_text(&data[start + 8..end], is_utf16)?)
        } else {
            let byte_len = read_u16_le(data, start + 6)? as usize * 2;
            (start + 8 + byte_len <= end)
                .then(|| decode_utf16le(&data[start + 8..start + 8 + byte_len]))
                .transpose()?
        };
        if parsed.is_some() {
            scanner
                .boundsheet_states
                .push(xls_boundsheet::state_of(&data[start..end]));
        }
        scanner.boundsheet_names.extend(parsed);
        Ok(())
    }

    #[inline]
    fn decode_biff_text(bytes: &[u8], is_utf16: bool) -> Result<String, EasyOfficeError> {
        if is_utf16 {
            decode_utf16le(bytes)
        } else {
            Ok(Self::decode_latin1_bytes(bytes))
        }
    }

    fn xls_sst(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<usize, EasyOfficeError> {
        let mut chunks: Vec<&[u8]> = vec![&data[rec.start..rec.end]];
        let mut next_off = rec.end;
        while next_off + 4 <= data.len() {
            if read_u16_le(data, next_off)? != Self::BIFF8_CONTINUE {
                break;
            }
            let len = read_u16_le(data, next_off + 2)? as usize;
            let c_start = next_off + 4;
            let c_end = c_start.checked_add(len).ok_or_else(|| {
                EasyOfficeError::CorruptedContainer("BIFF8 CONTINUE 레코드 오버플로".to_string())
            })?;
            if c_end > data.len() {
                return Err(EasyOfficeError::CorruptedContainer(
                    "BIFF8 CONTINUE 레코드 경계 초과".to_string(),
                ));
            }
            chunks.push(&data[c_start..c_end]);
            next_off = c_end;
        }
        scanner.sst_strings = Self::parse_sst_chunks(&chunks)?;
        Ok(next_off)
    }

    fn xls_labelsst(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 10 {
            return Ok(());
        }
        let s = rec.start;
        let row = u32::from(read_u16_le(data, s)?);
        let col = u32::from(read_u16_le(data, s + 2)?);
        let idx = read_u32_le(data, s + 6)? as usize;
        let text = scanner.sst_strings.get(idx).cloned().ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(
                "BIFF8 LABELSST 인덱스가 SST 범위를 벗어났습니다.".to_string(),
            )
        })?;
        scanner.push_typed_cell(row, col, text, CellValueKind::Text)
    }

    fn xls_number(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() != 14 {
            return Ok(());
        }
        let s = rec.start;
        let row = u32::from(read_u16_le(data, s)?);
        let col = u32::from(read_u16_le(data, s + 2)?);
        let num = f64::from_bits(read_u64_le(data, s + 6)?);
        scanner.push_typed_cell(
            row,
            col,
            Self::format_biff_number(num),
            CellValueKind::Number,
        )
    }

    fn xls_rk(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 10 {
            return Ok(());
        }
        let s = rec.start;
        let row = u32::from(read_u16_le(data, s)?);
        let col = u32::from(read_u16_le(data, s + 2)?);
        let num = Self::decode_rk_number(read_u32_le(data, s + 6)?);
        scanner.push_typed_cell(
            row,
            col,
            Self::format_biff_number(num),
            CellValueKind::Number,
        )
    }

    fn xls_mulrk(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 12 {
            return Ok(());
        }
        let s = rec.start;
        let row = u32::from(read_u16_le(data, s)?);
        let first_col = u32::from(read_u16_le(data, s + 2)?);
        let count = (rec.len() - 6) / 6;
        for i in 0..count {
            let rk = read_u32_le(data, s + 4 + i * 6 + 2)?;
            let num = Self::decode_rk_number(rk);
            scanner.push_typed_cell(
                row,
                first_col + i as u32,
                Self::format_biff_number(num),
                CellValueKind::Number,
            )?;
        }
        Ok(())
    }

    fn xls_formula_inline(data: &[u8], rec: BiffSpan) -> Result<Option<String>, EasyOfficeError> {
        let BiffSpan { start, end } = rec;
        if rec.len() <= 16 {
            return Ok(None);
        }
        let char_count = read_u16_le(data, start + 14)? as usize;
        let byte_len = char_count * 2;
        let legacy_inline = char_count == 0
            && (end - (start + 16)) % 2 == 0
            && end >= start + 18
            && data[start + 16] == b'='
            && data[start + 17] == 0;
        let counted = char_count > 0 && start + 16 + byte_len == end;
        if !(counted || legacy_inline) {
            return Ok(None);
        }
        let slice = if char_count > 0 {
            &data[start + 16..start + 16 + byte_len]
        } else {
            &data[start + 16..end]
        };
        let Ok(raw) = decode_utf16le(slice) else {
            return Ok(None);
        };
        let expr = raw.trim_matches('\0');
        if expr.is_empty() || expr.chars().any(char::is_control) {
            return Ok(None);
        }
        Ok(Some(if expr.starts_with('=') {
            expr.to_string()
        } else {
            format!("={expr}")
        }))
    }

    fn xls_formula_cached(
        data: &[u8],
        start: usize,
    ) -> Result<(String, CellValueKind), EasyOfficeError> {
        if data[start + 12] == 0xFF && data[start + 13] == 0xFF {
            return Ok(match data[start + 6] {
                1 => (
                    if data[start + 8] != 0 {
                        "TRUE"
                    } else {
                        "FALSE"
                    }
                    .to_string(),
                    CellValueKind::Boolean,
                ),
                2 => (
                    biff8_error_str(data[start + 8]).to_string(),
                    CellValueKind::Error,
                ),
                _ => (String::new(), CellValueKind::Text),
            });
        }
        let num = f64::from_bits(read_u64_le(data, start + 6)?);
        Ok(if num.is_finite() {
            (Self::format_biff_number(num), CellValueKind::Number)
        } else {
            (String::new(), CellValueKind::Text)
        })
    }

    fn xls_formula(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 14 {
            return Ok(());
        }
        let s = rec.start;
        let row = u32::from(read_u16_le(data, s)?);
        let col = u32::from(read_u16_le(data, s + 2)?);
        let has_tokens = rec.len() >= FORMULA_FIXED_LEN
            && rec.len() == FORMULA_FIXED_LEN + read_u16_le(data, s + 20)? as usize;
        let expr = if has_tokens {
            formula_text(&data[s + FORMULA_FIXED_LEN..rec.end])
        } else {
            Self::xls_formula_inline(data, rec)?
        };
        let (text, kind) = match expr {
            Some(expr) => (expr, CellValueKind::Formula),
            None => Self::xls_formula_cached(data, s)?,
        };
        scanner.budget.charge_cell(text.len(), XLS_BUDGET_WHAT)?;
        scanner.record_kind(row, col, &text, kind);
        scanner.current_cells.push((row, col, text));
        scanner.last_formula_cell_idx = Some(scanner.current_cells.len() - 1);
        Ok(())
    }

    fn xls_string(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 3 {
            return Ok(());
        }
        let s = rec.start;
        let cch = read_u16_le(data, s)? as usize;
        let is_utf16 = (data[s + 2] & 0x01) != 0;
        let byte_len = if is_utf16 { cch * 2 } else { cch };
        if s + 3 + byte_len > rec.end {
            return Ok(());
        }
        let text = Self::decode_biff_text(&data[s + 3..s + 3 + byte_len], is_utf16)?;
        let Some(idx) = scanner.last_formula_cell_idx.take() else {
            return Ok(());
        };
        let Some(&(row, col, ref cur)) = scanner.current_cells.get(idx) else {
            return Ok(());
        };
        if !cur.starts_with('=') {
            scanner.budget.charge(text.len(), XLS_BUDGET_WHAT)?;
            scanner.record_kind(row, col, &text, CellValueKind::Text);
            scanner.current_cells[idx].2 = text;
        }
        Ok(())
    }

    fn xls_label(
        scanner: &mut WorkbookScanner,
        data: &[u8],
        rec: BiffSpan,
    ) -> Result<(), EasyOfficeError> {
        if rec.len() < 8 {
            return Ok(());
        }
        let BiffSpan { start, end } = rec;
        let row = u32::from(read_u16_le(data, start)?);
        let col = u32::from(read_u16_le(data, start + 2)?);
        let cch = read_u16_le(data, start + 6)? as usize;
        if rec.len() >= 9 && (data[start + 8] & 0xFE) == 0 {
            let is_utf16 = (data[start + 8] & 0x01) != 0;
            let std_len = if is_utf16 { cch * 2 } else { cch };
            if start + 9 + std_len == end {
                let s = Self::decode_biff_text(&data[start + 9..end], is_utf16)?;
                return scanner.push_typed_cell(row, col, s, CellValueKind::Text);
            }
        }
        let byte_len = cch * 2;
        if start + 8 + byte_len <= end {
            let s = decode_utf16le(&data[start + 8..start + 8 + byte_len])?;
            scanner.push_typed_cell(row, col, s, CellValueKind::Text)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rk_decoding_handles_integer_float_and_div100_bits() {
        // fInt=1, fX100=0: 42 << 2 | 0x02
        assert_eq!(LegacyOle2Codec::decode_rk_number((42 << 2) | 0x02), 42.0);
        // fInt=1, fX100=1: (-150 << 2) | 0x03 -> -1.5
        assert_eq!(
            LegacyOle2Codec::decode_rk_number(((-150i32) << 2) as u32 | 0x03),
            -1.5
        );
        // fInt=0, fX100=0: IEEE754 upper 32 bits of 3.5 (0x400C_0000)
        assert_eq!(LegacyOle2Codec::decode_rk_number(0x400C_0000), 3.5);
        // fInt=0, fX100=1: IEEE754 upper 32 bits of 250.0 (0x406F_4000) | 0x01 -> 2.5
        assert_eq!(LegacyOle2Codec::decode_rk_number(0x406F_4001), 2.5);
    }

    #[test]
    fn boolerr_and_filepass_behave_per_ms_xls_spec() {
        let mut scanner = WorkbookScanner::default();
        let rec = [0u8, 0, 1, 0, 0, 0, 0x2A, 1];
        LegacyOle2Codec::xls_boolerr(&mut scanner, &rec, BiffSpan { start: 0, end: 8 }).unwrap();
        assert_eq!(scanner.current_cells, vec![(0, 1, "#N/A".to_string())]);

        let err = LegacyOle2Codec::apply_xls_record(
            &mut scanner,
            &[0u8; 4],
            LegacyOle2Codec::BIFF8_FILEPASS,
            BiffSpan { start: 0, end: 4 },
        )
        .unwrap_err();
        assert!(matches!(
            err,
            EasyOfficeError::EncryptedDocumentUnsupported(DocumentFormat::Xls)
        ));
    }
}
