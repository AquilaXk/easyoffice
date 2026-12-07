//! OOXML SpreadsheetDrawing `<xdr:grpSp>` group emission, ordered anchor planning,
//! and bounded recursive group parsing (`ECMA-376 §20.5.2.17`, `PD-468`).

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::{
    emit_picture_el, write_two_cell_bounds, AnchorKind, DrawingAnchorRaw, MAX_DRAWING_ANCHORS,
};
use crate::sheet_styling::sheet_anchor_edit::AnchorEdit;
use crate::sheet_styling::sheet_chart::EMU_PER_PX;
use crate::sheet_styling::sheet_media_notes::SheetFloatingImage;
use crate::sheet_styling::sheet_object_arrange::{
    SheetObjectArrange, SheetObjectGroup, SheetObjectTransform, MAX_OBJECT_GROUPS_PER_SHEET,
    MAX_OBJECT_GROUP_DEPTH, MAX_OBJECT_GROUP_MEMBERS,
};
use crate::sheet_styling::sheet_row_offsets::SheetGrid;
use crate::sheet_styling::sheet_shapes::{
    emit_shape_sp, shape_emu_box, RawShapeState, SheetFloatingShape, MAX_SHAPE_NAME_BYTES,
};
use crate::sheet_styling::xlsx_charts::local_name;
use crate::xml_stream::{XmlEvent, XmlReader};
use crate::{EasyOfficeError, SheetChart, XmlSanitizer};

pub(super) enum EmitUnit {
    Chart(usize),
    Image(usize),
    Shape(usize),
    Group(String),
}

/// Computes the back-to-front top-level emission sequence across charts, pictures, shapes, and groups.
pub(super) fn plan_emit_units(
    charts: &[SheetChart],
    images: &[SheetFloatingImage],
    shapes: &[SheetFloatingShape],
    arrange: &SheetObjectArrange,
) -> Vec<EmitUnit> {
    let mut chart_idx: HashMap<&str, Vec<usize>> = HashMap::with_capacity(charts.len());
    for (i, c) in charts.iter().enumerate() {
        chart_idx.entry(c.id.as_str()).or_default().push(i);
    }
    let mut img_idx: HashMap<&str, usize> = HashMap::with_capacity(images.len());
    for (i, im) in images.iter().enumerate() {
        img_idx.insert(im.id.as_str(), i);
    }
    let mut shape_idx: HashMap<&str, usize> = HashMap::with_capacity(shapes.len());
    for (i, sh) in shapes.iter().enumerate() {
        shape_idx.insert(sh.id.as_str(), i);
    }
    let group_map: HashMap<&str, &SheetObjectGroup> =
        arrange.groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let mut parent_of: HashMap<&str, &str> = HashMap::new();
    for g in &arrange.groups {
        for m in &g.members {
            parent_of.insert(m.as_str(), g.id.as_str());
        }
    }
    let parent_map = parent_of;
    let top_of = |id: &str| -> String {
        let mut cur = id;
        for _ in 0..=MAX_OBJECT_GROUP_DEPTH {
            let Some(&p) = parent_map.get(cur) else {
                break;
            };
            cur = p;
        }
        cur.to_string()
    };

    // Only shapes/images can be embedded inside `<xdr:grpSp>`; charts remain standalone anchors.
    let mut units = Vec::new();
    let mut seen_charts: HashSet<usize> = HashSet::new();
    let mut seen_imgs: HashSet<usize> = HashSet::new();
    let mut seen_shapes: HashSet<usize> = HashSet::new();
    let mut seen_groups: HashSet<String> = HashSet::new();

    let mut push_id = |id: &str| {
        if let Some(list) = chart_idx.get(id) {
            if let Some(&ci) = list.iter().find(|&&ci| !seen_charts.contains(&ci)) {
                seen_charts.insert(ci);
                units.push(EmitUnit::Chart(ci));
                return;
            }
        }
        let top_owned = top_of(id);
        let top = top_owned.as_str();
        if group_map.contains_key(top) {
            if group_has_drawable_leaf(top, &group_map, &img_idx, &shape_idx, 1)
                && seen_groups.insert(top.to_string())
            {
                mark_group_leaves(
                    top,
                    &group_map,
                    &img_idx,
                    &shape_idx,
                    &mut seen_imgs,
                    &mut seen_shapes,
                    1,
                );
                units.push(EmitUnit::Group(top.to_string()));
            }
            return;
        }
        if let Some(&ii) = img_idx.get(id) {
            if seen_imgs.insert(ii) {
                units.push(EmitUnit::Image(ii));
            }
        } else if let Some(&si) = shape_idx.get(id) {
            if seen_shapes.insert(si) {
                units.push(EmitUnit::Shape(si));
            }
        }
    };

    for id in &arrange.order {
        push_id(id.as_str());
    }
    for g in &arrange.groups {
        push_id(g.id.as_str());
    }
    for ci in 0..charts.len() {
        if seen_charts.insert(ci) {
            units.push(EmitUnit::Chart(ci));
        }
    }
    for ii in 0..images.len() {
        if seen_imgs.insert(ii) {
            units.push(EmitUnit::Image(ii));
        }
    }
    for si in 0..shapes.len() {
        if seen_shapes.insert(si) {
            units.push(EmitUnit::Shape(si));
        }
    }
    units
}

