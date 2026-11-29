use super::{assert_err, assert_num, assert_rel, eval};
use easyoffice_sheet::functions_complex::parse_complex;
use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine};
use std::f64::consts::FRAC_2_PI;

fn assert_complex_close(eng: &mut SheetEngine, formula: &str, re: f64, im: f64, tol: f64) {
    match eval(eng, formula) {
        EvaluatedCellValue::Text(s) => {
            let (gr, gi, _) = parse_complex(&s).unwrap_or_else(|e| panic!("{formula} -> {s}: {e}"));
            assert!(
                (gr - re).abs() <= tol && (gi - im).abs() <= tol,
                "{formula}: expected {re}+{im}i, got {gr}+{gi}i ({s})"
            );
        }
        other => panic!("{formula}: expected complex string, got {other:?}"),
    }
}

#[test]
fn bessel_identities_and_error_domains() {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, "=BESSELJ(0,0)", 1.0, 1e-15);
    assert_num(&mut eng, "=BESSELJ(0,3)", 0.0, 1e-15);
    assert_num(&mut eng, "=BESSELI(0,0)", 1.0, 1e-15);
    assert_num(&mut eng, "=BESSELI(-0.5,1)+BESSELI(0.5,1)", 0.0, 1e-15);
    // Ascending series check: I_1(-0.5) = -sum_{k>=0} (0.25)^k * (-0.25) / (k! (k+1)!)
    assert_rel(
        &mut eng,
        "=BESSELI(\"-0.5\",1)",
        -0.257_894_305_390_896_3,
        1e-14,
    );
    // Wronskian checks across order and magnitude regimes
    assert_rel(
        &mut eng,
        "=BESSELJ(5.5,4)*BESSELY(5.5,3)-BESSELJ(5.5,3)*BESSELY(5.5,4)",
        FRAC_2_PI / 5.5,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=BESSELI(1.5,0)*BESSELK(1.5,1)+BESSELI(1.5,1)*BESSELK(1.5,0)",
        1.0 / 1.5,
        1e-13,
    );
    assert_rel(
        &mut eng,
        "=BESSELI(25,2)*BESSELK(25,3)+BESSELI(25,3)*BESSELK(25,2)",
        1.0 / 25.0,
        1e-12,
    );
    assert_err(&mut eng, "=BESSELY(0,0)", FormulaError::Num);
    assert_err(&mut eng, "=BESSELK(0,0)", FormulaError::Num);
    assert_err(&mut eng, "=BESSELK(-1,0)", FormulaError::Num);
}

#[test]
fn base_conversions_bitwise_and_si_unit_convert() {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, "=BIN2DEC(\"1111111111\")", -1.0, 0.0);
    assert_num(&mut eng, "=OCT2DEC(\"7777777777\")", -1.0, 0.0);
    assert_num(&mut eng, "=BITAND(13,10)", 8.0, 0.0);
    assert_num(&mut eng, "=BITOR(12,5)", 13.0, 0.0);
    assert_num(&mut eng, "=BITXOR(12,5)", 9.0, 0.0);
    assert_num(&mut eng, "=BITLSHIFT(5,3)", 40.0, 0.0);
    assert_num(&mut eng, "=BITRSHIFT(40,3)", 5.0, 0.0);
    assert_num(&mut eng, "=DELTA(5,5)", 1.0, 0.0);
    assert_num(&mut eng, "=GESTEP(4,5)", 0.0, 0.0);

    // Exact text base outputs
    assert_eq!(
        eval(&mut eng, "=BIN2HEX(\"11110000\",4)"),
        EvaluatedCellValue::Text("00F0".into())
    );
    assert_eq!(
        eval(&mut eng, "=BIN2OCT(\"111000\")"),
        EvaluatedCellValue::Text("70".into())
    );
    assert_eq!(
        eval(&mut eng, "=DEC2BIN(10,8)"),
        EvaluatedCellValue::Text("00001010".into())
    );
    assert_eq!(
        eval(&mut eng, "=DEC2HEX(255,4)"),
        EvaluatedCellValue::Text("00FF".into())
    );
    assert_eq!(
        eval(&mut eng, "=DEC2OCT(64,3)"),
        EvaluatedCellValue::Text("100".into())
    );
    assert_eq!(
        eval(&mut eng, "=HEX2BIN(\"A\",4)"),
        EvaluatedCellValue::Text("1010".into())
    );
    assert_eq!(
        eval(&mut eng, "=HEX2OCT(\"FF\")"),
        EvaluatedCellValue::Text("377".into())
    );
    assert_eq!(
        eval(&mut eng, "=OCT2BIN(\"12\",4)"),
        EvaluatedCellValue::Text("1010".into())
    );
    assert_eq!(
        eval(&mut eng, "=OCT2HEX(\"377\")"),
        EvaluatedCellValue::Text("FF".into())
    );

    // ERF / ERFC symmetry: erf(z) + erfc(z) == 1
    assert_rel(&mut eng, "=ERF(1.2)+ERFC(1.2)", 1.0, 1e-13);
    assert_rel(&mut eng, "=ERF.PRECISE(1.2)+ERFC.PRECISE(1.2)", 1.0, 1e-13);

    // SI 2019 exact unit constants and prefixes
    assert_rel(&mut eng, "=CONVERT(1,\"km\",\"m\")", 1000.0, 1e-12);
    assert_rel(&mut eng, "=CONVERT(1,\"kibyte\",\"byte\")", 1024.0, 1e-12);
    assert_rel(
        &mut eng,
        "=CONVERT(1,\"eV\",\"J\")",
        1.602_176_634e-19,
        1e-28,
    );
    assert_rel(&mut eng, "=CONVERT(1,\"au\",\"m\")", 1.495_978_707e11, 1e-2);
    assert_rel(&mut eng, "=CONVERT(1,\"ua\",\"au\")", 1.0, 1e-12);
    assert_rel(&mut eng, "=CONVERT(1,\"Mx\",\"Wb\")", 1e-8, 1e-20);
    assert_rel(&mut eng, "=CONVERT(1,\"G\",\"T\")", 1e-4, 1e-16);
    assert_rel(&mut eng, "=CONVERT(100,\"C\",\"F\")", 212.0, 1e-12);
    assert_err(&mut eng, "=CONVERT(1,\"m\",\"kg\")", FormulaError::Na);
}

