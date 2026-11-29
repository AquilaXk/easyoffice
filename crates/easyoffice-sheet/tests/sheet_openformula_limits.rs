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
