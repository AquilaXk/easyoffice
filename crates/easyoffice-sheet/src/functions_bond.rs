//! Bond and security functions: `PRICE`, `YIELD`, `ACCRINT`, `ACCRINTM`, `DISC`, `PRICEDISC`,
//! `PRICEMAT`, `RECEIVED`, `YIELDDISC`, `YIELDMAT`, `TBILLEQ`, `TBILLPRICE`, `TBILLYIELD` (PD-201,
//! PD-323).
//!
//! Reference implementation: `packages/engine-formula/src/functions/financial/{price,yield,
//! accrintm,disc,pricedisc,pricemat,received,yielddisc,yieldmat,tbilleq,tbillprice,tbillyield}`
//! and `src/basics/financial.ts` (`calculatePrice`, `getResultByGuessIterF`) of the Univer formula
//! engine, commit `5a06a7842c8e13fa0646d0733dc3662cf4b330b9`, Apache-2.0, Copyright 2023-present
//! DreamNum Co., Ltd.; `ACCRINT` day-count algorithm (`base/src/functions/financial/accrint.rs`
//! lines 20-268) and bisection fallback (`financial_bonds.rs` lines 749-772) of IronCalc, commit
//! `f93662006b8fb1c401dc870bbda26c5d60ac6037`, MIT OR Apache-2.0, Copyright 2023 EqualTo GmbH,
//! Copyright 2023-present IronCalc contributors, Copyright 2026-present IronCalc GmbH. See
//! `THIRD_PARTY_NOTICES.md`.
//!
//! `PRICE`, `YIELD`, `ACCRINT`, and yield root-finding (`functions_fin_solver::solve_rate_by_guess`)
//! are implemented cleanly from OASIS OpenFormula 1.3 §6.12 and SIA/ISDA Standard Securities
//! Calculation Methods; solvers iterate with explicit bounds and fail closed with `#NUM!` on
//! divergence or invalid domains.

use crate::functions_coupon::{
    check_coupon_span, check_frequency_basis, coupon_days_from_start, coupon_days_in,
    coupon_schedule, days_30_360_nasd, days_by_basis, days_in_year, is_sheet_month_end,
    shift_months_eom_checked, year_days, Schedule, MAX_COUPON_PERIODS,
};
use crate::functions_date_fin::civil_from_serial;
use crate::functions_fin_args::ArgRule;
use crate::functions_fin_solver::solve_rate_by_guess;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type Fallible<T> = Result<T, FormulaError>;

fn num(v: f64) -> Fallible<EvaluatedCellValue> {
    if !v.is_finite() {
        return Err(FormulaError::Num);
    }
    Ok(EvaluatedCellValue::Number(v))
}

/// What a bond price depends on besides the rate and the yield: the coupons left (`n`), the days
/// in the coupon period (`e`), and the days since the last coupon (`a`).
pub(crate) struct BondTerms {
    n: i64,
    e: f64,
    a: f64,
    frequency: f64,
}

impl BondTerms {
    pub(crate) fn new(sched: &Schedule, settlement: i64, frequency: i64, basis: i64) -> Self {
        Self {
            n: sched.count,
            e: coupon_days_in(sched, settlement, frequency, basis),
            a: coupon_days_from_start(sched, settlement, basis),
            frequency: frequency as f64,
        }
    }

    /// SIA clean price per 100 face value (`O(1)` closed-form discounted cash-flow series).
    pub(crate) fn price(&self, rate: f64, yld: f64, redemption: f64) -> f64 {
        let (n, e, a, f) = (self.n, self.e, self.a, self.frequency);
        let coupon = 100.0 * rate / f;
        if n == 1 {
            let denom = yld / f * (e - a) / e + 1.0;
            if denom <= 0.0 || !denom.is_finite() {
                return f64::NAN;
            }
            return (coupon + redemption) / denom - coupon * a / e;
        }
        let yf = yld / f;
        let growth = 1.0 + yf;
        if growth <= 0.0 || !growth.is_finite() {
            return f64::NAN;
        }
        let phi = (e - a) / e;
        let n_f = n as f64;
        let (pv_redemption, pv_coupons) = if yf.abs() <= 1e-8 {
            let inv_g = 1.0 / growth;
            let mut sum_c = 0.0;
            let mut disc = growth.powf(-phi);
            for _ in 0..n {
                sum_c += coupon * disc;
                disc *= inv_g;
            }
            let r_pv = redemption * growth.powf(-(n_f - 1.0 + phi));
            (r_pv, sum_c)
        } else {
            let ln1p = yf.ln_1p();
            let g_phi = (-phi * ln1p).exp();
            let pv_r = redemption * (-(n_f - 1.0 + phi) * ln1p).exp();
            let pv_c = coupon * g_phi * (-((-n_f * ln1p).exp_m1())) * growth / yf;
            (pv_r, pv_c)
        };
        pv_redemption + pv_coupons - coupon * a / e
    }
}

