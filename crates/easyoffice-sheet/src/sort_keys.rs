//! Spreadsheet sort key collation and multi-key stable ordering.
//!
//! Designed cleanly from standard spreadsheet sorting semantics (ECMA-376 Part 1 §18.3.1.92
//! `sortState` / `sortCondition` and OpenFormula collation expectations):
//! 1. Numbers precede text in ascending order (and follow text in descending order).
//! 2. Blank cells always trail all non-blank entries in both ascending and descending directions.
//! 3. Text comparison ignores case unless `case_sensitive` is enabled, ignores ASCII hyphens (`-`)
//!    and apostrophes (`'`), and uses exact UTF-8/Unicode lowercase-before-uppercase tie-breaking
//!    when case sensitivity is enabled.
//! 4. Ties preserve input row order (stable sort over row indices).

use std::cmp::Ordering;

/// Maximum number of sort keys supported in a single sort operation.
pub const MAX_SORT_KEYS: usize = 64;

/// Compact per-byte ASCII collation lookup:
/// `0` means skip (`'-'` and `'\''`), otherwise stores the ASCII-lowercased byte.
const ASCII_FOLD_LUT: [u8; 128] = {
    let mut table = [0u8; 128];
    let mut b = 0usize;
    while b < 128 {
        table[b] = if b == b'-' as usize || b == b'\'' as usize {
            0
        } else if b >= b'A' as usize && b <= b'Z' as usize {
            (b as u8) + 32
        } else {
            b as u8
        };
        b += 1;
    }
    table
};

#[derive(Clone, Copy)]
enum CellKey {
    Blank,
    Numeric(f64),
    TextSpan {
        fold_off: u32,
        fold_len: u32,
        raw_off: u32,
        raw_len: u32,
    },
}

/// Pre-encoded column of sort keys with arena-backed normalized and optional raw text.
///
/// Stores both case-folded collation keys and (when `case_sensitive` is set) raw source strings in
/// contiguous byte arenas so large multi-thousand-row sorts avoid per-cell heap allocations.
pub struct SortColumn {
    ascending: bool,
    case_sensitive: bool,
    keys: Vec<CellKey>,
    fold_arena: String,
    raw_arena: String,
}