fn group_has_drawable_leaf(
    gid: &str,
    groups: &HashMap<&str, &SheetObjectGroup>,
    imgs: &HashMap<&str, usize>,
    shapes: &HashMap<&str, usize>,
    depth: usize,
) -> bool {
    if depth > MAX_OBJECT_GROUP_DEPTH {
        return false;
    }
    let Some(g) = groups.get(gid) else {
        return false;
    };
    g.members.iter().any(|m| {
        imgs.contains_key(m.as_str())
            || shapes.contains_key(m.as_str())
            || group_has_drawable_leaf(m.as_str(), groups, imgs, shapes, depth + 1)
    })
}

fn mark_group_leaves(
    gid: &str,
    groups: &HashMap<&str, &SheetObjectGroup>,
    imgs: &HashMap<&str, usize>,
    shapes: &HashMap<&str, usize>,
    seen_imgs: &mut HashSet<usize>,
    seen_shapes: &mut HashSet<usize>,
    depth: usize,
) {
    if depth > MAX_OBJECT_GROUP_DEPTH {
        return;
    }
    let Some(g) = groups.get(gid) else { return };
    for m in &g.members {
        if let Some(&ii) = imgs.get(m.as_str()) {
            seen_imgs.insert(ii);
        } else if let Some(&si) = shapes.get(m.as_str()) {
            seen_shapes.insert(si);
        } else {
            mark_group_leaves(
                m.as_str(),
                groups,
                imgs,
                shapes,
                seen_imgs,
                seen_shapes,
                depth + 1,
            );
        }
    }
}

