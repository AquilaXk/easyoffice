//! Two-level hierarchical bitset for dense/sparse recalculation vertex IDs.
//!
//! Clean-room implementation using 4096-bit leaf blocks (`[u64; 64]`), per-block
//! non-empty word masks, and an L1 block-presence summary word vector. Sparse
//! iteration and `clear()` visit only populated blocks and non-zero words via
//! `trailing_zeros()`, performing zero per-query heap allocations.

use easyoffice_formats::EasyOfficeError;

/// Fail-Closed upper bound on a single vertex identifier (`1 << 22` = 4,194,304).
pub(crate) const MAX_VERTEX_ID: u32 = 1 << 22;

const BITS_PER_WORD: usize = 64;
const WORDS_PER_BLOCK: usize = 64;
const BITS_PER_BLOCK: usize = BITS_PER_WORD * WORDS_PER_BLOCK; // 4096
const BLOCK_SHIFT: u32 = 12;
const WORD_SHIFT: u32 = 6;
const WORD_INDEX_MASK: usize = WORDS_PER_BLOCK - 1;
const BIT_INDEX_MASK: u32 = 63;

/// Two-level hierarchical bitset (`summary` -> `block_masks` + `[u64; 64]` leaf blocks).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IdSet {
    summary: Vec<u64>,
    block_masks: Vec<u64>,
    blocks: Vec<[u64; WORDS_PER_BLOCK]>,
    len: usize,
}

impl IdSet {
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub(crate) fn heap_bytes(&self) -> usize {
        self.summary.capacity() * std::mem::size_of::<u64>()
            + self.block_masks.capacity() * std::mem::size_of::<u64>()
            + self.blocks.capacity() * std::mem::size_of::<[u64; WORDS_PER_BLOCK]>()
    }

    /// Releases backing allocations when empty (used after full graph teardown).
    #[inline]
    pub(crate) fn release_if_empty(&mut self) {
        if self.len == 0 {
            self.summary = Vec::new();
            self.block_masks = Vec::new();
            self.blocks = Vec::new();
        }
    }

    #[inline]
    pub(crate) fn contains(&self, id: u32) -> bool {
        if id >= MAX_VERTEX_ID {
            return false;
        }
        let block_idx = (id >> BLOCK_SHIFT) as usize;
        if block_idx >= self.blocks.len() {
            return false;
        }
        let word_idx = ((id >> WORD_SHIFT) as usize) & WORD_INDEX_MASK;
        let bit = 1u64 << (id & BIT_INDEX_MASK);
        (self.blocks[block_idx][word_idx] & bit) != 0
    }

