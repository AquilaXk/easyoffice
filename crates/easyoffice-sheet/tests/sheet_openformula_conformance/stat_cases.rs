//! Focused OASIS OpenFormula 1.3 & NIST statistical, distribution, regression, hypothesis test,
//! and database function conformance cases (`150` tests).

use super::{assert_err, assert_num, assert_rel};
use easyoffice_sheet::{FormulaError, SheetEngine};

fn r(formula: &str, expected: f64, tol: f64) {
    let mut eng = SheetEngine::new("S");
    assert_rel(&mut eng, formula, expected, tol);
}

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-12);
}

fn er(formula: &str, err: FormulaError) {
    let mut eng = SheetEngine::new("S");
    assert_err(&mut eng, formula, err);
}

fn seed_db(eng: &mut SheetEngine) {
    let rows = [
        ("Tree", "Height", "Yield"),
        ("Oak", "12", "10"),
        ("Pine", "18", "20"),
        ("Oak", "16", "30"),
        ("Maple", "9", "40"),
    ];
    for (rn_idx, &(a, b, c)) in rows.iter().enumerate() {
        let rn = rn_idx + 1;
        eng.set_cell(&format!("A{rn}"), a).unwrap();
        eng.set_cell(&format!("B{rn}"), b).unwrap();
        eng.set_cell(&format!("C{rn}"), c).unwrap();
    }
    eng.set_cell("E1", "Tree").unwrap();
    eng.set_cell("E2", "Oak").unwrap();
}

#[test]
fn average_basic() {
    n("=AVERAGE(2,4,6,8)", 5.0);
}
#[test]
fn averagea_bool_and_text() {
    n("=AVERAGEA(10,TRUE,\"ignored\")", 11.0 / 3.0);
}
#[test]
fn avedev_basic() {
    n("=AVEDEV(2,4,6,8)", 2.0);
}
#[test]
fn devsq_basic() {
    n("=DEVSQ(2,4,6,8)", 20.0);
}
#[test]
fn geomean_basic() {
    r("=GEOMEAN(4,16)", 8.0, 1e-12);
}
#[test]
fn geomean_zero_num() {
    er("=GEOMEAN(0,4)", FormulaError::Num);
}
#[test]
fn harmean_basic() {
    r("=HARMEAN(2,6)", 3.0, 1e-12);
}
#[test]
fn harmean_nonpositive_num() {
    er("=HARMEAN(2,-1)", FormulaError::Num);
}
#[test]
fn median_odd() {
    n("=MEDIAN(9,1,5)", 5.0);
}
#[test]
fn median_even() {
    n("=MEDIAN(1,3,7,9)", 5.0);
}
#[test]
fn mode_sngl_dup() {
    n("=MODE.SNGL(4,1,4,2,4,3)", 4.0);
}
#[test]
fn mode_sngl_all_unique_na() {
    er("=MODE.SNGL(1,2,3,4)", FormulaError::Na);
}
#[test]
fn mode_mult_first() {
    n("=INDEX(MODE.MULT({1,1,2,2,3}),1,1)", 1.0);
}
#[test]
fn mode_mult_second() {
    n("=INDEX(MODE.MULT({1,1,2,2,3}),2,1)", 2.0);
}
#[test]
fn var_s_high_offset() {
    r("=VAR.S(1000000001,1000000003,1000000005)", 4.0, 1e-12);
}
#[test]
fn var_p_high_offset() {
    r("=VAR.P(1000000001,1000000003,1000000005)", 8.0 / 3.0, 1e-12);
}
#[test]
fn stdev_s_high_offset() {
    r("=STDEV.S(1000000001,1000000005)", (8.0_f64).sqrt(), 1e-12);
}
#[test]
fn stdev_p_basic() {
    r("=STDEV.P(2,4,6,8)", (5.0_f64).sqrt(), 1e-12);
}
#[test]
fn vara_mixed() {
    r("=VARA(0,1,3)", 7.0 / 3.0, 1e-12);
}
#[test]
fn varpa_mixed() {
    r("=VARPA(0,1,3)", 14.0 / 9.0, 1e-12);
}
#[test]
fn stdeva_mixed() {
    r("=STDEVA(0,1,3)", (7.0 / 3.0_f64).sqrt(), 1e-12);
}
#[test]
fn stdevpa_mixed() {
    r("=STDEVPA(0,1,3)", (14.0 / 9.0_f64).sqrt(), 1e-12);
}
#[test]
fn skew_symmetric_zero() {
    n("=SKEW(1,2,3,4,5)", 0.0);
}
#[test]
fn skew_p_symmetric_zero() {
    n("=SKEW.P(1,2,3,4,5)", 0.0);
}
#[test]
fn skew_too_few_div0() {
    er("=SKEW(1,2)", FormulaError::DivByZero);
}
#[test]
fn kurt_uniform_five() {
    r("=KURT(1,2,3,4,5)", -1.2, 1e-12);
}
#[test]
fn kurt_too_few_div0() {
    er("=KURT(1,2,3)", FormulaError::DivByZero);
}
#[test]
fn trimmean_50pct() {
    n("=TRIMMEAN({1,2,3,100},0.5)", 2.5);
}
#[test]
fn trimmean_pct_one_num() {
    er("=TRIMMEAN({1,2,3},1)", FormulaError::Num);
}

