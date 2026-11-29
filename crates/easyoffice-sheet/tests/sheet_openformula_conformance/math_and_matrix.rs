use super::{assert_err, assert_num, assert_rel, assert_text, eval};
use easyoffice_sheet::{FormulaError, SheetEngine};
use std::f64::consts::PI;

#[test]
fn trig_hyperbolic_combinatorics_and_rounding_rules() {
    let mut eng = SheetEngine::new("S");
    // Trigonometric & hyperbolic reciprocal identities
    assert_rel(&mut eng, "=SIN(PI()/6)", 0.5, 1e-14);
    assert_rel(&mut eng, "=COS(PI()/3)", 0.5, 1e-14);
    assert_rel(&mut eng, "=TAN(PI()/4)", 1.0, 1e-14);
    assert_rel(&mut eng, "=SEC(0.7)-1/COS(0.7)", 0.0, 1e-14);
    assert_rel(&mut eng, "=CSC(0.7)-1/SIN(0.7)", 0.0, 1e-14);
    assert_rel(&mut eng, "=COT(0.7)-COS(0.7)/SIN(0.7)", 0.0, 1e-14);
    assert_rel(&mut eng, "=ASINH(SINH(1.3))", 1.3, 1e-14);
    assert_rel(&mut eng, "=ACOSH(COSH(1.3))", 1.3, 1e-14);
    assert_rel(&mut eng, "=ATANH(TANH(0.6))", 0.6, 1e-14);
    assert_rel(&mut eng, "=ACOT(COT(0.8))", 0.8, 1e-14);
    assert_rel(&mut eng, "=COTH(0.9)-COSH(0.9)/SINH(0.9)", 0.0, 1e-14);
    assert_rel(&mut eng, "=SECH(0.9)-1/COSH(0.9)", 0.0, 1e-14);
    assert_rel(&mut eng, "=CSCH(0.9)-1/SINH(0.9)", 0.0, 1e-14);
    assert_rel(&mut eng, "=ACOTH(COTH(0.9))", 0.9, 1e-14);
    assert_rel(&mut eng, "=ASIN(0.5)", PI / 6.0, 1e-14);
    assert_rel(&mut eng, "=ACOS(0.5)", PI / 3.0, 1e-14);
    assert_rel(&mut eng, "=ATAN(1)", PI / 4.0, 1e-14);
    assert_rel(&mut eng, "=ATAN2(-1,-1)", -3.0 * PI / 4.0, 1e-14);
    assert_rel(&mut eng, "=DEGREES(RADIANS(180))", 180.0, 1e-12);

    // Exponentials, logs, factorials, combinatorics, bases
    assert_rel(&mut eng, "=LN(EXP(2.5))", 2.5, 1e-14);
    assert_rel(&mut eng, "=LOG(8,2)", 3.0, 1e-14);
    assert_rel(&mut eng, "=LOG10(1000)", 3.0, 1e-14);
    assert_rel(&mut eng, "=SQRTPI(4)*SQRTPI(4)/PI()", 4.0, 1e-13);
    assert_num(&mut eng, "=FACT(6)", 720.0, 0.0);
    assert_num(&mut eng, "=FACTDOUBLE(7)", 105.0, 0.0);
    assert_num(&mut eng, "=COMBIN(6,2)", 15.0, 0.0);
    assert_num(&mut eng, "=COMBINA(4,2)", 10.0, 0.0);
    assert_num(&mut eng, "=PERMUT(5,3)", 60.0, 0.0);
    assert_num(&mut eng, "=PERMUTATIONA(3,2)", 9.0, 0.0);
    assert_num(&mut eng, "=MULTINOMIAL(2,3,1)", 60.0, 0.0);
    assert_num(&mut eng, "=GCD(48,18)", 6.0, 0.0);
    assert_num(&mut eng, "=LCM(12,18)", 36.0, 0.0);
    assert_num(&mut eng, "=ABS(-7)", 7.0, 0.0);
    assert_num(&mut eng, "=SIGN(-7)", -1.0, 0.0);
    assert_num(&mut eng, "=POWER(2,10)", 1024.0, 0.0);
    assert_num(&mut eng, "=QUOTIENT(-7,2)", -3.0, 0.0);
    assert_num(&mut eng, "=MOD(-7,3)", 2.0, 0.0);
    assert_text(&mut eng, "=BASE(255,16,4)", "00FF");
    assert_num(&mut eng, "=DECIMAL(\"00FF\",16)", 255.0, 0.0);
    assert_text(&mut eng, "=ROMAN(1994)", "MCMXCIV");
    assert_num(&mut eng, "=ARABIC(\"MCMXCIV\")", 1994.0, 0.0);
    assert_num(
        &mut eng,
        "=SERIESSUM(2,0,1,HSTACK(1,2,3))",
        1.0 + 4.0 + 12.0,
        1e-12,
    );

    // Rounding modes including banker's ROUNDBANK and signed CEILING/FLOOR
    assert_num(&mut eng, "=ROUND(2.345,2)", 2.35, 0.0);
    assert_num(&mut eng, "=ROUNDDOWN(-3.9,0)", -3.0, 0.0);
    assert_num(&mut eng, "=ROUNDUP(3.1,0)", 4.0, 0.0);
    assert_num(&mut eng, "=ROUNDBANK(2.5,0)", 2.0, 0.0);
    assert_num(&mut eng, "=ROUNDBANK(3.5,0)", 4.0, 0.0);
    assert_num(&mut eng, "=TRUNC(-8.9)", -8.0, 0.0);
    assert_num(&mut eng, "=INT(-8.9)", -9.0, 0.0);
    assert_num(&mut eng, "=EVEN(3)", 4.0, 0.0);
    assert_num(&mut eng, "=ODD(-2)", -3.0, 0.0);
    assert_num(&mut eng, "=MROUND(10,3)", 9.0, 0.0);
    assert_num(&mut eng, "=MROUND(1.25,0.5)", 1.5, 0.0);
    assert_num(&mut eng, "=CEILING(2.5,1)", 3.0, 0.0);
    assert_num(&mut eng, "=FLOOR(-2.5,-2)", -2.0, 0.0);
    assert_num(&mut eng, "=CEILING.MATH(-5.5,2,1)", -6.0, 0.0);
    assert_num(&mut eng, "=FLOOR.MATH(-5.5,2,1)", -4.0, 0.0);
    assert_num(&mut eng, "=CEILING.PRECISE(-4.3,2)", -4.0, 0.0);
    assert_num(&mut eng, "=FLOOR.PRECISE(-4.3,2)", -6.0, 0.0);
    assert_num(&mut eng, "=ISO.CEILING(-4.3,2)", -4.0, 0.0);
}

