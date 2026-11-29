//! Focused OpenFormula 1.3 arithmetic, rounding, trigonometric, hyperbolic, combinatorial,
//! and linear-algebra conformance cases (`135` tests).

use super::{assert_err, assert_num, assert_rel};
use easyoffice_sheet::{FormulaError, SheetEngine};

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-12);
}

fn r(formula: &str, expected: f64, tol: f64) {
    let mut eng = SheetEngine::new("S");
    assert_rel(&mut eng, formula, expected, tol);
}

fn er(formula: &str, err: FormulaError) {
    let mut eng = SheetEngine::new("S");
    assert_err(&mut eng, formula, err);
}

#[test]
fn abs_positive() {
    n("=ABS(42.5)", 42.5);
}
#[test]
fn abs_negative() {
    n("=ABS(-42.5)", 42.5);
}
#[test]
fn abs_zero() {
    n("=ABS(0)", 0.0);
}
#[test]
fn sign_positive() {
    n("=SIGN(19.3)", 1.0);
}
#[test]
fn sign_negative() {
    n("=SIGN(-0.001)", -1.0);
}
#[test]
fn sign_zero() {
    n("=SIGN(0)", 0.0);
}
#[test]
fn sqrt_exact() {
    n("=SQRT(256)", 16.0);
}
#[test]
fn sqrt_zero() {
    n("=SQRT(0)", 0.0);
}
#[test]
fn sqrt_negative_num_err() {
    er("=SQRT(-1)", FormulaError::Num);
}
#[test]
fn sqrtpi_one() {
    r("=SQRTPI(1)", std::f64::consts::PI.sqrt(), 1e-12);
}
#[test]
fn sqrtpi_four() {
    r("=SQRTPI(4)", (4.0 * std::f64::consts::PI).sqrt(), 1e-12);
}
#[test]
fn sqrtpi_negative_err() {
    er("=SQRTPI(-0.5)", FormulaError::Num);
}
#[test]
fn power_integer() {
    n("=POWER(3,5)", 243.0);
}
#[test]
fn power_fractional() {
    n("=POWER(27,1/3)", 3.0);
}
#[test]
fn power_zero_zero() {
    n("=POWER(0,0)", 1.0);
}
#[test]
fn power_zero_neg_div0() {
    er("=POWER(0,-2)", FormulaError::DivByZero);
}
#[test]
fn power_neg_frac_num() {
    er("=POWER(-4,0.5)", FormulaError::Num);
}
#[test]
fn exp_zero() {
    r("=EXP(0)", 1.0, 1e-14);
}
#[test]
fn exp_one() {
    r("=EXP(1)", std::f64::consts::E, 1e-12);
}
#[test]
fn ln_e() {
    r("=LN(EXP(3))", 3.0, 1e-12);
}
#[test]
fn ln_zero_num() {
    er("=LN(0)", FormulaError::Num);
}
#[test]
fn ln_negative_num() {
    er("=LN(-2)", FormulaError::Num);
}
#[test]
fn log10_thousand() {
    r("=LOG10(1000)", 3.0, 1e-12);
}
#[test]
fn log10_tenth() {
    r("=LOG10(0.01)", -2.0, 1e-12);
}
#[test]
fn log10_nonpositive_err() {
    er("=LOG10(0)", FormulaError::Num);
}
#[test]
fn log_default_base10() {
    r("=LOG(100)", 2.0, 1e-12);
}
#[test]
fn log_base2() {
    r("=LOG(128,2)", 7.0, 1e-12);
}
#[test]
fn log_base_one_div0() {
    er("=LOG(10,1)", FormulaError::DivByZero);
}
#[test]
fn log_base_neg_num() {
    er("=LOG(10,-2)", FormulaError::Num);
}
#[test]
fn pi_constant() {
    n("=PI()", std::f64::consts::PI);
}

