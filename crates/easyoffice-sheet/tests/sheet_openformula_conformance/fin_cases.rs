//! Focused OASIS OpenFormula 1.3 & SIA financial conformance cases (`115` tests).

use super::{assert_err, assert_num, assert_rel};
use easyoffice_sheet::{FormulaError, SheetEngine};

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-10);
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
fn pv_zero_rate() {
    r("=PV(0,12,-100)", 1200.0, 1e-12);
}
#[test]
fn pv_ordinary_annuity() {
    r(
        "=PV(0.05/12,12,-100,0,0)",
        100.0 * (1.0 - (1.0 + 0.05 / 12.0_f64).powi(-12)) / (0.05 / 12.0),
        1e-12,
    );
}
#[test]
fn pv_annuity_due() {
    r(
        "=PV(0.05/12,12,-100,0,1)",
        100.0 * (1.0 - (1.0 + 0.05 / 12.0_f64).powi(-12)) / (0.05 / 12.0) * (1.0 + 0.05 / 12.0),
        1e-12,
    );
}
#[test]
fn fv_zero_rate() {
    r("=FV(0,10,-250,-1000)", 3500.0, 1e-12);
}
#[test]
fn fv_compound() {
    r("=FV(0.06,5,0,-1000)", 1000.0 * 1.06_f64.powi(5), 1e-12);
}
#[test]
fn pmt_zero_rate() {
    r("=PMT(0,10,1000)", -100.0, 1e-12);
}
#[test]
fn pmt_pv_roundtrip() {
    r("=PV(0.005,36,PMT(0.005,36,12000))", 12000.0, 1e-9);
}
#[test]
fn ipmt_plus_ppmt_equals_pmt_p1() {
    r(
        "=IPMT(0.005,1,24,10000)+PPMT(0.005,1,24,10000)-PMT(0.005,24,10000)",
        0.0,
        1e-12,
    );
}
#[test]
fn ipmt_plus_ppmt_equals_pmt_p12() {
    r(
        "=IPMT(0.005,12,24,10000)+PPMT(0.005,12,24,10000)-PMT(0.005,24,10000)",
        0.0,
        1e-12,
    );
}
#[test]
fn ipmt_due_period1_is_zero() {
    r("=IPMT(0.08,1,5,1000,0,1)", 0.0, 1e-12);
}
#[test]
fn ipmt_period_out_of_range() {
    er("=IPMT(0.05,0,12,1000)", FormulaError::Num);
}
#[test]
fn ppmt_period_gt_nper() {
    er("=PPMT(0.05,13,12,1000)", FormulaError::Num);
}
#[test]
fn nper_zero_rate() {
    r("=NPER(0,-200,1000)", 5.0, 1e-12);
}
#[test]
fn nper_roundtrip() {
    r("=NPER(0.01,PMT(0.01,24,5000),5000)", 24.0, 1e-10);
}
#[test]
fn nper_zero_pmt_div0() {
    er("=NPER(0,0,1000)", FormulaError::DivByZero);
}
#[test]
fn rate_roundtrip() {
    r("=RATE(24,PMT(0.0075,24,10000),10000)", 0.0075, 1e-9);
}
#[test]
fn rate_fv_only() {
    r("=RATE(5,0,-1000,1000*1.08^5)", 0.08, 1e-9);
}
#[test]
fn rate_invalid_guess_zero_pmt_num() {
    er("=RATE(10,-100,1000,0,0,-2)", FormulaError::Num);
}

