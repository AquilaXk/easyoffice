//! Clean-room numerical solvers and time-value-of-money primitives shared across
//! `functions_fin`, `functions_bond`, and `functions_odd`.
//!
//! Algorithms implemented directly from OASIS OpenFormula 1.3 §6.12 and R. P. Brent (1973)
//! *Algorithms for Minimization without Derivatives* (Van Wijngaarden-Dekker-Brent root-finder).

use crate::FormulaError;

pub(crate) const ZERO_RATE_EPS: f64 = 1e-12;
const SERIES_EPS: f64 = 1e-7;
const DERIV_EPS: f64 = 1e-18;
pub(crate) const MAX_SOLVER_ITERS: usize = 100;
const BRENT_MAX_ITERS: usize = 120;
pub(crate) const RATE_MIN: f64 = -1.0 + 1e-9;
pub(crate) const RATE_MAX: f64 = 1.0e6;
pub(crate) const DEFAULT_GUESS: f64 = 0.1;
const SOLVER_TOL: f64 = 1e-13;
const RESIDUAL_TOL_SCALE: f64 = 1e-6;
pub(crate) const GUESS_BRACKET_STEPS: usize = 60;
const BOND_SOLVER_EPS: f64 = 1e-7;

const RATE_BRACKETS: [f64; 29] = [
    -0.999_99,
    -0.999,
    -0.99,
    -0.95,
    -0.9,
    -0.8,
    -0.6,
    -0.4,
    -0.2,
    -0.1,
    -0.05,
    -0.01,
    -1e-5,
    0.0,
    1e-5,
    0.01,
    0.05,
    0.1,
    0.25,
    0.5,
    1.0,
    2.0,
    5.0,
    10.0,
    50.0,
    500.0,
    10_000.0,
    100_000.0,
    1_000_000.0,
];

const YIELD_BRACKETS: [f64; 24] = [
    -0.999_99, -0.999, -0.99, -0.95, -0.9, -0.8, -0.6, -0.4, -0.2, -0.1, -0.05, 0.0, 0.05, 0.1,
    0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 50.0, 100.0, 1_000.0, 10_000.0,
];

/// Neumaier compensated summation for discounted cash-flow series.
pub(crate) struct NeumaierSum {
    sum: f64,
    comp: f64,
}

impl NeumaierSum {
    #[inline]
    pub(crate) fn new() -> Self {
        Self {
            sum: 0.0,
            comp: 0.0,
        }
    }

    #[inline]
    pub(crate) fn add(&mut self, value: f64) {
        let next = self.sum + value;
        if self.sum.abs() >= value.abs() {
            self.comp += (self.sum - next) + value;
        } else {
            self.comp += (value - next) + self.sum;
        }
        self.sum = next;
    }

    #[inline]
    pub(crate) fn total(self) -> f64 {
        self.sum + self.comp
    }
}

/// R. P. Brent's safeguarded root-finder (1973) on bracket `[a, b]` with `f(a) * f(b) <= 0`.
pub(crate) fn brent_solve(
    mut a: f64,
    mut b: f64,
    tol: f64,
    max_iter: usize,
    f: &dyn Fn(f64) -> Result<Option<f64>, FormulaError>,
) -> Result<Option<f64>, FormulaError> {
    let Some(mut fa) = f(a)? else {
        return Ok(None);
    };
    let Some(mut fb) = f(b)? else {
        return Ok(None);
    };
    if !fa.is_finite() || !fb.is_finite() {
        return Ok(None);
    }
    if fa == 0.0 {
        return Ok(Some(a));
    }
    if fb == 0.0 {
        return Ok(Some(b));
    }
    if (fa > 0.0 && fb > 0.0) || (fa < 0.0 && fb < 0.0) {
        return Ok(None);
    }
    let (mut c, mut fc) = (a, fa);
    let mut d = b - a;
    let mut e = d;
    for _ in 0..max_iter {
        if (fb > 0.0 && fc > 0.0) || (fb < 0.0 && fc < 0.0) {
            c = a;
            fc = fa;
            d = b - a;
            e = d;
        }
        if fc.abs() < fb.abs() {
            (a, b, c) = (b, c, b);
            (fa, fb, fc) = (fb, fc, fb);
        }
        let tol1 = 2.0 * f64::EPSILON * b.abs() + 0.5 * tol;
        let xm = 0.5 * (c - b);
        if xm.abs() <= tol1 || fb == 0.0 {
            return Ok(Some(b));
        }
        if e.abs() >= tol1 && fa.abs() > fb.abs() {
            let s = fb / fa;
            let (p, q) = if (a - c).abs() <= f64::EPSILON {
                (2.0 * xm * s, 1.0 - s)
            } else {
                let (q1, r1) = (fa / fc, fb / fc);
                (
                    s * (2.0 * xm * q1 * (q1 - r1) - (b - a) * (r1 - 1.0)),
                    (q1 - 1.0) * (r1 - 1.0) * (s - 1.0),
                )
            };
            let (p, q) = if p > 0.0 { (p, -q) } else { (-p, q) };
            let min_bound = (3.0 * xm * q - (tol1 * q).abs()).min((e * q).abs());
            if 2.0 * p < min_bound && q != 0.0 {
                e = d;
                d = p / q;
            } else {
                d = xm;
                e = xm;
            }
        } else {
            d = xm;
            e = xm;
        }
        (a, fa) = (b, fb);
        b += if d.abs() > tol1 {
            d
        } else if xm >= 0.0 {
            tol1
        } else {
            -tol1
        };
        let Some(next_fb) = f(b)? else {
            return Ok(None);
        };
        if !next_fb.is_finite() {
            return Ok(None);
        }
        fb = next_fb;
    }
    Ok(Some(b))
}

