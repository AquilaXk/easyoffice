//! 데이터 ▸ 분석 ▸ 해 찾기. 목표 셀·변수 셀·제한 조건을 받아 `단순 LP`(선형, `microlp`)나 `GRG 비선형`(`cobyla`)으로 푼다.
//!
//! 시트 수식은 계산 함수로만 보인다. 그래서 변수 셀 값을 바꿔 목표 셀과 제한 조건 양변을 읽는다([`model::Model`]).
//! - `단순 LP`: 변수마다 한 걸음씩 옮겨 계수를 잡고, 다른 두 점에서 선형이 맞는지 확인한다. 아니면 [`SolveStatus::NotLinear`].
//! - `GRG 비선형`: 도함수 없이 제한 조건을 다루는 COBYLA를 평가 횟수 예산 안에서 되풀이한다.
//!
//! 상한: 변수 [`MAX_VARIABLES`]개, 제한 조건 [`MAX_CONSTRAINT_ENTRIES`]줄(펼친 행 [`MAX_ROWS`]개), GRG 평가 [`MAX_GRG_POINTS`]점,
//! 분기 한정 마디 [`MAX_NODES`]개. 취소 표지는 점마다·되풀이마다 본다.

mod lp;
mod model;
mod nlp;
mod report;

use super::{CellAddr, WhatIfError};
use crate::WorkbookEngine;
use std::sync::atomic::AtomicBool;

pub use report::{ConstraintReport, SolverReport, VarReport};

pub const MAX_VARIABLES: usize = 200;
pub const MAX_CONSTRAINT_ENTRIES: usize = 100;
pub const MAX_ROWS: usize = 1_000;
pub const MAX_GRG_POINTS: u64 = 20_000;
pub const MAX_NODES: u64 = 100_000;
pub const MAX_ITERATIONS: u32 = 10_000;

/// 해 찾기 옵션(제한 조건 정밀도·수렴·반복·정수 최적성·자동 배율, PD-476).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolverOptions {
    pub precision: f64,
    pub convergence: f64,
    pub max_iterations: u32,
    pub integer_tolerance: f64,
    pub auto_scaling: bool,
}

impl Default for SolverOptions {
    fn default() -> Self {
        Self {
            precision: 1e-6,
            convergence: 1e-4,
            max_iterations: 100,
            integer_tolerance: 0.01,
            auto_scaling: false,
        }
    }
}

impl SolverOptions {
    pub fn validate(&self) -> Result<(), WhatIfError> {
        if !self.precision.is_finite() || !(1e-12..=1.0).contains(&self.precision) {
            return Err(WhatIfError::Invalid(
                "해 찾기 옵션: 제한 조건 정밀도가 허용 범위(1e-12..1)를 벗어났습니다.".to_string(),
            ));
        }
        if !self.convergence.is_finite() || !(1e-12..=1.0).contains(&self.convergence) {
            return Err(WhatIfError::Invalid(
                "해 찾기 옵션: 수렴 값이 허용 범위(1e-12..1)를 벗어났습니다.".to_string(),
            ));
        }
        if self.max_iterations == 0 || self.max_iterations > MAX_ITERATIONS {
            return Err(WhatIfError::Invalid(format!(
                "해 찾기 옵션: 반복 횟수는 1~{MAX_ITERATIONS} 사이여야 합니다."
            )));
        }
        if !self.integer_tolerance.is_finite() || !(0.0..=1.0).contains(&self.integer_tolerance) {
            return Err(WhatIfError::Invalid(
                "해 찾기 옵션: 정수 최적성 허용 오차는 0~100% 사이여야 합니다.".to_string(),
            ));
        }
        Ok(())
    }
}

/// 목표 셀 목표: 최대·최소·지정값.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Goal {
    Max,
    Min,
    Value(f64),
}

/// 제한 조건 관계. `Int`·`Bin`은 변수 셀을 정수·이진으로 묶는다(오른쪽 값 없음).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Le,
    Eq,
    Ge,
    Int,
    Bin,
}

/// 제한 조건의 오른쪽: 숫자 하나, 셀 목록(왼쪽과 같은 개수거나 하나), 없음(`Int`·`Bin`).
#[derive(Debug, Clone, PartialEq)]
pub enum Rhs {
    None,
    Number(f64),
    Cells(Vec<CellAddr>),
}

/// 제한 조건 한 줄: 왼쪽 셀들이 모두 오른쪽과의 관계를 만족해야 한다.
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub lhs: Vec<CellAddr>,
    pub relation: Relation,
    pub rhs: Rhs,
}

/// 해법.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    SimplexLp,
    Grg,
}

/// 해 찾기 문제.
#[derive(Debug, Clone)]
pub struct SolverProblem {
    pub objective: CellAddr,
    pub goal: Goal,
    pub variables: Vec<CellAddr>,
    pub constraints: Vec<Constraint>,
    pub method: Method,
    /// `제한되지 않는 변수를 음이 아닌 수로 설정`.
    pub assume_non_negative: bool,
    pub options: SolverOptions,
    pub include_report: bool,
}

/// 결과 상태. 화면은 `해 찾기 결과` 대화상자 문구로 옮긴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveStatus {
    /// 모든 제한 조건과 최적 상태가 만족됐다(단순 LP).
    Optimal,
    /// 국소 해에 수렴했고 제한 조건이 만족됐다(GRG).
    Converged,
    /// 실행 가능한 해가 없다.
    Infeasible,
    /// 목표 셀 값이 한없이 개선된다.
    Unbounded,
    /// 선형 모델 가정을 만족하지 않는다.
    NotLinear,
    /// 평가·마디 예산을 다 써서 멈췄다.
    LimitReached,
    /// 취소됐다. `values`는 그때까지의 가장 좋은 점이다.
    Cancelled,
}

/// 해 찾기 결과. `values`는 변수 셀 순서이고 `objective`는 그 점의 목표 셀 값이다.
#[derive(Debug, Clone, PartialEq)]
pub struct SolveOutcome {
    pub status: SolveStatus,
    pub values: Vec<f64>,
    pub objective: Option<f64>,
    /// 목표·제한 조건 셀을 읽은 점의 수.
    pub points: u64,
    pub report: Option<SolverReport>,
}

/// 해 찾기를 실행한다. 통합 문서는 바꾸지 않는다(복사본에서 계산하고, 값 반영은 호출 쪽이 한다).
pub fn solve(
    wb: &WorkbookEngine,
    problem: &SolverProblem,
    cancel: &AtomicBool,
) -> Result<SolveOutcome, WhatIfError> {
    problem.options.validate()?;
    let mut model = model::Model::build(wb, problem, cancel)?;
    match problem.method {
        Method::SimplexLp => lp::solve(&mut model, problem),
        Method::Grg => nlp::solve(&mut model, problem),
    }
}
