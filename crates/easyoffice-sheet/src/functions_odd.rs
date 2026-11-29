//! Odd-period bond functions: `ODDFPRICE`, `ODDFYIELD`, `ODDLPRICE`, `ODDLYIELD` (PD-201, PD-323).
//!
//! Reference implementation: `packages/engine-formula/src/functions/financial/{oddfprice,oddfyield,
//! oddlprice,oddlyield}/index.ts` and `src/basics/financial.ts` of the Univer formula engine, commit
//! `5a06a7842c8e13fa0646d0733dc3662cf4b330b9`, Apache-2.0, Copyright 2023-present DreamNum Co., Ltd.;
//! `coup_number` and `compute_oddfprice` (`base/src/functions/financial/financial_bonds.rs` lines
//! 476-616) of IronCalc, commit `f93662006b8fb1c401dc870bbda26c5d60ac6037`, MIT OR Apache-2.0,
//! Copyright 2023 EqualTo GmbH, Copyright 2023-present IronCalc contributors, Copyright 2026-present
//! IronCalc GmbH. See `THIRD_PARTY_NOTICES.md`.
//!
//! Odd-first (`ODDFPRICE`, `ODDFYIELD`) and odd-last (`ODDLPRICE`, `ODDLYIELD`) stub-period
//! pricing and yield equations are implemented cleanly from SIA Standard Securities Calculation
//! Methods and OASIS OpenFormula 1.3 §6.12, using `shift_months_eom_checked` /
//! `shift_months_raw` and `functions_fin_solver::solve_rate_by_guess`. Every coupon walk is
//! bounded by `check_coupon_span` and [`MAX_COUPON_PERIODS`].

use crate::functions_coupon::{
    check_coupon_span, check_frequency_basis, coupon_days, coupon_schedule, days_by_basis,
    is_sheet_month_end, month_parts, shift_months_eom_checked, shift_months_raw,
    MAX_COUPON_PERIODS,
};
use crate::functions_fin_args::ArgRule;
use crate::functions_fin_solver::solve_rate_by_guess;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type Fallible<T> = Result<T, FormulaError>;

/// Days from `start` to `end`, 0 unless `start` is before `end`.
fn positive_days(start: i64, end: i64, basis: i64) -> f64 {
    if start < end {
        days_by_basis(start, end, basis).0
    } else {
        0.0
    }
}

/// Whole quasi-coupon periods strictly between `settlement` and `first_coupon`.
fn whole_coupon_periods(first_coupon: i64, settlement: i64, months: i64) -> Fallible<f64> {
    let first_eom = is_sheet_month_end(first_coupon);
    let (_, month, day, month_len) = month_parts(first_coupon);
    let snap_eom = if !first_eom && month != 2 && day > 28 && day < month_len {
        is_sheet_month_end(settlement)
    } else {
        first_eom
    };
    let start_date = shift_months_eom_checked(settlement, 0, snap_eom)?;
    let mut coupons = if settlement < start_date { 1.0 } else { 0.0 };
    let mut front = shift_months_eom_checked(start_date, months, snap_eom)?;
    let mut steps = 0_i64;
    while front < first_coupon {
        steps += 1;
        if steps > MAX_COUPON_PERIODS + 2 {
            return Err(FormulaError::Num);
        }
        coupons += 1.0;
        front = shift_months_eom_checked(front, months, snap_eom)?;
    }
    Ok(coupons)
}

/// SIA odd-first-period bond cash-flow summary (`g = 1 + yield / frequency`):
/// `price = redemption / g^redeem_exp + coupon * first_weight / g^first_exp`
/// `      + sum(k = 1..=tail_count) coupon / g^(k + tail_offset) - coupon * accrued_frac`.
struct OddFirstSchedule {
    coupon: f64,
    redemption: f64,
    frequency: f64,
    redeem_exp: f64,
    first_weight: f64,
    first_exp: f64,
    tail_count: i64,
    tail_offset: f64,
    accrued_frac: f64,
}