/// Emits one `<xdr:twoCellAnchor><xdr:grpSp>...</xdr:grpSp><xdr:clientData/></xdr:twoCellAnchor>`.
#[expect(
    clippy::too_many_arguments,
    reason = "group anchor emitter threads drawing buffer, object slices, rid lookup, and grid explicitly"
)]
pub(super) fn emit_group_anchor(
    drawing_xml: &mut String,
    gid: &str,
    images: &[SheetFloatingImage],
    image_rids: &[usize],
    shapes: &[SheetFloatingShape],
    arrange: &SheetObjectArrange,
    grid: &SheetGrid<'_>,
    shape_id: &mut usize,
) {
    let group_map: HashMap<&str, &SheetObjectGroup> =
        arrange.groups.iter().map(|g| (g.id.as_str(), g)).collect();
    let img_idx: HashMap<&str, usize> = images
        .iter()
        .enumerate()
        .map(|(i, im)| (im.id.as_str(), i))
        .collect();
    let shape_idx: HashMap<&str, usize> = shapes
        .iter()
        .enumerate()
        .map(|(i, sh)| (sh.id.as_str(), i))
        .collect();
    let Some((min_x, min_y, max_x, max_y)) = group_emu_bounds(
        gid, &group_map, &img_idx, &shape_idx, images, shapes, grid, 1,
    ) else {
        return;
    };
    let (fc, fce) = grid.col_at(min_x / EMU_PER_PX);
    let (tc, tce) = grid.col_at(max_x / EMU_PER_PX);
    let (fr, fre) =
        crate::sheet_styling::sheet_chart::px_to_row_and_emu(min_y / EMU_PER_PX, grid.rows());
    let (tr, tre) =
        crate::sheet_styling::sheet_chart::px_to_row_and_emu(max_y / EMU_PER_PX, grid.rows());
    write_two_cell_bounds(
        drawing_xml,
        AnchorEdit::TwoCell,
        (fc, fr, fce, fre),
        (tc, tr, tce, tre),
    );
    emit_grp_sp(
        drawing_xml,
        gid,
        &group_map,
        &img_idx,
        &shape_idx,
        images,
        image_rids,
        shapes,
        arrange,
        grid,
        shape_id,
        1,
    );
    drawing_xml.push_str("<xdr:clientData/></xdr:twoCellAnchor>");
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive bounds helper takes object slices and grid explicitly"
)]
fn group_emu_bounds(
    gid: &str,
    groups: &HashMap<&str, &SheetObjectGroup>,
    img_idx: &HashMap<&str, usize>,
    shape_idx: &HashMap<&str, usize>,
    images: &[SheetFloatingImage],
    shapes: &[SheetFloatingShape],
    grid: &SheetGrid<'_>,
    depth: usize,
) -> Option<(u64, u64, u64, u64)> {
    if depth > MAX_OBJECT_GROUP_DEPTH {
        return None;
    }
    let g = groups.get(gid)?;
    let mut acc: Option<(u64, u64, u64, u64)> = None;
    let mut merge = |b: (u64, u64, u64, u64)| {
        acc = Some(match acc {
            None => b,
            Some((x0, y0, x1, y1)) => (x0.min(b.0), y0.min(b.1), x1.max(b.2), y1.max(b.3)),
        });
    };
    for m in &g.members {
        if let Some(&ii) = img_idx.get(m.as_str()) {
            let (_, (x, y, w, h)) = shape_emu_box(&images[ii].anchor, grid);
            merge((x, y, x.saturating_add(w), y.saturating_add(h)));
        } else if let Some(&si) = shape_idx.get(m.as_str()) {
            let (_, (x, y, w, h)) = shape_emu_box(&shapes[si].anchor, grid);
            merge((x, y, x.saturating_add(w), y.saturating_add(h)));
        } else if let Some(b) = group_emu_bounds(
            m.as_str(),
            groups,
            img_idx,
            shape_idx,
            images,
            shapes,
            grid,
            depth + 1,
        ) {
            merge(b);
        }
    }
    acc
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive <xdr:grpSp> emitter threads drawing XML, maps, slices, and counters"
)]
fn emit_grp_sp(
    drawing_xml: &mut String,
    gid: &str,
    groups: &HashMap<&str, &SheetObjectGroup>,
    img_idx: &HashMap<&str, usize>,
    shape_idx: &HashMap<&str, usize>,
    images: &[SheetFloatingImage],
    image_rids: &[usize],
    shapes: &[SheetFloatingShape],
    arrange: &SheetObjectArrange,
    grid: &SheetGrid<'_>,
    shape_id: &mut usize,
    depth: usize,
) {
    if depth > MAX_OBJECT_GROUP_DEPTH {
        return;
    }
    let Some(g) = groups.get(gid) else { return };
    let Some((min_x, min_y, max_x, max_y)) =
        group_emu_bounds(gid, groups, img_idx, shape_idx, images, shapes, grid, depth)
    else {
        return;
    };
    let w = max_x.saturating_sub(min_x).max(EMU_PER_PX);
    let h = max_y.saturating_sub(min_y).max(EMU_PER_PX);
    *shape_id += 1;
    let this_id = *shape_id;
    let _ = write!(
        drawing_xml,
        "<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{this_id}\" name=\"{}\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr>\
         <xdr:grpSpPr><a:xfrm><a:off x=\"{min_x}\" y=\"{min_y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/>\
         <a:chOff x=\"{min_x}\" y=\"{min_y}\"/><a:chExt cx=\"{w}\" cy=\"{h}\"/></a:xfrm></xdr:grpSpPr>",
        XmlSanitizer::escape(gid),
    );
    for m in &g.members {
        if let Some(&ii) = img_idx.get(m.as_str()) {
            *shape_id += 1;
            let (_, emu_box) = shape_emu_box(&images[ii].anchor, grid);
            emit_picture_el(
                drawing_xml,
                &images[ii],
                *shape_id,
                image_rids[ii],
                emu_box,
                arrange.is_hidden(&images[ii].id),
                arrange.transform_of(&images[ii].id),
            );
        } else if let Some(&si) = shape_idx.get(m.as_str()) {
            *shape_id += 1;
            let (_, emu_box) = shape_emu_box(&shapes[si].anchor, grid);
            emit_shape_sp(
                drawing_xml,
                &shapes[si],
                *shape_id,
                emu_box,
                arrange.is_hidden(&shapes[si].id),
                arrange.transforms.get(&shapes[si].id).copied(),
            );
        } else if groups.contains_key(m.as_str()) {
            emit_grp_sp(
                drawing_xml,
                m.as_str(),
                groups,
                img_idx,
                shape_idx,
                images,
                image_rids,
                shapes,
                arrange,
                grid,
                shape_id,
                depth + 1,
            );
        }
    }
    drawing_xml.push_str("</xdr:grpSp>");
}

