//! Unified ECMA-376 Part 1 `§20.5` SpreadsheetDrawing (`xl/drawings/drawing*.xml`,
//! `xl/media/*`) reader and writer unifying worksheet charts and floating images under a single
//! `<drawing>` part (`PD-256`).

use std::collections::{HashMap, HashSet};

use crate::rich_image::{RichImage, MAX_ALT_TEXT_BYTES, MAX_IMAGE_BYTES};
use crate::sheet_styling::sheet_anchor_edit::AnchorEdit;
use crate::sheet_styling::sheet_chart::{
    ChartAnchor, SheetChart, DEFAULT_CHART_HEIGHT_PX, DEFAULT_CHART_WIDTH_PX, EMU_PER_PX,
    MAX_CHARTS_PER_SHEET, MAX_WORKBOOK_CHARTS,
};
use crate::sheet_styling::sheet_media_notes::{
    sync_image_grid_from_px, sync_image_px_from_grid, SheetFloatingImage,
    MAX_SHEET_IMAGES_PER_SHEET, MAX_SHEET_IMAGE_DIM_PX, MAX_SHEET_IMAGE_NAME_BYTES,
    MAX_WORKBOOK_SHEET_IMAGES, MAX_WORKBOOK_SHEET_IMAGE_BYTES,
};
use crate::sheet_styling::sheet_object_arrange::{
    SheetObjectArrange, SheetObjectTransform, MAX_OBJECT_ARRANGE_ENTRIES, MAX_OBJECT_ID_BYTES,
};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::sheet_styling::sheet_shapes::{
    RawShapeState, SheetFloatingShape, MAX_SHEET_SHAPES_PER_SHEET, MAX_WORKBOOK_SHAPES,
};

#[path = "xlsx_drawings/group.rs"]
mod group;
#[path = "xlsx_drawings/writer.rs"]
mod writer;
use crate::sheet_styling::xlsx_charts::{local_name, parse_chart_xml, CHART_REL_TYPE};
use crate::sheet_styling::xlsx_parts::resolve_zip_target;
use crate::xml_stream::{unescape_cow, XmlEvent, XmlReader};
use crate::{EasyOfficeError, OoxmlCodec};
use group::{parse_grp_sp_children, record_group_membership};
pub(crate) use writer::DrawingWriter;
use writer::{emit_picture_el, write_two_cell_bounds};

const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DRAWING_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing";
const IMAGE_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const DRAWING_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";

const MAX_DRAWING_XML_EVENTS: usize = 65_536;
const MAX_DRAWING_ANCHORS: usize = 512;

#[derive(Default)]
pub(crate) struct DrawingReadBudget {
    pub(crate) charts: usize,
    pub(crate) images: usize,
    pub(crate) image_bytes: usize,
    pub(crate) shapes: usize,
}

fn rels_for_part_types(
    entries: &HashMap<&str, &[u8]>,
    part_path: &str,
) -> Result<HashMap<String, (String, String)>, EasyOfficeError> {
    let (dir, file) = part_path.rsplit_once('/').unwrap_or(("", part_path));
    let rels_path = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    let mut out = HashMap::new();
    let Some(xml) = entries
        .get(rels_path.as_str())
        .and_then(|d| std::str::from_utf8(d).ok())
    else {
        return Ok(out);
    };
    let mut reader = XmlReader::with_budget(xml, MAX_DRAWING_XML_EVENTS);
    while let Some(ev) = reader.next_event()? {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        if local_name(name) != "Relationship" {
            continue;
        }
        let (mut rel_type, mut id, mut target, mut external) = (None, None, None, false);
        for (k, v) in attrs.iter_raw() {
            match k {
                "Type" => rel_type = Some(unescape_cow(v)),
                "Id" => id = Some(unescape_cow(v)),
                "Target" => target = Some(unescape_cow(v)),
                "TargetMode" => external = v.eq_ignore_ascii_case("External"),
                _ => {}
            }
        }
        if !external {
            if let (Some(ty), Some(id), Some(target)) = (rel_type, id, target) {
                out.insert(id.into_owned(), (ty.into_owned(), target.into_owned()));
            }
        }
    }
    Ok(out)
}

