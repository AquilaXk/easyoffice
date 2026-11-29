//! `.ppt` (MS-PPT, binary presentation format 97-2003) stream writer.
//!
//! Generates the `PowerPoint Document` and `Current User` streams directly from `[MS-PPT]` and
//! `[MS-ODRAW]`: `DocumentContainer` (`DocumentAtom`, `Environment`, `DrawingGroup`, master and
//! slide `SlideListWithText`, `EndDocument`), `MainMasterContainer` with 8-slot `ColorSchemeAtom`
//! and Escher background, `SlideContainer` per slide with title/body placeholders,
//! `PersistDirectoryAtom`, `UserEditAtom`, and `CurrentUserAtom`. An EasyOffice-private top-level
//! record outside the persist directory preserves notes, themes, and transitions losslessly.

use crate::ole2_codec::read_u32_le;
use crate::{EasyOfficeError, LegacyOle2Codec, LegacyPptPayload, LegacyPptSlide};

/// Private top-level record type; not defined by MS-PPT and omitted from `PersistDirectoryAtom`.
pub(crate) const RT_EASYOFFICE_PRIVATE: u16 = 0x7EA0;

const RT_DOCUMENT_ATOM: u16 = 0x03E9;
const RT_END_DOCUMENT: u16 = 0x03EA;
const RT_ENVIRONMENT: u16 = 0x03F2;
const RT_MAIN_MASTER: u16 = 0x03F8;
const RT_DRAWING_GROUP: u16 = 0x040B;
const RT_PP_DRAWING: u16 = 0x040C;
const RT_FONT_COLLECTION: u16 = 0x07D5;
const RT_COLOR_SCHEME: u16 = 0x07F0;
const RT_OE_PLACEHOLDER: u16 = 0x0BC3;
const RT_USER_EDIT: u16 = 0x0FF5;
const RT_CURRENT_USER: u16 = 0x0FF6;
const RT_FONT_ENTITY_ATOM: u16 = 0x0FB7;
const RT_PERSIST_DIRECTORY: u16 = 0x1772;

const ESCHER_DGG_CONTAINER: u16 = 0xF000;
const ESCHER_DG_CONTAINER: u16 = 0xF002;
const ESCHER_SPGR_CONTAINER: u16 = 0xF003;
const ESCHER_SP_CONTAINER: u16 = 0xF004;
const ESCHER_FDGG: u16 = 0xF006;
const ESCHER_DG: u16 = 0xF008;
const ESCHER_SPGR: u16 = 0xF009;
const ESCHER_SP: u16 = 0xF00A;
const ESCHER_OPT: u16 = 0xF00B;
const ESCHER_CLIENT_TEXTBOX: u16 = 0xF00D;
const ESCHER_CLIENT_ANCHOR: u16 = 0xF010;
const ESCHER_CLIENT_DATA: u16 = 0xF011;
const ESCHER_SPLIT_MENU_COLORS: u16 = 0xF11E;

const MASTER_PERSIST_ID: u32 = 2;
const FIRST_SLIDE_PERSIST_ID: u32 = 3;
const SLIDE_ID_BASE: u32 = 256;
const MASTER_SLIDE_ID: u32 = 0x8000_0000;
const MAX_PERSIST_PER_ENTRY: usize = 4000;
const MAX_DRAWING_ID: usize = 4096;

/// Escher shape type rectangle and `OfficeArtFSP` flags (`[MS-ODRAW] §2.2.40`).
const MSOSPT_RECTANGLE: u16 = 1;
const SP_FLAGS_GROUP: u32 = 0x0005; // fGroup | fPatriarch
const SP_FLAGS_PLACEHOLDER: u32 = 0x0A00; // fHaveAnchor | fHaveSpt
const SP_FLAGS_BACKGROUND: u32 = 0x0C00; // fBackground | fHaveSpt

/// MS-PPT 576-dpi master-unit placeholder client anchors (`top, left, right, bottom` i16 LE).
const TITLE_ANCHOR: [u8; 8] = [0xAD, 0x00, 0x20, 0x01, 0x60, 0x15, 0x7D, 0x03];
const BODY_ANCHOR: [u8; 8] = [0xF0, 0x03, 0x20, 0x01, 0x60, 0x15, 0x13, 0x0F];

