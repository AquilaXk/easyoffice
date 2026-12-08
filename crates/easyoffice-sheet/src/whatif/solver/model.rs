//! 해 찾기 문제를 계산 함수로 바꾼다: 변수 값 벡터 -> 목표 셀·제한 조건 양변의 숫자.

use super::{
    Constraint, Relation, Rhs, SolverProblem, MAX_CONSTRAINT_ENTRIES, MAX_ROWS, MAX_VARIABLES,
};
use crate::whatif::{CellAddr, Probe, WhatIfError};
use crate::WorkbookEngine;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// 제한 조건 오른쪽: 상수거나 읽은 셀의 번호.
#[derive(Debug, Clone, Copy)]
pub(super) enum Side {
    Const(f64),
    Out(usize),
}

/// 펼친 제한 조건 한 행: `outputs[lhs] 관계 rhs`. 관계는 `Le`·`Eq`·`Ge`만 온다.
#[derive(Debug, Clone, Copy)]
pub(super) struct Row {
    pub lhs: usize,
    pub relation: Relation,
    pub rhs: Side,
}

pub(super) struct Model<'a> {
    probe: Probe<'a>,
    cancel: &'a AtomicBool,
    pub vars: Vec<CellAddr>,
    outputs: Vec<CellAddr>,
    pub rows: Vec<Row>,
    pub integer: Vec<bool>,
    pub binary: Vec<bool>,
    /// 지금 시트에 있는 변수 값(숫자가 아니면 0).
    pub start: Vec<f64>,
    pub points: u64,
}

fn invalid(msg: &str) -> WhatIfError {
    WhatIfError::Invalid(format!("해 찾기: {msg}"))
}

fn limit(msg: String) -> WhatIfError {
    WhatIfError::Limit(format!("해 찾기: {msg}"))
}

fn key(cell: &CellAddr) -> (String, u64) {
    (cell.sheet.clone(), cell.at.0)
}