fn classify_sheet_data_tag_prefix(before: &str) -> Option<bool> {
    let bytes = before.as_bytes();
    let mut i = bytes.len();
    if i > 0 && bytes[i - 1] == b':' {
        i -= 1;
        let prefix_end = i;
        while i > 0
            && (bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'_' | b'-' | b'.'))
        {
            i -= 1;
        }
        if i == prefix_end {
            return None;
        }
    }
    if i >= 2 && bytes[i - 2] == b'<' && bytes[i - 1] == b'/' {
        Some(true)
    } else if i >= 1 && bytes[i - 1] == b'<' {
        Some(false)
    } else {
        None
    }
}

/// Returns the worksheet XML slice immediately following `</[prefix:]sheetData>` or
/// `<[prefix:]sheetData .../>` so post-data elements (`<drawing>`, `<picture>`) can be scanned
/// without burning `MAX_DRAWING_XML_EVENTS` on large `<sheetData>` bodies.
fn sheet_post_data_tail(sheet_xml: &str) -> &str {
    for (idx, _) in sheet_xml.rmatch_indices("sheetData") {
        let Some(is_closing) = classify_sheet_data_tag_prefix(&sheet_xml[..idx]) else {
            continue;
        };
        let after = &sheet_xml[idx + "sheetData".len()..];
        let Some(first) = after.as_bytes().first().copied() else {
            continue;
        };
        if !(first == b'>' || first == b'/' || first.is_ascii_whitespace()) {
            continue;
        }
        let Some(gt) = after.find('>') else {
            continue;
        };
        let inside = &after[..gt];
        if inside.contains('<') {
            continue;
        }
        let matched = if is_closing {
            inside.bytes().all(|b| b.is_ascii_whitespace())
        } else {
            inside.as_bytes().last() == Some(&b'/')
        };
        if matched {
            return &after[gt + 1..];
        }
    }
    sheet_xml
}

fn sheet_drawing_rids(sheet_xml: &str) -> Result<Vec<String>, EasyOfficeError> {
    let tail = sheet_post_data_tail(sheet_xml);
    if !tail.contains("drawing") {
        return Ok(Vec::new());
    }
    let mut reader = XmlReader::with_budget(tail, MAX_DRAWING_XML_EVENTS);
    let mut ids = Vec::new();
    while let Some(ev) = reader.next_event()? {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        if local_name(name) != "drawing" {
            continue;
        }
        ids.push(
            attrs
                .get("r:id")
                .or_else(|| attrs.get("id"))
                .map_or_else(String::new, |v| v.into_owned()),
        );
        if ids.len() > MAX_CHARTS_PER_SHEET + MAX_SHEET_IMAGES_PER_SHEET {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "시트 드로잉 관계 수가 허용 상한을 초과했습니다.".to_string(),
            ));
        }
    }
    Ok(ids)
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AnchorKind {
    #[default]
    TwoCell,
    OneCell,
    Absolute,
}

#[derive(Default)]
struct AnchorPoint {
    col: Option<u32>,
    row: Option<u32>,
    col_off: u32,
    row_off: u32,
}

#[derive(Default)]
pub(super) struct DrawingAnchorRaw {
    pub(super) kind: AnchorKind,
    pub(super) edit_as: AnchorEdit,
    from: AnchorPoint,
    to: AnchorPoint,
    pub(super) pos_x: Option<u64>,
    pub(super) pos_y: Option<u64>,
    pub(super) ext_cx: Option<u64>,
    pub(super) ext_cy: Option<u64>,
    pub(super) name: Option<String>,
    pub(super) descr: Option<String>,
    pub(super) hidden: bool,
    pub(super) transform: SheetObjectTransform,
    pub(super) group_chain: Vec<String>,
    chart_rid: Option<String>,
    pub(super) has_pic: bool,
    pub(super) pic_rid: Option<String>,
    pub(super) shape: RawShapeState,
}

