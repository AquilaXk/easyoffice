//! Cylindrical and modified Bessel evaluators per NIST DLMF Chapter 10:
//! `BESSELI`, `BESSELJ`, `BESSELK`, and `BESSELY`.
//!
//! Uses exact ascending power series for small arguments (§10.2.2, §10.25.2, §10.31.1),
//! Neumann/Miller recurrences for moderate `J`/`Y` and `I` (§10.6.1, §10.8.2, §10.12.2),
//! trapezoidal quadrature of the integral representation for moderate `K` (§10.32.9), and Hankel
//! asymptotic expansions for large arguments (§10.17.3, §10.40.1-2). Orders are bounded by
//! [`MAX_BESSEL_ORDER`] and underflow or invalid domains return `#NUM!`.

use crate::functions_fin_args::ArgRule;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};
use core::f64::consts::{FRAC_2_PI, FRAC_PI_4, PI};

/// Maximum accepted integer order (recurrences perform `O(order)` steps).
pub(crate) const MAX_BESSEL_ORDER: f64 = 100_000.0;

/// Euler-Mascheroni constant (NIST DLMF §5.2.3).
const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;
/// `sqrt(2 / pi)` for Hankel `J`/`Y` asymptotics.
const SQRT_2_OVER_PI: f64 = 0.797_884_560_802_865_4;
/// `sqrt(pi / 2)` for Hankel `K` asymptotics.
const SQRT_PI_OVER_2: f64 = 1.253_314_137_315_500_3;

/// Upward recurrence from orders 0 and 1 (`sign = -1` for `J`/`Y`, `+1` for `K`).
fn bessel_iter(x: f64, n: i64, f0: f64, f1: f64, sign: f64) -> f64 {
    match n {
        0 => return f0,
        1 => return f1,
        _ => {}
    }
    let tdx = 2.0 / x;
    let (mut prev, mut cur, mut next) = (f0, f1, f1);
    for o in 1..n {
        next = cur * o as f64 * tdx + sign * prev;
        prev = cur;
        cur = next;
    }
    next
}

/// Evaluates `J_0..J_max_order` using Miller backward recurrence normalized by
/// `J_0 + 2 * sum_{k>=1} J_{2k} = 1` (NIST DLMF §10.12.2) inside a stack buffer, avoiding any heap
/// allocation or cancellation on `1 < x <= 16`.
fn j_table_miller<const N: usize>(x: f64, max_order: usize) -> [f64; N] {
    debug_assert!(max_order < N);
    let m = (max_order + 44 + (2.0 * x).ceil() as usize) & !1;
    let mut vals = [0.0f64; N];
    let tox = 2.0 / x;
    let mut bj = 1.0f64;
    let mut bjp = 0.0f64;
    let mut sum = 0.0f64;
    let mut jsum = false;

    for j in (1..=m).rev() {
        let bjm = j as f64 * tox * bj - bjp;
        bjp = bj;
        bj = bjm;
        if bj.abs() > 1e10 {
            bj *= 1e-10;
            bjp *= 1e-10;
            sum *= 1e-10;
            for v in &mut vals[..=max_order] {
                *v *= 1e-10;
            }
        }
        if j <= max_order {
            vals[j] = bjp;
        }
        if jsum {
            sum += bj;
        }
        jsum = !jsum;
    }
    vals[0] = bj;
    let inv = 1.0 / (2.0 * sum - bj);
    for v in &mut vals[..=max_order] {
        *v *= inv;
    }
    vals
}

/// Evaluates `J_n(x)` (`sign = -1`) or `I_n(x)` (`sign = +1`) for `0 < x <= 1.5 * sqrt(n + 1)`
/// via the NIST DLMF §10.2.2 / §10.25.2 ascending power series with log-gamma prefactor scaling
/// so small-`x` / high-order calls do not spuriously underflow during recurrence normalization.
fn bessel_small_x_series(x: f64, n: i64, modified: bool) -> f64 {
    let half_x = 0.5 * x;
    let nf = n as f64;
    let log_pre = nf * half_x.ln() - crate::special::ln_gamma(nf + 1.0);
    if log_pre < -746.0 {
        return 0.0;
    }
    let z = if modified {
        half_x * half_x
    } else {
        -(half_x * half_x)
    };
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    for k in 1..=64 {
        let kf = k as f64;
        term *= z / (kf * (nf + kf));
        sum += term;
        if term.abs() <= sum.abs() * 1e-17 {
            break;
        }
    }
    if log_pre < -708.0 {
        (log_pre + sum.ln()).exp()
    } else if n <= 170 {
        let mut pre = 1.0f64;
        for k in 1..=n {
            pre *= half_x / (k as f64);
        }
        pre * sum
    } else {
        log_pre.exp() * sum
    }
}

