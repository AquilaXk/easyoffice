//! Clean-room conformance tests for `SORT`, `SORTBY`, `UNIQUE`, and `FILTER`
//! (ascending/descending, multi-key sorting, `by_col`, `exactly_once`, `if_empty` fallback).
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn sort_single_and_multi_column_orders_and_errors() {
    let mut model = new_empty_model();
    model._set("A1", "40");
    model._set("A2", "10");
    model._set("A3", "30");
    model._set("A4", "20");
    model._set("B1", "delta");
    model._set("B2", "alpha");
    model._set("B3", "charlie");
    model._set("B4", "bravo");

    model._set("D1", "=SORT(A1:A4)");
    model._set("E1", "=SORT(A1:A4, 1, -1)");
    model._set("G1", "=SORT(A1:B4, 2, 1)");
    model._set("J1", "=SORT()");
    model._set("J2", "=SORT(A1:A4, 1, 2)");
    model.evaluate();

    assert_eq!(
        ["D1", "D2", "D3", "D4"].map(|c| model._get_text(c)),
        ["10", "20", "30", "40"]
    );
    assert_eq!(
        ["E1", "E2", "E3", "E4"].map(|c| model._get_text(c)),
        ["40", "30", "20", "10"]
    );
    assert_eq!(["G1", "H1"].map(|c| model._get_text(c)), ["10", "alpha"]);
    assert_eq!(["G4", "H4"].map(|c| model._get_text(c)), ["40", "delta"]);
    assert_eq!(model._get_text("J1"), "#VALUE!");
    assert_eq!(model._get_text("J2"), "#VALUE!");
}

#[test]
fn sort_by_col_and_sortby_multi_key() {
    let mut model = new_empty_model();
    // Row 1 & 2 keys for by_col = TRUE
    model._set("A1", "9");
    model._set("B1", "3");
    model._set("C1", "6");
    model._set("A2", "n");
    model._set("B2", "a");
    model._set("C2", "m");
    model._set("E1", "=SORT(A1:C2, 1, 1, TRUE)");

    // Multi-key SORTBY: region asc, score desc
    for (r, reg, sc, id) in [
        (4, "East", "50", "E1"),
        (5, "West", "80", "W1"),
        (6, "East", "90", "E2"),
        (7, "West", "30", "W2"),
    ] {
        model._set(&format!("A{r}"), reg);
        model._set(&format!("B{r}"), sc);
        model._set(&format!("C{r}"), id);
    }
    model._set("E4", "=SORTBY(C4:C7, A4:A7, 1, B4:B7, -1)");
    model._set("G4", "=SORTBY(C4:C7)");
    model.evaluate();

    assert_eq!(
        ["E1", "F1", "G1"].map(|c| model._get_text(c)),
        ["3", "6", "9"]
    );
    assert_eq!(
        ["E2", "F2", "G2"].map(|c| model._get_text(c)),
        ["a", "m", "n"]
    );
    assert_eq!(
        ["E4", "E5", "E6", "E7"].map(|c| model._get_text(c)),
        ["E2", "E1", "W1", "W2"]
    );
    assert_eq!(model._get_text("G4"), "#VALUE!");
}

#[test]
fn unique_rows_columns_and_exactly_once() {
    let mut model = new_empty_model();
    for (r, k, v) in [
        (1, "red", "1"),
        (2, "blue", "2"),
        (3, "red", "1"),
        (4, "green", "3"),
    ] {
        model._set(&format!("A{r}"), k);
        model._set(&format!("B{r}"), v);
    }
    model._set("D1", "=UNIQUE(A1:B4)");
    model._set("G1", "=UNIQUE(A1:A4, FALSE, TRUE)");
    model._set("I1", "=UNIQUE({5,8,5,2}, TRUE)");
    model.evaluate();

    assert_eq!(["D1", "E1"].map(|c| model._get_text(c)), ["red", "1"]);
    assert_eq!(["D2", "E2"].map(|c| model._get_text(c)), ["blue", "2"]);
    assert_eq!(["D3", "E3"].map(|c| model._get_text(c)), ["green", "3"]);
    assert_eq!(model._get_text("D4"), "");
    assert_eq!(
        ["G1", "G2", "G3"].map(|c| model._get_text(c)),
        ["blue", "green", ""]
    );
    assert_eq!(
        ["I1", "J1", "K1"].map(|c| model._get_text(c)),
        ["5", "8", "2"]
    );
}

#[test]
fn filter_masks_and_if_empty_fallbacks() {
    let mut model = new_empty_model();
    for (r, name, qty) in [(1, "itemA", "12"), (2, "itemB", "4"), (3, "itemC", "19")] {
        model._set(&format!("A{r}"), name);
        model._set(&format!("B{r}"), qty);
    }
    model._set("D1", "fallback");
    model._set("D2", "alt");
    model._set("F1", "=FILTER(A1:B3, B1:B3>10)");
    model._set("I1", "=FILTER(A1:A3, B1:B3>100)");
    model._set("J1", "=FILTER(A1:A3, B1:B3>100, \"none\")");
    model._set("K1", "=FILTER(A1:A3, B1:B3>100, D1:D2)");
    model._set("L1", "=FILTER(A1:A3, B1:B2>0)");
    model.evaluate();

    assert_eq!(["F1", "G1"].map(|c| model._get_text(c)), ["itemA", "12"]);
    assert_eq!(["F2", "G2"].map(|c| model._get_text(c)), ["itemC", "19"]);
    assert_eq!(model._get_text("I1"), "#CALC!");
    assert_eq!(model._get_text("J1"), "none");
    assert_eq!(model._get_text("K1"), "fallback");
    assert_eq!(model._get_text("K2"), "alt");
    assert_eq!(model._get_text("L1"), "#VALUE!");
}
