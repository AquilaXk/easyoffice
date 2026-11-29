use super::{assert_err, assert_num, assert_rel, eval};
use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine};

#[test]
fn database_and_descriptive_aggregators() {
    let mut eng = SheetEngine::new("S");
    // Table A1:C6
    let rows = [
        ("Group", "Score", "Flag"),
        ("A", "10", "1"),
        ("A", "20", "1"),
        ("B", "30", "1"),
        ("B", "40", "0"),
        ("A", "50", "0"),
    ];
    for (idx, (g, s, f)) in rows.iter().enumerate() {
        let r = idx + 1;
        eng.set_cell(&format!("A{r}"), *g).unwrap();
        eng.set_cell(&format!("B{r}"), *s).unwrap();
        eng.set_cell(&format!("C{r}"), *f).unwrap();
    }
    eng.set_cell("E1", "Group").unwrap();
    eng.set_cell("E2", "A").unwrap();
    eng.set_cell("F1", "Flag").unwrap();
    eng.set_cell("F2", ">0").unwrap();

    assert_num(&mut eng, "=DSUM(A1:C6,\"Score\",E1:F2)", 30.0, 1e-12);
    assert_num(&mut eng, "=DAVERAGE(A1:C6,\"Score\",E1:F2)", 15.0, 1e-12);
    assert_num(&mut eng, "=DCOUNT(A1:C6,\"Score\",E1:F2)", 2.0, 0.0);
    assert_num(&mut eng, "=DCOUNTA(A1:C6,\"Score\",E1:F2)", 2.0, 0.0);
    assert_num(&mut eng, "=DMAX(A1:C6,\"Score\",E1:F2)", 20.0, 0.0);
    assert_num(&mut eng, "=DMIN(A1:C6,\"Score\",E1:F2)", 10.0, 0.0);
    assert_num(&mut eng, "=DPRODUCT(A1:C6,\"Score\",E1:F2)", 200.0, 0.0);
    assert_rel(&mut eng, "=DVAR(A1:C6,\"Score\",E1:F2)", 50.0, 1e-12);
    assert_rel(&mut eng, "=DVARP(A1:C6,\"Score\",E1:F2)", 25.0, 1e-12);
    assert_rel(
        &mut eng,
        "=DSTDEV(A1:C6,\"Score\",E1:F2)",
        50.0_f64.sqrt(),
        1e-12,
    );
    assert_rel(&mut eng, "=DSTDEVP(A1:C6,\"Score\",E1:F2)", 5.0, 1e-12);
    assert_err(&mut eng, "=DGET(A1:C6,\"Score\",E1:F2)", FormulaError::Num);
    eng.set_cell("F2", "1").unwrap();
    eng.set_cell("G1", "Score").unwrap();
    eng.set_cell("G2", ">15").unwrap();
    assert_num(&mut eng, "=DGET(A1:C6,\"Score\",E1:G2)", 20.0, 0.0);

    // Weighted average & A-variants including booleans/text in B2:D4
    eng.set_cell("H1", "TRUE").unwrap();
    eng.set_cell("H2", "10").unwrap();
    eng.set_cell("H3", "skip").unwrap();
    assert_rel(
        &mut eng,
        "=AVERAGE.WEIGHTED(HSTACK(10,20),HSTACK(1,3))",
        17.5,
        1e-12,
    );
    assert_rel(&mut eng, "=AVERAGE(B2:B6)", 30.0, 1e-12);
    assert_rel(&mut eng, "=AVERAGEA(H1:H3)", 11.0 / 3.0, 1e-12);
    assert_rel(&mut eng, "=AVERAGEIF(A2:A6,\"A\",B2:B6)", 80.0 / 3.0, 1e-12);
    assert_rel(
        &mut eng,
        "=AVERAGEIFS(B2:B6,A2:A6,\"A\",C2:C6,1)",
        15.0,
        1e-12,
    );
    assert_num(&mut eng, "=COUNT(H1:H3)", 1.0, 0.0);
    assert_num(&mut eng, "=COUNTA(H1:H3)", 3.0, 0.0);
    assert_num(&mut eng, "=COUNTBLANK(Z1:Z3)", 3.0, 0.0);
    assert_num(&mut eng, "=COUNTIF(A2:A6,\"A\")", 3.0, 0.0);
    assert_num(&mut eng, "=COUNTIFS(A2:A6,\"A\",C2:C6,1)", 2.0, 0.0);
    assert_num(&mut eng, "=MAX(B2:B6)", 50.0, 0.0);
    assert_num(&mut eng, "=MAXA(H1:H3)", 10.0, 0.0);
    assert_num(&mut eng, "=MAXIFS(B2:B6,A2:A6,\"A\")", 50.0, 0.0);
    assert_num(&mut eng, "=MIN(B2:B6)", 10.0, 0.0);
    assert_num(&mut eng, "=MINA(H1:H3)", 0.0, 0.0);
    assert_num(&mut eng, "=MINIFS(B2:B6,A2:A6,\"B\")", 30.0, 0.0);
    assert_num(&mut eng, "=MEDIAN(B2:B6)", 30.0, 0.0);
    assert_num(&mut eng, "=LARGE(B2:B6,2)", 40.0, 0.0);
    assert_num(&mut eng, "=SMALL(B2:B6,2)", 20.0, 0.0);
    assert_rel(&mut eng, "=AVEDEV(B2:B6)", 12.0, 1e-12);
    assert_rel(&mut eng, "=DEVSQ(B2:B6)", 1000.0, 1e-12);
    assert_rel(&mut eng, "=GEOMEAN(HSTACK(2,8))", 4.0, 1e-12);
    assert_rel(&mut eng, "=HARMEAN(HSTACK(2,6))", 3.0, 1e-12);
    assert_rel(&mut eng, "=TRIMMEAN(B2:B6,0.4)", 30.0, 1e-12);
    assert_num(&mut eng, "=MODE(HSTACK(1,2,2,3))", 2.0, 0.0);
    assert_num(&mut eng, "=MODE.SNGL(HSTACK(1,2,2,3))", 2.0, 0.0);
    assert_num(&mut eng, "=SUM(MODE.MULT(HSTACK(1,2,2,3,3)))", 5.0, 0.0);
    assert_num(&mut eng, "=RANK(30,B2:B6,1)", 3.0, 0.0);
    assert_num(&mut eng, "=RANK.EQ(30,B2:B6)", 3.0, 0.0);
    assert_num(&mut eng, "=RANK.AVG(20,HSTACK(10,20,20,30),1)", 2.5, 0.0);
    assert_num(&mut eng, "=SUM(FREQUENCY(B2:B6,HSTACK(15,35)))", 5.0, 0.0);
    assert_num(&mut eng, "=STANDARDIZE(42,30,6)", 2.0, 1e-12);
}

