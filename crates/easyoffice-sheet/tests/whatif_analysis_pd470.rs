use easyoffice_sheet::whatif::analysis::{
    run_analysis, AnalysisCell, AnalysisRequest, AnalysisTool, SheetRect, MAX_ANALYSIS_CELLS,
};
use easyoffice_sheet::whatif::WhatIfError;
use easyoffice_sheet::WorkbookEngine;
use std::sync::atomic::AtomicBool;

fn rect(sheet: &str, r1: u32, c1: u32, r2: u32, c2: u32) -> SheetRect {
    SheetRect {
        sheet: sheet.to_string(),
        r1,
        c1,
        r2,
        c2,
    }
}

fn req(tool: AnalysisTool, r1: SheetRect, r2: Option<SheetRect>) -> AnalysisRequest {
    AnalysisRequest {
        tool,
        input_range: r1,
        input_range_2: r2,
        by_rows: false,
        labels: true,
        alpha: 0.05,
        confidence_pct: 95.0,
        interval: 3,
        damping: 0.3,
        hypothesized_mean_diff: 0.0,
        chart_output: false,
    }
}

fn sample_wb() -> WorkbookEngine {
    let mut wb = WorkbookEngine::new();
    let s = wb.add_sheet("Data");
    // Col A: Group1 / X1, Col B: Group2 / X2, Col C: Y = 2*X1 + 3*X2 + 5 + small noise
    let rows = [
        ("X1", "X2", "Y"),
        ("1", "2", "13.1"),
        ("2", "1", "11.9"),
        ("3", "4", "23.2"),
        ("4", "3", "21.8"),
        ("5", "5", "30.1"),
        ("6", "2", "22.9"),
    ];
    for (r, (a, b, c)) in rows.iter().enumerate() {
        s.set_cell(&format!("A{}", r + 1), (*a).to_string())
            .unwrap();
        s.set_cell(&format!("B{}", r + 1), (*b).to_string())
            .unwrap();
        s.set_cell(&format!("C{}", r + 1), (*c).to_string())
            .unwrap();
    }
    wb
}

fn num_at(rows: &[Vec<AnalysisCell>], r: usize, c: usize) -> f64 {
    match &rows[r][c] {
        AnalysisCell::Number(v) => *v,
        other => panic!("expected number at ({r},{c}), got {other:?}"),
    }
}

