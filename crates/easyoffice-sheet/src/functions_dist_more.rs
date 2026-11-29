//! Continuous and discrete statistical distribution evaluators per OASIS OpenFormula 1.3 §6.18
//! and NIST DLMF Chapter 8:
//! `F.DIST`, `F.DIST.RT`, `F.INV`, `F.INV.RT`, `EXPON.DIST`, `WEIBULL.DIST`, `LOGNORM.DIST`,
//! `LOGNORM.INV`, `POISSON.DIST`, `NEGBINOM.DIST`, `HYPGEOM.DIST`, `BINOM.DIST.RANGE`,
//! `CONFIDENCE.NORM`, `CONFIDENCE.T`, and legacy names (`FDIST`, `FINV`, `EXPONDIST`, `WEIBULL`,
//! `LOGNORMDIST`, `LOGINV`, `POISSON`, `NEGBINOMDIST`, `HYPGEOMDIST`, `CONFIDENCE`).

use crate::functions_dist::{degrees, dist_value, ln_choose, need, opt, std_normal_cdf, Num};
use crate::special::{beta_regularized, gamma_regularized, invert, ln_beta, ln_gamma, Monotone};
use crate::FormulaError;
use std::f64::consts::PI;

const MAX_SUM_TERMS: f64 = 20_000_000.0;
const NEGLIGIBLE: f64 = 1e-18;
const BINOM_SPAN_LIMIT: f64 = 1_000_000.0;

pub(crate) fn spec(name: &str) -> Option<(usize, usize, Option<usize>)> {
    Some(match name {
        "F.DIST" | "LOGNORM.DIST" | "WEIBULL.DIST" | "WEIBULL" => (4, 4, Some(3)),
        "EXPON.DIST" | "EXPONDIST" | "POISSON.DIST" | "POISSON" => (3, 3, Some(2)),
        "LOGNORMDIST" | "CONFIDENCE.NORM" | "CONFIDENCE" | "CONFIDENCE.T" | "F.DIST.RT"
        | "FDIST" | "F.INV" | "F.INV.RT" | "FINV" | "LOGNORM.INV" | "LOGINV" => (3, 3, None),
        "NEGBINOM.DIST" => (4, 4, Some(3)),
        "NEGBINOMDIST" => (3, 3, None),
        "HYPGEOM.DIST" => (5, 5, Some(4)),
        "HYPGEOMDIST" => (4, 4, None),
        "BINOM.DIST.RANGE" => (3, 4, None),
        _ => return None,
    })
}

/// Snedecor's F cumulative distribution `I_{d1*x / (d1*x + d2)}(d1/2, d2/2)`.
pub(crate) fn f_cdf(x: f64, d1: f64, d2: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        beta_regularized(0.5 * d1, 0.5 * d2, (d1 * x) / (d1 * x + d2))
    }
}

/// Right-tail Snedecor's F survival probability `I_{d2 / (d2 + d1*x)}(d2/2, d1/2)`.
pub(crate) fn f_sf(x: f64, d1: f64, d2: f64) -> f64 {
    if x <= 0.0 {
        1.0
    } else {
        beta_regularized(0.5 * d2, 0.5 * d1, d2 / (d2 + d1 * x))
    }
}

fn eval_f_family(name: &str, a: &[f64]) -> Num {
    let (arg0, d1, d2) = (a[0], degrees(a[1])?, degrees(a[2])?);
    let cdf_mode = opt(a, 3, 1.0) != 0.0;
    match name {
        "F.DIST" | "F.DIST.RT" | "FDIST" => {
            need(arg0 >= 0.0)?;
            if name != "F.DIST" {
                return Ok(f_sf(arg0, d1, d2));
            }
            if cdf_mode {
                return Ok(f_cdf(arg0, d1, d2));
            }
            if arg0 == 0.0 {
                return if d1 < 2.0 {
                    Err(FormulaError::Num)
                } else if d1 == 2.0 {
                    Ok(1.0)
                } else {
                    Ok(0.0)
                };
            }
            let (h1, h2) = (0.5 * d1, 0.5 * d2);
            let log_pdf = h1 * d1.ln() + h2 * d2.ln() + (h1 - 1.0) * arg0.ln()
                - (h1 + h2) * (d1 * arg0 + d2).ln()
                - ln_beta(h1, h2);
            Ok(log_pdf.exp())
        }
        _ => {
            need(arg0 > 0.0 && arg0 < 1.0)?;
            let right_tail = name != "F.INV";
            if right_tail {
                Ok(invert(
                    |x| f_sf(x, d1, d2),
                    arg0,
                    (0.0, f64::INFINITY),
                    1.0,
                    Monotone::Decreasing,
                ))
            } else {
                Ok(invert(
                    |x| f_cdf(x, d1, d2),
                    arg0,
                    (0.0, f64::INFINITY),
                    1.0,
                    Monotone::Increasing,
                ))
            }
        }
    }
}

