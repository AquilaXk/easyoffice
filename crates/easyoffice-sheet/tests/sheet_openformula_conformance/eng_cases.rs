//! Focused OASIS OpenFormula 1.3 & NIST DLMF engineering, radix, bitwise, complex, Bessel,
//! and BIPM/IEC unit conversion conformance cases (`105` tests).

use super::{assert_err, assert_num, assert_rel, assert_text};
use easyoffice_sheet::{FormulaError, SheetEngine};

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-11);
}

fn r(formula: &str, expected: f64, tol: f64) {
    let mut eng = SheetEngine::new("S");
    assert_rel(&mut eng, formula, expected, tol);
}

fn t(formula: &str, expected: &str) {
    let mut eng = SheetEngine::new("S");
    assert_text(&mut eng, formula, expected);
}

fn er(formula: &str, err: FormulaError) {
    let mut eng = SheetEngine::new("S");
    assert_err(&mut eng, formula, err);
}

#[test]
fn dec2bin_pad() {
    t("=DEC2BIN(9,6)", "001001");
}
#[test]
fn dec2bin_neg_one() {
    t("=DEC2BIN(-1)", "1111111111");
}
#[test]
fn dec2bin_overflow_num() {
    er("=DEC2BIN(512)", FormulaError::Num);
}
#[test]
fn bin2dec_neg() {
    n("=BIN2DEC(\"1111111111\")", -1.0);
}
#[test]
fn bin2hex_pos() {
    t("=BIN2HEX(\"10110110\",4)", "00B6");
}
#[test]
fn bin2oct_neg() {
    t("=BIN2OCT(\"1111111000\")", "7777777770");
}
#[test]
fn bin2dec_bad_digit() {
    er("=BIN2DEC(\"102\")", FormulaError::Num);
}
#[test]
fn dec2hex_neg() {
    t("=DEC2HEX(-16)", "FFFFFFFFF0");
}
#[test]
fn dec2oct_pad() {
    t("=DEC2OCT(64,4)", "0100");
}
#[test]
fn hex2dec_neg() {
    n("=HEX2DEC(\"FFFFFFFFFE\")", -2.0);
}
#[test]
fn hex2bin_nibble() {
    t("=HEX2BIN(\"F\",8)", "00001111");
}
#[test]
fn hex2oct_pad() {
    t("=HEX2OCT(\"3F\",4)", "0077");
}
#[test]
fn oct2dec_neg() {
    n("=OCT2DEC(\"7777777777\")", -1.0);
}
#[test]
fn oct2bin_pad() {
    t("=OCT2BIN(\"7\",5)", "00111");
}
#[test]
fn oct2hex_val() {
    t("=OCT2HEX(\"377\",4)", "00FF");
}

#[test]
fn bitand_mask() {
    n("=BITAND(13,11)", 9.0);
}
#[test]
fn bitor_combine() {
    n("=BITOR(5,10)", 15.0);
}
#[test]
fn bitxor_diff() {
    n("=BITXOR(13,11)", 6.0);
}
#[test]
fn bitlshift_pos() {
    n("=BITLSHIFT(3,4)", 48.0);
}
#[test]
fn bitlshift_neg_is_right() {
    n("=BITLSHIFT(16,-2)", 4.0);
}
#[test]
fn bitrshift_pos() {
    n("=BITRSHIFT(48,4)", 3.0);
}
#[test]
fn bitrshift_neg_is_left() {
    n("=BITRSHIFT(3,-4)", 48.0);
}
#[test]
fn bitand_negative_num() {
    er("=BITAND(-1,3)", FormulaError::Num);
}
#[test]
fn bitrshift_exceed_48bit_num() {
    er("=BITLSHIFT(1,48)", FormulaError::Num);
}

