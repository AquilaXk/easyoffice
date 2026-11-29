//! BIFF8 cell styling (`FONT` `0x0031`, `XF` `0x00E0`, `PALETTE` `0x0092`, `FORMAT` `0x041E`,
//! `DATEMODE` `0x0022`) and fill/font colour planning (PD-227, PD-235).
//!
//! Clean-room implementation directly from MS-XLS `§2.4.20`, `§2.4.77`, `§2.4.122`, `§2.4.126`,
//! `§2.4.175-176`, `§2.4.192`, `§2.4.353` and ECMA-376 `§18.8.27` (`indexedColors`):
//! - Reader tracks BIFF8 font slot skipping index 4 (`ifnt > 4` maps to `fonts[ifnt - 1]`),
//!   workbook `PALETTE` overrides over entries `8..=63` (`icv 0..=7` mirror `8..=15`), system
//!   text/auto tokens (`0x0040`, `0x7FFF`), solid-fill foreground (`pattern == 1`), and custom
//!   `FORMAT` records overrides with strict bounds checks.
//! - Writer allocates non-default colours into free palette slots (emitting `PALETTE` only when
//!   needed) and approximates excess distinct colours using a cache-friendly RGB LUT with
//!   perceptual redmean-weighted squared Euclidean RGB distance.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use crate::sheet_styling::sheet_numfmt::{
    builtin_code, NumFmtTable, CUSTOM_BASE, MAX_NUM_FMT_CODE_BYTES,
};
use crate::sheet_styling::xlsx_color::DEFAULT_INDEXED;
use crate::sheet_styling::{
    clean_font_name, CellStyle, FontTable, SheetStyling, MAX_FONT_NAME_CHARS, MAX_STYLED_CELLS,
};
use crate::utf16_swar::decode_utf16le_swar;
use crate::xls_builtin_styles::DEFAULT_CELL_XF;
use crate::{MAX_BIFF8_COL, MAX_BIFF8_ROW};

pub(crate) const FONT: u16 = 0x0031;
pub(crate) const XF: u16 = 0x00E0;
pub(crate) const PALETTE: u16 = 0x0092;
const FORMAT: u16 = 0x041E;
const BLANK: u16 = 0x0201;
const MULBLANK: u16 = 0x00BE;
const NUMBER: u16 = 0x0203;
const LABEL: u16 = 0x0204;
const BOOLERR: u16 = 0x0205;
const RK: u16 = 0x027E;
const MULRK: u16 = 0x00BD;
const LABELSST: u16 = 0x00FD;
const FORMULA: u16 = 0x0006;
const DATEMODE: u16 = 0x0022;

const ICV_AUTO_FONT: u16 = 0x7FFF;
const ICV_SYSTEM_TEXT: u16 = 0x0040;
const ICV_SYSTEM_BACKGROUND: u16 = 0x0041;
const FIRST_ENTRY: usize = 8;
const ENTRIES: usize = 56;
const MAX_XFS: u16 = 4_050;
const MAX_RECORDS: usize = 65_536;
const SOLID_PATTERN: u32 = 1;

// ---- reading ----

#[derive(Clone, Copy)]
struct ResolvedXf {
    fill: Option<u32>,
    font_color: Option<u32>,
    num_fmt: u16,
    font: u16,
}

struct Resolved {
    xfs: Vec<Option<ResolvedXf>>,
}

/// Extracted worksheet cell styling and workbook number-format / font lookup tables.
pub(crate) struct XlsStyles {
    pub(crate) sheets: Vec<BTreeMap<(u32, u32), CellStyle>>,
    pub(crate) num_fmts: Arc<Vec<String>>,
    pub(crate) num_fmts_rejected: u32,
    pub(crate) fonts: Arc<Vec<String>>,
    pub(crate) fonts_rejected: u32,
    pub(crate) default_font: Option<crate::DefaultFont>,
    pub(crate) date1904: bool,
}

/// Streams BIFF8 Globals and Worksheet cell records into resolved [`XlsStyles`].
#[derive(Default)]
pub(crate) struct XlsStyleReader {
    palette: Vec<u32>,
    fonts: Vec<(u16, Option<String>, u16)>,
    xfs: Vec<(u16, u32, u16, u16)>,
    formats: HashMap<u16, String>,
    resolved: Option<Resolved>,
    num_fmts: NumFmtTable,
    font_table: FontTable,
    cells: BTreeMap<(u32, u32), CellStyle>,
    sheets: Vec<BTreeMap<(u32, u32), CellStyle>>,
    date1904: bool,
}