fn eval_expon(x: f64, lambda: f64, cumulative: bool) -> Num {
    need(x >= 0.0 && lambda > 0.0)?;
    let lx = lambda * x;
    Ok(if cumulative {
        -((-lx).exp_m1())
    } else {
        lambda * (-lx).exp()
    })
}

fn eval_weibull(x: f64, alpha: f64, beta: f64, cumulative: bool) -> Num {
    need(x >= 0.0 && alpha > 0.0 && beta > 0.0)?;
    let z = x / beta;
    let z_a = z.powf(alpha);
    Ok(if cumulative {
        -((-z_a).exp_m1())
    } else if x == 0.0 {
        if alpha < 1.0 {
            return Err(FormulaError::Num);
        } else if alpha == 1.0 {
            1.0 / beta
        } else {
            0.0
        }
    } else {
        (alpha / beta) * z.powf(alpha - 1.0) * (-z_a).exp()
    })
}

fn eval_lognorm(x: f64, mu: f64, sigma: f64, cumulative: bool) -> Num {
    need(x > 0.0 && sigma > 0.0)?;
    let z = (x.ln() - mu) / sigma;
    Ok(if cumulative {
        std_normal_cdf(z)
    } else {
        (-0.5 * z * z).exp() / (x * sigma * (2.0 * PI).sqrt())
    })
}

fn eval_poisson(k_raw: f64, mean: f64, cumulative: bool) -> Num {
    let k = k_raw.trunc();
    need(k >= 0.0 && mean >= 0.0)?;
    if mean == 0.0 {
        return Ok(if cumulative || k == 0.0 { 1.0 } else { 0.0 });
    }
    if !cumulative {
        Ok((k * mean.ln() - mean - ln_gamma(k + 1.0)).exp())
    } else {
        Ok(gamma_regularized(k + 1.0, mean).1)
    }
}

fn eval_negbinom(f_raw: f64, s_raw: f64, p: f64, cumulative: bool) -> Num {
    let f = f_raw.trunc();
    let s = s_raw.trunc();
    need(f >= 0.0 && s >= 1.0 && (0.0..=1.0).contains(&p))?;
    if p == 1.0 {
        return Ok(if f == 0.0 || cumulative { 1.0 } else { 0.0 });
    }
    if p == 0.0 {
        return Ok(0.0);
    }
    if !cumulative {
        Ok((ln_choose(f + s - 1.0, f) + s * p.ln() + f * (1.0 - p).ln()).exp())
    } else {
        // CDF at `f` failures equals regularized incomplete beta `I_p(s, f + 1)`.
        Ok(beta_regularized(s, f + 1.0, p))
    }
}

/// Mode-centered ratio walk for `HYPGEOM.DIST(k, n, M, N, cumulative)` ensuring numerical
/// stability and `MAX_SUM_TERMS` termination bounds.
fn eval_hypergeom(k_raw: f64, n_raw: f64, m_raw: f64, pop_raw: f64, cumulative: bool) -> Num {
    const MAX_POPULATION: f64 = 1e10;
    let (k, n, m, pop) = (k_raw.trunc(), n_raw.trunc(), m_raw.trunc(), pop_raw.trunc());
    need(
        k >= 0.0
            && n > 0.0
            && m >= 0.0
            && pop > 0.0
            && pop <= MAX_POPULATION
            && n <= pop
            && m <= pop,
    )?;
    let lo = (n + m - pop).max(0.0);
    let hi = n.min(m);
    if k > hi {
        return Err(FormulaError::Num);
    }
    if !cumulative {
        if k < lo {
            return Ok(0.0);
        }
        return Ok((ln_choose(m, k) + ln_choose(pop - m, n - k) - ln_choose(pop, n)).exp());
    }
    need(k >= lo)?;
    if k >= hi {
        return Ok(1.0);
    }
    let pmf = |j: f64| (ln_choose(m, j) + ln_choose(pop - m, n - j) - ln_choose(pop, n)).exp();
    let span = k - lo + 1.0;
    need(span <= MAX_SUM_TERMS)?;

    let mode = (((n + 1.0) * (m + 1.0)) / (pop + 2.0)).floor().clamp(lo, k);
    let mut sum = pmf(mode);
    if sum > 0.0 {
        let (mut term, mut j) = (sum, mode);
        while j < k {
            term *= (n - j) * (m - j) / ((j + 1.0) * (pop - m - n + j + 1.0));
            sum += term;
            if term <= sum * NEGLIGIBLE {
                break;
            }
            j += 1.0;
        }
        (term, j) = (pmf(mode), mode);
        while j > lo {
            let next_j = j - 1.0;
            term *= (j * (pop - m - n + j)) / ((n - next_j) * (m - next_j));
            sum += term;
            if term <= sum * NEGLIGIBLE {
                break;
            }
            j = next_j;
        }
    } else {
        for i in (lo as i64)..=(k as i64) {
            sum += pmf(i as f64);
        }
    }
    Ok(sum.clamp(0.0, 1.0))
}