fn parse_drawing_anchors(
    xml: &str,
    group_counter: &mut usize,
    used_group_ids: &mut HashSet<String>,
) -> Result<Vec<DrawingAnchorRaw>, EasyOfficeError> {
    let mut reader = XmlReader::with_budget(xml, MAX_DRAWING_XML_EVENTS);
    let mut out = Vec::new();
    let mut cur: Option<DrawingAnchorRaw> = None;
    let mut loc_to: Option<bool> = None;
    let mut capture = false;
    let mut text = String::new();

    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start { name, attrs } => match local_name(name) {
                tag @ ("twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor") => {
                    let kind = match tag {
                        "twoCellAnchor" => AnchorKind::TwoCell,
                        "oneCellAnchor" => AnchorKind::OneCell,
                        _ => AnchorKind::Absolute,
                    };
                    let edit_as = match kind {
                        AnchorKind::TwoCell => attrs
                            .get("editAs")
                            .map_or(AnchorEdit::TwoCell, |v| AnchorEdit::parse(&v)),
                        AnchorKind::OneCell => AnchorEdit::OneCell,
                        AnchorKind::Absolute => AnchorEdit::Absolute,
                    };
                    cur = Some(DrawingAnchorRaw {
                        kind,
                        edit_as,
                        ..Default::default()
                    });
                    loc_to = None;
                    capture = false;
                }
                "grpSp" if cur.is_some() => {
                    parse_grp_sp_children(&mut reader, &mut out, group_counter, used_group_ids)?;
                }
                "from" if cur.is_some() => loc_to = Some(false),
                "to" if cur.is_some() => loc_to = Some(true),
                "col" | "colOff" | "row" | "rowOff" if loc_to.is_some() => {
                    capture = true;
                    text.clear();
                }
                "pos" if cur.as_ref().is_some_and(|a| a.kind == AnchorKind::Absolute) => {
                    if let Some(a) = cur.as_mut() {
                        a.pos_x = attrs.get("x").and_then(|s| s.trim().parse().ok());
                        a.pos_y = attrs.get("y").and_then(|s| s.trim().parse().ok());
                    }
                }
                "ext"
                    if cur.as_ref().is_some_and(|a| {
                        (a.kind != AnchorKind::TwoCell || a.edit_as != AnchorEdit::TwoCell)
                            && loc_to.is_none()
                    }) =>
                {
                    if let Some(a) = cur.as_mut().filter(|a| a.ext_cx.is_none()) {
                        let size = |key: &str| {
                            attrs
                                .get(key)
                                .and_then(|s| s.trim().parse::<u64>().ok())
                                .filter(|v| *v > 0)
                        };
                        (a.ext_cx, a.ext_cy) = (size("cx"), size("cy"));
                    }
                }
                "pic" if cur.is_some() => {
                    if let Some(a) = cur.as_mut() {
                        a.has_pic = true;
                    }
                }
                "xfrm" if cur.as_ref().is_some_and(|a| a.has_pic) => {
                    if let Some(a) = cur.as_mut() {
                        let rot = attrs
                            .get("rot")
                            .and_then(|v| v.trim().parse::<i64>().ok())
                            .unwrap_or(0);
                        let fh = attrs
                            .get("flipH")
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                        let fv = attrs
                            .get("flipV")
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                        a.transform = SheetObjectTransform::from_ooxml_rot(rot, fh, fv);
                    }
                }
                "blip" if cur.is_some() => {
                    if let Some(a) = cur.as_mut().filter(|a| a.pic_rid.is_none()) {
                        a.pic_rid = attrs
                            .get("r:embed")
                            .or_else(|| attrs.get("embed"))
                            .map(|s| s.into_owned())
                            .filter(|s| !s.is_empty());
                    }
                }
                "cNvPr" if cur.is_some() => {
                    if let Some(a) = cur.as_mut() {
                        if a.name.is_none() {
                            a.name = attrs
                                .get("name")
                                .map(|s| s.into_owned())
                                .filter(|s| !s.is_empty());
                        }
                        if a.descr.is_none() {
                            a.descr = attrs
                                .get("descr")
                                .map(|s| s.into_owned())
                                .filter(|s| !s.is_empty());
                        }
                        if attrs
                            .get("hidden")
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                        {
                            a.hidden = true;
                        }
                        a.shape.on_start("cNvPr", &attrs);
                    }
                }
                "chart" if cur.is_some() => {
                    if let Some(a) = cur.as_mut() {
                        a.chart_rid = Some(
                            attrs
                                .get("r:id")
                                .or_else(|| attrs.get("id"))
                                .map_or_else(String::new, |s| s.into_owned()),
                        );
                    }
                }
                _ if cur.is_some() => {
                    if let Some(a) = cur.as_mut() {
                        a.shape.on_start_full(name, &attrs);
                    }
                }
                _ => {}
            },
            XmlEvent::Text(t) => {
                if capture && text.len() + t.len() <= 64 {
                    text.push_str(&t);
                } else if let Some(a) = cur.as_mut() {
                    a.shape.on_text(&t);
                }
            }
            XmlEvent::End(name) => match local_name(name) {
                "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor" => {
                    if let Some(anchor) = cur
                        .take()
                        .filter(|a| a.chart_rid.is_some() || a.has_pic || a.shape.has_sp)
                    {
                        out.push(anchor);
                        if out.len() > MAX_DRAWING_ANCHORS {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "시트 드로잉 요소 수가 허용 상한({MAX_DRAWING_ANCHORS})을 초과했습니다."
                            )));
                        }
                    }
                    loc_to = None;
                    capture = false;
                }
                "from" | "to" => {
                    loc_to = None;
                    capture = false;
                }
                tag @ ("col" | "colOff" | "row" | "rowOff") => {
                    capture = false;
                    if let (Some(a), Some(is_to), Ok(v)) =
                        (cur.as_mut(), loc_to, text.trim().parse::<u64>())
                    {
                        let pt = if is_to { &mut a.to } else { &mut a.from };
                        match tag {
                            "col" => pt.col = u32::try_from(v).ok(),
                            "row" => pt.row = u32::try_from(v).ok(),
                            "colOff" => pt.col_off = v.min(u64::from(u32::MAX)) as u32,
                            _ => pt.row_off = v.min(u64::from(u32::MAX)) as u32,
                        }
                    }
                    text.clear();
                }
                _ => {
                    if let Some(a) = cur.as_mut() {
                        a.shape.on_end_full(name);
                    }
                }
            },
        }
    }
    Ok(out)
}