#[test]
fn cumipmt_total_matches_interest() {
    r(
        "=CUMIPMT(0.005,12,12000,1,12,0)-(12000+12*PMT(0.005,12,12000))",
        0.0,
        1e-9,
    );
}
#[test]
fn cumprinc_full_amortization() {
    r("=CUMPRINC(0.005,12,12000,1,12,0)", -12000.0, 1e-9);
}
#[test]
fn cumipmt_bad_type_num() {
    er("=CUMIPMT(0.05,12,1000,1,12,2)", FormulaError::Num);
}
#[test]
fn cumprinc_start_gt_end_num() {
    er("=CUMPRINC(0.05,12,1000,6,3,0)", FormulaError::Num);
}
#[test]
fn ispmt_period1() {
    n("=ISPMT(0.1,1,4,4000)", -300.0);
}
#[test]
fn ispmt_final_period() {
    n("=ISPMT(0.1,4,4,4000)", 0.0);
}
#[test]
fn effect_nominal_roundtrip() {
    r("=NOMINAL(EFFECT(0.12,12),12)", 0.12, 1e-12);
}
#[test]
fn effect_continuous_bound() {
    r("=EFFECT(0.08,4)", (1.0 + 0.02_f64).powi(4) - 1.0, 1e-12);
}
#[test]
fn effect_bad_npery_num() {
    er("=EFFECT(0.08,0)", FormulaError::Num);
}
#[test]
fn nominal_nonpositive_rate() {
    er("=NOMINAL(0,4)", FormulaError::Num);
}
#[test]
fn pduration_doubling() {
    r(
        "=PDURATION(0.05,100,200)",
        2.0_f64.ln() / 1.05_f64.ln(),
        1e-12,
    );
}
#[test]
fn pduration_nonpositive_num() {
    er("=PDURATION(0,100,200)", FormulaError::Num);
}
#[test]
fn rri_roundtrip() {
    r("=FV(RRI(5,100,161.051),5,0,-100)", 161.051, 1e-10);
}
#[test]
fn rri_nonpositive_nper() {
    er("=RRI(0,100,200)", FormulaError::Num);
}
#[test]
fn fvschedule_compound() {
    r(
        "=FVSCHEDULE(1000,{0.05,0.1,-0.02})",
        1000.0 * 1.05 * 1.1 * 0.98,
        1e-11,
    );
}
#[test]
fn dollarde_eighths() {
    r("=DOLLARDE(1.3,8)", 1.375, 1e-12);
}
#[test]
fn dollarfr_roundtrip() {
    r("=DOLLARFR(DOLLARDE(2.05,16),16)", 2.05, 1e-12);
}
#[test]
fn dollarde_frac_lt_one() {
    er("=DOLLARDE(1.05,0.5)", FormulaError::DivByZero);
}

#[test]
fn npv_exact_formula() {
    r("=NPV(0.1,110,121)", 200.0, 1e-12);
}
#[test]
fn irr_two_flow() {
    r("=IRR({-100,125})", 0.25, 1e-10);
}
#[test]
fn irr_all_positive_num() {
    er("=IRR({100,200,300})", FormulaError::Num);
}
#[test]
fn mirr_positive_mix() {
    r(
        "=MIRR({-1000,300,500,500},0.08,0.1)",
        ((300.0 * 1.21 + 500.0 * 1.1 + 500.0) / 1000.0_f64).powf(1.0 / 3.0) - 1.0,
        1e-12,
    );
}
#[test]
fn mirr_same_sign_div0() {
    er("=MIRR({100,200},0.05,0.08)", FormulaError::DivByZero);
}
#[test]
fn xnpv_annual() {
    r(
        "=XNPV(0.1,{-1000,1100},HSTACK(DATE(2024,1,1),DATE(2025,1,1)))",
        1100.0 / 1.1_f64.powf(366.0 / 365.0) - 1000.0,
        1e-9,
    );
}
#[test]
fn xirr_roundtrip() {
    r("=XNPV(XIRR({-1000,500,650},HSTACK(DATE(2024,1,1),DATE(2024,7,1),DATE(2025,1,1))),{-1000,500,650},HSTACK(DATE(2024,1,1),DATE(2024,7,1),DATE(2025,1,1)))", 0.0, 1e-8);
}
#[test]
fn xirr_mismatched_lengths() {
    er("=XIRR({-100,200},DATE(2024,1,1))", FormulaError::Value);
}

