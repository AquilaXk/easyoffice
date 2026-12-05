//! 데이터 테이블과 시나리오 요약의 엔진 계산(PD-464).

use easyoffice_sheet::whatif::data_table::{
    compute as compute_with, DataTableResult, DataTableSpec, MAX_TABLE_CELLS,
};
use easyoffice_sheet::whatif::scenario::{
    summarize as summarize_with, ScenarioInput, SummaryValues, MAX_CHANGING_CELLS,
};
use easyoffice_sheet::whatif::{CellAddr, WhatIfError};
use easyoffice_sheet::{EvaluatedCellValue, WorkbookEngine};
use std::sync::atomic::AtomicBool;

fn compute(wb: &WorkbookEngine, spec: &DataTableSpec) -> Result<DataTableResult, WhatIfError> {
    compute_with(wb, spec, &AtomicBool::new(false))
}

fn summarize(
    wb: &WorkbookEngine,
    scenarios: &[ScenarioInput],
    results: &[CellAddr],
) -> Result<SummaryValues, WhatIfError> {
    summarize_with(wb, scenarios, results, &AtomicBool::new(false))
}

#[test]
fn a_cancel_request_stops_a_data_table_and_a_scenario_summary_before_the_next_evaluation() {
    let wb = book(&[("A1", "1"), ("B1", "=A1*2"), ("A2", "5"), ("A3", "7")]);
    let spec = DataTableSpec {
        sheet: "S".into(),
        top: 0,
        left: 0,
        bottom: 2,
        right: 1,
        row_input: None,
        col_input: Some(cell("A1")),
    };
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        compute_with(&wb, &spec, &cancelled).unwrap_err(),
        WhatIfError::Cancelled
    );
    let scenarios = [ScenarioInput {
        name: "x".into(),
        changes: vec![(cell("A1"), "3".into())],
    }];
    assert_eq!(
        summarize_with(&wb, &scenarios, &[cell("B1")], &cancelled).unwrap_err(),
        WhatIfError::Cancelled
    );
}

fn cell(a1: &str) -> CellAddr {
    let at = easyoffice_sheet::PackedCellCoordinate::parse_a1(a1).unwrap();
    CellAddr::new("S", at.row(), at.col()).unwrap()
}

fn book(cells: &[(&str, &str)]) -> WorkbookEngine {
    let mut wb = WorkbookEngine::new();
    wb.add_sheet("S");
    for (a1, raw) in cells {
        wb.set_cell("S", a1, *raw).unwrap();
    }
    wb
}

fn nums(values: &[EvaluatedCellValue]) -> Vec<f64> {
    values.iter().map(|v| v.as_number().unwrap()).collect()
}

#[test]
fn one_variable_column_table_substitutes_each_value() {
    // B1 = A1*2, 입력 값 A3:A5, 수식은 B2.
    let wb = book(&[
        ("A1", "1"),
        ("B1", "=A1*2"),
        ("B2", "=B1+1"),
        ("A3", "10"),
        ("A4", "20"),
        ("A5", "30"),
    ]);
    let spec = DataTableSpec {
        sheet: "S".into(),
        top: 1,
        left: 0,
        bottom: 4,
        right: 1,
        row_input: None,
        col_input: Some(cell("A1")),
    };
    let result = compute(&wb, &spec).unwrap();
    assert_eq!(
        (result.top, result.left, result.rows, result.cols),
        (2, 1, 3, 1)
    );
    assert_eq!(nums(&result.values), vec![21.0, 41.0, 61.0]);
    assert_eq!(result.evaluations, 3);
}

#[test]
fn one_variable_row_table_reads_formulas_down_the_left_column() {
    // 행 값 B1:D1, 수식 A2:A3, 입력 셀 F1.
    let wb = book(&[
        ("F1", "1"),
        ("B1", "1"),
        ("C1", "2"),
        ("D1", "3"),
        ("A2", "=F1*10"),
        ("A3", "=F1+0.5"),
    ]);
    let spec = DataTableSpec {
        sheet: "S".into(),
        top: 0,
        left: 0,
        bottom: 2,
        right: 3,
        row_input: Some(cell("F1")),
        col_input: None,
    };
    let result = compute(&wb, &spec).unwrap();
    assert_eq!((result.rows, result.cols), (2, 3));
    assert_eq!(nums(&result.values), vec![10.0, 20.0, 30.0, 1.5, 2.5, 3.5]);
}

