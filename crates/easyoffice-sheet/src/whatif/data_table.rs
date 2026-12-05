//! 데이터 ▸ 예측 ▸ 가상 분석 ▸ 데이터 테이블의 결과 칸 계산.
//!
//! 사용자가 고른 범위(머리글 포함)와 행·열 입력 셀을 받는다. 배치는 공식 도움말을 따른다.
//! - 열 입력 셀만: 값은 왼쪽 열, 수식은 값 열 바로 위 행의 오른쪽 칸들.
//! - 행 입력 셀만: 값은 위쪽 행, 수식은 첫 값 왼쪽 열의 아래 칸들.
//! - 둘 다: 왼쪽 위 모서리에 수식, 위쪽 행에 행 값, 왼쪽 열에 열 값.
//!
//! 결과 칸 `(r, c)`는 입력 셀을 그 칸의 값으로 바꾸고 수식 셀을 다시 계산한 값이다.
//! 한 번에 계산하는 칸은 [`MAX_TABLE_CELLS`]개까지다.

use super::{CellAddr, Probe, WhatIfError};
use crate::{EvaluatedCellValue, WorkbookEngine};
use std::sync::atomic::AtomicBool;

/// 한 데이터 테이블의 결과 칸 상한.
pub const MAX_TABLE_CELLS: usize = 20_000;

/// 데이터 테이블 요청. 범위는 0부터 세는 닫힌 구간이고 머리글(수식·입력 값)을 포함한다.
#[derive(Debug, Clone)]
pub struct DataTableSpec {
    pub sheet: String,
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
    pub row_input: Option<CellAddr>,
    pub col_input: Option<CellAddr>,
}

/// 결과 칸의 값. `values`는 행 우선이고 `top`·`left`는 결과 칸 영역의 왼쪽 위(머리글 다음)다.
#[derive(Debug, Clone, PartialEq)]
pub struct DataTableResult {
    pub top: u32,
    pub left: u32,
    pub rows: u32,
    pub cols: u32,
    pub values: Vec<EvaluatedCellValue>,
    pub evaluations: u64,
}

fn invalid(msg: &str) -> WhatIfError {
    WhatIfError::Invalid(format!("데이터 테이블: {msg}"))
}

fn at(spec: &DataTableSpec, row: u32, col: u32) -> Result<CellAddr, WhatIfError> {
    CellAddr::new(spec.sheet.clone(), row, col)
}

fn check_input(spec: &DataTableSpec, input: &CellAddr) -> Result<(), WhatIfError> {
    if input.sheet != spec.sheet {
        return Err(invalid(
            "입력 셀은 데이터 테이블과 같은 시트에 있어야 합니다.",
        ));
    }
    let (row, col) = (input.at.row(), input.at.col());
    if row > spec.top && row <= spec.bottom && col > spec.left && col <= spec.right {
        return Err(invalid("입력 셀이 결과 칸 안에 있습니다."));
    }
    Ok(())
}

/// 데이터 테이블 결과 칸을 계산한다.
pub fn compute(
    wb: &WorkbookEngine,
    spec: &DataTableSpec,
    cancel: &AtomicBool,
) -> Result<DataTableResult, WhatIfError> {
    if spec.row_input.is_none() && spec.col_input.is_none() {
        return Err(invalid("행 입력 셀이나 열 입력 셀이 필요합니다."));
    }
    if spec.bottom <= spec.top || spec.right <= spec.left {
        return Err(invalid("범위가 머리글과 결과 칸을 담기에 작습니다."));
    }
    for input in spec.row_input.iter().chain(spec.col_input.iter()) {
        check_input(spec, input)?;
    }
    let rows = spec.bottom - spec.top;
    let cols = spec.right - spec.left;
    let total = rows as usize * cols as usize;
    if total > MAX_TABLE_CELLS {
        return Err(WhatIfError::Limit(format!(
            "데이터 테이블은 결과 칸 {MAX_TABLE_CELLS}개까지 계산합니다."
        )));
    }
    let mut probe = Probe::new(wb, total as u64).with_cancel(cancel);
    if !probe.has_sheet(&spec.sheet) {
        return Err(invalid("시트를 찾을 수 없습니다."));
    }
    let row_values = header_values(&probe, spec, true)?;
    let col_values = header_values(&probe, spec, false)?;
    let mut values = Vec::with_capacity(total);
    for r in 0..rows {
        for c in 0..cols {
            if let Some(input) = &spec.row_input {
                probe.put(input, &row_values[c as usize])?;
            }
            if let Some(input) = &spec.col_input {
                probe.put(input, &col_values[r as usize])?;
            }
            values.push(probe.eval(&formula_cell(spec, r, c)?)?);
        }
    }
    Ok(DataTableResult {
        top: spec.top + 1,
        left: spec.left + 1,
        rows,
        cols,
        values,
        evaluations: probe.evaluations(),
    })
}

/// 머리글 값. 행 값은 위쪽 행(결과 열마다), 열 값은 왼쪽 열(결과 행마다)이다.
fn header_values(
    probe: &Probe,
    spec: &DataTableSpec,
    along_row: bool,
) -> Result<Vec<EvaluatedCellValue>, WhatIfError> {
    let used = if along_row {
        spec.row_input.is_some()
    } else {
        spec.col_input.is_some()
    };
    if !used {
        return Ok(Vec::new());
    }
    let count = if along_row {
        spec.right - spec.left
    } else {
        spec.bottom - spec.top
    };
    (1..=count)
        .map(|i| {
            let cell = if along_row {
                at(spec, spec.top, spec.left + i)?
            } else {
                at(spec, spec.top + i, spec.left)?
            };
            Ok(probe.peek(&cell))
        })
        .collect()
}

/// 결과 칸 `(r, c)`가 계산하는 수식 셀.
fn formula_cell(spec: &DataTableSpec, r: u32, c: u32) -> Result<CellAddr, WhatIfError> {
    let (row, col) = match (&spec.row_input, &spec.col_input) {
        (Some(_), Some(_)) => (spec.top, spec.left),
        (None, Some(_)) => (spec.top, spec.left + 1 + c),
        _ => (spec.top + 1 + r, spec.left),
    };
    at(spec, row, col)
}