#[test]
fn large_second() {
    n("=LARGE({10,40,20,30},2)", 30.0);
}
#[test]
fn large_oob_num() {
    er("=LARGE({10,20},3)", FormulaError::Num);
}
#[test]
fn small_second() {
    n("=SMALL({10,40,20,30},2)", 20.0);
}
#[test]
fn percentile_inc_q1() {
    n("=PERCENTILE.INC({10,20,30,40},0.25)", 17.5);
}
#[test]
fn percentile_exc_half() {
    n("=PERCENTILE.EXC({10,20,30},0.5)", 20.0);
}
#[test]
fn percentile_exc_boundary_num() {
    er("=PERCENTILE.EXC({10,20,30,40},0.1)", FormulaError::Num);
}
#[test]
fn quartile_inc_median() {
    n("=QUARTILE.INC({10,20,30,40},2)", 25.0);
}
#[test]
fn quartile_exc_q3() {
    n("=QUARTILE.EXC({10,20,30},3)", 30.0);
}
#[test]
fn percentrank_inc_exact() {
    n("=PERCENTRANK.INC({10,20,30,40,50},30)", 0.5);
}
#[test]
fn percentrank_exc_exact() {
    n("=PERCENTRANK.EXC({10,20,30},20)", 0.5);
}
#[test]
fn rank_eq_tie() {
    n("=RANK.EQ(20,{30,20,20,10})", 2.0);
}
#[test]
fn rank_avg_tie() {
    n("=RANK.AVG(20,{30,20,20,10})", 2.5);
}
#[test]
fn rank_missing_na() {
    er("=RANK.EQ(99,{10,20})", FormulaError::Na);
}
#[test]
fn permut_5_2() {
    n("=PERMUT(5,2)", 20.0);
}
#[test]
fn permutationa_3_2() {
    n("=PERMUTATIONA(3,2)", 9.0);
}
#[test]
fn permut_k_gt_n_num() {
    er("=PERMUT(3,4)", FormulaError::Num);
}
#[test]
fn standardize_val() {
    n("=STANDARDIZE(12,10,2)", 1.0);
}
#[test]
fn standardize_zero_sd_num() {
    er("=STANDARDIZE(12,10,0)", FormulaError::Num);
}

