//! `GRG 비선형`의 자리: 도함수 없이 제한 조건을 다루는 COBYLA(`cobyla`, NLopt 2.7.1 이식)를 평가 횟수 예산 안에서 되풀이한다.
//!
//! COBYLA는 취소 신호를 받지 않아서 [`CHUNK_EVALS`]번씩 끊어 돌리고, 끊는 자리마다 가장 좋은 점에서 다시 시작한다. 끊는 자리마다
//! 취소 표지와 점 예산을 본다. 정수·이진 제한 조건은 지원하지 않는다(거부).

use super::model::{Model, Side};
use super::{Goal, Relation, SolveOutcome, SolveStatus, SolverProblem, MAX_GRG_POINTS};
use crate::whatif::WhatIfError;
use cobyla::{minimize, Func, RhoBeg, StopTols, SuccessStatus};
use std::cell::RefCell;

/// 한 번에 COBYLA에 주는 평가 횟수.
const CHUNK_EVALS: usize = 400;
/// 제한 조건 만족 허용 오차(COBYLA의 정밀도에 맞춘다).
const FEASIBLE_TOL: f64 = 1e-4;
/// 계산할 수 없는 점에 주는 벌점.
const PENALTY: f64 = 1e30;

struct Shared<'m, 'a> {
    model: &'m mut Model<'a>,
    x: Vec<f64>,
    out: Vec<f64>,
    max_points: u64,
    scales: Vec<f64>,
    error: Option<WhatIfError>,
}

impl Shared<'_, '_> {
    fn outputs(&mut self, scaled_x: &[f64]) -> Option<&[f64]> {
        if self.error.is_some() {
            return None;
        }
        let unscaled: Vec<f64> = scaled_x
            .iter()
            .zip(&self.scales)
            .map(|(&v, &s)| v * s)
            .collect();
        if self.out.is_empty() || self.x != unscaled {
            if self.model.points >= self.max_points {
                self.error = Some(WhatIfError::Limit(
                    "해 찾기: 계산한 점이 한도를 넘었습니다.".to_string(),
                ));
                return None;
            }
            match self.model.at(&unscaled) {
                Ok(out) => {
                    self.x = unscaled;
                    self.out = out;
                }
                Err(err) => {
                    self.error = Some(err);
                    return None;
                }
            }
        }
        Some(&self.out)
    }
}

fn goal_value(goal: Goal, objective: f64) -> f64 {
    if !objective.is_finite() {
        return PENALTY;
    }
    match goal {
        Goal::Max => -objective,
        Goal::Min => objective,
        Goal::Value(v) => (objective - v) * (objective - v),
    }
}

/// `row`가 만족될수록 커지는 여유(0 이상이면 만족). `Eq`는 위·아래 두 부등식으로 나눈다.
fn slack(relation: Relation, lhs: f64, rhs: f64, upper: bool) -> f64 {
    if !lhs.is_finite() || !rhs.is_finite() {
        return -PENALTY;
    }
    match (relation, upper) {
        (Relation::Le, _) | (Relation::Eq, true) => rhs - lhs,
        _ => lhs - rhs,
    }
}

