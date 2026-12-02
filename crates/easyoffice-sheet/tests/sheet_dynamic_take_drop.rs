//! Clean-room conformance tests for `TAKE` and `DROP`: positive/negative row & column counts,
//! omitted axes, over-length clamping vs empty `#CALC!` error.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn take_positive_negative_omitted_and_clamped_slices() {
    let mut model = new_empty_model();
    // 3x3 matrix in A1:C3
    for r in 1..=3 {
        for c in 0..3 {
            let col = (b'A' + c as u8) as char;
            model._set(&format!("{col}{r}"), &format!("{}", (r - 1) * 3 + c + 1));
        }
    }
    model._set("E1", "=TAKE(A1:C3, 2, 2)");
    model._set("E5", "=TAKE(A1:C3, -2, -2)");
    model._set("I1", "=TAKE(A1:C3, , -1)");
    model._set("K1", "=TAKE(A1:C3, 10)");
    model._set("O1", "=TAKE(A1:C3, 0)");
    model.evaluate();

    assert_eq!(
        ["E1", "F1", "E2", "F2"].map(|c| model._get_text(c)),
        ["1", "2", "4", "5"]
    );
    assert_eq!(model._get_text("G1"), "");
    assert_eq!(
        ["E5", "F5", "E6", "F6"].map(|c| model._get_text(c)),
        ["5", "6", "8", "9"]
    );
    assert_eq!(
        ["I1", "I2", "I3"].map(|c| model._get_text(c)),
        ["3", "6", "9"]
    );
    assert_eq!(
        ["K1", "L1", "M1", "N1"].map(|c| model._get_text(c)),
        ["1", "2", "3", ""]
    );
    assert_eq!(model._get_text("O1"), "#CALC!");
}

#[test]
fn drop_positive_negative_and_empty_calc_error() {
    let mut model = new_empty_model();
    for r in 1..=3 {
        for c in 0..3 {
            let col = (b'A' + c as u8) as char;
            model._set(&format!("{col}{r}"), &format!("{}", (r - 1) * 3 + c + 1));
        }
    }
    model._set("E1", "=DROP(A1:C3, 1, 1)");
    model._set("E5", "=DROP(A1:C3, -2, -1)");
    model._set("H1", "=DROP(A1:C3, 3)");
    model._set("I1", "=DROP(A1:C3, 1, -5)");
    model._set("J1", "=DROP()");
    model.evaluate();

    assert_eq!(
        ["E1", "F1", "E2", "F2"].map(|c| model._get_text(c)),
        ["5", "6", "8", "9"]
    );
    assert_eq!(
        ["E5", "F5", "E6"].map(|c| model._get_text(c)),
        ["1", "2", ""]
    );
    assert_eq!(model._get_text("H1"), "#CALC!");
    assert_eq!(model._get_text("I1"), "#CALC!");
    assert_eq!(model._get_text("J1"), "#VALUE!");
}