#[test]
fn mod_positive() {
    n("=MOD(17,5)", 2.0);
}
#[test]
fn mod_neg_dividend_pos_divisor() {
    n("=MOD(-7,3)", 2.0);
}
#[test]
fn mod_pos_dividend_neg_divisor() {
    n("=MOD(7,-3)", -2.0);
}
#[test]
fn mod_both_negative() {
    n("=MOD(-7,-3)", -1.0);
}
#[test]
fn mod_zero_divisor_div0() {
    er("=MOD(5,0)", FormulaError::DivByZero);
}
#[test]
fn quotient_positive() {
    n("=QUOTIENT(17,5)", 3.0);
}
#[test]
fn quotient_negative() {
    n("=QUOTIENT(-17,5)", -3.0);
}
#[test]
fn quotient_zero_div0() {
    er("=QUOTIENT(5,0)", FormulaError::DivByZero);
}
#[test]
fn int_positive() {
    n("=INT(8.9)", 8.0);
}
#[test]
fn int_negative() {
    n("=INT(-8.1)", -9.0);
}
#[test]
fn trunc_default() {
    n("=TRUNC(8.9)", 8.0);
}
#[test]
fn trunc_negative_default() {
    n("=TRUNC(-8.9)", -8.0);
}
#[test]
fn trunc_positive_digits() {
    n("=TRUNC(3.14159,2)", 3.14);
}
#[test]
fn trunc_negative_digits() {
    n("=TRUNC(1234.56,-2)", 1200.0);
}
#[test]
fn even_positive() {
    n("=EVEN(2.1)", 4.0);
}
#[test]
fn even_negative() {
    n("=EVEN(-2.1)", -4.0);
}
#[test]
fn even_zero() {
    n("=EVEN(0)", 0.0);
}
#[test]
fn odd_positive() {
    n("=ODD(2.1)", 3.0);
}
#[test]
fn odd_negative() {
    n("=ODD(-2.1)", -3.0);
}
#[test]
fn odd_zero() {
    n("=ODD(0)", 1.0);
}

#[test]
fn round_half_away_pos() {
    n("=ROUND(2.5,0)", 3.0);
}
#[test]
fn round_half_away_neg() {
    n("=ROUND(-2.5,0)", -3.0);
}
#[test]
fn round_neg_digits() {
    n("=ROUND(650,-2)", 700.0);
}
#[test]
fn round_decimal_places() {
    n("=ROUND(3.14159,3)", 3.142);
}
#[test]
fn roundup_pos() {
    n("=ROUNDUP(3.2001,1)", 3.3);
}
#[test]
fn roundup_neg_away() {
    n("=ROUNDUP(-3.2001,1)", -3.3);
}
#[test]
fn roundup_neg_digits() {
    n("=ROUNDUP(121,-2)", 200.0);
}
#[test]
fn rounddown_pos() {
    n("=ROUNDDOWN(3.99,1)", 3.9);
}
#[test]
fn rounddown_neg_toward_zero() {
    n("=ROUNDDOWN(-3.99,1)", -3.9);
}
#[test]
fn mround_pos() {
    n("=MROUND(10,3)", 9.0);
}
#[test]
fn mround_half_pos() {
    n("=MROUND(7.5,5)", 10.0);
}
#[test]
fn mround_neg_pair() {
    n("=MROUND(-10,-3)", -9.0);
}
#[test]
fn mround_sign_mismatch_num() {
    er("=MROUND(10,-3)", FormulaError::Num);
}
#[test]
fn ceiling_pos() {
    n("=CEILING(4.1,2)", 6.0);
}
#[test]
fn ceiling_neg_both() {
    n("=CEILING(-4.1,-2)", -6.0);
}
#[test]
fn ceiling_neg_pos_sig() {
    n("=CEILING(-4.1,2)", -4.0);
}
#[test]
fn ceiling_pos_neg_sig_num() {
    er("=CEILING(4.1,-2)", FormulaError::Num);
}
#[test]
fn ceiling_zero_sig() {
    n("=CEILING(4.1,0)", 0.0);
}
#[test]
fn ceiling_math_default() {
    n("=CEILING.MATH(4.1)", 5.0);
}
#[test]
fn ceiling_math_neg_mode1() {
    n("=CEILING.MATH(-4.1,2,1)", -6.0);
}
#[test]
fn ceiling_precise_default() {
    n("=CEILING.PRECISE(-4.1,2)", -4.0);
}
#[test]
fn iso_ceiling_neg() {
    n("=ISO.CEILING(-4.1,2)", -4.0);
}
#[test]
fn floor_pos() {
    n("=FLOOR(4.9,2)", 4.0);
}
#[test]
fn floor_neg_both() {
    n("=FLOOR(-4.9,-2)", -4.0);
}
#[test]
fn floor_neg_pos_sig() {
    n("=FLOOR(-4.1,2)", -6.0);
}
#[test]
fn floor_pos_neg_sig_num() {
    er("=FLOOR(4.1,-2)", FormulaError::Num);
}
#[test]
fn floor_math_default() {
    n("=FLOOR.MATH(-4.1)", -5.0);
}
#[test]
fn floor_math_neg_mode1() {
    n("=FLOOR.MATH(-4.1,2,1)", -4.0);
}
#[test]
fn floor_precise_neg() {
    n("=FLOOR.PRECISE(-4.1,2)", -6.0);
}

