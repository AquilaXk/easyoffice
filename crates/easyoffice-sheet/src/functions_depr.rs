//! Depreciation and period-interest functions per OASIS OpenFormula 1.3 §6.12 and French tax
//! depreciation rules (PCG / CGI art. 39 A): `AMORDEGRC`, `AMORLINC`, `VDB`, `ISPMT`, `SLN`,
//! `DB`, `DDB`, and `SYD`.
//!
//! Iterative declining-balance walks (`AMORDEGRC`, `VDB`, `DB`, `DDB`) enforce [`MAX_VDB_PERIODS`]
//! and fail closed with `#NUM!` on out-of-range domains or budgets.

use crate::functions_coupon::{days_by_basis, is_leap, year_month_day};
use crate::functions_fin_args::ArgRule;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type Fallible<T> = Result<T, FormulaError>;

/// Maximum asset periods walked in iterative depreciation routines (`#NUM!` above).
const MAX_VDB_PERIODS: f64 = 10_000.0;

#[inline]
fn num(v: f64) -> Fallible<EvaluatedCellValue> {
    if v.is_finite() {
        Ok(EvaluatedCellValue::Number(v))
    } else {
        Err(FormulaError::Num)
    }
}

/// Validates day-count basis `{0, 1, 3, 4}` for French depreciation schedules (`2` is rejected).
fn french_year_days(purchased: i64, basis: i64) -> Fallible<f64> {
    match basis {
        0 | 4 => Ok(360.0),
        3 => Ok(365.0),
        1 => {
            let (year, _, _) = year_month_day(purchased);
            Ok(if is_leap(year) { 366.0 } else { 365.0 })
        }
        _ => Err(FormulaError::Num),
    }
}

/// Normalized purchase serial for Actual/Actual Feb 29 alignment in stub calculations.
fn aligned_purchase_date(purchased: i64, basis: i64) -> i64 {
    if basis == 1 {
        let (_, month, day) = year_month_day(purchased);
        if month == 2 && day == 29 {
            return purchased - 1;
        }
    }
    purchased
}

/// French fiscal declining-balance multiplier from useful life `1 / rate`.
fn french_coeff(rate: f64) -> Fallible<f64> {
    let life = 1.0 / rate;
    if !life.is_finite() || life > MAX_VDB_PERIODS {
        return Err(FormulaError::Num);
    }
    if life < 3.0 {
        Err(FormulaError::Num)
    } else if life < 5.0 {
        Ok(1.5)
    } else if life <= 6.0 {
        Ok(2.0)
    } else {
        Ok(2.5)
    }
}

/// Evaluates `AMORLINC(cost, purchased, first_period, salvage, period, rate, [basis])` in `O(1)`.
fn eval_amorlinc(
    cost: f64,
    purchased: i64,
    first_period: i64,
    salvage: f64,
    period: usize,
    rate: f64,
    basis: i64,
) -> Fallible<f64> {
    if cost < 0.0 || salvage < 0.0 || salvage > cost || rate <= 0.0 || purchased > first_period {
        return Err(FormulaError::Num);
    }
    let year_days = french_year_days(purchased, basis)?;
    let life = 1.0 / rate;
    if !life.is_finite() || life > MAX_VDB_PERIODS {
        return Err(FormulaError::Num);
    }
    let depreciable = cost - salvage;
    if depreciable == 0.0 {
        return Ok(0.0);
    }
    let start = aligned_purchase_date(purchased, basis);
    let stub_days = days_by_basis(start, first_period, basis).0;
    let annual = cost * rate;
    let stub = (annual * (stub_days / year_days)).min(depreciable);
    if period == 0 {
        return Ok(stub);
    }
    let remaining_after_stub = depreciable - stub;
    if remaining_after_stub <= 0.0 {
        return Ok(0.0);
    }
    let full_periods = (remaining_after_stub / annual).floor() as usize;
    if period <= full_periods {
        Ok(annual)
    } else if period == full_periods + 1 {
        Ok(remaining_after_stub - annual * (full_periods as f64))
    } else {
        Ok(0.0)
    }
}

