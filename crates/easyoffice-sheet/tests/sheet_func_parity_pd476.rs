//! PD-476 regression tests for PD-270/271 follow-ups:
//! - `ACCRINT` basis 1~3 quasi-coupon period length, `settlement > first_interest`, `calc_method=FALSE`,
//!   and `settlement < first_quasi_start` stub handling
//! - `ODDFPRICE` / `ODDFYIELD` long first period with month-end `first_coupon` across bases 0..=4
//! - `#BLOCKED!` error literal, `ERROR.TYPE`, `ISERROR`/`ISERR`, and propagation
//! - Statistical and aggregate blank vs omitted positional argument handling (`Expr::Missing` vs `Expr::Blank` / empty cells)

use easyoffice_sheet::{EvaluatedCellValue as V, FormulaError as E, SheetEngine};

fn eval_num(sheet: &SheetEngine, formula: &str) -> f64 {
    match sheet.evaluate_formula_str(formula) {
        V::Number(v) => v,
        other => panic!("{formula} expected number, got {other:?}"),
    }
}

#[test]
fn accrint_basis_1_to_3_handles_multi_period_settlement_after_and_before_first_interest() {
    let s = SheetEngine::new("Bond");

    // 1. settlement > first_interest, calc_method = TRUE (default)
    // issue=2020-01-15, first=2020-07-01, settlement=2021-03-01, rate=0.06, par=1000, freq=2
    // Quasi-coupon periods anchored at 2020-07-01:
    //   [2020-01-01, 2020-07-01] = 182 days (2020 leap): overlap [2020-01-15, 2020-07-01] = 168 days
    //   [2020-07-01, 2021-01-01] = 184 days: full overlap = 184 days
    //   [2021-01-01, 2021-07-01] = 181 days: overlap [2021-01-01, 2021-03-01] = 59 days
    let exp_b1 = 1000.0 * 0.06 / 2.0 * (168.0 / 182.0 + 1.0 + 59.0 / 181.0);
    let got_b1 = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2020,7,1),DATE(2021,3,1),0.06,1000,2,1,TRUE)",
    );
    assert!(
        (got_b1 - exp_b1).abs() < 1e-11,
        "ACCRINT basis 1 settlement>first: got {got_b1:.15}, expected {exp_b1:.15}"
    );

    // Basis 2 (Actual/360): total actual days = 168 + 184 + 59 = 411 -> 1000 * 0.06 * 411 / 360
    let exp_b2 = 1000.0 * 0.06 * 411.0 / 360.0;
    let got_b2 = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2020,7,1),DATE(2021,3,1),0.06,1000,2,2,TRUE)",
    );
    assert!(
        (got_b2 - exp_b2).abs() < 1e-11,
        "ACCRINT basis 2 settlement>first: got {got_b2:.15}, expected {exp_b2:.15}"
    );

    // Basis 3 (Actual/365): total actual days = 411 -> 1000 * 0.06 * 411 / 365
    let exp_b3 = 1000.0 * 0.06 * 411.0 / 365.0;
    let got_b3 = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2020,7,1),DATE(2021,3,1),0.06,1000,2,3,TRUE)",
    );
    assert!(
        (got_b3 - exp_b3).abs() < 1e-11,
        "ACCRINT basis 3 settlement>first: got {got_b3:.15}, expected {exp_b3:.15}"
    );

    // 2. settlement > first_interest, calc_method = FALSE -> accrue only from first_interest to settlement
    let exp_b1_false = 1000.0 * 0.06 / 2.0 * (1.0 + 59.0 / 181.0);
    let got_b1_false = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2020,7,1),DATE(2021,3,1),0.06,1000,2,1,FALSE)",
    );
    assert!(
        (got_b1_false - exp_b1_false).abs() < 1e-11,
        "ACCRINT basis 1 calc_method=FALSE: got {got_b1_false:.15}, expected {exp_b1_false:.15}"
    );

    // 3. Long first coupon where settlement < first_quasi_start
    // issue=2020-01-15, settlement=2020-03-01, first=2021-03-01, freq=2 (46 actual days in [2019-09-01, 2020-03-01] = 182 days)
    let exp_long_b1 = 1000.0 * 0.06 / 2.0 * (46.0 / 182.0);
    let got_long_b1 = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2021,3,1),DATE(2020,3,1),0.06,1000,2,1)",
    );
    assert!(
        (got_long_b1 - exp_long_b1).abs() < 1e-11,
        "ACCRINT basis 1 settlement<first_quasi_start: got {got_long_b1:.15}, expected {exp_long_b1:.15}"
    );

    let exp_long_b2 = 1000.0 * 0.06 * 46.0 / 360.0;
    let got_long_b2 = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2021,3,1),DATE(2020,3,1),0.06,1000,2,2)",
    );
    assert!(
        (got_long_b2 - exp_long_b2).abs() < 1e-11,
        "ACCRINT basis 2 settlement<first_quasi_start: got {got_long_b2:.15}, expected {exp_long_b2:.15}"
    );

    let exp_long_b3 = 1000.0 * 0.06 * 46.0 / 365.0;
    let got_long_b3 = eval_num(
        &s,
        "=ACCRINT(DATE(2020,1,15),DATE(2021,3,1),DATE(2020,3,1),0.06,1000,2,3)",
    );
    assert!(
        (got_long_b3 - exp_long_b3).abs() < 1e-11,
        "ACCRINT basis 3 settlement<first_quasi_start: got {got_long_b3:.15}, expected {exp_long_b3:.15}"
    );
}

