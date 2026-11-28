//! Cleanroom special functions for probability distribution evaluation: log-gamma via asymptotic
//! expansion in inverse powers (NIST DLMF §5.11.1) with exact upward recurrence, regularized
//! incomplete gamma via power series (NIST §8.7.1) and modified Lentz continued fraction (§8.9.2),
//! regularized incomplete beta via NIST §8.17.22 continued fraction, and monotone-CDF bisection.

use std::f64::consts::PI;

const HALF_LN_2PI: f64 = 0.918_938_533_204_672_7;
const ASYMP_CUTOFF: f64 = 12.0;
const ASYMP_COEFFS: [f64; 8] = [
    1.0 / 12.0,
    -1.0 / 360.0,
    1.0 / 1_260.0,
    -1.0 / 1_680.0,
    1.0 / 1_188.0,
    -691.0 / 360_360.0,
    1.0 / 156.0,
    -3_617.0 / 122_400.0,
];

/// Bounded loop ceiling for series and modified Lentz continued fractions.
const MAX_ITER: usize = 100_000;
const CF_TINY: f64 = 1e-300;
/// `ln(f64::MAX)`: below `-LN_MAX` the prefactor underflows to zero.
const LN_MAX: f64 = 709.782_712_893_384;
const INVERT_MAX_STEPS: usize = 400;

/// Evaluates `ln(Gamma(x))` for `x > 0` using upward recurrence to `z >= 12` followed by
/// Horner-evaluated Bernoulli asymptotic terms (NIST DLMF §5.11.1).
pub(crate) fn ln_gamma(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if x == 1.0 || x == 2.0 {
        return 0.0;
    }
    let mut scale = 1.0_f64;
    let mut z = x;
    while z < ASYMP_CUTOFF {
        scale *= z;
        z += 1.0;
    }
    let inv_z = 1.0 / z;
    let inv_z2 = inv_z * inv_z;
    let mut series = 0.0_f64;
    for &c in ASYMP_COEFFS.iter().rev() {
        series = series * inv_z2 + c;
    }
    let asymp = HALF_LN_2PI + (z - 0.5) * z.ln() - z + inv_z * series;
    if scale == 1.0 {
        asymp
    } else {
        asymp - scale.ln()
    }
}

/// Evaluates `Gamma(x)`; returns `None` at poles (`0` and negative integers).
pub(crate) fn gamma(x: f64) -> Option<f64> {
    if x == x.floor() {
        if x <= 0.0 {
            return None;
        }
        if x <= 171.0 {
            return Some((1..x as u64).fold(1.0, |acc, k| acc * k as f64));
        }
        return Some(f64::INFINITY);
    }
    if x < 0.0 {
        return Some(PI / ((PI * x).sin() * gamma(1.0 - x)?));
    }
    Some(ln_gamma(x).exp())
}

/// Regularized incomplete gamma `(P(a, x), Q(a, x))` for `a > 0`, `x >= 0`.
pub(crate) fn gamma_regularized(a: f64, x: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    let log_prefix = a * x.ln() - x - ln_gamma(a);
    if log_prefix < -LN_MAX {
        return if a < x { (1.0, 0.0) } else { (0.0, 1.0) };
    }
    if x < a + 1.0 {
        let mut term = 1.0 / a;
        let mut sum = term;
        for k in 1..MAX_ITER {
            term *= x / (a + k as f64);
            sum += term;
            if term.abs() <= sum.abs() * f64::EPSILON {
                break;
            }
        }
        let lower = (log_prefix.exp() * sum).clamp(0.0, 1.0);
        (lower, 1.0 - lower)
    } else {
        let upper = (log_prefix.exp() * gamma_upper_cf(a, x)).clamp(0.0, 1.0);
        (1.0 - upper, upper)
    }
}

