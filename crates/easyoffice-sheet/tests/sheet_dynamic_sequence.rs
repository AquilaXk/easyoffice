//! Clean-room conformance tests for `SEQUENCE`: column/2D layout, step/start arithmetic,
//! omitted parameters, zero-size `#CALC!`, and sheet-edge `#SPILL!` bounds.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn sequence_single_column_and_2d_row_major_spills() {
    let mut model = new_empty_model();
    model._set("A1", "=SEQUENCE(4)");
    model._set("C1", "=SEQUENCE(2, 3, 10, 5)");
    model.evaluate();

    assert_eq!(
        (1..=5)
            .map(|r| model._get_text(&format!("A{r}")))
            .collect::<Vec<_>>(),
        vec!["1", "2", "3", "4", ""]
    );
    assert_eq!(model._get_text("C1"), "10");
    assert_eq!(model._get_text("D1"), "15");
    assert_eq!(model._get_text("E1"), "20");
    assert_eq!(model._get_text("C2"), "25");
    assert_eq!(model._get_text("D2"), "30");
    assert_eq!(model._get_text("E2"), "35");
    assert_eq!(model._get_text("F1"), "");
    assert_eq!(model._get_text("C3"), "");
}

#[test]
fn sequence_negative_steps_and_omitted_arguments() {
    let mut model = new_empty_model();
    model._set("A1", "=SEQUENCE(, 5, 10, -2.5)");
    model._set("A3", "=SEQUENCE(3, , -4, 3)");
    model.evaluate();

    assert_eq!(
        ["A1", "B1", "C1", "D1", "E1"].map(|c| model._get_text(c)),
        ["10", "7.5", "5", "2.5", "0"]
    );
    assert_eq!(
        ["A3", "A4", "A5"].map(|c| model._get_text(c)),
        ["-4", "-1", "2"]
    );
}

#[test]
fn sequence_bounds_and_invalid_arguments() {
    let mut model = new_empty_model();
    model._set("A1", "=SEQUENCE()");
    model._set("A2", "=SEQUENCE(1, 1, 1, 1, 1)");
    model._set("A3", "=SEQUENCE(0)");
    model._set("A4", "=SEQUENCE(1, 0)");
    model._set("A5", "=SEQUENCE(1048577)");
    model._set("A6", "=SEQUENCE(1, 16385)");
    model._set("A7", "=SEQUENCE(1000, 1001)");
    model.evaluate();

    assert_eq!(model._get_text("A1"), "#VALUE!");
    assert_eq!(model._get_text("A2"), "#VALUE!");
    assert_eq!(model._get_text("A3"), "#CALC!");
    assert_eq!(model._get_text("A4"), "#CALC!");
    assert_eq!(model._get_text("A5"), "#SPILL!");
    assert_eq!(model._get_text("A6"), "#SPILL!");
    assert_eq!(model._get_text("A7"), "1");
}
