//! Clean-room conformance tests for `ISOMITTED` optional parameter detection inside `LAMBDA`.
#![allow(clippy::unwrap_used)]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn omitted_optional_parameter_returns_true() {
    let mut model = new_empty_model();
    model._set("A1", "=LAMBDA(a, [b], ISOMITTED(b))(7)");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "TRUE");
}

#[test]
fn supplied_scalar_empty_string_and_zero_are_not_omitted() {
    let mut model = new_empty_model();
    model._set("A1", "=LAMBDA(a, [b], ISOMITTED(b))(7, 42)");
    model._set("A2", "=LAMBDA(a, [b], ISOMITTED(b))(7, \"\")");
    model._set("A3", "=LAMBDA(a, [b], ISOMITTED(b))(7, 0)");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "FALSE");
    assert_eq!(model._get_text("A2"), "FALSE");
    assert_eq!(model._get_text("A3"), "FALSE");
}

#[test]
fn wrong_arity_to_isomitted_returns_value_error() {
    let mut model = new_empty_model();
    model._set("A1", "=ISOMITTED()");
    model._set("A2", "=LAMBDA(x, [y], ISOMITTED(x, y))(1)");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "#VALUE!");
    assert_eq!(model._get_text("A2"), "#VALUE!");
}

#[test]
fn optional_default_value_branching_works() {
    let mut model = new_empty_model();
    model._set(
        "A1",
        "=LAMBDA(x, [factor], IF(ISOMITTED(factor), x + 100, x * factor))(6)",
    );
    model._set(
        "A2",
        "=LAMBDA(x, [factor], IF(ISOMITTED(factor), x + 100, x * factor))(6, 5)",
    );
    model.evaluate();
    assert_eq!(model._get_text("A1"), "106");
    assert_eq!(model._get_text("A2"), "30");
}