#[inline]
fn fold_collation_into(out: &mut String, text: &str) {
    if text.is_ascii() {
        out.reserve(text.len());
        let mut buf = [0u8; 64];
        let mut n = 0usize;
        for &b in text.as_bytes() {
            let mapped = ASCII_FOLD_LUT[b as usize];
            if mapped != 0 {
                buf[n] = mapped;
                n += 1;
                if n == buf.len() {
                    // SAFETY: `mapped` is strictly ASCII (< 128).
                    out.push_str(std::str::from_utf8(&buf[..n]).unwrap_or_default());
                    n = 0;
                }
            }
        }
        if n > 0 {
            out.push_str(std::str::from_utf8(&buf[..n]).unwrap_or_default());
        }
        return;
    }

    for ch in text.chars() {
        if ch == '-' || ch == '\'' {
            continue;
        }
        if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
}

#[inline]
fn arena_slice(arena: &str, off: u32, len: u32) -> &str {
    let start = off as usize;
    let end = start + len as usize;
    &arena[start..end]
}

#[inline]
fn span_of(arena: &str, start: usize) -> (u32, u32) {
    let off = u32::try_from(start).unwrap_or(u32::MAX);
    let len = u32::try_from(arena.len().saturating_sub(start)).unwrap_or(u32::MAX);
    (off, len)
}

#[inline]
fn compare_case_tiebreak(a: &str, b: &str) -> Ordering {
    for (ca, cb) in a.chars().zip(b.chars()) {
        if ca != cb {
            return match (ca.is_lowercase(), cb.is_lowercase()) {
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                _ => ca.cmp(&cb),
            };
        }
    }
    a.len().cmp(&b.len())
}

impl SortColumn {
    /// Creates an empty sort column pre-sized for `capacity` rows.
    pub fn new(ascending: bool, case_sensitive: bool, capacity: usize) -> Self {
        Self {
            ascending,
            case_sensitive,
            keys: Vec::with_capacity(capacity),
            fold_arena: String::with_capacity(capacity.saturating_mul(8)),
            raw_arena: String::with_capacity(if case_sensitive {
                capacity.saturating_mul(8)
            } else {
                0
            }),
        }
    }

    /// Appends a blank cell key.
    pub fn push_empty(&mut self) {
        self.keys.push(CellKey::Blank);
    }

    /// Appends a finite numeric key (canonicalizing `-0.0` to `+0.0`); non-finite numbers sort
    /// alongside blanks to fail closed against NaN ordering hazards.
    pub fn push_number(&mut self, value: f64) {
        if !value.is_finite() {
            self.keys.push(CellKey::Blank);
            return;
        }
        let canonical = if value == 0.0 { 0.0 } else { value };
        self.keys.push(CellKey::Numeric(canonical));
    }

    /// Appends a text cell key; an empty string is treated as blank so trailing-blank semantics
    /// hold uniformly across `""` and empty cells.
    pub fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            self.keys.push(CellKey::Blank);
            return;
        }
        let fold_start = self.fold_arena.len();
        fold_collation_into(&mut self.fold_arena, text);
        let (fold_off, fold_len) = span_of(&self.fold_arena, fold_start);

        let (raw_off, raw_len) = if self.case_sensitive {
            let raw_start = self.raw_arena.len();
            self.raw_arena.push_str(text);
            span_of(&self.raw_arena, raw_start)
        } else {
            (0, 0)
        };

        self.keys.push(CellKey::TextSpan {
            fold_off,
            fold_len,
            raw_off,
            raw_len,
        });
    }

    /// Number of rows stored in this column.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Returns `true` when this column holds zero rows.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    #[inline]
    fn orient(&self, ord: Ordering) -> Ordering {
        if self.ascending {
            ord
        } else {
            ord.reverse()
        }
    }

    #[inline]
    fn compare_rows(&self, a: u32, b: u32) -> Ordering {
        match (self.keys[a as usize], self.keys[b as usize]) {
            (CellKey::Blank, CellKey::Blank) => Ordering::Equal,
            // Blank entries sort last in both ascending and descending mode.
            (CellKey::Blank, _) => Ordering::Greater,
            (_, CellKey::Blank) => Ordering::Less,
            (CellKey::Numeric(lhs), CellKey::Numeric(rhs)) => self.orient(lhs.total_cmp(&rhs)),
            (CellKey::Numeric(_), CellKey::TextSpan { .. }) => self.orient(Ordering::Less),
            (CellKey::TextSpan { .. }, CellKey::Numeric(_)) => self.orient(Ordering::Greater),
            (
                CellKey::TextSpan {
                    fold_off: fo1,
                    fold_len: fl1,
                    raw_off: ro1,
                    raw_len: rl1,
                },
                CellKey::TextSpan {
                    fold_off: fo2,
                    fold_len: fl2,
                    raw_off: ro2,
                    raw_len: rl2,
                },
            ) => {
                let primary = arena_slice(&self.fold_arena, fo1, fl1).cmp(arena_slice(
                    &self.fold_arena,
                    fo2,
                    fl2,
                ));
                let ord = if primary != Ordering::Equal || !self.case_sensitive {
                    primary
                } else {
                    compare_case_tiebreak(
                        arena_slice(&self.raw_arena, ro1, rl1),
                        arena_slice(&self.raw_arena, ro2, rl2),
                    )
                };
                self.orient(ord)
            }
        }
    }
}

/// Computes the stable permutation of row indices `0..rows` sorted lexicographically across
/// `columns` (capped to [`MAX_SORT_KEYS`]).
///
/// The output `order[dst] = src` places original row `src` at sorted destination `dst`.
pub fn sort_order(columns: &[SortColumn]) -> Vec<u32> {
    let rows = columns.iter().map(SortColumn::len).min().unwrap_or(0);
    if rows == 0 {
        return Vec::new();
    }
    debug_assert!(columns.iter().all(|c| c.len() == rows));
    if !columns.iter().all(|c| c.len() == rows) {
        return (0..u32::try_from(rows).unwrap_or(u32::MAX)).collect();
    }
    let key_slice = if columns.len() > MAX_SORT_KEYS {
        &columns[..MAX_SORT_KEYS]
    } else {
        columns
    };
    let mut order: Vec<u32> = (0..u32::try_from(rows).unwrap_or(u32::MAX)).collect();
    match key_slice {
        [] => {}
        [single] => order.sort_by(|&lhs, &rhs| single.compare_rows(lhs, rhs)),
        multi => order.sort_by(|&lhs, &rhs| {
            for col in multi {
                let ord = col.compare_rows(lhs, rhs);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            Ordering::Equal
        }),
    }
    order
}

#[cfg(test)]
#[path = "sort_keys_tests.rs"]
mod tests;