#[test]
fn sln_basic() {
    n("=SLN(5000,500,9)", 500.0);
}
#[test]
fn sln_zero_life_div0() {
    er("=SLN(5000,500,0)", FormulaError::DivByZero);
}
#[test]
fn syd_year1() {
    n("=SYD(10000,1000,4,1)", 3600.0);
}
#[test]
fn syd_year4() {
    n("=SYD(10000,1000,4,4)", 900.0);
}
#[test]
fn syd_period_gt_life() {
    er("=SYD(10000,1000,4,5)", FormulaError::Num);
}
#[test]
fn db_partial_year1() {
    r("=DB(10000,1000,5,1,6)", 10000.0 * 0.369 * 0.5, 1e-9);
}
#[test]
fn db_stub_year6() {
    r("=DB(10000,1000,5,6,6)", 238.52712458788187, 1e-9);
}
#[test]
fn db_month_gt12_num() {
    er("=DB(10000,1000,5,1,13)", FormulaError::Num);
}
#[test]
fn ddb_factor2_p1() {
    n("=DDB(10000,1000,5,1)", 4000.0);
}
#[test]
fn ddb_caps_at_salvage() {
    n("=DDB(10000,8000,5,1)", 2000.0);
}
#[test]
fn ddb_zero_factor_num() {
    er("=DDB(10000,1000,5,1,0)", FormulaError::Num);
}
#[test]
fn vdb_full_life_equals_net() {
    r("=VDB(12000,2000,5,0,5)", 10000.0, 1e-9);
}
#[test]
fn vdb_no_switch_pure_ddb() {
    r("=VDB(10000,1000,5,3,4,2,TRUE)", 864.0, 1e-9);
}
#[test]
fn vdb_start_gt_end_num() {
    er("=VDB(10000,1000,5,3,2)", FormulaError::Num);
}
#[test]
fn amorlinc_prorated_p0() {
    r(
        "=AMORLINC(2400,DATE(2024,7,1),DATE(2024,12,31),300,0,0.15,1)",
        180.0,
        1.0,
    );
}
#[test]
fn amorlinc_p1_full() {
    r(
        "=AMORLINC(2400,DATE(2024,1,1),DATE(2024,12,31),300,1,0.15,1)",
        360.0,
        1.0,
    );
}
#[test]
fn amordegrc_coeff_25_p0() {
    n(
        "=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),300,0,0.15,1)",
        330.0,
    );
}
#[test]
fn amordegrc_coeff_25_p1() {
    n(
        "=AMORDEGRC(2400,DATE(2024,8,19),DATE(2024,12,31),300,1,0.15,1)",
        776.0,
    );
}
#[test]
fn amordegrc_coeff_15_short_life() {
    n(
        "=AMORDEGRC(1000,DATE(2024,1,1),DATE(2024,12,31),100,1,0.25,0)",
        234.0,
    );
}
#[test]
fn amordegrc_salvage_gt_cost_num() {
    er(
        "=AMORDEGRC(100,DATE(2024,1,1),DATE(2024,12,31),200,0,0.2,1)",
        FormulaError::Num,
    );
}