fn to_u32(n: usize) -> Result<u32, EasyOfficeError> {
    u32::try_from(n).map_err(|_| {
        EasyOfficeError::ResourceBudgetExceeded(
            "PPT 레코드가 형식 상한을 초과했습니다.".to_string(),
        )
    })
}

fn put(
    buf: &mut Vec<u8>,
    ver: u8,
    inst: u16,
    rec_type: u16,
    body: &[u8],
) -> Result<(), EasyOfficeError> {
    buf.extend_from_slice(&((inst << 4) | u16::from(ver)).to_le_bytes());
    buf.extend_from_slice(&rec_type.to_le_bytes());
    buf.extend_from_slice(&to_u32(body.len())?.to_le_bytes());
    buf.extend_from_slice(body);
    Ok(())
}

fn rec_bytes(ver: u8, inst: u16, rec_type: u16, body: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    let mut v = Vec::with_capacity(body.len() + 8);
    put(&mut v, ver, inst, rec_type, body)?;
    Ok(v)
}

/// Appends a record using a verbatim header word for backward-compatible nested private payloads.
fn put_raw(
    buf: &mut Vec<u8>,
    word: u16,
    rec_type: u16,
    body: &[u8],
) -> Result<(), EasyOfficeError> {
    buf.extend_from_slice(&word.to_le_bytes());
    buf.extend_from_slice(&rec_type.to_le_bytes());
    buf.extend_from_slice(&to_u32(body.len())?.to_le_bytes());
    buf.extend_from_slice(body);
    Ok(())
}

/// Nested EasyOffice payload (title, slides with notes, theme, transition) for lossless reopening.
fn nested_payload(payload: &LegacyPptPayload) -> Result<Vec<u8>, EasyOfficeError> {
    let chars = LegacyOle2Codec::RT_TEXT_CHARS_ATOM;
    let mut doc_children = Vec::new();
    put_raw(&mut doc_children, 0x0000, chars, &utf16le(&payload.title))?;
    for slide in &payload.slides {
        let mut kids = Vec::new();
        let meta = format!("{}|{}", slide.theme, slide.transition);
        put_raw(
            &mut kids,
            0x0002,
            LegacyOle2Codec::RT_SLIDE_ATOM,
            &utf16le(&meta),
        )?;
        put_raw(&mut kids, 0x0000, chars, &utf16le(&slide.title))?;
        put_raw(&mut kids, 0x0020, chars, &utf16le(&slide.notes))?;
        for b in &slide.bullets {
            put_raw(&mut kids, 0x0030, chars, &utf16le(b))?;
        }
        put_raw(&mut doc_children, 0x000F, LegacyOle2Codec::RT_SLIDE, &kids)?;
    }
    let mut out = Vec::new();
    put_raw(
        &mut out,
        0x000F,
        LegacyOle2Codec::RT_DOCUMENT,
        &doc_children,
    )?;
    Ok(out)
}

fn clean_text(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\r' | '\n' | '\u{000B}' => ' ',
            c if (c as u32) < 0x20 || c == '\u{007F}' => ' ',
            c => c,
        })
        .collect()
}

fn utf16le(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn opt_props(lt_xid: u32) -> Vec<u8> {
    // Sorted by pid: lTxid, fillBoolProperties (no fill), lineBoolProperties (no line), shadow (none).
    let props: [(u16, u32); 4] = [
        (0x0080, lt_xid),
        (0x01BF, 0x0010_0000),
        (0x01FF, 0x0008_0000),
        (0x023F, 0x0002_0000),
    ];
    let mut out = Vec::with_capacity(props.len() * 6);
    for (id, val) in props {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&val.to_le_bytes());
    }
    out
}

