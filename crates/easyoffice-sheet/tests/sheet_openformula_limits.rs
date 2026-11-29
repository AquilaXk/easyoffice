//! Fail-closed bounds and adversarial input verification across formula modules.

use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine};

#[test]
fn bessel_and_financial_iteration_caps_fail_closed() {
    let eng = SheetEngine::new("S");
    // Order > MAX_BESSEL_ORDER (100_000) rejected cleanly
    assert_eq!(
        eng.evaluate_formula_str("=BESSELJ(1,100001)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str("=BESSELI(1,100001)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    // Century-long coupon schedule > MAX_COUPON_STEPS rejected cleanly
    assert_eq!(
        eng.evaluate_formula_str("=COUPNUM(DATE(1900,1,1),DATE(2500,1,1),12,0)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    // VDB / AMORDEGRC > MAX_VDB_PERIODS (10_000) rejected cleanly
    assert_eq!(
        eng.evaluate_formula_str("=VDB(1000,100,20000,0,15000)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str(
            "=AMORDEGRC(1000,DATE(2020,1,1),DATE(2020,12,31),100,15000,0.00005,1)"
        ),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn distribution_and_statistical_domain_bounds_fail_closed() {
    let eng = SheetEngine::new("S");
    // HYPGEOM.DIST rejects population sizes above MAX_COUNT (1e10) and > MAX_SUM_TERMS (2e7)
    assert_eq!(
        eng.evaluate_formula_str("=HYPGEOM.DIST(5,10,10,20000000000,TRUE)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str("=HYPGEOM.DIST(50000000,100000000,100000000,200000000,TRUE)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    // Negative probabilities & non-positive expected counts fail closed
    assert_eq!(
        eng.evaluate_formula_str("=PROB(HSTACK(1,2),HSTACK(-0.2,1.2),1)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str("=CHISQ.TEST(HSTACK(1,2),HSTACK(0,3))"),
        EvaluatedCellValue::Error(FormulaError::DivByZero)
    );
    assert_eq!(
        eng.evaluate_formula_str("=CHISQ.TEST(HSTACK(1,2),HSTACK(-1,4))"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    // Matrix size & dimension mismatches
    assert_eq!(
        eng.evaluate_formula_str("=MMULT(MUNIT(2),MUNIT(3))"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    assert_eq!(
        eng.evaluate_formula_str("=MUNIT(0)"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    assert_eq!(
        eng.evaluate_formula_str("=MUNIT(600)"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    assert_eq!(
        eng.evaluate_formula_str("=MDETERM(MUNIT(257))"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    assert_eq!(
        eng.evaluate_formula_str("=MMULT(MUNIT(410),MUNIT(410))"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    // Incompatible physical unit dimensions
    assert_eq!(
        eng.evaluate_formula_str("=CONVERT(10,\"J\",\"m\")"),
        EvaluatedCellValue::Error(FormulaError::Na)
    );
}

#[test]
fn regex_and_text_split_work_and_spill_bounds_fail_closed() {
    let mut eng = SheetEngine::new("S");
    // Oversized regex pattern & deep parent nesting rejected cleanly
    let big_pat = "a".repeat(5000);
    assert_eq!(
        eng.evaluate_formula_str(&format!("=REGEXTEST(\"abc\",\"{big_pat}\")")),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    let deep_nest = format!("{}a{}", "(".repeat(70), ")".repeat(70));
    assert_eq!(
        eng.evaluate_formula_str(&format!("=REGEXTEST(\"a\",\"{deep_nest}\")")),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    // TEXTSPLIT work > MAX_SPLIT_WORK (4_000_000) rejected cleanly
    eng.set_cell("A1", "a,".repeat(12000)).unwrap();
    assert_eq!(
        eng.evaluate_formula_str("=ROWS(TEXTSPLIT(A1,MAP(SEQUENCE(200),LAMBDA(k,\",\"&k))))"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
    // Bad database criteria field name returns #VALUE!
    eng.set_cell("B1", "Col").unwrap();
    eng.set_cell("B2", "1").unwrap();
    assert_eq!(
        eng.evaluate_formula_str("=DSUM(B1:B2,\"NoSuchCol\",B1:B2)"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
}

#[test]
fn besselj_negative_order_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BESSELJ(1.0,-1)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn besseli_negative_order_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BESSELI(1.0,-2)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn besselk_nonpositive_x_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BESSELK(0,0)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str("=BESSELK(-0.1,0)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn bessely_nonpositive_x_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BESSELY(0,0)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str("=BESSELY(-1,2)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn bessel_excessive_order_exceeding_cap_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BESSELJ(1.0,100001)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn hypergeom_over_max_population_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=HYPGEOM.DIST(1,5,5,10000000001,TRUE)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn binom_span_limit_fails_closed_or_uses_incomplete_beta() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BINOM.DIST(5,10,1.5,TRUE)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        eng.evaluate_formula_str("=BINOM.DIST(-1,10,0.5,TRUE)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn irr_divergent_all_positive_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=IRR({10,20,30})"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn rate_invalid_zero_periods_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=RATE(0,-100,1000)"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn deep_formula_nesting_exceeding_max_parse_depth_fails_closed() {
    let eng = SheetEngine::new("L");
    let deep = format!("={}1{}", "(".repeat(260), ")".repeat(260));
    assert_eq!(
        eng.evaluate_formula_str(&deep),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
}

#[test]
fn sequence_exceeding_cell_budget_fails_with_spill() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=ROWS(SEQUENCE(500000,10))"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
}

#[test]
fn makearray_exceeding_cell_budget_fails_with_spill() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=ROWS(MAKEARRAY(2000,2000,LAMBDA(r,c,1)))"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
}

#[test]
fn lambda_mutual_self_recursion_caps_with_num() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=LET(f,LAMBDA(self,n,IF(n<=0,0,self(self,n-1))),f(f,200))"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
}

#[test]
fn cell_text_overflow_in_rept_fails_with_value() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=REPT(\"a\",40000)"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
}

#[test]
fn arraytotext_overflow_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=ARRAYTOTEXT(EXPAND(\"abcdef\",1000,10,\"abcdef\"))"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
}

#[test]
fn bahttext_at_1e15_and_above_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=BAHTTEXT(1000000000000000)"),
        EvaluatedCellValue::Error(FormulaError::Value)
    );
}

#[test]
fn spill_functions_propagate_scalar_errors_before_shape_checks() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=FILTER(A1:XFD1048576,A1:A1048576>0)"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
    assert_eq!(
        eng.evaluate_formula_str("=FILTER({1,2;3,4},1/0)"),
        EvaluatedCellValue::Error(FormulaError::DivByZero)
    );
    assert_eq!(
        eng.evaluate_formula_str("=SORT(A1:XFD1048576,5)"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
    assert_eq!(
        eng.evaluate_formula_str("=SORTBY(A1:XFD1048576,A1:A5)"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
}

#[test]
fn map_and_scan_enforcing_incremental_heap_byte_budget_fail_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=ROWS(MAP(SEQUENCE(100,100),LAMBDA(x,REPT(\"A\",32767))))"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
    assert_eq!(
        eng.evaluate_formula_str("=ROWS(SCAN(REPT(\"A\",32767),SEQUENCE(5000),LAMBDA(a,v,a)))"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
}

#[test]
fn vstack_enforcing_incremental_heap_byte_budget_fails_closed() {
    let eng = SheetEngine::new("L");
    let formula = "=LET(s,REPT(\"A\",32767),x_1,VSTACK(s,s),x_2,VSTACK(x_1,x_1),x_3,VSTACK(x_2,x_2),x_4,VSTACK(x_3,x_3),x_5,VSTACK(x_4,x_4),x_6,VSTACK(x_5,x_5),x_7,VSTACK(x_6,x_6),x_8,VSTACK(x_7,x_7),x_9,VSTACK(x_8,x_8),x_10,VSTACK(x_9,x_9),x_11,VSTACK(x_10,x_10),x_12,VSTACK(x_11,x_11),x_13,VSTACK(x_12,x_12),ROWS(VSTACK(x_13,x_13)))";
    assert_eq!(
        eng.evaluate_formula_str(formula),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
}

#[test]
fn makearray_small_dim_large_string_budget_fails_closed() {
    let eng = SheetEngine::new("L");
    assert_eq!(
        eng.evaluate_formula_str("=ROWS(MAKEARRAY(1000,100,LAMBDA(r,c,REPT(\"A\",32767))))"),
        EvaluatedCellValue::Error(FormulaError::Spill)
    );
}