impl SheetEngine {
    pub(crate) fn eval_bond_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        match name {
            "PRICE" | "YIELD" => self.fin_price_yield(name == "YIELD", args, ctx, depth),
            "ACCRINT" => self.fin_accrint(args, ctx, depth),
            "ACCRINTM" => self.fin_accrintm(args, ctx, depth),
            "DISC" | "PRICEDISC" | "RECEIVED" | "YIELDDISC" => {
                self.fin_discount_family(name, args, ctx, depth)
            }
            "PRICEMAT" | "YIELDMAT" => self.fin_at_maturity(name == "YIELDMAT", args, ctx, depth),
            "TBILLEQ" | "TBILLPRICE" | "TBILLYIELD" => self.fin_tbill(name, args, ctx, depth),
            _ => Err(FormulaError::Name),
        }
    }

    fn fin_price_yield(
        &self,
        is_yield: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (6, 7), ArgRule::BlankNa, ctx, depth)?;
        let (settlement, maturity) = (a.date(0)?, a.date(1)?);
        let (rate, second, redemption) = (a.num(2)?, a.num(3)?, a.num(4)?);
        let (frequency, basis) = check_frequency_basis(a.int_or(5, 0.0)?, a.int_or(6, 0.0)?)?;
        let second_bad = if is_yield {
            second <= 0.0
        } else {
            second < 0.0
        };
        if rate < 0.0
            || second_bad
            || redemption <= 0.0
            || settlement >= maturity
            || settlement <= 0
        {
            return Err(FormulaError::Num);
        }
        let sched = coupon_schedule(settlement, maturity, frequency)?;
        if sched.previous < 0 {
            return Err(FormulaError::Num);
        }
        let terms = BondTerms::new(&sched, settlement, frequency, basis);
        if !is_yield {
            return num(terms.price(rate, second, redemption));
        }
        if sched.count > 1 {
            let guess = if rate == 0.0 { 0.05 } else { rate };
            let yld = solve_rate_by_guess(guess, &|y| {
                let p = terms.price(rate, y, redemption);
                if p.is_finite() {
                    Ok(p - second)
                } else {
                    Ok(f64::NAN)
                }
            })?;
            return num(yld);
        }
        let f = frequency as f64;
        let dsr = days_by_basis(settlement, maturity, basis).0;
        let temp = second / 100.0 + terms.a / terms.e * rate / f;
        if temp <= 0.0 || dsr <= 0.0 {
            return Err(FormulaError::Num);
        }
        num(((redemption / 100.0 + rate / f) - temp) / temp * f * terms.e / dsr)
    }

    fn fin_accrint(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        if !(6..=8).contains(&args.len()) {
            return Err(FormulaError::Value);
        }
        let a = self.fin_args(
            &args[..args.len().min(7)],
            (6, 7),
            ArgRule::Strict,
            ctx,
            depth,
        )?;
        let calc_method = match args.get(7) {
            Some(arg) => self.eval_arg_num(arg, ctx, depth)? != 0.0,
            None => true,
        };
        let (issue, first, settlement) = (a.date(0)?, a.date(1)?, a.date(2)?);
        let (rate, par) = (a.num(3)?, a.num(4)?);
        let (frequency, basis) = check_frequency_basis(a.int_or(5, 0.0)?, a.int_or(6, 0.0)?)?;
        if rate <= 0.0 || par <= 0.0 || issue >= settlement || issue <= 0 {
            return Err(FormulaError::Num);
        }
        check_coupon_span(issue, first.max(settlement), frequency)?;
        compute_accrued_interest(
            issue,
            first,
            settlement,
            rate,
            par,
            frequency,
            basis,
            calc_method,
        )
        .and_then(num)
    }

    fn fin_accrintm(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (3, 5), ArgRule::Strict, ctx, depth)?;
        let (issue, settlement) = (a.date(0)?, a.date(1)?);
        // `par` is optional and 1000 when left out; an issue date not before the settlement is `#NUM!`.
        let (rate, par, basis) = (a.num(2)?, a.num_or(3, 1000.0)?, a.int_or(4, 0.0)?);
        if rate <= 0.0 || par <= 0.0 || !(0.0..=4.0).contains(&basis) || issue >= settlement {
            return Err(FormulaError::Num);
        }
        let (days, year) = days_by_basis(issue, settlement, basis as i64);
        num(par * rate * days / year)
    }

    /// `DISC`, `PRICEDISC`, `RECEIVED` and `YIELDDISC`: (settlement, maturity, value, value, basis).
    fn fin_discount_family(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(
            args,
            (4, 5),
            if name == "DISC" {
                ArgRule::Strict
            } else {
                ArgRule::BlankNa
            },
            ctx,
            depth,
        )?;
        let (settlement, maturity) = (a.date(0)?, a.date(1)?);
        let (first, second, basis) = (a.num(2)?, a.num(3)?, a.int_or(4, 0.0)?);
        if first <= 0.0 || second <= 0.0 || !(0.0..=4.0).contains(&basis) || settlement >= maturity
        {
            return Err(FormulaError::Num);
        }
        let (dsm, year) = days_by_basis(settlement, maturity, basis as i64);
        match name {
            "DISC" => num(((second - first) / second) * (year / dsm)),
            "PRICEDISC" => num(second - first * second * dsm / year),
            "YIELDDISC" => num(((second / first) - 1.0) / (dsm / year)),
            _ => {
                let received = first / (1.0 - (second * dsm / year));
                if received < 0.0 {
                    Err(FormulaError::Num)
                } else {
                    num(received)
                }
            }
        }
    }

    /// `PRICEMAT` and `YIELDMAT`: (settlement, maturity, issue, rate, yield or price, basis).
    fn fin_at_maturity(
        &self,
        is_yield: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (5, 6), ArgRule::BlankNa, ctx, depth)?;
        let (settlement, maturity, issue) = (a.date(0)?, a.date(1)?, a.date(2)?);
        let (rate, last, basis) = (a.num(3)?, a.num(4)?, a.int_or(5, 0.0)?);
        let last_bad = if is_yield { last <= 0.0 } else { last < 0.0 };
        if rate < 0.0
            || last_bad
            || !(0.0..=4.0).contains(&basis)
            || !(maturity > settlement && settlement > issue)
        {
            return Err(FormulaError::Num);
        }
        let basis = basis as i64;
        let b = year_days(settlement, basis);
        let dsm = days_by_basis(settlement, maturity, basis).0;
        let dim = days_by_basis(issue, maturity, basis).0;
        let accrued = days_by_basis(issue, settlement, basis).0;
        num(if is_yield {
            ((1.0 + dim / b * rate) / (last / 100.0 + accrued / b * rate) - 1.0) / (dsm / b)
        } else {
            (100.0 + dim / b * rate * 100.0) / (1.0 + dsm / b * last) - accrued / b * rate * 100.0
        })
    }

    /// `TBILLEQ`, `TBILLPRICE`, `TBILLYIELD`: (settlement, maturity, discount or price).
    fn fin_tbill(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (3, 3), ArgRule::BlankNa, ctx, depth)?;
        let (settlement, maturity) = (a.date(0)?, a.date(1)?);
        let value = a.num(2)?;
        if value <= 0.0 || settlement >= maturity {
            return Err(FormulaError::Num);
        }
        let dsm = (maturity - settlement) as f64;
        let year = days_in_year(settlement);
        if dsm > year {
            return Err(FormulaError::Num);
        }
        let price = 100.0 * (1.0 - value * dsm / 360.0);
        match name {
            "TBILLPRICE" if price < 0.0 => Err(FormulaError::Num),
            "TBILLPRICE" => num(price),
            "TBILLYIELD" => num((100.0 - value) / value * 360.0 / dsm),
            _ => {
                let mut eq = 365.0 * value / (360.0 - value * dsm);
                if dsm > 182.0 {
                    let fraction = if settlement == 0 {
                        dsm / year
                    } else {
                        dsm / 365.0
                    };
                    eq = (-fraction
                        + (fraction * fraction - (fraction * 2.0 - 1.0) * (1.0 - 100.0 / price))
                            .sqrt())
                        / (fraction - 0.5);
                    if eq.is_nan() {
                        return Err(FormulaError::Num);
                    }
                }
                if eq < 0.0 {
                    Err(FormulaError::Num)
                } else {
                    num(eq)
                }
            }
        }
    }
}