#[test]
fn delta_eq() {
    n("=DELTA(4,4)", 1.0);
}
#[test]
fn delta_default_zero() {
    n("=DELTA(0)", 1.0);
}
#[test]
fn delta_ne() {
    n("=DELTA(4,5)", 0.0);
}
#[test]
fn gestep_ge() {
    n("=GESTEP(3,2)", 1.0);
}
#[test]
fn gestep_lt() {
    n("=GESTEP(-1)", 0.0);
}
#[test]
fn erf_plus_erfc_is_one() {
    r("=ERF(1.3)+ERFC(1.3)", 1.0, 1e-13);
}
#[test]
fn erf_range_antisymmetric() {
    r("=ERF(-0.5,0.5)-2*ERF(0.5)", 0.0, 1e-13);
}
#[test]
fn erf_precise_odd() {
    r("=ERF.PRECISE(-1.2)+ERF.PRECISE(1.2)", 0.0, 1e-13);
}
#[test]
fn erfc_precise_zero() {
    r("=ERFC.PRECISE(0)", 1.0, 1e-14);
}

#[test]
fn besselj_j0_at_0() {
    r("=BESSELJ(0,0)", 1.0, 1e-14);
}
#[test]
fn besselj_j1_at_0() {
    r("=BESSELJ(0,1)", 0.0, 1e-14);
}
#[test]
fn besselj_recurrence_n1() {
    r(
        "=BESSELJ(3.5,0)+BESSELJ(3.5,2)-(2*1/3.5)*BESSELJ(3.5,1)",
        0.0,
        1e-12,
    );
}
#[test]
fn besselj_negative_x_odd_parity() {
    r("=BESSELJ(-2.5,3)+BESSELJ(2.5,3)", 0.0, 1e-12);
}
#[test]
fn bessely_wronskian() {
    r(
        "=BESSELJ(2,0)*BESSELY(2,1)-BESSELJ(2,1)*BESSELY(2,0)+(2/(PI()*2))",
        0.0,
        1e-11,
    );
}
#[test]
fn bessely_zero_num() {
    er("=BESSELY(0,0)", FormulaError::Num);
}
#[test]
fn bessely_negative_x_num() {
    er("=BESSELY(-1,1)", FormulaError::Num);
}
#[test]
fn besseli_i0_at_0() {
    r("=BESSELI(0,0)", 1.0, 1e-14);
}
#[test]
fn besseli_recurrence() {
    r(
        "=BESSELI(2.2,0)-BESSELI(2.2,2)-(2*1/2.2)*BESSELI(2.2,1)",
        0.0,
        1e-12,
    );
}
#[test]
fn besseli_large_order_small_x_positive() {
    let denom = 2.0_f64.powi(35) * (1..=35).map(|k| k as f64).product::<f64>();
    r("=BESSELI(0.5,35)", 0.5_f64.powi(35) / denom, 1e-2);
}
#[test]
fn besselk_wronskian() {
    r(
        "=BESSELI(2,0)*BESSELK(2,1)+BESSELI(2,1)*BESSELK(2,0)-0.5",
        0.0,
        1e-11,
    );
}
#[test]
fn besselk_nonpositive_x_num() {
    er("=BESSELK(0,1)", FormulaError::Num);
}
#[test]
fn besselj_neg_order_num() {
    er("=BESSELJ(1,-1)", FormulaError::Num);
}

