//! Spreadsheet wildcard matcher for OOXML AutoFilter and text criteria.
//!
//! Implements the wildcard grammar specified in ECMA-376 Part 1 §18.18.26 (`*` matches zero or
//! more characters, `?` matches any single character, `~` escapes a following `*`, `?`, or `~`)
//! using a bounded, non-backtracking Glushkov bit-parallel NFA over 256-bit state vectors so
//! adversarial inputs run in strictly linear time relative to the candidate text length.

/// Maximum pattern length in Unicode scalar values permitted by AutoFilter patterns.
pub const MAX_PATTERN_CHARS: usize = 255;

/// Number of `u64` lanes covering boundary indices `0..=MAX_PATTERN_CHARS` (`256` states).
const LANES: usize = 4;

type StateVec = [u64; LANES];

const ZERO_VEC: StateVec = [0; LANES];

/// Case-folds one Unicode scalar value using ASCII branchless-friendly lowering first.
#[inline]
pub(super) fn fold(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

#[inline]
fn set_bit(bits: &mut StateVec, index: usize) {
    bits[index >> 6] |= 1u64 << (index & 63);
}

#[inline]
fn get_bit(bits: &StateVec, index: usize) -> bool {
    (bits[index >> 6] >> (index & 63)) & 1 != 0
}

#[inline]
fn shl1_add_stays(state: StateVec, stay_mask: StateVec, advance_mask: StateVec) -> StateVec {
    let stay0 = state[0] & stay_mask[0];
    let stay1 = state[1] & stay_mask[1];
    let stay2 = state[2] & stay_mask[2];
    let stay3 = state[3] & stay_mask[3];

    let a0 = state[0] & advance_mask[0];
    let a1 = state[1] & advance_mask[1];
    let a2 = state[2] & advance_mask[2];
    let a3 = state[3] & advance_mask[3];

    [
        stay0 | (a0 << 1),
        stay1 | (a1 << 1) | (a0 >> 63),
        stay2 | (a2 << 1) | (a1 >> 63),
        stay3 | (a3 << 1) | (a2 >> 63),
    ]
}

/// Compiled linear-time spreadsheet wildcard pattern (`*`, `?`, `~` escape).
#[derive(Debug, Clone)]
pub struct Wildcard {
    atom_count: usize,
    /// Boundaries (`0..=atom_count`) carrying a Kleene `*` self-loop.
    star_loops: StateVec,
    /// Atom positions (`0..atom_count`) matching any single character (`?`).
    wild_single: StateVec,
    /// Direct lookup table for ASCII character masks.
    ascii_masks: Box<[StateVec; 128]>,
    /// Sorted fallback map for distinct non-ASCII pattern characters.
    unicode_masks: Vec<(char, StateVec)>,
    /// Fast exact-case-folded text when the pattern contains no wildcards.
    literal: Option<String>,
}

impl Wildcard {
    /// Compiles `pattern`, returning `None` if it exceeds [`MAX_PATTERN_CHARS`] characters.
    pub fn new(pattern: &str) -> Option<Self> {
        if pattern.chars().count() > MAX_PATTERN_CHARS {
            return None;
        }

        let mut star_loops = ZERO_VEC;
        let mut wild_single = ZERO_VEC;
        let mut ascii_masks: Box<[StateVec; 128]> = Box::new([ZERO_VEC; 128]);
        let mut unicode_masks: Vec<(char, StateVec)> = Vec::new();
        let mut plain = String::with_capacity(pattern.len());
        let mut has_wildcard = false;
        let mut atom_idx = 0usize;

        let mut chars = pattern.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                if let Some(&next) = chars.peek() {
                    if matches!(next, '*' | '?' | '~') {
                        let escaped = chars.next().unwrap();
                        Self::push_exact(
                            atom_idx,
                            fold(escaped),
                            &mut ascii_masks,
                            &mut unicode_masks,
                            &mut plain,
                            has_wildcard,
                        );
                        atom_idx += 1;
                        continue;
                    }
                }
            }
            match ch {
                '*' => {
                    has_wildcard = true;
                    set_bit(&mut star_loops, atom_idx);
                }
                '?' => {
                    has_wildcard = true;
                    set_bit(&mut wild_single, atom_idx);
                    atom_idx += 1;
                }
                other => {
                    Self::push_exact(
                        atom_idx,
                        fold(other),
                        &mut ascii_masks,
                        &mut unicode_masks,
                        &mut plain,
                        has_wildcard,
                    );
                    atom_idx += 1;
                }
            }
        }

        if !unicode_masks.is_empty() {
            unicode_masks.sort_unstable_by_key(|&(c, _)| c);
        }

        Some(Self {
            atom_count: atom_idx,
            star_loops,
            wild_single,
            ascii_masks,
            unicode_masks,
            literal: (!has_wildcard).then_some(plain),
        })
    }

    #[inline]
    fn push_exact(
        atom_idx: usize,
        folded: char,
        ascii_masks: &mut [StateVec; 128],
        unicode_masks: &mut Vec<(char, StateVec)>,
        plain: &mut String,
        has_wildcard: bool,
    ) {
        if !has_wildcard {
            plain.push(folded);
        }
        if folded.is_ascii() {
            set_bit(&mut ascii_masks[folded as usize], atom_idx);
        } else if let Some((_, bits)) = unicode_masks.iter_mut().find(|(c, _)| *c == folded) {
            set_bit(bits, atom_idx);
        } else {
            let mut bits = ZERO_VEC;
            set_bit(&mut bits, atom_idx);
            unicode_masks.push((folded, bits));
        }
    }

    /// Returns `true` when the pattern has no unescaped `*` or `?` operators.
    #[inline]
    pub fn is_literal(&self) -> bool {
        self.literal.is_some()
    }

    /// Matches the entire `text` (case-insensitively). `scratch` is accepted for caller reuse.
    pub fn is_match(&self, text: &str, _scratch: &mut Vec<char>) -> bool {
        if let Some(exact) = &self.literal {
            return eq_folded(text, exact);
        }
        if self.atom_count < 64 {
            return self.match_single_word(text);
        }
        self.match_multi_word(text)
    }

    #[inline]
    fn mask_for(&self, ch: char) -> StateVec {
        let f = fold(ch);
        let char_mask = if f.is_ascii() {
            self.ascii_masks[f as usize]
        } else if let Ok(pos) = self.unicode_masks.binary_search_by_key(&f, |&(c, _)| c) {
            self.unicode_masks[pos].1
        } else {
            ZERO_VEC
        };
        [
            self.wild_single[0] | char_mask[0],
            self.wild_single[1] | char_mask[1],
            self.wild_single[2] | char_mask[2],
            self.wild_single[3] | char_mask[3],
        ]
    }

    #[inline]
    fn match_single_word(&self, text: &str) -> bool {
        let stars = self.star_loops[0];
        let wilds = self.wild_single[0];
        let accept = 1u64 << self.atom_count;
        let mut state = 1u64;

        if text.is_ascii() {
            for &b in text.as_bytes() {
                let lc = b.to_ascii_lowercase() as usize;
                let advance_mask = wilds | self.ascii_masks[lc][0];
                state = (state & stars) | ((state & advance_mask) << 1);
                if state == 0 {
                    return false;
                }
            }
            return (state & accept) != 0;
        }

        for ch in text.chars() {
            let f = fold(ch);
            let char_mask = if f.is_ascii() {
                self.ascii_masks[f as usize][0]
            } else if let Ok(pos) = self.unicode_masks.binary_search_by_key(&f, |&(c, _)| c) {
                self.unicode_masks[pos].1[0]
            } else {
                0
            };
            state = (state & stars) | ((state & (wilds | char_mask)) << 1);
            if state == 0 {
                return false;
            }
        }
        (state & accept) != 0
    }

    fn match_multi_word(&self, text: &str) -> bool {
        let mut state = [1u64, 0, 0, 0];
        for ch in text.chars() {
            let adv = self.mask_for(ch);
            state = shl1_add_stays(state, self.star_loops, adv);
            if state == ZERO_VEC {
                return false;
            }
        }
        get_bit(&state, self.atom_count)
    }
}

