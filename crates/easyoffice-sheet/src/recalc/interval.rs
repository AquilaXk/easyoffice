//! Cache-friendly flat sorted block interval index with implicit max-end segment tree.
//!
//! Clean-room design replacing pointer-based interval trees: entries are stored in
//! globally sorted L1-cache-sized contiguous vectors (`BLOCK_TARGET = 128`, split at
//! `BLOCK_MAX = 256`), indexed by a flat implicit binary segment tree storing
//! `(min_start, max_end)` per block range. Supports `O(log N + K)` stabbing with
//! zero heap allocations per query and fail-closed capacity bounds.

use easyoffice_formats::EasyOfficeError;

/// Fail-Closed maximum number of intervals tracked by a single `IntervalIndex`.
pub(crate) const MAX_INTERVALS: usize = 1_000_000;

const BLOCK_TARGET: usize = 128;
const BLOCK_MAX: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct IntervalEntry {
    start: u32,
    end: u32,
    id: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlockMeta {
    min_start: u32,
    max_key: IntervalEntry,
    max_end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SegNode {
    min_start: u32,
    max_end: u32,
}

impl SegNode {
    const EMPTY: Self = Self {
        min_start: u32::MAX,
        max_end: 0,
    };
}

/// Sorted contiguous-block interval index supporting `O(log N + K)` stabbing queries.
#[derive(Clone, Debug, Default)]
pub(crate) struct IntervalIndex {
    blocks: Vec<Vec<IntervalEntry>>,
    meta: Vec<BlockMeta>,
    /// Implicit 1-indexed binary segment tree over `meta` (`size = 2 * seg_cap`).
    seg: Vec<SegNode>,
    seg_cap: usize,
    len: usize,
    block_cap_sum: usize,
}

impl IntervalIndex {
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.blocks.capacity() * std::mem::size_of::<Vec<IntervalEntry>>()
            + self.meta.capacity() * std::mem::size_of::<BlockMeta>()
            + self.seg.capacity() * std::mem::size_of::<SegNode>()
            + self.block_cap_sum * std::mem::size_of::<IntervalEntry>()
    }

    #[cfg(test)]
    pub(crate) fn exact_heap_bytes(&self) -> usize {
        let block_bytes: usize = self
            .blocks
            .iter()
            .map(|b| b.capacity() * std::mem::size_of::<IntervalEntry>())
            .sum();
        self.blocks.capacity() * std::mem::size_of::<Vec<IntervalEntry>>()
            + self.meta.capacity() * std::mem::size_of::<BlockMeta>()
            + self.seg.capacity() * std::mem::size_of::<SegNode>()
            + block_bytes
    }

    #[cfg(test)]
    pub(crate) fn force_len_for_test(&mut self, len: usize) {
        self.len = len;
    }

    /// Inserts inclusive `[low, high]` with tag `id`. Fails closed past [`MAX_INTERVALS`].
    pub(crate) fn try_insert(
        &mut self,
        low: u32,
        high: u32,
        id: u32,
    ) -> Result<bool, EasyOfficeError> {
        if low > high {
            return Ok(false);
        }
        if self.len >= MAX_INTERVALS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "구간 색인 한도({MAX_INTERVALS})를 초과했습니다."
            )));
        }
        let entry = IntervalEntry {
            start: low,
            end: high,
            id,
        };
        if self.blocks.is_empty() {
            let b = vec![entry];
            self.block_cap_sum = b.capacity();
            self.blocks.push(b);
            self.meta.push(BlockMeta {
                min_start: low,
                max_key: entry,
                max_end: high,
            });
            self.len = 1;
            self.rebuild_seg();
            return Ok(true);
        }

        let b_idx = self
            .meta
            .partition_point(|m| m.max_key < entry)
            .min(self.blocks.len() - 1);
        let block = &mut self.blocks[b_idx];
        let old_cap = block.capacity();
        match block.binary_search(&entry) {
            Ok(_) => return Ok(false),
            Err(pos) => block.insert(pos, entry),
        }
        self.block_cap_sum = self.block_cap_sum - old_cap + block.capacity();
        self.len += 1;

        if self.blocks[b_idx].len() > BLOCK_MAX {
            let right = self.blocks[b_idx].split_off(BLOCK_TARGET);
            self.block_cap_sum += right.capacity();
            self.meta[b_idx] = compute_meta(&self.blocks[b_idx]);
            let right_meta = compute_meta(&right);
            self.blocks.insert(b_idx + 1, right);
            self.meta.insert(b_idx + 1, right_meta);
            self.rebuild_seg();
        } else {
            self.meta[b_idx] = compute_meta(&self.blocks[b_idx]);
            self.update_seg_leaf(b_idx);
        }
        Ok(true)
    }

    /// Inserts inclusive `[low, high]` with tag `id` (`false` if already present or over cap).
    #[inline]
    pub(crate) fn insert(&mut self, low: u32, high: u32, id: u32) -> bool {
        self.try_insert(low, high, id).unwrap_or(false)
    }

    /// Removes `[low, high]` with tag `id`, returning `true` if present.
    pub(crate) fn remove(&mut self, low: u32, high: u32, id: u32) -> bool {
        if low > high || self.blocks.is_empty() {
            return false;
        }
        let entry = IntervalEntry {
            start: low,
            end: high,
            id,
        };
        let b_idx = self.meta.partition_point(|m| m.max_key < entry);
        if b_idx >= self.blocks.len() {
            return false;
        }
        let Ok(pos) = self.blocks[b_idx].binary_search(&entry) else {
            return false;
        };
        self.blocks[b_idx].remove(pos);
        self.len -= 1;

        if self.len == 0 {
            *self = Self::default();
            return true;
        }

        if self.blocks[b_idx].is_empty() {
            let removed = self.blocks.remove(b_idx);
            self.block_cap_sum = self.block_cap_sum.saturating_sub(removed.capacity());
            self.meta.remove(b_idx);
            self.rebuild_seg();
        } else if b_idx + 1 < self.blocks.len()
            && self.blocks[b_idx].len() + self.blocks[b_idx + 1].len() <= BLOCK_TARGET
        {
            let tail = self.blocks.remove(b_idx + 1);
            self.meta.remove(b_idx + 1);
            let old_left = self.blocks[b_idx].capacity();
            let old_right = tail.capacity();
            self.blocks[b_idx].extend(tail);
            self.block_cap_sum = self
                .block_cap_sum
                .saturating_sub(old_left + old_right)
                .saturating_add(self.blocks[b_idx].capacity());
            self.meta[b_idx] = compute_meta(&self.blocks[b_idx]);
            self.rebuild_seg();
        } else if b_idx > 0
            && self.blocks[b_idx - 1].len() + self.blocks[b_idx].len() <= BLOCK_TARGET
        {
            let tail = self.blocks.remove(b_idx);
            self.meta.remove(b_idx);
            let old_left = self.blocks[b_idx - 1].capacity();
            let old_right = tail.capacity();
            self.blocks[b_idx - 1].extend(tail);
            self.block_cap_sum = self
                .block_cap_sum
                .saturating_sub(old_left + old_right)
                .saturating_add(self.blocks[b_idx - 1].capacity());
            self.meta[b_idx - 1] = compute_meta(&self.blocks[b_idx - 1]);
            self.rebuild_seg();
        } else {
            self.meta[b_idx] = compute_meta(&self.blocks[b_idx]);
            self.update_seg_leaf(b_idx);
        }
        true
    }

    /// Invokes `f(id)` for every stored interval containing `point` (`low <= point <= high`).
    #[inline]
    pub(crate) fn stab(&self, point: u32, mut f: impl FnMut(u32)) {
        let block_count = self.blocks.len();
        if block_count == 0 {
            return;
        }
        if block_count <= 8 {
            for (meta, block) in self.meta.iter().zip(self.blocks.iter()) {
                if meta.min_start > point {
                    break;
                }
                if meta.max_end >= point {
                    scan_block(block, point, &mut f);
                }
            }
            return;
        }

        // Fixed stack: tree depth for MAX_INTERVALS (1M / 64 = 15,625 blocks) is <= 15.
        let mut stack = [(0usize, 0usize); 32];
        let mut sp = 1usize;
        stack[0] = (1, self.seg_cap);
        let cap = self.seg_cap;

        while sp > 0 {
            sp -= 1;
            let (node, span) = stack[sp];
            let sn = self.seg[node];
            if sn.min_start > point || sn.max_end < point {
                continue;
            }
            if node >= cap {
                let b_idx = node - cap;
                if b_idx < block_count {
                    scan_block(&self.blocks[b_idx], point, &mut f);
                }
                continue;
            }
            let half = span >> 1;
            let left = node << 1;
            let right = left | 1;
            // Push right before left so left visits first in ascending order.
            if (right < 2 * cap)
                && (self.seg[right].min_start <= point && self.seg[right].max_end >= point)
            {
                stack[sp] = (right, half);
                sp += 1;
            }
            if self.seg[left].min_start <= point && self.seg[left].max_end >= point {
                stack[sp] = (left, half);
                sp += 1;
            }
        }
    }

    fn update_seg_leaf(&mut self, b_idx: usize) {
        if self.seg_cap == 0 || b_idx >= self.seg_cap {
            self.rebuild_seg();
            return;
        }
        let mut idx = self.seg_cap + b_idx;
        let meta = self.meta[b_idx];
        self.seg[idx] = SegNode {
            min_start: meta.min_start,
            max_end: meta.max_end,
        };
        idx >>= 1;
        while idx >= 1 {
            let l = self.seg[idx << 1];
            let r = self.seg[(idx << 1) | 1];
            self.seg[idx] = SegNode {
                min_start: l.min_start.min(r.min_start),
                max_end: l.max_end.max(r.max_end),
            };
            idx >>= 1;
        }
    }

    fn rebuild_seg(&mut self) {
        let count = self.blocks.len();
        if count == 0 {
            self.seg.clear();
            self.seg_cap = 0;
            return;
        }
        let needed_cap = count.next_power_of_two();
        self.seg_cap = needed_cap;
        self.seg.clear();
        self.seg.resize(needed_cap * 2, SegNode::EMPTY);
        for (i, meta) in self.meta.iter().enumerate() {
            self.seg[needed_cap + i] = SegNode {
                min_start: meta.min_start,
                max_end: meta.max_end,
            };
        }
        for idx in (1..needed_cap).rev() {
            let l = self.seg[idx << 1];
            let r = self.seg[(idx << 1) | 1];
            self.seg[idx] = SegNode {
                min_start: l.min_start.min(r.min_start),
                max_end: l.max_end.max(r.max_end),
            };
        }
    }
}

