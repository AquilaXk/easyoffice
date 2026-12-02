//! Clean-room tests for `RANDARRAY`: dimensions, `[min, max]` interval bounds, integer mode,
//! volatile recalculation, omitted defaults, and sheet-edge / zero-size error guards.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;

#[test]
fn randarray_defaults_dimensions_and_interval_bounds() {
    let mut model = new_empty_model();
    model._set("A1", "=RANDARRAY()");
    model.evaluate();
    let scalar: f64 = model._get_text("A1").parse().unwrap();
    assert!((0.0..=1.0).contains(&scalar));

    model._set("B1", "=RANDARRAY(3, 2, 10, 20, TRUE)");
    model.evaluate();
    for coord in ["B1", "C1", "B2", "C2", "B3", "C3"] {
        let v: f64 = model._get_text(coord).parse().unwrap();
        assert!(
            (10.0..=20.0).contains(&v) && v.fract() == 0.0,
            "{coord}={v}"
        );
    }
    assert_eq!(model._get_text("D1"), "");
    assert_eq!(model._get_text("B4"), "");
}

#[test]
fn randarray_supports_negative_bounds_omitted_args_and_recalc_volatility() {
    let mut model = new_empty_model();
    model._set("A1", "=RANDARRAY(2, 2, -50, -10, TRUE)");
    model._set("D1", "=RANDARRAY(1, 1, , 5)");
    model._set("E1", "=RANDARRAY(1, 1, 1, 10, )");
    model.evaluate();
    for coord in ["A1", "B1", "A2", "B2"] {
        let v: f64 = model._get_text(coord).parse().unwrap();
        assert!((-50.0..=-10.0).contains(&v) && v.fract() == 0.0);
    }
    let d1: f64 = model._get_text("D1").parse().unwrap();
    assert!((0.0..=5.0).contains(&d1));
    let e1: f64 = model._get_text("E1").parse().unwrap();
    assert!((1.0..=10.0).contains(&e1));

    // Re-evaluating updates volatile random values.
    let first_sample: Vec<String> = (1..=6)
        .map(|r| {
            model._set(&format!("G{r}"), "=RANDARRAY()");
            model.evaluate();
            model._get_text(&format!("G{r}"))
        })
        .collect();
    assert!(first_sample.windows(2).any(|w| w[0] != w[1]));
}

#[test]
fn randarray_error_domains_and_sheet_edge_caps() {
    let mut model = new_empty_model();
    model._set("A1", "=RANDARRAY(1048577, 1)");
    model._set("A2", "=RANDARRAY(1, 16385)");
    model._set("A3", "=RANDARRAY(0)");
    model._set("A4", "=RANDARRAY(1, 0)");
    model._set("A5", "=RANDARRAY(1, 1, 20, 10)");
    model._set("A6", "=RANDARRAY(-2)");
    model._set("A7", "=RANDARRAY(1000, 1001)");
    model.evaluate();

    assert_eq!(model._get_text("A1"), "#SPILL!");
    assert_eq!(model._get_text("A2"), "#SPILL!");
    assert_eq!(model._get_text("A3"), "#CALC!");
    assert_eq!(model._get_text("A4"), "#CALC!");
    assert_eq!(model._get_text("A5"), "#VALUE!");
    assert_eq!(model._get_text("A6"), "#VALUE!");
    assert!(model._get_text("A7").parse::<f64>().is_ok());
}