#[inline]
fn eq_folded(text: &str, exact_folded: &str) -> bool {
    if text.is_ascii() && exact_folded.is_ascii() {
        return text.eq_ignore_ascii_case(exact_folded);
    }
    let mut t_chars = text.chars();
    let mut e_chars = exact_folded.chars();
    loop {
        match (t_chars.next(), e_chars.next()) {
            (None, None) => return true,
            (Some(tc), Some(ec)) => {
                if fold(tc) != ec {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, text: &str) -> bool {
        Wildcard::new(pattern)
            .unwrap()
            .is_match(text, &mut Vec::new())
    }

    #[test]
    fn stars_question_marks_and_escapes() {
        assert!(matches("", ""));
        assert!(!matches("", "x"));
        assert!(matches("*", ""));
        assert!(matches("*", "anything"));
        assert!(matches("a*b", "ab"));
        assert!(matches("a*b", "axxxxb"));
        assert!(!matches("a*b", "abc"));
        assert!(matches("a?c", "aBc"));
        assert!(!matches("a?c", "ac"));
        assert!(matches("a~*b", "a*b"));
        assert!(!matches("a~*b", "axb"));
        assert!(matches("a~?b", "a?b"));
        assert!(!matches("a~?b", "axb"));
        assert!(matches("a~~b", "a~b"));
        assert!(matches("한?*", "한글테스트"));
        assert!(matches("~x", "~x"));
        assert!(matches("abc~", "abc~"));
    }

    #[test]
    fn pattern_length_enforces_bound_and_handles_full_width() {
        assert!(Wildcard::new(&"a".repeat(MAX_PATTERN_CHARS + 1)).is_none());
        let edge = "a".repeat(MAX_PATTERN_CHARS);
        let wc = Wildcard::new(&edge).unwrap();
        assert!(wc.is_literal());
        assert!(wc.is_match(&"A".repeat(MAX_PATTERN_CHARS), &mut Vec::new()));

        let star_edge = format!("*{}*", "b".repeat(MAX_PATTERN_CHARS - 2));
        let wc2 = Wildcard::new(&star_edge).unwrap();
        assert!(!wc2.is_literal());
        assert!(wc2.is_match(
            &format!("xx{}yy", "B".repeat(MAX_PATTERN_CHARS - 2)),
            &mut Vec::new()
        ));
    }

    #[test]
    fn agrees_with_coercion_criteria_matcher_on_short_inputs() {
        let pats = [
            "", "*", "?", "a", "a*", "*a", "a*b", "a?b", "~*", "~?", "~~", "*a*b*",
        ];
        let texts = ["", "a", "A", "b", "ab", "axb", "ba", "*", "?", "~", "aabbb"];
        for p in pats {
            let wc = Wildcard::new(p).unwrap();
            for t in texts {
                assert_eq!(
                    wc.is_match(t, &mut Vec::new()),
                    crate::coercion::wildcard_match(t, p),
                    "pattern={p:?}, text={t:?}"
                );
            }
        }
    }

    #[test]
    fn hostile_alternating_stars_complete_in_linear_time() {
        let pat = format!("{}c", "*a".repeat(60));
        let text = "a".repeat(20_000);
        let wc = Wildcard::new(&pat).unwrap();
        assert!(!wc.is_match(&text, &mut Vec::new()));
    }
}
