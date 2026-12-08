//! 해 찾기 보고서 계산 (응답·민감도·한계, PD-476).
//!
//! - 응답 보고서: 목표 셀(원래 값·최종 값), 변수 셀(원래 값·최종 값·정수 여부),
//!   제한 조건(셀 값·관계·우변·상태 `바인딩`/`바인딩 안 됨`·여유분).
//! - 민감도 보고서(연속 단순 LP): 변수 셀(목표 계수·감소 비용), 제한 조건(잠재 가격) —
//!   유한 차분/우변 섭동으로 계산하며 최대 [`MAX_SENSITIVITY_ROWS`]행까지만 수행한다.
//! - 한계 보고서: 각 변수를 단독으로 움직여 모든 제한 조건을 만족하는 `[하한, 상한]`과
//!   그 점의 목표 셀 값을 구한다(최대 [`MAX_LIMIT_VARS`]변수).

use super::lp::Linear;
use super::model::{Model, Side};
use super::{Goal, Relation, SolverProblem};
use microlp::{ComparisonOp, LinearExpr, OptimizationDirection, Problem, SolutionStatus};

const MAX_SENSITIVITY_ROWS: usize = 32;
const MAX_LIMIT_VARS: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub struct VarReport {
    pub cell: String,
    pub initial: f64,
    pub final_val: f64,
    pub integer: bool,
    pub obj_coef: Option<f64>,
    pub reduced_cost: Option<f64>,
    pub lower_limit: Option<f64>,
    pub lower_obj: Option<f64>,
    pub upper_limit: Option<f64>,
    pub upper_obj: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstraintReport {
    pub cell: String,
    pub cell_value: f64,
    pub relation: Relation,
    pub rhs_value: f64,
    pub binding: bool,
    pub slack: f64,
    pub shadow_price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SolverReport {
    pub objective_cell: String,
    pub initial_objective: f64,
    pub final_objective: f64,
    pub variables: Vec<VarReport>,
    pub constraints: Vec<ConstraintReport>,
}

fn solve_lp_obj(
    problem: &SolverProblem,
    lin: &Linear,
    model: &Model<'_>,
    rhs_delta: Option<(usize, f64)>,
    var_lb_delta: Option<(usize, f64)>,
) -> Option<f64> {
    if model.cancelled()
        || matches!(problem.goal, Goal::Value(_))
        || model.integer.iter().any(|&i| i)
    {
        return None;
    }
    let n = model.vars.len();
    let mut lp = Problem::new(match problem.goal {
        Goal::Max => OptimizationDirection::Maximize,
        _ => OptimizationDirection::Minimize,
    });
    let base_lower = if problem.assume_non_negative {
        0.0
    } else {
        f64::NEG_INFINITY
    };
    let vars: Vec<_> = (0..n)
        .map(|i| {
            let lb = match var_lb_delta {
                Some((vi, eps)) if vi == i => {
                    if base_lower.is_finite() {
                        base_lower + eps
                    } else {
                        eps
                    }
                }
                _ => base_lower,
            };
            lp.add_var(lin.coef[i][0], (lb, f64::INFINITY))
        })
        .collect();
    for (r_idx, row) in model.rows.iter().enumerate() {
        let mut expr = LinearExpr::empty();
        let mut any = false;
        for (i, &var) in vars.iter().enumerate() {
            let rhs_c = match row.rhs {
                Side::Const(_) => 0.0,
                Side::Out(k) => lin.coef[i][k],
            };
            let c = lin.coef[i][row.lhs] - rhs_c;
            if c.abs() > 1e-12 {
                expr.add(var, c);
                any = true;
            }
        }
        let rhs_const = match row.rhs {
            Side::Const(c) => c,
            Side::Out(k) => lin.constant[k],
        };
        let delta = match rhs_delta {
            Some((ri, d)) if ri == r_idx => d,
            _ => 0.0,
        };
        let bound = rhs_const + delta - lin.constant[row.lhs];
        if any {
            let op = match row.relation {
                Relation::Le => ComparisonOp::Le,
                Relation::Ge => ComparisonOp::Ge,
                _ => ComparisonOp::Eq,
            };
            lp.add_constraint(expr, op, bound);
        } else if !super::lp::holds(row.relation, 0.0, bound) {
            return None;
        }
    }
    let microlp::SolveOutcome::Solution(sol) = lp.solve().ok()? else {
        return None;
    };
    if sol.status() != SolutionStatus::Optimal {
        return None;
    }
    let mut obj = lin.constant[0];
    for (i, &v) in vars.iter().enumerate() {
        obj += lin.coef[i][0] * sol.var_value(v);
    }
    obj.is_finite().then_some(obj)
}

/// Computes feasible `[lower, upper]` limits for variable `i` holding all other variables fixed at `x`.
fn linear_var_limits(
    i: usize,
    x: &[f64],
    lin: &Linear,
    model: &Model<'_>,
    assume_non_negative: bool,
) -> (Option<f64>, Option<f64>) {
    let mut lo = if assume_non_negative {
        0.0
    } else {
        f64::NEG_INFINITY
    };
    let mut hi = f64::INFINITY;
    if model.binary[i] {
        lo = lo.max(0.0);
        hi = hi.min(1.0);
    }
    let xi = x[i];
    for row in &model.rows {
        let a_i = lin.coef[i][row.lhs]
            - match row.rhs {
                Side::Const(_) => 0.0,
                Side::Out(k) => lin.coef[i][k],
            };
        if a_i.abs() <= 1e-12 {
            continue;
        }
        // Evaluate (lhs - rhs) at x, then isolate x_i: cur_diff + a_i * (t - x_i) {<=, >=, ==} 0
        let mut lhs_val = lin.constant[row.lhs];
        let mut rhs_val = match row.rhs {
            Side::Const(c) => c,
            Side::Out(k) => lin.constant[k],
        };
        for (j, &xj) in x.iter().enumerate() {
            lhs_val += lin.coef[j][row.lhs] * xj;
            if let Side::Out(k) = row.rhs {
                rhs_val += lin.coef[j][k] * xj;
            }
        }
        let slack_rhs = rhs_val - lhs_val; // a_i * (t - xi) <= slack_rhs for Le
        let boundary = xi + slack_rhs / a_i;
        match row.relation {
            Relation::Le => {
                if a_i > 0.0 {
                    hi = hi.min(boundary);
                } else {
                    lo = lo.max(boundary);
                }
            }
            Relation::Ge => {
                if a_i > 0.0 {
                    lo = lo.max(boundary);
                } else {
                    hi = hi.min(boundary);
                }
            }
            _ => {
                lo = lo.max(boundary);
                hi = hi.min(boundary);
            }
        }
    }
    if model.integer[i] {
        if lo.is_finite() {
            lo = (lo - 1e-9).ceil();
        }
        if hi.is_finite() {
            hi = (hi + 1e-9).floor();
        }
        if lo > hi {
            lo = xi.round();
            hi = lo;
        }
    }
    let lo_opt = lo.is_finite().then_some(lo);
    let hi_opt = hi.is_finite().then_some(hi);
    (lo_opt, hi_opt)
}

pub(super) fn build_report(
    model: &mut Model<'_>,
    problem: &SolverProblem,
    initial_out: &[f64],
    final_x: &[f64],
    final_out: &[f64],
    lin: Option<&Linear>,
) -> SolverReport {
    let tol = problem.options.precision;
    let initial_objective = initial_out.first().copied().unwrap_or(0.0);
    let final_objective = final_out.first().copied().unwrap_or(0.0);
    let continuous_lp = lin.is_some()
        && !matches!(problem.goal, Goal::Value(_))
        && !model.integer.iter().any(|&i| i);

    let mut variables = Vec::with_capacity(model.vars.len());
    for (i, cell) in model.vars.iter().enumerate() {
        let initial = model.start.get(i).copied().unwrap_or(0.0);
        let final_val = final_x.get(i).copied().unwrap_or(0.0);
        let obj_coef = lin.map(|l| l.coef[i][0]);
        let reduced_cost = if continuous_lp && i < MAX_LIMIT_VARS {
            if let Some(l) = lin {
                if problem.assume_non_negative && final_val.abs() <= tol {
                    let eps = 1e-4;
                    solve_lp_obj(problem, l, model, None, Some((i, eps)))
                        .map(|o2| (o2 - final_objective) / eps)
                } else {
                    Some(0.0)
                }
            } else {
                None
            }
        } else {
            None
        };
        let (lower_limit, upper_limit, lower_obj, upper_obj) =
            if let (Some(l), true) = (lin, i < MAX_LIMIT_VARS) {
                let (lo, hi) = linear_var_limits(i, final_x, l, model, problem.assume_non_negative);
                let lo_obj = lo.map(|v| final_objective + l.coef[i][0] * (v - final_val));
                let hi_obj = hi.map(|v| final_objective + l.coef[i][0] * (v - final_val));
                (lo, hi, lo_obj, hi_obj)
            } else {
                (None, None, None, None)
            };
        variables.push(VarReport {
            cell: cell.at.to_a1(),
            initial,
            final_val,
            integer: model.integer[i],
            obj_coef,
            reduced_cost,
            lower_limit,
            lower_obj,
            upper_limit,
            upper_obj,
        });
    }

    let mut constraints = Vec::with_capacity(model.rows.len());
    for (r_idx, row) in model.rows.iter().enumerate() {
        let cell_value = final_out.get(row.lhs).copied().unwrap_or(f64::NAN);
        let rhs_value = Model::side(final_out, row.rhs);
        let raw_slack = match row.relation {
            Relation::Le => (rhs_value - cell_value).max(0.0),
            Relation::Ge => (cell_value - rhs_value).max(0.0),
            _ => (cell_value - rhs_value).abs(),
        };
        let binding = raw_slack <= tol * (1.0 + rhs_value.abs());
        let slack = if binding { 0.0 } else { raw_slack };
        let shadow_price = if continuous_lp && r_idx < MAX_SENSITIVITY_ROWS {
            if !binding {
                Some(0.0)
            } else if let Some(l) = lin {
                let eps = 1e-4 * (1.0 + rhs_value.abs());
                solve_lp_obj(problem, l, model, Some((r_idx, eps)), None)
                    .map(|o2| (o2 - final_objective) / eps)
                    .or_else(|| {
                        solve_lp_obj(problem, l, model, Some((r_idx, -eps)), None)
                            .map(|o2| (final_objective - o2) / eps)
                    })
            } else {
                None
            }
        } else {
            None
        };
        constraints.push(ConstraintReport {
            cell: model.output_a1(row.lhs),
            cell_value,
            relation: row.relation,
            rhs_value,
            binding,
            slack,
            shadow_price,
        });
    }

    SolverReport {
        objective_cell: problem.objective.at.to_a1(),
        initial_objective,
        final_objective,
        variables,
        constraints,
    }
}