/// Inputs for constructing an [`OddFirstSchedule`].
struct OddFirstParams {
    settlement: i64,
    maturity: i64,
    issue: i64,
    first: i64,
    rate: f64,
    redemption: f64,
    frequency: i64,
    basis: i64,
}

impl OddFirstSchedule {
    fn from_params(params: &OddFirstParams) -> Fallible<Self> {
        let OddFirstParams {
            settlement,
            maturity,
            issue,
            first,
            rate,
            redemption,
            frequency,
            basis,
        } = *params;
        let f = frequency as f64;
        let coupon = 100.0 * rate / f;
        let dfc = positive_days(issue, first, basis);
        let e = coupon_days(settlement, first, frequency, basis)?;
        let to_first = coupon_schedule(settlement, first, frequency)?;
        if dfc < e {
            let n = coupon_schedule(settlement, maturity, frequency)?.count;
            let rem_frac = positive_days(settlement, first, basis) / e;
            return Ok(Self {
                coupon,
                redemption,
                frequency: f,
                redeem_exp: n as f64 - 1.0 + rem_frac,
                first_weight: dfc / e,
                first_exp: rem_frac,
                tail_count: n - 1,
                tail_offset: rem_frac,
                accrued_frac: positive_days(issue, settlement, basis) / e,
            });
        }
        let tail_sched = coupon_schedule(first, maturity, frequency)?;
        if tail_sched.previous < 0 {
            return Err(FormulaError::Num);
        }
        let n = tail_sched.count;
        let nq = whole_coupon_periods(first, settlement, 12 / frequency)?;
        let dsc = if basis == 2 || basis == 3 {
            positive_days(settlement, to_first.next, basis)
        } else {
            if to_first.previous < 0 {
                return Err(FormulaError::Num);
            }
            e - days_by_basis(to_first.previous, settlement, basis).0
        };
        let rem_frac = dsc / e;
        let mut cur_end = first;
        let (mut dc_sum, mut acc_sum) = (0.0, 0.0);
        let lead_sched = coupon_schedule(issue, first, frequency)?;
        if lead_sched.previous < 0 {
            return Err(FormulaError::Num);
        }
        for idx in (1..=lead_sched.count).rev() {
            let cur_start = shift_months_eom_checked(cur_end, -12 / frequency, false)?;
            let nl = if basis == 1 {
                positive_days(cur_start, cur_end, basis)
            } else {
                e
            };
            let dc = if idx > 1 {
                nl
            } else {
                positive_days(issue, cur_end, basis)
            };
            dc_sum += dc / nl;
            acc_sum += positive_days(issue.max(cur_start), settlement.min(cur_end), basis) / nl;
            cur_end = cur_start;
        }
        Ok(Self {
            coupon,
            redemption,
            frequency: f,
            redeem_exp: n as f64 + nq + rem_frac,
            first_weight: dc_sum,
            first_exp: nq + rem_frac,
            tail_count: n,
            tail_offset: nq + rem_frac,
            accrued_frac: acc_sum,
        })
    }

    fn price(&self, yld: f64) -> f64 {
        let g = 1.0 + yld / self.frequency;
        if g <= 0.0 || !g.is_finite() {
            return f64::NAN;
        }
        let mut total = self.redemption / g.powf(self.redeem_exp)
            + self.coupon * self.first_weight / g.powf(self.first_exp);
        let inv_g = 1.0 / g;
        let mut disc = g.powf(-(1.0 + self.tail_offset));
        for _ in 1..=self.tail_count {
            total += self.coupon * disc;
            disc *= inv_g;
        }
        total - self.coupon * self.accrued_frac
    }
}

/// Single-bracket contribution of `[a, b]` inside quasi-coupon period `[q_lo, q_hi]` of basis length `period_len`.
#[inline]
fn quasi_bracket_fraction(
    a: i64,
    b: i64,
    q_lo: i64,
    q_hi: i64,
    period_len: f64,
    basis: i64,
) -> f64 {
    if q_hi <= a || q_lo >= b {
        0.0
    } else if a >= q_lo && b <= q_hi {
        days_by_basis(a, b, basis).0 / period_len
    } else if a >= q_lo {
        days_by_basis(a, q_hi, basis).0 / period_len
    } else if b <= q_hi {
        days_by_basis(q_lo, b, basis).0 / period_len
    } else {
        1.0
    }
}