#[test]
fn oddfprice_month_end_long_first_period_snaps_eom_and_roundtrips_all_bases() {
    let s = SheetEngine::new("OddBond");
    // Month-end first_coupon (2021-08-31) with long first period across Feb 2021 (28 days) and Aug 2020 (31 days).
    // With EOM snapping, quasi-coupon dates are 2021-08-31 -> 2021-02-28 -> 2020-08-31 (not 2020-08-28).
    // For yld=0, freq=2, basis=1, settlement=2020-08-31, issue=2020-08-31-10=2020-08-21:
    //   lead periods: [2020-02-29, 2020-08-31] (184d, issue..end = 10d, acc = 10d)
    //                 [2020-08-31, 2021-02-28] (181d, full)
    //                 [2021-02-28, 2021-08-31] (184d, full)
    //   At yld=0, price = redemption + coupon * (dc_sum + tail_count - acc_sum)
    //   Since settlement == 2020-08-31, acc_sum == 10/184 and dc_sum == 2 + 10/184 -> dc_sum - acc_sum == 2.0 exactly!
    let zero_yld_pr = eval_num(
        &s,
        "=ODDFPRICE(DATE(2020,8,31),DATE(2025,8,31),DATE(2020,8,21),DATE(2021,8,31),0.06,0,100,2,1)",
    );
    // Tail coupons after 2021-08-31 to 2025-08-31 = 8, plus 2.0 from first_weight - accrued_frac = 10 coupons * 3.0 = 30 -> 130.0
    assert!(
        (zero_yld_pr - 130.0).abs() < 1e-11,
        "EOM long first period at yld=0 expected 130.0, got {zero_yld_pr:.15}"
    );

    for basis in 0..=4 {
        let pr = eval_num(&s, &format!(
            "=ODDFPRICE(DATE(2020,9,15),DATE(2025,8,31),DATE(2020,6,15),DATE(2021,8,31),0.06,0.055,100,2,{basis})"
        ));
        let yld = eval_num(&s, &format!(
            "=ODDFYIELD(DATE(2020,9,15),DATE(2025,8,31),DATE(2020,6,15),DATE(2021,8,31),0.06,{pr:.15},100,2,{basis})"
        ));
        assert!(
            (yld - 0.055).abs() < 1e-7,
            "EOM long ODDFPRICE/ODDFYIELD roundtrip basis={basis} got {yld}"
        );
    }
}