#[test]
fn variance_regression_and_high_offset_numerical_stability() {
    let mut eng = SheetEngine::new("S");
    // Variance & skewness families
    assert_rel(&mut eng, "=VAR(HSTACK(2,4,6,8))", 20.0 / 3.0, 1e-12);
    assert_rel(&mut eng, "=VAR.S(HSTACK(2,4,6,8))", 20.0 / 3.0, 1e-12);
    assert_rel(&mut eng, "=VARP(HSTACK(2,4,6,8))", 5.0, 1e-12);
    assert_rel(&mut eng, "=VAR.P(HSTACK(2,4,6,8))", 5.0, 1e-12);
    assert_rel(
        &mut eng,
        "=STDEV(HSTACK(2,4,6,8))",
        (20.0 / 3.0_f64).sqrt(),
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=STDEV.S(HSTACK(2,4,6,8))",
        (20.0 / 3.0_f64).sqrt(),
        1e-12,
    );
    assert_rel(&mut eng, "=STDEVP(HSTACK(2,4,6,8))", 5.0_f64.sqrt(), 1e-12);
    assert_rel(&mut eng, "=STDEV.P(HSTACK(2,4,6,8))", 5.0_f64.sqrt(), 1e-12);
    assert_rel(&mut eng, "=VARA(HSTACK(1,2,3))", 1.0, 1e-12);
    assert_rel(&mut eng, "=VARPA(HSTACK(1,2,3))", 2.0 / 3.0, 1e-12);
    assert_rel(&mut eng, "=STDEVA(HSTACK(1,2,3))", 1.0, 1e-12);
    assert_rel(
        &mut eng,
        "=STDEVPA(HSTACK(1,2,3))",
        (2.0 / 3.0_f64).sqrt(),
        1e-12,
    );
    assert_rel(&mut eng, "=VARA(HSTACK(\"text\",TRUE,3))", 7.0 / 3.0, 1e-12);
    assert_rel(
        &mut eng,
        "=STDEVPA(HSTACK(\"text\",TRUE,3))",
        (14.0 / 9.0_f64).sqrt(),
        1e-12,
    );
    assert_num(&mut eng, "=SKEW(HSTACK(1,2,3,4,5))", 0.0, 1e-12);
    assert_num(&mut eng, "=SKEW.P(HSTACK(1,2,3,4,5))", 0.0, 1e-12);
    assert_rel(&mut eng, "=KURT(HSTACK(1,2,3,4,5))", -1.2, 1e-12);
    assert_rel(
        &mut eng,
        "=KURT(HSTACK(1,2,4,8,16))",
        1.25 * (10299.936 / (37.2 * 37.2)) - 8.0,
        1e-10,
    );

    // Quantiles INC vs EXC
    assert_num(
        &mut eng,
        "=PERCENTILE(HSTACK(10,20,30,40),0.25)",
        17.5,
        1e-12,
    );
    assert_num(
        &mut eng,
        "=PERCENTILE.INC(HSTACK(10,20,30,40),0.25)",
        17.5,
        1e-12,
    );
    assert_num(
        &mut eng,
        "=PERCENTILE.EXC(HSTACK(10,20,30,40),0.25)",
        12.5,
        1e-12,
    );
    assert_num(&mut eng, "=QUARTILE(HSTACK(10,20,30,40),1)", 17.5, 1e-12);
    assert_num(
        &mut eng,
        "=QUARTILE.INC(HSTACK(10,20,30,40),3)",
        32.5,
        1e-12,
    );
    assert_num(
        &mut eng,
        "=QUARTILE.EXC(HSTACK(10,20,30,40),1)",
        12.5,
        1e-12,
    );
    assert_num(&mut eng, "=PERCENTRANK(HSTACK(10,20,30,40),25)", 0.5, 1e-12);
    assert_num(
        &mut eng,
        "=PERCENTRANK.INC(HSTACK(10,20,30,40),25)",
        0.5,
        1e-12,
    );
    assert_num(
        &mut eng,
        "=PERCENTRANK.EXC(HSTACK(10,20,30,40),20)",
        0.4,
        1e-12,
    );

    // High-offset (1e9 + x) cancellation resistance in SLOPE, INTERCEPT, T.TEST
    assert_rel(
        &mut eng,
        "=SLOPE(HSTACK(1000000002,1000000004,1000000006),HSTACK(1000000001,1000000002,1000000003))",
        2.0,
        1e-10,
    );
    assert_rel(
        &mut eng,
        "=INTERCEPT(HSTACK(2,4,6),HSTACK(1,2,3))",
        0.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=COVAR(HSTACK(1,2,3),HSTACK(2,4,6))",
        4.0 / 3.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=COVARIANCE.P(HSTACK(1,2,3),HSTACK(2,4,6))",
        4.0 / 3.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=COVARIANCE.S(HSTACK(1,2,3),HSTACK(2,4,6))",
        2.0,
        1e-12,
    );
    assert_rel(&mut eng, "=CORREL(HSTACK(1,2,3),HSTACK(2,4,6))", 1.0, 1e-12);
    assert_rel(
        &mut eng,
        "=PEARSON(HSTACK(1,2,3),HSTACK(2,4,6))",
        1.0,
        1e-12,
    );
    assert_rel(&mut eng, "=RSQ(HSTACK(1,2,3),HSTACK(2,4,6))", 1.0, 1e-12);
    assert_rel(
        &mut eng,
        "=STEYX(HSTACK(1,2,4),HSTACK(1,2,3))",
        0.408_248_290_463_863,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=FORECAST(5,HSTACK(2,4,6),HSTACK(1,2,3))",
        10.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=FORECAST.LINEAR(5,HSTACK(2,4,6),HSTACK(1,2,3))",
        10.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=TREND(HSTACK(2,4,6),HSTACK(1,2,3),5)",
        10.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=GROWTH(HSTACK(2,4,8),HSTACK(1,2,3),4)",
        16.0,
        1e-10,
    );
    // Householder QR with collinear predictors must not crash (rank-deficient pseudoinverse fallback)
    match eval(
        &mut eng,
        "=INDEX(LINEST(VSTACK(3,5,7),HSTACK(VSTACK(1,2,3),VSTACK(2,4,6)),TRUE,FALSE),1,1)",
    ) {
        EvaluatedCellValue::Number(n) => assert!(n.is_finite()),
        other => panic!("LINEST collinear: {other:?}"),
    }
    assert_rel(
        &mut eng,
        "=INDEX(LOGEST(VSTACK(2,4,8),VSTACK(1,2,3)),1,1)",
        2.0,
        1e-10,
    );
}