struct OddLastBond {
    settlement: i64,
    maturity: i64,
    last_interest: i64,
    rate: f64,
    redemption: f64,
    frequency: i64,
    basis: i64,
}

impl OddLastBond {
    /// Accumulates `(A_i, DC_i, DSC_i)` — accrued, full stub-span, and remaining-to-maturity
    /// quasi-coupon fractions — in a single forward pass anchored at `last_interest` per SIA
    /// Standard Securities Calculation Methods (Odd Last Coupon).
    fn quasi_fractions(&self) -> Fallible<(f64, f64, f64)> {
        let step = 12 / self.frequency;
        let (i_dt, s_dt, m_dt) = (self.last_interest, self.settlement, self.maturity);
        let (mut ai, mut dci, mut dsci) = (0.0, 0.0, 0.0);
        let mut q_lo = i_dt;
        for k in 1..=(MAX_COUPON_PERIODS + 2) {
            let q_hi = shift_months_raw(i_dt, k * step);
            let period_len = coupon_days(q_lo, q_hi, self.frequency, self.basis)?;
            ai += quasi_bracket_fraction(i_dt, s_dt, q_lo, q_hi, period_len, self.basis);
            dci += quasi_bracket_fraction(i_dt, m_dt, q_lo, q_hi, period_len, self.basis);
            dsci += quasi_bracket_fraction(s_dt, m_dt, q_lo, q_hi, period_len, self.basis);
            if q_hi >= m_dt {
                return Ok((ai, dci, dsci));
            }
            q_lo = q_hi;
        }
        Err(FormulaError::Num)
    }

    fn price(&self, yld: f64) -> Fallible<f64> {
        let (ai, dci, dsci) = self.quasi_fractions()?;
        let f = self.frequency as f64;
        let denom = yld * dsci + f;
        if denom <= 0.0 || !denom.is_finite() {
            return Err(FormulaError::Num);
        }
        let out =
            (self.redemption * f + 100.0 * self.rate * (dci - ai * (1.0 + yld * dsci / f))) / denom;
        if out.is_finite() {
            Ok(out)
        } else {
            Err(FormulaError::Num)
        }
    }

    fn yield_for(&self, price: f64) -> Fallible<f64> {
        let (ai, dci, dsci) = self.quasi_fractions()?;
        let f = self.frequency as f64;
        let denom = dsci * (price + 100.0 * self.rate * ai / f);
        if denom == 0.0 || !denom.is_finite() {
            return Err(FormulaError::Num);
        }
        let out = (f * (self.redemption - price) + 100.0 * self.rate * (dci - ai)) / denom;
        if out.is_finite() {
            Ok(out)
        } else {
            Err(FormulaError::Num)
        }
    }
}

