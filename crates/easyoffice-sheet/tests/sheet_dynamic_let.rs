//! Clean-room `LET` lexical binding, sequential shadowing, nested scope, and spill tests.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn let_bindings_shadowing_and_nesting() {
    let mut model = new_empty_model();
    model._set("A1", "=LET(p, 7, p * 4)");
    model._set("A2", "=LET(x, 3, y, x + 5, z, y * 2, z - x)");
    model._set("A3", "=LET(k, 4, k, k + 6, k * 2)");
    model._set("A4", "=LET(m, 5, LET(n, m + 3, m * n))");
    model._set("A5", "=LET(p, 1)");
    model._set("A6", "=LET()");
    model.evaluate();

    assert_eq!(model._get_text("A1"), "28");
    assert_eq!(model._get_text("A2"), "13");
    assert_eq!(model._get_text("A3"), "20");
    assert_eq!(model._get_text("A4"), "40");
    assert_eq!(model._get_text("A5"), "#VALUE!");
    assert_eq!(model._get_text("A6"), "#VALUE!");
}

#[test]
fn let_can_reference_cells_and_spill_arrays() {
    let mut model = new_empty_model();
    model._set("B1", "10");
    model._set("B2", "20");
    model._set("C1", "=LET(rng, B1:B2, SUM(rng) + 5)");
    model._set("D1", "=LET(cols, 3, SEQUENCE(1, cols, 10, 5))");
    model.evaluate();

    assert_eq!(model._get_text("C1"), "35");
    assert_eq!(model._get_text("D1"), "10");
    assert_eq!(model._get_text("E1"), "15");
    assert_eq!(model._get_text("F1"), "20");
}