#[test]
fn coupnum_semi() {
    n("=COUPNUM(DATE(2024,1,15),DATE(2026,7,1),2,0)", 5.0);
}
#[test]
fn coupnum_annual() {
    n("=COUPNUM(DATE(2024,3,1),DATE(2027,3,1),1,1)", 3.0);
}
#[test]
fn coupnum_quarterly() {
    n("=COUPNUM(DATE(2024,1,1),DATE(2025,1,1),4,0)", 4.0);
}
#[test]
fn couppcd_semi() {
    n("=COUPPCD(DATE(2024,4,15),DATE(2026,7,1),2,0)", 45292.0);
}
#[test]
fn coupncd_semi() {
    n("=COUPNCD(DATE(2024,4,15),DATE(2026,7,1),2,0)", 45474.0);
}
#[test]
fn coupdaybs_30_360() {
    n("=COUPDAYBS(DATE(2024,4,1),DATE(2026,7,1),2,0)", 90.0);
}
#[test]
fn coupdaysnc_30_360() {
    n("=COUPDAYSNC(DATE(2024,4,1),DATE(2026,7,1),2,0)", 90.0);
}
#[test]
fn coupdays_30_360_semi() {
    n("=COUPDAYS(DATE(2024,4,1),DATE(2026,7,1),2,0)", 180.0);
}
#[test]
fn coupdays_act_365_semi() {
    n("=COUPDAYS(DATE(2024,4,1),DATE(2026,7,1),2,3)", 182.5);
}
#[test]
fn coup_sum_invariant_act_act() {
    r("=COUPDAYBS(DATE(2024,4,1),DATE(2026,7,1),2,1)+COUPDAYSNC(DATE(2024,4,1),DATE(2026,7,1),2,1)-COUPDAYS(DATE(2024,4,1),DATE(2026,7,1),2,1)", 0.0, 1e-12);
}
#[test]
fn coup_bad_freq_num() {
    er(
        "=COUPNUM(DATE(2024,1,1),DATE(2026,1,1),3,0)",
        FormulaError::Num,
    );
}
#[test]
fn coup_settl_ge_mat_num() {
    er(
        "=COUPNUM(DATE(2026,1,1),DATE(2026,1,1),2,0)",
        FormulaError::Num,
    );
}