#[test]
fn norm_s_dist_zero() {
    r("=NORM.S.DIST(0,TRUE)", 0.5, 1e-14);
}
#[test]
fn norm_s_pdf_zero() {
    r(
        "=NORM.S.DIST(0,FALSE)",
        1.0 / (2.0 * std::f64::consts::PI).sqrt(),
        1e-13,
    );
}
#[test]
fn norm_s_inv_975() {
    r("=NORM.S.INV(0.975)", 1.959963984540054, 1e-8);
}
#[test]
fn norm_dist_inv_roundtrip() {
    r("=NORM.INV(NORM.DIST(14.2,10,2.5,TRUE),10,2.5)", 14.2, 1e-8);
}
#[test]
fn norm_inv_zero_num() {
    er("=NORM.S.INV(0)", FormulaError::Num);
}
#[test]
fn phi_zero() {
    r("=PHI(0)", 1.0 / (2.0 * std::f64::consts::PI).sqrt(), 1e-13);
}
#[test]
fn gauss_zero() {
    r("=GAUSS(0)", 0.0, 1e-14);
}
#[test]
fn gauss_positive() {
    r("=GAUSS(1.96)+0.5-NORM.S.DIST(1.96,TRUE)", 0.0, 1e-13);
}
#[test]
fn t_dist_center() {
    r("=T.DIST(0,10,TRUE)", 0.5, 1e-14);
}
#[test]
fn t_dist_2t_roundtrip() {
    r(
        "=T.INV.2T(T.DIST.2T(2.22813885196,10),10)",
        2.22813885196,
        1e-7,
    );
}
#[test]
fn t_dist_rt_symmetry() {
    r("=T.DIST.RT(2,5)+T.DIST(2,5,TRUE)", 1.0, 1e-12);
}
#[test]
fn tdist_legacy_two_tail() {
    r("=TDIST(2.5,8,2)-T.DIST.2T(2.5,8)", 0.0, 1e-12);
}
#[test]
fn tinv_legacy_roundtrip() {
    r("=T.DIST.2T(TINV(0.05,12),12)", 0.05, 1e-8);
}
#[test]
fn t_dist_zero_df_num() {
    er("=T.DIST(1,0,TRUE)", FormulaError::Num);
}
#[test]
fn f_dist_inv_roundtrip() {
    r("=F.INV(F.DIST(3.2,4,9,TRUE),4,9)", 3.2, 1e-7);
}
#[test]
fn f_dist_rt_inv_rt() {
    r("=F.DIST.RT(F.INV.RT(0.05,5,10),5,10)", 0.05, 1e-7);
}
#[test]
fn fdist_legacy_match() {
    r("=FDIST(2.5,4,8)-F.DIST.RT(2.5,4,8)", 0.0, 1e-12);
}
#[test]
fn finv_legacy_match() {
    r("=FINV(0.05,4,8)-F.INV.RT(0.05,4,8)", 0.0, 1e-10);
}
#[test]
fn f_dist_neg_x_num() {
    er("=F.DIST(-1,4,8,TRUE)", FormulaError::Num);
}
#[test]
fn chisq_cdf_inv_roundtrip() {
    r("=CHISQ.INV(CHISQ.DIST(7.5,5,TRUE),5)", 7.5, 1e-8);
}
#[test]
fn chisq_rt_complement() {
    r("=CHISQ.DIST(6,4,TRUE)+CHISQ.DIST.RT(6,4)", 1.0, 1e-12);
}
#[test]
fn chisq_inv_rt_match() {
    r("=CHISQ.DIST.RT(CHISQ.INV.RT(0.01,6),6)", 0.01, 1e-8);
}
#[test]
fn chidist_legacy() {
    r("=CHIDIST(9.4877,4)-CHISQ.DIST.RT(9.4877,4)", 0.0, 1e-12);
}
#[test]
fn chiinv_legacy() {
    r("=CHIINV(0.05,4)-CHISQ.INV.RT(0.05,4)", 0.0, 1e-10);
}
#[test]
fn gamma_half_is_sqrt_pi() {
    r("=GAMMA(0.5)", std::f64::consts::PI.sqrt(), 1e-12);
}
#[test]
fn gamma_five_is_24() {
    r("=GAMMA(5)", 24.0, 1e-12);
}
#[test]
fn gammaln_six_is_ln120() {
    r("=GAMMALN(6)", 120.0_f64.ln(), 1e-12);
}
#[test]
fn gammaln_precise_half() {
    r(
        "=GAMMALN.PRECISE(0.5)",
        0.5 * std::f64::consts::PI.ln(),
        1e-12,
    );
}
#[test]
fn gamma_zero_num() {
    er("=GAMMA(0)", FormulaError::Num);
}
#[test]
fn gamma_negative_int_num() {
    er("=GAMMA(-3)", FormulaError::Num);
}
#[test]
fn gamma_dist_inv_roundtrip() {
    r("=GAMMA.INV(GAMMA.DIST(4.5,3,2,TRUE),3,2)", 4.5, 1e-8);
}
#[test]
fn beta_dist_inv_roundtrip() {
    r("=BETA.INV(BETA.DIST(0.4,2,5,TRUE),2,5)", 0.4, 1e-8);
}
#[test]
fn beta_dist_shifted_bounds() {
    r(
        "=BETA.DIST(14,2,3,TRUE,10,20)-BETA.DIST(0.4,2,3,TRUE)",
        0.0,
        1e-12,
    );
}
#[test]
fn betadist_legacy() {
    r("=BETADIST(0.3,2,4)-BETA.DIST(0.3,2,4,TRUE)", 0.0, 1e-12);
}
#[test]
fn betainv_legacy() {
    r("=BETAINV(0.6,2,4)-BETA.INV(0.6,2,4)", 0.0, 1e-10);
}
#[test]
fn weibull_cdf_k1_is_expon() {
    r(
        "=WEIBULL.DIST(2,1,4,TRUE)-EXPON.DIST(2,0.25,TRUE)",
        0.0,
        1e-13,
    );
}
#[test]
fn weibull_legacy() {
    r(
        "=WEIBULL(3,2,5,FALSE)-WEIBULL.DIST(3,2,5,FALSE)",
        0.0,
        1e-13,
    );
}
#[test]
fn expon_cdf_exact() {
    r("=EXPON.DIST(2,0.5,TRUE)", 1.0 - (-1.0_f64).exp(), 1e-13);
}
#[test]
fn expondist_legacy() {
    r("=EXPONDIST(2,0.5,FALSE)", 0.5 * (-1.0_f64).exp(), 1e-13);
}
#[test]
fn lognorm_inv_roundtrip() {
    r("=LOGNORM.INV(LOGNORM.DIST(5,1,0.5,TRUE),1,0.5)", 5.0, 1e-8);
}
#[test]
fn lognormdist_legacy() {
    r(
        "=LOGNORMDIST(4,1,0.5)-LOGNORM.DIST(4,1,0.5,TRUE)",
        0.0,
        1e-12,
    );
}
#[test]
fn loginv_legacy() {
    r("=LOGINV(0.8,1,0.5)-LOGNORM.INV(0.8,1,0.5)", 0.0, 1e-10);
}

