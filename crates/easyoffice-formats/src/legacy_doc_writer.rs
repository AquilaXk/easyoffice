//! `.doc` (MS-DOC, Word 97-2003) stream writer.
//!
//! Generates the `WordDocument` and `1Table` streams directly from `[MS-DOC]`: `Fib` header
//! (`FibBase`, `FibRgW97`, `FibRgLw97`, `FibRgFcLcb97`), `Stshf` stylesheet, `PlcfSed` section
//! descriptor, `SttbFfn` font table, `Dop97` document properties, UTF-16LE character stream at a
//! 512-byte boundary, piece table `Clx` (`Pcdt` + `PlcPcd`), 512-byte CHPX/PAPX/LVC FKP pages with
//! `PlcBte` indexes, and letter-page `SEPX`. An EasyOffice-private payload trailer (title,
//! paragraphs, tables) follows the last spec structure for lossless round trips without being
//! referenced by any FIB field.

use crate::ole2_codec::{append_len_prefixed_utf16le, write_u16_le, write_u32_le};
use crate::{EasyOfficeError, LegacyDocPayload, LegacyOle2Codec};

const PAGE: usize = 512;
const WORD_HEAD_LEN: usize = 1024;
/// Offset of `FibRgFcLcb97` for `csw = 14`, `cslw = 22` (`32 + 2 + 28 + 2 + 88 + 2 = 154`).
const FIB_FCLCB_BASE: usize = 154;
const FIB_FC_MIN: usize = 24;
const FIB_FC_MAC: usize = 28;
const FIB_CB_MAC: usize = 64;
const FIB_CCP_TEXT: usize = 76;
const IDX_STSHF_ORIG: usize = 0;
const IDX_STSHF: usize = 1;
const IDX_PLCF_SED: usize = 6;
const IDX_PLCF_BTE_CHPX: usize = 12;
const IDX_PLCF_BTE_PAPX: usize = 13;
const IDX_STTB_FFN: usize = 15;
const IDX_DOP: usize = 31;
const IDX_CLX: usize = 33;
const IDX_PLCF_BTE_LVC: usize = 86;
/// One 512-byte FKP page fits 29 paragraph runs: `(29+1)*4 + 29*13 = 497 <= 506`.
const PAPX_RUNS_PER_PAGE: usize = 29;
/// `PapxInFkp` for `istd = 0`: `cb = 0`, `cb' = 1`, `istd = 0`, placed at `bOffset * 2 = 506`.
const PAPX_B_OFFSET: u8 = 253;

/// Fail-closed limits preventing unbounded stream construction from oversized documents.
const MAX_DOC_PARAGRAPHS: usize = 500_000;
const MAX_DOC_TABLES: usize = 65_535;
const MAX_DOC_TEXT_UNITS: usize = 100_000_000;

fn too_large(what: &str) -> EasyOfficeError {
    EasyOfficeError::ResourceBudgetExceeded(format!("DOC {what}가 형식 상한을 초과했습니다."))
}

fn to_u32(n: usize, what: &str) -> Result<u32, EasyOfficeError> {
    u32::try_from(n).map_err(|_| too_large(what))
}

fn set_fc_lcb(word: &mut [u8], index: usize, fc: usize, lcb: usize) -> Result<(), EasyOfficeError> {
    let at = FIB_FCLCB_BASE + index * 8;
    write_u32_le(word, at, to_u32(fc, "스트림 오프셋")?);
    write_u32_le(word, at + 4, to_u32(lcb, "구조 길이")?);
    Ok(())
}

fn pad_to(buf: &mut Vec<u8>, align: usize) {
    let rem = buf.len() % align;
    if rem != 0 {
        buf.resize(buf.len() + (align - rem), 0);
    }
}