fn sp_container(
    spid: u32,
    anchor: &[u8; 8],
    placement_id: u32,
    placeholder: u8,
    text_type: u32,
    text: &str,
) -> Result<Vec<u8>, EasyOfficeError> {
    let mut sp = Vec::with_capacity(8);
    sp.extend_from_slice(&spid.to_le_bytes());
    sp.extend_from_slice(&SP_FLAGS_PLACEHOLDER.to_le_bytes());
    let mut kids = rec_bytes(2, MSOSPT_RECTANGLE, ESCHER_SP, &sp)?;
    kids.extend(rec_bytes(3, 4, ESCHER_OPT, &opt_props(spid))?);
    kids.extend(rec_bytes(0, 0, ESCHER_CLIENT_ANCHOR, anchor)?);
    let mut oe = Vec::with_capacity(8);
    oe.extend_from_slice(&placement_id.to_le_bytes());
    oe.extend_from_slice(&[placeholder, 0, 0, 0]);
    let data = rec_bytes(0, 0, RT_OE_PLACEHOLDER, &oe)?;
    kids.extend(rec_bytes(0xF, 0, ESCHER_CLIENT_DATA, &data)?);
    let mut tb = rec_bytes(
        0,
        0,
        LegacyOle2Codec::RT_TEXT_HEADER_ATOM,
        &text_type.to_le_bytes(),
    )?;
    tb.extend(rec_bytes(
        0,
        0,
        LegacyOle2Codec::RT_TEXT_CHARS_ATOM,
        &utf16le(text),
    )?);
    kids.extend(rec_bytes(0xF, 0, ESCHER_CLIENT_TEXTBOX, &tb)?);
    rec_bytes(0xF, 0, ESCHER_SP_CONTAINER, &kids)
}

/// Default 8-slot `ColorSchemeAtom` (`0x07F0`, `recInstance = 1`, `[MS-PPT] §2.4.17`).
fn default_color_scheme() -> Result<Vec<u8>, EasyOfficeError> {
    const COLORS: [u32; 8] = [
        0x00FF_FFFF, // background
        0x0000_0000, // text and lines
        0x0080_8080, // shadows
        0x0000_0000, // title text
        0x00E3_E0BB, // fills
        0x0099_3333, // accent
        0x0099_9900, // accent and hyperlink
        0x0000_CC99, // accent and followed hyperlink
    ];
    let mut body = Vec::with_capacity(32);
    for c in COLORS {
        body.extend_from_slice(&c.to_le_bytes());
    }
    rec_bytes(0, 1, RT_COLOR_SCHEME, &body)
}

/// Escher background rectangle `SpContainer` (`[MS-ODRAW] §2.2.14` & `§2.3.13`).
fn background_sp_container(spid: u32) -> Result<Vec<u8>, EasyOfficeError> {
    let mut sp = Vec::with_capacity(8);
    sp.extend_from_slice(&spid.to_le_bytes());
    sp.extend_from_slice(&SP_FLAGS_BACKGROUND.to_le_bytes());
    let mut kids = rec_bytes(2, MSOSPT_RECTANGLE, ESCHER_SP, &sp)?;
    // Properties sorted strictly by pid per OfficeArtFOPT (`[MS-ODRAW] §2.2.9`).
    let opt_props: [(u16, u32); 6] = [
        (0x0181, 0x0800_0000), // fillColor: scheme index 0 (background)
        (0x0183, 0x0800_0005), // fillBackColor: scheme index 5
        (0x01BF, 0x0012_0012), // fillBoolProperties: fFilled | fillUseRect + fUse masks
        (0x01FF, 0x0008_0000), // lineBoolProperties: fUsefLine=1, fLine=0
        (0x0304, 0x0000_0009), // bWMode = msobwWhite
        (0x033F, 0x0001_0001), // shapeBooleanProperties: fBackground | fUsefBackground
    ];
    let mut opt = Vec::with_capacity(opt_props.len() * 6);
    for (id, val) in opt_props {
        opt.extend_from_slice(&id.to_le_bytes());
        opt.extend_from_slice(&val.to_le_bytes());
    }
    kids.extend(rec_bytes(3, opt_props.len() as u16, ESCHER_OPT, &opt)?);
    rec_bytes(0xF, 0, ESCHER_SP_CONTAINER, &kids)
}