#[inline]
fn emu_u64_to_px(emu: u64) -> u32 {
    u32::try_from(emu.saturating_add(EMU_PER_PX / 2) / EMU_PER_PX).unwrap_or(u32::MAX)
}

fn build_anchor_from_raw(
    raw: &DrawingAnchorRaw,
    grid: &SheetGrid<'_>,
    is_image: bool,
) -> Option<ChartAnchor> {
    let (def_w, def_h) = if is_image {
        (240, 180)
    } else {
        (DEFAULT_CHART_WIDTH_PX, DEFAULT_CHART_HEIGHT_PX)
    };
    let mut anchor = ChartAnchor {
        edit_as: raw.edit_as,
        ..ChartAnchor::default()
    };
    match raw.kind {
        AnchorKind::TwoCell => {
            let (fc, fr) = (raw.from.col?, raw.from.row?);
            let (tc, tr) = (raw.to.col?, raw.to.row?);
            if fc >= OoxmlCodec::MAX_XLSX_COLS
                || fr >= OoxmlCodec::MAX_XLSX_ROWS
                || tc >= OoxmlCodec::MAX_XLSX_COLS
                || tr >= OoxmlCodec::MAX_XLSX_ROWS
            {
                return None;
            }
            anchor.from_col = fc;
            anchor.from_row = fr;
            anchor.col_off_emu = raw.from.col_off;
            anchor.row_off_emu = raw.from.row_off;
            anchor.to_col = tc;
            anchor.to_row = tr;
            anchor.to_col_off_emu = raw.to.col_off;
            anchor.to_row_off_emu = raw.to.row_off;
            if is_image {
                sync_image_px_from_grid(&mut anchor, grid);
            } else {
                anchor.sync_px_from_grid(grid);
            }
            if raw.edit_as != AnchorEdit::TwoCell {
                if let Some(cx) = raw.ext_cx {
                    anchor.width_px = emu_u64_to_px(cx).clamp(1, MAX_SHEET_IMAGE_DIM_PX);
                }
                if let Some(cy) = raw.ext_cy {
                    anchor.height_px = emu_u64_to_px(cy).clamp(1, MAX_SHEET_IMAGE_DIM_PX);
                }
            }
        }
        AnchorKind::OneCell => {
            let (fc, fr) = (raw.from.col?, raw.from.row?);
            if fc >= OoxmlCodec::MAX_XLSX_COLS || fr >= OoxmlCodec::MAX_XLSX_ROWS {
                return None;
            }
            let w = raw
                .ext_cx
                .map_or(def_w, emu_u64_to_px)
                .clamp(1, MAX_SHEET_IMAGE_DIM_PX);
            let h = raw
                .ext_cy
                .map_or(def_h, emu_u64_to_px)
                .clamp(1, MAX_SHEET_IMAGE_DIM_PX);
            anchor.left_px = grid
                .col_left(fc)
                .saturating_add(u64::from(emu_u64_to_px(u64::from(raw.from.col_off))))
                .min(u64::from(u32::MAX)) as u32;
            anchor.top_px = grid
                .rows()
                .top(fr)
                .saturating_add(u64::from(emu_u64_to_px(u64::from(raw.from.row_off))))
                .min(u64::from(u32::MAX)) as u32;
            anchor.width_px = w;
            anchor.height_px = h;
            if is_image {
                sync_image_grid_from_px(&mut anchor, grid);
            } else {
                anchor.sync_grid_from_px(grid);
            }
            anchor.from_col = fc;
            anchor.from_row = fr;
            anchor.col_off_emu = raw.from.col_off;
            anchor.row_off_emu = raw.from.row_off;
        }
        AnchorKind::Absolute => {
            anchor.left_px = raw.pos_x.map_or(0, emu_u64_to_px);
            anchor.top_px = raw.pos_y.map_or(0, emu_u64_to_px);
            anchor.width_px = raw
                .ext_cx
                .map_or(def_w, emu_u64_to_px)
                .clamp(1, MAX_SHEET_IMAGE_DIM_PX);
            anchor.height_px = raw
                .ext_cy
                .map_or(def_h, emu_u64_to_px)
                .clamp(1, MAX_SHEET_IMAGE_DIM_PX);
            if is_image {
                sync_image_grid_from_px(&mut anchor, grid);
            } else {
                anchor.sync_grid_from_px(grid);
            }
        }
    }
    Some(anchor)
}