    /// Inserts `id`, failing closed if `id >= MAX_VERTEX_ID`.
    #[inline]
    pub(crate) fn try_insert(&mut self, id: u32) -> Result<bool, EasyOfficeError> {
        if id >= MAX_VERTEX_ID {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "정점 ID({id})가 허용 상한({MAX_VERTEX_ID})을 초과했습니다."
            )));
        }
        let block_idx = (id >> BLOCK_SHIFT) as usize;
        if block_idx >= self.blocks.len() {
            let needed_blocks = block_idx + 1;
            self.blocks.resize(needed_blocks, [0u64; WORDS_PER_BLOCK]);
            self.block_masks.resize(needed_blocks, 0u64);
            let needed_summary = (block_idx >> 6) + 1;
            if needed_summary > self.summary.len() {
                self.summary.resize(needed_summary, 0u64);
            }
        }
        let word_idx = ((id >> WORD_SHIFT) as usize) & WORD_INDEX_MASK;
        let bit = 1u64 << (id & BIT_INDEX_MASK);
        let word = &mut self.blocks[block_idx][word_idx];
        if (*word & bit) != 0 {
            return Ok(false);
        }
        *word |= bit;
        self.block_masks[block_idx] |= 1u64 << word_idx;
        self.summary[block_idx >> 6] |= 1u64 << (block_idx & 63);
        self.len += 1;
        Ok(true)
    }

    /// Inserts `id` within capacity, returning `false` if already present or out of bounds.
    #[inline]
    pub(crate) fn insert(&mut self, id: u32) -> bool {
        self.try_insert(id).unwrap_or(false)
    }

    #[inline]
    pub(crate) fn remove(&mut self, id: u32) -> bool {
        if id >= MAX_VERTEX_ID {
            return false;
        }
        let block_idx = (id >> BLOCK_SHIFT) as usize;
        if block_idx >= self.blocks.len() {
            return false;
        }
        let word_idx = ((id >> WORD_SHIFT) as usize) & WORD_INDEX_MASK;
        let bit = 1u64 << (id & BIT_INDEX_MASK);
        let word = &mut self.blocks[block_idx][word_idx];
        if (*word & bit) == 0 {
            return false;
        }
        *word &= !bit;
        if *word == 0 {
            let mask = &mut self.block_masks[block_idx];
            *mask &= !(1u64 << word_idx);
            if *mask == 0 {
                self.summary[block_idx >> 6] &= !(1u64 << (block_idx & 63));
            }
        }
        self.len -= 1;
        true
    }

    /// Clears all set bits in O(active_words) without shrinking capacity.
    #[inline]
    pub(crate) fn clear(&mut self) {
        if self.len == 0 {
            return;
        }
        for (sum_idx, sum_word) in self.summary.iter_mut().enumerate() {
            let mut active_blocks = *sum_word;
            if active_blocks == 0 {
                continue;
            }
            *sum_word = 0;
            let block_base = sum_idx << 6;
            while active_blocks != 0 {
                let b_bit = active_blocks.trailing_zeros() as usize;
                active_blocks &= active_blocks - 1;
                let block_idx = block_base + b_bit;
                let mut active_words = self.block_masks[block_idx];
                self.block_masks[block_idx] = 0;
                let block = &mut self.blocks[block_idx];
                while active_words != 0 {
                    let w_bit = active_words.trailing_zeros() as usize;
                    active_words &= active_words - 1;
                    block[w_bit] = 0;
                }
            }
        }
        self.len = 0;
    }

    /// Visits every ID present in ascending order using L1/L0 `trailing_zeros()`.
    #[inline]
    pub(crate) fn for_each(&self, mut f: impl FnMut(u32)) {
        if self.len == 0 {
            return;
        }
        for (sum_idx, &sum_word) in self.summary.iter().enumerate() {
            let mut active_blocks = sum_word;
            if active_blocks == 0 {
                continue;
            }
            let block_base = sum_idx << 6;
            while active_blocks != 0 {
                let b_bit = active_blocks.trailing_zeros() as usize;
                active_blocks &= active_blocks - 1;
                let block_idx = block_base + b_bit;
                let block_bit_base = (block_idx * BITS_PER_BLOCK) as u32;
                let mut active_words = self.block_masks[block_idx];
                let block = &self.blocks[block_idx];
                while active_words != 0 {
                    let w_bit = active_words.trailing_zeros() as usize;
                    active_words &= active_words - 1;
                    let word_bit_base = block_bit_base + ((w_bit * BITS_PER_WORD) as u32);
                    let mut word = block[w_bit];
                    while word != 0 {
                        let bit = word.trailing_zeros();
                        word &= word - 1;
                        f(word_bit_base + bit);
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn to_vec(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.len);
        self.for_each(|id| out.push(id));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_cross_block_insert_remove_iterate_and_clear() {
        let mut set = IdSet::default();
        assert!(set.is_empty());
        let samples = [0, 63, 64, 4095, 4096, 4097, 262_143, 262_144, 1_000_005];
        for &id in &samples {
            assert!(set.insert(id));
            assert!(!set.insert(id));
            assert!(set.contains(id));
        }
        assert_eq!(set.len(), samples.len());
        assert_eq!(set.to_vec(), samples);

        assert!(set.remove(4096));
        assert!(!set.remove(4096));
        assert!(!set.contains(4096));
        assert!(set.remove(262_144));
        assert_eq!(
            set.to_vec(),
            vec![0, 63, 64, 4095, 4097, 262_143, 1_000_005]
        );

        set.clear();
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
        assert!(set.to_vec().is_empty());
        assert!(!set.contains(1_000_005));

        set.release_if_empty();
        assert_eq!(set.heap_bytes(), 0);
    }

    #[test]
    fn fail_closed_on_vertex_id_over_budget() {
        let mut set = IdSet::default();
        assert!(set.try_insert(MAX_VERTEX_ID - 1).is_ok());
        assert!(set.contains(MAX_VERTEX_ID - 1));

        let err = set.try_insert(MAX_VERTEX_ID).unwrap_err();
        assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
        assert!(!set.contains(MAX_VERTEX_ID));
        assert!(!set.insert(u32::MAX));
        assert_eq!(set.len(), 1);
    }

    #[test]
    fn matches_std_btreeset_under_pseudo_random_ops() {
        use std::collections::BTreeSet;
        let mut set = IdSet::default();
        let mut oracle = BTreeSet::new();
        let mut state: u64 = 0x517c_c1b7_2722_0a95;
        for step in 0..5_000u32 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let id = ((state >> 32) as u32) % 600_000;
            if (state & 3) == 0 {
                assert_eq!(set.remove(id), oracle.remove(&id));
            } else {
                assert_eq!(set.insert(id), oracle.insert(id));
            }
            if step % 500 == 0 {
                let got = set.to_vec();
                let exp: Vec<u32> = oracle.iter().copied().collect();
                assert_eq!(got, exp);
            }
        }
        assert_eq!(set.to_vec(), oracle.into_iter().collect::<Vec<_>>());
    }
}