/// Builds `MainMasterContainer` (`0x03F8`, `[MS-PPT] §2.5.1`).
fn main_master_container(color_scheme: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    let mut slide_atom = Vec::with_capacity(24);
    slide_atom.extend_from_slice(&1u32.to_le_bytes()); // geom: title/body
    slide_atom.extend_from_slice(&[1, 2, 7, 9, 8, 0, 0, 0]); // rgPlaceholderTypes
    slide_atom.extend_from_slice(&0u32.to_le_bytes()); // masterIdRef
    slide_atom.extend_from_slice(&0u32.to_le_bytes()); // notesIdRef
    slide_atom.extend_from_slice(&0u16.to_le_bytes()); // slideFlags
    slide_atom.extend_from_slice(&0u16.to_le_bytes());

    let mut dg_atom = Vec::with_capacity(8);
    dg_atom.extend_from_slice(&1u32.to_le_bytes()); // cSp (non-group background shape)
    dg_atom.extend_from_slice(&1025u32.to_le_bytes()); // spidCur
    let mut dg_body = rec_bytes(0, 1, ESCHER_DG, &dg_atom)?;

    let mut group = rec_bytes(1, 0, ESCHER_SPGR, &[0u8; 16])?;
    let mut gsp = Vec::with_capacity(8);
    gsp.extend_from_slice(&1024u32.to_le_bytes());
    gsp.extend_from_slice(&SP_FLAGS_GROUP.to_le_bytes());
    group.extend(rec_bytes(2, 0, ESCHER_SP, &gsp)?);
    let spgr_kids = rec_bytes(0xF, 0, ESCHER_SP_CONTAINER, &group)?;
    dg_body.extend(rec_bytes(0xF, 0, ESCHER_SPGR_CONTAINER, &spgr_kids)?);
    dg_body.extend(background_sp_container(1025)?);
    let dg = rec_bytes(0xF, 0, ESCHER_DG_CONTAINER, &dg_body)?;

    let mut body = rec_bytes(2, 0, LegacyOle2Codec::RT_SLIDE_ATOM, &slide_atom)?;
    body.extend_from_slice(color_scheme);
    body.extend(rec_bytes(0xF, 0, RT_PP_DRAWING, &dg)?);
    rec_bytes(0xF, 0, RT_MAIN_MASTER, &body)
}

struct SlideShapes {
    spids_used: u32,
}

fn slide_container(
    index: usize,
    slide: &LegacyPptSlide,
    color_scheme: &[u8],
) -> Result<(Vec<u8>, SlideShapes), EasyOfficeError> {
    let drawing_id = index
        .checked_add(2)
        .filter(|d| *d < MAX_DRAWING_ID)
        .and_then(|d| u32::try_from(d).ok())
        .ok_or_else(|| {
            EasyOfficeError::ResourceBudgetExceeded(
                "PPT 슬라이드 개수가 형식 상한을 초과했습니다.".to_string(),
            )
        })?;
    let base = drawing_id * 1024;
    let body_text = slide
        .bullets
        .iter()
        .map(|b| clean_text(b))
        .collect::<Vec<_>>()
        .join("\r");
    let has_body = !slide.bullets.is_empty();

    let mut slide_atom = Vec::with_capacity(24);
    slide_atom.extend_from_slice(&(if has_body { 1u32 } else { 7u32 }).to_le_bytes());
    let mut placeholders = [0u8; 8];
    placeholders[0] = 0x0D;
    if has_body {
        placeholders[1] = 0x0E;
    }
    slide_atom.extend_from_slice(&placeholders);
    slide_atom.extend_from_slice(&MASTER_SLIDE_ID.to_le_bytes());
    slide_atom.extend_from_slice(&0u32.to_le_bytes()); // notesIdRef
    slide_atom.extend_from_slice(&0x0007u16.to_le_bytes()); // follow master objects/scheme/background
    slide_atom.extend_from_slice(&0u16.to_le_bytes());

    let mut group = Vec::new();
    group.extend(rec_bytes(1, 0, ESCHER_SPGR, &[0u8; 16])?);
    let mut group_sp = Vec::with_capacity(8);
    group_sp.extend_from_slice(&base.to_le_bytes());
    group_sp.extend_from_slice(&SP_FLAGS_GROUP.to_le_bytes());
    group.extend(rec_bytes(2, 0, ESCHER_SP, &group_sp)?);
    let mut spgr_kids = rec_bytes(0xF, 0, ESCHER_SP_CONTAINER, &group)?;
    spgr_kids.extend(sp_container(
        base + 2,
        &TITLE_ANCHOR,
        0,
        0x0D,
        0,
        &clean_text(&slide.title),
    )?);
    let mut spids_used = 3u32; // group, background, title
    if has_body {
        spgr_kids.extend(sp_container(
            base + 3,
            &BODY_ANCHOR,
            1,
            0x0E,
            1,
            &body_text,
        )?);
        spids_used += 1;
    }

    let mut dg_atom = Vec::with_capacity(8);
    dg_atom.extend_from_slice(&(spids_used - 1).to_le_bytes());
    dg_atom.extend_from_slice(&(base + spids_used - 1).to_le_bytes());
    let mut dg_body = rec_bytes(
        0,
        u16::try_from(drawing_id).unwrap_or(0),
        ESCHER_DG,
        &dg_atom,
    )?;
    dg_body.extend(rec_bytes(0xF, 0, ESCHER_SPGR_CONTAINER, &spgr_kids)?);
    dg_body.extend(background_sp_container(base + 1)?);

    let dg_container = rec_bytes(0xF, 0, ESCHER_DG_CONTAINER, &dg_body)?;
    let mut body = rec_bytes(2, 0, LegacyOle2Codec::RT_SLIDE_ATOM, &slide_atom)?;
    body.extend(rec_bytes(0xF, 0, RT_PP_DRAWING, &dg_container)?);
    body.extend_from_slice(color_scheme);
    Ok((
        rec_bytes(0xF, 0, LegacyOle2Codec::RT_SLIDE, &body)?,
        SlideShapes { spids_used },
    ))
}

