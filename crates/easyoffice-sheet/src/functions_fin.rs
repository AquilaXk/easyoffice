//! Financial time-value-of-money, cash-flow, rate-conversion, and fractional-dollar functions
//! (`PMT`, `IPMT`, `PPMT`, `FV`, `PV`, `NPV`, `IRR`, `XNPV`, `XIRR`, `MIRR`, `CUMIPMT`,
//! `CUMPRINC`, `RATE`, `NPER`, `SLN`, `DB`, `DDB`, `SYD`, `EFFECT`, `NOMINAL`, `PDURATION`,
//! `RRI`, `DOLLARDE`, `DOLLARFR`).
//!
//! Clean-room implementation directly from OASIS OpenDocument Format v1.3 Part 4 (OpenFormula)
//! §6.12 specifications, backed by safeguarded Newton/Brent solvers in `functions_fin_solver`.

use crate::date_locale_parse::parse_date_serial_locale;
use crate::functions_fin_solver::{
    calc_fv, calc_pmt, calc_pv, irr_eval, solve_newton_brent, tvm_eval, xirr_eval, NeumaierSum,
    DEFAULT_GUESS, ZERO_RATE_EPS,
};
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

type FinResult = Result<EvaluatedCellValue, FormulaError>;

const DAYS_PER_YEAR_XIRR: f64 = 365.0;
const MAX_CASHFLOW_ARGS: usize = 255;

#[inline]
fn check_arity(args: &[Expr], min: usize, max: usize) -> Result<(), FormulaError> {
    if (min..=max).contains(&args.len()) {
        Ok(())
    } else {
        Err(FormulaError::Value)
    }
}

#[inline]
fn finite_num(v: f64) -> FinResult {
    if !v.is_finite() {
        return Err(FormulaError::Num);
    }
    Ok(EvaluatedCellValue::Number(if v == 0.0 { 0.0 } else { v }))
}

#[inline]
fn normalize_pay_type(raw: f64) -> f64 {
    if raw == 0.0 {
        0.0
    } else {
        1.0
    }
}

impl SheetEngine {
    pub(crate) fn eval_financial_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> FinResult {
        match name {
            "PMT" | "FV" | "PV" => self.fin_tvm(name, args, ctx, depth),
            "IPMT" => self.fin_ipmt_ppmt(true, args, ctx, depth),
            "PPMT" => self.fin_ipmt_ppmt(false, args, ctx, depth),
            "CUMIPMT" => self.fin_cum_ipmt_princ(true, args, ctx, depth),
            "CUMPRINC" => self.fin_cum_ipmt_princ(false, args, ctx, depth),
            "NPV" => self.fin_npv(args, ctx, depth),
            "XNPV" => self.fin_xnpv(args, ctx, depth),
            "IRR" => self.fin_irr(args, ctx, depth),
            "XIRR" => self.fin_xirr(args, ctx, depth),
            "MIRR" => self.fin_mirr(args, ctx, depth),
            "RATE" => self.fin_rate(args, ctx, depth),
            "NPER" => self.fin_nper(args, ctx, depth),
            "SLN" => self.fin_sln(args, ctx, depth),
            "DB" => self.fin_db(args, ctx, depth),
            "DDB" => self.fin_ddb(args, ctx, depth),
            "SYD" => self.fin_syd(args, ctx, depth),
            "EFFECT" | "NOMINAL" => self.fin_rate_conv(name == "EFFECT", args, ctx, depth),
            "PDURATION" => self.fin_pduration(args, ctx, depth),
            "RRI" => self.fin_rri(args, ctx, depth),
            "DOLLARDE" | "DOLLARFR" => self.fin_dollar_de_fr(name == "DOLLARDE", args, ctx, depth),
            _ => Err(FormulaError::Name),
        }
    }