#[test]
fn binom_pmf_exact() {
    r(
        "=BINOM.DIST(3,10,0.4,FALSE)",
        120.0 * 0.064 * 0.6_f64.powi(7),
        1e-12,
    );
}
#[test]
fn binom_cdf_sum() {
    r("=BINOM.DIST(2,4,0.5,TRUE)", 11.0 / 16.0, 1e-12);
}
#[test]
fn binom_dist_range_eq_pmf() {
    r(
        "=BINOM.DIST.RANGE(8,0.3,3)-BINOM.DIST(3,8,0.3,FALSE)",
        0.0,
        1e-12,
    );
}
#[test]
fn binom_inv_quantile() {
    n("=BINOM.INV(10,0.5,0.5)", 5.0);
}
#[test]
fn critbinom_matches_inv() {
    n("=CRITBINOM(10,0.5,0.5)", 5.0);
}
#[test]
fn negbinom_pmf() {
    r("=NEGBINOM.DIST(2,3,0.4,FALSE)", 6.0 * 0.064 * 0.36, 1e-12);
}
#[test]
fn negbinom_cdf() {
    r("=NEGBINOM.DIST(1,2,0.5,TRUE)", 0.5, 1e-12);
}
#[test]
fn negbinomdist_legacy() {
    r(
        "=NEGBINOMDIST(2,3,0.4)-NEGBINOM.DIST(2,3,0.4,FALSE)",
        0.0,
        1e-12,
    );
}
#[test]
fn hypergeom_pmf() {
    r(
        "=HYPGEOM.DIST(2,4,6,12,FALSE)",
        (15.0 * 15.0) / 495.0,
        1e-12,
    );
}
#[test]
fn hypergeom_zero_success_pop() {
    r("=HYPGEOM.DIST(0,3,0,10,FALSE)", 1.0, 1e-12);
}
#[test]
fn hypergeom_cdf_full_is_one() {
    r("=HYPGEOM.DIST(4,4,6,12,TRUE)", 1.0, 1e-12);
}
#[test]
fn hypergeom_pop_exceeds_max_num() {
    er("=HYPGEOM.DIST(1,5,5,20000000000,TRUE)", FormulaError::Num);
}
#[test]
fn poisson_pmf() {
    r("=POISSON.DIST(2,3,FALSE)", 4.5 * (-3.0_f64).exp(), 1e-12);
}
#[test]
fn poisson_cdf() {
    r("=POISSON.DIST(1,2,TRUE)", 3.0 * (-2.0_f64).exp(), 1e-12);
}
#[test]
fn poisson_legacy() {
    r("=POISSON(2,3,FALSE)-POISSON.DIST(2,3,FALSE)", 0.0, 1e-12);
}