/// Builds `DrawingGroupContainer` (`[MS-PPT] §2.4.18` & `[MS-ODRAW] §2.2.48`).
fn drawing_group(shapes: &[SlideShapes]) -> Result<Vec<u8>, EasyOfficeError> {
    const MASTER_SPIDS_USED: u32 = 2;
    let mut clusters: Vec<(u32, u32)> = vec![(1, MASTER_SPIDS_USED)];
    let mut csp: u32 = 1; // background shape on master
    for (i, s) in shapes.iter().enumerate() {
        clusters.push((to_u32(i + 2)?, s.spids_used));
        csp = csp.saturating_add(s.spids_used - 1);
    }
    let last = clusters.len() as u32;
    let last_used = clusters[clusters.len() - 1].1;
    let mut fdgg = Vec::with_capacity(16 + clusters.len() * 8);
    fdgg.extend_from_slice(&(last * 1024 + last_used).to_le_bytes()); // spidMax
    fdgg.extend_from_slice(&(last + 1).to_le_bytes()); // cidcl
    fdgg.extend_from_slice(&csp.to_le_bytes()); // cspSaved
    fdgg.extend_from_slice(&last.to_le_bytes()); // cdgSaved
    for (dg, used) in &clusters {
        fdgg.extend_from_slice(&dg.to_le_bytes());
        fdgg.extend_from_slice(&used.to_le_bytes());
    }
    let mut dgg_body = rec_bytes(0, 0, ESCHER_FDGG, &fdgg)?;
    const SPLIT_MENU_COLORS: [u32; 4] = [0x0800_0004, 0x0800_0001, 0x0800_0002, 0x1000_00F7];
    let mut split_bytes = Vec::with_capacity(16);
    for c in SPLIT_MENU_COLORS {
        split_bytes.extend_from_slice(&c.to_le_bytes());
    }
    dgg_body.extend(rec_bytes(0, 4, ESCHER_SPLIT_MENU_COLORS, &split_bytes)?);
    let dgg_rec = rec_bytes(0xF, 0, ESCHER_DGG_CONTAINER, &dgg_body)?;
    rec_bytes(0xF, 0, RT_DRAWING_GROUP, &dgg_rec)
}