#[test]
fn aggregations_dot_products_and_lu_matrix_identities() {
    let mut eng = SheetEngine::new("S");
    for (r, a, b) in [(1, "10", "1"), (2, "20", "4"), (3, "30", "9")] {
        eng.set_cell(&format!("A{r}"), a).unwrap();
        eng.set_cell(&format!("B{r}"), b).unwrap();
        eng.set_cell(&format!("C{r}"), if r == 2 { "x" } else { "y" })
            .unwrap();
    }
    assert_num(&mut eng, "=SUM(A1:A3)", 60.0, 0.0);
    assert_num(&mut eng, "=SUMIF(C1:C3,\"y\",A1:A3)", 40.0, 0.0);
    assert_num(
        &mut eng,
        "=SUMIFS(A1:A3,C1:C3,\"y\",B1:B3,\">5\")",
        30.0,
        0.0,
    );
    assert_num(&mut eng, "=PRODUCT(A1:A3)", 6000.0, 0.0);
    assert_num(&mut eng, "=SUMPRODUCT(A1:A3,B1:B3)", 360.0, 0.0);
    assert_num(&mut eng, "=SUMSQ(B1:B2)", 17.0, 0.0);
    assert_num(
        &mut eng,
        "=SUMXMY2(B1:B2,A1:A2)",
        (9 * 9 + 16 * 16) as f64,
        0.0,
    );
    assert_num(
        &mut eng,
        "=SUMX2MY2(A1:A2,B1:B2)",
        (100 - 1 + 400 - 16) as f64,
        0.0,
    );
    assert_num(
        &mut eng,
        "=SUMX2PY2(A1:A2,B1:B2)",
        (100 + 1 + 400 + 16) as f64,
        0.0,
    );
    assert_rel(&mut eng, "=PERCENTOF(A1:A2,A1:A3)", 0.5, 1e-12);
    match eval(&mut eng, "=RAND()") {
        crate::EvaluatedCellValue::Number(v) => {
            assert!((0.0..1.0).contains(&v), "RAND out of range: {v}")
        }
        other => panic!("expected RAND number, got {other:?}"),
    }
    assert_num(&mut eng, "=RANDBETWEEN(5,5)", 5.0, 0.0);

    // Partial-pivoted Doolittle LU handles zero leading pivot [[0,1],[1,0]] and A * A^-1 == I_3
    assert_num(
        &mut eng,
        "=MDETERM(VSTACK(HSTACK(0,1),HSTACK(1,0)))",
        -1.0,
        1e-12,
    );
    eng.set_cell("D1", "2").unwrap();
    eng.set_cell("E1", "1").unwrap();
    eng.set_cell("F1", "0").unwrap();
    eng.set_cell("D2", "1").unwrap();
    eng.set_cell("E2", "3").unwrap();
    eng.set_cell("F2", "1").unwrap();
    eng.set_cell("D3", "0").unwrap();
    eng.set_cell("E3", "1").unwrap();
    eng.set_cell("F3", "4").unwrap();
    assert_num(&mut eng, "=MDETERM(D1:F3)", 18.0, 1e-11);
    assert_text(&mut eng, "=ARRAYTOTEXT(MUNIT(2),1)", "{1,0;0,1}");
    assert_rel(
        &mut eng,
        "=SUMSQ(MMULT(D1:F3,MINVERSE(D1:F3))-MUNIT(3))",
        0.0,
        1e-22,
    );
    assert_err(
        &mut eng,
        "=MINVERSE(VSTACK(HSTACK(1,2),HSTACK(2,4)))",
        FormulaError::Num,
    );
}