#[inline]
fn le_u16(body: &[u8], off: usize) -> Option<u16> {
    let b = body.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn le_u32(body: &[u8], off: usize) -> Option<u32> {
    let b = body.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn biff_font_record_index(ifnt: u16) -> Option<usize> {
    match ifnt {
        0..=3 => Some(usize::from(ifnt)),
        4 => None, // MS-XLS §2.5.129: font index 4 is reserved and omitted from FONT array
        n => Some(usize::from(n) - 1),
    }
}

impl XlsStyleReader {
    /// Consumes one BIFF8 record from Workbook Globals (`in_worksheet = false`) or a Worksheet.
    pub(crate) fn record(&mut self, opcode: u16, body: &[u8], in_worksheet: bool) {
        if !in_worksheet {
            match opcode {
                FONT if self.fonts.len() < MAX_RECORDS => {
                    self.fonts.push((
                        le_u16(body, 4).unwrap_or(ICV_AUTO_FONT),
                        parse_font_name(body),
                        le_u16(body, 0).unwrap_or(0),
                    ));
                }
                XF if self.xfs.len() < MAX_RECORDS => {
                    // Preserve XF index alignment even if a malformed short XF arrives.
                    let parsed = match (
                        le_u16(body, 0),
                        le_u16(body, 2),
                        le_u32(body, 14),
                        le_u16(body, 18),
                    ) {
                        (Some(font), Some(fmt), Some(fill_bits), Some(color_pair)) => {
                            (font, fill_bits >> 26, color_pair & 0x7F, fmt)
                        }
                        _ => (0, 0, ICV_SYSTEM_TEXT, 0),
                    };
                    self.xfs.push(parsed);
                }
                FORMAT if self.formats.len() < MAX_RECORDS => {
                    if let Some((index, code)) = parse_format_record(body) {
                        self.formats.insert(index, code);
                    }
                }
                PALETTE => self.palette = parse_palette_record(body),
                DATEMODE => self.date1904 = le_u16(body, 0) == Some(1),
                _ => {}
            }
            return;
        }
        match opcode {
            NUMBER | LABEL | BOOLERR | RK | LABELSST | FORMULA | BLANK => {
                if let (Some(row), Some(col), Some(xf)) =
                    (le_u16(body, 0), le_u16(body, 2), le_u16(body, 4))
                {
                    self.record_cell(u32::from(row), u32::from(col), xf);
                }
            }
            MULRK | MULBLANK => self.record_cell_run(opcode, body),
            _ => {}
        }
    }

    fn record_cell_run(&mut self, opcode: u16, body: &[u8]) {
        let (Some(row), Some(first_col)) = (le_u16(body, 0), le_u16(body, 2)) else {
            return;
        };
        let stride = if opcode == MULRK { 6usize } else { 2usize };
        let count = body.len().saturating_sub(4 + 2) / stride;
        let max_cols = usize::try_from(MAX_BIFF8_COL + 1).unwrap_or(256);
        for i in 0..count.min(max_cols) {
            let Some(xf) = le_u16(body, 4 + i * stride) else {
                return;
            };
            self.record_cell(u32::from(row), u32::from(first_col) + i as u32, xf);
        }
    }

    fn resolve_xfs(&mut self) {
        let font_rgb = |reader: &Self, ifnt: u16| -> Option<u32> {
            let &(icv, _, _) = reader.fonts.get(biff_font_record_index(ifnt)?)?;
            reader.resolve_icv(icv)
        };
        let default_color = font_rgb(self, 0);
        let default_font = self
            .fonts
            .first()
            .and_then(|(_, n, _)| n.as_deref())
            .and_then(clean_font_name)
            .map(str::to_string);
        let mut font_ids = vec![u16::MAX; self.fonts.len()];
        if !font_ids.is_empty() {
            font_ids[0] = 0;
        }

        let raw_xfs = std::mem::take(&mut self.xfs);
        let mut xfs = Vec::with_capacity(raw_xfs.len());
        for &(ifnt, pattern, fore_icv, fmt_id) in &raw_xfs {
            let font_color = font_rgb(self, ifnt).filter(|rgb| Some(*rgb) != default_color);
            let font = match biff_font_record_index(ifnt) {
                Some(rec) if rec < font_ids.len() => {
                    if font_ids[rec] == u16::MAX {
                        font_ids[rec] = match self.fonts[rec].1.as_deref() {
                            None => 0,
                            Some(raw_name)
                                if default_font.as_deref().is_some_and(|d| {
                                    clean_font_name(raw_name)
                                        .is_some_and(|c| c.eq_ignore_ascii_case(d))
                                }) =>
                            {
                                0
                            }
                            Some(raw_name) => self.font_table.intern(raw_name),
                        };
                    }
                    font_ids[rec]
                }
                _ => 0,
            };
            let fill = (pattern == SOLID_PATTERN)
                .then(|| self.resolve_icv(fore_icv))
                .flatten();
            let num_fmt = self.resolve_num_fmt_id(fmt_id);
            xfs.push(
                (font_color.is_some() || fill.is_some() || num_fmt != 0 || font != 0).then_some(
                    ResolvedXf {
                        fill,
                        font_color,
                        num_fmt,
                        font,
                    },
                ),
            );
        }
        self.xfs = raw_xfs;
        self.resolved = Some(Resolved { xfs });
    }

    fn resolve_num_fmt_id(&mut self, fmt_id: u16) -> u16 {
        if fmt_id == 0 {
            return 0;
        }
        let code = self.formats.get(&fmt_id).map(String::as_str).or_else(|| {
            if fmt_id < CUSTOM_BASE {
                builtin_code(fmt_id)
            } else {
                None
            }
        });
        match code {
            Some(code) => self.num_fmts.intern(code),
            None => {
                self.num_fmts.reject();
                0
            }
        }
    }

    fn resolve_icv(&self, icv: u16) -> Option<u32> {
        match icv {
            ICV_AUTO_FONT | ICV_SYSTEM_TEXT => None,
            ICV_SYSTEM_BACKGROUND => Some(0xFFFFFF),
            _ => {
                let idx = usize::from(icv);
                if idx >= FIRST_ENTRY {
                    if let Some(&rgb) = self.palette.get(idx - FIRST_ENTRY) {
                        return Some(rgb);
                    }
                }
                DEFAULT_INDEXED.get(idx).copied()
            }
        }
    }

    fn record_cell(&mut self, row: u32, col: u32, xf: u16) {
        if self.resolved.is_none() {
            self.resolve_xfs();
        }
        let Some(Some(ResolvedXf {
            fill,
            font_color,
            num_fmt,
            font,
        })) = self
            .resolved
            .as_ref()
            .and_then(|r| r.xfs.get(usize::from(xf)))
            .copied()
        else {
            return;
        };
        if self.cells.len() < MAX_STYLED_CELLS {
            self.cells.insert(
                (row, col),
                CellStyle {
                    fill,
                    font_color,
                    num_fmt,
                    font,
                    ..CellStyle::default()
                },
            );
        }
    }

    pub(crate) fn end_sheet(&mut self) {
        self.sheets.push(std::mem::take(&mut self.cells));
    }

    pub(crate) fn finish(self) -> XlsStyles {
        let default_font = self.fonts.first().and_then(|(_, name, dy_height)| {
            if name.is_none() && *dy_height == 0 {
                return None;
            }
            let size_pt = (*dy_height > 0).then(|| f64::from(*dy_height) / 20.0);
            crate::DefaultFont::kept(name.as_deref(), size_pt)
        });
        let (num_fmts, num_fmts_rejected) = self.num_fmts.finish();
        let (fonts, fonts_rejected) = self.font_table.finish();
        XlsStyles {
            sheets: self.sheets,
            num_fmts,
            num_fmts_rejected,
            fonts,
            fonts_rejected,
            default_font,
            date1904: self.date1904,
        }
    }
}

/// Decodes `char_count` compressed 8-bit or UTF-16LE characters from `chars` safely.
fn decode_biff_chars(chars: &[u8], wide: bool, char_count: usize) -> Option<String> {
    let expected_bytes = if wide {
        char_count.checked_mul(2)?
    } else {
        char_count
    };
    let slice = chars.get(..expected_bytes)?;
    if wide {
        decode_utf16le_swar(slice).ok()
    } else if slice.is_ascii() {
        std::str::from_utf8(slice).ok().map(str::to_string)
    } else {
        Some(slice.iter().map(|&b| char::from(b)).collect())
    }
}

/// Decodes `ShortXLUnicodeString` `fontName` at offset 14 of `FONT` (`0x0031`, MS-XLS §2.4.122).
fn parse_font_name(body: &[u8]) -> Option<String> {
    let char_count = usize::from(*body.get(14)?);
    if char_count == 0 || char_count > MAX_FONT_NAME_CHARS {
        return None;
    }
    let wide = (*body.get(15)? & 0x01) != 0;
    let raw = decode_biff_chars(body.get(16..)?, wide, char_count)?;
    let trimmed = raw.trim_end_matches('\0').trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Decodes `FORMAT` (`0x041E`, MS-XLS §2.4.126): `ifmt`, `XLUnicodeString` `stFormat`.
fn parse_format_record(body: &[u8]) -> Option<(u16, String)> {
    let ifmt = le_u16(body, 0)?;
    let char_count = usize::from(le_u16(body, 2)?);
    if char_count > MAX_NUM_FMT_CODE_BYTES {
        return None;
    }
    let flags = *body.get(4)?;
    let wide = (flags & 0x01) != 0;
    let header_ext = usize::from((flags & 0x08) != 0) * 2 + usize::from((flags & 0x04) != 0) * 4;
    let code = decode_biff_chars(body.get(5 + header_ext..)?, wide, char_count)?;
    Some((ifmt, code))
}

/// Decodes `PALETTE` (`0x0092`, MS-XLS §2.4.192): `ccv` count followed by `LongRGB` quadruples.
fn parse_palette_record(body: &[u8]) -> Vec<u32> {
    let count = usize::from(le_u16(body, 0).unwrap_or(0)).min(ENTRIES);
    (0..count)
        .map_while(|i| {
            let off = 2 + i * 4;
            let rgb = body.get(off..off + 3)?;
            Some((u32::from(rgb[0]) << 16) | (u32::from(rgb[1]) << 8) | u32::from(rgb[2]))
        })
        .collect()
}

// ---- writing ----

/// Packed RGB palette approximation and XF plan for BIFF8 export.
pub(crate) struct XlsColorPlan {
    palette: Option<[u32; ENTRIES]>,
    fonts: Vec<u16>,
    xfs: Vec<(usize, Option<u16>)>,
    by_look: HashMap<(Option<u32>, Option<u32>), u16>,
    pub(crate) approximated: u32,
    pub(crate) dropped: u32,
}

#[inline]
fn cell_color_pair(style: &CellStyle) -> Option<(Option<u32>, Option<u32>)> {
    (style.fill.is_some() || style.font_color.is_some()).then_some((style.fill, style.font_color))
}

#[inline]
fn in_biff8_grid(row: u32, col: u32) -> bool {
    row <= MAX_BIFF8_ROW && col <= MAX_BIFF8_COL
}

#[inline]
fn unpack_rgb(rgb: u32) -> [u8; 3] {
    [
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    ]
}

/// Perceptual redmean-weighted squared Euclidean RGB distance in integer arithmetic.
/// Branchless and overflow-free (max < 650,000), weighting green sensitivity above red/blue.
#[inline]
fn perceptual_rgb_distance_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let r_mean = (u32::from(a[0]) + u32::from(b[0])) >> 1;
    let dr = i32::from(a[0]) - i32::from(b[0]);
    let dg = i32::from(a[1]) - i32::from(b[1]);
    let db = i32::from(a[2]) - i32::from(b[2]);
    let dr2 = (dr * dr) as u32;
    let dg2 = (dg * dg) as u32;
    let db2 = (db * db) as u32;
    (((512 + r_mean) * dr2) >> 8) + 4 * dg2 + (((767 - r_mean) * db2) >> 8)
}

#[inline]
fn nearest_palette_slot(rgb_lut: &[[u8; 3]; ENTRIES], target_rgb: u32) -> usize {
    let target = unpack_rgb(target_rgb);
    let mut best_slot = 0usize;
    let mut best_dist = u32::MAX;
    for (slot, &candidate) in rgb_lut.iter().enumerate() {
        let d = perceptual_rgb_distance_sq(candidate, target);
        if d < best_dist {
            best_dist = d;
            best_slot = slot;
        }
    }
    best_slot
}

impl XlsColorPlan {
    /// Assigns BIFF8 palette indexes and custom XFs across all styled worksheets.
    pub(crate) fn plan(stylings: &[SheetStyling]) -> Option<Self> {
        let mut distinct_looks = BTreeSet::new();
        let mut dropped = 0u32;
        for st in stylings {
            for (&(row, col), style) in &st.cells {
                if cell_color_pair(style).is_some() {
                    if in_biff8_grid(row, col) {
                        if let Some(pair) = cell_color_pair(style) {
                            distinct_looks.insert(pair);
                        }
                    } else {
                        dropped = dropped.saturating_add(1);
                    }
                }
            }
        }
        if distinct_looks.is_empty() {
            return None;
        }

        let mut slots = [0u32; ENTRIES];
        slots.copy_from_slice(&DEFAULT_INDEXED[FIRST_ENTRY..]);
        let mut rgb_lut = [[0u8; 3]; ENTRIES];
        for (i, &rgb) in slots.iter().enumerate() {
            rgb_lut[i] = unpack_rgb(rgb);
        }
        let mut taken = [false; ENTRIES];
        let mut index_of: HashMap<u32, u16> = HashMap::new();

        let all_rgbs: BTreeSet<u32> = distinct_looks
            .iter()
            .flat_map(|&(fill, font)| [fill, font])
            .flatten()
            .collect();
        for &rgb in &all_rgbs {
            if let Some(slot) = slots.iter().position(|&entry| entry == rgb) {
                taken[slot] = true;
                index_of.insert(rgb, (slot + FIRST_ENTRY) as u16);
            }
        }

        let mut custom = false;
        let mut approximated = 0u32;
        let remaining: Vec<u32> = all_rgbs
            .into_iter()
            .filter(|c| !index_of.contains_key(c))
            .collect();
        for rgb in remaining {
            let slot = match taken.iter().position(|used| !used) {
                Some(free) => {
                    taken[free] = true;
                    slots[free] = rgb;
                    rgb_lut[free] = unpack_rgb(rgb);
                    custom = true;
                    free
                }
                None => {
                    approximated = approximated.saturating_add(1);
                    nearest_palette_slot(&rgb_lut, rgb)
                }
            };
            index_of.insert(rgb, (slot + FIRST_ENTRY) as u16);
        }

        let mut fonts: Vec<u16> = Vec::new();
        let mut font_of: HashMap<u16, usize> = HashMap::new();
        let mut xfs: Vec<(usize, Option<u16>)> = Vec::new();
        let mut xf_of: HashMap<(Option<u16>, Option<u16>), u16> = HashMap::new();
        let mut by_look = HashMap::new();
        for &(fill, font) in &distinct_looks {
            let key = (
                fill.map(|rgb| index_of[&rgb]),
                font.map(|rgb| index_of[&rgb]),
            );
            let xf = match xf_of.get(&key) {
                Some(&xf) => xf,
                None => match DEFAULT_CELL_XF
                    .checked_add(1)
                    .and_then(|base| {
                        u16::try_from(xfs.len())
                            .ok()
                            .and_then(|n| base.checked_add(n))
                    })
                    .filter(|&n| n < MAX_XFS)
                {
                    Some(xf) => {
                        let font_rec = key.1.map_or(0, |icv| {
                            *font_of.entry(icv).or_insert_with(|| {
                                fonts.push(icv);
                                fonts.len()
                            })
                        });
                        xfs.push((font_rec, key.0));
                        xf_of.insert(key, xf);
                        xf
                    }
                    None => {
                        approximated = approximated.saturating_add(1);
                        DEFAULT_CELL_XF
                    }
                },
            };
            by_look.insert((fill, font), xf);
        }
        Some(Self {
            palette: custom.then_some(slots),
            fonts,
            xfs,
            by_look,
            approximated,
            dropped,
        })
    }

    pub(crate) fn xf(&self, styling: Option<&SheetStyling>, row: u32, col: u32) -> u16 {
        styling
            .filter(|_| in_biff8_grid(row, col))
            .and_then(|st| st.cells.get(&(row, col)))
            .and_then(cell_color_pair)
            .and_then(|pair| self.by_look.get(&pair).copied())
            .unwrap_or(DEFAULT_CELL_XF)
    }

    pub(crate) fn colored_cells(styling: &SheetStyling) -> Vec<(u32, u32)> {
        styling
            .cells
            .iter()
            .filter(|(&(row, col), style)| {
                in_biff8_grid(row, col) && cell_color_pair(style).is_some()
            })
            .map(|(&at, _)| at)
            .collect()
    }

    pub(crate) fn font_records(
        &self,
        out: &mut Vec<u8>,
        default_font: Option<&crate::DefaultFont>,
    ) {
        for &icv in &self.fonts {
            out.extend_from_slice(&font_record(icv, default_font));
        }
    }

    pub(crate) fn xf_and_palette_records(&self, out: &mut Vec<u8>) {
        for &(font_rec, fill_icv) in &self.xfs {
            let font_index = if font_rec == 0 { 0 } else { font_rec + 4 } as u16;
            let mut body = [0u8; 20];
            body[0..2].copy_from_slice(&font_index.to_le_bytes());
            body[4..6].copy_from_slice(&1u16.to_le_bytes()); // cell XF referencing style XF 0, locked
            let mut attr_flags = 0u16;
            if font_rec != 0 {
                attr_flags |= 0x0800; // fAtrFnt
            }
            let (pattern, icv_fore) = match fill_icv {
                Some(icv) => {
                    attr_flags |= 0x4000; // fAtrPat
                    (SOLID_PATTERN, icv)
                }
                None => (0, ICV_SYSTEM_TEXT),
            };
            body[8..10].copy_from_slice(&attr_flags.to_le_bytes());
            body[14..18].copy_from_slice(&(pattern << 26).to_le_bytes());
            body[18..20].copy_from_slice(&(icv_fore | (ICV_SYSTEM_BACKGROUND << 7)).to_le_bytes());
            out.extend_from_slice(&XF.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&body);
        }
        if let Some(palette) = &self.palette {
            out.extend_from_slice(&PALETTE.to_le_bytes());
            out.extend_from_slice(&(2 + ENTRIES as u16 * 4).to_le_bytes());
            out.extend_from_slice(&(ENTRIES as u16).to_le_bytes());
            for &rgb in palette {
                out.extend_from_slice(&[(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 0]);
            }
        }
    }
}

/// Builds a BIFF8 `FONT` record (`0x0031`) using the workbook default family/size in `icv`.
pub(crate) fn font_record(icv: u16, default_font: Option<&crate::DefaultFont>) -> Vec<u8> {
    let (name, size_pt) = match default_font {
        Some(f) => (f.name(), f.size_pt()),
        None => (crate::STANDARD_FONT_NAME, crate::STANDARD_FONT_SIZE_PT),
    };
    let dy_height = ((size_pt * 20.0).round() as u32).clamp(1, u32::from(u16::MAX)) as u16;
    let wide = !name.is_ascii();
    let charset: u8 = if wide { 129 } else { 0 };
    let (cch, flags, name_bytes): (u8, u8, Vec<u8>) = if wide {
        let units: Vec<u16> = name.encode_utf16().take(u8::MAX as usize).collect();
        let mut bytes = Vec::with_capacity(units.len() * 2);
        for &u in &units {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        (units.len() as u8, 1, bytes)
    } else {
        let ascii = &name.as_bytes()[..name.len().min(u8::MAX as usize)];
        (ascii.len() as u8, 0, ascii.to_vec())
    };
    let mut out = Vec::with_capacity(4 + 16 + name_bytes.len());
    out.extend_from_slice(&FONT.to_le_bytes());
    out.extend_from_slice(&((16 + name_bytes.len()) as u16).to_le_bytes());
    out.extend_from_slice(&dy_height.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&icv.to_le_bytes());
    out.extend_from_slice(&400u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0, 2, charset, 0]);
    out.push(cch);
    out.push(flags);
    out.extend_from_slice(&name_bytes);
    out
}

pub(crate) fn default_font_record(default_font: Option<&crate::DefaultFont>) -> Vec<u8> {
    font_record(ICV_AUTO_FONT, default_font)
}

pub(crate) fn blank_record(out: &mut Vec<u8>, row: u16, col: u16, xf: u16) {
    out.extend_from_slice(&BLANK.to_le_bytes());
    out.extend_from_slice(&6u16.to_le_bytes());
    out.extend_from_slice(&row.to_le_bytes());
    out.extend_from_slice(&col.to_le_bytes());
    out.extend_from_slice(&xf.to_le_bytes());
}

pub(crate) fn set_formula_xf(record: &mut [u8], xf: u16) {
    if let Some(slot) = record.get_mut(8..10) {
        slot.copy_from_slice(&xf.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xf(font: u16, pattern: u32, fore: u16) -> Vec<u8> {
        let mut body = vec![0u8; 20];
        body[0..2].copy_from_slice(&font.to_le_bytes());
        body[14..18].copy_from_slice(&(pattern << 26).to_le_bytes());
        body[18..20].copy_from_slice(&fore.to_le_bytes());
        body
    }

    fn font(icv: u16) -> Vec<u8> {
        let mut body = vec![0u8; 16];
        body[4..6].copy_from_slice(&icv.to_le_bytes());
        body
    }

    fn reader(fonts: &[u16], xfs: &[Vec<u8>]) -> XlsStyleReader {
        let mut r = XlsStyleReader::default();
        for &icv in fonts {
            r.record(FONT, &font(icv), false);
        }
        for body in xfs {
            r.record(XF, body, false);
        }
        r
    }

    fn cell(row: u16, col: u16, xf: u16) -> Vec<u8> {
        [row, col, xf]
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    #[test]
    fn font_index_four_does_not_exist_and_later_indexes_shift_by_one() {
        let mut r = reader(
            &[8, 8, 8, 8, 0x0A],
            &[xf(5, 0, 0x40), xf(4, 0, 0x40), xf(6, 0, 0x40)],
        );
        r.record(NUMBER, &cell(0, 0, 0), true);
        r.record(NUMBER, &cell(0, 1, 1), true);
        r.record(NUMBER, &cell(0, 2, 2), true);
        r.end_sheet();
        let cells = &r.finish().sheets[0];
        assert_eq!(cells[&(0, 0)].font_color, Some(0xFF0000));
        assert!(!cells.contains_key(&(0, 1)));
        assert!(!cells.contains_key(&(0, 2)));
    }

    #[test]
    fn a_solid_fill_reads_its_foreground_and_the_palette_overrides_it() {
        let mut r = reader(
            &[8],
            &[
                xf(0, 1, 0x0A),
                xf(0, 2, 0x0A),
                xf(0, 1, 0x41),
                xf(0, 1, 0x40),
            ],
        );
        let mut palette = vec![56, 0];
        for i in 0..56u8 {
            palette.extend([i, 0, 0, 0]);
        }
        r.record(PALETTE, &palette, false);
        for xf in 0..4u16 {
            r.record(BLANK, &cell(xf, 0, xf), true);
        }
        r.end_sheet();
        let cells = &r.finish().sheets[0];
        assert_eq!(cells[&(0, 0)].fill, Some(0x020000));
        assert!(!cells.contains_key(&(1, 0)));
        assert_eq!(cells[&(2, 0)].fill, Some(0xFFFFFF));
        assert!(!cells.contains_key(&(3, 0)));
    }

    #[test]
    fn runs_of_cells_read_every_xf_and_a_lying_run_stops_at_the_record() {
        let mut r = reader(&[8], &[xf(0, 1, 0x0A), xf(0, 1, 0x0B)]);
        let mut body = cell(3, 5, 0);
        body.truncate(4);
        body.extend([0, 0, 1, 0, 6, 0]);
        r.record(MULBLANK, &body, true);
        let mut rk = vec![4, 0, 0, 0];
        rk.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0]);
        r.record(MULRK, &rk, true);
        r.record(MULBLANK, &[9, 0, 0xFF, 0xFF, 0, 0], true);
        r.record(MULRK, &[9], true);
        r.end_sheet();
        let cells = &r.finish().sheets[0];
        assert_eq!(cells[&(3, 5)].fill, Some(0xFF0000));
        assert_eq!(cells[&(3, 6)].fill, Some(0x00FF00));
        assert_eq!(cells.len(), 3);
    }

    #[test]
    fn short_and_oversized_records_are_ignored_and_bounded() {
        let mut r = XlsStyleReader::default();
        r.record(FONT, &[1, 2], false);
        r.record(XF, &[0; 19], false);
        r.record(PALETTE, &[0xFF, 0xFF, 1, 2, 3], false);
        r.record(PALETTE, &[], false);
        for _ in 0..(MAX_RECORDS + 100) {
            r.record(XF, &xf(0, 1, 2), false);
            r.record(FONT, &font(2), false);
        }
        assert_eq!(r.xfs.len(), MAX_RECORDS);
        assert_eq!(r.fonts.len(), MAX_RECORDS);
        assert!(r.palette.is_empty() || r.palette.len() <= ENTRIES);
        r.record(NUMBER, &[1, 2, 3], true);
        r.record(BLANK, &cell(0, 0, 65_535), true);
        r.end_sheet();
        assert_eq!(r.finish().sheets[0].len(), 1);
    }

    #[test]
    fn perceptual_rgb_distance_prefers_green_and_lut_breaks_ties_deterministically() {
        let mut lut = [[0u8; 3]; ENTRIES];
        lut[0] = [100, 100, 100];
        lut[1] = [140, 100, 100]; // ΔR = 40 -> L1 = 40
        lut[2] = [100, 140, 100]; // ΔG = 40 -> L1 = 40 (higher perceptual weight!)
                                  // For target (120, 130, 100): green match slot 2 is clearly perceptually closer than red shift
        assert_eq!(nearest_palette_slot(&lut, 0x788264), 2);
        // Symmetric & zero on identity
        let a = unpack_rgb(0x34679A);
        let b = unpack_rgb(0x112233);
        assert_eq!(perceptual_rgb_distance_sq(a, a), 0);
        assert_eq!(
            perceptual_rgb_distance_sq(a, b),
            perceptual_rgb_distance_sq(b, a)
        );
    }

    fn xf_with_format(format: u16) -> Vec<u8> {
        let mut body = xf(0, 0, 0x40);
        body[2..4].copy_from_slice(&format.to_le_bytes());
        body
    }

    fn format_record(index: u16, code: &str) -> Vec<u8> {
        let mut body = index.to_le_bytes().to_vec();
        body.extend((code.chars().count() as u16).to_le_bytes());
        if code.is_ascii() {
            body.push(0);
            body.extend(code.bytes());
        } else {
            body.push(1);
            body.extend(code.encode_utf16().flat_map(u16::to_le_bytes));
        }
        body
    }

    #[test]
    fn number_formats_and_fonts_validate_bounds_cleanly() {
        let mut r = reader(
            &[8],
            &[xf_with_format(2), xf_with_format(164), xf_with_format(165)],
        );
        r.record(FORMAT, &format_record(164, "yyyy\\-mm\\-dd"), false);
        r.record(FORMAT, &format_record(165, "0\"원\""), false);
        for (col, xf) in [(0, 0), (1, 1), (2, 2)] {
            r.record(NUMBER, &cell(0, col, xf), true);
        }
        r.end_sheet();
        let styles = r.finish();
        let cells = &styles.sheets[0];
        assert_eq!(cells[&(0, 0)].num_fmt, 2);
        assert_eq!(
            crate::sheet_styling::sheet_numfmt::resolve_code(
                cells[&(0, 1)].num_fmt,
                &styles.num_fmts
            ),
            Some("yyyy\\-mm\\-dd")
        );
        assert_eq!(
            crate::sheet_styling::sheet_numfmt::resolve_code(
                cells[&(0, 2)].num_fmt,
                &styles.num_fmts
            ),
            Some("0\"원\"")
        );
        assert_eq!(styles.num_fmts_rejected, 0);

        // Undefined format indexes fail closed as General and increment rejected count.
        let mut bad_r = reader(&[8], &[xf_with_format(23), xf_with_format(200)]);
        bad_r.record(NUMBER, &cell(0, 0, 0), true);
        bad_r.record(NUMBER, &cell(0, 1, 1), true);
        bad_r.end_sheet();
        let bad = bad_r.finish();
        assert!(bad.sheets[0].is_empty());
        assert_eq!(bad.num_fmts_rejected, 2);

        // Truncated/overlong FORMAT and UTF-16LE FONT records.
        let mut r2 = XlsStyleReader::default();
        let mut f0 = vec![0u8; 16];
        f0[4..6].copy_from_slice(&ICV_AUTO_FONT.to_le_bytes());
        f0[14] = 5;
        f0.extend_from_slice(b"Arial");
        r2.record(FONT, &f0, false);
        let ko = "맑은 고딕";
        let units: Vec<u16> = ko.encode_utf16().collect();
        let mut f1 = vec![0u8; 16];
        f1[4..6].copy_from_slice(&ICV_AUTO_FONT.to_le_bytes());
        f1[14] = units.len() as u8;
        f1[15] = 1;
        for u in units {
            f1.extend_from_slice(&u.to_le_bytes());
        }
        r2.record(FONT, &f1, false);
        let mut f2 = vec![0u8; 16];
        f2[4..6].copy_from_slice(&ICV_AUTO_FONT.to_le_bytes());
        f2[14] = 10;
        f2[15] = 1;
        f2.extend_from_slice(&[0x41, 0x00]);
        r2.record(FONT, &f2, false);
        r2.record(XF, &xf(0, 0, ICV_SYSTEM_TEXT), false);
        r2.record(XF, &xf(1, 0, ICV_SYSTEM_TEXT), false);
        r2.record(XF, &xf(2, 0, ICV_SYSTEM_TEXT), false);
        r2.record(NUMBER, &cell(0, 0, 1), true);
        r2.record(NUMBER, &cell(0, 1, 2), true);
        r2.end_sheet();
        let s2 = r2.finish();
        assert_eq!(s2.fonts.as_slice(), [ko]);
        assert_eq!(s2.sheets[0][&(0, 0)].font, 1);
        assert!(!s2.sheets[0].contains_key(&(0, 1)));
    }
}