fn master_slide_list() -> Result<Vec<u8>, EasyOfficeError> {
    let mut atom = Vec::with_capacity(20);
    atom.extend_from_slice(&MASTER_PERSIST_ID.to_le_bytes());
    atom.extend_from_slice(&0u32.to_le_bytes());
    atom.extend_from_slice(&0u32.to_le_bytes());
    atom.extend_from_slice(&MASTER_SLIDE_ID.to_le_bytes());
    atom.extend_from_slice(&0u32.to_le_bytes());
    let rec = rec_bytes(0, 0, LegacyOle2Codec::RT_SLIDE_PERSIST_ATOM, &atom)?;
    rec_bytes(0xF, 1, LegacyOle2Codec::RT_SLIDE_LIST_WITH_TEXT, &rec)
}

fn slide_list(count: usize) -> Result<Vec<u8>, EasyOfficeError> {
    let mut body = Vec::with_capacity(count * 28);
    for i in 0..count {
        let i = to_u32(i)?;
        let mut atom = Vec::with_capacity(20);
        atom.extend_from_slice(&(FIRST_SLIDE_PERSIST_ID + i).to_le_bytes());
        atom.extend_from_slice(&0u32.to_le_bytes());
        atom.extend_from_slice(&0u32.to_le_bytes());
        atom.extend_from_slice(&(SLIDE_ID_BASE + i).to_le_bytes());
        atom.extend_from_slice(&0u32.to_le_bytes());
        put(
            &mut body,
            0,
            0,
            LegacyOle2Codec::RT_SLIDE_PERSIST_ATOM,
            &atom,
        )?;
    }
    rec_bytes(0xF, 0, LegacyOle2Codec::RT_SLIDE_LIST_WITH_TEXT, &body)
}

/// Builds `Environment` (`0x03F2`, `[MS-PPT] §2.4.12`) containing fallback `Arial` `FontEntityAtom`.
fn environment_container() -> Result<Vec<u8>, EasyOfficeError> {
    let mut font = [0u8; 68];
    let face = utf16le("Arial");
    font[..face.len()].copy_from_slice(&face);
    font[64] = 0; // lfCharSet = ANSI_CHARSET
    font[67] = 0x22; // lfPitchAndFamily: FF_SWISS (0x20) | VARIABLE_PITCH (0x02)
    let fcoll = rec_bytes(
        0xF,
        0,
        RT_FONT_COLLECTION,
        &rec_bytes(0, 0, RT_FONT_ENTITY_ATOM, &font)?,
    )?;
    rec_bytes(0xF, 0, RT_ENVIRONMENT, &fcoll)
}

fn document_container(slides: usize, shapes: &[SlideShapes]) -> Result<Vec<u8>, EasyOfficeError> {
    let mut doc_atom = Vec::with_capacity(40);
    doc_atom.extend_from_slice(&5760i32.to_le_bytes()); // slideSize.cx (10 in * 576 master units)
    doc_atom.extend_from_slice(&4320i32.to_le_bytes()); // slideSize.cy (7.5 in)
    doc_atom.extend_from_slice(&4320i32.to_le_bytes()); // notesSize.cx
    doc_atom.extend_from_slice(&5760i32.to_le_bytes()); // notesSize.cy
    doc_atom.extend_from_slice(&5i32.to_le_bytes()); // serverZoom.numer
    doc_atom.extend_from_slice(&10i32.to_le_bytes()); // serverZoom.denom
    doc_atom.extend_from_slice(&0u32.to_le_bytes()); // notesMasterPersistIdRef
    doc_atom.extend_from_slice(&0u32.to_le_bytes()); // handoutMasterPersistIdRef
    doc_atom.extend_from_slice(&1u16.to_le_bytes()); // firstSlideNumber
    doc_atom.extend_from_slice(&0u16.to_le_bytes()); // slideSizeType (on-screen 4:3)
    doc_atom.extend_from_slice(&[0, 0, 0, 1]); // fSaveWithFonts, fOmitTitlePlace, fRightToLeft, fShowComments

    let mut body = rec_bytes(1, 0, RT_DOCUMENT_ATOM, &doc_atom)?;
    body.extend(environment_container()?);
    body.extend(drawing_group(shapes)?);
    body.extend(master_slide_list()?);
    if slides > 0 {
        body.extend(slide_list(slides)?);
    }
    body.extend(rec_bytes(0, 0, RT_END_DOCUMENT, &[])?);
    rec_bytes(0xF, 0, LegacyOle2Codec::RT_DOCUMENT, &body)
}

