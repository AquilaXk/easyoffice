//! `단순 LP`: 계수를 한 걸음씩 재서 선형 모델을 만들고 `microlp`(단체법, 정수·이진은 분기 한정)로 푼다.

use super::model::{Model, Side};
use super::{Goal, Relation, SolveOutcome, SolveStatus, SolverProblem, MAX_NODES};
use crate::whatif::WhatIfError;
use microlp::{
    ComparisonOp, Error as LpError, LinearExpr, OptimizationDirection, Problem, SolutionStatus,
    SolveOptions, SolveOutcome as LpOutcome, Variable,
};

/// 선형 확인 허용 오차(상대).
const LINEAR_TOL: f64 = 1e-7;
/// 계수 0으로 보는 크기.
const ZERO_COEF: f64 = 1e-12;
/// 제한 조건 만족 허용 오차.
pub(super) const FEASIBLE_TOL: f64 = 1e-6;

/// 읽은 셀들을 `상수 + 계수 · x`로 본 모델. `coef[i][k]`는 변수 `i`가 셀 `k`에 주는 계수다.
pub(super) struct Linear {
    pub(super) constant: Vec<f64>,
    pub(super) coef: Vec<Vec<f64>>,
}

pub(super) fn solve(
    model: &mut Model<'_>,
    problem: &SolverProblem,
) -> Result<SolveOutcome, WhatIfError> {
    match run(model, problem) {
        Err(WhatIfError::Cancelled) => {
            Ok(finish(model, SolveStatus::Cancelled, model.start.clone()))
        }
        other => other,
    }
}

fn finish(model: &Model<'_>, status: SolveStatus, values: Vec<f64>) -> SolveOutcome {
    SolveOutcome {
        status,
        values,
        objective: None,
        points: model.points,
        report: None,
    }
}

fn not_number() -> WhatIfError {
    WhatIfError::Invalid("해 찾기: 목표 셀이나 제한 조건 셀의 값이 숫자가 아닙니다.".to_string())
}

fn run(model: &mut Model<'_>, problem: &SolverProblem) -> Result<SolveOutcome, WhatIfError> {
    let Some(lin) = linearize(model)? else {
        return Ok(finish(model, SolveStatus::NotLinear, model.start.clone()));
    };
    let n = model.vars.len();
    let mut lp = Problem::new(match problem.goal {
        Goal::Max => OptimizationDirection::Maximize,
        _ => OptimizationDirection::Minimize,
    });
    let objective_coef = |i: usize| match problem.goal {
        Goal::Value(_) => 0.0,
        _ => lin.coef[i][0],
    };
    let lower = if problem.assume_non_negative {
        0.0
    } else {
        f64::NEG_INFINITY
    };
    let vars: Vec<Variable> = (0..n)
        .map(|i| {
            if model.binary[i] {
                lp.add_binary_var(objective_coef(i))
            } else if model.integer[i] {
                lp.add_integer_var(objective_coef(i), (lower, f64::INFINITY))
            } else {
                lp.add_var(objective_coef(i), (lower, f64::INFINITY))
            }
        })
        .collect();
    let mut infeasible = false;
    for row in &model.rows {
        let mut expr = LinearExpr::empty();
        let mut any = false;
        for (i, &var) in vars.iter().enumerate() {
            let c = lin.coef[i][row.lhs] - rhs_coef(&lin, i, row.rhs);
            if c.abs() > ZERO_COEF {
                expr.add(var, c);
                any = true;
            }
        }
        let bound = rhs_const(&lin, row.rhs) - lin.constant[row.lhs];
        if any {
            lp.add_constraint(expr, op_of(row.relation), bound);
        } else {
            infeasible |= !holds(row.relation, 0.0, bound);
        }
    }
    if let Goal::Value(target) = problem.goal {
        let mut expr = LinearExpr::empty();
        for (i, &var) in vars.iter().enumerate() {
            expr.add(var, lin.coef[i][0]);
        }
        lp.add_constraint(expr, ComparisonOp::Eq, target - lin.constant[0]);
    }
    if infeasible {
        return Ok(finish(model, SolveStatus::Infeasible, model.start.clone()));
    }
    let (status, values) = match drive(lp, |_| model.cancelled()) {
        Ok((_, true)) => return Ok(finish(model, SolveStatus::Cancelled, model.start.clone())),
        Ok((LpOutcome::Solution(sol), false)) => {
            let values = vars
                .iter()
                .enumerate()
                .map(|(i, &v)| settle(model, i, sol.var_value(v)))
                .collect();
            let status = if sol.status() == SolutionStatus::Optimal {
                SolveStatus::Optimal
            } else {
                SolveStatus::LimitReached
            };
            (status, values)
        }
        Ok((LpOutcome::Interrupted(_), false)) => (SolveStatus::LimitReached, model.start.clone()),
        Err(LpError::Infeasible) => (SolveStatus::Infeasible, model.start.clone()),
        Err(LpError::Unbounded) => (SolveStatus::Unbounded, model.start.clone()),
        Err(err) => return Err(WhatIfError::Invalid(format!("해 찾기: {err}"))),
    };
    let mut outcome = finish(model, status, values);
    let tol = problem.options.precision.max(FEASIBLE_TOL);
    if matches!(status, SolveStatus::Optimal | SolveStatus::LimitReached) {
        let out = model.at(&outcome.values)?;
        outcome.objective = Some(out[0]).filter(|v| v.is_finite());
        outcome.points = model.points;
        if status == SolveStatus::Optimal && !model.feasible(&out, tol) {
            outcome.status = SolveStatus::Infeasible;
        } else if problem.include_report {
            let init_out: Vec<f64> = (0..lin.constant.len())
                .map(|k| {
                    let mut v = lin.constant[k];
                    for (i, &xi) in model.start.iter().enumerate() {
                        v += lin.coef[i][k] * xi;
                    }
                    v
                })
                .collect();
            outcome.report = Some(super::report::build_report(
                model,
                problem,
                &init_out,
                &outcome.values,
                &out,
                Some(&lin),
            ));
        }
    }
    Ok(outcome)
}

