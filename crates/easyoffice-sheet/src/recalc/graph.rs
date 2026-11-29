//! Clean-room dependency graph over cells and range rectangles for incremental
//! spreadsheet recalculation.
//!
//! Tracks formula vertices, point-to-formula buckets (`DepBucket`), spatial range
//! indexes (`RangeIndex`), generation-stamped dirty closure traversal (`EpochSet`),
//! and iterative 3-color cycle detection (`detect_cycle`) with fail-closed bounds.

use super::id_set::{IdSet, MAX_VERTEX_ID};
use super::range_index::{DepBucket, EpochSet, RangeIndex, RangeKey};
use crate::{
    CellRange, Expr, FastMap, PackedCellCoordinate, PackedWorkbookCoord, SharedExpr, WorkbookEngine,
};
use easyoffice_formats::EasyOfficeError;

/// Fail-Closed upper bound on vertices stored in one dependency graph.
pub(crate) const MAX_GRAPH_VERTICES: usize = MAX_VERTEX_ID as usize;
/// Fail-Closed upper bound on edges stored in one dependency graph.
pub(crate) const MAX_GRAPH_EDGES: usize = 16_777_216;
/// Fail-Closed upper bound on worklist/DFS transitions per graph traversal.
pub(crate) const MAX_PROPAGATION_STEPS: usize = 8_388_608;

const MAX_AST_VISITS: usize = 131_072;
const MAX_SPAN_SHEETS: usize = 4_096;

/// Packed `(sheet_id, packed_cell_coordinate)` vertex key.
pub(crate) type CellKey = u64;