#[test]
fn complex_default_i() {
    t("=COMPLEX(3,4)", "3+4i");
}
#[test]
fn complex_j_suffix() {
    t("=COMPLEX(0,-2,\"j\")", "-2j");
}
#[test]
fn complex_bad_suffix_value() {
    er("=COMPLEX(1,2,\"k\")", FormulaError::Value);
}
#[test]
fn imreal_extract() {
    n("=IMREAL(\"5-3i\")", 5.0);
}
#[test]
fn imaginary_extract() {
    n("=IMAGINARY(\"5-3i\")", -3.0);
}
#[test]
fn imabs_pythagorean() {
    n("=IMABS(\"3+4i\")", 5.0);
}
#[test]
fn imargument_first_quad() {
    r("=IMARGUMENT(\"1+i\")", std::f64::consts::FRAC_PI_4, 1e-12);
}
#[test]
fn imargument_zero_div0() {
    er("=IMARGUMENT(\"0\")", FormulaError::DivByZero);
}
#[test]
fn imconjugate_flip() {
    t("=IMCONJUGATE(\"4-5j\")", "4+5j");
}
#[test]
fn imsum_real() {
    n("=IMREAL(IMSUM(\"1+2i\",\"3+4i\"))", 4.0);
}
#[test]
fn imsub_imag() {
    n("=IMAGINARY(IMSUB(\"5+6i\",\"2+1i\"))", 5.0);
}
#[test]
fn improduct_i_sq() {
    n("=IMREAL(IMPRODUCT(\"i\",\"i\"))", -1.0);
}
#[test]
fn imdiv_unit() {
    n(
        "=IMABS(IMDIV(\"3+4i\",\"1+i\"))",
        5.0 / std::f64::consts::SQRT_2,
    );
}
#[test]
fn imdiv_zero_num() {
    er("=IMDIV(\"1+i\",\"0\")", FormulaError::Num);
}
#[test]
fn impower_de_moivre() {
    r("=IMABS(IMPOWER(\"1+i\",4))", 4.0, 1e-12);
}
#[test]
fn imsqrt_sq_real() {
    r("=IMREAL(IMPOWER(IMSQRT(\"3+4i\"),2))", 3.0, 1e-11);
}
#[test]
fn imexp_euler_real() {
    r("=IMREAL(IMEXP(\"0+3.141592653589793i\"))", -1.0, 1e-12);
}
#[test]
fn imln_exp_roundtrip() {
    r("=IMREAL(IMLN(IMEXP(\"2+i\")))", 2.0, 1e-12);
}
#[test]
fn imlog10_100() {
    r("=IMREAL(IMLOG10(\"100\"))", 2.0, 1e-12);
}
#[test]
fn imlog2_8() {
    r("=IMREAL(IMLOG2(\"8\"))", 3.0, 1e-12);
}
#[test]
fn imsin_cos_pythagorean() {
    r(
        "=IMREAL(IMSUM(IMPOWER(IMSIN(\"1+i\"),2),IMPOWER(IMCOS(\"1+i\"),2)))",
        1.0,
        1e-11,
    );
}
#[test]
fn imtan_ratio() {
    r(
        "=IMABS(IMSUB(IMTAN(\"1+0.5i\"),IMDIV(IMSIN(\"1+0.5i\"),IMCOS(\"1+0.5i\"))))",
        0.0,
        1e-11,
    );
}
#[test]
fn imsec_reciprocity() {
    r(
        "=IMABS(IMSUB(IMSEC(\"1+i\"),IMDIV(\"1\",IMCOS(\"1+i\"))))",
        0.0,
        1e-11,
    );
}
#[test]
fn imcsc_reciprocity() {
    r(
        "=IMABS(IMSUB(IMCSC(\"1+i\"),IMDIV(\"1\",IMSIN(\"1+i\"))))",
        0.0,
        1e-11,
    );
}
#[test]
fn imcot_reciprocity() {
    r(
        "=IMABS(IMSUB(IMCOT(\"1+i\"),IMDIV(IMCOS(\"1+i\"),IMSIN(\"1+i\"))))",
        0.0,
        1e-11,
    );
}
#[test]
fn imcosh_sinh_identity() {
    r(
        "=IMREAL(IMSUB(IMPOWER(IMCOSH(\"1+i\"),2),IMPOWER(IMSINH(\"1+i\"),2)))",
        1.0,
        1e-11,
    );
}
#[test]
fn imsech_reciprocity() {
    r(
        "=IMABS(IMSUB(IMSECH(\"1+i\"),IMDIV(\"1\",IMCOSH(\"1+i\"))))",
        0.0,
        1e-11,
    );
}
#[test]
fn imcsch_reciprocity() {
    r(
        "=IMABS(IMSUB(IMCSCH(\"1+i\"),IMDIV(\"1\",IMSINH(\"1+i\"))))",
        0.0,
        1e-11,
    );
}