#[test]
fn complex_arithmetic_trigonometry_and_hyperbolic_identities() {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, "=IMREAL(COMPLEX(3,-4))", 3.0, 0.0);
    assert_num(&mut eng, "=IMAGINARY(COMPLEX(3,-4))", -4.0, 0.0);
    assert_num(&mut eng, "=IMABS(COMPLEX(3,4))", 5.0, 1e-12);
    assert_rel(
        &mut eng,
        "=IMARGUMENT(\"1+i\")",
        std::f64::consts::FRAC_PI_4,
        1e-12,
    );

    assert_complex_close(&mut eng, "=IMCONJUGATE(\"3-4i\")", 3.0, 4.0, 1e-12);
    assert_complex_close(&mut eng, "=IMSUB(\"5+3i\",\"2+7i\")", 3.0, -4.0, 1e-12);
    assert_complex_close(&mut eng, "=IMSUM(\"1+2i\",\"3-5i\")", 4.0, -3.0, 1e-12);
    assert_complex_close(&mut eng, "=IMPRODUCT(\"1+2i\",\"3+4i\")", -5.0, 10.0, 1e-12);
    assert_complex_close(&mut eng, "=IMDIV(\"1+2i\",\"1+2i\")", 1.0, 0.0, 1e-12);
    assert_complex_close(&mut eng, "=IMPOWER(\"1+i\",4)", -4.0, 0.0, 1e-12);
    assert_complex_close(&mut eng, "=IMSQRT(\"-4\")", 0.0, 2.0, 1e-12);
    assert_complex_close(&mut eng, "=IMLN(IMEXP(\"1+2i\"))", 1.0, 2.0, 1e-12);
    assert_complex_close(&mut eng, "=IMLOG(\"8\",2)", 3.0, 0.0, 1e-12);
    assert_complex_close(&mut eng, "=IMLOG2(\"8\")", 3.0, 0.0, 1e-12);
    assert_complex_close(&mut eng, "=IMLOG10(\"100\")", 2.0, 0.0, 1e-12);

    // Pythagorean identities sin^2 + cos^2 = 1 and cosh^2 - sinh^2 = 1
    assert_complex_close(
        &mut eng,
        "=IMSUM(IMPOWER(IMSIN(\"0.7+0.4i\"),2),IMPOWER(IMCOS(\"0.7+0.4i\"),2))",
        1.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMPOWER(IMCOSH(\"0.5-0.3i\"),2),IMPOWER(IMSINH(\"0.5-0.3i\"),2))",
        1.0,
        0.0,
        1e-12,
    );
    // Quotient identities
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMTAN(\"0.4+0.3i\"),IMDIV(IMSIN(\"0.4+0.3i\"),IMCOS(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMCOT(\"0.4+0.3i\"),IMDIV(IMCOS(\"0.4+0.3i\"),IMSIN(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMSEC(\"0.4+0.3i\"),IMDIV(\"1\",IMCOS(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMCSC(\"0.4+0.3i\"),IMDIV(\"1\",IMSIN(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMTANH(\"0.4+0.3i\"),IMDIV(IMSINH(\"0.4+0.3i\"),IMCOSH(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMCOTH(\"0.4+0.3i\"),IMDIV(IMCOSH(\"0.4+0.3i\"),IMSINH(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMSECH(\"0.4+0.3i\"),IMDIV(\"1\",IMCOSH(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    assert_complex_close(
        &mut eng,
        "=IMSUB(IMCSCH(\"0.4+0.3i\"),IMDIV(\"1\",IMSINH(\"0.4+0.3i\")))",
        0.0,
        0.0,
        1e-12,
    );
    // Asymptotic stability for large imaginary argument (avoid cosh(1000) -> NaN)
    assert_complex_close(&mut eng, "=IMTAN(\"0.5+1000i\")", 0.0, 1.0, 1e-12);
    assert_complex_close(&mut eng, "=IMCOT(\"0.5+1000i\")", 0.0, -1.0, 1e-12);
    assert_complex_close(&mut eng, "=IMSEC(\"0.5+1000i\")", 0.0, 0.0, 1e-12);
    assert_complex_close(&mut eng, "=IMCSC(\"0.5+1000i\")", 0.0, 0.0, 1e-12);
}
