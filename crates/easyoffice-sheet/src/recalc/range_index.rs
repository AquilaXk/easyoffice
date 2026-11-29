//! Clean-room 2D tile coordinate range index, generation-stamped deduplication
//! (`EpochSet`), and hybrid flat/indexed dependent buckets (`DepBucket`).
//!
//! Coordinates covered by <= [`MAX_TILES_PER_RANGE`] fixed `(32 x 8)` tiles are
//! indexed directly in a sparse `(sheet, row >> 5, col >> 3)` tile table. Large
//! column/row spans fall back to narrow per-column or wide per-sheet [`IntervalIndex`]
//! structures so whole-column/row formulas never cause tile blowups.

use super::interval::IntervalIndex;
use crate::{FastMap, PackedCellCoordinate};
use easyoffice_formats::EasyOfficeError;

/// Fail-Closed upper bound on distinct dependency ranges stored in one graph.
pub(crate) const MAX_GRAPH_RANGES: usize = 1_000_000;

const TILE_ROW_SHIFT: u32 = 5; // 32 rows per tile
const TILE_COL_SHIFT: u32 = 3; // 8 cols per tile
const MAX_TILES_PER_RANGE: u64 = 64;
const WIDE_COL_SPAN: u32 = 16;

const SMALL_DEP_PROMOTE_LEN: usize = 64;
const LARGE_DEP_DEMOTE_LEN: usize = 32;

/// Generation-stamped O(1) membership set avoiding array clears on small edits.
#[derive(Clone, Debug, Default)]
pub(crate) struct EpochSet {
    stamps: Vec<u32>,
    epoch: u32,
}

impl EpochSet {
    #[inline]
    pub(crate) fn begin(&mut self, len: usize) {
        if self.stamps.len() < len {
            self.stamps.resize(len, 0);
        }
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.stamps.fill(0);
            self.epoch = 1;
        }
    }

    /// Checks whether `id` is stamped in the active epoch.
    #[cfg(test)]
    #[inline]
    pub(crate) fn contains(&self, id: u32) -> bool {
        let idx = id as usize;
        idx < self.stamps.len() && self.epoch != 0 && self.stamps[idx] == self.epoch
    }

    /// Removes `id` from the active epoch without resetting other entries.
    #[cfg(test)]
    #[inline]
    pub(crate) fn unmark(&mut self, id: u32) {
        let idx = id as usize;
        if idx < self.stamps.len() {
            self.stamps[idx] = 0;
        }
    }

    /// Marks `id` in the active epoch, returning `true` if not yet visited.
    #[inline]
    pub(crate) fn mark(&mut self, id: u32) -> bool {
        let idx = id as usize;
        if idx >= self.stamps.len() {
            self.stamps.resize(idx + 1, 0);
        }
        if self.stamps[idx] == self.epoch {
            return false;
        }
        self.stamps[idx] = self.epoch;
        true
    }

    #[inline]
    pub(crate) fn clear_release(&mut self) {
        self.stamps = Vec::new();
        self.epoch = 0;
    }

    #[inline]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.stamps.capacity() * std::mem::size_of::<u32>()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LargeDeps {
    vec: Vec<u32>,
    pos: FastMap<u32, u32>,
}

/// Hybrid dependent-vertex container: flat `Vec<u32>` for normal fan-out (`<= 64`)
/// and O(1) swap-remove indexed table (`Box<LargeDeps>`) for hub references.
#[derive(Clone, Debug)]
pub(crate) enum DepBucket {
    Small(Vec<u32>),
    Large(Box<LargeDeps>),
}

impl Default for DepBucket {
    #[inline]
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}