/// Runs safeguarded Newton-Raphson from `guess`, falling back to grid bracketing + Brent.
pub(crate) fn solve_newton_brent(
    guess: f64,
    scale: f64,
    eval_fn: impl Fn(f64) -> Option<(f64, f64)>,
) -> Result<f64, FormulaError> {
    if !guess.is_finite() || guess <= RATE_MIN || !scale.is_finite() || scale < 0.0 {
        return Err(FormulaError::Num);
    }
    let abs_scale = scale.max(f64::MIN_POSITIVE);
    let check_root =
        |r: f64| -> bool { eval_fn(r).is_some_and(|(v, _)| v.abs() <= scale * RESIDUAL_TOL_SCALE) };
    let mut r = guess;
    for _ in 0..MAX_SOLVER_ITERS {
        let Some((v, dv)) = eval_fn(r) else {
            break;
        };
        if v.abs() <= scale * SOLVER_TOL {
            return Ok(r);
        }
        if dv.abs() <= DERIV_EPS * abs_scale {
            break;
        }
        let step = v / dv;
        let next = r - step;
        if !next.is_finite() || next <= RATE_MIN || next > RATE_MAX {
            break;
        }
        r = next;
        if step.abs() <= SOLVER_TOL * (1.0 + r.abs()) && check_root(r) {
            return Ok(r);
        }
    }
    let mut prev: Option<(f64, f64)> = None;
    for &x in &RATE_BRACKETS {
        let y = eval_fn(x).map_or(f64::NAN, |(v, _)| v);
        if y.is_finite() {
            if y == 0.0 {
                return Ok(x);
            }
            if let Some((px, py)) = prev {
                if (py > 0.0 && y < 0.0) || (py < 0.0 && y > 0.0) {
                    if let Ok(Some(root)) = brent_solve(px, x, SOLVER_TOL, BRENT_MAX_ITERS, &|z| {
                        Ok(eval_fn(z).map(|(v, _)| v))
                    }) {
                        if check_root(root) {
                            return Ok(root);
                        }
                    }
                }
            }
            prev = Some((x, y));
        } else {
            prev = None;
        }
    }
    Err(FormulaError::Num)
}

/// Safeguarded central-difference Newton + expanding bracket search + Brent's method over `(-1, +inf)`
/// for bond/odd-period yield equations `f(y) = 0`.
pub(crate) fn solve_rate_by_guess(
    guess: f64,
    f: &dyn Fn(f64) -> Result<f64, FormulaError>,
) -> Result<f64, FormulaError> {
    if !guess.is_finite() {
        return Err(FormulaError::Num);
    }
    let mut x = guess;
    for _ in 0..MAX_SOLVER_ITERS {
        if x <= -1.0 + BOND_SOLVER_EPS {
            break;
        }
        let fx = f(x)?;
        if fx.abs() <= BOND_SOLVER_EPS {
            return Ok(x);
        }
        let h = (BOND_SOLVER_EPS * (1.0 + x.abs())).min(0.25 * (x + 1.0));
        let deriv = (f(x + h)? - f(x - h)?) / (2.0 * h);
        if !deriv.is_finite() || deriv.abs() < 1e-15 {
            break;
        }
        let next = x - fx / deriv;
        if !next.is_finite() || next <= -1.0 {
            break;
        }
        let delta = (next - x).abs();
        x = next;
        if delta <= BOND_SOLVER_EPS {
            let check = f(x)?;
            if check.is_finite() && check.abs() <= 1e-4 {
                return Ok(x);
            }
        }
    }
    bracket_and_brent_root(guess, f)
}