#[test]
fn continuous_and_discrete_distributions_and_hypothesis_tests() {
    let mut eng = SheetEngine::new("S");
    // Normal & standard normal CDF / PDF / inverse roundtrips
    assert_rel(&mut eng, "=NORM.S.INV(NORM.S.DIST(1.75,TRUE))", 1.75, 1e-12);
    assert_rel(&mut eng, "=NORMSINV(NORMSDIST(-1.25))", -1.25, 1e-12);
    assert_rel(
        &mut eng,
        "=NORM.INV(NORM.DIST(12,10,3,TRUE),10,3)",
        12.0,
        1e-11,
    );
    assert_rel(
        &mut eng,
        "=NORMINV(NORMDIST(12,10,3,TRUE),10,3)",
        12.0,
        1e-11,
    );
    assert_rel(
        &mut eng,
        "=PHI(0)",
        1.0 / (2.0 * std::f64::consts::PI).sqrt(),
        1e-14,
    );
    assert_rel(
        &mut eng,
        "=GAUSS(1.96)-NORM.S.DIST(1.96,TRUE)+0.5",
        0.0,
        1e-14,
    );

    // Lognormal, Exponential, Weibull, Gamma, Beta roundtrips
    assert_rel(
        &mut eng,
        "=LOGNORM.INV(LOGNORM.DIST(4.5,1.0,0.5,TRUE),1.0,0.5)",
        4.5,
        1e-11,
    );
    assert_rel(
        &mut eng,
        "=LOGINV(LOGNORMDIST(4.5,1.0,0.5),1.0,0.5)",
        4.5,
        1e-11,
    );
    assert_rel(
        &mut eng,
        "=EXPON.DIST(2,0.5,TRUE)",
        1.0 - (-1.0_f64).exp(),
        1e-13,
    );
    assert_rel(
        &mut eng,
        "=EXPONDIST(2,0.5,FALSE)",
        0.5 * (-1.0_f64).exp(),
        1e-13,
    );
    assert_rel(
        &mut eng,
        "=WEIBULL.DIST(3,2,3,TRUE)",
        1.0 - (-1.0_f64).exp(),
        1e-13,
    );
    assert_rel(
        &mut eng,
        "=WEIBULL(3,2,3,FALSE)",
        (2.0 / 3.0) * (-1.0_f64).exp(),
        1e-13,
    );
    assert_rel(&mut eng, "=GAMMA(5)", 24.0, 1e-11);
    assert_rel(&mut eng, "=GAMMALN(5)", 24.0_f64.ln(), 1e-12);
    assert_rel(&mut eng, "=GAMMALN.PRECISE(5)", 24.0_f64.ln(), 1e-12);
    assert_rel(
        &mut eng,
        "=GAMMA.INV(GAMMA.DIST(4,3,2,TRUE),3,2)",
        4.0,
        1e-10,
    );
    assert_rel(&mut eng, "=GAMMAINV(GAMMADIST(4,3,2,TRUE),3,2)", 4.0, 1e-10);
    assert_rel(
        &mut eng,
        "=BETA.INV(BETA.DIST(0.4,2,5,TRUE,0,1),2,5,0,1)",
        0.4,
        1e-10,
    );
    assert_rel(
        &mut eng,
        "=BETAINV(BETADIST(0.4,2,5,0,1),2,5,0,1)",
        0.4,
        1e-10,
    );

    // t, F, chi-square distributions and complements
    assert_rel(&mut eng, "=T.INV(T.DIST(1.8,10,TRUE),10)", 1.8, 1e-9);
    assert_rel(&mut eng, "=T.INV.2T(T.DIST.2T(2.1,12),12)", 2.1, 1e-9);
    assert_rel(
        &mut eng,
        "=T.DIST.RT(2.1,12)-0.5*T.DIST.2T(2.1,12)",
        0.0,
        1e-13,
    );
    assert_rel(&mut eng, "=TINV(TDIST(2.1,12,2),12)", 2.1, 1e-9);
    assert_rel(&mut eng, "=F.INV(F.DIST(2.5,5,10,TRUE),5,10)", 2.5, 1e-9);
    assert_rel(&mut eng, "=F.INV.RT(F.DIST.RT(2.5,5,10),5,10)", 2.5, 1e-9);
    assert_rel(&mut eng, "=FINV(FDIST(2.5,5,10),5,10)", 2.5, 1e-9);
    assert_rel(&mut eng, "=CHISQ.INV(CHISQ.DIST(7.5,5,TRUE),5)", 7.5, 1e-9);
    assert_rel(&mut eng, "=CHISQ.INV.RT(CHISQ.DIST.RT(7.5,5),5)", 7.5, 1e-9);
    assert_rel(&mut eng, "=CHIINV(CHIDIST(7.5,5),5)", 7.5, 1e-9);

    // Discrete distributions
    assert_rel(
        &mut eng,
        "=BINOM.DIST(3,10,0.4,TRUE)-BINOMDIST(3,10,0.4,TRUE)",
        0.0,
        1e-14,
    );
    assert_rel(&mut eng, "=BINOM.DIST.RANGE(5,0.5,2,3)", 20.0 / 32.0, 1e-13);
    assert_num(&mut eng, "=BINOM.INV(10,0.5,0.5)", 5.0, 0.0);
    assert_num(&mut eng, "=CRITBINOM(10,0.5,0.5)", 5.0, 0.0);
    assert_rel(
        &mut eng,
        "=HYPGEOM.DIST(1,3,3,6,FALSE)-HYPGEOMDIST(1,3,3,6)",
        0.0,
        1e-14,
    );
    assert_rel(
        &mut eng,
        "=NEGBINOM.DIST(2,3,0.5,TRUE)-NEGBINOMDIST(2,3,0.5)",
        0.5000 - 0.1875,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=POISSON.DIST(2,3,FALSE)-POISSON(2,3,FALSE)",
        0.0,
        1e-14,
    );

    // Confidence, Fisher, Prob, and Hypothesis Tests (with offset cancellation + negative guard checks)
    assert_rel(
        &mut eng,
        "=CONFIDENCE.NORM(0.05,2,100)-CONFIDENCE(0.05,2,100)",
        0.0,
        1e-14,
    );
    assert_rel(
        &mut eng,
        "=CONFIDENCE.T(0.05,2,25)-T.INV.2T(0.05,24)*2/SQRT(25)",
        0.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=CONFIDENCE.T(0.05,2,25)",
        2.0638985616280205 * 0.4,
        1e-9,
    );
    assert_rel(
        &mut eng,
        "=MARGINOFERROR(HSTACK(10,12,14,16),0.95)-CONFIDENCE.T(0.05,STDEV.S(HSTACK(10,12,14,16)),4)",
        0.0,
        1e-12,
    );
    assert_rel(&mut eng, "=FISHERINV(FISHER(0.65))", 0.65, 1e-12);
    assert_rel(
        &mut eng,
        "=PROB(HSTACK(1,2,3),HSTACK(0.2,0.5,0.3),2,3)",
        0.8,
        1e-13,
    );
    assert_err(
        &mut eng,
        "=PROB(HSTACK(1,2),HSTACK(-0.1,1.1),1)",
        FormulaError::Num,
    );

    // Paired & two-sample t-tests with 1e9 baseline offset match unshifted p-value
    assert_rel(
        &mut eng,
        "=T.TEST(HSTACK(1000000001,1000000002,1000000003),HSTACK(1000000002,1000000004,1000000006),2,1)-TTEST(HSTACK(1,2,3),HSTACK(2,4,6),2,1)",
        0.0,
        1e-10,
    );
    assert_rel(
        &mut eng,
        "=F.TEST(HSTACK(1,2,3,4),HSTACK(2,4,6,8))-FTEST(HSTACK(1,2,3,4),HSTACK(2,4,6,8))",
        0.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=Z.TEST(HSTACK(1,2,3,4),2)-ZTEST(HSTACK(1,2,3,4),2)",
        0.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=CHISQ.TEST(HSTACK(10,10),HSTACK(10,10))-CHITEST(HSTACK(10,10),HSTACK(10,10))",
        0.0,
        1e-12,
    );
    assert_err(
        &mut eng,
        "=CHISQ.TEST(HSTACK(5,5),HSTACK(-2,12))",
        FormulaError::Num,
    );
    assert_err(&mut eng, "=CHISQ.TEST(5,5)", FormulaError::Na);
    assert_err(
        &mut eng,
        "=CHISQ.TEST(HSTACK(\"a\",\"b\"),HSTACK(\"c\",\"d\"))",
        FormulaError::DivByZero,
    );
}