/// Hankel asymptotic expansion (`DLMF §10.17.3`) returning `(J_0, J_1, Y_0, Y_1)` for `x > 16`.
fn hankel_jy_pair(x: f64, order: usize) -> (f64, f64) {
    let nu2 = 4.0 * (order * order) as f64;
    let inv_8x = 1.0 / (8.0 * x);
    let mut a = 1.0f64;
    let mut p = 1.0f64;
    let mut q = 0.0f64;
    let mut prev_term = f64::INFINITY;

    for k in 1usize..=28 {
        let m = (2 * k - 1) as f64;
        let next = a * (nu2 - m * m) * inv_8x / (k as f64);
        if next.abs() > prev_term {
            break;
        }
        prev_term = next.abs();
        a = next;
        if k % 2 == 1 {
            let s = if (k / 2) % 2 == 0 { 1.0 } else { -1.0 };
            q += s * a;
        } else {
            let s = if (k / 2) % 2 == 0 { 1.0 } else { -1.0 };
            p += s * a;
        }
        if a.abs() <= 1e-16 {
            break;
        }
    }
    let chi = x - (2.0 * order as f64 + 1.0) * FRAC_PI_4;
    let (sc, cc) = chi.sin_cos();
    let amp = SQRT_2_OVER_PI / x.sqrt();
    (amp * (p * cc - q * sc), amp * (p * sc + q * cc))
}

fn j0(x: f64) -> f64 {
    let ax = x.abs();
    if ax <= 1.0 {
        let z = -(ax * 0.5) * (ax * 0.5);
        let mut sum = 1.0;
        let mut term = 1.0;
        for k in 1..=20 {
            let kf = k as f64;
            term *= z / (kf * kf);
            sum += term;
            if term.abs() <= sum.abs() * 1e-17 {
                break;
            }
        }
        return sum;
    }
    if ax <= 16.0 {
        return j_table_miller::<2>(ax, 1)[0];
    }
    hankel_jy_pair(ax, 0).0
}

fn j1(x: f64) -> f64 {
    let ax = x.abs();
    let mag = if ax <= 1.0 {
        let z = -(ax * 0.5) * (ax * 0.5);
        let mut sum = 1.0;
        let mut term = 1.0;
        for k in 1..=20 {
            let kf = k as f64;
            term *= z / (kf * (kf + 1.0));
            sum += term;
            if term.abs() <= sum.abs() * 1e-17 {
                break;
            }
        }
        0.5 * ax * sum
    } else if ax <= 16.0 {
        j_table_miller::<2>(ax, 1)[1]
    } else {
        hankel_jy_pair(ax, 1).0
    };
    if x < 0.0 {
        -mag
    } else {
        mag
    }
}