fn resolve_rel_bytes<'a>(
    rels: &HashMap<String, (String, String)>,
    wanted_type: &str,
    dir: &str,
    rid: &str,
    entries: &HashMap<&str, &'a [u8]>,
) -> Option<(String, &'a [u8])> {
    let (ty, target) = rels.get(rid)?;
    if ty != wanted_type {
        return None;
    }
    let path = resolve_zip_target(dir, target).filter(|p| p.starts_with("xl/"))?;
    let bytes = entries.get(path.as_str()).copied()?;
    Some((path, bytes))
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut cut = max_bytes;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}

fn alloc_unique_chart_id(
    raw_name: Option<&str>,
    seq: &mut usize,
    used: &HashSet<String>,
) -> String {
    let collides_other = |s: &str| {
        s.starts_with("shape-")
            || s.starts_with("pic-")
            || s.starts_with("grp-")
            || s == "__proto__"
    };
    *seq = seq.saturating_add(1);
    if let Some(trimmed) = raw_name
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_OBJECT_ID_BYTES && !collides_other(s))
    {
        if !used.contains(trimmed) {
            return trimmed.to_string();
        }
    }
    let mut cand_seq = *seq;
    loop {
        let cand = format!("chart-{cand_seq}");
        if !used.contains(&cand) {
            *seq = cand_seq;
            return cand;
        }
        cand_seq = cand_seq.saturating_add(1);
    }
}