#[test]
fn descriptive_anova_corr_cov_regression_and_tests_produce_accurate_statistics() {
    let wb = sample_wb();

    // 1. Descriptive Statistics on X1 (1..=6 -> mean=3.5, median=3.5, var=3.5, sum=21, count=6)
    let desc = run_analysis(
        &wb,
        &req(AnalysisTool::Descriptive, rect("Data", 0, 0, 6, 0), None),
        None,
    )
    .unwrap();
    assert!((num_at(&desc.rows, 1, 1) - 3.5).abs() < 1e-9); // mean
    assert!((num_at(&desc.rows, 3, 1) - 3.5).abs() < 1e-9); // median
    assert!((num_at(&desc.rows, 6, 1) - 3.5).abs() < 1e-9); // sample var
    assert!((num_at(&desc.rows, 12, 1) - 21.0).abs() < 1e-9); // sum
    assert!((num_at(&desc.rows, 13, 1) - 6.0).abs() < 1e-9); // count

    // 2. Single-factor ANOVA across 3 groups (X1, X2, Y -> large F, tiny p < 0.001)
    let anova = run_analysis(
        &wb,
        &req(AnalysisTool::AnovaSingle, rect("Data", 0, 0, 6, 2), None),
        None,
    )
    .unwrap();
    let f_val = num_at(&anova.rows, 10, 4);
    let p_val = num_at(&anova.rows, 10, 5);
    assert!(f_val > 20.0 && p_val < 0.001, "f={f_val}, p={p_val}");

    // 3. Correlation matrix (diagonal == 1.0, off-diagonal in [-1, 1])
    let corr = run_analysis(
        &wb,
        &req(AnalysisTool::Correlation, rect("Data", 0, 0, 6, 2), None),
        None,
    )
    .unwrap();
    assert!((num_at(&corr.rows, 1, 1) - 1.0).abs() < 1e-12);
    assert!((num_at(&corr.rows, 2, 2) - 1.0).abs() < 1e-12);
    assert!(num_at(&corr.rows, 3, 1) > 0.7);

    // 4. Covariance matrix (population covariance of 1..=6 with itself == 35/12)
    let cov = run_analysis(
        &wb,
        &req(AnalysisTool::Covariance, rect("Data", 0, 0, 6, 1), None),
        None,
    )
    .unwrap();
    assert!((num_at(&cov.rows, 1, 1) - 35.0 / 12.0).abs() < 1e-9);

    // 5. Multiple linear regression Y ~ X1 + X2 (intercept ~ 5, b1 ~ 2, b2 ~ 3, R^2 > 0.999) + chartOutput
    let mut reg_req = req(
        AnalysisTool::Regression,
        rect("Data", 0, 2, 6, 2),
        Some(rect("Data", 0, 0, 6, 1)),
    );
    reg_req.chart_output = true;
    let reg = run_analysis(&wb, &reg_req, None).unwrap();
    let r_sq = num_at(&reg.rows, 4, 1);
    let b0 = num_at(&reg.rows, 16, 1);
    let b1 = num_at(&reg.rows, 17, 1);
    let b2 = num_at(&reg.rows, 18, 1);
    assert!(r_sq > 0.999, "R^2={r_sq}");
    assert!((b0 - 5.0).abs() < 0.2, "b0={b0}");
    assert!((b1 - 2.0).abs() < 0.1, "b1={b1}");
    assert!((b2 - 3.0).abs() < 0.1, "b2={b2}");
    let reg_hint = reg
        .chart_hint
        .as_ref()
        .expect("regression chart_output emits chart_hint");
    assert_eq!(reg_hint.chart_type, "line");
    assert!(reg_hint.r2 > reg_hint.r1 && (reg_hint.r2 as usize) < reg.rows.len());

    // 6. Histogram with chart output
    let mut h_req = req(AnalysisTool::Histogram, rect("Data", 0, 0, 6, 0), None);
    h_req.chart_output = true;
    let hist = run_analysis(&wb, &h_req, None).unwrap();
    assert!(hist.chart_hint.is_some());
    assert!(hist.rows.len() >= 3);

    // 7. Moving Average (interval=3 on 1..=6 -> 3rd entry = 2.0, 6th entry = 5.0)
    let mut ma_req = req(AnalysisTool::MovingAverage, rect("Data", 0, 0, 6, 0), None);
    ma_req.chart_output = true;
    let ma = run_analysis(&wb, &ma_req, None).unwrap();
    assert!((num_at(&ma.rows, 3, 1) - 2.0).abs() < 1e-9);
    assert!((num_at(&ma.rows, 6, 1) - 5.0).abs() < 1e-9);
    assert!(ma.chart_hint.is_some());

    // 8. Exponential Smoothing (damping=0.3 => alpha=0.7)
    let es = run_analysis(
        &wb,
        &req(
            AnalysisTool::ExponentialSmoothing,
            rect("Data", 0, 0, 6, 0),
            None,
        ),
        None,
    )
    .unwrap();
    assert!((num_at(&es.rows, 2, 1) - 1.0).abs() < 1e-9); // F2 = X1 = 1
    assert!((num_at(&es.rows, 3, 1) - 1.7).abs() < 1e-9); // F3 = 0.7*2 + 0.3*1 = 1.7

    // 9. t-tests (equal, unequal, paired) & F-test
    for tool in [
        AnalysisTool::TTestEqual,
        AnalysisTool::TTestUnequal,
        AnalysisTool::TTestPaired,
        AnalysisTool::FTest,
    ] {
        let res = run_analysis(
            &wb,
            &req(
                tool,
                rect("Data", 0, 0, 6, 0),
                Some(rect("Data", 0, 2, 6, 2)),
            ),
            None,
        )
        .unwrap();
        assert!(res.rows.len() >= 10, "{tool:?}");
    }
}