#[test]
fn sin_pi_sixth() {
    r("=SIN(PI()/6)", 0.5, 1e-12);
}
#[test]
fn cos_pi_third() {
    r("=COS(PI()/3)", 0.5, 1e-12);
}
#[test]
fn tan_pi_quarter() {
    r("=TAN(PI()/4)", 1.0, 1e-12);
}
#[test]
fn cot_pi_quarter() {
    r("=COT(PI()/4)", 1.0, 1e-12);
}
#[test]
fn cot_zero_div0() {
    er("=COT(0)", FormulaError::DivByZero);
}
#[test]
fn sec_pi_third() {
    r("=SEC(PI()/3)", 2.0, 1e-12);
}
#[test]
fn csc_pi_sixth() {
    r("=CSC(PI()/6)", 2.0, 1e-12);
}
#[test]
fn csc_zero_div0() {
    er("=CSC(0)", FormulaError::DivByZero);
}
#[test]
fn asin_half() {
    r("=ASIN(0.5)", std::f64::consts::FRAC_PI_6, 1e-12);
}
#[test]
fn asin_out_of_domain() {
    er("=ASIN(1.1)", FormulaError::Num);
}
#[test]
fn acos_half() {
    r("=ACOS(0.5)", std::f64::consts::FRAC_PI_3, 1e-12);
}
#[test]
fn acos_out_of_domain() {
    er("=ACOS(-1.2)", FormulaError::Num);
}
#[test]
fn atan_one() {
    r("=ATAN(1)", std::f64::consts::FRAC_PI_4, 1e-12);
}
#[test]
fn atan2_quad2() {
    r("=ATAN2(-1,1)", 3.0 * std::f64::consts::FRAC_PI_4, 1e-12);
}
#[test]
fn atan2_origin_div0() {
    er("=ATAN2(0,0)", FormulaError::DivByZero);
}
#[test]
fn acot_one() {
    r("=ACOT(1)", std::f64::consts::FRAC_PI_4, 1e-12);
}
#[test]
fn acot_neg_one() {
    r("=ACOT(-1)", 3.0 * std::f64::consts::FRAC_PI_4, 1e-12);
}
#[test]
fn radians_180() {
    r("=RADIANS(180)", std::f64::consts::PI, 1e-12);
}
#[test]
fn degrees_pi() {
    r("=DEGREES(PI())", 180.0, 1e-12);
}
#[test]
fn sinh_asinh_roundtrip() {
    r("=ASINH(SINH(1.7))", 1.7, 1e-12);
}
#[test]
fn cosh_acosh_roundtrip() {
    r("=ACOSH(COSH(1.7))", 1.7, 1e-12);
}
#[test]
fn acosh_below_one() {
    er("=ACOSH(0.9)", FormulaError::Num);
}
#[test]
fn tanh_atanh_roundtrip() {
    r("=ATANH(TANH(0.8))", 0.8, 1e-12);
}
#[test]
fn atanh_one_num() {
    er("=ATANH(1)", FormulaError::Num);
}
#[test]
fn coth_acoth_roundtrip() {
    r("=ACOTH(COTH(1.5))", 1.5, 1e-12);
}
#[test]
fn acoth_inside_unit() {
    er("=ACOTH(0.5)", FormulaError::Num);
}
#[test]
fn sech_zero() {
    r("=SECH(0)", 1.0, 1e-12);
}
#[test]
fn csch_one() {
    r("=CSCH(1)", 1.0 / 1.0_f64.sinh(), 1e-12);
}
#[test]
fn csch_zero_div0() {
    er("=CSCH(0)", FormulaError::DivByZero);
}