pub(super) fn solve(
    model: &mut Model<'_>,
    problem: &SolverProblem,
) -> Result<SolveOutcome, WhatIfError> {
    if model.integer.iter().any(|&i| i) {
        return Err(WhatIfError::Invalid(
            "해 찾기: GRG 비선형 해법은 정수·이진 제한 조건을 지원하지 않습니다.".to_string(),
        ));
    }
    let lower = if problem.assume_non_negative {
        0.0
    } else {
        -PENALTY
    };
    let scales: Vec<f64> = if problem.options.auto_scaling {
        model.start.iter().map(|v| v.abs().max(1.0)).collect()
    } else {
        vec![1.0; model.vars.len()]
    };
    let bounds: Vec<(f64, f64)> = scales.iter().map(|&s| (lower / s, PENALTY / s)).collect();
    let start: Vec<f64> = model
        .start
        .iter()
        .zip(&scales)
        .map(|(&v, &s)| (v.max(lower)) / s)
        .collect();
    let rho: Vec<f64> = start.iter().map(|v| 0.5 * v.abs().max(1.0)).collect();
    let max_points =
        (u64::from(problem.options.max_iterations).saturating_mul(20)).min(MAX_GRG_POINTS);
    let conv_tol = problem.options.convergence.clamp(1e-12, 1.0);
    let feas_tol = problem.options.precision.max(FEASIBLE_TOL);
    let initial_out = if problem.include_report {
        match model.at(&model.start.clone()) {
            Ok(out) => Some(out),
            Err(WhatIfError::Cancelled) => {
                return Ok(outcome(
                    model,
                    SolveStatus::Cancelled,
                    model.start.clone(),
                    None,
                    None,
                ))
            }
            Err(err) => return Err(err),
        }
    } else {
        None
    };
    let rows: Vec<(usize, Relation, Side, bool)> = model
        .rows
        .iter()
        .flat_map(|r| {
            let both = r.relation == Relation::Eq;
            std::iter::once((r.lhs, r.relation, r.rhs, true))
                .chain(both.then_some((r.lhs, r.relation, r.rhs, false)))
        })
        .collect();
    let shared = RefCell::new(Shared {
        model,
        x: Vec::new(),
        out: Vec::new(),
        max_points,
        scales: scales.clone(),
        error: None,
    });
    let objective = |x: &[f64], _: &mut ()| match shared.borrow_mut().outputs(x) {
        Some(out) => goal_value(problem.goal, out[0]),
        None => PENALTY,
    };
    let cons: Vec<Box<dyn Func<()> + '_>> = rows
        .iter()
        .map(|&(lhs, relation, rhs, upper)| {
            let shared = &shared;
            Box::new(
                move |x: &[f64], _: &mut ()| match shared.borrow_mut().outputs(x) {
                    Some(out) => slack(relation, out[lhs], Model::side(out, rhs), upper),
                    None => -PENALTY,
                },
            ) as Box<dyn Func<()>>
        })
        .collect();
    let cons_refs: Vec<&dyn Func<()>> = cons.iter().map(|c| c.as_ref()).collect();
    let tols = StopTols {
        ftol_rel: conv_tol,
        xtol_rel: conv_tol,
        ..StopTols::default()
    };
    let mut x = start;
    let mut previous = f64::INFINITY;
    let mut status = SolveStatus::LimitReached;
    loop {
        let remaining = max_points.saturating_sub(shared.borrow().model.points);
        if remaining == 0 {
            status = SolveStatus::LimitReached;
            break;
        }
        let chunk = CHUNK_EVALS.min(remaining as usize);
        let result = minimize(
            objective,
            &x,
            &bounds,
            &cons_refs,
            (),
            chunk,
            RhoBeg::Set(rho.clone()),
            Some(tols.clone()),
        );
        let (finished, next, value) = match result {
            Ok((st, next, value)) => (!matches!(st, SuccessStatus::MaxEvalReached), next, value),
            Err((_, next, value)) => (true, next, value),
        };
        x = next;
        if shared.borrow().error.is_some() {
            break;
        }
        if finished || (previous - value).abs() <= conv_tol * (1.0 + value.abs()) {
            status = SolveStatus::Converged;
            break;
        }
        previous = value;
    }
    let error = shared.borrow_mut().error.take();
    drop(cons_refs);
    drop(cons);
    let model = shared.into_inner().model;
    let unscaled_x: Vec<f64> = x.iter().zip(&scales).map(|(&v, &s)| v * s).collect();
    match error {
        Some(WhatIfError::Cancelled) => {
            return Ok(outcome(
                model,
                SolveStatus::Cancelled,
                unscaled_x,
                None,
                None,
            ))
        }
        Some(WhatIfError::Limit(_)) => status = SolveStatus::LimitReached,
        Some(err) => return Err(err),
        None => {}
    }
    let out = match model.at(&unscaled_x) {
        Ok(out) => out,
        Err(WhatIfError::Cancelled) => {
            return Ok(outcome(
                model,
                SolveStatus::Cancelled,
                unscaled_x,
                None,
                None,
            ))
        }
        Err(err) => return Err(err),
    };
    if status == SolveStatus::Converged && !model.feasible(&out, feas_tol) {
        status = SolveStatus::Infeasible;
    }
    let report = if problem.include_report
        && matches!(status, SolveStatus::Converged | SolveStatus::LimitReached)
    {
        let init = initial_out.as_deref().unwrap_or(&out);
        Some(super::report::build_report(
            model,
            problem,
            init,
            &unscaled_x,
            &out,
            None,
        ))
    } else {
        None
    };
    Ok(outcome(
        model,
        status,
        unscaled_x,
        Some(out[0]).filter(|v| v.is_finite()),
        report,
    ))
}

fn outcome(
    model: &Model<'_>,
    status: SolveStatus,
    values: Vec<f64>,
    objective: Option<f64>,
    report: Option<super::SolverReport>,
) -> SolveOutcome {
    SolveOutcome {
        status,
        values,
        objective,
        points: model.points,
        report,
    }
}
