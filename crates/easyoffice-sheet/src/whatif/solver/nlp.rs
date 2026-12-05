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
/// 수렴으로 보는 목표 변화(상대).
const CONVERGED: f64 = 1e-9;
/// 제한 조건 만족 허용 오차(COBYLA의 정밀도에 맞춘다).
const FEASIBLE_TOL: f64 = 1e-4;
/// 계산할 수 없는 점에 주는 벌점.
const PENALTY: f64 = 1e30;

struct Shared<'m, 'a> {
    model: &'m mut Model<'a>,
    x: Vec<f64>,
    out: Vec<f64>,
    error: Option<WhatIfError>,
}

impl Shared<'_, '_> {
    fn outputs(&mut self, x: &[f64]) -> Option<&[f64]> {
        if self.error.is_some() {
            return None;
        }
        if self.out.is_empty() || self.x != x {
            if self.model.points >= MAX_GRG_POINTS {
                self.error = Some(WhatIfError::Limit(
                    "해 찾기: 계산한 점이 한도를 넘었습니다.".to_string(),
                ));
                return None;
            }
            match self.model.at(x) {
                Ok(out) => {
                    self.x = x.to_vec();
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
    let bounds = vec![(lower, PENALTY); model.vars.len()];
    let start: Vec<f64> = model.start.iter().map(|v| v.max(lower)).collect();
    let rho: Vec<f64> = start.iter().map(|v| 0.5 * v.abs().max(1.0)).collect();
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
        ftol_rel: CONVERGED,
        xtol_rel: CONVERGED,
        ..StopTols::default()
    };
    let mut x = start;
    let mut previous = f64::INFINITY;
    let mut status = SolveStatus::LimitReached;
    loop {
        let result = minimize(
            objective,
            &x,
            &bounds,
            &cons_refs,
            (),
            CHUNK_EVALS,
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
        if finished || (previous - value).abs() <= CONVERGED * (1.0 + value.abs()) {
            status = SolveStatus::Converged;
            break;
        }
        previous = value;
    }
    let error = shared.borrow_mut().error.take();
    drop(cons_refs);
    drop(cons);
    let model = shared.into_inner().model;
    match error {
        Some(WhatIfError::Cancelled) => return Ok(outcome(model, SolveStatus::Cancelled, x, None)),
        Some(WhatIfError::Limit(_)) => status = SolveStatus::LimitReached,
        Some(err) => return Err(err),
        None => {}
    }
    let out = match model.at(&x) {
        Ok(out) => out,
        Err(WhatIfError::Cancelled) => return Ok(outcome(model, SolveStatus::Cancelled, x, None)),
        Err(err) => return Err(err),
    };
    if status == SolveStatus::Converged && !model.feasible(&out, FEASIBLE_TOL) {
        status = SolveStatus::Infeasible;
    }
    Ok(outcome(
        model,
        status,
        x,
        Some(out[0]).filter(|v| v.is_finite()),
    ))
}

fn outcome(
    model: &Model<'_>,
    status: SolveStatus,
    values: Vec<f64>,
    objective: Option<f64>,
) -> SolveOutcome {
    SolveOutcome {
        status,
        values,
        objective,
        points: model.points,
    }
}