/// 분기 한정 마디를 한 번에 풀 개수. 한 덩어리가 끝날 때마다 중지 요청을 묻는다.
const NODE_CHUNK: u64 = 2_000;

/// 문제를 마디 [`NODE_CHUNK`]개씩 풀고, 덩어리가 끝날 때마다 `should_stop(덩어리 번호)`를 묻는다. 마디 합계는 [`MAX_NODES`]까지다.
/// 돌려주는 참은 중지 요청으로 멈췄다는 뜻이다. 첫 단체법 풀이(변수 200·행 1000 이하)는 끊을 수 없다.
fn drive(
    lp: Problem,
    mut should_stop: impl FnMut(u32) -> bool,
) -> Result<(LpOutcome, bool), LpError> {
    let mut options = SolveOptions::default();
    options.node_limit = Some(NODE_CHUNK);
    let mut outcome = lp.solve_with(options)?;
    let mut chunk = 1u32;
    while !outcome.is_optimal() && u64::from(chunk) * NODE_CHUNK < MAX_NODES {
        if should_stop(chunk) {
            return Ok((outcome, true));
        }
        outcome = outcome.resume()?;
        chunk += 1;
    }
    Ok((outcome, false))
}

/// 정수·이진 변수는 가까운 정수로 맞추고 아주 작은 값은 0으로 둔다.
fn settle(model: &Model<'_>, i: usize, value: f64) -> f64 {
    if model.integer[i] {
        value.round()
    } else if value.abs() < ZERO_COEF {
        0.0
    } else {
        value
    }
}

fn op_of(relation: Relation) -> ComparisonOp {
    match relation {
        Relation::Le => ComparisonOp::Le,
        Relation::Ge => ComparisonOp::Ge,
        _ => ComparisonOp::Eq,
    }
}

pub(super) fn holds(relation: Relation, lhs: f64, rhs: f64) -> bool {
    let slack = FEASIBLE_TOL * (1.0 + rhs.abs());
    match relation {
        Relation::Le => lhs <= rhs + slack,
        Relation::Ge => lhs >= rhs - slack,
        _ => (lhs - rhs).abs() <= slack,
    }
}