/// Evaluates the upper incomplete gamma continued fraction via modified Lentz recurrence.
fn gamma_upper_cf(a: f64, x: f64) -> f64 {
    let nz = |v: f64| if v.abs() < CF_TINY { CF_TINY } else { v };
    let base_b = x + 1.0 - a;
    let mut c = 1.0 / CF_TINY;
    let mut d = 1.0 / nz(base_b);
    let mut h = d;
    for k in 1..MAX_ITER {
        let kf = k as f64;
        let ak = -kf * (kf - a);
        let bk = base_b + 2.0 * kf;
        d = 1.0 / nz(bk + ak * d);
        c = nz(bk + ak / c);
        let delta = c * d;
        h *= delta;
        if (delta - 1.0).abs() <= f64::EPSILON {
            break;
        }
    }
    h
}

/// `ln B(a, b)`.
pub(crate) fn ln_beta(a: f64, b: f64) -> f64 {
    ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b)
}

/// Regularized incomplete beta `I_x(a, b)` for `a, b > 0`, `0 <= x <= 1`.
pub(crate) fn beta_regularized(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let log_prefix = a * x.ln() + b * (1.0 - x).ln() - ln_beta(a, b);
    let prefix = if log_prefix < -LN_MAX {
        0.0
    } else {
        log_prefix.exp()
    };
    if x >= (a + 1.0) / (a + b + 2.0) {
        1.0 - prefix * beta_cf(b, a, 1.0 - x) / b
    } else {
        prefix * beta_cf(a, b, x) / a
    }
}

/// Modified Lentz evaluation of NIST DLMF §8.17.22 continued fraction for incomplete beta.
fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    let nz = |v: f64| if v.abs() < CF_TINY { CF_TINY } else { v };
    let ab = a + b;
    let a_plus = a + 1.0;
    let a_minus = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 / nz(1.0 - ab * x / a_plus);
    let mut h = d;
    for m in 1..MAX_ITER {
        let mf = m as f64;
        let m2 = 2.0 * mf;

        let even_num = mf * (b - mf) * x / ((a_minus + m2) * (a + m2));
        d = 1.0 / nz(1.0 + even_num * d);
        c = nz(1.0 + even_num / c);
        h *= c * d;

        let odd_num = -(a + mf) * (ab + mf) * x / ((a + m2) * (a_plus + m2));
        d = 1.0 / nz(1.0 + odd_num * d);
        c = nz(1.0 + odd_num / c);
        let delta = c * d;
        h *= delta;
        if (delta - 1.0).abs() <= f64::EPSILON {
            break;
        }
    }
    h
}

/// Direction of the function handed to [`invert`].
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Monotone {
    Increasing,
    Decreasing,
}

/// Solves `f(x) = target` for a monotone `f` on `support` (either bound may be infinite: the
/// bracket then grows geometrically from `start`). Bisection to full `f64` resolution, so the
/// result is as accurate as `f` itself.
pub(crate) fn invert(
    f: impl Fn(f64) -> f64,
    target: f64,
    support: (f64, f64),
    start: f64,
    direction: Monotone,
) -> f64 {
    // Whether `x` lies left of the root.
    let left_of_root = |x: f64| match direction {
        Monotone::Increasing => f(x) < target,
        Monotone::Decreasing => f(x) > target,
    };
    let (mut lo, mut hi) = support;
    let mut probe = start.max(f64::MIN_POSITIVE);
    if hi.is_infinite() {
        hi = lo.max(0.0) + probe;
        while left_of_root(hi) && hi.is_finite() {
            probe *= 2.0;
            hi = lo.max(0.0) + probe;
        }
    }
    probe = start.max(f64::MIN_POSITIVE);
    if lo.is_infinite() {
        lo = hi.min(0.0) - probe;
        while !left_of_root(lo) && lo.is_finite() {
            probe *= 2.0;
            lo = hi.min(0.0) - probe;
        }
    }
    for _ in 0..INVERT_MAX_STEPS {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        if left_of_root(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}
