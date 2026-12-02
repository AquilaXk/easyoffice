//! Clean-room conformance tests for `TOCOL` and `TOROW` flattening: row-major vs column-major
//! traversal and `ignore` blank/error filtering modes.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn tocol_row_major_column_major_and_ignore_modes() {
    let mut model = new_empty_model();
    model._set("A1", "10");
    model._set("B1", "20");
    // C1 empty
    model._set("A2", "30");
    model._set("B2", "=1/0");
    model._set("C2", "50");

    model._set("E1", "=TOCOL(A1:C2)");
    model._set("G1", "=TOCOL(A1:C2, 0, TRUE)");
    model._set("I1", "=TOCOL(A1:C2, 1)");
    model._set("K1", "=TOCOL(A1:C2, 2)");
    model._set("M1", "=TOCOL(A1:C2, 3)");
    model.evaluate();

    assert_eq!(
        ["E1", "E2", "E3", "E4", "E5", "E6"].map(|c| model._get_text(c)),
        ["10", "20", "0", "30", "#DIV/0!", "50"]
    );
    assert_eq!(
        ["G1", "G2", "G3", "G4", "G5", "G6"].map(|c| model._get_text(c)),
        ["10", "30", "20", "#DIV/0!", "0", "50"]
    );
    assert_eq!(
        ["I1", "I2", "I3", "I4", "I5", "I6"].map(|c| model._get_text(c)),
        ["10", "20", "30", "#DIV/0!", "50", ""]
    );
    assert_eq!(
        ["K1", "K2", "K3", "K4", "K5", "K6"].map(|c| model._get_text(c)),
        ["10", "20", "0", "30", "50", ""]
    );
    assert_eq!(
        ["M1", "M2", "M3", "M4", "M5"].map(|c| model._get_text(c)),
        ["10", "20", "30", "50", ""]
    );
}

#[test]
fn torow_traversal_orders_and_all_filtered_calc_error() {
    let mut model = new_empty_model();
    model._set("A1", "1");
    model._set("B1", "2");
    model._set("A2", "3");
    model._set("B2", "4");

    model._set("D1", "=TOROW(A1:B2)");
    model._set("D3", "=TOROW(A1:B2, 0, TRUE)");
    model._set("D5", "=TOROW(C10:C12, 1)");
    model.evaluate();

    assert_eq!(
        ["D1", "E1", "F1", "G1"].map(|c| model._get_text(c)),
        ["1", "2", "3", "4"]
    );
    assert_eq!(
        ["D3", "E3", "F3", "G3"].map(|c| model._get_text(c)),
        ["1", "3", "2", "4"]
    );
    assert_eq!(model._get_text("D5"), "#CALC!");
}