impl DepBucket {
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Small(v) => v.is_empty(),
            Self::Large(b) => b.vec.is_empty(),
        }
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[u32] {
        match self {
            Self::Small(v) => v.as_slice(),
            Self::Large(b) => b.vec.as_slice(),
        }
    }

    pub(crate) fn insert(&mut self, vertex: u32) -> bool {
        match self {
            Self::Small(v) => {
                if v.contains(&vertex) {
                    return false;
                }
                if v.len() >= SMALL_DEP_PROMOTE_LEN {
                    let mut list = std::mem::take(v);
                    let mut pos =
                        FastMap::with_capacity_and_hasher(list.len() + 1, Default::default());
                    for (idx, &id) in list.iter().enumerate() {
                        pos.insert(id, idx as u32);
                    }
                    pos.insert(vertex, list.len() as u32);
                    list.push(vertex);
                    *self = Self::Large(Box::new(LargeDeps { vec: list, pos }));
                } else {
                    v.push(vertex);
                }
                true
            }
            Self::Large(b) => {
                if b.pos.contains_key(&vertex) {
                    return false;
                }
                b.pos.insert(vertex, b.vec.len() as u32);
                b.vec.push(vertex);
                true
            }
        }
    }

    pub(crate) fn remove(&mut self, vertex: u32) -> bool {
        match self {
            Self::Small(v) => {
                let Some(idx) = v.iter().position(|&id| id == vertex) else {
                    return false;
                };
                v.swap_remove(idx);
                true
            }
            Self::Large(b) => {
                let Some(idx) = b.pos.remove(&vertex) else {
                    return false;
                };
                let idx = idx as usize;
                let last = b.vec.pop().expect("pos entry always inside vec");
                if idx < b.vec.len() {
                    b.vec[idx] = last;
                    b.pos.insert(last, idx as u32);
                }
                if b.vec.len() <= LARGE_DEP_DEMOTE_LEN {
                    let shrunk = std::mem::take(&mut b.vec);
                    *self = Self::Small(shrunk);
                }
                true
            }
        }
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Self::Small(v) => v.capacity() * std::mem::size_of::<u32>(),
            Self::Large(b) => {
                std::mem::size_of::<LargeDeps>()
                    + b.vec.capacity() * std::mem::size_of::<u32>()
                    + b.pos.capacity() * (std::mem::size_of::<u32>() * 2 + 1)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct RangeKey {
    pub(crate) sheet: u16,
    pub(crate) r0: u32,
    pub(crate) r1: u32,
    pub(crate) c0: u32,
    pub(crate) c1: u32,
}

impl RangeKey {
    #[inline]
    fn contains(&self, row: u32, col: u32) -> bool {
        self.r0 <= row && row <= self.r1 && self.c0 <= col && col <= self.c1
    }

    #[inline]
    fn tile_bounds(&self) -> (u32, u32, u32, u32, u64) {
        let tr0 = self.r0 >> TILE_ROW_SHIFT;
        let tr1 = self.r1 >> TILE_ROW_SHIFT;
        let tc0 = self.c0 >> TILE_COL_SHIFT;
        let tc1 = self.c1 >> TILE_COL_SHIFT;
        let tiles = u64::from(tr1 - tr0 + 1).saturating_mul(u64::from(tc1 - tc0 + 1));
        (tr0, tr1, tc0, tc1, tiles)
    }
}

#[derive(Clone, Debug)]
struct RangeSlot {
    key: RangeKey,
    deps: DepBucket,
    live: bool,
}

#[inline]
fn tile_key(sheet: u16, tr: u32, tc: u32) -> u64 {
    (u64::from(sheet) << 40) | (u64::from(tr & 0x3F_FFFF) << 18) | u64::from(tc & 0x3_FFFF)
}

#[inline]
fn col_key(sheet: u16, col: u32) -> u64 {
    (u64::from(sheet) << 32) | u64::from(col)
}

#[inline]
fn adjust_bytes(acc: &mut usize, before: usize, after: usize) {
    *acc = acc.saturating_sub(before).saturating_add(after);
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RangeIndex {
    slots: Vec<RangeSlot>,
    free_slots: Vec<u32>,
    by_key: FastMap<RangeKey, u32>,
    tiles: FastMap<u64, Vec<u32>>,
    col_intervals: FastMap<u64, IntervalIndex>,
    wide_rows: FastMap<u16, IntervalIndex>,
    seen_ranges: EpochSet,
    live_ranges: usize,
    edge_count: usize,
    slot_dep_bytes: usize,
    tile_vec_bytes: usize,
    interval_bytes: usize,
}

impl RangeIndex {
    #[inline]
    pub(crate) fn range_count(&self) -> usize {
        self.live_ranges
    }

    #[inline]
    pub(crate) fn edge_count(&self) -> usize {
        self.edge_count
    }

    #[inline]
    pub(crate) fn heap_bytes(&self) -> usize {
        if self.live_ranges == 0 && self.edge_count == 0 && self.slots.is_empty() {
            return 0;
        }
        self.slots.capacity() * std::mem::size_of::<RangeSlot>()
            + self.free_slots.capacity() * std::mem::size_of::<u32>()
            + self.by_key.capacity() * (std::mem::size_of::<RangeKey>() + 4)
            + self.tiles.capacity() * (8 + std::mem::size_of::<Vec<u32>>())
            + self.col_intervals.capacity() * (8 + std::mem::size_of::<IntervalIndex>())
            + self.wide_rows.capacity() * (2 + std::mem::size_of::<IntervalIndex>())
            + self.seen_ranges.heap_bytes()
            + self.slot_dep_bytes
            + self.tile_vec_bytes
            + self.interval_bytes
    }

    pub(crate) fn release_if_empty(&mut self) {
        if self.live_ranges == 0 && self.edge_count == 0 {
            self.slots = Vec::new();
            self.free_slots = Vec::new();
            self.by_key = FastMap::default();
            self.tiles = FastMap::default();
            self.col_intervals = FastMap::default();
            self.wide_rows = FastMap::default();
            self.seen_ranges.clear_release();
            self.slot_dep_bytes = 0;
            self.tile_vec_bytes = 0;
            self.interval_bytes = 0;
        }
    }

    /// Registers `vertex` as a dependent of `key`, enforcing [`MAX_GRAPH_RANGES`].
    pub(crate) fn try_insert(
        &mut self,
        key: RangeKey,
        vertex: u32,
    ) -> Result<bool, EasyOfficeError> {
        if key.r0 > key.r1 || key.c0 > key.c1 {
            return Ok(false);
        }
        if let Some(&rid) = self.by_key.get(&key) {
            let deps = &mut self.slots[rid as usize].deps;
            let before = deps.heap_bytes();
            let inserted = deps.insert(vertex);
            let after = deps.heap_bytes();
            adjust_bytes(&mut self.slot_dep_bytes, before, after);
            if inserted {
                self.edge_count += 1;
                return Ok(true);
            }
            return Ok(false);
        }

        if self.live_ranges >= MAX_GRAPH_RANGES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "범위 의존성 한도({MAX_GRAPH_RANGES})를 초과했습니다."
            )));
        }

        let (rid, reused) = if let Some(free) = self.free_slots.pop() {
            let slot = &mut self.slots[free as usize];
            let before = slot.deps.heap_bytes();
            slot.key = key;
            slot.live = true;
            slot.deps.insert(vertex);
            let after = slot.deps.heap_bytes();
            adjust_bytes(&mut self.slot_dep_bytes, before, after);
            (free, true)
        } else {
            let rid = self.slots.len() as u32;
            let mut deps = DepBucket::default();
            deps.insert(vertex);
            self.slot_dep_bytes += deps.heap_bytes();
            self.slots.push(RangeSlot {
                key,
                deps,
                live: true,
            });
            (rid, false)
        };

        if let Err(err) = self.attach_spatial(key, rid) {
            let slot = &mut self.slots[rid as usize];
            let before = slot.deps.heap_bytes();
            slot.live = false;
            slot.deps.remove(vertex);
            let after = slot.deps.heap_bytes();
            if reused {
                adjust_bytes(&mut self.slot_dep_bytes, before, after);
                self.free_slots.push(rid);
            } else {
                adjust_bytes(&mut self.slot_dep_bytes, before, 0);
                self.slots.pop();
            }
            return Err(err);
        }
        self.by_key.insert(key, rid);
        self.live_ranges += 1;
        self.edge_count += 1;
        Ok(true)
    }

    pub(crate) fn remove(&mut self, key: &RangeKey, vertex: u32) -> bool {
        let Some(&rid) = self.by_key.get(key) else {
            return false;
        };
        let slot = &mut self.slots[rid as usize];
        let before = slot.deps.heap_bytes();
        if !slot.deps.remove(vertex) {
            return false;
        }
        let after = slot.deps.heap_bytes();
        adjust_bytes(&mut self.slot_dep_bytes, before, after);
        self.edge_count -= 1;
        if slot.deps.is_empty() {
            slot.live = false;
            self.by_key.remove(key);
            self.detach_spatial(key, rid);
            self.free_slots.push(rid);
            self.live_ranges -= 1;
        }
        true
    }

    #[inline]
    pub(crate) fn begin_query(&mut self) {
        self.seen_ranges.begin(self.slots.len());
    }

    /// Visits every dependent vertex whose stored range covers `(sheet, coord)`,
    /// deduplicating ranges across tiles and repeated probes inside one `begin_query()`.
    #[inline]
    pub(crate) fn query_cell(
        &mut self,
        sheet: u16,
        coord: PackedCellCoordinate,
        mut on_vertex: impl FnMut(u32),
    ) {
        if self.live_ranges == 0 {
            return;
        }
        let row = coord.row();
        let col = coord.col();
        if !self.tiles.is_empty() {
            let tkey = tile_key(sheet, row >> TILE_ROW_SHIFT, col >> TILE_COL_SHIFT);
            if let Some(bucket) = self.tiles.get(&tkey) {
                for &rid in bucket {
                    let slot = &self.slots[rid as usize];
                    if slot.live && slot.key.contains(row, col) && self.seen_ranges.mark(rid) {
                        for &dep in slot.deps.as_slice() {
                            on_vertex(dep);
                        }
                    }
                }
            }
        }
        if !self.col_intervals.is_empty() {
            if let Some(iv) = self.col_intervals.get(&col_key(sheet, col)) {
                iv.stab(row, |rid| {
                    let slot = &self.slots[rid as usize];
                    if slot.live && self.seen_ranges.mark(rid) {
                        for &dep in slot.deps.as_slice() {
                            on_vertex(dep);
                        }
                    }
                });
            }
        }
        if !self.wide_rows.is_empty() {
            if let Some(iv) = self.wide_rows.get(&sheet) {
                iv.stab(row, |rid| {
                    let slot = &self.slots[rid as usize];
                    if slot.live
                        && slot.key.c0 <= col
                        && col <= slot.key.c1
                        && self.seen_ranges.mark(rid)
                    {
                        for &dep in slot.deps.as_slice() {
                            on_vertex(dep);
                        }
                    }
                });
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn exact_heap_bytes(&self) -> usize {
        if self.live_ranges == 0 && self.edge_count == 0 && self.slots.is_empty() {
            return 0;
        }
        let slot_deps: usize = self.slots.iter().map(|s| s.deps.heap_bytes()).sum();
        let tile_vecs: usize = self
            .tiles
            .values()
            .map(|v| v.capacity() * std::mem::size_of::<u32>())
            .sum();
        let col_ivs: usize = self
            .col_intervals
            .values()
            .map(IntervalIndex::exact_heap_bytes)
            .sum();
        let wide_ivs: usize = self
            .wide_rows
            .values()
            .map(IntervalIndex::exact_heap_bytes)
            .sum();
        self.slots.capacity() * std::mem::size_of::<RangeSlot>()
            + self.free_slots.capacity() * std::mem::size_of::<u32>()
            + self.by_key.capacity() * (std::mem::size_of::<RangeKey>() + 4)
            + self.tiles.capacity() * (8 + std::mem::size_of::<Vec<u32>>())
            + self.col_intervals.capacity() * (8 + std::mem::size_of::<IntervalIndex>())
            + self.wide_rows.capacity() * (2 + std::mem::size_of::<IntervalIndex>())
            + self.seen_ranges.heap_bytes()
            + slot_deps
            + tile_vecs
            + col_ivs
            + wide_ivs
    }

    fn attach_spatial(&mut self, key: RangeKey, rid: u32) -> Result<(), EasyOfficeError> {
        let (tr0, tr1, tc0, tc1, tile_count) = key.tile_bounds();
        if tile_count <= MAX_TILES_PER_RANGE {
            for tr in tr0..=tr1 {
                for tc in tc0..=tc1 {
                    let bucket = self.tiles.entry(tile_key(key.sheet, tr, tc)).or_default();
                    let before = bucket.capacity() * std::mem::size_of::<u32>();
                    bucket.push(rid);
                    let after = bucket.capacity() * std::mem::size_of::<u32>();
                    adjust_bytes(&mut self.tile_vec_bytes, before, after);
                }
            }
            return Ok(());
        }
        if key.c1 - key.c0 < WIDE_COL_SPAN {
            for col in key.c0..=key.c1 {
                let iv = self
                    .col_intervals
                    .entry(col_key(key.sheet, col))
                    .or_default();
                let before = iv.heap_bytes();
                let res = iv.try_insert(key.r0, key.r1, rid);
                let after = iv.heap_bytes();
                adjust_bytes(&mut self.interval_bytes, before, after);
                if let Err(err) = res {
                    let cur_ck = col_key(key.sheet, col);
                    if self
                        .col_intervals
                        .get(&cur_ck)
                        .is_some_and(IntervalIndex::is_empty)
                    {
                        self.col_intervals.remove(&cur_ck);
                    }
                    for done in key.c0..col {
                        let prev_ck = col_key(key.sheet, done);
                        let mut drop_prev = false;
                        if let Some(prev) = self.col_intervals.get_mut(&prev_ck) {
                            let pb = prev.heap_bytes();
                            prev.remove(key.r0, key.r1, rid);
                            let pa = prev.heap_bytes();
                            drop_prev = prev.is_empty();
                            adjust_bytes(
                                &mut self.interval_bytes,
                                pb,
                                if drop_prev { 0 } else { pa },
                            );
                        }
                        if drop_prev {
                            self.col_intervals.remove(&prev_ck);
                        }
                    }
                    return Err(err);
                }
            }
            return Ok(());
        }
        let iv = self.wide_rows.entry(key.sheet).or_default();
        let before = iv.heap_bytes();
        let res = iv.try_insert(key.r0, key.r1, rid);
        let after = iv.heap_bytes();
        let drop_wide = iv.is_empty();
        adjust_bytes(
            &mut self.interval_bytes,
            before,
            if drop_wide { 0 } else { after },
        );
        if res.is_err() && drop_wide {
            self.wide_rows.remove(&key.sheet);
        }
        res?;
        Ok(())
    }

    fn detach_spatial(&mut self, key: &RangeKey, rid: u32) {
        let (tr0, tr1, tc0, tc1, tile_count) = key.tile_bounds();
        if tile_count <= MAX_TILES_PER_RANGE {
            for tr in tr0..=tr1 {
                for tc in tc0..=tc1 {
                    let tk = tile_key(key.sheet, tr, tc);
                    let mut drop_bytes = 0usize;
                    if let Some(bucket) = self.tiles.get_mut(&tk) {
                        if let Some(pos) = bucket.iter().position(|&id| id == rid) {
                            bucket.swap_remove(pos);
                        }
                        if bucket.is_empty() {
                            drop_bytes = bucket.capacity() * std::mem::size_of::<u32>();
                        }
                    }
                    if drop_bytes > 0 {
                        adjust_bytes(&mut self.tile_vec_bytes, drop_bytes, 0);
                        self.tiles.remove(&tk);
                    }
                }
            }
            return;
        }
        if key.c1 - key.c0 < WIDE_COL_SPAN {
            for col in key.c0..=key.c1 {
                let ck = col_key(key.sheet, col);
                let mut drop_col = false;
                if let Some(iv) = self.col_intervals.get_mut(&ck) {
                    let before = iv.heap_bytes();
                    iv.remove(key.r0, key.r1, rid);
                    let after = iv.heap_bytes();
                    drop_col = iv.is_empty();
                    adjust_bytes(
                        &mut self.interval_bytes,
                        before,
                        if drop_col { 0 } else { after },
                    );
                }
                if drop_col {
                    self.col_intervals.remove(&ck);
                }
            }
            return;
        }
        let mut drop_sheet = false;
        if let Some(iv) = self.wide_rows.get_mut(&key.sheet) {
            let before = iv.heap_bytes();
            iv.remove(key.r0, key.r1, rid);
            let after = iv.heap_bytes();
            drop_sheet = iv.is_empty();
            adjust_bytes(
                &mut self.interval_bytes,
                before,
                if drop_sheet { 0 } else { after },
            );
        }
        if drop_sheet {
            self.wide_rows.remove(&key.sheet);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_set_wraparound_resets_cleanly() {
        let mut set = EpochSet {
            epoch: u32::MAX,
            ..Default::default()
        };
        set.stamps.resize(16, u32::MAX);
        set.begin(16);
        assert_eq!(set.epoch, 1);
        assert!(set.mark(3));
        assert!(!set.mark(3));
        assert!(set.mark(100));
    }

    #[test]
    fn dep_bucket_promotes_and_demotes_cleanly() {
        let mut bucket = DepBucket::default();
        for v in 0..150u32 {
            assert!(bucket.insert(v));
            assert!(!bucket.insert(v));
        }
        assert!(matches!(bucket, DepBucket::Large(_)));
        assert_eq!(bucket.as_slice().len(), 150);

        for v in 0..120u32 {
            assert!(bucket.remove(v));
            assert!(!bucket.remove(v));
        }
        assert!(matches!(bucket, DepBucket::Small(_)));
        assert_eq!(bucket.as_slice().len(), 30);
    }

    #[test]
    fn range_index_heap_bytes_and_rollback_match_exact_traversal() {
        let mut idx = RangeIndex::default();
        let mut live: Vec<(RangeKey, u32)> = Vec::new();
        let mut rng = 0x243f_6a88_85a3_08d3u64;

        for step in 0..800u32 {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            if (rng & 3) == 0 && !live.is_empty() {
                let pick = ((rng >> 32) as usize) % live.len();
                let (key, v) = live.swap_remove(pick);
                assert!(idx.remove(&key, v));
                assert!(!idx.remove(&key, v));
            } else {
                let kind = (rng >> 60) % 3;
                let sheet = ((rng >> 48) as u16) % 3;
                let r0 = ((rng >> 32) as u32) % 500;
                let (r1, c0, c1) = match kind {
                    // Small tiled range
                    0 => (
                        r0 + ((rng >> 20) as u32 % 10),
                        (rng as u32) % 20,
                        ((rng as u32) % 20) + 2,
                    ),
                    // Narrow tall column range -> col_intervals
                    1 => (r0 + 2_500, (rng as u32) % 8, (rng as u32) % 8 + 2),
                    // Wide row range -> wide_rows
                    _ => (r0 + 100, 0, 25),
                };
                let key = RangeKey {
                    sheet,
                    r0,
                    r1,
                    c0,
                    c1,
                };
                let v = step % 90;
                if idx.try_insert(key, v).unwrap() {
                    live.push((key, v));
                }
            }
            assert_eq!(idx.heap_bytes(), idx.exact_heap_bytes());
        }

        // Trigger fail-closed rollback across wide_rows and col_intervals when MAX_INTERVALS is reached.
        let mut full_wide = IntervalIndex::default();
        full_wide.force_len_for_test(super::super::interval::MAX_INTERVALS);
        idx.wide_rows.insert(9, full_wide);
        idx.interval_bytes += idx.wide_rows[&9].heap_bytes();
        let wide_fail = RangeKey {
            sheet: 9,
            r0: 1,
            r1: 1_000,
            c0: 0,
            c1: 30,
        };
        let before_slots = idx.slots.len();
        let before_ranges = idx.range_count();
        let before_edges = idx.edge_count();
        assert!(matches!(
            idx.try_insert(wide_fail, 500),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
        assert_eq!(idx.slots.len(), before_slots);
        assert_eq!(idx.range_count(), before_ranges);
        assert_eq!(idx.edge_count(), before_edges);
        assert_eq!(idx.heap_bytes(), idx.exact_heap_bytes());
        idx.interval_bytes -= idx.wide_rows.remove(&9).unwrap().heap_bytes();

        // Rollback mid-way across col_intervals (col 0 succeeds, col 1 overflows).
        let mut full_col = IntervalIndex::default();
        full_col.force_len_for_test(super::super::interval::MAX_INTERVALS);
        idx.col_intervals.insert(col_key(8, 1), full_col);
        idx.interval_bytes += idx.col_intervals[&col_key(8, 1)].heap_bytes();
        let col_fail = RangeKey {
            sheet: 8,
            r0: 0,
            r1: 5_000,
            c0: 0,
            c1: 2,
        };
        assert!(matches!(
            idx.try_insert(col_fail, 501),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
        assert!(!idx.col_intervals.contains_key(&col_key(8, 0)));
        assert_eq!(idx.heap_bytes(), idx.exact_heap_bytes());
        idx.interval_bytes -= idx
            .col_intervals
            .remove(&col_key(8, 1))
            .unwrap()
            .heap_bytes();

        for (key, v) in live {
            assert!(idx.remove(&key, v));
            assert_eq!(idx.heap_bytes(), idx.exact_heap_bytes());
        }
        idx.release_if_empty();
        assert_eq!(idx.heap_bytes(), 0);
        assert_eq!(idx.exact_heap_bytes(), 0);
    }
}