    fn opt_num_arg(
        &self,
        args: &[Expr],
        idx: usize,
        default: f64,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<f64, FormulaError> {
        let Some(arg) = args.get(idx) else {
            return Ok(default);
        };
        if matches!(arg.peeled(), Expr::Missing) {
            return Ok(default);
        }
        match self.eval_expr_ctx(arg, ctx, depth) {
            EvaluatedCellValue::Error(e) => Err(e),
            EvaluatedCellValue::Empty => Ok(default),
            val => val.as_number().ok_or(FormulaError::Value),
        }
    }

    fn req_nums<const N: usize>(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<[f64; N], FormulaError> {
        let mut out = [0.0; N];
        for i in 0..N {
            out[i] = self.eval_arg_num(&args[i], ctx, depth)?;
        }
        Ok(out)
    }

    fn visit_cash_flows(
        &self,
        exprs: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
        mut on_cf: impl FnMut(f64) -> Result<(), FormulaError>,
    ) -> Result<(), FormulaError> {
        let mut push_cell = |v: EvaluatedCellValue| -> Result<(), FormulaError> {
            match v {
                EvaluatedCellValue::Error(e) => Err(e),
                EvaluatedCellValue::Number(n) if n.is_finite() => on_cf(n),
                EvaluatedCellValue::Number(_) => Err(FormulaError::Num),
                EvaluatedCellValue::Empty
                | EvaluatedCellValue::Text(_)
                | EvaluatedCellValue::Boolean(_) => Ok(()),
            }
        };
        for arg in exprs {
            let peeled = arg.peeled();
            if matches!(peeled, Expr::Missing) {
                push_cell(EvaluatedCellValue::Number(0.0))?;
                continue;
            }
            if let Expr::Array(lit) = peeled {
                for v in &lit.data {
                    push_cell(v.clone())?;
                }
                continue;
            }
            if self.extract_streaming_range_ctx(arg, ctx, depth)?.is_some()
                || self.matrix_expr(arg, ctx, depth)?.is_some()
            {
                self.visit_args_streaming(std::slice::from_ref(arg), ctx, depth, &mut push_cell)?;
            } else {
                let n = self.eval_arg_num(arg, ctx, depth)?;
                push_cell(EvaluatedCellValue::Number(n))?;
            }
        }
        Ok(())
    }

    fn collect_cash_flows(
        &self,
        exprs: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Vec<f64>, FormulaError> {
        let mut cfs = Vec::new();
        self.visit_cash_flows(exprs, ctx, depth, |n| {
            cfs.push(n);
            Ok(())
        })?;
        Ok(cfs)
    }

    fn fin_tvm(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> FinResult {
        check_arity(args, 3, 5)?;
        let [rate, nper, third] = self.req_nums(args, ctx, depth)?;
        let fourth = self.opt_num_arg(args, 3, 0.0, ctx, depth)?;
        let pay_type = normalize_pay_type(self.opt_num_arg(args, 4, 0.0, ctx, depth)?);
        let out = match name {
            "PMT" => calc_pmt(rate, nper, third, fourth, pay_type)?,
            "FV" => calc_fv(rate, nper, third, fourth, pay_type)?,
            _ => calc_pv(rate, nper, third, fourth, pay_type)?,
        };
        finite_num(out)
    }

    fn fin_ipmt_ppmt(
        &self,
        is_ipmt: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> FinResult {
        check_arity(args, 4, 6)?;
        let [rate, per, nper, pv] = self.req_nums(args, ctx, depth)?;
        let fv = self.opt_num_arg(args, 4, 0.0, ctx, depth)?;
        let pay_type = normalize_pay_type(self.opt_num_arg(args, 5, 0.0, ctx, depth)?);
        if per < 1.0 || per > nper || nper <= 0.0 {
            return Err(FormulaError::Num);
        }
        let pmt = calc_pmt(rate, nper, pv, fv, pay_type)?;
        let ipmt = if pay_type != 0.0 && per == 1.0 {
            0.0
        } else if pay_type != 0.0 {
            if rate == -1.0 {
                return Err(FormulaError::DivByZero);
            }
            calc_fv(rate, per - 1.0, pmt, pv, 1.0)? * rate / (1.0 + rate)
        } else {
            calc_fv(rate, per - 1.0, pmt, pv, 0.0)? * rate
        };
        finite_num(if is_ipmt { ipmt } else { pmt - ipmt })
    }

    fn fin_npv(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 2, MAX_CASHFLOW_ARGS)?;
        let rate = self.eval_arg_num(&args[0], ctx, depth)?;
        if !rate.is_finite() {
            return Err(FormulaError::Num);
        }
        if rate == -1.0 {
            return Err(FormulaError::DivByZero);
        }
        let inv = 1.0 / (1.0 + rate);
        let mut factor = inv;
        let mut sum = NeumaierSum::new();
        self.visit_cash_flows(&args[1..], ctx, depth, |c| {
            sum.add(c * factor);
            factor *= inv;
            Ok(())
        })?;
        finite_num(sum.total())
    }

    fn fin_irr(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 1, 2)?;
        let cfs = self.collect_cash_flows(&args[..1], ctx, depth)?;
        let guess = self.opt_num_arg(args, 1, DEFAULT_GUESS, ctx, depth)?;
        if cfs.is_empty() || !cfs.iter().any(|&v| v > 0.0) || !cfs.iter().any(|&v| v < 0.0) {
            return Err(FormulaError::Num);
        }
        let scale = cfs.iter().map(|c| c.abs()).sum::<f64>();
        let scale = if scale.is_finite() {
            scale
        } else {
            cfs.iter().map(|c| c.abs()).fold(0.0_f64, f64::max)
        };
        finite_num(solve_newton_brent(guess, scale, |r| irr_eval(&cfs, r))?)
    }

    fn fin_rate(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 3, 6)?;
        let [nper, pmt, pv] = self.req_nums(args, ctx, depth)?;
        let fv = self.opt_num_arg(args, 3, 0.0, ctx, depth)?;
        let pay_type = normalize_pay_type(self.opt_num_arg(args, 4, 0.0, ctx, depth)?);
        let guess = self.opt_num_arg(args, 5, DEFAULT_GUESS, ctx, depth)?;
        if !nper.is_finite() || nper <= 0.0 {
            return Err(FormulaError::Num);
        }
        let sum_scale = pv.abs() + (pmt * nper).abs() + fv.abs();
        let scale = if sum_scale.is_finite() {
            sum_scale
        } else {
            pv.abs().max((pmt * nper).abs()).max(fv.abs())
        };
        finite_num(solve_newton_brent(guess, scale, |r| {
            tvm_eval(nper, pmt, pv, fv, pay_type, r)
        })?)
    }

    fn fin_nper(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 3, 5)?;
        let [rate, pmt, pv] = self.req_nums(args, ctx, depth)?;
        let fv = self.opt_num_arg(args, 3, 0.0, ctx, depth)?;
        let pay_type = normalize_pay_type(self.opt_num_arg(args, 4, 0.0, ctx, depth)?);
        if rate <= -1.0 || !rate.is_finite() {
            return Err(FormulaError::Num);
        }
        if rate.abs() <= ZERO_RATE_EPS {
            return if pmt == 0.0 {
                Err(FormulaError::DivByZero)
            } else {
                finite_num(-(pv + fv) / pmt)
            };
        }
        let z = pmt * (1.0 + pay_type * rate) / rate;
        let denom = pv + z;
        if denom == 0.0 {
            return Err(FormulaError::DivByZero);
        }
        let ratio = (z - fv) / denom;
        if ratio <= 0.0 || !ratio.is_finite() {
            return Err(FormulaError::Num);
        }
        finite_num(ratio.ln() / rate.ln_1p())
    }

    fn fin_rate_conv(
        &self,
        is_effect: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> FinResult {
        check_arity(args, 2, 2)?;
        let [rate, npery_raw] = self.req_nums(args, ctx, depth)?;
        let npery = npery_raw.trunc();
        if !rate.is_finite() || !npery.is_finite() || rate <= 0.0 || npery < 1.0 {
            return Err(FormulaError::Num);
        }
        let out = if is_effect {
            (npery * (rate / npery).ln_1p()).exp_m1()
        } else {
            npery * (rate.ln_1p() / npery).exp_m1()
        };
        finite_num(out)
    }

    /// Closed-form `O(1)` `CUMIPMT` / `CUMPRINC` via non-positive exponentials, anchored by `calc_pmt` domain checks.
    fn fin_cum_ipmt_princ(
        &self,
        is_ipmt: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> FinResult {
        check_arity(args, 6, 6)?;
        let [rate, nper, pv, start_raw, end_raw, raw_type] = self.req_nums(args, ctx, depth)?;
        if !rate.is_finite()
            || !nper.is_finite()
            || !pv.is_finite()
            || !start_raw.is_finite()
            || !end_raw.is_finite()
            || !raw_type.is_finite()
            || rate <= 0.0
            || nper <= 0.0
            || pv <= 0.0
            || (raw_type != 0.0 && raw_type != 1.0)
        {
            return Err(FormulaError::Num);
        }
        let (start, end) = (start_raw.trunc(), end_raw.trunc());
        if start < 1.0 || end < 1.0 || start > end || end > nper {
            return Err(FormulaError::Num);
        }
        let pmt = calc_pmt(rate, nper, pv, 0.0, raw_type)?;
        let x = rate.ln_1p();
        let denom = -((-nper * x).exp_m1());
        if denom <= 0.0 || !denom.is_finite() {
            return Err(FormulaError::Num);
        }
        let cum_princ = if raw_type == 0.0 {
            let count = end - start + 1.0;
            -pv * (-(nper - end) * x).exp() * (-((-count * x).exp_m1())) / denom
        } else {
            let mut total = if start == 1.0 { pmt } else { 0.0 };
            let s_tail = start.max(2.0);
            if s_tail <= end {
                let count = end - s_tail + 1.0;
                total +=
                    -pv * (-((nper - end) + 1.0) * x).exp() * (-((-count * x).exp_m1())) / denom;
            }
            total
        };
        let out = if is_ipmt {
            (end - start + 1.0) * pmt - cum_princ
        } else {
            cum_princ
        };
        finite_num(out)
    }

    fn eval_cf_date_pairs(
        &self,
        cf_expr: &Expr,
        date_expr: &Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<(Vec<f64>, Vec<f64>), FormulaError> {
        let cf_vals = self.eval_range_vec(cf_expr, ctx, depth)?;
        let dt_vals = self.eval_range_vec(date_expr, ctx, depth)?;
        if cf_vals.len() != dt_vals.len() || cf_vals.is_empty() {
            return Err(FormulaError::Value);
        }
        let mut cfs = Vec::with_capacity(cf_vals.len());
        let mut dates = Vec::with_capacity(dt_vals.len());
        for (cv, dv) in cf_vals.into_iter().zip(dt_vals.into_iter()) {
            match (cv, dv) {
                (EvaluatedCellValue::Error(e), _) | (_, EvaluatedCellValue::Error(e)) => {
                    return Err(e);
                }
                (EvaluatedCellValue::Number(c), EvaluatedCellValue::Number(d)) => {
                    if !c.is_finite() || !d.is_finite() || d < 0.0 {
                        return Err(FormulaError::Num);
                    }
                    cfs.push(c);
                    dates.push(d.trunc());
                }
                (EvaluatedCellValue::Number(c), EvaluatedCellValue::Text(s)) => {
                    let d = parse_date_serial_locale(&s).ok_or(FormulaError::Value)?;
                    if !c.is_finite() || !d.is_finite() || d < 0.0 {
                        return Err(FormulaError::Num);
                    }
                    cfs.push(c);
                    dates.push(d.trunc());
                }
                (EvaluatedCellValue::Empty, EvaluatedCellValue::Empty) => {}
                _ => return Err(FormulaError::Value),
            }
        }
        if cfs.is_empty() {
            return Err(FormulaError::Value);
        }
        let d0 = dates[0];
        if dates.iter().any(|&d| d < d0) {
            return Err(FormulaError::Num);
        }
        Ok((cfs, dates))
    }

    fn fin_xnpv(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 3, 3)?;
        let rate = self.eval_arg_num(&args[0], ctx, depth)?;
        if !rate.is_finite() || rate <= -1.0 {
            return Err(FormulaError::Num);
        }
        let (cfs, dates) = self.eval_cf_date_pairs(&args[1], &args[2], ctx, depth)?;
        let d0 = dates[0];
        let neg_ln1p = -rate.ln_1p();
        let mut sum = NeumaierSum::new();
        for (&c, &d) in cfs.iter().zip(dates.iter()) {
            sum.add(c * (neg_ln1p * (d - d0) / DAYS_PER_YEAR_XIRR).exp());
        }
        finite_num(sum.total())
    }

    fn fin_xirr(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 2, 3)?;
        let (cfs, dates) = self.eval_cf_date_pairs(&args[0], &args[1], ctx, depth)?;
        let guess = self.opt_num_arg(args, 2, DEFAULT_GUESS, ctx, depth)?;
        if !cfs.iter().any(|&c| c > 0.0) || !cfs.iter().any(|&c| c < 0.0) {
            return Err(FormulaError::Num);
        }
        let d0 = dates[0];
        let years: Vec<f64> = dates
            .iter()
            .map(|&d| (d - d0) / DAYS_PER_YEAR_XIRR)
            .collect();
        let sum_scale = cfs.iter().map(|c| c.abs()).sum::<f64>();
        let scale = if sum_scale.is_finite() {
            sum_scale
        } else {
            cfs.iter().map(|c| c.abs()).fold(0.0_f64, f64::max)
        };
        finite_num(solve_newton_brent(guess, scale, |r| {
            xirr_eval(&cfs, &years, r)
        })?)
    }

    fn fin_mirr(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 3, 3)?;
        let cfs = self.collect_cash_flows(&args[..1], ctx, depth)?;
        let fin_rate = self.eval_arg_num(&args[1], ctx, depth)?;
        let reinv_rate = self.eval_arg_num(&args[2], ctx, depth)?;
        if !fin_rate.is_finite() || !reinv_rate.is_finite() {
            return Err(FormulaError::Num);
        }
        if fin_rate == -1.0 || reinv_rate == -1.0 {
            return Err(FormulaError::DivByZero);
        }
        let n = cfs.len();
        if n < 2 || !cfs.iter().any(|&c| c > 0.0) || !cfs.iter().any(|&c| c < 0.0) {
            return Err(FormulaError::DivByZero);
        }
        let (inv_fin, mul_reinv) = (1.0 / (1.0 + fin_rate), 1.0 + reinv_rate);
        let (mut neg_sum, mut pos_sum) = (NeumaierSum::new(), NeumaierSum::new());
        let (mut df, mut rf) = (1.0, 1.0);
        for &c in &cfs {
            if c < 0.0 {
                neg_sum.add(c * df);
            }
            df *= inv_fin;
        }
        for &c in cfs.iter().rev() {
            if c > 0.0 {
                pos_sum.add(c * rf);
            }
            rf *= mul_reinv;
        }
        let (neg_pv, pos_fv) = (neg_sum.total(), pos_sum.total());
        if neg_pv == 0.0 || pos_fv == 0.0 {
            return Err(FormulaError::DivByZero);
        }
        let ratio = -pos_fv / neg_pv;
        if ratio < 0.0 || !ratio.is_finite() {
            return Err(FormulaError::Num);
        }
        finite_num(ratio.powf(1.0 / (n - 1) as f64) - 1.0)
    }

    fn fin_pduration(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 3, 3)?;
        let [rate, pv, fv] = self.req_nums(args, ctx, depth)?;
        if !rate.is_finite()
            || !pv.is_finite()
            || !fv.is_finite()
            || rate <= 0.0
            || pv <= 0.0
            || fv <= 0.0
        {
            return Err(FormulaError::Num);
        }
        finite_num((fv.ln() - pv.ln()) / rate.ln_1p())
    }