#[derive(Clone, Copy)]
struct GroupFrame {
    off_x: i64,
    off_y: i64,
    ext_cx: i64,
    ext_cy: i64,
    ch_off_x: i64,
    ch_off_y: i64,
    ch_ext_cx: i64,
    ch_ext_cy: i64,
}

impl Default for GroupFrame {
    fn default() -> Self {
        Self {
            off_x: 0,
            off_y: 0,
            ext_cx: 1,
            ext_cy: 1,
            ch_off_x: 0,
            ch_off_y: 0,
            ch_ext_cx: 1,
            ch_ext_cy: 1,
        }
    }
}

impl GroupFrame {
    fn map_box(&self, (x, y, cx, cy): (i64, i64, i64, i64)) -> (i64, i64, i64, i64) {
        if self.ch_ext_cx <= 0 || self.ch_ext_cy <= 0 || self.ext_cx <= 0 || self.ext_cy <= 0 {
            return (x, y, cx, cy);
        }
        const MAX_EMU: f64 = 500_000_000_000_000.0;
        let sx = self.ext_cx as f64 / self.ch_ext_cx as f64;
        let sy = self.ext_cy as f64 / self.ch_ext_cy as f64;
        let dx = ((x as f64 - self.ch_off_x as f64) * sx)
            .round()
            .clamp(-MAX_EMU, MAX_EMU) as i64;
        let dy = ((y as f64 - self.ch_off_y as f64) * sy)
            .round()
            .clamp(-MAX_EMU, MAX_EMU) as i64;
        let nx = self.off_x.saturating_add(dx);
        let ny = self.off_y.saturating_add(dy);
        let nw = ((cx as f64) * sx).round().clamp(1.0, MAX_EMU) as i64;
        let nh = ((cy as f64) * sy).round().clamp(1.0, MAX_EMU) as i64;
        (nx, ny, nw, nh)
    }
}

fn alloc_unique_group_id(
    preferred: Option<&str>,
    counter: usize,
    used: &mut HashSet<String>,
) -> String {
    let collides_reserved = |s: &str| {
        s.starts_with("shape-")
            || s.starts_with("pic-")
            || s.starts_with("chart-")
            || s == "__proto__"
    };
    if let Some(raw) = preferred.map(str::trim).filter(|s| !s.is_empty()) {
        let base = truncate_id(raw);
        if !collides_reserved(&base) && used.insert(base.clone()) {
            return base;
        }
        let suffixed = format!("{}-{counter}", truncate_id(&base));
        let candidate = truncate_id(&suffixed);
        if !collides_reserved(&candidate) && used.insert(candidate.clone()) {
            return candidate;
        }
    }
    let mut seq = counter;
    loop {
        let fallback = format!("grp-{seq}");
        if used.insert(fallback.clone()) {
            return fallback;
        }
        seq = seq.saturating_add(1);
    }
}