pub(crate) fn bracket_and_brent_root(
    guess: f64,
    f: &dyn Fn(f64) -> Result<f64, FormulaError>,
) -> Result<f64, FormulaError> {
    const MIN_YIELD: f64 = -1.0;
    const GROW_FACTOR: f64 = 1.6;
    if guess > MIN_YIELD && guess < f64::MAX {
        let mut lo = (guess - 0.01).max(MIN_YIELD + BOND_SOLVER_EPS);
        let mut hi = guess + 0.01;
        for _ in 0..GUESS_BRACKET_STEPS {
            lo = lo.max(MIN_YIELD + BOND_SOLVER_EPS);
            let f_lo = match f(lo) {
                Ok(v) => v,
                Err(FormulaError::Num) => break,
                Err(e) => return Err(e),
            };
            if f_lo.abs() <= BOND_SOLVER_EPS {
                return Ok(lo);
            }
            let f_hi = match f(hi) {
                Ok(v) => v,
                Err(FormulaError::Num) => break,
                Err(e) => return Err(e),
            };
            if f_hi.abs() <= BOND_SOLVER_EPS {
                return Ok(hi);
            }
            if !f_lo.is_finite() || !f_hi.is_finite() {
                break;
            }
            if (f_lo > 0.0 && f_hi < 0.0) || (f_lo < 0.0 && f_hi > 0.0) {
                if let Some(root) =
                    brent_solve(lo, hi, 1e-12, BRENT_MAX_ITERS, &|z| Ok(Some(f(z)?)))?
                {
                    let res = f(root)?;
                    if res.is_finite() && res.abs() <= 1e-4 {
                        return Ok(root);
                    }
                }
                break;
            }
            let span = hi - lo;
            if !span.is_finite() {
                break;
            }
            lo -= GROW_FACTOR * span;
            hi += GROW_FACTOR * span;
        }
    }
    let mut prev: Option<(f64, f64)> = None;
    for &x in &YIELD_BRACKETS {
        let y = match f(x) {
            Ok(v) if v.is_finite() => v,
            Ok(_) | Err(FormulaError::Num) => {
                prev = None;
                continue;
            }
            Err(e) => return Err(e),
        };
        if y.abs() <= BOND_SOLVER_EPS {
            return Ok(x);
        }
        if let Some((px, py)) = prev {
            if (py > 0.0 && y < 0.0) || (py < 0.0 && y > 0.0) {
                if let Some(root) =
                    brent_solve(px, x, 1e-12, BRENT_MAX_ITERS, &|z| Ok(Some(f(z)?)))?
                {
                    let res = f(root)?;
                    if res.is_finite() && res.abs() <= 1e-4 {
                        return Ok(root);
                    }
                }
            }
        }
        prev = Some((x, y));
    }
    Err(FormulaError::Num)
}

/// Computes `((1+r)^n, ((1+r)^n - 1)/r)` cleanly via `ln_1p`/`exp_m1` and Taylor near `r*n = 0`.
pub(crate) fn compound_and_annuity(rate: f64, nper: f64) -> Result<(f64, f64), FormulaError> {
    if !rate.is_finite() || !nper.is_finite() {
        return Err(FormulaError::Num);
    }
    if rate == 0.0 || (rate.abs() <= ZERO_RATE_EPS && (nper * rate).abs() <= ZERO_RATE_EPS) {
        return Ok((1.0 + nper * rate, nper));
    }
    if rate > -1.0 {
        let x = nper * rate.ln_1p();
        let comp = x.exp();
        if !comp.is_finite() {
            return Err(FormulaError::Num);
        }
        let ann = if rate.abs() <= SERIES_EPS && (nper * rate).abs() <= 1e-4 {
            let (n1, n2) = (nper - 1.0, nper - 2.0);
            nper * (1.0 + 0.5 * n1 * rate * (1.0 + n2 * rate / 3.0))
        } else {
            x.exp_m1() / rate
        };
        return if ann.is_finite() {
            Ok((comp, ann))
        } else {
            Err(FormulaError::Num)
        };
    }
    if rate == -1.0 {
        return if nper == 0.0 {
            Ok((1.0, 0.0))
        } else if nper > 0.0 {
            Ok((0.0, 1.0))
        } else {
            Err(FormulaError::DivByZero)
        };
    }
    if nper.fract() != 0.0 {
        return Err(FormulaError::Num);
    }
    let comp = (1.0 + rate).powf(nper);
    let ann = (comp - 1.0) / rate;
    if comp.is_finite() && ann.is_finite() {
        Ok((comp, ann))
    } else {
        Err(FormulaError::Num)
    }
}