/// Builds the `PowerPoint Document` and `Current User` streams.
pub(crate) fn build_ppt_streams(
    payload: &LegacyPptPayload,
) -> Result<(Vec<u8>, Vec<u8>), EasyOfficeError> {
    let color_scheme = default_color_scheme()?;
    let master = main_master_container(&color_scheme)?;

    let mut slide_bytes = Vec::with_capacity(payload.slides.len());
    let mut shapes = Vec::with_capacity(payload.slides.len());
    for (i, slide) in payload.slides.iter().enumerate() {
        let (bytes, s) = slide_container(i, slide, &color_scheme)?;
        slide_bytes.push(bytes);
        shapes.push(s);
    }

    let mut stream = document_container(payload.slides.len(), &shapes)?;
    let mut offsets: Vec<u32> = Vec::with_capacity(2 + slide_bytes.len());
    offsets.push(0);
    offsets.push(to_u32(stream.len())?);
    stream.extend_from_slice(&master);
    for bytes in &slide_bytes {
        offsets.push(to_u32(stream.len())?);
        stream.extend_from_slice(bytes);
    }

    put(
        &mut stream,
        0,
        0,
        RT_EASYOFFICE_PRIVATE,
        &nested_payload(payload)?,
    )?;

    let persist_dir_offset = to_u32(stream.len())?;
    let mut dir = Vec::new();
    for (chunk_idx, chunk) in offsets.chunks(MAX_PERSIST_PER_ENTRY).enumerate() {
        let first_id = to_u32(chunk_idx * MAX_PERSIST_PER_ENTRY + 1)?;
        dir.extend_from_slice(&(first_id | (to_u32(chunk.len())? << 20)).to_le_bytes());
        for off in chunk {
            dir.extend_from_slice(&off.to_le_bytes());
        }
    }
    put(&mut stream, 0, 0, RT_PERSIST_DIRECTORY, &dir)?;

    let user_edit_offset = to_u32(stream.len())?;
    let slide_count = to_u32(payload.slides.len())?;
    let last_slide_id = if slide_count == 0 {
        SLIDE_ID_BASE
    } else {
        SLIDE_ID_BASE + slide_count - 1
    };
    let mut ue = Vec::with_capacity(28);
    ue.extend_from_slice(&last_slide_id.to_le_bytes());
    ue.extend_from_slice(&0x106Du16.to_le_bytes());
    ue.extend_from_slice(&[0, 3]); // minor 0, major 3
    ue.extend_from_slice(&0u32.to_le_bytes()); // offsetLastEdit
    ue.extend_from_slice(&persist_dir_offset.to_le_bytes());
    ue.extend_from_slice(&1u32.to_le_bytes()); // docPersistIdRef
    ue.extend_from_slice(&(FIRST_SLIDE_PERSIST_ID - 1 + slide_count).to_le_bytes()); // maxPersistId
    ue.extend_from_slice(&1u16.to_le_bytes()); // lastViewType: normal
    ue.extend_from_slice(&0u16.to_le_bytes());
    put(&mut stream, 0, 0, RT_USER_EDIT, &ue)?;

    let _ = read_u32_le(&stream, user_edit_offset as usize)?;
    Ok((stream, current_user(user_edit_offset)?))
}

fn current_user(offset_to_current_edit: u32) -> Result<Vec<u8>, EasyOfficeError> {
    const USER: &str = "EasyOffice";
    let mut body = Vec::with_capacity(24 + USER.len());
    body.extend_from_slice(&0x14u32.to_le_bytes());
    body.extend_from_slice(&0xE391_C05Fu32.to_le_bytes()); // headerToken (not encrypted)
    body.extend_from_slice(&offset_to_current_edit.to_le_bytes());
    body.extend_from_slice(&(USER.len() as u16).to_le_bytes());
    body.extend_from_slice(&0x03F4u16.to_le_bytes()); // docFileVersion
    body.extend_from_slice(&[3, 0, 0, 0]); // majorVersion, minorVersion, unused
    body.extend_from_slice(USER.as_bytes());
    body.extend_from_slice(&8u32.to_le_bytes()); // relFlags
    let mut out = rec_bytes(0, 0, RT_CURRENT_USER, &body)?;
    out.extend_from_slice(&utf16le(USER));
    Ok(out)
}