#[test]
fn convert_km_to_m() {
    r("=CONVERT(3.5,\"km\",\"m\")", 3500.0, 1e-12);
}
#[test]
fn convert_mi_to_m() {
    r("=CONVERT(1,\"mi\",\"m\")", 1609.344, 1e-12);
}
#[test]
fn convert_c_to_f() {
    r("=CONVERT(100,\"C\",\"F\")", 212.0, 1e-12);
}
#[test]
fn convert_f_to_k() {
    r("=CONVERT(32,\"F\",\"K\")", 273.15, 1e-12);
}
#[test]
fn convert_rank_to_k() {
    r("=CONVERT(491.67,\"Rank\",\"K\")", 273.15, 1e-9);
}
#[test]
fn convert_reau_to_c() {
    r("=CONVERT(80,\"Reau\",\"C\")", 100.0, 1e-12);
}
#[test]
fn convert_kibibyte_to_byte() {
    r("=CONVERT(2,\"kibyte\",\"byte\")", 2048.0, 1e-12);
}
#[test]
fn convert_gibit_to_mibyte() {
    r("=CONVERT(1,\"Gibit\",\"Mibyte\")", 128.0, 1e-12);
}
#[test]
fn convert_kg_to_g() {
    r("=CONVERT(2,\"kg\",\"g\")", 2000.0, 1e-12);
}
#[test]
fn convert_atm_to_pa() {
    r("=CONVERT(1,\"atm\",\"Pa\")", 101325.0, 1e-12);
}
#[test]
fn convert_psi_to_pa() {
    r("=CONVERT(1,\"psi\",\"Pa\")", 6894.757293168361, 1e-9);
}
#[test]
fn convert_torr_to_atm() {
    r("=CONVERT(760,\"Torr\",\"atm\")", 1.0, 1e-12);
}
#[test]
fn convert_n_to_dyn() {
    r("=CONVERT(1,\"N\",\"dyn\")", 100000.0, 1e-12);
}
#[test]
fn convert_kwh_to_mj() {
    r("=CONVERT(1,\"kWh\",\"MJ\")", 3.6, 1e-12);
}
#[test]
fn convert_ha_to_m2() {
    r("=CONVERT(2,\"ha\",\"m2\")", 20000.0, 1e-12);
}
#[test]
fn convert_mps_to_kmh() {
    r("=CONVERT(10,\"m/s\",\"km/h\")", 36.0, 1e-12);
}
#[test]
fn convert_kn_to_mps() {
    r("=CONVERT(1,\"kn\",\"m/s\")", 1852.0 / 3600.0, 1e-12);
}
#[test]
fn convert_l_to_ml() {
    r("=CONVERT(1.5,\"l\",\"ml\")", 1500.0, 1e-12);
}
#[test]
fn convert_t_to_ga() {
    r("=CONVERT(1,\"T\",\"ga\")", 10000.0, 1e-12);
}
#[test]
fn convert_incompatible_units_na() {
    er("=CONVERT(1,\"m\",\"g\")", FormulaError::Na);
}
#[test]
fn convert_prefix_on_kg_na() {
    er("=CONVERT(1,\"kkg\",\"g\")", FormulaError::Na);
}
#[test]
fn convert_prefix_on_celsius_na() {
    er("=CONVERT(10,\"kC\",\"F\")", FormulaError::Na);
}
#[test]
fn convert_iec_prefix_on_meter_na() {
    er("=CONVERT(1,\"kim\",\"m\")", FormulaError::Na);
}