#[test]
fn two_variable_table_uses_the_corner_formula() {
    // 모서리 A1 = X*Y, 행 값(위) B1:C1은 X, 열 값(왼쪽) A2:A3은 Y.
    let wb = book(&[
        ("E1", "1"),
        ("E2", "1"),
        ("A1", "=E1*E2"),
        ("B1", "2"),
        ("C1", "3"),
        ("A2", "10"),
        ("A3", "20"),
    ]);
    let spec = DataTableSpec {
        sheet: "S".into(),
        top: 0,
        left: 0,
        bottom: 2,
        right: 2,
        row_input: Some(cell("E1")),
        col_input: Some(cell("E2")),
    };
    let result = compute(&wb, &spec).unwrap();
    assert_eq!(nums(&result.values), vec![20.0, 30.0, 40.0, 60.0]);
}

#[test]
fn text_values_stay_text_and_inputs_inside_the_table_are_refused() {
    let wb = book(&[
        ("E1", "x"),
        ("B1", "=E1&\"!\""),
        ("A2", "hello"),
        ("A3", "12"),
    ]);
    let spec = DataTableSpec {
        sheet: "S".into(),
        top: 0,
        left: 0,
        bottom: 2,
        right: 1,
        row_input: None,
        col_input: Some(cell("E1")),
    };
    let result = compute(&wb, &spec).unwrap();
    assert_eq!(result.values[0], EvaluatedCellValue::Text("hello!".into()));
    assert_eq!(result.values[1], EvaluatedCellValue::Text("12!".into()));
    let inside = DataTableSpec {
        col_input: Some(cell("B2")),
        ..spec.clone()
    };
    assert!(matches!(
        compute(&wb, &inside),
        Err(WhatIfError::Invalid(_))
    ));
    let neither = DataTableSpec {
        col_input: None,
        ..spec
    };
    assert!(matches!(
        compute(&wb, &neither),
        Err(WhatIfError::Invalid(_))
    ));
}

#[test]
fn table_size_is_bounded() {
    let wb = book(&[("Z1", "1"), ("B1", "=Z1")]);
    let spec = DataTableSpec {
        sheet: "S".into(),
        top: 0,
        left: 0,
        bottom: MAX_TABLE_CELLS as u32 + 1,
        right: 1,
        row_input: None,
        col_input: Some(cell("Z1")),
    };
    assert!(matches!(compute(&wb, &spec), Err(WhatIfError::Limit(_))));
}

#[test]
fn scenario_summary_applies_each_scenario_and_restores_the_sheet() {
    let wb = book(&[
        ("A1", "100"),
        ("A2", "0.1"),
        ("B1", "=A1*A2"),
        ("B2", "=B1*2"),
    ]);
    let scenarios = vec![
        ScenarioInput {
            name: "높음".into(),
            changes: vec![(cell("A1"), "200".into()), (cell("A2"), "0.5".into())],
        },
        ScenarioInput {
            name: "낮음".into(),
            changes: vec![(cell("A1"), "50".into())],
        },
    ];
    let values = summarize(&wb, &scenarios, &[cell("B1"), cell("B2")]).unwrap();
    assert_eq!(nums(&values.current), vec![10.0, 20.0]);
    assert_eq!(nums(&values.per_scenario[0]), vec![100.0, 200.0]);
    assert_eq!(nums(&values.per_scenario[1]), vec![5.0, 10.0]);
    assert_eq!(wb.evaluate_cell("S", "B1").as_number(), Some(10.0));
}

#[test]
fn scenario_limits_are_fail_closed() {
    let wb = book(&[("A1", "1")]);
    let too_many = ScenarioInput {
        name: "x".into(),
        changes: (0..=MAX_CHANGING_CELLS)
            .map(|i| (cell(&format!("A{}", i + 1)), "1".into()))
            .collect(),
    };
    assert!(matches!(
        summarize(&wb, &[too_many], &[cell("A1")]),
        Err(WhatIfError::Limit(_))
    ));
    let missing = CellAddr::new("없는시트", 0, 0).unwrap();
    assert!(matches!(
        summarize(&wb, &[], &[missing]),
        Err(WhatIfError::Invalid(_))
    ));
}