impl<'a> Model<'a> {
    pub(super) fn build(
        wb: &WorkbookEngine,
        problem: &SolverProblem,
        cancel: &'a AtomicBool,
    ) -> Result<Self, WhatIfError> {
        let n = problem.variables.len();
        if n == 0 {
            return Err(invalid("변수 셀이 없습니다."));
        }
        if n > MAX_VARIABLES {
            return Err(limit(format!("변수 셀은 {MAX_VARIABLES}개까지입니다.")));
        }
        if problem.constraints.len() > MAX_CONSTRAINT_ENTRIES {
            return Err(limit(format!(
                "제한 조건은 {MAX_CONSTRAINT_ENTRIES}줄까지입니다."
            )));
        }
        let probe = Probe::new(wb, u64::MAX);
        let mut var_index: HashMap<(String, u64), usize> = HashMap::new();
        let mut start = Vec::with_capacity(n);
        for (i, var) in problem.variables.iter().enumerate() {
            if !probe.has_sheet(&var.sheet) {
                return Err(invalid("변수 셀의 시트를 찾을 수 없습니다."));
            }
            if var_index.insert(key(var), i).is_some() {
                return Err(invalid("변수 셀이 겹칩니다."));
            }
            if probe.raw(var).is_some_and(|raw| raw.starts_with('=')) {
                return Err(invalid("변수 셀에는 수식이 있으면 안 됩니다."));
            }
            start.push(
                probe
                    .peek(var)
                    .as_number()
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0),
            );
        }
        let mut model = Self {
            probe,
            cancel,
            vars: problem.variables.clone(),
            outputs: Vec::new(),
            rows: Vec::new(),
            integer: vec![false; n],
            binary: vec![false; n],
            start,
            points: 0,
        };
        let mut out_index: HashMap<(String, u64), usize> = HashMap::new();
        model.output_of(&problem.objective, &mut out_index)?;
        for constraint in &problem.constraints {
            model.add_constraint(constraint, &var_index, &mut out_index)?;
        }
        Ok(model)
    }

    fn output_of(
        &mut self,
        cell: &CellAddr,
        index: &mut HashMap<(String, u64), usize>,
    ) -> Result<usize, WhatIfError> {
        if !self.probe.has_sheet(&cell.sheet) {
            return Err(invalid("셀의 시트를 찾을 수 없습니다."));
        }
        let next = self.outputs.len();
        let at = *index.entry(key(cell)).or_insert(next);
        if at == next {
            self.outputs.push(cell.clone());
        }
        Ok(at)
    }

    fn add_constraint(
        &mut self,
        constraint: &Constraint,
        var_index: &HashMap<(String, u64), usize>,
        out_index: &mut HashMap<(String, u64), usize>,
    ) -> Result<(), WhatIfError> {
        if constraint.lhs.is_empty() {
            return Err(invalid("제한 조건의 셀이 비었습니다."));
        }
        if matches!(constraint.relation, Relation::Int | Relation::Bin) {
            for cell in &constraint.lhs {
                let &i = var_index
                    .get(&key(cell))
                    .ok_or_else(|| invalid("정수·이진 조건은 변수 셀에만 걸 수 있습니다."))?;
                self.integer[i] = true;
                self.binary[i] |= constraint.relation == Relation::Bin;
            }
            return Ok(());
        }
        let rhs_cells = match &constraint.rhs {
            Rhs::Cells(cells) if cells.len() == constraint.lhs.len() || cells.len() == 1 => {
                Some(cells)
            }
            Rhs::Cells(_) => return Err(invalid("제한 조건 양쪽의 셀 개수가 다릅니다.")),
            Rhs::Number(n) if n.is_finite() => None,
            Rhs::Number(_) | Rhs::None => {
                return Err(invalid("제한 조건 오른쪽 값이 올바르지 않습니다."))
            }
        };
        if self.rows.len() + constraint.lhs.len() > MAX_ROWS {
            return Err(limit(format!("제한 조건 행은 {MAX_ROWS}개까지입니다.")));
        }
        for (i, cell) in constraint.lhs.iter().enumerate() {
            let lhs = self.output_of(cell, out_index)?;
            let rhs = match (&constraint.rhs, rhs_cells) {
                (Rhs::Number(n), _) => Side::Const(*n),
                (_, Some(cells)) => Side::Out(self.output_of(&cells[i % cells.len()], out_index)?),
                _ => unreachable!("숫자도 셀도 아닌 오른쪽은 위에서 거부했다"),
            };
            self.rows.push(Row {
                lhs,
                relation: constraint.relation,
                rhs,
            });
        }
        Ok(())
    }

    /// 변수 값 `x`에서 읽은 셀 값들(목표 셀이 0번). 숫자가 아닌 셀은 NaN이다. 취소되면 `Cancelled`.
    pub(super) fn at(&mut self, x: &[f64]) -> Result<Vec<f64>, WhatIfError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(WhatIfError::Cancelled);
        }
        for (cell, value) in self.vars.iter().zip(x) {
            self.probe.put_number(cell, *value)?;
        }
        self.points += 1;
        let mut out = Vec::with_capacity(self.outputs.len());
        for cell in &self.outputs {
            let value = self.probe.eval(cell)?;
            out.push(value.as_number().unwrap_or(f64::NAN));
        }
        Ok(out)
    }

    /// 취소 표지가 켜졌는지(계산 사이사이에 묻는다).
    pub(super) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub(super) fn output_a1(&self, idx: usize) -> String {
        self.outputs
            .get(idx)
            .map(|c| c.at.to_a1())
            .unwrap_or_default()
    }

    pub(super) fn side(out: &[f64], side: Side) -> f64 {
        match side {
            Side::Const(c) => c,
            Side::Out(i) => out[i],
        }
    }

    /// `out`이 모든 제한 조건을 `tol` 안에서 만족하는지(숫자가 아닌 값이 있으면 거짓).
    pub(super) fn feasible(&self, out: &[f64], tol: f64) -> bool {
        self.rows.iter().all(|row| {
            let (l, r) = (out[row.lhs], Self::side(out, row.rhs));
            let slack = tol * (1.0 + r.abs());
            match row.relation {
                Relation::Le => l <= r + slack,
                Relation::Ge => l >= r - slack,
                _ => (l - r).abs() <= slack,
            }
        })
    }
}