fn eval_binom_range(trials_raw: f64, p: f64, s1_raw: f64, s2_opt: f64) -> Num {
    let trials = trials_raw.trunc();
    let s1 = s1_raw.trunc();
    let s2 = if s2_opt.is_nan() { s1 } else { s2_opt.trunc() };
    need(trials >= 0.0 && (0.0..=1.0).contains(&p) && s1 >= 0.0 && s2 >= s1 && s2 <= trials)?;
    if p == 0.0 {
        return Ok(if s1 == 0.0 { 1.0 } else { 0.0 });
    }
    if p == 1.0 {
        return Ok(if s2 == trials { 1.0 } else { 0.0 });
    }
    let pmf = |k: f64| (ln_choose(trials, k) + k * p.ln() + (trials - k) * (1.0 - p).ln()).exp();
    if s2 - s1 <= BINOM_SPAN_LIMIT {
        let mut total = 0.0;
        for k in (s1 as i64)..=(s2 as i64) {
            total += pmf(k as f64);
        }
        return Ok(total.clamp(0.0, 1.0));
    }
    let cdf_hi = dist_value("BINOM.DIST", &[s2, trials, p, 1.0])?;
    let cdf_lo = if s1 == 0.0 {
        0.0
    } else {
        dist_value("BINOM.DIST", &[s1 - 1.0, trials, p, 1.0])?
    };
    Ok((cdf_hi - cdf_lo).clamp(0.0, 1.0))
}

fn eval_confidence(alpha: f64, stddev: f64, size_raw: f64, student_t: bool) -> Num {
    let n = size_raw.trunc();
    need(alpha > 0.0 && alpha < 1.0 && stddev > 0.0)?;
    if student_t {
        need(n >= 2.0)?;
        let critical = dist_value("T.INV.2T", &[alpha, n - 1.0])?;
        Ok(critical * stddev / n.sqrt())
    } else {
        need(n >= 1.0)?;
        let critical = -dist_value("NORM.S.INV", &[alpha * 0.5])?;
        Ok(critical * stddev / n.sqrt())
    }
}

pub(crate) fn value(name: &str, a: &[f64]) -> Num {
    match name {
        "F.DIST" | "F.DIST.RT" | "FDIST" | "F.INV" | "F.INV.RT" | "FINV" => eval_f_family(name, a),
        "EXPON.DIST" | "EXPONDIST" => eval_expon(a[0], a[1], a[2] != 0.0),
        "WEIBULL.DIST" | "WEIBULL" => eval_weibull(a[0], a[1], a[2], a[3] != 0.0),
        "LOGNORM.DIST" => eval_lognorm(a[0], a[1], a[2], a[3] != 0.0),
        "LOGNORMDIST" => eval_lognorm(a[0], a[1], a[2], true),
        "LOGNORM.INV" | "LOGINV" => {
            need(a[0] > 0.0 && a[0] < 1.0 && a[2] > 0.0)?;
            let z = dist_value("NORM.S.INV", &[a[0]])?;
            Ok((a[1] + a[2] * z).exp())
        }
        "POISSON.DIST" | "POISSON" => eval_poisson(a[0], a[1], a[2] != 0.0),
        "NEGBINOM.DIST" => eval_negbinom(a[0], a[1], a[2], a[3] != 0.0),
        "NEGBINOMDIST" => eval_negbinom(a[0], a[1], a[2], false),
        "HYPGEOM.DIST" => eval_hypergeom(a[0], a[1], a[2], a[3], a[4] != 0.0),
        "HYPGEOMDIST" => eval_hypergeom(a[0], a[1], a[2], a[3], false),
        "BINOM.DIST.RANGE" => eval_binom_range(a[0], a[1], a[2], opt(a, 3, f64::NAN)),
        "CONFIDENCE.NORM" | "CONFIDENCE" => eval_confidence(a[0], a[1], a[2], false),
        _ => eval_confidence(a[0], a[1], a[2], true),
    }
}