/// Parses a `<xdr:grpSp>` subtree (after its opening start tag was read) into flattened child
/// `DrawingAnchorRaw` entries carrying `group_chain` from outermost to innermost group.
pub(super) fn parse_grp_sp_children(
    reader: &mut XmlReader<'_>,
    out: &mut Vec<DrawingAnchorRaw>,
    group_counter: &mut usize,
    used_group_ids: &mut HashSet<String>,
) -> Result<(), EasyOfficeError> {
    struct GrpState {
        name: String,
        frame: GroupFrame,
        in_nv: bool,
        in_grp_sp_pr: bool,
        hidden: bool,
        seq: usize,
    }
    *group_counter += 1;
    if *group_counter > MAX_OBJECT_GROUPS_PER_SHEET {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "시트 개체 그룹 수가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다."
        )));
    }
    let root_seq = *group_counter;
    let root_name = alloc_unique_group_id(None, root_seq, used_group_ids);
    let mut stack: Vec<GrpState> = vec![GrpState {
        name: root_name,
        frame: GroupFrame::default(),
        in_nv: false,
        in_grp_sp_pr: false,
        hidden: false,
        seq: root_seq,
    }];
    let mut child: Option<(DrawingAnchorRaw, i64, i64, i64, i64, bool)> = None;

    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let tag = local_name(name);
                if let Some((raw, ox, oy, cx, cy, in_xfrm)) = child.as_mut() {
                    match tag {
                        "cNvPr" => {
                            if raw.name.is_none() {
                                raw.name = attrs
                                    .get("name")
                                    .map(|s| s.into_owned())
                                    .filter(|s| !s.is_empty());
                            }
                            if raw.descr.is_none() {
                                raw.descr = attrs
                                    .get("descr")
                                    .map(|s| s.into_owned())
                                    .filter(|s| !s.is_empty());
                            }
                            if attrs
                                .get("hidden")
                                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                            {
                                raw.hidden = true;
                            }
                        }
                        "blip" if raw.has_pic && raw.pic_rid.is_none() => {
                            raw.pic_rid = attrs
                                .get("r:embed")
                                .or_else(|| attrs.get("embed"))
                                .map(|s| s.into_owned())
                                .filter(|s| !s.is_empty());
                        }
                        "xfrm" => {
                            *in_xfrm = true;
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
                            raw.transform = SheetObjectTransform::from_ooxml_rot(rot, fh, fv);
                        }
                        "off" if *in_xfrm => {
                            *ox = attrs
                                .get("x")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(*ox);
                            *oy = attrs
                                .get("y")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(*oy);
                        }
                        "ext" if *in_xfrm => {
                            *cx = attrs
                                .get("cx")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(*cx);
                            *cy = attrs
                                .get("cy")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(*cy);
                        }
                        _ => {}
                    }
                    if raw.shape.has_sp {
                        raw.shape.on_start_full(name, &attrs);
                    }
                    continue;
                }
                match tag {
                    "grpSp" => {
                        if stack.len() >= MAX_OBJECT_GROUP_DEPTH {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "시트 개체 그룹 중첩 깊이가 허용 상한({MAX_OBJECT_GROUP_DEPTH})을 초과했습니다."
                            )));
                        }
                        *group_counter += 1;
                        if *group_counter > MAX_OBJECT_GROUPS_PER_SHEET {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "시트 개체 그룹 수가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다."
                            )));
                        }
                        let seq = *group_counter;
                        let gname = alloc_unique_group_id(None, seq, used_group_ids);
                        stack.push(GrpState {
                            name: gname,
                            frame: GroupFrame::default(),
                            in_nv: false,
                            in_grp_sp_pr: false,
                            hidden: false,
                            seq,
                        });
                    }
                    "nvGrpSpPr" => {
                        if let Some(top) = stack.last_mut() {
                            top.in_nv = true;
                        }
                    }
                    "grpSpPr" => {
                        if let Some(top) = stack.last_mut() {
                            top.in_grp_sp_pr = true;
                        }
                    }
                    "cNvPr" if stack.last().is_some_and(|g| g.in_nv) => {
                        if let Some(top) = stack.last_mut() {
                            if attrs
                                .get("hidden")
                                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                            {
                                top.hidden = true;
                            }
                            if let Some(n) = attrs
                                .get("name")
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                            {
                                used_group_ids.remove(&top.name);
                                top.name = alloc_unique_group_id(Some(&n), top.seq, used_group_ids);
                            }
                        }
                    }
                    "off" if stack.last().is_some_and(|g| g.in_grp_sp_pr) => {
                        if let Some(top) = stack.last_mut() {
                            top.frame.off_x = attrs
                                .get("x")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(0);
                            top.frame.off_y = attrs
                                .get("y")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(0);
                        }
                    }
                    "ext" if stack.last().is_some_and(|g| g.in_grp_sp_pr) => {
                        if let Some(top) = stack.last_mut() {
                            top.frame.ext_cx = attrs
                                .get("cx")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(1);
                            top.frame.ext_cy = attrs
                                .get("cy")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(1);
                        }
                    }
                    "chOff" if stack.last().is_some_and(|g| g.in_grp_sp_pr) => {
                        if let Some(top) = stack.last_mut() {
                            top.frame.ch_off_x = attrs
                                .get("x")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(0);
                            top.frame.ch_off_y = attrs
                                .get("y")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(0);
                        }
                    }
                    "chExt" if stack.last().is_some_and(|g| g.in_grp_sp_pr) => {
                        if let Some(top) = stack.last_mut() {
                            top.frame.ch_ext_cx = attrs
                                .get("cx")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(1);
                            top.frame.ch_ext_cy = attrs
                                .get("cy")
                                .and_then(|v| v.trim().parse().ok())
                                .unwrap_or(1);
                        }
                    }
                    "sp" => {
                        let mut raw = DrawingAnchorRaw {
                            kind: AnchorKind::Absolute,
                            edit_as: AnchorEdit::TwoCell,
                            shape: RawShapeState::default(),
                            ..Default::default()
                        };
                        raw.shape.on_start("sp", &attrs);
                        child = Some((raw, 0, 0, 0, 0, false));
                    }
                    "pic" => {
                        let raw = DrawingAnchorRaw {
                            kind: AnchorKind::Absolute,
                            edit_as: AnchorEdit::TwoCell,
                            has_pic: true,
                            ..Default::default()
                        };
                        child = Some((raw, 0, 0, 0, 0, false));
                    }
                    _ => {}
                }
            }
            XmlEvent::Text(t) => {
                if let Some((raw, _, _, _, _, _)) = child.as_mut() {
                    if raw.shape.has_sp {
                        raw.shape.on_text(&t);
                    }
                }
            }
            XmlEvent::End(name) => {
                let tag = local_name(name);
                if let Some((raw, _ox, _oy, _cx, _cy, in_xfrm)) = child.as_mut() {
                    if tag == "xfrm" {
                        *in_xfrm = false;
                    }
                    if raw.shape.has_sp {
                        raw.shape.on_end_full(name);
                    }
                    let done = (tag == "sp" && raw.shape.has_sp) || (tag == "pic" && raw.has_pic);
                    if done {
                        let Some((mut raw, mut bx, mut by, mut bw, mut bh, _)) = child.take()
                        else {
                            continue;
                        };
                        for frame in stack.iter().rev() {
                            (bx, by, bw, bh) = frame.frame.map_box((bx, by, bw, bh));
                        }
                        if stack.iter().any(|g| g.hidden) {
                            raw.hidden = true;
                        }
                        raw.pos_x = Some(bx.max(0) as u64);
                        raw.pos_y = Some(by.max(0) as u64);
                        raw.ext_cx = Some(bw.max(1) as u64);
                        raw.ext_cy = Some(bh.max(1) as u64);
                        raw.group_chain = stack.iter().map(|g| g.name.clone()).collect();
                        out.push(raw);
                        if out.len() > MAX_DRAWING_ANCHORS {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "시트 드로잉 요소 수가 허용 상한({MAX_DRAWING_ANCHORS})을 초과했습니다."
                            )));
                        }
                    }
                    continue;
                }
                match tag {
                    "nvGrpSpPr" => {
                        if let Some(top) = stack.last_mut() {
                            top.in_nv = false;
                        }
                    }
                    "grpSpPr" => {
                        if let Some(top) = stack.last_mut() {
                            top.in_grp_sp_pr = false;
                        }
                    }
                    "grpSp" => {
                        stack.pop();
                        if stack.is_empty() {
                            return Ok(());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

/// Inserts a leaf object ID along its `group_chain` (outermost -> innermost) into `arrange.groups`.
pub(super) fn record_group_membership(
    arrange: &mut SheetObjectArrange,
    leaf_id: &str,
    chain: &[String],
) -> Result<(), EasyOfficeError> {
    if chain.is_empty() {
        return Ok(());
    }
    for (idx, gid) in chain.iter().enumerate() {
        let member = if idx + 1 < chain.len() {
            chain[idx + 1].as_str()
        } else {
            leaf_id
        };
        if let Some(existing) = arrange.groups.iter_mut().find(|g| g.id == *gid) {
            if !existing.members.iter().any(|m| m == member) {
                if existing.members.len() >= MAX_OBJECT_GROUP_MEMBERS {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "개체 그룹 '{}'의 구성원 수가 허용 상한({MAX_OBJECT_GROUP_MEMBERS})을 초과했습니다.",
                        gid
                    )));
                }
                existing.members.push(member.to_string());
            }
        } else {
            if arrange.groups.len() >= MAX_OBJECT_GROUPS_PER_SHEET {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "시트 개체 그룹 수가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다."
                )));
            }
            arrange.groups.push(SheetObjectGroup {
                id: gid.clone(),
                members: vec![member.to_string()],
            });
        }
    }
    Ok(())
}

fn truncate_id(s: &str) -> String {
    if s.len() <= MAX_SHAPE_NAME_BYTES {
        return s.to_string();
    }
    let mut cut = MAX_SHAPE_NAME_BYTES;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}