pub(crate) fn bessel_j(x: f64, n: i64) -> f64 {
    if !x.is_finite() {
        return if x.is_nan() { x } else { 0.0 };
    }
    let odd_sign = if n % 2 != 0 { -1.0 } else { 1.0 };
    if n < 0 {
        return odd_sign * bessel_j(x, -n);
    }
    if x < 0.0 {
        return odd_sign * bessel_j(-x, n);
    }
    match n {
        0 => return j0(x),
        1 => return j1(x),
        _ if x == 0.0 => return 0.0,
        _ => {}
    }
    if x > n as f64 {
        return bessel_iter(x, n, j0(x), j1(x), -1.0);
    }
    if x <= 1.5 * ((n + 1) as f64).sqrt() {
        return bessel_small_x_series(x, n, false);
    }
    // Miller downward recurrence (`J_0 + 2 sum J_{2m} = 1`) for `1.5 * sqrt(n + 1) < x <= n`,
    // tracking power-of-10 rescalings after `j == n` in `delta_exp10` so `ret` never underflows.
    let m = 2 * ((n + ((40.0 * n as f64).sqrt().ceil() as i64).max(32)) / 2);
    let (mut jsum, mut bjp, mut sum, mut bj, mut ret) = (false, 0.0, 0.0, 1.0, 0.0);
    let mut delta_exp10 = 0i32;
    let tox = 2.0 / x;
    for j in (1..=m).rev() {
        let bjm = j as f64 * tox * bj - bjp;
        bjp = bj;
        bj = bjm;
        if bj.abs() > 1e10 {
            bj *= 1e-10;
            bjp *= 1e-10;
            sum *= 1e-10;
            if j < n {
                delta_exp10 += 10;
            }
        }
        if jsum {
            sum += bj;
        }
        jsum = !jsum;
        if j == n {
            ret = bjp;
        }
    }
    sum = 2.0 * sum - bj;
    if delta_exp10 == 0 {
        ret / sum
    } else if ret == 0.0 || sum == 0.0 {
        0.0
    } else {
        let log_mag =
            (ret.abs() / sum.abs()).ln() - f64::from(delta_exp10) * core::f64::consts::LN_10;
        let mag = if log_mag < -746.0 { 0.0 } else { log_mag.exp() };
        if (ret < 0.0) ^ (sum < 0.0) {
            -mag
        } else {
            mag
        }
    }
}

fn y0(x: f64) -> f64 {
    if x <= 1.0 {
        let z = -(x * 0.5) * (x * 0.5);
        let mut j0_sum = 1.0;
        let mut corr = 0.0;
        let mut term = 1.0;
        let mut harmonic = 0.0;
        for k in 1..=20 {
            let kf = k as f64;
            term *= z / (kf * kf);
            harmonic += 1.0 / kf;
            j0_sum += term;
            corr += term * harmonic;
            if term.abs() * harmonic <= 1e-17 {
                break;
            }
        }
        return FRAC_2_PI * (((x * 0.5).ln() + EULER_GAMMA) * j0_sum - corr);
    }
    if x <= 16.0 {
        // NIST DLMF §10.8.2 Neumann expansion over even orders `J_{2m}(x)`.
        let max_k = 50usize;
        let j = j_table_miller::<51>(x, max_k);
        let mut even_sum = 0.0;
        let mut sign = 1.0f64;
        for m in 1..=(max_k / 2) {
            even_sum += sign * j[2 * m] / (m as f64);
            sign = -sign;
        }
        return FRAC_2_PI * (((x * 0.5).ln() + EULER_GAMMA) * j[0] + 2.0 * even_sum);
    }
    hankel_jy_pair(x, 0).1
}

fn y1(x: f64) -> f64 {
    if x <= 1.0 {
        // NIST DLMF §10.8.1 ascending series for `Y_1(x)`.
        let half_x = x * 0.5;
        let z = -(half_x * half_x);
        let mut j1_inner = 1.0;
        let mut term = 1.0;
        let mut harm_k = 0.0;
        let mut corr = 1.0 - 2.0 * EULER_GAMMA; // k = 0: psi(1) + psi(2) = -2*gamma + 1
        for k in 1..=20 {
            let kf = k as f64;
            harm_k += 1.0 / kf;
            let harm_k1 = harm_k + 1.0 / (kf + 1.0);
            term *= z / (kf * (kf + 1.0));
            j1_inner += term;
            corr += term * (harm_k + harm_k1 - 2.0 * EULER_GAMMA);
            if term.abs() <= 1e-17 {
                break;
            }
        }
        let j1_val = half_x * j1_inner;
        return FRAC_2_PI * (half_x.ln() * j1_val - 0.5 * half_x * corr - 1.0 / x);
    }
    if x <= 16.0 {
        // Exact term-by-term derivative `-Y_0'(x)` of NIST DLMF §10.8.2.
        let max_k = 51usize;
        let j = j_table_miller::<52>(x, max_k);
        let mut odd_sum = -j[1];
        let mut sign = 1.0f64; // for k >= 1: -(-1)^k * (2k+1) / (k*(k+1))
        for k in 1..=(max_k - 1) / 2 {
            let kf = k as f64;
            let coeff = sign * (2.0 * kf + 1.0) / (kf * (kf + 1.0));
            odd_sum += coeff * j[2 * k + 1];
            sign = -sign;
        }
        return FRAC_2_PI * (((x * 0.5).ln() + EULER_GAMMA) * j[1] - j[0] / x + odd_sum);
    }
    hankel_jy_pair(x, 1).1
}