#[test]
fn fact_zero() {
    n("=FACT(0)", 1.0);
}
#[test]
fn fact_seven() {
    n("=FACT(7)", 5040.0);
}
#[test]
fn fact_negative_num() {
    er("=FACT(-1)", FormulaError::Num);
}
#[test]
fn fact_overflow_num() {
    er("=FACT(171)", FormulaError::Num);
}
#[test]
fn factdouble_seven() {
    n("=FACTDOUBLE(7)", 105.0);
}
#[test]
fn factdouble_six() {
    n("=FACTDOUBLE(6)", 48.0);
}
#[test]
fn factdouble_zero() {
    n("=FACTDOUBLE(0)", 1.0);
}
#[test]
fn factdouble_neg_two_num() {
    er("=FACTDOUBLE(-2)", FormulaError::Num);
}
#[test]
fn combin_10_3() {
    n("=COMBIN(10,3)", 120.0);
}
#[test]
fn combin_zero_zero() {
    n("=COMBIN(0,0)", 1.0);
}
#[test]
fn combin_k_gt_n_num() {
    er("=COMBIN(4,5)", FormulaError::Num);
}
#[test]
fn combina_4_2() {
    n("=COMBINA(4,2)", 10.0);
}
#[test]
fn combina_zero_zero() {
    n("=COMBINA(0,0)", 1.0);
}
#[test]
fn gcd_multi() {
    n("=GCD(24,36,60)", 12.0);
}
#[test]
fn gcd_with_zero() {
    n("=GCD(0,18)", 18.0);
}
#[test]
fn gcd_negative_num() {
    er("=GCD(-4,8)", FormulaError::Num);
}
#[test]
fn lcm_multi() {
    n("=LCM(4,6,10)", 60.0);
}
#[test]
fn lcm_with_zero() {
    n("=LCM(0,12)", 0.0);
}
#[test]
fn multinomial_3_2_1() {
    n("=MULTINOMIAL(3,2,1)", 60.0);
}
#[test]
fn seriessum_poly() {
    n("=SERIESSUM(2,0,1,{1,2,3})", 1.0 + 4.0 + 12.0);
}
#[test]
fn sumsq_vec() {
    n("=SUMSQ(3,4,5)", 50.0);
}
#[test]
fn sumx2my2_vec() {
    n("=SUMX2MY2({3,4},{1,2})", ((9 - 1) + (16 - 4)) as f64);
}
#[test]
fn sumx2py2_vec() {
    n("=SUMX2PY2({3,4},{1,2})", ((9 + 1) + (16 + 4)) as f64);
}
#[test]
fn sumxmy2_vec() {
    n("=SUMXMY2({5,2},{2,6})", 9.0 + 16.0);
}
#[test]
fn percentof_basic() {
    n("=PERCENTOF({2,3},{2,3,5})", 0.5);
}

#[test]
fn mdeterm_2x2() {
    n("=MDETERM({4,7;2,6})", 10.0);
}
#[test]
fn mdeterm_3x3() {
    n("=MDETERM({1,2,3;0,1,4;5,6,0})", 1.0);
}
#[test]
fn mdeterm_non_square() {
    er("=MDETERM({1,2,3;4,5,6})", FormulaError::Value);
}
#[test]
fn minverse_prod_diag() {
    r(
        "=INDEX(MMULT({4,7;2,6},MINVERSE({4,7;2,6})),1,1)",
        1.0,
        1e-12,
    );
}
#[test]
fn minverse_prod_offdiag() {
    r(
        "=INDEX(MMULT({4,7;2,6},MINVERSE({4,7;2,6})),1,2)",
        0.0,
        1e-12,
    );
}
#[test]
fn minverse_singular_num() {
    er("=MINVERSE({1,2;2,4})", FormulaError::Num);
}
#[test]
fn munit_trace() {
    n("=SUM(MUNIT(5))", 5.0);
}
#[test]
fn munit_zero_err() {
    er("=MUNIT(0)", FormulaError::Value);
}
#[test]
fn mmult_rect() {
    n("=INDEX(MMULT({1,2,3;4,5,6},{7,8;9,10;11,12}),2,2)", 154.0);
}
#[test]
fn mmult_dim_mismatch() {
    er("=MMULT({1,2},{3,4})", FormulaError::Value);
}
#[test]
fn sumproduct_2d() {
    n("=SUMPRODUCT({1,2;3,4},{5,6;7,8})", 70.0);
}
#[test]
fn sumproduct_shape_mismatch() {
    er("=SUMPRODUCT({1,2},{1,2,3})", FormulaError::Value);
}
#[test]
fn product_with_empty_range_cell() {
    n("=PRODUCT(2,5)", 10.0);
}
#[test]
fn roman_standard() {
    n("=LEN(ROMAN(1999))", 7.0);
}
#[test]
fn arabic_mmxxvi() {
    n("=ARABIC(\"MMXXVI\")", 2026.0);
}
#[test]
fn arabic_invalid_value() {
    er("=ARABIC(\"NOTROMAN\")", FormulaError::Value);
}
#[test]
fn base_binary() {
    n("=LEN(BASE(255,2,10))", 10.0);
}
#[test]
fn decimal_hex() {
    n("=DECIMAL(\"FF\",16)", 255.0);
}
#[test]
fn decimal_invalid_radix() {
    er("=DECIMAL(\"10\",1)", FormulaError::Num);
}