fn rhs_coef(lin: &Linear, var: usize, side: Side) -> f64 {
    match side {
        Side::Const(_) => 0.0,
        Side::Out(k) => lin.coef[var][k],
    }
}

fn rhs_const(lin: &Linear, side: Side) -> f64 {
    match side {
        Side::Const(c) => c,
        Side::Out(k) => lin.constant[k],
    }
}

/// 변수마다 한 걸음 옮겨 계수를 재고, 다른 두 점에서 예측과 맞는지 본다. 선형이 아니면 `None`.
fn linearize(model: &mut Model<'_>) -> Result<Option<Linear>, WhatIfError> {
    let n = model.vars.len();
    let base_x = model.start.clone();
    let base = model.at(&base_x)?;
    if base.iter().any(|v| !v.is_finite()) {
        return Err(not_number());
    }
    let mut coef = Vec::with_capacity(n);
    for i in 0..n {
        let mut x = base_x.clone();
        x[i] += 1.0;
        let out = model.at(&x)?;
        if out.iter().any(|v| !v.is_finite()) {
            return Err(not_number());
        }
        coef.push(
            out.iter()
                .zip(&base)
                .map(|(a, b)| a - b)
                .collect::<Vec<_>>(),
        );
    }
    let constant = (0..base.len())
        .map(|k| base[k] - (0..n).map(|i| coef[i][k] * base_x[i]).sum::<f64>())
        .collect();
    let lin = Linear { constant, coef };
    for probe in 0..2 {
        let x: Vec<f64> = (0..n)
            .map(|i| {
                base_x[i]
                    + if probe == 0 {
                        0.5 + 0.37 * i as f64
                    } else {
                        -1.25 - 0.11 * i as f64
                    }
            })
            .collect();
        let out = model.at(&x)?;
        for (k, actual) in out.iter().enumerate() {
            let predicted = lin.constant[k] + (0..n).map(|i| lin.coef[i][k] * x[i]).sum::<f64>();
            let scale = 1.0 + predicted.abs().max(actual.abs());
            if !actual.is_finite() || (actual - predicted).abs() > LINEAR_TOL * scale {
                return Ok(None);
            }
        }
    }
    Ok(Some(lin))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A subset-sum with no solution that the branch and bound can only prove by trying a great many nodes.
    fn hard_problem() -> Problem {
        let mut p = Problem::new(OptimizationDirection::Maximize);
        let weights = [
            1_131.0, 2_347.0, 3_571.0, 4_793.0, 5_927.0, 7_177.0, 8_233.0, 9_461.0, 10_657.0,
            11_867.0, 13_037.0, 14_243.0, 15_427.0, 16_661.0, 17_839.0, 19_031.0, 20_233.0,
            21_419.0, 22_651.0, 23_857.0,
        ];
        let vars: Vec<Variable> = weights.iter().map(|&w| p.add_binary_var(w)).collect();
        let mut expr = LinearExpr::empty();
        for (&v, &w) in vars.iter().zip(&weights) {
            expr.add(v, 2.0 * w);
        }
        p.add_constraint(expr, ComparisonOp::Eq, 123_457.0);
        p
    }

    #[test]
    fn the_branch_and_bound_runs_in_chunks_and_stops_between_them_when_asked() {
        let mut seen = Vec::new();
        let (outcome, stopped) = drive(hard_problem(), |chunk| {
            seen.push(chunk);
            chunk >= 3
        })
        .unwrap();
        assert!(
            stopped,
            "the stop request is honoured after the third chunk"
        );
        assert_eq!(seen, [1, 2, 3], "one question per finished chunk, no more");
        assert!(!outcome.is_optimal());
    }

    #[test]
    fn without_a_stop_request_the_search_ends_at_the_node_budget() {
        let mut chunks = 0;
        let result = drive(hard_problem(), |chunk| {
            chunks = chunk;
            false
        });
        assert!(chunks <= (MAX_NODES / NODE_CHUNK) as u32, "{chunks}");
        // Either the problem is proved infeasible inside the budget or the budget ends it: never a hang.
        assert!(result.is_err() || matches!(result, Ok((_, false))));
    }
}
