//! 시나리오 관리자의 `요약`: 시나리오마다 변경 셀 값을 바꿔 결과 셀을 계산한다.
//!
//! 요약 시트의 글자 배치는 화면 쪽이 맡고, 엔진은 결과 셀 값만 답한다. 시나리오는 256개, 시나리오당 변경 셀은 32개
//! (공식 도움말의 한도), 결과 셀은 256개까지 받는다.

use super::{CellAddr, Probe, WhatIfError};
use crate::{EvaluatedCellValue, WorkbookEngine};
use std::sync::atomic::AtomicBool;

pub const MAX_SCENARIOS: usize = 256;
pub const MAX_CHANGING_CELLS: usize = 32;
pub const MAX_RESULT_CELLS: usize = 256;

/// 시나리오 하나: 변경 셀과 그 셀에 넣을 입력 문자열.
#[derive(Debug, Clone)]
pub struct ScenarioInput {
    pub name: String,
    pub changes: Vec<(CellAddr, String)>,
}

/// 결과 셀 값. `current`는 지금 값이고 `per_scenario[i]`는 시나리오 `i`를 적용했을 때 값이다(결과 셀 순서).
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryValues {
    pub current: Vec<EvaluatedCellValue>,
    pub per_scenario: Vec<Vec<EvaluatedCellValue>>,
}

/// 시나리오 요약에 쓸 결과 셀 값을 계산한다.
pub fn summarize(
    wb: &WorkbookEngine,
    scenarios: &[ScenarioInput],
    results: &[CellAddr],
    cancel: &AtomicBool,
) -> Result<SummaryValues, WhatIfError> {
    if scenarios.len() > MAX_SCENARIOS || results.len() > MAX_RESULT_CELLS {
        return Err(WhatIfError::Limit(format!(
            "시나리오 요약은 시나리오 {MAX_SCENARIOS}개, 결과 셀 {MAX_RESULT_CELLS}개까지 계산합니다."
        )));
    }
    if scenarios
        .iter()
        .any(|s| s.changes.len() > MAX_CHANGING_CELLS)
    {
        return Err(WhatIfError::Limit(format!(
            "시나리오 하나의 변경 셀은 {MAX_CHANGING_CELLS}개까지입니다."
        )));
    }
    let mut probe =
        Probe::new(wb, ((scenarios.len() + 1) * results.len()) as u64).with_cancel(cancel);
    for cell in results.iter().chain(
        scenarios
            .iter()
            .flat_map(|s| s.changes.iter().map(|(c, _)| c)),
    ) {
        if !probe.has_sheet(&cell.sheet) {
            return Err(WhatIfError::Invalid("시트를 찾을 수 없습니다.".to_string()));
        }
    }
    let current = read_results(&mut probe, results)?;
    let mut per_scenario = Vec::with_capacity(scenarios.len());
    for scenario in scenarios {
        let saved: Vec<Option<String>> =
            scenario.changes.iter().map(|(c, _)| probe.raw(c)).collect();
        for (cell, raw) in &scenario.changes {
            probe.restore(cell, Some(raw))?;
        }
        per_scenario.push(read_results(&mut probe, results)?);
        for ((cell, _), raw) in scenario.changes.iter().zip(&saved).rev() {
            probe.restore(cell, raw.as_deref())?;
        }
    }
    Ok(SummaryValues {
        current,
        per_scenario,
    })
}

fn read_results(
    probe: &mut Probe,
    results: &[CellAddr],
) -> Result<Vec<EvaluatedCellValue>, WhatIfError> {
    results.iter().map(|cell| probe.eval(cell)).collect()
}