/// Evaluates `AMORDEGRC(cost, purchased, first_period, salvage, period, rate, [basis])`
/// per OASIS OpenFormula 1.3 §6.12.2 / French fiscal declining-balance rules.
fn eval_amordegrc(
    cost: f64,
    purchased: i64,
    first_period: i64,
    salvage: f64,
    period: usize,
    rate: f64,
    basis: i64,
) -> Fallible<f64> {
    if cost <= 0.0 || salvage < 0.0 || salvage >= cost || rate <= 0.0 || purchased > first_period {
        return Err(FormulaError::Num);
    }
    let year_days = french_year_days(purchased, basis)?;
    let coeff = french_coeff(rate)?;
    let start = aligned_purchase_date(purchased, basis);
    let stub_days = days_by_basis(start, first_period, basis).0;
    let stub_frac = stub_days / year_days;

    let effective_rate = rate * coeff;
    let total_periods = (1.0 / rate).round() as usize;
    let stub = (cost * effective_rate * stub_frac).round();
    let max_dep = cost - salvage;
    let mut book = cost;

    if stub > 0.0 {
        let capped = stub.min(max_dep).round();
        if period == 0 {
            return Ok(capped);
        }
        book -= capped;
    } else if period == 0 {
        return Ok(0.0);
    }

    let mut remaining_periods = total_periods.saturating_sub(usize::from(stub > 0.0));
    let mut dep = 0.0;
    for p in 1..=period {
        if book <= salvage || remaining_periods == 0 {
            return Ok(0.0);
        }
        let step_rate = if remaining_periods <= 2 {
            0.5
        } else {
            effective_rate
        };
        let mut candidate = (book * step_rate).round();
        if book - candidate < salvage {
            candidate = (book - salvage).round().max(0.0);
        }
        dep = candidate;
        book -= dep;
        remaining_periods = remaining_periods.saturating_sub(1);
        if p == period {
            break;
        }
    }
    Ok(dep)
}

/// Evaluates `VDB(cost, salvage, life, start_period, end_period, factor, no_switch)`
/// per OASIS OpenFormula 1.3 §6.12.50 with fractional period overlap weighting.
fn eval_vdb(
    cost: f64,
    salvage: f64,
    life: f64,
    start_period: f64,
    end_period: f64,
    factor: f64,
    no_switch: bool,
) -> Fallible<f64> {
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || life > MAX_VDB_PERIODS
        || factor <= 0.0
        || start_period < 0.0
        || end_period < start_period
        || end_period > life
    {
        return Err(FormulaError::Num);
    }
    if cost <= salvage || start_period == end_period {
        return Ok(0.0);
    }
    let periods = life.ceil() as usize;
    let end_limit = (end_period.ceil() as usize).min(periods);
    let db_rate = factor / life;
    let mut book = cost;
    let mut total = 0.0;

    for idx in 0..end_limit {
        let p_start = idx as f64;
        let p_end = ((idx + 1) as f64).min(life);
        let span = p_end - p_start;
        let avail = (book - salvage).max(0.0);
        if avail <= 0.0 {
            break;
        }
        let db_full = (book * db_rate).min(avail);
        let step_dep = if no_switch {
            db_full * span
        } else {
            let remaining = life - p_start;
            let sl_rate_dep = if remaining > 0.0 {
                avail / remaining
            } else {
                avail
            };
            db_full.max(sl_rate_dep) * span
        }
        .min(avail);

        let overlap = (end_period.min(p_end) - start_period.max(p_start)).max(0.0);
        if overlap > 0.0 && span > 0.0 {
            total += step_dep * (overlap / span);
        }
        book -= step_dep;
    }
    Ok(total)
}