impl SheetEngine {
    pub(crate) fn eval_odd_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let first_period = matches!(name, "ODDFPRICE" | "ODDFYIELD");
        let is_yield = matches!(name, "ODDFYIELD" | "ODDLYIELD");
        let (min, max) = if first_period { (8, 9) } else { (7, 8) };
        let a = self.fin_args(args, (min, max), ArgRule::BlankNa, ctx, depth)?;
        let (settlement, maturity) = (a.date(0)?, a.date(1)?);
        let (issue, first) = if first_period {
            (a.date(2)?, a.date(3)?)
        } else {
            (0, a.date(2)?)
        };
        let at = if first_period { 4 } else { 3 };
        let (rate, yld_or_price, redemption) = (a.num(at)?, a.num(at + 1)?, a.num(at + 2)?);
        let (frequency, basis) =
            check_frequency_basis(a.int_or(at + 3, 0.0)?, a.int_or(at + 4, 0.0)?)?;
        let value_bad = if is_yield {
            yld_or_price <= 0.0
        } else {
            yld_or_price < 0.0
        };
        if rate < 0.0 || value_bad || redemption <= 0.0 {
            return Err(FormulaError::Num);
        }
        let result = if first_period {
            let ordered = maturity > first && first > settlement && settlement > issue;
            if !ordered {
                return Err(FormulaError::Num);
            }
            check_coupon_span(issue, maturity, frequency)?;
            let first_sched = coupon_schedule(first, maturity, frequency)?;
            if first_sched.previous != first
                || coupon_schedule(issue, maturity, frequency)?.previous < 0
            {
                return Err(FormulaError::Num);
            }
            let odd = OddFirstSchedule::from_params(&OddFirstParams {
                settlement,
                maturity,
                issue,
                first,
                rate,
                redemption,
                frequency,
                basis,
            })?;
            if is_yield {
                let days = days_by_basis(settlement, maturity, basis).0;
                let pr = yld_or_price;
                let guess = (rate * days * 100.0 - (pr - 100.0))
                    / ((pr - 100.0) * 0.25 * (1.0 + 2.0 * days) + days * 100.0);
                solve_rate_by_guess(guess, &|yld| Ok(pr - odd.price(yld)))?
            } else {
                let p = odd.price(yld_or_price);
                if !p.is_finite() {
                    return Err(FormulaError::Num);
                }
                p
            }
        } else {
            let last_interest = first;
            let ordered = maturity > settlement
                && settlement > last_interest
                && settlement != 60
                && last_interest > 0;
            if !ordered || coupon_schedule(last_interest, maturity, frequency)?.previous < 0 {
                return Err(FormulaError::Num);
            }
            check_coupon_span(last_interest, maturity, frequency)?;
            let odd = OddLastBond {
                settlement,
                maturity,
                last_interest,
                rate,
                redemption,
                frequency,
                basis,
            };
            if is_yield {
                odd.yield_for(yld_or_price)?
            } else {
                odd.price(yld_or_price)?
            }
        };
        Ok(EvaluatedCellValue::Number(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_last_and_first_roundtrip_and_bounds() {
        let s = SheetEngine::new("OddBonds");
        let EvaluatedCellValue::Number(p_last) = s.evaluate_formula_str(
            "=ODDLPRICE(DATE(2024,4,30), DATE(2024,8,31), DATE(2024,2,29), 0.06, 0.05, 100, 2, 1)",
        ) else {
            panic!("expected ODDLPRICE number");
        };
        let EvaluatedCellValue::Number(y_last) = s.evaluate_formula_str(&format!(
            "=ODDLYIELD(DATE(2024,4,30), DATE(2024,8,31), DATE(2024,2,29), 0.06, {p_last:.15}, 100, 2, 1)"
        )) else {
            panic!("expected ODDLYIELD number");
        };
        assert!((y_last - 0.05).abs() < 1e-12, "y_last={y_last}");

        // Multi-period odd last coupon across leap year boundary
        let EvaluatedCellValue::Number(p_multi) = s.evaluate_formula_str(
            "=ODDLPRICE(DATE(2024,3,15), DATE(2025,6,15), DATE(2024,1,15), 0.06, 0.05, 100, 2, 0)",
        ) else {
            panic!("expected multi-period ODDLPRICE number");
        };
        let EvaluatedCellValue::Number(y_multi) = s.evaluate_formula_str(&format!(
            "=ODDLYIELD(DATE(2024,3,15), DATE(2025,6,15), DATE(2024,1,15), 0.06, {p_multi:.15}, 100, 2, 0)"
        )) else {
            panic!("expected multi-period ODDLYIELD number");
        };
        assert!((y_multi - 0.05).abs() < 1e-12, "y_multi={y_multi}");

        // Fail-closed over MAX_COUPON_PERIODS (250+ years quarterly) & Lotus serial 60 guard
        assert_eq!(
            s.evaluate_formula_str(
                "=ODDLPRICE(DATE(1950,1,1), DATE(2300,1,1), DATE(1949,1,1), 0.05, 0.05, 100, 4, 0)"
            ),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            s.evaluate_formula_str("=ODDLPRICE(60, 366, 31, 0.08, 0.09, 100, 2, 1)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
    }
}