pub(crate) fn calc_pmt(
    rate: f64,
    nper: f64,
    pv: f64,
    fv: f64,
    pay_type: f64,
) -> Result<f64, FormulaError> {
    if nper == 0.0 {
        return Err(FormulaError::Num);
    }
    if rate == -1.0 && nper > 0.0 && pay_type != 0.0 {
        return Err(FormulaError::DivByZero);
    }
    let (comp, ann) = compound_and_annuity(rate, nper)?;
    let denom = (1.0 + pay_type * rate) * ann;
    if denom == 0.0 {
        return Err(FormulaError::DivByZero);
    }
    let pmt = -(pv * comp + fv) / denom;
    if pmt.is_finite() {
        Ok(pmt)
    } else {
        Err(FormulaError::Num)
    }
}

pub(crate) fn calc_fv(
    rate: f64,
    nper: f64,
    pmt: f64,
    pv: f64,
    pay_type: f64,
) -> Result<f64, FormulaError> {
    let (comp, ann) = compound_and_annuity(rate, nper)?;
    let fv = -(pv * comp + pmt * (1.0 + pay_type * rate) * ann);
    if fv.is_finite() {
        Ok(fv)
    } else {
        Err(FormulaError::Num)
    }
}

pub(crate) fn calc_pv(
    rate: f64,
    nper: f64,
    pmt: f64,
    fv: f64,
    pay_type: f64,
) -> Result<f64, FormulaError> {
    if rate == -1.0 {
        return Err(FormulaError::DivByZero);
    }
    let (comp, ann) = compound_and_annuity(rate, nper)?;
    if comp == 0.0 {
        return Err(FormulaError::DivByZero);
    }
    let pv = -(fv + pmt * (1.0 + pay_type * rate) * ann) / comp;
    if pv.is_finite() {
        Ok(pv)
    } else {
        Err(FormulaError::Num)
    }
}

pub(crate) fn irr_eval(cfs: &[f64], rate: f64) -> Option<(f64, f64)> {
    if rate <= RATE_MIN || rate > RATE_MAX {
        return None;
    }
    let inv = 1.0 / (1.0 + rate);
    if !inv.is_finite() {
        return None;
    }
    let (mut val, mut d_dx) = (0.0, 0.0);
    for &c in cfs.iter().rev() {
        d_dx = d_dx * inv + val;
        val = val * inv + c;
    }
    let deriv = -d_dx * inv * inv;
    if val.is_finite() && deriv.is_finite() {
        Some((val, deriv))
    } else {
        None
    }
}

pub(crate) fn xirr_eval(cfs: &[f64], years: &[f64], rate: f64) -> Option<(f64, f64)> {
    if rate <= RATE_MIN || rate > RATE_MAX {
        return None;
    }
    let neg_ln1p = -rate.ln_1p();
    let inv_u = 1.0 / (1.0 + rate);
    let (mut sum, mut d_sum) = (NeumaierSum::new(), NeumaierSum::new());
    for (&c, &t) in cfs.iter().zip(years.iter()) {
        let df = (neg_ln1p * t).exp();
        if !df.is_finite() {
            return None;
        }
        let term = c * df;
        sum.add(term);
        d_sum.add(-t * term);
    }
    let (val, deriv) = (sum.total(), d_sum.total() * inv_u);
    if val.is_finite() && deriv.is_finite() {
        Some((val, deriv))
    } else {
        None
    }
}

pub(crate) fn tvm_eval(
    n: f64,
    pmt: f64,
    pv: f64,
    fv: f64,
    pay_type: f64,
    r: f64,
) -> Option<(f64, f64)> {
    if r <= RATE_MIN || r > RATE_MAX {
        return None;
    }
    let ln1p_r = r.ln_1p();
    let comp = (n * ln1p_r).exp();
    if !comp.is_finite() {
        return None;
    }
    let d_comp = n * comp / (1.0 + r);
    let (ann, d_ann) = if r.abs() <= SERIES_EPS && (n * r).abs() <= 1e-4 {
        let (n1, n2, n3) = (n - 1.0, n - 2.0, n - 3.0);
        (
            n + 0.5 * n * n1 * r + (n * n1 * n2 / 6.0) * r * r,
            0.5 * n * n1 + (n * n1 * n2 / 3.0) * r + (n * n1 * n2 * n3 / 8.0) * r * r,
        )
    } else {
        (
            (n * ln1p_r).exp_m1() / r,
            (r * d_comp - (comp - 1.0)) / (r * r),
        )
    };
    let factor = 1.0 + pay_type * r;
    let f_val = pv * comp + pmt * factor * ann + fv;
    let d_val = pv * d_comp + pmt * (pay_type * ann + factor * d_ann);
    if f_val.is_finite() && d_val.is_finite() {
        Some((f_val, d_val))
    } else {
        None
    }
}