type LowOrders = (fn(f64) -> f64, fn(f64) -> f64);

fn bessel_wrapped(x: f64, n: i64, orders: LowOrders, is_y: bool, sign: f64) -> f64 {
    if x == 0.0 {
        return if is_y {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if x < 0.0 || n < 0 {
        return f64::NAN;
    }
    match n {
        0 => orders.0(x),
        1 => orders.1(x),
        _ => bessel_iter(x, n, orders.0(x), orders.1(x), sign),
    }
}

pub(crate) fn bessel_y(x: f64, n: i64) -> f64 {
    bessel_wrapped(x, n, (y0, y1), true, -1.0)
}

/// NIST DLMF §10.40.1 asymptotic sum factor for modified `I_nu(x)` (`x > 20`).
fn hankel_i_sum(x: f64, order: usize) -> f64 {
    let nu2 = 4.0 * (order * order) as f64;
    let inv_8x = 1.0 / (8.0 * x);
    let mut a = 1.0f64;
    let mut sum = 1.0f64;
    let mut prev = f64::INFINITY;
    for k in 1usize..=24 {
        let m = (2 * k - 1) as f64;
        let next = -a * (nu2 - m * m) * inv_8x / (k as f64);
        if next.abs() > prev {
            break;
        }
        prev = next.abs();
        a = next;
        sum += a;
        if a.abs() <= 1e-16 {
            break;
        }
    }
    sum
}

fn hankel_i(x: f64, order: usize) -> f64 {
    (x.exp() / (2.0 * PI * x).sqrt()) * hankel_i_sum(x, order)
}

fn ln_i0(x: f64) -> f64 {
    if x <= 700.0 {
        i0(x).ln()
    } else {
        x - 0.5 * (2.0 * PI * x).ln() + hankel_i_sum(x, 0).ln()
    }
}

fn i0(x: f64) -> f64 {
    let ax = x.abs();
    if ax <= 20.0 {
        let z = (ax * 0.5) * (ax * 0.5);
        let mut sum = 1.0;
        let mut term = 1.0;
        for k in 1..=64 {
            let kf = k as f64;
            term *= z / (kf * kf);
            sum += term;
            if term <= sum * 1e-17 {
                break;
            }
        }
        return sum;
    }
    hankel_i(ax, 0)
}

fn i1(x: f64) -> f64 {
    let ax = x.abs();
    let mag = if ax <= 20.0 {
        let z = (ax * 0.5) * (ax * 0.5);
        let mut sum = 1.0;
        let mut term = 1.0;
        for k in 1..=64 {
            let kf = k as f64;
            term *= z / (kf * (kf + 1.0));
            sum += term;
            if term <= sum * 1e-17 {
                break;
            }
        }
        0.5 * ax * sum
    } else {
        hankel_i(ax, 1)
    };
    if x < 0.0 {
        -mag
    } else {
        mag
    }
}

pub(crate) fn bessel_i(x: f64, n: i64) -> f64 {
    if n < 0 || !x.is_finite() {
        return f64::NAN;
    }
    match n {
        0 => return i0(x),
        1 => return i1(x),
        _ if x == 0.0 => return 0.0,
        _ => {}
    }
    let ax = x.abs();
    let mag = if ax <= 1.5 * ((n + 1) as f64).sqrt() {
        bessel_small_x_series(ax, n, true)
    } else {
        let m = 2 * ((n + ((40.0 * n as f64).sqrt().ceil() as i64).max(32)) / 2);
        let (mut bip, mut bi, mut ret) = (0.0, 1.0, 0.0);
        let mut delta_exp10 = 0i32;
        let tox = 2.0 / ax;
        for j in (1..=m).rev() {
            let bim = bip + j as f64 * tox * bi;
            bip = bi;
            bi = bim;
            if bi.abs() > 1e10 {
                bi *= 1e-10;
                bip *= 1e-10;
                if j < n {
                    delta_exp10 += 10;
                }
            }
            if j == n {
                ret = bip;
            }
        }
        if ret <= 0.0 || !bi.is_finite() {
            0.0
        } else if delta_exp10 == 0 && ax <= 700.0 {
            ret * (i0(ax) / bi)
        } else {
            let log_val =
                (ret / bi).ln() - f64::from(delta_exp10) * core::f64::consts::LN_10 + ln_i0(ax);
            if log_val < -746.0 {
                0.0
            } else {
                log_val.exp()
            }
        }
    };
    if x < 0.0 && n % 2 != 0 {
        -mag
    } else {
        mag
    }
}

/// NIST DLMF §10.40.2 asymptotic expansion for Macdonald `K_nu(x)` (`x > 20`).
fn hankel_k(x: f64, order: usize) -> f64 {
    let nu2 = 4.0 * (order * order) as f64;
    let inv_8x = 1.0 / (8.0 * x);
    let mut a = 1.0f64;
    let mut sum = 1.0f64;
    let mut prev = f64::INFINITY;
    for k in 1usize..=24 {
        let m = (2 * k - 1) as f64;
        let next = a * (nu2 - m * m) * inv_8x / (k as f64);
        if next.abs() > prev {
            break;
        }
        prev = next.abs();
        a = next;
        sum += a;
        if a.abs() <= 1e-16 {
            break;
        }
    }
    SQRT_PI_OVER_2 * (-x).exp() / x.sqrt() * sum
}

/// Evaluates `K_0` and `K_1` for `2 < x <= 20` via NIST DLMF §10.32.9 uniform trapezoidal rule.
fn k01_integral(x: f64, first_order: bool) -> f64 {
    const H: f64 = 0.125;
    const STEPS: usize = 36; // t = 4.5 => exp(-2*cosh(4.5)) < 1e-39
    let mut sum = 0.5 * (-x).exp();
    for k in 1..=STEPS {
        let ch = (k as f64 * H).cosh();
        let w = (-x * ch).exp();
        sum += if first_order { w * ch } else { w };
    }
    H * sum
}

fn k0(x: f64) -> f64 {
    if x <= 2.0 {
        // NIST DLMF §10.31.2 ascending series for `K_0`.
        let z = (x * 0.5) * (x * 0.5);
        let mut i0_sum = 1.0;
        let mut corr = 0.0;
        let mut term = 1.0;
        let mut harmonic = 0.0;
        for k in 1..=25 {
            let kf = k as f64;
            term *= z / (kf * kf);
            harmonic += 1.0 / kf;
            i0_sum += term;
            corr += term * harmonic;
            if term * harmonic <= 1e-17 {
                break;
            }
        }
        return -((x * 0.5).ln() + EULER_GAMMA) * i0_sum + corr;
    }
    if x <= 20.0 {
        return k01_integral(x, false);
    }
    hankel_k(x, 0)
}

fn k1(x: f64) -> f64 {
    if x <= 2.0 {
        // NIST DLMF §10.31.1 ascending series for `K_1`.
        let half_x = x * 0.5;
        let z = half_x * half_x;
        let mut i1_inner = 1.0;
        let mut term = 1.0;
        let mut harm_k = 0.0;
        let mut corr = 1.0 - 2.0 * EULER_GAMMA;
        for k in 1..=25 {
            let kf = k as f64;
            harm_k += 1.0 / kf;
            let harm_k1 = harm_k + 1.0 / (kf + 1.0);
            term *= z / (kf * (kf + 1.0));
            i1_inner += term;
            corr += term * (harm_k + harm_k1 - 2.0 * EULER_GAMMA);
            if term <= 1e-17 {
                break;
            }
        }
        return 1.0 / x + half_x.ln() * (half_x * i1_inner) - 0.5 * half_x * corr;
    }
    if x <= 20.0 {
        return k01_integral(x, true);
    }
    hankel_k(x, 1)
}

pub(crate) fn bessel_k(x: f64, n: i64) -> f64 {
    bessel_wrapped(x, n, (k0, k1), false, 1.0)
}

impl SheetEngine {
    pub(crate) fn eval_bessel_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        let a = self.fin_args(args, (2, 2), ArgRule::BlankNa, ctx, depth)?;
        let (x, order) = (a.num(0)?, a.num(1)?.floor());
        if !(0.0..=MAX_BESSEL_ORDER).contains(&order) {
            return Err(FormulaError::Num);
        }
        let n = order as i64;
        let result = match name {
            "BESSELJ" => bessel_j(x, n),
            "BESSELY" => bessel_y(x, n),
            "BESSELI" => bessel_i(x, n),
            _ => bessel_k(x, n),
        };
        if result.is_finite() {
            Ok(EvaluatedCellValue::Number(result))
        } else {
            Err(FormulaError::Num)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regime_crossovers_and_wronskians_hold() {
        // Test both sides of every piecewise crossover:
        // x=1 (J/Y series vs Miller+Neumann), x=16 (Miller+Neumann vs Hankel),
        // x=2 (K series vs integral), x=20 (I series / K integral vs Hankel).
        for x in [0.9999, 1.0001, 15.9999, 16.0001] {
            for n in 0..=8 {
                let lhs = bessel_j(x, n + 1) * bessel_y(x, n) - bessel_j(x, n) * bessel_y(x, n + 1);
                let rhs = FRAC_2_PI / x;
                assert!(
                    (lhs - rhs).abs() < 1e-12 * rhs.max(1.0),
                    "JY Wronskian failed at x={x}, n={n}: lhs={lhs} rhs={rhs}"
                );
            }
        }
        // Check continuity across boundaries x=1 and x=16 for orders 0..=2.
        for (xl, xr) in [(0.999_999, 1.000_001), (15.999_999, 16.000_001)] {
            for n in 0..=2 {
                assert!((bessel_j(xl, n) - bessel_j(xr, n)).abs() < 1e-5);
                assert!((bessel_y(xl, n) - bessel_y(xr, n)).abs() < 1e-5);
            }
        }
        for x in [1.9999, 2.0001, 19.9999, 20.0001] {
            for n in 0..=8 {
                let lhs = bessel_i(x, n) * bessel_k(x, n + 1) + bessel_i(x, n + 1) * bessel_k(x, n);
                let rhs = 1.0 / x;
                assert!(
                    (lhs - rhs).abs() < 1e-12 * rhs,
                    "IK Wronskian failed at x={x}, n={n}: lhs={lhs} rhs={rhs}"
                );
            }
        }
        for (xl, xr) in [(1.999_999, 2.000_001), (19.999_999, 20.000_001)] {
            for n in 0..=2 {
                let di = (bessel_i(xl, n) - bessel_i(xr, n)).abs();
                let dk = (bessel_k(xl, n) - bessel_k(xr, n)).abs();
                assert!(di <= 3e-6 * bessel_i(xl, n).abs().max(1.0));
                assert!(dk <= 3e-6 * bessel_k(xl, n).abs().max(1.0));
            }
        }
    }

    #[test]
    fn small_x_high_order_and_large_x_modified_bessel_remain_accurate() {
        // I_50(0.01) ~ (0.005)^50 / 50! * (1 + 0.005^2 / 51) = 2.920287148432e-180.
        let prefix = 0.005_f64.powi(50) / (1..=50).fold(1.0_f64, |acc, k| acc * f64::from(k));
        let z = 0.005_f64 * 0.005_f64;
        let term1 = z / 51.0;
        let term2 = z * z / (2.0 * 51.0 * 52.0);
        let i_small = bessel_i(0.01, 50);
        assert!(
            i_small.is_finite()
                && (i_small - prefix * (1.0 + term1 + term2)).abs() <= 1e-14 * i_small,
            "i_small={i_small:e}, prefix={prefix:e}"
        );
        let j_small = bessel_j(0.01, 50);
        assert!(
            j_small.is_finite()
                && (j_small - prefix * (1.0 - term1 + term2)).abs() <= 1e-14 * j_small,
            "j_small={j_small:e}, prefix={prefix:e}"
        );
        // Underflow below IEEE f64 subnormals yields exact 0.0 rather than #NUM!.
        assert_eq!(bessel_i(1e-20, 50), 0.0);
        assert_eq!(bessel_j(1e-20, 50), 0.0);
        // Very large x where I_0(x) overflows f64 (>709) still evaluates finite high-order I_n(x).
        let i_large_high = bessel_i(750.0, 1500);
        assert!(i_large_high.is_finite() && i_large_high > 0.0);
    }
}
