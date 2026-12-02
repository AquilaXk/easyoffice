//! Clean-room OpenFormula / dynamic-array conformance tests for `ISOMITTED` inside `LAMBDA`.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn omitted_optional_parameter_yields_true() {
    let mut model = new_empty_model();
    model._set("A1", "=LAMBDA(base, [opt], ISOMITTED(opt))(99)");
    model._set(
        "A2",
        "=LAMBDA(base, [opt_a], [opt_b], ISOMITTED(opt_a))(10)",
    );
    model._set(
        "A3",
        "=LAMBDA(base, [opt_a], [opt_b], ISOMITTED(opt_b))(10, 20)",
    );
    model.evaluate();
    assert_eq!(model._get_text("A1"), "TRUE");
    assert_eq!(model._get_text("A2"), "TRUE");
    assert_eq!(model._get_text("A3"), "TRUE");
}

#[test]
fn explicitly_supplied_zero_empty_text_bool_and_blank_cell_are_not_omitted() {
    let mut model = new_empty_model();
    // Z1 intentionally blank
    model._set("A1", "=LAMBDA(x, [y], ISOMITTED(y))(5, 0)");
    model._set("A2", "=LAMBDA(x, [y], ISOMITTED(y))(5, \"\")");
    model._set("A3", "=LAMBDA(x, [y], ISOMITTED(y))(5, FALSE)");
    model._set("A4", "=LAMBDA(x, [y], ISOMITTED(y))(5, Z1)");
    model._set("A5", "=LAMBDA(x, [y], ISOMITTED(x))(5, 9)");
    model.evaluate();
    for cell in ["A1", "A2", "A3", "A4", "A5"] {
        assert_eq!(model._get_text(cell), "FALSE", "{cell}");
    }
}

#[test]
fn nested_lambda_and_default_branching_preserve_omitted_state() {
    let mut model = new_empty_model();
    model._set(
        "A1",
        "=LET(scale, LAMBDA(v, [mul], IF(ISOMITTED(mul), v + 50, v * mul)), scale(8))",
    );
    model._set(
        "A2",
        "=LET(scale, LAMBDA(v, [mul], IF(ISOMITTED(mul), v + 50, v * mul)), scale(8, 4))",
    );
    model._set(
        "A3",
        "=LAMBDA([outer], LAMBDA([inner], IF(ISOMITTED(outer), 100, outer) + IF(ISOMITTED(inner), 7, inner))())()",
    );
    model._set(
        "A4",
        "=LAMBDA([outer], LAMBDA([inner], IF(ISOMITTED(outer), 100, outer) + IF(ISOMITTED(inner), 7, inner))(3))(20)",
    );
    model.evaluate();
    assert_eq!(model._get_text("A1"), "58");
    assert_eq!(model._get_text("A2"), "32");
    assert_eq!(model._get_text("A3"), "107");
    assert_eq!(model._get_text("A4"), "23");
}

#[test]
fn isomitted_rejects_non_parameter_and_invalid_arity_with_value_error() {
    let mut model = new_empty_model();
    model._set("A1", "=ISOMITTED()");
    model._set("A2", "=LAMBDA(a, [b], ISOMITTED(a, b))(1)");
    model._set("A3", "=ISOMITTED(1, 2)");
    model._set("A4", "=ISOMITTED(42)");
    model._set(
        "A5",
        "=LAMBDA(a, [arr], IF(ISOMITTED(arr), 0, SUM(arr)))(1)",
    );
    model._set(
        "A6",
        "=LAMBDA(a, [arr], IF(ISOMITTED(arr), 0, SUM(arr)))(1, {2,4,6})",
    );
    model.evaluate();
    assert_eq!(model._get_text("A1"), "#VALUE!");
    assert_eq!(model._get_text("A2"), "#VALUE!");
    assert_eq!(model._get_text("A3"), "#VALUE!");
    assert_eq!(model._get_text("A4"), "#VALUE!");
    assert_eq!(model._get_text("A5"), "0");
    assert_eq!(model._get_text("A6"), "12");
}
