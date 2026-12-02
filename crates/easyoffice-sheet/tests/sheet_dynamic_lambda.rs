//! Clean-room `LAMBDA` lexical scoping, currying, defined-name lookup, optional parameters,
//! and single-cell reference preservation tests per ECMA-376 dynamic-array semantics.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::{new_empty_model, DefinedNameEntry};

#[test]
fn direct_and_let_bound_lambda_invocation() {
    let mut model = new_empty_model();
    model._set("A1", "=LAMBDA(a, b, a * 3 + b)(4, 5)");
    model._set("A2", "=LET(triple, LAMBDA(k, k * 3), triple(11))");
    model._set("A3", "=LAMBDA(x, x + 10)");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "17");
    assert_eq!(model._get_text("A2"), "33");
    assert_eq!(model._get_text("A3"), "#CALC!");
}

#[test]
fn global_and_sheet_scoped_defined_name_lambdas() {
    let mut model = new_empty_model();
    model.new_sheet(); // Sheet2 at index 1
    model
        .new_defined_name(DefinedNameEntry::new("ScaleIt", "=LAMBDA(v, v * 4)"))
        .unwrap();
    model
        .new_defined_name(DefinedNameEntry::new("ScaleIt", "=LAMBDA(v, v * 9)").scope(1))
        .unwrap();
    model
        .new_defined_name(DefinedNameEntry::new(
            "SeqGrid",
            "=LAMBDA(r, SEQUENCE(r, 2))",
        ))
        .unwrap();

    model._set("A1", "=ScaleIt(7)");
    model._set("Sheet2!A1", "=ScaleIt(7)");
    model._set("C1", "=SeqGrid(2)");
    model.evaluate();

    assert_eq!(model._get_text("A1"), "28");
    assert_eq!(model._get_text("Sheet2!A1"), "63");
    assert_eq!(model._get_text("C1"), "1");
    assert_eq!(model._get_text("D1"), "2");
    assert_eq!(model._get_text("C2"), "3");
    assert_eq!(model._get_text("D2"), "4");
}

#[test]
fn closure_capture_optional_params_and_arity_checks() {
    let mut model = new_empty_model();
    model._set(
        "A1",
        "=LET(base, 12, add_base, LAMBDA(n, n + base), add_base(8))",
    );
    model._set("A2", "=LAMBDA(x, [y], IF(ISOMITTED(y), x, x + y))(9)");
    model._set("A3", "=LAMBDA(x, [y], IF(ISOMITTED(y), x, x + y))(9, 6)");
    model._set("A4", "=LAMBDA(x, y, x + y)(5)");
    model._set("A5", "=LAMBDA(x, [y], x)(1, 2, 3)");
    model.evaluate();

    assert_eq!(model._get_text("A1"), "20");
    assert_eq!(model._get_text("A2"), "9");
    assert_eq!(model._get_text("A3"), "15");
    assert_eq!(model._get_text("A4"), "#VALUE!");
    assert_eq!(model._get_text("A5"), "#VALUE!");
}

#[test]
fn single_cell_args_preserve_reference_and_coerce_for_value_ops() {
    let mut model = new_empty_model();
    model._set("A1", "label");
    model._set("A2", "19");
    model._set("C4", "8");
    model._set("D1", "=LAMBDA(p, ROW(p))(C4)");
    model._set("D2", "=LAMBDA(p, COLUMN(p))(C4)");
    model._set("D3", "=LAMBDA(p, OFFSET(p, 1, 0))(A1)");
    model._set("D4", "=LAMBDA(p, MAX(p))(A1)");
    model._set("D5", "=LAMBDA(p, p & \"?\")(A1)");
    model._set("D6", "=LAMBDA(p, ISBLANK(p))(A9)");
    model._set("D7", "=LAMBDA(p, TYPE(p))(A2)");
    model._set("D8", "=LET(r, A2, s, C4, OFFSET(r, 0, 0) + s)");

    model
        .new_defined_name(DefinedNameEntry::new("TargetCell", "Sheet1!$A$1"))
        .unwrap();
    model._set("E1", "=ROW(TargetCell)");
    model._set("E2", "=COLUMN(TargetCell)");
    model._set("E3", "=OFFSET(TargetCell, 1, 0)");
    model._set("E4", "=TargetCell & \"!\"");
    model.evaluate();

    assert_eq!(model._get_text("D1"), "4");
    assert_eq!(model._get_text("D2"), "3");
    assert_eq!(model._get_text("D3"), "19");
    assert_eq!(model._get_text("D4"), "0");
    assert_eq!(model._get_text("D5"), "label?");
    assert_eq!(model._get_text("D6"), "TRUE");
    assert_eq!(model._get_text("D7"), "1");
    assert_eq!(model._get_text("D8"), "27");
    assert_eq!(model._get_text("E1"), "1");
    assert_eq!(model._get_text("E2"), "1");
    assert_eq!(model._get_text("E3"), "19");
    assert_eq!(model._get_text("E4"), "label!");
}