#[test]
fn confidence_norm_exact() {
    r(
        "=CONFIDENCE.NORM(0.05,2,100)-NORM.S.INV(0.975)*0.2",
        0.0,
        1e-12,
    );
}
#[test]
fn confidence_t_exact() {
    r("=CONFIDENCE.T(0.05,2,25)-T.INV.2T(0.05,24)*0.4", 0.0, 1e-12);
}
#[test]
fn marginoferror_exact() {
    r(
        "=MARGINOFERROR({10,12,14,16},0.95)-CONFIDENCE.T(0.05,STDEV.S({10,12,14,16}),4)",
        0.0,
        1e-12,
    );
}
#[test]
fn fisher_inv_roundtrip() {
    r("=FISHERINV(FISHER(0.75))", 0.75, 1e-12);
}
#[test]
fn fisher_one_num() {
    er("=FISHER(1)", FormulaError::Num);
}
#[test]
fn prob_range_inclusive() {
    r("=PROB({1,2,3,4},{0.1,0.2,0.3,0.4},2,3)", 0.5, 1e-12);
}
#[test]
fn prob_sum_not_one_num() {
    er("=PROB({1,2},{0.2,0.2},1)", FormulaError::Num);
}
#[test]
fn frequency_overflow_bin() {
    n("=INDEX(FREQUENCY({1,5,10,15},{4,10}),3,1)", 1.0);
}
#[test]
fn z_test_exact() {
    r(
        "=Z.TEST({10,12,14,16},10,2)",
        1.0 - 0.9986501019683699,
        1e-9,
    );
}
#[test]
fn t_test_paired_zero_diff_div0() {
    er("=T.TEST({1,2,3,4},{1,2,3,4},2,1)", FormulaError::DivByZero);
}
#[test]
fn t_test_paired_symmetric_p_one() {
    r("=T.TEST({1,4},{2,3},2,1)", 1.0, 1e-12);
}
#[test]
fn f_test_equal_var_is_one() {
    r("=F.TEST({1,2,3,4},{1,2,3,4})", 1.0, 1e-12);
}
#[test]
fn chisq_test_exact_fit_is_one() {
    r("=CHISQ.TEST({10,20,30},{10,20,30})", 1.0, 1e-12);
}
#[test]
fn chisq_test_zero_expected_div0() {
    er("=CHISQ.TEST({10,20},{10,0})", FormulaError::DivByZero);
}

#[test]
fn correl_perfect_linear() {
    r("=CORREL({1,2,3,4},{2,4,6,8})", 1.0, 1e-12);
}
#[test]
fn pearson_negative() {
    r("=PEARSON({1,2,3,4},{8,6,4,2})", -1.0, 1e-12);
}
#[test]
fn rsq_exact() {
    r("=RSQ({1,2,3,4},{3,5,7,9})", 1.0, 1e-12);
}
#[test]
fn slope_exact() {
    r("=SLOPE({3,5,7,9},{1,2,3,4})", 2.0, 1e-12);
}
#[test]
fn intercept_exact() {
    r("=INTERCEPT({3,5,7,9},{1,2,3,4})", 1.0, 1e-12);
}
#[test]
fn steyx_perfect_fit_zero() {
    r("=STEYX({3,5,7,9},{1,2,3,4})", 0.0, 1e-12);
}
#[test]
fn covariance_p_exact() {
    r("=COVARIANCE.P({1,2,3},{2,4,6})", 4.0 / 3.0, 1e-12);
}
#[test]
fn covariance_s_exact() {
    r("=COVARIANCE.S({1,2,3},{2,4,6})", 2.0, 1e-12);
}
#[test]
fn forecast_linear_extrap() {
    r("=FORECAST.LINEAR(5,{3,5,7,9},{1,2,3,4})", 11.0, 1e-12);
}
#[test]
fn linest_2d_slope() {
    r("=INDEX(LINEST({5,8,11,14},{1,2,3,4}),1,1)", 3.0, 1e-12);
}
#[test]
fn linest_2d_intercept() {
    r("=INDEX(LINEST({5,8,11,14},{1,2,3,4}),1,2)", 2.0, 1e-12);
}
#[test]
fn logest_growth_base() {
    r("=INDEX(LOGEST({2,6,18,54},{1,2,3,4}),1,1)", 3.0, 1e-10);
}
#[test]
fn trend_known_x() {
    r("=INDEX(TREND({3,5,7},{1,2,3},{4,5}),1,2)", 11.0, 1e-10);
}
#[test]
fn growth_exponential() {
    r("=INDEX(GROWTH({2,4,8},{1,2,3},{4,5}),1,2)", 32.0, 1e-10);
}

