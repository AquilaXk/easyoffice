//! 가상 분석과 해 찾기의 엔진 쪽 계산(PD-464). 통합 문서 복사본의 입력 셀 값을 바꿔 가며 수식 셀을 다시 계산한다.
//!
//! - [`data_table`]: 데이터 테이블(1변수·2변수)의 결과 칸 계산.
//! - [`scenario`]: 시나리오 요약 시트에 들어갈 결과 셀 값 계산.
//! - [`solver`]: 해 찾기(단순 LP·GRG 비선형).
//! - [`flash_fill`]: 빠른 채우기(예시에서 문자열 변환 규칙을 찾음).
//!
//! 모든 경로는 상한(셀 수·평가 횟수·변수 수)을 먼저 검사하고 넘으면 [`WhatIfError::Limit`]로 거부한다(Fail-Closed).
//! 시간 대신 평가 횟수로 예산을 잡아 결과가 기계와 상관없이 같다.

pub mod analysis;
pub mod data_table;
pub mod flash_fill;
pub mod scenario;
pub mod solver;

use crate::{CellValueKind, EvaluatedCellValue, PackedCellCoordinate, WorkbookEngine};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

/// 시트 이름과 셀 위치.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellAddr {
    pub sheet: String,
    pub at: PackedCellCoordinate,
}

impl CellAddr {
    pub fn new(sheet: impl Into<String>, row: u32, col: u32) -> Result<Self, WhatIfError> {
        let at = PackedCellCoordinate::new(row, col)
            .map_err(|err| WhatIfError::Invalid(err.to_string()))?;
        Ok(Self {
            sheet: sheet.into(),
            at,
        })
    }

    pub(crate) fn a1(&self) -> String {
        self.at.to_a1()
    }
}

/// 가상 분석 계산이 실패한 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhatIfError {
    /// 요청이 올바르지 않다(범위·입력 셀·인수).
    Invalid(String),
    /// 상한을 넘었다.
    Limit(String),
    /// 사용자가 취소했다.
    Cancelled,
}

impl fmt::Display for WhatIfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) | Self::Limit(msg) => f.write_str(msg),
            Self::Cancelled => f.write_str("사용자가 취소했습니다."),
        }
    }
}

impl std::error::Error for WhatIfError {}

/// 통합 문서 복사본 하나와 평가 횟수. 입력 셀을 바꾸고 다른 셀을 읽는 데 쓴다.
pub(crate) struct Probe<'a> {
    wb: WorkbookEngine,
    evaluations: u64,
    budget: u64,
    cancel: Option<&'a AtomicBool>,
}

impl<'a> Probe<'a> {
    pub(crate) fn new(wb: &WorkbookEngine, budget: u64) -> Self {
        Self {
            wb: wb.clone(),
            evaluations: 0,
            budget,
            cancel: None,
        }
    }

    /// 평가 하나마다 `cancel`을 보게 한다(켜져 있으면 [`WhatIfError::Cancelled`]).
    pub(crate) fn with_cancel(mut self, cancel: &'a AtomicBool) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub(crate) fn evaluations(&self) -> u64 {
        self.evaluations
    }

    pub(crate) fn has_sheet(&self, name: &str) -> bool {
        self.wb.sheet(name).is_some()
    }

    /// 평가 횟수를 한 번 쓴다. 예산이 없으면 거부한다.
    fn charge(&mut self) -> Result<(), WhatIfError> {
        if self.cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(WhatIfError::Cancelled);
        }
        if self.evaluations >= self.budget {
            return Err(WhatIfError::Limit(format!(
                "계산 횟수가 {}번을 넘었습니다.",
                self.budget
            )));
        }
        self.evaluations += 1;
        Ok(())
    }

    pub(crate) fn raw(&self, cell: &CellAddr) -> Option<String> {
        self.wb
            .sheet(&cell.sheet)?
            .get_raw_cell(&cell.a1())
            .map(str::to_string)
    }

    /// 셀을 원래 입력 문자열로 되돌린다(빈 칸이면 지움).
    pub(crate) fn restore(
        &mut self,
        cell: &CellAddr,
        raw: Option<&str>,
    ) -> Result<(), WhatIfError> {
        self.wb
            .set_cell(&cell.sheet, &cell.a1(), raw.unwrap_or(""))
            .map_err(|err| WhatIfError::Invalid(err.to_string()))
    }

    /// 셀에 계산된 값을 넣는다. 숫자·글자·논리값은 종류를 지정해 `=`나 숫자 모양 글자가 수식으로 읽히지 않게 한다.
    pub(crate) fn put(
        &mut self,
        cell: &CellAddr,
        value: &EvaluatedCellValue,
    ) -> Result<(), WhatIfError> {
        let (raw, kind) = match value {
            EvaluatedCellValue::Number(n) if n.is_finite() => {
                (format!("{n}"), CellValueKind::Number)
            }
            EvaluatedCellValue::Text(s) => (s.clone(), CellValueKind::Text),
            EvaluatedCellValue::Boolean(b) => (
                if *b { "TRUE" } else { "FALSE" }.to_string(),
                CellValueKind::Boolean,
            ),
            EvaluatedCellValue::Empty => (String::new(), CellValueKind::Text),
            EvaluatedCellValue::Number(_) | EvaluatedCellValue::Error(_) => {
                return Err(WhatIfError::Invalid(
                    "입력 값이 숫자나 글자가 아닙니다.".to_string(),
                ))
            }
        };
        self.wb
            .set_cell_typed(&cell.sheet, &cell.a1(), raw, Some(kind))
            .map_err(|err| WhatIfError::Invalid(err.to_string()))
    }

    pub(crate) fn put_number(&mut self, cell: &CellAddr, n: f64) -> Result<(), WhatIfError> {
        self.put(cell, &EvaluatedCellValue::Number(n))
    }

    /// 셀을 계산한다(평가 횟수 1).
    pub(crate) fn eval(&mut self, cell: &CellAddr) -> Result<EvaluatedCellValue, WhatIfError> {
        self.charge()?;
        Ok(self.wb.evaluate_cell(&cell.sheet, &cell.a1()))
    }

    /// 입력을 바꾸지 않고 읽는 값(평가 횟수 0). 머리글 값을 읽는 데 쓴다.
    pub(crate) fn peek(&self, cell: &CellAddr) -> EvaluatedCellValue {
        self.wb.evaluate_cell(&cell.sheet, &cell.a1())
    }
}