#[inline]
fn compute_meta(block: &[IntervalEntry]) -> BlockMeta {
    let min_start = block[0].start;
    let max_key = block[block.len() - 1];
    let mut max_end = 0u32;
    for entry in block {
        if entry.end > max_end {
            max_end = entry.end;
        }
    }
    BlockMeta {
        min_start,
        max_key,
        max_end,
    }
}

#[inline]
fn scan_block(block: &[IntervalEntry], point: u32, f: &mut impl FnMut(u32)) {
    let cut = block.partition_point(|e| e.start <= point);
    for entry in &block[..cut] {
        if entry.end >= point {
            f(entry.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_block_interval_matches_linear_scan_oracle() {
        let mut idx = IntervalIndex::default();
        let mut live: Vec<(u32, u32, u32)> = Vec::new();
        let mut rng = 0x9e37_79b9_7f4a_7c15u64;
        for step in 0..4_000u32 {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let op = (rng >> 62) & 3;
            if op == 0 && !live.is_empty() {
                let pick = ((rng >> 32) as usize) % live.len();
                let (lo, hi, id) = live.swap_remove(pick);
                assert!(idx.remove(lo, hi, id));
                assert!(!idx.remove(lo, hi, id));
            } else {
                let a = ((rng >> 32) as u32) % 2_000;
                let b = ((rng >> 16) as u32) % 2_000;
                let lo = a.min(b);
                let hi = a.max(b);
                let id = step;
                assert!(idx.insert(lo, hi, id));
                live.push((lo, hi, id));
            }

            if step % 100 == 0 {
                let q = ((rng >> 8) as u32) % 2_000;
                let mut got = Vec::new();
                idx.stab(q, |id| got.push(id));
                got.sort_unstable();
                let mut expected: Vec<u32> = live
                    .iter()
                    .filter(|&&(lo, hi, _)| lo <= q && q <= hi)
                    .map(|&(_, _, id)| id)
                    .collect();
                expected.sort_unstable();
                assert_eq!(got, expected);
            }
            assert_eq!(idx.heap_bytes(), idx.exact_heap_bytes());
        }

        for (lo, hi, id) in live {
            assert!(idx.remove(lo, hi, id));
            assert_eq!(idx.heap_bytes(), idx.exact_heap_bytes());
        }
        assert!(idx.is_empty());
        assert_eq!(idx.heap_bytes(), 0);
        assert_eq!(idx.exact_heap_bytes(), 0);
    }

    #[test]
    fn seg_prunes_short_blocks_even_with_whole_axis_span_present() {
        let mut idx = IntervalIndex::default();
        // Insert a whole-column range [0, 1_048_575] at block 0, followed by 5,000 tiny intervals.
        assert!(idx.insert(0, 1_048_575, 999_999));
        for i in 1..=5_000u32 {
            assert!(idx.insert(i * 10, i * 10 + 3, i));
        }
        let mut hits = Vec::new();
        idx.stab(45_001, |id| hits.push(id));
        hits.sort_unstable();
        assert_eq!(hits, vec![4_500, 999_999]);

        // Also handles u32::MAX point queries without false leaf visits.
        let mut top_hits = Vec::new();
        assert!(idx.insert(u32::MAX - 5, u32::MAX, 777));
        idx.stab(u32::MAX, |id| top_hits.push(id));
        assert_eq!(top_hits, vec![777]);
    }

    #[test]
    fn duplicate_and_inverted_intervals_and_same_start_split_cleanly() {
        let mut idx = IntervalIndex::default();
        // Inverted range returns false and inserts nothing.
        assert!(!idx.insert(10, 5, 1));
        assert!(idx.is_empty());

        // 1,000 intervals all starting at 0 split cleanly across blocks and remain removable.
        for id in 0..1_000u32 {
            assert!(idx.insert(0, id, id));
        }
        assert!(!idx.insert(0, 500, 500));
        assert_eq!(idx.len(), 1_000);

        let mut at_900 = Vec::new();
        idx.stab(900, |id| at_900.push(id));
        at_900.sort_unstable();
        assert_eq!(at_900, (900..1_000).collect::<Vec<_>>());

        for id in 0..950u32 {
            assert!(idx.remove(0, id, id));
        }
        let mut after_del = Vec::new();
        idx.stab(0, |id| after_del.push(id));
        after_del.sort_unstable();
        assert_eq!(after_del, (950..1_000).collect::<Vec<_>>());
    }

    #[test]
    fn fail_closed_on_interval_capacity_overflow() {
        let mut idx = IntervalIndex {
            len: MAX_INTERVALS,
            ..Default::default()
        };
        let err = idx.try_insert(1, 2, 3).unwrap_err();
        assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
        assert!(!idx.insert(1, 2, 3));
    }
}