#[test]
fn database_dsum_daverage_dcount_dcounta() {
    let mut eng = SheetEngine::new("S");
    seed_db(&mut eng);
    assert_num(&mut eng, "=DSUM(A1:C5,\"Yield\",E1:E2)", 40.0, 0.0);
    assert_num(&mut eng, "=DAVERAGE(A1:C5,3,E1:E2)", 20.0, 0.0);
    assert_num(&mut eng, "=DCOUNT(A1:C5,\"Height\",E1:E2)", 2.0, 0.0);
    assert_num(&mut eng, "=DCOUNTA(A1:C5,\"Tree\",E1:E2)", 2.0, 0.0);
}

#[test]
fn database_dmin_dmax_dproduct_dstdev_dvar_dget() {
    let mut eng = SheetEngine::new("S");
    seed_db(&mut eng);
    assert_num(&mut eng, "=DMIN(A1:C5,\"Yield\",E1:E2)", 10.0, 0.0);
    assert_num(&mut eng, "=DMAX(A1:C5,\"Yield\",E1:E2)", 30.0, 0.0);
    assert_num(&mut eng, "=DPRODUCT(A1:C5,\"Yield\",E1:E2)", 300.0, 0.0);
    assert_rel(
        &mut eng,
        "=DSTDEV(A1:C5,\"Yield\",E1:E2)",
        200.0_f64.sqrt(),
        1e-12,
    );
    assert_num(&mut eng, "=DSTDEVP(A1:C5,\"Yield\",E1:E2)", 10.0, 1e-12);
    assert_num(&mut eng, "=DVAR(A1:C5,\"Yield\",E1:E2)", 200.0, 1e-12);
    assert_num(&mut eng, "=DVARP(A1:C5,\"Yield\",E1:E2)", 100.0, 1e-12);
    assert_err(&mut eng, "=DGET(A1:C5,\"Yield\",E1:E2)", FormulaError::Num);
    eng.set_cell("E2", "Pine").unwrap();
    assert_num(&mut eng, "=DGET(A1:C5,\"Yield\",E1:E2)", 20.0, 0.0);
}

#[test]
fn conditional_countif_sumif_averageif_minifs_maxifs() {
    let mut eng = SheetEngine::new("S");
    for (rn_idx, &(k, v)) in [("a", "10"), ("b", "25"), ("a", "30"), ("c", "5")]
        .iter()
        .enumerate()
    {
        let rn = rn_idx + 1;
        eng.set_cell(&format!("A{rn}"), k).unwrap();
        eng.set_cell(&format!("B{rn}"), v).unwrap();
    }
    assert_num(&mut eng, "=COUNTIF(A1:A4,\"a\")", 2.0, 0.0);
    assert_num(&mut eng, "=COUNTIFS(A1:A4,\"a\",B1:B4,\">15\")", 1.0, 0.0);
    assert_num(&mut eng, "=SUMIF(A1:A4,\"a\",B1:B4)", 40.0, 0.0);
    assert_num(
        &mut eng,
        "=SUMIFS(B1:B4,A1:A4,\"a\",B1:B4,\">15\")",
        30.0,
        0.0,
    );
    assert_num(&mut eng, "=AVERAGEIF(A1:A4,\"a\",B1:B4)", 20.0, 0.0);
    assert_num(
        &mut eng,
        "=AVERAGEIFS(B1:B4,A1:A4,\"a\",B1:B4,\">=10\")",
        20.0,
        0.0,
    );
    assert_num(&mut eng, "=MINIFS(B1:B4,A1:A4,\"a\")", 10.0, 0.0);
    assert_num(&mut eng, "=MAXIFS(B1:B4,A1:A4,\"a\")", 30.0, 0.0);
}

#[test]
fn linest_mismatch_len_ref() {
    er("=LINEST({1,2,3},{1,2})", FormulaError::Ref);
}
#[test]
fn logest_nonpositive_y_num() {
    er("=LOGEST({1,0,3},{1,2,3})", FormulaError::Num);
}
#[test]
fn forecast_constant_x_div0() {
    er(
        "=FORECAST.LINEAR(2,{1,2,3},{5,5,5})",
        FormulaError::DivByZero,
    );
}
#[test]
fn correl_zero_var_div0() {
    er("=CORREL({1,1,1},{2,3,4})", FormulaError::DivByZero);
}
#[test]
fn slope_zero_var_x_div0() {
    er("=SLOPE({1,2,3},{4,4,4})", FormulaError::DivByZero);
}
#[test]
fn stdev_s_single_div0() {
    er("=STDEV.S(5)", FormulaError::DivByZero);
}
#[test]
fn var_p_empty_div0() {
    er("=VAR.P(\"x\")", FormulaError::DivByZero);
}