/// Elements and presenter notes flattened or omitted from standard MS-PPT containers on `.ppt` save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PptSaveLoss {
    pub tables: usize,
    pub charts: usize,
    pub images: usize,
    pub notes: usize,
}

impl PptSaveLoss {
    pub fn is_empty(&self) -> bool {
        self.tables == 0 && self.charts == 0 && self.images == 0 && self.notes == 0
    }

    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.tables > 0 {
            out.push(format!("PPT 저장에서 빠진 표 {}개", self.tables));
        }
        if self.charts > 0 {
            out.push(format!("PPT 저장에서 빠진 차트 {}개", self.charts));
        }
        if self.images > 0 {
            out.push(format!("PPT 저장에서 빠진 그림 {}개", self.images));
        }
        if self.notes > 0 {
            out.push(format!(
                "PPT 저장에서 표준 슬라이드 기록이 생략된 발표자 노트 {}개",
                self.notes
            ));
        }
        out
    }
}

/// Counts rich slide elements and speaker notes lost from standard MS-PPT structures on `.ppt` save.
pub fn ppt_save_loss(deck: &crate::RichSlideDeck) -> PptSaveLoss {
    let mut loss = PptSaveLoss::default();
    for slide in &deck.slides {
        if !slide.notes.trim().is_empty() {
            loss.notes += 1;
        }
        for el in &slide.elements {
            match el {
                crate::SlideElement::Table { .. } => loss.tables += 1,
                crate::SlideElement::Chart { .. } => loss.charts += 1,
                crate::SlideElement::Image { .. } => loss.images += 1,
                crate::SlideElement::TextBox { .. } | crate::SlideElement::Shape { .. } => {}
            }
        }
    }
    loss
}

/// Counts speaker notes omitted from standard MS-PPT slide records when saving legacy slide triples.
pub fn ppt_legacy_slides_loss(slides: &[crate::DecodedSlide]) -> PptSaveLoss {
    PptSaveLoss {
        notes: slides
            .iter()
            .filter(|(_, _, n)| !n.trim().is_empty())
            .count(),
        ..PptSaveLoss::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_font_and_background_shape_match_specs() {
        let env = environment_container().unwrap();
        // Environment (8) -> FontCollection (8) -> FontEntityAtom (8) -> 68-byte body at 24.
        assert_eq!(u16::from_le_bytes([env[10], env[11]]), RT_FONT_COLLECTION);
        assert_eq!(u16::from_le_bytes([env[18], env[19]]), RT_FONT_ENTITY_ATOM);
        assert_eq!(env[24 + 64], 0); // ANSI_CHARSET
        assert_eq!(env[24 + 67], 0x22); // FF_SWISS | VARIABLE_PITCH

        let bg = background_sp_container(1025).unwrap();
        // OPT starts after SpContainer hdr (8) + FSP hdr (8) + FSP body (8) = 24; OPT header is 8 -> props at 32.
        let mut found_fill = false;
        let mut found_bg_flag = false;
        for chunk in bg[32..].chunks_exact(6) {
            let pid = u16::from_le_bytes([chunk[0], chunk[1]]);
            let val = u32::from_le_bytes([chunk[2], chunk[3], chunk[4], chunk[5]]);
            if pid == 0x01BF {
                assert_eq!(val, 0x0012_0012);
                found_fill = true;
            } else if pid == 0x033F {
                assert_eq!(val, 0x0001_0001);
                found_bg_flag = true;
            }
        }
        assert!(found_fill && found_bg_flag);
    }

    #[test]
    fn oversize_slide_count_fails_closed() {
        let payload = LegacyPptPayload {
            title: "overflow".to_string(),
            slides: (0..MAX_DRAWING_ID)
                .map(|_| LegacyPptSlide {
                    title: String::new(),
                    bullets: Vec::new(),
                    notes: String::new(),
                    theme: String::new(),
                    transition: String::new(),
                })
                .collect(),
        };
        let err = build_ppt_streams(&payload).unwrap_err();
        assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
    }
}
