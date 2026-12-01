//! Column-level OOXML AutoFilter predicate compilation and evaluation.
//!
//! Implements ECMA-376 Part 1 §18.3.2.2 (`customFilter` / `customFilters`), §18.3.2.4
//! (`colorFilter`), §18.3.2.5 (`dynamicFilter`), §18.3.2.6 (`filters`), and §18.3.2.10
//! (`top10`) column criteria cleanly from the specification.

use super::cell_aux::{CellAux, NO_COLOR};
use super::dates::DateKeys;
use super::dynamic::{utc_today, DynamicPlan};
use super::wildcard::Wildcard;
use easyoffice_formats::{CustomCondition, CustomOp, FilterCriteria};
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

/// Fast FNV/FX multiplicative 64-bit string hasher for AutoFilter value sets.
#[derive(Default)]
pub(super) struct TextHasher(u64);

impl Hasher for TextHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const SEED_MUL: u64 = 0x517C_C1B7_2722_0A95;
        let mut h = self.0;
        let mut rest = bytes;
        while rest.len() >= 8 {
            let w = u64::from_le_bytes(rest[..8].try_into().unwrap());
            h = (h.rotate_left(5) ^ w).wrapping_mul(SEED_MUL);
            rest = &rest[8..];
        }
        for &b in rest {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(SEED_MUL);
        }
        self.0 = (h ^ bytes.len() as u64).wrapping_mul(SEED_MUL);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

pub(super) type TextSet = HashSet<Box<str>, BuildHasherDefault<TextHasher>>;

/// Parses a displayed cell string as a finite numeric value (`-0.0` normalized to `+0.0`).
#[inline]
pub fn number_of(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val = trimmed.parse::<f64>().ok()?;
    if !val.is_finite() {
        return None;
    }
    Some(if val == 0.0 { 0.0 } else { val })
}

#[derive(Clone, Copy)]
enum RelOp {
    Eq,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone)]
enum CustomPredicate {
    Never,
    NonBlank,
    BlankOnly,
    NumRel(RelOp, f64),
    NumNe(f64),
    WildMatch {
        negated: bool,
        matcher: Wildcard,
        numeric_eq: Option<f64>,
    },
}

impl CustomPredicate {
    fn compile(cond: &CustomCondition) -> Option<Self> {
        match cond.op {
            Some(CustomOp::NotEqual) => {
                if cond.text == " " {
                    return Some(Self::NonBlank);
                }
                if let Some(n) = number_of(&cond.text) {
                    return Some(Self::NumNe(n));
                }
                let matcher = Wildcard::new(&cond.text)?;
                Some(Self::WildMatch {
                    negated: true,
                    matcher,
                    numeric_eq: None,
                })
            }
            Some(op) => {
                let rel = match op {
                    CustomOp::Equal => RelOp::Eq,
                    CustomOp::LessThan => RelOp::Lt,
                    CustomOp::LessThanOrEqual => RelOp::Le,
                    CustomOp::GreaterThan => RelOp::Gt,
                    CustomOp::GreaterThanOrEqual => RelOp::Ge,
                    CustomOp::NotEqual => unreachable!(),
                };
                Some(match number_of(&cond.text) {
                    Some(n) => Self::NumRel(rel, n),
                    None => Self::Never,
                })
            }
            None => {
                if cond.text.is_empty() {
                    return Some(Self::BlankOnly);
                }
                let matcher = Wildcard::new(&cond.text)?;
                let numeric_eq = if matcher.is_literal() {
                    number_of(&cond.text)
                } else {
                    None
                };
                Some(Self::WildMatch {
                    negated: false,
                    matcher,
                    numeric_eq,
                })
            }
        }
    }

    #[inline]
    fn matches(&self, text: &str, scratch: &mut Vec<char>) -> bool {
        match self {
            Self::Never => false,
            Self::NonBlank => !text.is_empty(),
            Self::BlankOnly => text.is_empty(),
            Self::NumRel(op, rhs) => {
                let Some(lhs) = number_of(text) else {
                    return false;
                };
                match op {
                    RelOp::Eq => lhs == *rhs,
                    RelOp::Lt => lhs < *rhs,
                    RelOp::Le => lhs <= *rhs,
                    RelOp::Gt => lhs > *rhs,
                    RelOp::Ge => lhs >= *rhs,
                }
            }
            Self::NumNe(rhs) => number_of(text) != Some(*rhs),
            Self::WildMatch {
                negated,
                matcher,
                numeric_eq,
            } => {
                if *negated {
                    text.is_empty() || !matcher.is_match(text, scratch)
                } else {
                    !text.is_empty()
                        && (matcher.is_match(text, scratch)
                            || numeric_eq.is_some_and(|rhs| number_of(text) == Some(rhs)))
                }
            }
        }
    }
}

