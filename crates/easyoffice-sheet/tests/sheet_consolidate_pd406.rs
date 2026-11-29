//! 데이터 > 통합 (PD-406): the page turns each result cell into a `SUBTOTAL` over single cells of several sheets and writes what the
//! engine answers as values. This test pins that form: the cells come from other sheets (names that need quotes too), the numbers
//! fold with the functions of 부분합 (code 9 sum, 1 average, 3 count of non-empty cells), text and empty cells do not enter a
//! sum, and an error cell makes the result an error as it does in 부분합.

use easyoffice_sheet::{EvaluatedCellValue, FormulaError, WorkbookEngine};

fn book() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new();
    for name in ["결과", "1분기", "O'Neil"] {
        wb.add_sheet(name);
    }
    wb.set_cell("1분기", "B2", "10").unwrap();
    wb.set_cell("1분기", "C2", "메모").unwrap();
    wb.set_cell("O'Neil", "A1", "5").unwrap();
    wb.set_cell("O'Neil", "B2", "20").unwrap();
    wb
}

fn number(wb: &WorkbookEngine, formula: &str) -> EvaluatedCellValue {
    let mut wb = wb.clone();
    wb.set_cell("결과", "A1", formula).unwrap();
    wb.evaluate_cell("결과", "A1")
}

#[test]
fn subtotal_over_single_cells_of_several_sheets_folds_the_numbers() {
    let wb = book();
    assert_eq!(
        number(&wb, "=SUBTOTAL(9,'1분기'!B2,'O''Neil'!B2)"),
        EvaluatedCellValue::Number(30.0)
    );
    assert_eq!(
        number(&wb, "=SUBTOTAL(1,'1분기'!B2,'O''Neil'!B2)"),
        EvaluatedCellValue::Number(15.0)
    );
}

#[test]
fn text_and_empty_cells_stay_out_of_a_sum_and_a_count_counts_the_cells_that_hold_something() {
    let wb = book();
    assert_eq!(
        number(&wb, "=SUBTOTAL(9,'1분기'!B2,'1분기'!C2,'1분기'!Z9)"),
        EvaluatedCellValue::Number(10.0)
    );
    assert_eq!(
        number(&wb, "=SUBTOTAL(3,'1분기'!B2,'1분기'!C2)"),
        EvaluatedCellValue::Number(2.0)
    );
}

#[test]
fn an_error_cell_makes_the_result_an_error() {
    let mut wb = book();
    wb.set_cell("1분기", "D2", "=1/0").unwrap();
    assert_eq!(
        number(&wb, "=SUBTOTAL(9,'1분기'!B2,'1분기'!D2)"),
        EvaluatedCellValue::Error(FormulaError::DivByZero)
    );
}