/// Parses charts, floating images, and floating shapes attached to worksheet `part_path`.
#[expect(
    clippy::too_many_arguments,
    reason = "drawing XML parser takes anchor geometry and decode budget explicitly"
)]
pub(crate) fn read_sheet_drawings(
    sheet_name: &str,
    sheet_xml: &str,
    part_path: &str,
    entries: &HashMap<&str, &[u8]>,
    grid: &SheetGrid<'_>,
    budget: &mut DrawingReadBudget,
    charts_out: &mut Vec<SheetChart>,
    images_out: &mut Vec<SheetFloatingImage>,
    shapes_out: &mut Vec<SheetFloatingShape>,
    arrange_out: &mut SheetObjectArrange,
) -> Result<(u32, u32, u32), EasyOfficeError> {
    let rids = sheet_drawing_rids(sheet_xml)?;
    if rids.is_empty() {
        return Ok((0, 0, 0));
    }
    let sheet_rels = rels_for_part_types(entries, part_path)?;
    let sheet_dir = part_path.rsplit_once('/').map_or("", |(d, _)| d);
    let (mut charts_rejected, mut images_rejected, mut shapes_rejected) = (0u32, 0u32, 0u32);
    let mut seen_drawings = HashSet::new();
    let (mut charts_in_sheet, mut images_in_sheet, mut shapes_in_sheet) = (0usize, 0usize, 0usize);
    let mut used_ids: HashSet<String> = charts_out
        .iter()
        .map(|c| c.id.clone())
        .chain(arrange_out.groups.iter().map(|g| g.id.clone()))
        .collect();
    let mut group_counter = arrange_out.groups.len();
    let mut chart_id_seq = charts_out.len();

    for rid in rids {
        let Some((drawing_path, drawing_bytes)) =
            resolve_rel_bytes(&sheet_rels, DRAWING_REL_TYPE, sheet_dir, &rid, entries)
        else {
            charts_rejected = charts_rejected.saturating_add(1);
            continue;
        };
        let Ok(drawing_xml) = std::str::from_utf8(drawing_bytes) else {
            charts_rejected = charts_rejected.saturating_add(1);
            continue;
        };
        if !seen_drawings.insert(drawing_path.clone()) {
            continue;
        }
        let anchors = parse_drawing_anchors(drawing_xml, &mut group_counter, &mut used_ids)?;
        let drawing_rels = rels_for_part_types(entries, &drawing_path)?;
        let drawing_dir = drawing_path.rsplit_once('/').map_or("", |(d, _)| d);

        for raw_anchor in anchors {
            if let Some(cid) = raw_anchor.chart_rid.as_deref() {
                charts_in_sheet += 1;
                if charts_in_sheet > MAX_CHARTS_PER_SHEET {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "시트 차트 수가 허용 상한({MAX_CHARTS_PER_SHEET})을 초과했습니다."
                    )));
                }
                if budget.charts >= MAX_WORKBOOK_CHARTS {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "통합 문서 전체 차트 수가 허용 상한({MAX_WORKBOOK_CHARTS})을 초과했습니다."
                    )));
                }
                budget.charts += 1;

                let parsed_anchor = build_anchor_from_raw(&raw_anchor, grid, false);
                let chart_xml =
                    resolve_rel_bytes(&drawing_rels, CHART_REL_TYPE, drawing_dir, cid, entries)
                        .and_then(|(_, data)| std::str::from_utf8(data).ok());
                let parsed_chart = match (parsed_anchor, chart_xml) {
                    (Some(a), Some(xml)) => {
                        let chart_id = alloc_unique_chart_id(
                            raw_anchor.name.as_deref(),
                            &mut chart_id_seq,
                            &used_ids,
                        );
                        parse_chart_xml(xml, sheet_name, chart_id, a)?
                    }
                    _ => None,
                };
                if let Some(chart) = parsed_chart {
                    let cid_str = chart.id.clone();
                    used_ids.insert(cid_str.clone());
                    charts_out.push(chart);
                    if arrange_out.order.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                        arrange_out.order.push(cid_str.clone());
                    }
                    if raw_anchor.hidden
                        && arrange_out.hidden_ids.len() < MAX_OBJECT_ARRANGE_ENTRIES
                    {
                        arrange_out.hidden_ids.push(cid_str);
                    }
                } else {
                    charts_rejected = charts_rejected.saturating_add(1);
                }
            } else if raw_anchor.has_pic {
                images_in_sheet += 1;
                if images_in_sheet > MAX_SHEET_IMAGES_PER_SHEET {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "시트 그림 수가 허용 상한({MAX_SHEET_IMAGES_PER_SHEET})을 초과했습니다."
                    )));
                }
                if budget.images >= MAX_WORKBOOK_SHEET_IMAGES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "통합 문서 전체 그림 수가 허용 상한({MAX_WORKBOOK_SHEET_IMAGES})을 초과했습니다."
                    )));
                }
                budget.images += 1;

                let Some(media_bytes) = raw_anchor
                    .pic_rid
                    .as_deref()
                    .and_then(|pid| {
                        resolve_rel_bytes(&drawing_rels, IMAGE_REL_TYPE, drawing_dir, pid, entries)
                    })
                    .map(|(_, data)| data)
                else {
                    images_rejected = images_rejected.saturating_add(1);
                    continue;
                };
                if media_bytes.len() > MAX_IMAGE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "그림 크기({}바이트)가 한도({MAX_IMAGE_BYTES}바이트)를 넘었습니다.",
                        media_bytes.len()
                    )));
                }
                let next_bytes = budget.image_bytes.saturating_add(media_bytes.len());
                if next_bytes > MAX_WORKBOOK_SHEET_IMAGE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "통합 문서 그림 총 크기({next_bytes}바이트)가 허용 상한({MAX_WORKBOOK_SHEET_IMAGE_BYTES}바이트)을 초과했습니다."
                    )));
                }
                let alt_raw = raw_anchor.descr.as_deref().unwrap_or("");
                let rich_img = match RichImage::new(
                    media_bytes.to_vec(),
                    truncate_utf8(alt_raw, MAX_ALT_TEXT_BYTES),
                ) {
                    Ok(img) => img,
                    Err(EasyOfficeError::ResourceBudgetExceeded(msg)) => {
                        return Err(EasyOfficeError::ResourceBudgetExceeded(msg));
                    }
                    Err(_) => {
                        images_rejected = images_rejected.saturating_add(1);
                        continue;
                    }
                };
                budget.image_bytes = next_bytes;
                let Some(mut anchor) = build_anchor_from_raw(&raw_anchor, grid, true) else {
                    images_rejected = images_rejected.saturating_add(1);
                    continue;
                };
                if !anchor.has_explicit_grid() && raw_anchor.ext_cx.is_none() {
                    anchor.width_px = rich_img.width_px().clamp(1, MAX_SHEET_IMAGE_DIM_PX);
                    anchor.height_px = rich_img.height_px().clamp(1, MAX_SHEET_IMAGE_DIM_PX);
                    sync_image_grid_from_px(&mut anchor, grid);
                }
                let name = raw_anchor
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| truncate_utf8(s, MAX_SHEET_IMAGE_NAME_BYTES))
                    .unwrap_or_else(|| format!("그림 {}", images_out.len() + 1));
                let alt = rich_img.alt().to_string();
                let img_id = format!("pic-{}", images_out.len() + 1);
                images_out.push(SheetFloatingImage {
                    id: img_id.clone(),
                    name,
                    alt,
                    image: rich_img,
                    anchor,
                });
                if arrange_out.order.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                    arrange_out.order.push(img_id.clone());
                }
                if raw_anchor.hidden && arrange_out.hidden_ids.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                    arrange_out.hidden_ids.push(img_id.clone());
                }
                if !raw_anchor.transform.is_identity()
                    && arrange_out.transforms.len() < MAX_OBJECT_ARRANGE_ENTRIES
                {
                    arrange_out
                        .transforms
                        .insert(img_id.clone(), raw_anchor.transform);
                }
                record_group_membership(arrange_out, &img_id, &raw_anchor.group_chain)?;
            } else if raw_anchor.shape.has_sp {
                shapes_in_sheet += 1;
                if shapes_in_sheet > MAX_SHEET_SHAPES_PER_SHEET {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "시트 도형 수가 허용 상한({MAX_SHEET_SHAPES_PER_SHEET})을 초과했습니다."
                    )));
                }
                if budget.shapes >= MAX_WORKBOOK_SHAPES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "통합 문서 전체 도형 수가 허용 상한({MAX_WORKBOOK_SHAPES})을 초과했습니다."
                    )));
                }
                budget.shapes += 1;
                let Some(anchor) = build_anchor_from_raw(&raw_anchor, grid, true) else {
                    shapes_rejected = shapes_rejected.saturating_add(1);
                    continue;
                };
                let group_id = raw_anchor.group_chain.last().cloned();
                let shape_hidden = raw_anchor.hidden || raw_anchor.shape.hidden;
                let mut shape = raw_anchor.shape.into_shape(
                    shapes_out.len(),
                    raw_anchor.name.as_deref(),
                    anchor,
                    group_id,
                )?;
                if shape_hidden {
                    shape.hidden = true;
                }
                let sh_id = shape.id.clone();
                let sh_tf = SheetObjectTransform {
                    rot_deg: shape.rot_deg,
                    flip_h: shape.flip_h,
                    flip_v: shape.flip_v,
                };
                shapes_out.push(shape);
                if arrange_out.order.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                    arrange_out.order.push(sh_id.clone());
                }
                if shape_hidden && arrange_out.hidden_ids.len() < MAX_OBJECT_ARRANGE_ENTRIES {
                    arrange_out.hidden_ids.push(sh_id.clone());
                }
                if !sh_tf.is_identity() && arrange_out.transforms.len() < MAX_OBJECT_ARRANGE_ENTRIES
                {
                    arrange_out.transforms.insert(sh_id.clone(), sh_tf);
                }
                record_group_membership(arrange_out, &sh_id, &raw_anchor.group_chain)?;
            }
        }
    }
    if !arrange_out.is_empty() {
        arrange_out.validate()?;
    }
    Ok((charts_rejected, images_rejected, shapes_rejected))
}