impl SheetEngine {
    pub(crate) fn eval_depr_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        match name {
            "VDB" => self.fin_vdb(args, ctx, depth),
            "AMORLINC" => self.fin_amorlinc(args, ctx, depth),
            "AMORDEGRC" => self.fn_amordegrc(args, ctx, depth),
            "ISPMT" => {
                let a = self.fin_args(args, (4, 4), ArgRule::BoolOk, ctx, depth)?;
                let (rate, per, nper, pv) = (a.num(0)?, a.num(1)?, a.num(2)?, a.num(3)?);
                if nper == 0.0 {
                    Err(FormulaError::DivByZero)
                } else {
                    num(pv * rate * (per / nper - 1.0))
                }
            }
            _ => Err(FormulaError::Name),
        }
    }

    fn fin_vdb(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (5, 7), ArgRule::BoolOk, ctx, depth)?;
        let cost = a.num(0)?;
        let salvage = a.num(1)?;
        let life = a.num(2)?;
        let start = a.num(3)?;
        let end = a.num(4)?;
        let factor = a.num_or(5, 2.0)?;
        let no_switch = a.num_or(6, 0.0)? != 0.0;
        num(eval_vdb(
            cost, salvage, life, start, end, factor, no_switch,
        )?)
    }

    fn fin_amorlinc(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (6, 7), ArgRule::Strict, ctx, depth)?;
        let cost = a.num(0)?;
        let purchased = a.date(1)?;
        let first_period = a.date(2)?;
        let salvage = a.num(3)?;
        let period_f = a.num(4)?.trunc();
        let rate = a.num(5)?;
        let basis = a.int_or(6, 0.0)? as i64;
        if period_f < 0.0 || period_f > MAX_VDB_PERIODS {
            return Err(FormulaError::Num);
        }
        num(eval_amorlinc(
            cost,
            purchased,
            first_period,
            salvage,
            period_f as usize,
            rate,
            basis,
        )?)
    }

    pub(crate) fn fn_amordegrc(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Fallible<EvaluatedCellValue> {
        let a = self.fin_args(args, (6, 7), ArgRule::Strict, ctx, depth)?;
        let cost = a.num(0)?;
        let purchased = a.date(1)?;
        let first_period = a.date(2)?;
        let salvage = a.num(3)?;
        let period_f = a.num(4)?.trunc();
        let rate = a.num(5)?;
        let basis = a.int_or(6, 0.0)? as i64;
        if period_f < 0.0 || period_f > MAX_VDB_PERIODS {
            return Err(FormulaError::Num);
        }
        num(eval_amordegrc(
            cost,
            purchased,
            first_period,
            salvage,
            period_f as usize,
            rate,
            basis,
        )?)
    }

    /// Straight-line depreciation `SLN(cost, salvage, life)` (OpenFormula 1.3 §6.12.44).
    pub(crate) fn fin_sln(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        if args.len() != 3 {
            return Err(FormulaError::Value);
        }
        let cost = self.eval_arg_num(&args[0], ctx, depth)?;
        let salvage = self.eval_arg_num(&args[1], ctx, depth)?;
        let life = self.eval_arg_num(&args[2], ctx, depth)?;
        if !cost.is_finite() || !salvage.is_finite() || !life.is_finite() {
            return Err(FormulaError::Num);
        }
        if life.abs() < 1e-12 {
            return Err(FormulaError::DivByZero);
        }
        num((cost - salvage) / life)
    }

    /// Fixed-declining balance depreciation `DB(cost, salvage, life, period [, month=12])`
    /// (OpenFormula 1.3 §6.12.13) with pre-cast bounded validation.
    pub(crate) fn fin_db(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        if args.len() < 4 || args.len() > 5 {
            return Err(FormulaError::Value);
        }
        let cost = self.eval_arg_num(&args[0], ctx, depth)?;
        let salvage = self.eval_arg_num(&args[1], ctx, depth)?;
        let life = self.eval_arg_num(&args[2], ctx, depth)?;
        let period_f = self.eval_arg_num(&args[3], ctx, depth)?.trunc();
        let month_f = match args.get(4) {
            Some(a) if !matches!(a.peeled(), Expr::Missing) => {
                self.eval_arg_num(a, ctx, depth)?.trunc()
            }
            _ => 12.0,
        };
        if !cost.is_finite()
            || !salvage.is_finite()
            || !life.is_finite()
            || !period_f.is_finite()
            || !month_f.is_finite()
            || cost <= 0.0
            || salvage < 0.0
            || life <= 0.0
            || life > 100_000.0
            || !(1.0..=100_000.0).contains(&period_f)
            || !(1.0..=12.0).contains(&month_f)
        {
            return Err(FormulaError::Num);
        }
        let period = period_f as usize;
        let month = month_f as usize;
        let life_int = life.trunc() as usize;
        let rate = ((1.0 - (salvage / cost).powf(1.0 / life)) * 1000.0).round() / 1000.0;
        if !rate.is_finite() {
            return Err(FormulaError::Num);
        }
        let months = 12.0;
        let mut total_dep = 0.0;
        let mut dep = 0.0;
        for p in 1..=period {
            dep = if p == 1 {
                cost * rate * (month as f64) / months
            } else if p == life_int + 1 && month < 12 {
                (cost - total_dep) * rate * ((12 - month) as f64) / months
            } else {
                (cost - total_dep) * rate
            };
            total_dep += dep;
        }
        num(dep)
    }

    /// Double-declining balance depreciation `DDB(cost, salvage, life, period [, factor=2])`
    /// (OpenFormula 1.3 §6.12.14) with pre-cast bounded validation.
    pub(crate) fn fin_ddb(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        if args.len() < 4 || args.len() > 5 {
            return Err(FormulaError::Value);
        }
        let cost = self.eval_arg_num(&args[0], ctx, depth)?;
        let salvage = self.eval_arg_num(&args[1], ctx, depth)?;
        let life = self.eval_arg_num(&args[2], ctx, depth)?;
        let period_f = self.eval_arg_num(&args[3], ctx, depth)?.trunc();
        let factor = match args.get(4) {
            Some(a) if !matches!(a.peeled(), Expr::Missing) => self.eval_arg_num(a, ctx, depth)?,
            _ => 2.0,
        };
        if !cost.is_finite()
            || !salvage.is_finite()
            || !life.is_finite()
            || !period_f.is_finite()
            || !factor.is_finite()
            || cost < 0.0
            || salvage < 0.0
            || life <= 0.0
            || !(1.0..=100_000.0).contains(&period_f)
            || period_f > life
            || factor <= 0.0
        {
            return Err(FormulaError::Num);
        }
        let period = period_f as usize;
        let mut book = cost;
        let mut dep = 0.0;
        for _ in 1..=period {
            dep = (book * (factor / life)).min((book - salvage).max(0.0));
            book -= dep;
        }
        num(dep)
    }

    /// Sum-of-years' digits depreciation `SYD(cost, salvage, life, per)` (OpenFormula 1.3 §6.12.45).
    pub(crate) fn fin_syd(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        if args.len() != 4 {
            return Err(FormulaError::Value);
        }
        let cost = self.eval_arg_num(&args[0], ctx, depth)?;
        let salvage = self.eval_arg_num(&args[1], ctx, depth)?;
        let life = self.eval_arg_num(&args[2], ctx, depth)?;
        let per = self.eval_arg_num(&args[3], ctx, depth)?;
        if !cost.is_finite()
            || !salvage.is_finite()
            || !life.is_finite()
            || !per.is_finite()
            || life <= 0.0
            || per <= 0.0
            || per > life
        {
            return Err(FormulaError::Num);
        }
        num((cost - salvage) * (life - per + 1.0) * 2.0 / (life * (life + 1.0)))
    }
}