fn signed_30e_360_days(start: i64, end: i64) -> f64 {
    let (sy, sm, sd0) = civil_from_serial(start);
    let (ey, em, ed0) = civil_from_serial(end);
    ((ey - sy) * 360 + (em - sm) * 30 + (ed0.min(30) - sd0.min(30))) as f64
}

fn quasi_coupon_bounds(
    anchor: i64,
    target: i64,
    step_months: i64,
    snap_eom: bool,
) -> Fallible<(i64, i64)> {
    let mut cur = anchor;
    let mut prev = target;
    for _ in 0..=(MAX_COUPON_PERIODS + 1) {
        let reached = if step_months > 0 {
            cur >= target
        } else {
            cur <= target
        };
        if reached {
            return Ok((cur, prev));
        }
        prev = cur;
        cur = shift_months_eom_checked(cur, step_months, snap_eom)?;
    }
    Err(FormulaError::Num)
}

fn accrued_numerator_days(start: i64, end: i64, basis: i64) -> f64 {
    match basis {
        0 => days_30_360_nasd(start, end, false),
        4 => signed_30e_360_days(start, end),
        _ => (end - start) as f64,
    }
}

fn quasi_period_length(
    start: i64,
    end: i64,
    frequency: i64,
    basis: i64,
    is_leading_tail: bool,
) -> Fallible<f64> {
    let freq_f = frequency as f64;
    match basis {
        0 if is_leading_tail => Ok(days_30_360_nasd(start, end, true)),
        0 | 2 => Ok(360.0 / freq_f),
        3 => Ok(365.0 / freq_f),
        4 if is_leading_tail => Ok(signed_30e_360_days(start, end)),
        4 => Ok(360.0 / freq_f),
        _ => {
            if is_leading_tail {
                Ok((end - start) as f64)
            } else {
                let step = -(12 / frequency);
                let (pcd, ncd) = quasi_coupon_bounds(end, start, step, is_sheet_month_end(end))?;
                Ok((ncd - pcd) as f64)
            }
        }
    }
}