#[test]
fn analysis_enforces_fail_closed_limits_and_cancellation() {
    let wb = sample_wb();

    // Cell budget exceeded (> MAX_ANALYSIS_CELLS)
    let huge = req(
        AnalysisTool::Descriptive,
        rect("Data", 0, 0, MAX_ANALYSIS_CELLS as u32, 0),
        None,
    );
    assert!(matches!(
        run_analysis(&wb, &huge, None),
        Err(WhatIfError::Limit(_))
    ));

    // Invalid alpha
    let mut bad_alpha = req(AnalysisTool::AnovaSingle, rect("Data", 0, 0, 6, 2), None);
    bad_alpha.alpha = 1.5;
    assert!(matches!(
        run_analysis(&wb, &bad_alpha, None),
        Err(WhatIfError::Invalid(_))
    ));

    // Invalid damping
    let mut bad_damp = req(
        AnalysisTool::ExponentialSmoothing,
        rect("Data", 0, 0, 6, 0),
        None,
    );
    bad_damp.damping = -0.1;
    assert!(matches!(
        run_analysis(&wb, &bad_damp, None),
        Err(WhatIfError::Invalid(_))
    ));

    // Non-finite hypothesized mean diff fails closed
    let mut bad_diff = req(
        AnalysisTool::TTestEqual,
        rect("Data", 0, 0, 6, 0),
        Some(rect("Data", 0, 2, 6, 2)),
    );
    bad_diff.hypothesized_mean_diff = f64::NAN;
    assert!(matches!(
        run_analysis(&wb, &bad_diff, None),
        Err(WhatIfError::Invalid(_))
    ));

    // Cancellation flag respected immediately
    let cancelled = AtomicBool::new(true);
    let r = run_analysis(
        &wb,
        &req(AnalysisTool::Descriptive, rect("Data", 0, 0, 6, 0), None),
        Some(&cancelled),
    );
    assert!(matches!(r, Err(WhatIfError::Cancelled)));
}

#[test]
fn correlation_covariance_and_paired_ttest_align_rows_when_blanks_differ() {
    let mut wb = WorkbookEngine::new();
    let s = wb.add_sheet("Sparse");
    // Row 0: labels
    // Row 1: (10, 20)  -> valid pair #1
    // Row 2: ("", 999) -> A blank, B outlier (must NOT pair with A's row 3)
    // Row 3: (30, "")  -> A has 30, B blank (must NOT pair with B's row 2)
    // Row 4: (40, 80)  -> valid pair #2
    // Row 5: (50, 100) -> valid pair #3
    // Aligned pairs: (10,20), (40,80), (50,100) => exact Y = 2*X (r = 1.0)
    // Mean(X) = 100/3, Mean(Y) = 200/3
    // Pop Cov(X,Y) = [(-70/3)(-140/3) + (20/3)(40/3) + (50/3)(100/3)] / 3 = (9800+800+5000)/27 = 15600/27 = 5200/9
    s.set_cell("A1", "X").unwrap();
    s.set_cell("B1", "Y").unwrap();
    s.set_cell("A2", "10").unwrap();
    s.set_cell("B2", "20").unwrap();
    s.set_cell("B3", "999").unwrap();
    s.set_cell("A4", "30").unwrap();
    s.set_cell("A5", "40").unwrap();
    s.set_cell("B5", "80").unwrap();
    s.set_cell("A6", "50").unwrap();
    s.set_cell("B6", "100").unwrap();

    // 1. Correlation must use aligned pairs only -> r = 1.0 (misaligned pairing with 999 yields negative r)
    let corr = run_analysis(
        &wb,
        &req(AnalysisTool::Correlation, rect("Sparse", 0, 0, 5, 1), None),
        None,
    )
    .unwrap();
    assert!(
        (num_at(&corr.rows, 2, 1) - 1.0).abs() < 1e-12,
        "expected exact r=1.0 on aligned pairs, got {:?}",
        corr.rows[2][1]
    );

    // 2. Covariance must use aligned pairs only -> 5200 / 9
    let cov = run_analysis(
        &wb,
        &req(AnalysisTool::Covariance, rect("Sparse", 0, 0, 5, 1), None),
        None,
    )
    .unwrap();
    let expected_cov = 5200.0 / 9.0;
    assert!(
        (num_at(&cov.rows, 2, 1) - expected_cov).abs() < 1e-9,
        "expected cov={expected_cov}, got {:?}",
        cov.rows[2][1]
    );

    // 3. Paired t-test must use aligned pairs (n = 3, mean1 = 100/3, mean2 = 200/3, corr = 1.0)
    let paired = run_analysis(
        &wb,
        &req(
            AnalysisTool::TTestPaired,
            rect("Sparse", 0, 0, 5, 0),
            Some(rect("Sparse", 0, 1, 5, 1)),
        ),
        None,
    )
    .unwrap();
    assert!((num_at(&paired.rows, 3, 1) - 100.0 / 3.0).abs() < 1e-9);
    assert!((num_at(&paired.rows, 3, 2) - 200.0 / 3.0).abs() < 1e-9);
    assert!((num_at(&paired.rows, 5, 1) - 3.0).abs() < 1e-12); // count == 3
    assert!((num_at(&paired.rows, 6, 1) - 1.0).abs() < 1e-12); // pearson r == 1.0

    // 4. Paired t-test rejects mismatched range lengths fail-closed
    let mismatched = run_analysis(
        &wb,
        &req(
            AnalysisTool::TTestPaired,
            rect("Sparse", 0, 0, 5, 0),
            Some(rect("Sparse", 0, 1, 4, 1)),
        ),
        None,
    );
    assert!(matches!(mismatched, Err(WhatIfError::Invalid(_))));
}