/// Reads worksheet tiled background picture (`ECMA-376 §18.3.1.67 <picture r:id="..."/>`),
/// returning `(Some(image), 0)` when valid or `(None, rejected)` on invalid/oversized payloads.
pub(crate) fn read_sheet_background(
    sheet_xml: &str,
    sheet_part: &str,
    entries: &HashMap<&str, &[u8]>,
    budget: &mut DrawingReadBudget,
) -> Result<(Option<RichImage>, u32), EasyOfficeError> {
    let tail = sheet_post_data_tail(sheet_xml);
    if !tail.contains("picture") {
        return Ok((None, 0));
    }
    let mut reader = XmlReader::with_budget(tail, MAX_DRAWING_XML_EVENTS);
    let mut rid: Option<String> = None;
    while let Some(ev) = reader.next_event()? {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        if local_name(name) == "picture" {
            rid = attrs
                .get("r:id")
                .or_else(|| attrs.get("id"))
                .or_else(|| {
                    attrs
                        .iter_raw()
                        .find(|(k, _)| local_name(k) == "id")
                        .map(|(_, v)| unescape_cow(v))
                })
                .map(|s| s.into_owned())
                .filter(|s| !s.trim().is_empty());
            break;
        }
    }
    let Some(rid) = rid else {
        return Ok((None, 0));
    };
    let rels = rels_for_part_types(entries, sheet_part)?;
    let sheet_dir = sheet_part.rsplit_once('/').map_or("", |(d, _)| d);
    let Some((_, raw_bytes)) = resolve_rel_bytes(&rels, IMAGE_REL_TYPE, sheet_dir, &rid, entries)
    else {
        return Ok((None, 1));
    };
    if raw_bytes.is_empty()
        || raw_bytes.len() > MAX_IMAGE_BYTES
        || budget.image_bytes.saturating_add(raw_bytes.len()) > MAX_WORKBOOK_SHEET_IMAGE_BYTES
    {
        return Ok((None, 1));
    }
    let Ok(img) = RichImage::new(raw_bytes.to_vec(), "") else {
        return Ok((None, 1));
    };
    budget.image_bytes = budget.image_bytes.saturating_add(img.bytes().len());
    Ok((Some(img), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_rels_are_ignored_and_excess_anchors_fail_closed() {
        let mut anchor_xml = String::from("<xdr:wsDr>");
        for _ in 0..=MAX_DRAWING_ANCHORS {
            anchor_xml.push_str("<xdr:twoCellAnchor><xdr:pic/></xdr:twoCellAnchor>");
        }
        anchor_xml.push_str("</xdr:wsDr>");
        let mut group_counter = 0usize;
        let mut used_ids = HashSet::new();
        assert!(matches!(
            parse_drawing_anchors(&anchor_xml, &mut group_counter, &mut used_ids),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
    }

    #[test]
    fn sheet_post_data_tail_skips_prefixed_and_spaced_sheet_data_tags() {
        assert_eq!(
            sheet_post_data_tail(
                "<worksheet><sheetData><row/></sheetData><picture r:id=\"rId1\"/></worksheet>"
            ),
            "<picture r:id=\"rId1\"/></worksheet>"
        );
        assert_eq!(
            sheet_post_data_tail("<x:worksheet><x:sheetData><x:row/></x:sheetData ><x:picture r:id=\"rId1\"/></x:worksheet>"),
            "<x:picture r:id=\"rId1\"/></x:worksheet>"
        );
        assert_eq!(
            sheet_post_data_tail("<worksheet><sheetData /><picture r:id=\"rId1\"/></worksheet>"),
            "<picture r:id=\"rId1\"/></worksheet>"
        );
        assert_eq!(
            sheet_post_data_tail(
                "<x:worksheet><x:sheetData  /><x:picture r:id=\"rId1\"/></x:worksheet>"
            ),
            "<x:picture r:id=\"rId1\"/></x:worksheet>"
        );
    }
}