/// SIA / OpenFormula 1.3 accrued interest (`ACCRINT`) over quasi-coupon periods anchored at `first_interest`.
#[allow(clippy::too_many_arguments)]
fn compute_accrued_interest(
    issue: i64,
    first_interest: i64,
    settlement: i64,
    rate: f64,
    par: f64,
    frequency: i64,
    basis: i64,
    calc_from_issue: bool,
) -> Fallible<f64> {
    let period_months = 12 / frequency;
    let freq_f = frequency as f64;
    let snap_eom = is_sheet_month_end(first_interest);

    let first_quasi_start = shift_months_eom_checked(first_interest, -period_months, snap_eom)?;
    let anchor_start = if settlement > first_interest && calc_from_issue {
        quasi_coupon_bounds(first_interest, settlement, period_months, snap_eom)?.1
    } else {
        first_quasi_start
    };

    let head_start = issue.max(anchor_start);
    let head_num = accrued_numerator_days(head_start, settlement, basis);
    let head_den = quasi_period_length(first_quasi_start, first_interest, frequency, basis, false)?;
    let mut period_fractions = head_num / head_den;

    let full_weight = if calc_from_issue { 1.0 } else { 0.0 };
    let mut cur_end = anchor_start;
    let mut walked = 0_i64;
    while cur_end > issue {
        walked += 1;
        if walked > MAX_COUPON_PERIODS + 2 {
            return Err(FormulaError::Num);
        }
        let cur_start = shift_months_eom_checked(cur_end, -period_months, snap_eom)?;
        if issue <= cur_start {
            period_fractions += full_weight;
        } else {
            let numer = accrued_numerator_days(issue, cur_end, basis);
            let denom = quasi_period_length(cur_start, cur_end, frequency, basis, true)?;
            period_fractions += numer / denom;
        }
        cur_end = cur_start;
    }

    Ok(par * rate / freq_f * period_fractions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::functions_fin_solver::bracket_and_brent_root;

    #[test]
    fn bracket_and_brent_accepts_boundary_roots_and_yield_fails_closed() {
        let end_tangent = |x: f64| -> Fallible<f64> { Ok((x - 0.06).powi(2) + 1e-10) };
        let root_end = bracket_and_brent_root(0.05, &end_tangent).unwrap();
        assert!((root_end - 0.06).abs() < 1e-9);

        let begin_tangent = |x: f64| -> Fallible<f64> { Ok((x - 0.04).powi(2) + 1e-10) };
        let root_begin = bracket_and_brent_root(0.05, &begin_tangent).unwrap();
        assert!((root_begin - 0.04).abs() < 1e-9);

        let zero_times_inf = |x: f64| -> Fallible<f64> {
            if (x - 0.06).abs() < 1e-12 {
                Ok(0.0)
            } else if x < 0.06 {
                Ok(f64::INFINITY)
            } else {
                Ok(1.0)
            }
        };
        let root_inf = bracket_and_brent_root(0.05, &zero_times_inf).unwrap();
        assert!((root_inf - 0.06).abs() < 1e-9);

        let engine = SheetEngine::new("BondYieldEdge");
        assert_eq!(
            engine.evaluate_formula_str("=YIELD(\"2008-02-15\",\"2016-11-15\",0,95,100,2,0)"),
            engine.evaluate_formula_str("=YIELD(\"2008-02-15\",\"2016-11-15\",0.0,95,100,2,0)")
        );
        assert_eq!(
            engine.evaluate_formula_str("=YIELD(\"2008-02-15\",\"2016-11-15\",0.05,1e9,100,2,0)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
    }
}