#[test]
fn disc_roundtrip_pricedisc() {
    r("=DISC(DATE(2024,1,1),DATE(2024,7,1),PRICEDISC(DATE(2024,1,1),DATE(2024,7,1),0.05,100,2),100,2)", 0.05, 1e-12);
}
#[test]
fn yielddisc_roundtrip() {
    r("=YIELDDISC(DATE(2024,1,1),DATE(2024,7,1),PRICEDISC(DATE(2024,1,1),DATE(2024,7,1),0.06,100,0),100,0)", 0.06 / (1.0 - 0.06 * 0.5), 1e-12);
}
#[test]
fn received_formula() {
    r(
        "=RECEIVED(DATE(2024,1,1),DATE(2024,7,1),1000,0.05,2)",
        1000.0 / (1.0 - 0.05 * 182.0 / 360.0),
        1e-9,
    );
}
#[test]
fn intrate_roundtrip() {
    r(
        "=INTRATE(DATE(2024,1,1),DATE(2024,7,1),1000,1000*(1+0.08*(182/360)),2)",
        0.08,
        1e-12,
    );
}
#[test]
fn pricemat_yieldmat_b0() {
    r("=YIELDMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,PRICEMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,0.07,0),0)", 0.07, 1e-9);
}
#[test]
fn pricemat_yieldmat_b3() {
    r("=YIELDMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,PRICEMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,0.07,3),3)", 0.07, 1e-9);
}
#[test]
fn accrint_issue_flag_false() {
    r(
        "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2024,4,1),0.06,1000,2,0,FALSE)",
        15.0,
        1e-12,
    );
}
#[test]
fn accrintm_b4() {
    r(
        "=ACCRINTM(DATE(2024,1,1),DATE(2024,7,1),0.08,1000,4)",
        40.0,
        1e-12,
    );
}
#[test]
fn tbillprice_90d() {
    r(
        "=TBILLPRICE(DATE(2024,1,2),DATE(2024,4,1),0.04)",
        99.0,
        1e-12,
    );
}
#[test]
fn tbillyield_roundtrip() {
    r(
        "=TBILLYIELD(DATE(2024,1,2),DATE(2024,4,1),99)",
        (1.0 / 99.0) * (360.0 / 90.0),
        1e-12,
    );
}
#[test]
fn tbilleq_gt_182_days() {
    let t = 244.0_f64 / 365.0;
    let p = 1.0 - 0.05 * 244.0 / 360.0;
    let exp =
        (-2.0 * t + 2.0 * (t * t - (2.0 * t - 1.0) * (1.0 - 1.0 / p)).sqrt()) / (2.0 * t - 1.0);
    r("=TBILLEQ(DATE(2024,1,1),DATE(2024,9,1),0.05)", exp, 1e-12);
}
#[test]
fn tbill_gt_1yr_num() {
    er(
        "=TBILLPRICE(DATE(2024,1,1),DATE(2025,2,1),0.05)",
        FormulaError::Num,
    );
}
#[test]
fn price_at_par_when_rate_eq_yield() {
    r(
        "=PRICE(DATE(2024,1,1),DATE(2029,1,1),0.06,0.06,100,2,0)",
        100.0,
        1e-9,
    );
}
#[test]
fn yield_at_par_roundtrip() {
    r(
        "=YIELD(DATE(2024,1,1),DATE(2029,1,1),0.06,100,100,2,0)",
        0.06,
        1e-9,
    );
}
#[test]
fn price_yield_b1_roundtrip() {
    r("=YIELD(DATE(2024,3,15),DATE(2030,1,1),0.05,PRICE(DATE(2024,3,15),DATE(2030,1,1),0.05,0.075,100,2,1),100,2,1)", 0.075, 1e-8);
}
#[test]
fn price_yield_b4_roundtrip() {
    r("=YIELD(DATE(2024,3,15),DATE(2030,1,1),0.05,PRICE(DATE(2024,3,15),DATE(2030,1,1),0.05,0.042,100,1,4),100,1,4)", 0.042, 1e-8);
}
#[test]
fn mduration_identity() {
    r("=MDURATION(DATE(2024,1,1),DATE(2030,1,1),0.06,0.05,2,0)-DURATION(DATE(2024,1,1),DATE(2030,1,1),0.06,0.05,2,0)/(1+0.05/2)", 0.0, 1e-12);
}
#[test]
fn duration_zero_coupon_equals_maturity() {
    r(
        "=DURATION(DATE(2024,1,1),DATE(2029,1,1),0,0.05,2,0)",
        5.0,
        1e-9,
    );
}
#[test]
fn oddf_b4_roundtrip() {
    r("=ODDFYIELD(DATE(2024,2,1),DATE(2029,10,1),DATE(2024,1,1),DATE(2024,10,1),0.05,ODDFPRICE(DATE(2024,2,1),DATE(2029,10,1),DATE(2024,1,1),DATE(2024,10,1),0.05,0.065,100,2,4),100,2,4)", 0.065, 1e-6);
}
#[test]
fn oddl_b0_roundtrip() {
    r("=ODDLYIELD(DATE(2024,1,1),DATE(2026,4,15),DATE(2023,10,1),0.05,ODDLPRICE(DATE(2024,1,1),DATE(2026,4,15),DATE(2023,10,1),0.05,0.06,100,2,0),100,2,0)", 0.06, 1e-6);
}
#[test]
fn oddl_b1_roundtrip() {
    r("=ODDLYIELD(DATE(2024,1,1),DATE(2026,4,15),DATE(2023,10,1),0.05,ODDLPRICE(DATE(2024,1,1),DATE(2026,4,15),DATE(2023,10,1),0.05,0.075,100,2,1),100,2,1)", 0.075, 1e-6);
}
#[test]
fn price_neg_price_yield_domain() {
    er(
        "=YIELD(DATE(2024,1,1),DATE(2029,1,1),0.06,0,100,2,0)",
        FormulaError::Num,
    );
}
#[test]
fn duration_bad_basis_num() {
    er(
        "=DURATION(DATE(2024,1,1),DATE(2029,1,1),0.06,0.05,2,5)",
        FormulaError::Num,
    );
}
#[test]
fn oddfprice_bad_order_num() {
    er("=ODDFPRICE(DATE(2024,1,1),DATE(2029,10,1),DATE(2024,2,1),DATE(2024,10,1),0.05,0.06,100,2,0)", FormulaError::Num);
}
#[test]
fn oddlprice_settl_before_last_num() {
    er(
        "=ODDLPRICE(DATE(2023,9,1),DATE(2026,4,15),DATE(2023,10,1),0.05,0.06,100,2,0)",
        FormulaError::Num,
    );
}