/// Word paragraphs cannot contain CR/LF; soft breaks map to `0x0B` and other C0 controls become spaces.
fn sanitize(text: &str, tab_ok: bool) -> String {
    text.chars()
        .map(|c| match c {
            '\r' | '\n' | '\u{000B}' => '\u{000B}',
            '\t' if tab_ok => '\t',
            c if (c as u32) < 0x20 || c == '\u{007F}' => ' ',
            c => c,
        })
        .collect()
}

/// Visible paragraphs: body paragraphs followed by each table row as one tab-separated paragraph.
fn visible_paragraphs(payload: &LegacyDocPayload) -> Result<Vec<String>, EasyOfficeError> {
    if payload.paragraphs.len() > MAX_DOC_PARAGRAPHS {
        return Err(too_large("문단 개수"));
    }
    if payload.tables.len() > MAX_DOC_TABLES {
        return Err(too_large("표 개수"));
    }
    let mut out: Vec<String> = payload
        .paragraphs
        .iter()
        .map(|p| sanitize(p, true))
        .collect();
    for table in &payload.tables {
        if out.len().saturating_add(table.len()) > MAX_DOC_PARAGRAPHS {
            return Err(too_large("문단 개수"));
        }
        for row in table {
            let cells: Vec<String> = row.iter().map(|c| sanitize(c, false)).collect();
            out.push(cells.join("\t"));
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    Ok(out)
}

/// Builds a 1024-byte `WordDocument` header (`[MS-DOC] §2.5.1-2.5.6`), aligned so body text begins on page 2.
fn build_word_head() -> Vec<u8> {
    let mut head = vec![0u8; WORD_HEAD_LEN];
    write_u16_le(&mut head, 0, 0xA5EC); // wIdent
    write_u16_le(&mut head, 2, 0x00C1); // nFib (Word 97)
    write_u16_le(&mut head, 6, 0x0409); // lid (en-US)
    write_u16_le(
        &mut head,
        10,
        LegacyOle2Codec::DOC_FLAG_WHICH_TBL_STM | 0x1000, // fWhichTblStm (1Table) | fExtChar
    );
    write_u16_le(&mut head, 12, 0x00BF); // nFibBack
    write_u16_le(&mut head, 32, 14); // csw
    write_u16_le(&mut head, 60, 0x0409); // FibRgW97.lidFE
    write_u16_le(&mut head, 62, 22); // cslw
    write_u16_le(&mut head, 152, 93); // cbRgFcLcb (FibRgFcLcb97)
    head
}

/// Default US Letter section properties (`SEPX`, `[MS-DOC] §2.6.4` & `§2.9.257`):
/// 8.5" x 11" page (12240 x 15840 twips), 1.25" left/right margins, 1.0" top/bottom margins.
fn default_sepx() -> [u8; 30] {
    const SPRMS: [(u16, u16); 7] = [
        (0xB01F, 12_240), // sprmSXaPage
        (0xB020, 15_840), // sprmSYaPage
        (0xB021, 1_800),  // sprmSDxaLeft
        (0xB022, 1_800),  // sprmSDxaRight
        (0x9023, 1_440),  // sprmSDyaTop
        (0x9024, 1_440),  // sprmSDyaBottom
        (0xB025, 0),      // sprmSDzaGutter
    ];
    let mut out = [0u8; 30];
    let cb = (SPRMS.len() * 4) as u16;
    out[0..2].copy_from_slice(&cb.to_le_bytes());
    for (idx, (sprm, val)) in SPRMS.iter().enumerate() {
        let at = 2 + idx * 4;
        out[at..at + 2].copy_from_slice(&sprm.to_le_bytes());
        out[at + 2..at + 4].copy_from_slice(&val.to_le_bytes());
    }
    out
}

/// Minimal `[MS-DOC] §2.9.270` `STSH` stylesheet defining the built-in `Normal` paragraph style (`istd = 0`).
fn build_stsh() -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    // STSHI (`cbStshi = 18`, `[MS-DOC] §2.9.272`).
    out.extend_from_slice(&18u16.to_le_bytes()); // cbStshi
    out.extend_from_slice(&1u16.to_le_bytes()); // cstd
    out.extend_from_slice(&10u16.to_le_bytes()); // cbSTDBaseInFile
    out.extend_from_slice(&1u16.to_le_bytes()); // fStdStylenamesWritten
    out.extend_from_slice(&1u16.to_le_bytes()); // stiMaxWhenSaved
    out.extend_from_slice(&10u16.to_le_bytes()); // istdMaxFixedWhenSaved
    out.extend_from_slice(&2u16.to_le_bytes()); // nVerBuiltInNamesWhenSaved
    out.extend_from_slice(&[0u8; 6]); // ftcAsci, ftcFE, ftcOther

    // STD 0 (`[MS-DOC] §2.9.260-261`): `sti = 0` (Normal), `stk = 1` (paragraph), `istdBase = 0x0FFF`.
    let name: Vec<u16> = "Normal".encode_utf16().collect();
    let cb_std = 10 + 2 + (name.len() + 1) * 2;
    let word0: u16 = 0x0000; // sti=0 | fScratch=0 | fInvalHeight=0 | fHasUpe=0 | fMassCopy=0
    let word1: u16 = (0x0FFF << 4) | 0x0001; // istdBase=0x0FFF (nil) | stk=1 (paragraph)
    let word2: u16 = 0x0000; // istdNext=0 | cupx=0
    out.extend_from_slice(&(cb_std as u16).to_le_bytes());
    out.extend_from_slice(&word0.to_le_bytes());
    out.extend_from_slice(&word1.to_le_bytes());
    out.extend_from_slice(&word2.to_le_bytes());
    out.extend_from_slice(&(cb_std as u16).to_le_bytes()); // bchUpe = size of STD
    out.extend_from_slice(&0u16.to_le_bytes()); // grfstd
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    for unit in name {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Minimal `[MS-DOC] §2.9.271` `SttbFfn` font table (`[MS-DOC] §2.9.77 FFN`).
fn build_sttb_ffn() -> Result<Vec<u8>, EasyOfficeError> {
    // ff (bits 4..=6) | fTrueType (bit 2 = 0x04) | prq (bits 0..=1 = 2 variable).
    const FONTS: [(&str, u8); 2] = [("Times New Roman", 0x16), ("Arial", 0x26)];
    let mut out = Vec::with_capacity(144);
    out.extend_from_slice(&(FONTS.len() as u16).to_le_bytes()); // cData
    out.extend_from_slice(&0u16.to_le_bytes()); // cbExtra
    for (name, ffid) in FONTS {
        let name16: Vec<u16> = name.encode_utf16().collect();
        let entry_len = 1 + 1 + 2 + 1 + 1 + 10 + 24 + (name16.len() + 1) * 2;
        let cb_m1 = u8::try_from(entry_len - 1).map_err(|_| too_large("글꼴 이름"))?;
        out.push(cb_m1); // cbFfnM1
        out.push(ffid); // prq | fTrueType | ff
        out.extend_from_slice(&400i16.to_le_bytes()); // wWeight
        out.push(0); // chs (ANSI)
        out.push(0); // ixchSzAlt
        out.extend_from_slice(&[0u8; 10]); // panose
        out.extend_from_slice(&[0u8; 24]); // fs (FONTSIGNATURE)
        for unit in name16 {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    Ok(out)
}

/// Default `[MS-DOC] §2.7.5` `Dop97` (500 bytes, default tab stop 720 twips = 0.5 in).
fn build_dop97() -> Vec<u8> {
    let mut dop = vec![0u8; 500];
    write_u16_le(&mut dop, 10, 720);
    dop
}

/// 512-byte CHPX/LVC-style FKP (`[MS-DOC] §2.9.34`) with a single run and empty property data.
fn single_run_fkp(fc_first: u32, fc_lim: u32) -> Vec<u8> {
    let mut page = vec![0u8; PAGE];
    write_u32_le(&mut page, 0, fc_first);
    write_u32_le(&mut page, 4, fc_lim);
    page[PAGE - 1] = 1;
    page
}

/// 512-byte PAPX FKP (`[MS-DOC] §2.9.173`); every run references a shared `istd = 0` `PapxInFkp`.
fn papx_fkp(bounds: &[u32]) -> Vec<u8> {
    let runs = bounds.len() - 1;
    let mut page = vec![0u8; PAGE];
    for (i, fc) in bounds.iter().enumerate() {
        write_u32_le(&mut page, i * 4, *fc);
    }
    let rgbx = (runs + 1) * 4;
    for i in 0..runs {
        page[rgbx + i * 13] = PAPX_B_OFFSET;
    }
    let papx = usize::from(PAPX_B_OFFSET) * 2;
    page[papx] = 0; // cb = 0 -> cb' follows
    page[papx + 1] = 1; // cb' = 1 word -> 2-byte grpprlInPapx (`istd = 0`)
    page[PAGE - 1] = runs as u8;
    page
}

fn append_private_trailer(
    word: &mut Vec<u8>,
    payload: &LegacyDocPayload,
) -> Result<(), EasyOfficeError> {
    let start = word.len();
    append_len_prefixed_utf16le(word, &payload.title);
    word.extend_from_slice(&to_u32(payload.paragraphs.len(), "문단 개수")?.to_le_bytes());
    for p in &payload.paragraphs {
        append_len_prefixed_utf16le(word, p);
    }
    word.extend_from_slice(&to_u32(payload.tables.len(), "표 개수")?.to_le_bytes());
    for tbl in &payload.tables {
        let rows = u16::try_from(tbl.len()).map_err(|_| too_large("표 행 개수"))?;
        word.extend_from_slice(&rows.to_le_bytes());
        for row in tbl {
            let cols = u16::try_from(row.len()).map_err(|_| too_large("표 열 개수"))?;
            word.extend_from_slice(&cols.to_le_bytes());
            for cell in row {
                append_len_prefixed_utf16le(word, cell);
            }
        }
    }
    word.extend_from_slice(&to_u32(start, "트레일러 위치")?.to_le_bytes());
    word.extend_from_slice(&LegacyOle2Codec::DOC_TRAILER_MAGIC.to_le_bytes());
    Ok(())
}

/// Builds the `WordDocument` and `1Table` streams of a Word 97-2003 binary document.
pub(crate) fn build_doc_streams(
    payload: &LegacyDocPayload,
) -> Result<(Vec<u8>, Vec<u8>), EasyOfficeError> {
    let paragraphs = visible_paragraphs(payload)?;
    let mut text16: Vec<u16> = Vec::new();
    // Character offset (CP) where every paragraph (including its terminating CR) ends.
    let mut para_cp_end: Vec<usize> = Vec::with_capacity(paragraphs.len());
    for p in &paragraphs {
        let add_units = p
            .encode_utf16()
            .count()
            .checked_add(1)
            .ok_or_else(|| too_large("문자 수"))?;
        if text16.len().saturating_add(add_units) > MAX_DOC_TEXT_UNITS {
            return Err(too_large("문자 수"));
        }
        text16.extend(p.encode_utf16());
        text16.push(0x000D);
        para_cp_end.push(text16.len());
    }
    let ccp = text16.len();

    // ---- WordDocument stream
    let mut word = build_word_head();
    let text_fc = word.len();
    for unit in &text16 {
        word.extend_from_slice(&unit.to_le_bytes());
    }
    let text_end_fc = word.len();
    pad_to(&mut word, PAGE);

    let fc_of = |cp: usize| -> Result<u32, EasyOfficeError> {
        let byte_off = cp
            .checked_mul(2)
            .and_then(|b| text_fc.checked_add(b))
            .ok_or_else(|| too_large("텍스트 오프셋"))?;
        to_u32(byte_off, "텍스트 오프셋")
    };
    let fc_first = fc_of(0)?;
    let fc_lim = fc_of(ccp)?;

    let chpx_pn = to_u32(word.len() / PAGE, "페이지 번호")?;
    word.extend_from_slice(&single_run_fkp(fc_first, fc_lim));

    let mut papx_bounds: Vec<u32> = Vec::new();
    let mut papx_pns: Vec<u32> = Vec::new();
    let mut prev_cp = 0usize;
    for chunk in para_cp_end.chunks(PAPX_RUNS_PER_PAGE) {
        let mut bounds = vec![fc_of(prev_cp)?];
        for end in chunk {
            bounds.push(fc_of(*end)?);
        }
        prev_cp = chunk[chunk.len() - 1];
        papx_pns.push(to_u32(word.len() / PAGE, "페이지 번호")?);
        papx_bounds.push(bounds[0]);
        word.extend_from_slice(&papx_fkp(&bounds));
    }
    papx_bounds.push(fc_lim);

    let lvc_pn = to_u32(word.len() / PAGE, "페이지 번호")?;
    word.extend_from_slice(&single_run_fkp(fc_first, fc_lim));

    let sepx_fc = word.len();
    word.extend_from_slice(&default_sepx());
    pad_to(&mut word, PAGE);

    append_private_trailer(&mut word, payload)?;

    // ---- 1Table stream
    let mut table = Vec::with_capacity(768);
    let fc_stshf = table.len();
    table.extend_from_slice(&build_stsh());
    let lcb_stshf = table.len() - fc_stshf;
    pad_to(&mut table, 4);

    // PlcfSed (`[MS-DOC] §2.8.26`): 2 CPs (8 bytes) + 1 Sed (12 bytes) = 20 bytes.
    let fc_sed = table.len();
    table.extend_from_slice(&0u32.to_le_bytes());
    table.extend_from_slice(&to_u32(ccp, "문자 수")?.to_le_bytes());
    table.extend_from_slice(&0u16.to_le_bytes()); // Sed.fn
    table.extend_from_slice(&to_u32(sepx_fc, "구역 속성 오프셋")?.to_le_bytes()); // Sed.fcSepx
    table.extend_from_slice(&0u16.to_le_bytes()); // Sed.fnMpr
    table.extend_from_slice(&0u32.to_le_bytes()); // Sed.fcMpr
    let lcb_sed = table.len() - fc_sed;
    pad_to(&mut table, 4);

    let fc_ffn = table.len();
    table.extend_from_slice(&build_sttb_ffn()?);
    let lcb_ffn = table.len() - fc_ffn;
    pad_to(&mut table, 4);

    let fc_dop = table.len();
    table.extend_from_slice(&build_dop97());
    let lcb_dop = table.len() - fc_dop;
    pad_to(&mut table, 4);

    // Clx (`[MS-DOC] §2.9.38`): Pcdt (0x02) holding one PlcPcd with a single UTF-16LE piece.
    let fc_clx = table.len();
    table.push(0x02);
    table.extend_from_slice(&16u32.to_le_bytes()); // cb = 2*4 + 1*8
    table.extend_from_slice(&0u32.to_le_bytes());
    table.extend_from_slice(&to_u32(ccp, "문자 수")?.to_le_bytes());
    table.extend_from_slice(&0u16.to_le_bytes()); // Pcd.flags
    table.extend_from_slice(&fc_first.to_le_bytes()); // FcCompressed (bit 30 clear = UTF-16LE)
    table.extend_from_slice(&0u16.to_le_bytes()); // Pcd.prm
    let lcb_clx = table.len() - fc_clx;

    let fc_chpx = table.len();
    table.extend_from_slice(&fc_first.to_le_bytes());
    table.extend_from_slice(&fc_lim.to_le_bytes());
    table.extend_from_slice(&chpx_pn.to_le_bytes());
    let lcb_chpx = table.len() - fc_chpx;

    let fc_papx = table.len();
    for fc in &papx_bounds {
        table.extend_from_slice(&fc.to_le_bytes());
    }
    for pn in &papx_pns {
        table.extend_from_slice(&pn.to_le_bytes());
    }
    let lcb_papx = table.len() - fc_papx;

    let fc_lvc = table.len();
    table.extend_from_slice(&fc_first.to_le_bytes());
    table.extend_from_slice(&fc_lim.to_le_bytes());
    table.extend_from_slice(&lvc_pn.to_le_bytes());
    let lcb_lvc = table.len() - fc_lvc;

    // ---- FIB offsets and table entries
    write_u32_le(&mut word, FIB_FC_MIN, fc_first);
    write_u32_le(
        &mut word,
        FIB_FC_MAC,
        to_u32(text_end_fc, "텍스트 끝 오프셋")?,
    );
    let cb_mac = to_u32(word.len(), "스트림 크기")?;
    write_u32_le(&mut word, FIB_CB_MAC, cb_mac);
    write_u32_le(&mut word, FIB_CCP_TEXT, to_u32(ccp, "문자 수")?);
    set_fc_lcb(&mut word, IDX_STSHF_ORIG, fc_stshf, lcb_stshf)?;
    set_fc_lcb(&mut word, IDX_STSHF, fc_stshf, lcb_stshf)?;
    set_fc_lcb(&mut word, IDX_PLCF_SED, fc_sed, lcb_sed)?;
    set_fc_lcb(&mut word, IDX_STTB_FFN, fc_ffn, lcb_ffn)?;
    set_fc_lcb(&mut word, IDX_DOP, fc_dop, lcb_dop)?;
    set_fc_lcb(&mut word, IDX_CLX, fc_clx, lcb_clx)?;
    set_fc_lcb(&mut word, IDX_PLCF_BTE_CHPX, fc_chpx, lcb_chpx)?;
    set_fc_lcb(&mut word, IDX_PLCF_BTE_PAPX, fc_papx, lcb_papx)?;
    set_fc_lcb(&mut word, IDX_PLCF_BTE_LVC, fc_lvc, lcb_lvc)?;
    Ok((word, table))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(d: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([d[o], d[o + 1]])
    }

    #[test]
    fn stsh_and_font_table_match_ms_doc_spec_fields() {
        let stsh = build_stsh();
        // STSHI length = 2 + 18 = 20; STD 0 starts at offset 20.
        assert_eq!(u16_at(&stsh, 0), 18);
        assert_eq!(u16_at(&stsh, 2), 1);
        let cb_std = u16_at(&stsh, 20);
        assert_eq!(usize::from(cb_std), 26);
        assert_eq!(u16_at(&stsh, 22) & 0x0FFF, 0); // sti = 0 (Normal)
        assert_eq!(u16_at(&stsh, 24) & 0x000F, 1); // stk = 1 (paragraph style)
        assert_eq!(u16_at(&stsh, 24) >> 4, 0x0FFF); // istdBase = nil
        assert_eq!(u16_at(&stsh, 28), cb_std); // bchUpe matches STD size

        let ffn = build_sttb_ffn().unwrap();
        assert_eq!(u16_at(&ffn, 0), 2);
        let first_len = usize::from(ffn[4]) + 1;
        assert_ne!(ffn[5] & 0x04, 0, "fTrueType bit must be set");
        let second_len = usize::from(ffn[4 + first_len]) + 1;
        assert_eq!(4 + first_len + second_len, ffn.len());
    }

    #[test]
    fn oversize_doc_payload_fails_closed() {
        let payload = LegacyDocPayload {
            title: String::new(),
            paragraphs: vec!["a".to_string(); MAX_DOC_PARAGRAPHS + 1],
            tables: Vec::new(),
        };
        let err = build_doc_streams(&payload).unwrap_err();
        assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
    }
}