    fn fin_rri(&self, args: &[Expr], ctx: &mut EvalContext<'_>, depth: usize) -> FinResult {
        check_arity(args, 3, 3)?;
        let [nper, pv, fv] = self.req_nums(args, ctx, depth)?;
        if !nper.is_finite() || !pv.is_finite() || !fv.is_finite() || nper <= 0.0 || pv == 0.0 {
            return Err(FormulaError::Num);
        }
        if fv == 0.0 {
            return finite_num(-1.0);
        }
        let ratio = fv / pv;
        if ratio < 0.0 || !ratio.is_finite() {
            return Err(FormulaError::Num);
        }
        finite_num((ratio.ln() / nper).exp_m1())
    }

    fn fin_dollar_de_fr(
        &self,
        to_decimal: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> FinResult {
        check_arity(args, 2, 2)?;
        let [dollar, fraction_raw] = self.req_nums(args, ctx, depth)?;
        if !dollar.is_finite() || !fraction_raw.is_finite() || fraction_raw < 0.0 {
            return Err(FormulaError::Num);
        }
        let q = fraction_raw.trunc();
        if q == 0.0 {
            return Err(FormulaError::DivByZero);
        }
        let mut exp = 0i32;
        let mut scale = 1.0_f64;
        while scale < q {
            exp += 1;
            if exp > 308 {
                return Err(FormulaError::Num);
            }
            scale = 10.0_f64.powi(exp);
            if !scale.is_finite() {
                return Err(FormulaError::Num);
            }
        }
        let sign = if dollar < 0.0 { -1.0 } else { 1.0 };
        let abs_val = dollar.abs();
        let whole = abs_val.trunc();
        let frac = abs_val - whole;
        let out = if to_decimal {
            sign * (whole + (frac * scale) / q)
        } else {
            sign * (whole + (frac * q) / scale)
        };
        finite_num(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(formula: &str) -> EvaluatedCellValue {
        SheetEngine::new("FinCleanRoom").evaluate_formula_str(formula)
    }

    fn assert_near(formula: &str, expected: f64, tol: f64) {
        match eval(formula) {
            EvaluatedCellValue::Number(actual) => assert!(
                (actual - expected).abs() <= tol,
                "{formula}: expected {expected} +/- {tol}, got {actual}"
            ),
            other => panic!("{formula}: expected Number({expected}), got {other:?}"),
        }
    }

    #[test]
    fn xnpv_xirr_mirr_cumipmt_cumprinc_openformula_parity() {
        let mut engine = SheetEngine::new("FinCleanRoom");
        for (cell, val) in [
            ("A1", "-10000"),
            ("A2", "2750"),
            ("A3", "4250"),
            ("A4", "3250"),
            ("A5", "2750"),
            ("B1", "=DATE(2008,1,1)"),
            ("B2", "=DATE(2008,3,1)"),
            ("B3", "=DATE(2008,10,30)"),
            ("B4", "=DATE(2009,2,15)"),
            ("B5", "=DATE(2009,4,1)"),
        ] {
            engine.set_cell(cell, val).unwrap();
        }
        let EvaluatedCellValue::Number(xnpv) =
            engine.evaluate_formula_str("=XNPV(0.09, A1:A5, B1:B5)")
        else {
            panic!("XNPV failed");
        };
        assert!((xnpv - 2086.647602031535).abs() < 1e-6);
        let EvaluatedCellValue::Number(xirr) = engine.evaluate_formula_str("=XIRR(A1:A5, B1:B5)")
        else {
            panic!("XIRR failed");
        };
        assert!((xirr - 0.373362535).abs() < 1e-5);
        let EvaluatedCellValue::Number(mirr) =
            engine.evaluate_formula_str("=MIRR(A1:A5, 0.1, 0.12)")
        else {
            panic!("MIRR failed");
        };
        assert!((mirr - 0.117313314127).abs() < 1e-9);

        assert_near(
            "=CUMIPMT(0.09/12, 30*12, 125000, 13, 24, 0)",
            -11135.232130750843,
            1e-6,
        );
        assert_near(
            "=CUMPRINC(0.09/12, 30*12, 125000, 13, 24, 0)",
            -934.1071234208765,
            1e-6,
        );
        assert_near("=CUMIPMT(0.09/12, 30*12, 125000, 1, 1, 1)", 0.0, 1e-12);
        assert_near(
            "=CUMPRINC(0.09/12, 30*12, 125000, 1, 360, 1) + CUMIPMT(0.09/12, 30*12, 125000, 1, 360, 1) - 360 * PMT(0.09/12, 30*12, 125000, 0, 1)",
            0.0,
            1e-6,
        );
    }

    #[test]
    fn tvm_irr_effect_nominal_dollarde_openformula_identities() {
        assert_near("=PMT(0.06/12, 12, 1200)", -103.27971564849895, 1e-10);
        assert_near("=PV(0.06/12, 12, PMT(0.06/12, 12, 1200))", 1200.0, 1e-9);
        assert_near(
            "=FV(0.06/12, 12, PMT(0.06/12, 12, 1200, 0, 1), 1200, 1)",
            0.0,
            1e-8,
        );
        assert_near("=NPER(0.06/12, PMT(0.06/12, 24, 5000), 5000)", 24.0, 1e-9);
        assert_near("=RATE(48, -200, 8000)", 0.007701472488212, 1e-9);
        assert_near(
            "=IRR({-70000, 12000, 15000, 18000, 21000, 26000})",
            0.086630948,
            1e-6,
        );
        assert_near("=EFFECT(0.0525, 4)", 0.05354266737075842, 1e-12);
        assert_near("=NOMINAL(EFFECT(0.0525, 4), 4)", 0.0525, 1e-12);
        assert_near("=PDURATION(0.025, 2000, 2200)", 3.8598661626226414, 1e-10);
        assert_near("=RRI(8, 10000, 11000)", 0.01198558, 1e-6);
        assert_near("=DOLLARDE(1.02, 16)", 1.125, 1e-12);
        assert_near("=DOLLARFR(1.125, 16)", 1.02, 1e-12);
        assert_near("=DOLLARDE(1.5, 10)", 1.5, 1e-12);
        assert_near("=DOLLARDE(1.005, 1000)", 1.005, 1e-12);
    }

    #[test]
    fn financial_solver_nan_boundary_and_fail_closed_checks() {
        assert_eq!(
            eval("=RATE(10, -100, -1000)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=RATE(10, 100, 1000, 0, 0, -1)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=IRR({100, 200, 300})"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=IRR({-100, -200, 50}, -1)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=XNPV(-1, {-100, 110}, {40000, 40365})"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=XNPV(0.1, {-100, 110}, {40365, 40000})"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=XIRR({-100, -200}, {40000, 40365})"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=XIRR({-100, 200}, {40365, 40000})"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=CUMIPMT(0, 12, 1000, 1, 12, 0)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=CUMIPMT(0.05, 12, 1000, 1, 12, 2)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=CUMPRINC(0.05, 12, 1000, 6, 5, 0)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=DOLLARDE(1.02, -1)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=DOLLARDE(1.02, 0)"),
            EvaluatedCellValue::Error(FormulaError::DivByZero)
        );
        assert_eq!(
            eval("=EFFECT(0.05, 0.5)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            eval("=NOMINAL(-0.05, 4)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        // Tiny cash-flow scale, degenerate zero RATE, DOLLARDE(x, 1), and missing NPV args
        assert_near("=IRR({-1E-12, 2E-12})", 1.0, 1e-12);
        assert_near("=RATE(10, 0, 0, 0)", 0.1, 1e-12);
        assert_near("=DOLLARDE(1.5, 1)", 1.5, 1e-12);
        assert_near("=DOLLARFR(1.5, 1)", 1.5, 1e-12);
        assert_eq!(
            eval("=DOLLARDE(1.5, 0.5)"),
            EvaluatedCellValue::Error(FormulaError::DivByZero)
        );
        assert_near("=NPV(0.1, 100, , 300)", 100.0 / 1.1 + 300.0 / 1.331, 1e-11);

        // Dynamic OFFSET / SEQUENCE / sparse whole-sheet range streaming
        let mut sheet = SheetEngine::new("DynStream");
        sheet.set_cell("A1", "-100").unwrap();
        sheet.set_cell("A2", "60").unwrap();
        sheet.set_cell("A3", "60").unwrap();
        let dyn_npv = match sheet.evaluate_formula_str("=NPV(0.1, OFFSET(A1, 1, 0, 2, 1))") {
            EvaluatedCellValue::Number(n) => n,
            other => panic!("unexpected OFFSET NPV result: {other:?}"),
        };
        assert!((dyn_npv - (60.0 / 1.1 + 60.0 / 1.21)).abs() < 1e-11);
        assert!(matches!(
            sheet.evaluate_formula_str("=IRR(OFFSET(A1, 0, 0, 3, 1))"),
            EvaluatedCellValue::Number(n) if (n - 0.1306623862918075).abs() < 1e-9
        ));
        assert!(matches!(
            sheet.evaluate_formula_str("=NPV(0.1, SEQUENCE(3, 1, 100, 100))"),
            EvaluatedCellValue::Number(n) if (n - (100.0 / 1.1 + 200.0 / 1.21 + 300.0 / 1.331)).abs() < 1e-10
        ));
        assert!(matches!(
            sheet.evaluate_formula_str("=NPV(0.1, A2:XFD1048576)"),
            EvaluatedCellValue::Number(n) if (n - dyn_npv).abs() < 1e-11
        ));
    }
}