struct CustomPlan {
    and: bool,
    first: CustomPredicate,
    second: Option<CustomPredicate>,
}

enum Plan {
    Values {
        exact: TextSet,
        blank: bool,
        dates: DateKeys,
    },
    Custom(Box<CustomPlan>),
    Color {
        font: bool,
        color: u32,
    },
    Dynamic(DynamicPlan),
    Statistic,
}

/// Pre-compiled per-column AutoFilter matcher.
pub struct ColumnMatcher(Plan);

impl ColumnMatcher {
    /// Compiles `criteria` using the current UTC calendar date for dynamic date filters.
    pub fn compile(criteria: &FilterCriteria) -> Option<Self> {
        Self::compile_at(criteria, utc_today())
    }

    /// Compiles `criteria` relative to explicit date serial `today`.
    pub fn compile_at(criteria: &FilterCriteria, today: i64) -> Option<Self> {
        let plan = match criteria {
            FilterCriteria::Values {
                blank,
                values,
                dates,
            } => {
                let mut exact = TextSet::with_capacity_and_hasher(values.len(), Default::default());
                for v in values {
                    exact.insert(v.as_str().into());
                }
                Plan::Values {
                    exact,
                    blank: *blank,
                    dates: DateKeys::new(dates),
                }
            }
            FilterCriteria::Custom { and, first, second } => Plan::Custom(Box::new(CustomPlan {
                and: *and,
                first: CustomPredicate::compile(first)?,
                second: match second {
                    Some(c) => Some(CustomPredicate::compile(c)?),
                    None => None,
                },
            })),
            FilterCriteria::Color { font, color } => Plan::Color {
                font: *font,
                color: color.unwrap_or(NO_COLOR),
            },
            FilterCriteria::DynamicDate(kind) => Plan::Dynamic(DynamicPlan::compile(*kind, today)),
            FilterCriteria::Top { .. } | FilterCriteria::Average { .. } => Plan::Statistic,
        };
        Some(Self(plan))
    }

    /// Returns `true` when this matcher evaluates a column-wide statistical predicate (`top10` /
    /// `aboveAverage`) handled by [`super::stats`].
    #[inline]
    pub const fn is_statistic(&self) -> bool {
        matches!(self.0, Plan::Statistic)
    }

    /// Evaluates plain text matching without auxiliary date/color cell metadata.
    #[inline]
    pub fn accepts(&self, text: &str, scratch: &mut Vec<char>) -> bool {
        self.accepts_at(0, text, &CellAux::default(), scratch)
    }

    /// Evaluates cell row `row_idx` using both displayed `text` and auxiliary cell metadata.
    #[inline]
    pub fn accepts_at(
        &self,
        row_idx: usize,
        text: &str,
        aux: &CellAux,
        scratch: &mut Vec<char>,
    ) -> bool {
        match &self.0 {
            Plan::Values {
                exact,
                blank,
                dates,
            } => {
                if text.is_empty() {
                    *blank
                } else {
                    exact.contains(text) || aux.date(row_idx).is_some_and(|d| dates.covers(d))
                }
            }
            Plan::Custom(custom) => {
                let lhs = custom.first.matches(text, scratch);
                match &custom.second {
                    None => lhs,
                    Some(rhs) if custom.and => lhs && rhs.matches(text, scratch),
                    Some(rhs) => lhs || rhs.matches(text, scratch),
                }
            }
            Plan::Color { font, color } => {
                if !aux.has_color(*font) {
                    true
                } else {
                    aux.color(*font, row_idx) == *color
                }
            }
            Plan::Dynamic(plan) => aux.date(row_idx).is_some_and(|d| plan.accepts(d)),
            Plan::Statistic => true,
        }
    }
}