#[test]
fn blocked_error_literal_and_functions_behave_consistently() {
    let s = SheetEngine::new("Err");
    assert_eq!(s.evaluate_formula_str("=#BLOCKED!"), V::Error(E::Blocked));
    assert_eq!(eval_num(&s, "=ERROR.TYPE(#BLOCKED!)"), 11.0);
    assert_eq!(
        s.evaluate_formula_str("=ISERROR(#BLOCKED!)"),
        V::Boolean(true)
    );
    assert_eq!(
        s.evaluate_formula_str("=ISERR(#BLOCKED!)"),
        V::Boolean(true)
    );
    assert_eq!(
        s.evaluate_formula_str("=IFERROR(#BLOCKED!, 99)"),
        V::Number(99.0)
    );
    assert_eq!(
        s.evaluate_formula_str("=IMAGE(\"https://example.invalid/a.png\")"),
        V::Error(E::Blocked)
    );
}

#[test]
fn stat_and_aggregate_functions_distinguish_omitted_args_from_blank_cells() {
    let mut s = SheetEngine::new("StatBlank");
    s.set_cell("A1", "10").unwrap();
    // A2 intentionally blank
    s.set_cell("A3", "20").unwrap();

    // Blank cell inside range or direct blank cell ref is ignored:
    assert_eq!(eval_num(&s, "=AVERAGE(A1:A3)"), 15.0);
    assert_eq!(eval_num(&s, "=AVERAGE(A1,A2,A3)"), 15.0);
    assert_eq!(eval_num(&s, "=COUNT(A1:A3)"), 2.0);
    assert_eq!(eval_num(&s, "=COUNTA(A1:A3)"), 2.0);
    assert_eq!(eval_num(&s, "=MIN(A1:A3)"), 10.0);
    assert_eq!(eval_num(&s, "=MAX(A1:A3)"), 20.0);
    assert_eq!(eval_num(&s, "=PRODUCT(A1:A3)"), 200.0);
    assert_eq!(eval_num(&s, "=MEDIAN(A1:A3)"), 15.0);
    assert_eq!(eval_num(&s, "=AVERAGEA(A1:A3)"), 15.0);
    assert_eq!(eval_num(&s, "=MINA(A1:A3)"), 10.0);

    // Explicit omitted positional argument (Expr::Missing) counts as 0:
    assert!((eval_num(&s, "=AVERAGE(10,,20)") - 10.0).abs() < 1e-12);
    assert_eq!(eval_num(&s, "=COUNT(10,,20)"), 3.0);
    assert_eq!(eval_num(&s, "=COUNTA(10,,20)"), 3.0);
    assert_eq!(eval_num(&s, "=MIN(10,)"), 0.0);
    assert_eq!(eval_num(&s, "=MAX(-10,)"), 0.0);
    assert_eq!(eval_num(&s, "=PRODUCT(10,)"), 0.0);
    assert_eq!(eval_num(&s, "=MEDIAN(10,,20)"), 10.0);
    assert!((eval_num(&s, "=AVERAGEA(10,,20)") - 10.0).abs() < 1e-12);
    assert_eq!(eval_num(&s, "=MINA(10,)"), 0.0);
    assert_eq!(eval_num(&s, "=MAXA(-10,)"), 0.0);
    assert!((eval_num(&s, "=VAR.P(0,10,20)") - eval_num(&s, "=VAR.P(10,,20)")).abs() < 1e-12);
    assert!((eval_num(&s, "=AGGREGATE(1,0,10,,20)") - 10.0).abs() < 1e-12);

    // Direct scalar COUNT coerces numeric text & booleans, ignores non-numeric text:
    assert_eq!(eval_num(&s, "=COUNT(1,\"2\",TRUE,\"abc\")"), 3.0);

    // Blank elements inside array/LET remain blank (ignored, NOT coerced to 0):
    assert_eq!(eval_num(&s, "=AVERAGE(TAKE(A1:A3,3))"), 15.0);
    assert_eq!(eval_num(&s, "=LET(x,A2,AVERAGE(10,x,20))"), 15.0);
    assert_eq!(eval_num(&s, "=COUNT(TAKE(A1:A3,3))"), 2.0);
    assert_eq!(eval_num(&s, "=COUNTA(TAKE(A1:A3,3))"), 2.0);
    assert_eq!(eval_num(&s, "=COUNTBLANK(TAKE(A1:A3,3))"), 1.0);
}