#[inline]
pub(crate) fn cell_key(sheet: u16, coord: PackedCellCoordinate) -> CellKey {
    PackedWorkbookCoord::new(sheet, coord).0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Ref {
    Cell {
        sheet: u16,
        coord: PackedCellCoordinate,
    },
    Rect {
        sheet: u16,
        r0: u32,
        r1: u32,
        c0: u32,
        c1: u32,
    },
}

impl Ref {
    #[inline]
    pub(crate) fn rect(sheet: u16, range: CellRange) -> Self {
        let ar = range.start.row();
        let ac = range.start.col();
        let br = range.end.row();
        let bc = range.end.col();
        let r0 = ar.min(br);
        let r1 = ar.max(br);
        let c0 = ac.min(bc);
        let c1 = ac.max(bc);
        if r0 == r1 && c0 == c1 {
            Self::Cell {
                sheet,
                coord: range.start,
            }
        } else {
            Self::Rect {
                sheet,
                r0,
                r1,
                c0,
                c1,
            }
        }
    }
}

#[inline]
fn is_volatile_function(name: &str) -> bool {
    name.eq_ignore_ascii_case("RAND")
        || name.eq_ignore_ascii_case("RANDBETWEEN")
        || name.eq_ignore_ascii_case("RANDARRAY")
        || name.eq_ignore_ascii_case("NOW")
        || name.eq_ignore_ascii_case("TODAY")
        || name.eq_ignore_ascii_case("OFFSET")
        || name.eq_ignore_ascii_case("INDIRECT")
        || name.eq_ignore_ascii_case("GETPIVOTDATA")
        || name.eq_ignore_ascii_case("CELL")
        || name.eq_ignore_ascii_case("INFO")
}

/// Iteratively collects all static cell and range references inside `ast` into `out`,
/// returning `true` when the expression invokes a volatile or dynamic-reference function.
pub(crate) fn collect_refs(
    wb: &WorkbookEngine,
    own_sheet: u16,
    ast: &Expr,
    out: &mut Vec<Ref>,
) -> bool {
    out.clear();
    let mut volatile = false;
    let mut stack: Vec<&Expr> = Vec::with_capacity(16);
    let mut seen_shared: Vec<*const SharedExpr> = Vec::new();
    let mut steps = 0usize;
    stack.push(ast);

    while let Some(node) = stack.pop() {
        steps += 1;
        if steps > MAX_AST_VISITS {
            break;
        }
        match node {
            Expr::Cell(coord) => out.push(Ref::Cell {
                sheet: own_sheet,
                coord: *coord,
            }),
            Expr::SheetCell(sc) => {
                if let Some(sheet) = wb.find_sheet_index(&sc.sheet) {
                    out.push(Ref::Cell {
                        sheet: sheet as u16,
                        coord: sc.coord,
                    });
                }
            }
            Expr::SpillRef(sr) => {
                let target_sheet = match sr.sheet.as_deref() {
                    Some(name) => wb.find_sheet_index(name).map(|idx| idx as u16),
                    None => Some(own_sheet),
                };
                if let Some(sheet) = target_sheet {
                    out.push(Ref::Cell {
                        sheet,
                        coord: sr.coord,
                    });
                }
            }
            Expr::Range(range) => out.push(Ref::rect(own_sheet, *range)),
            Expr::SheetRange(sr) => {
                if let Some(sheet) = wb.find_sheet_index(&sr.sheet) {
                    out.push(Ref::rect(sheet as u16, sr.range));
                }
            }
            Expr::SheetSpan(sp) => {
                if let Some(indices) = wb.sheet_span_indices(sp) {
                    for s_idx in indices.take(MAX_SPAN_SHEETS) {
                        out.push(Ref::rect(s_idx as u16, sp.range));
                    }
                }
            }
            Expr::Shared(shared) => {
                let ptr = std::sync::Arc::as_ptr(shared);
                if !seen_shared.contains(&ptr) {
                    seen_shared.push(ptr);
                    stack.push(&shared.expr);
                }
            }
            Expr::UnaryPlus(inner) | Expr::UnaryMinus(inner) | Expr::PostfixPercent(inner) => {
                stack.push(inner);
            }
            Expr::Binary { lhs, rhs, .. } => {
                stack.push(rhs);
                stack.push(lhs);
            }
            Expr::FuncCall(fc) => {
                if is_volatile_function(&fc.name) {
                    volatile = true;
                }
                if crate::functions_info_ref::cell_arg_is_metadata_only(fc) {
                    stack.push(&fc.args[0]);
                } else {
                    for arg in fc.args.iter().rev() {
                        stack.push(arg);
                    }
                }
            }
            Expr::Call(call) => {
                for arg in call.args.iter().rev() {
                    stack.push(arg);
                }
                stack.push(&call.callee);
            }
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Boolean(_)
            | Expr::ErrorLiteral(_)
            | Expr::Missing
            | Expr::Blank
            | Expr::Name(_)
            | Expr::Array(_)
            | Expr::Var(_) => {}
        }
    }

    if out.len() > 1 {
        out.sort_unstable();
        out.dedup();
    }
    volatile
}

#[derive(Clone, Copy, Debug)]
struct VertexSlot {
    sheet: u16,
    coord: PackedCellCoordinate,
    live: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DepGraph {
    vertices: Vec<VertexSlot>,
    free_vertices: Vec<u32>,
    live_vertices: usize,
    vertex_of: FastMap<CellKey, u32>,
    cell_deps: FastMap<CellKey, DepBucket>,
    cell_edge_count: usize,
    cell_dep_bytes: usize,
    ranges: RangeIndex,
    volatile: IdSet,
    visited: EpochSet,
}

impl DepGraph {
    #[inline]
    pub(crate) fn vertex_at(&self, sheet: u16, coord: PackedCellCoordinate) -> Option<u32> {
        self.vertex_of.get(&cell_key(sheet, coord)).copied()
    }

    #[inline]
    pub(crate) fn is_live(&self, vertex: u32) -> bool {
        self.vertices
            .get(vertex as usize)
            .is_some_and(|slot| slot.live)
    }

    #[inline]
    pub(crate) fn site(&self, vertex: u32) -> (u16, PackedCellCoordinate) {
        let slot = &self.vertices[vertex as usize];
        (slot.sheet, slot.coord)
    }

    #[inline]
    pub(crate) fn vertex_count(&self) -> usize {
        self.live_vertices
    }

    #[inline]
    pub(crate) fn range_count(&self) -> usize {
        self.ranges.range_count()
    }

    #[inline]
    pub(crate) fn edge_count(&self) -> usize {
        self.cell_edge_count + self.ranges.edge_count()
    }

    #[inline]
    pub(crate) fn heap_bytes_estimate(&self) -> usize {
        if self.live_vertices == 0 && self.edge_count() == 0 && self.vertices.is_empty() {
            return 0;
        }
        self.vertices.capacity() * std::mem::size_of::<VertexSlot>()
            + self.free_vertices.capacity() * std::mem::size_of::<u32>()
            + self.vertex_of.capacity() * (8 + 4)
            + self.cell_deps.capacity() * (8 + std::mem::size_of::<DepBucket>())
            + self.cell_dep_bytes
            + self.ranges.heap_bytes()
            + self.volatile.heap_bytes()
            + self.visited.heap_bytes()
    }

    #[cfg(test)]
    pub(crate) fn exact_heap_bytes_estimate(&self) -> usize {
        if self.live_vertices == 0 && self.edge_count() == 0 && self.vertices.is_empty() {
            return 0;
        }
        let cell_buckets: usize = self.cell_deps.values().map(DepBucket::heap_bytes).sum();
        self.vertices.capacity() * std::mem::size_of::<VertexSlot>()
            + self.free_vertices.capacity() * std::mem::size_of::<u32>()
            + self.vertex_of.capacity() * (8 + 4)
            + self.cell_deps.capacity() * (8 + std::mem::size_of::<DepBucket>())
            + cell_buckets
            + self.ranges.exact_heap_bytes()
            + self.volatile.heap_bytes()
            + self.visited.heap_bytes()
    }

    fn release_if_empty(&mut self) {
        if self.live_vertices == 0 && self.cell_edge_count == 0 && self.ranges.edge_count() == 0 {
            self.vertices = Vec::new();
            self.free_vertices = Vec::new();
            self.vertex_of = FastMap::default();
            self.cell_deps = FastMap::default();
            self.cell_dep_bytes = 0;
            self.ranges.release_if_empty();
            self.volatile.release_if_empty();
            self.visited.clear_release();
        }
    }

    /// Allocates or reuses a vertex for `(sheet, coord)`, failing closed past [`MAX_GRAPH_VERTICES`].
    pub(crate) fn try_add_vertex(
        &mut self,
        sheet: u16,
        coord: PackedCellCoordinate,
    ) -> Result<u32, EasyOfficeError> {
        let key = cell_key(sheet, coord);
        if let Some(&existing) = self.vertex_of.get(&key) {
            return Ok(existing);
        }
        if let Some(free) = self.free_vertices.pop() {
            let slot = &mut self.vertices[free as usize];
            slot.sheet = sheet;
            slot.coord = coord;
            slot.live = true;
            self.vertex_of.insert(key, free);
            self.live_vertices += 1;
            return Ok(free);
        }
        if self.vertices.len() >= MAX_GRAPH_VERTICES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "의존성 그래프 정점 한도({MAX_GRAPH_VERTICES})를 초과했습니다."
            )));
        }
        let id = self.vertices.len() as u32;
        self.vertices.push(VertexSlot {
            sheet,
            coord,
            live: true,
        });
        self.vertex_of.insert(key, id);
        self.live_vertices += 1;
        Ok(id)
    }

    pub(crate) fn add_vertex(&mut self, sheet: u16, coord: PackedCellCoordinate) -> u32 {
        self.try_add_vertex(sheet, coord).unwrap_or(u32::MAX)
    }

    pub(crate) fn remove_vertex(&mut self, vertex: u32) {
        let Some(slot) = self.vertices.get_mut(vertex as usize) else {
            return;
        };
        if !slot.live {
            return;
        }
        slot.live = false;
        let key = cell_key(slot.sheet, slot.coord);
        self.vertex_of.remove(&key);
        self.volatile.remove(vertex);
        self.free_vertices.push(vertex);
        self.live_vertices -= 1;
        self.release_if_empty();
    }

    #[inline]
    pub(crate) fn set_volatile(&mut self, vertex: u32, volatile: bool) {
        if volatile {
            self.volatile.insert(vertex);
        } else {
            self.volatile.remove(vertex);
        }
    }

    #[inline]
    pub(crate) fn for_each_vertex(&self, mut f: impl FnMut(u32)) {
        for (idx, slot) in self.vertices.iter().enumerate() {
            if slot.live {
                f(idx as u32);
            }
        }
    }

    #[inline]
    pub(crate) fn for_each_volatile(&self, mut f: impl FnMut(u32)) {
        self.volatile.for_each(|v| {
            if self.is_live(v) {
                f(v);
            }
        });
    }

    pub(crate) fn try_register(
        &mut self,
        vertex: u32,
        refs: &[Ref],
    ) -> Result<(), EasyOfficeError> {
        if vertex >= MAX_VERTEX_ID {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "정점 ID({vertex})가 허용 상한({MAX_VERTEX_ID})을 초과했습니다."
            )));
        }
        if !self.vertices.is_empty() && !self.is_live(vertex) {
            return Ok(());
        }
        for &r in refs {
            if self.edge_count() >= MAX_GRAPH_EDGES {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "의존성 그래프 간선 한도({MAX_GRAPH_EDGES})를 초과했습니다."
                )));
            }
            match r {
                Ref::Cell { sheet, coord } => {
                    let key = cell_key(sheet, coord);
                    let bucket = self.cell_deps.entry(key).or_default();
                    let before = bucket.heap_bytes();
                    if bucket.insert(vertex) {
                        self.cell_edge_count += 1;
                    }
                    let after = bucket.heap_bytes();
                    self.cell_dep_bytes = self
                        .cell_dep_bytes
                        .saturating_sub(before)
                        .saturating_add(after);
                }
                Ref::Rect {
                    sheet,
                    r0,
                    r1,
                    c0,
                    c1,
                } => {
                    self.ranges.try_insert(
                        RangeKey {
                            sheet,
                            r0,
                            r1,
                            c0,
                            c1,
                        },
                        vertex,
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn register(&mut self, vertex: u32, refs: &[Ref]) {
        let _ = self.try_register(vertex, refs);
    }

    pub(crate) fn unregister(&mut self, vertex: u32, refs: &[Ref]) {
        for &r in refs {
            match r {
                Ref::Cell { sheet, coord } => {
                    let key = cell_key(sheet, coord);
                    let mut remove_entry = false;
                    if let Some(bucket) = self.cell_deps.get_mut(&key) {
                        let before = bucket.heap_bytes();
                        if bucket.remove(vertex) {
                            self.cell_edge_count -= 1;
                        }
                        remove_entry = bucket.is_empty();
                        let after = if remove_entry { 0 } else { bucket.heap_bytes() };
                        self.cell_dep_bytes = self
                            .cell_dep_bytes
                            .saturating_sub(before)
                            .saturating_add(after);
                    }
                    if remove_entry {
                        self.cell_deps.remove(&key);
                    }
                }
                Ref::Rect {
                    sheet,
                    r0,
                    r1,
                    c0,
                    c1,
                } => {
                    self.ranges.remove(
                        &RangeKey {
                            sheet,
                            r0,
                            r1,
                            c0,
                            c1,
                        },
                        vertex,
                    );
                }
            }
        }
        self.release_if_empty();
    }

    pub(crate) fn try_register_batch(
        &mut self,
        pairs: &mut [(Ref, u32)],
    ) -> Result<(), EasyOfficeError> {
        if pairs.is_empty() {
            return Ok(());
        }
        pairs.sort_unstable();
        let mut idx = 0usize;
        let check_live = !self.vertices.is_empty();
        while idx < pairs.len() {
            let target = pairs[idx].0;
            let start = idx;
            while idx < pairs.len() && pairs[idx].0 == target {
                idx += 1;
            }
            match target {
                Ref::Cell { sheet, coord } => {
                    let key = cell_key(sheet, coord);
                    let vertices = &self.vertices;
                    let cell_deps = &mut self.cell_deps;
                    let cell_edges = &mut self.cell_edge_count;
                    let dep_bytes = &mut self.cell_dep_bytes;
                    let range_edges = self.ranges.edge_count();
                    let bucket = cell_deps.entry(key).or_default();
                    let before = bucket.heap_bytes();
                    let mut prev_v: Option<u32> = None;
                    for &(_, v) in &pairs[start..idx] {
                        if v >= MAX_VERTEX_ID {
                            let empty = bucket.is_empty();
                            let after = if empty { 0 } else { bucket.heap_bytes() };
                            *dep_bytes = dep_bytes.saturating_sub(before).saturating_add(after);
                            if empty {
                                cell_deps.remove(&key);
                            }
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "정점 ID({v})가 허용 상한({MAX_VERTEX_ID})을 초과했습니다."
                            )));
                        }
                        let live = !check_live || vertices.get(v as usize).is_some_and(|s| s.live);
                        if prev_v == Some(v) || !live {
                            continue;
                        }
                        prev_v = Some(v);
                        if *cell_edges + range_edges >= MAX_GRAPH_EDGES {
                            let empty = bucket.is_empty();
                            let after = if empty { 0 } else { bucket.heap_bytes() };
                            *dep_bytes = dep_bytes.saturating_sub(before).saturating_add(after);
                            if empty {
                                cell_deps.remove(&key);
                            }
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "의존성 그래프 간선 한도({MAX_GRAPH_EDGES})를 초과했습니다."
                            )));
                        }
                        if bucket.insert(v) {
                            *cell_edges += 1;
                        }
                    }
                    let empty = bucket.is_empty();
                    let after = if empty { 0 } else { bucket.heap_bytes() };
                    *dep_bytes = dep_bytes.saturating_sub(before).saturating_add(after);
                    if empty {
                        cell_deps.remove(&key);
                    }
                }
                Ref::Rect {
                    sheet,
                    r0,
                    r1,
                    c0,
                    c1,
                } => {
                    let rkey = RangeKey {
                        sheet,
                        r0,
                        r1,
                        c0,
                        c1,
                    };
                    let mut prev_v: Option<u32> = None;
                    for &(_, v) in &pairs[start..idx] {
                        if v >= MAX_VERTEX_ID {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "정점 ID({v})가 허용 상한({MAX_VERTEX_ID})을 초과했습니다."
                            )));
                        }
                        let live = !check_live || self.is_live(v);
                        if prev_v == Some(v) || !live {
                            continue;
                        }
                        prev_v = Some(v);
                        if self.cell_edge_count + self.ranges.edge_count() >= MAX_GRAPH_EDGES {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "의존성 그래프 간선 한도({MAX_GRAPH_EDGES})를 초과했습니다."
                            )));
                        }
                        self.ranges.try_insert(rkey, v)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn register_batch(&mut self, pairs: &mut [(Ref, u32)]) {
        let _ = self.try_register_batch(pairs);
    }

    pub(crate) fn unregister_batch(&mut self, pairs: &mut [(Ref, u32)]) {
        if pairs.is_empty() {
            return;
        }
        pairs.sort_unstable();
        let mut idx = 0usize;
        while idx < pairs.len() {
            let target = pairs[idx].0;
            let start = idx;
            while idx < pairs.len() && pairs[idx].0 == target {
                idx += 1;
            }
            match target {
                Ref::Cell { sheet, coord } => {
                    let key = cell_key(sheet, coord);
                    let mut remove_entry = false;
                    if let Some(bucket) = self.cell_deps.get_mut(&key) {
                        let before = bucket.heap_bytes();
                        let mut prev_v: Option<u32> = None;
                        for &(_, v) in &pairs[start..idx] {
                            if prev_v == Some(v) {
                                continue;
                            }
                            prev_v = Some(v);
                            if bucket.remove(v) {
                                self.cell_edge_count -= 1;
                            }
                        }
                        remove_entry = bucket.is_empty();
                        let after = if remove_entry { 0 } else { bucket.heap_bytes() };
                        self.cell_dep_bytes = self
                            .cell_dep_bytes
                            .saturating_sub(before)
                            .saturating_add(after);
                    }
                    if remove_entry {
                        self.cell_deps.remove(&key);
                    }
                }
                Ref::Rect {
                    sheet,
                    r0,
                    r1,
                    c0,
                    c1,
                } => {
                    let rkey = RangeKey {
                        sheet,
                        r0,
                        r1,
                        c0,
                        c1,
                    };
                    let mut prev_v: Option<u32> = None;
                    for &(_, v) in &pairs[start..idx] {
                        if prev_v == Some(v) {
                            continue;
                        }
                        prev_v = Some(v);
                        self.ranges.remove(&rkey, v);
                    }
                }
            }
        }
        self.release_if_empty();
    }

    /// Adds direct dependents of `seeds` into `dirty`.
    pub(crate) fn mark_dependents(
        &mut self,
        seeds: &[(u16, PackedCellCoordinate)],
        dirty: &mut IdSet,
    ) {
        if seeds.is_empty() {
            return;
        }
        self.ranges.begin_query();
        let vertices = &self.vertices;
        let check_live = !vertices.is_empty();
        let cell_deps = &self.cell_deps;
        let ranges = &mut self.ranges;

        for &(sheet, coord) in seeds {
            if let Some(bucket) = cell_deps.get(&cell_key(sheet, coord)) {
                for &dep in bucket.as_slice() {
                    if !check_live || vertices.get(dep as usize).is_some_and(|s| s.live) {
                        dirty.insert(dep);
                    }
                }
            }
            ranges.query_cell(sheet, coord, |dep| {
                if !check_live || vertices.get(dep as usize).is_some_and(|s| s.live) {
                    dirty.insert(dep);
                }
            });
        }
    }

    /// Iteratively expands transitive dependents of `seeds` and pre-marked `dirty`
    /// vertices into `dirty` using an explicit worklist (`scratch`) and `EpochSet`.
    pub(crate) fn try_expand_dirty(
        &mut self,
        seeds: &[(u16, PackedCellCoordinate)],
        dirty: &mut IdSet,
        scratch: &mut Vec<u32>,
    ) -> Result<(), EasyOfficeError> {
        scratch.clear();
        if seeds.is_empty() && dirty.is_empty() {
            return Ok(());
        }
        self.ranges.begin_query();
        self.visited.begin(self.vertices.len());

        let vertices = &self.vertices;
        let check_live = !vertices.is_empty();
        let cell_deps = &self.cell_deps;
        let ranges = &mut self.ranges;
        let visited = &mut self.visited;

        if check_live {
            dirty.for_each(|v| {
                if vertices.get(v as usize).is_some_and(|s| s.live) && visited.mark(v) {
                    scratch.push(v);
                }
            });
        }

        for &(sheet, coord) in seeds {
            if let Some(bucket) = cell_deps.get(&cell_key(sheet, coord)) {
                for &dep in bucket.as_slice() {
                    if !check_live || vertices.get(dep as usize).is_some_and(|s| s.live) {
                        dirty.insert(dep);
                        if visited.mark(dep) {
                            scratch.push(dep);
                        }
                    }
                }
            }
            ranges.query_cell(sheet, coord, |dep| {
                if !check_live || vertices.get(dep as usize).is_some_and(|s| s.live) {
                    dirty.insert(dep);
                    if visited.mark(dep) {
                        scratch.push(dep);
                    }
                }
            });
        }

        let mut steps = 0usize;
        while let Some(v) = scratch.pop() {
            steps += 1;
            if steps > MAX_PROPAGATION_STEPS {
                scratch.clear();
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "더티 전파 단계가 상한({MAX_PROPAGATION_STEPS})을 초과했습니다."
                )));
            }
            let Some(slot) = vertices.get(v as usize) else {
                continue;
            };
            if !slot.live {
                continue;
            }
            let (sheet, coord) = (slot.sheet, slot.coord);
            if let Some(bucket) = cell_deps.get(&cell_key(sheet, coord)) {
                for &dep in bucket.as_slice() {
                    if vertices.get(dep as usize).is_some_and(|s| s.live) {
                        dirty.insert(dep);
                        if visited.mark(dep) {
                            scratch.push(dep);
                        }
                    }
                }
            }
            ranges.query_cell(sheet, coord, |dep| {
                if vertices.get(dep as usize).is_some_and(|s| s.live) {
                    dirty.insert(dep);
                    if visited.mark(dep) {
                        scratch.push(dep);
                    }
                }
            });
        }
        Ok(())
    }

    pub(crate) fn expand_dirty(
        &mut self,
        seeds: &[(u16, PackedCellCoordinate)],
        dirty: &mut IdSet,
        scratch: &mut Vec<u32>,
    ) {
        let _ = self.try_expand_dirty(seeds, dirty, scratch);
    }

    /// Iterative explicit-stack 3-color DFS cycle detector across live graph vertices.
    #[cfg(test)]
    pub(crate) fn detect_cycle(&mut self) -> Result<bool, EasyOfficeError> {
        if self.live_vertices == 0 || self.edge_count() == 0 {
            return Ok(false);
        }
        let mut visiting = EpochSet::default();
        let mut done = EpochSet::default();
        visiting.begin(self.vertices.len());
        done.begin(self.vertices.len());

        let vertices = &self.vertices;
        let cell_deps = &self.cell_deps;
        let ranges = &mut self.ranges;

        let mut stack: Vec<(u32, bool)> = Vec::new();
        let mut steps = 0usize;

        for v in 0..vertices.len() as u32 {
            if !vertices[v as usize].live || done.contains(v) {
                continue;
            }
            stack.push((v, false));

            while let Some((cur, exiting)) = stack.pop() {
                steps += 1;
                if steps > MAX_PROPAGATION_STEPS {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                        "순환 검사 단계가 상한({MAX_PROPAGATION_STEPS})을 초과했습니다."
                    )));
                }
                if exiting {
                    visiting.unmark(cur);
                    done.mark(cur);
                    continue;
                }
                if done.contains(cur) {
                    continue;
                }
                if !visiting.mark(cur) {
                    return Ok(true);
                }
                stack.push((cur, true));

                let slot = vertices[cur as usize];
                if !slot.live {
                    continue;
                }
                let (sheet, coord) = (slot.sheet, slot.coord);
                if let Some(bucket) = cell_deps.get(&cell_key(sheet, coord)) {
                    for &dep in bucket.as_slice() {
                        if !vertices.get(dep as usize).is_some_and(|s| s.live) {
                            continue;
                        }
                        if visiting.contains(dep) {
                            return Ok(true);
                        }
                        if !done.contains(dep) {
                            stack.push((dep, false));
                        }
                    }
                }
                let mut found_cycle = false;
                // Begin per-cell epoch so a range hit by an earlier sibling vertex still exposes
                // back-edges when reached from another cell inside that range.
                ranges.begin_query();
                ranges.query_cell(sheet, coord, |dep| {
                    if found_cycle || !vertices.get(dep as usize).is_some_and(|s| s.live) {
                        return;
                    }
                    if visiting.contains(dep) {
                        found_cycle = true;
                        return;
                    }
                    if !done.contains(dep) {
                        stack.push((dep, false));
                    }
                });
                if found_cycle {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
#[path = "tests_graph.rs"]
mod tests;