#[test]
fn correlation_and_covariance_by_rows_with_sparse_overlap_emit_div0_cleanly() {
    let mut wb = WorkbookEngine::new();
    let s = wb.add_sheet("RowSparse");
    // Row 0 ("R1"): [10, "", 40, 50]
    // Row 1 ("R2"): [20, 999, 80, 100]  -> overlaps with R1 at cols 1, 3, 4 => r = 1.0
    // Row 2 ("R3"): ["", 7, "", ""]     -> 0 overlap with R1 (#DIV/0!), 1 overlap with R2 (corr #DIV/0!, cov 0.0)
    s.set_cell("A1", "R1").unwrap();
    s.set_cell("B1", "10").unwrap();
    s.set_cell("D1", "40").unwrap();
    s.set_cell("E1", "50").unwrap();

    s.set_cell("A2", "R2").unwrap();
    s.set_cell("B2", "20").unwrap();
    s.set_cell("C2", "999").unwrap();
    s.set_cell("D2", "80").unwrap();
    s.set_cell("E2", "100").unwrap();

    s.set_cell("A3", "R3").unwrap();
    s.set_cell("C3", "7").unwrap();

    let mut corr_req = req(
        AnalysisTool::Correlation,
        rect("RowSparse", 0, 0, 2, 4),
        None,
    );
    corr_req.by_rows = true;
    let corr = run_analysis(&wb, &corr_req, None).unwrap();
    assert!((num_at(&corr.rows, 2, 1) - 1.0).abs() < 1e-12); // R2 vs R1
    assert_eq!(corr.rows[3][1], AnalysisCell::Text("#DIV/0!".into())); // R3 vs R1 (0 pairs)
    assert_eq!(corr.rows[3][2], AnalysisCell::Text("#DIV/0!".into())); // R3 vs R2 (1 pair)

    let mut cov_req = req(
        AnalysisTool::Covariance,
        rect("RowSparse", 0, 0, 2, 4),
        None,
    );
    cov_req.by_rows = true;
    let cov = run_analysis(&wb, &cov_req, None).unwrap();
    assert!((num_at(&cov.rows, 2, 1) - 5200.0 / 9.0).abs() < 1e-9);
    assert_eq!(cov.rows[3][1], AnalysisCell::Text("#DIV/0!".into())); // 0 overlapping pairs
    assert!((num_at(&cov.rows, 3, 2) - 0.0).abs() < 1e-12); // 1 overlapping pair => population cov 0
}
