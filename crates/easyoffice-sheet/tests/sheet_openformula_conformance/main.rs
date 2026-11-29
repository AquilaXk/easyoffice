//! Clean-room conformance suites derived from OASIS OpenFormula 1.3,
//! ECMA-376 Part 1 (§18.2–§18.17), NIST DLMF Chapter 10, Householder QR / LU
//! identities, and EC Council Regulation 2866/98.

mod array_and_dynamic;
mod array_cases;
mod bonds_and_finance;
mod date_and_time;
mod date_cases;
mod eng_cases;
mod engineering;
mod fin_cases;
mod logic_lookup_cases;
mod logical_and_lookup;
mod math_and_matrix;
mod math_cases;
mod stat_cases;
mod statistical;
mod text_and_regex;
mod text_cases;

use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine};

pub fn eval(eng: &mut SheetEngine, formula: &str) -> EvaluatedCellValue {
    eng.evaluate_formula_str(formula)
}

pub fn assert_num(eng: &mut SheetEngine, formula: &str, expected: f64, tol: f64) {
    match eng.evaluate_formula_str(formula) {
        EvaluatedCellValue::Number(got) => {
            assert!(
                (got - expected).abs() <= tol,
                "{formula}: expected {expected} +/- {tol}, got {got}"
            );
        }
        other => panic!("{formula}: expected Number({expected}), got {other:?}"),
    }
}

pub fn assert_rel(eng: &mut SheetEngine, formula: &str, expected: f64, rel_tol: f64) {
    match eng.evaluate_formula_str(formula) {
        EvaluatedCellValue::Number(got) => {
            let scale = expected.abs().max(1.0);
            assert!(
                (got - expected).abs() <= rel_tol * scale,
                "{formula}: expected {expected} (rel {rel_tol}), got {got}"
            );
        }
        other => panic!("{formula}: expected Number({expected}), got {other:?}"),
    }
}

pub fn assert_text(eng: &mut SheetEngine, formula: &str, expected: &str) {
    match eng.evaluate_formula_str(formula) {
        EvaluatedCellValue::Text(got) => {
            assert_eq!(got, expected, "{formula}");
        }
        other => panic!("{formula}: expected Text({expected:?}), got {other:?}"),
    }
}

pub fn assert_bool(eng: &mut SheetEngine, formula: &str, expected: bool) {
    match eng.evaluate_formula_str(formula) {
        EvaluatedCellValue::Boolean(got) => {
            assert_eq!(got, expected, "{formula}");
        }
        other => panic!("{formula}: expected Boolean({expected}), got {other:?}"),
    }
}

pub fn assert_err(eng: &mut SheetEngine, formula: &str, expected: FormulaError) {
    match eng.evaluate_formula_str(formula) {
        EvaluatedCellValue::Error(got) => {
            assert_eq!(got, expected, "{formula}");
        }
        other => panic!("{formula}: expected Error({expected:?}), got {other:?}"),
    }
}
