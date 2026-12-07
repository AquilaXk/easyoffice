//! 데이터 분석 (분석 도구 모음, PD-470): 기술 통계법, 일원 분산 분석, 상관 분석, 공분산,
//! 다중 선형 회귀 분석, 히스토그램, 이동 평균, 지수 평활법, t-검정 3종, F-검정.
//!
//! 3단계 재사용 판단:
//! (1) 외부 통계 크레이트 불필요,
//! (2) 기존 `easyoffice-sheet`의 `functions_dist::dist_value`(t/F 분포·임계값)와
//!     `functions_regression::fit`(QR 최소제곱·정규방정식 역행렬)을 그대로 재사용,
//! (3) 분석 도구 표 조립과 Fail-Closed 경계 검증만 작성한다.

#[path = "analysis_tools.rs"]
mod tools;

use crate::functions_dist::dist_value;
use crate::whatif::WhatIfError;
use crate::{EvaluatedCellValue, PackedCellCoordinate, WorkbookEngine};
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_ANALYSIS_CELLS: usize = 50_000;
pub const MAX_ANALYSIS_VARS: usize = 64;
pub const MAX_REGRESSION_PREDICTORS: usize = 16;
pub const MAX_ANALYSIS_BINS: usize = 1_024;
pub const MAX_ANALYSIS_ROWS_OUT: usize = 10_000;

/// 분석 도구 종류 (공식 한국어판 `데이터 분석` 목록 기준).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisTool {
    Descriptive,
    AnovaSingle,
    Correlation,
    Covariance,
    Regression,
    Histogram,
    MovingAverage,
    ExponentialSmoothing,
    TTestEqual,
    TTestUnequal,
    TTestPaired,
    FTest,
}

impl AnalysisTool {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "descriptive" => Some(Self::Descriptive),
            "anovaSingle" => Some(Self::AnovaSingle),
            "correlation" => Some(Self::Correlation),
            "covariance" => Some(Self::Covariance),
            "regression" => Some(Self::Regression),
            "histogram" => Some(Self::Histogram),
            "movingAverage" => Some(Self::MovingAverage),
            "exponentialSmoothing" => Some(Self::ExponentialSmoothing),
            "tTestEqual" => Some(Self::TTestEqual),
            "tTestUnequal" => Some(Self::TTestUnequal),
            "tTestPaired" => Some(Self::TTestPaired),
            "fTest" => Some(Self::FTest),
            _ => None,
        }
    }
}

/// 0-based inclusive rectangle on a named sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRect {
    pub sheet: String,
    pub r1: u32,
    pub c1: u32,
    pub r2: u32,
    pub c2: u32,
}

impl SheetRect {
    pub fn cell_count(&self) -> u64 {
        if self.r1 > self.r2 || self.c1 > self.c2 {
            return 0;
        }
        (u64::from(self.r2 - self.r1) + 1) * (u64::from(self.c2 - self.c1) + 1)
    }
}

/// Request parameters for `run_analysis`.
#[derive(Debug, Clone)]
pub struct AnalysisRequest {
    pub tool: AnalysisTool,
    pub input_range: SheetRect,
    pub input_range_2: Option<SheetRect>,
    pub by_rows: bool,
    pub labels: bool,
    pub alpha: f64,
    pub confidence_pct: f64,
    pub interval: usize,
    pub damping: f64,
    pub hypothesized_mean_diff: f64,
    pub chart_output: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnalysisCell {
    Empty,
    Header(String),
    Text(String),
    Number(f64),
}

/// Relative 0-based chart hint `(r1, c1, r2, c2)` inside the output table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisChartHint {
    pub chart_type: &'static str,
    pub title: String,
    pub r1: u32,
    pub c1: u32,
    pub r2: u32,
    pub c2: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnalysisOutput {
    pub title: String,
    pub rows: Vec<Vec<AnalysisCell>>,
    pub chart_hint: Option<AnalysisChartHint>,
}

pub(super) struct NamedSeries {
    pub label: String,
    pub values: Vec<f64>,
}

pub(super) struct AlignedSeries {
    pub label: String,
    pub values: Vec<Option<f64>>,
}

pub(super) struct PairMoments {
    pub count: usize,
    pub sxy: f64,
    pub sxx: f64,
    pub syy: f64,
}

/// Computes aligned pairwise central moments `(count, Σdx·dy, Σdx², Σdy²)` over positions where
/// both series hold valid finite numbers, in two passes with zero heap allocation.
pub(super) fn aligned_pair_moments(xs: &[Option<f64>], ys: &[Option<f64>]) -> PairMoments {
    let mut count = 0usize;
    let mut sx = 0.0;
    let mut sy = 0.0;
    for (&a, &b) in xs.iter().zip(ys) {
        if let (Some(x), Some(y)) = (a, b) {
            count += 1;
            sx += x;
            sy += y;
        }
    }
    if count == 0 {
        return PairMoments {
            count: 0,
            sxy: 0.0,
            sxx: 0.0,
            syy: 0.0,
        };
    }
    let mx = sx / count as f64;
    let my = sy / count as f64;
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for (&a, &b) in xs.iter().zip(ys) {
        if let (Some(x), Some(y)) = (a, b) {
            let dx = x - mx;
            let dy = y - my;
            sxy += dx * dy;
            sxx += dx * dx;
            syy += dy * dy;
        }
    }
    PairMoments {
        count,
        sxy,
        sxx,
        syy,
    }
}

pub(super) fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), WhatIfError> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(WhatIfError::Cancelled);
    }
    Ok(())
}

pub(super) fn read_rect_eval(
    wb: &WorkbookEngine,
    rect: &SheetRect,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Vec<EvaluatedCellValue>>, WhatIfError> {
    if wb.sheet(&rect.sheet).is_none() {
        return Err(WhatIfError::Invalid(format!(
            "시트 '{}'을(를) 찾을 수 없습니다.",
            rect.sheet
        )));
    }
    let count = rect.cell_count();
    if count == 0 {
        return Err(WhatIfError::Invalid("입력 범위가 비어 있습니다.".into()));
    }
    if count > MAX_ANALYSIS_CELLS as u64 {
        return Err(WhatIfError::Limit(format!(
            "분석 입력 셀 수({count})가 허용 상한({MAX_ANALYSIS_CELLS})을 초과했습니다."
        )));
    }
    let rows = (rect.r2 - rect.r1 + 1) as usize;
    let cols = (rect.c2 - rect.c1 + 1) as usize;
    let mut grid = Vec::with_capacity(rows);
    for r in rect.r1..=rect.r2 {
        check_cancel(cancel)?;
        let mut row_vals = Vec::with_capacity(cols);
        for c in rect.c1..=rect.c2 {
            let coord =
                PackedCellCoordinate::new(r, c).map_err(|e| WhatIfError::Invalid(e.to_string()))?;
            row_vals.push(wb.evaluate_cell(&rect.sheet, &coord.to_a1()));
        }
        grid.push(row_vals);
    }
    Ok(grid)
}

pub(super) fn to_number(v: &EvaluatedCellValue) -> Result<Option<f64>, WhatIfError> {
    match v {
        EvaluatedCellValue::Number(n) if n.is_finite() => Ok(Some(*n)),
        EvaluatedCellValue::Number(_) => Err(WhatIfError::Invalid(
            "입력 범위에 유한하지 않은 숫자가 있습니다.".into(),
        )),
        EvaluatedCellValue::Empty => Ok(None),
        EvaluatedCellValue::Error(e) => Err(WhatIfError::Invalid(format!(
            "입력 범위에 오류 값({e})이 있습니다."
        ))),
        EvaluatedCellValue::Text(s) if s.trim().is_empty() => Ok(None),
        EvaluatedCellValue::Text(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| {
                WhatIfError::Invalid("입력 범위에 숫자가 아닌 데이터가 포함되어 있습니다.".into())
            }),
        EvaluatedCellValue::Boolean(_) => Err(WhatIfError::Invalid(
            "입력 범위에 숫자가 아닌 데이터가 포함되어 있습니다.".into(),
        )),
    }
}

pub(super) fn label_text(v: &EvaluatedCellValue, fallback: String) -> String {
    let s = v.to_display_string();
    if s.trim().is_empty() {
        fallback
    } else {
        s
    }
}

/// Extracts row/column-aligned numeric series preserving blank positions (`None`).
pub(super) fn extract_aligned_series(
    wb: &WorkbookEngine,
    rect: &SheetRect,
    by_rows: bool,
    labels: bool,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<AlignedSeries>, WhatIfError> {
    let grid = read_rect_eval(wb, rect, cancel)?;
    let nrows = grid.len();
    let ncols = grid.first().map_or(0, Vec::len);
    let var_count = if by_rows { nrows } else { ncols };
    if var_count == 0 || var_count > MAX_ANALYSIS_VARS {
        return Err(WhatIfError::Limit(format!(
            "분석 변수 수({var_count})가 허용 상한({MAX_ANALYSIS_VARS})을 벗어났습니다."
        )));
    }
    let start = usize::from(labels);
    let mut out = Vec::with_capacity(var_count);
    if !by_rows {
        if nrows <= start {
            return Err(WhatIfError::Invalid("데이터 행이 부족합니다.".into()));
        }
        for c in 0..ncols {
            let label = if labels {
                label_text(&grid[0][c], format!("열 {}", c + 1))
            } else {
                format!("열 {}", c + 1)
            };
            let mut values = Vec::with_capacity(nrows - start);
            for row in &grid[start..] {
                values.push(to_number(&row[c])?);
            }
            out.push(AlignedSeries { label, values });
        }
    } else {
        if ncols <= start {
            return Err(WhatIfError::Invalid("데이터 열이 부족합니다.".into()));
        }
        for (r, row) in grid.iter().enumerate() {
            let label = if labels {
                label_text(&row[0], format!("행 {}", r + 1))
            } else {
                format!("행 {}", r + 1)
            };
            let mut values = Vec::with_capacity(ncols - start);
            for cell in &row[start..] {
                values.push(to_number(cell)?);
            }
            out.push(AlignedSeries { label, values });
        }
    }
    Ok(out)
}

/// Extracts named numeric series grouped by columns (`by_rows == false`) or rows (`by_rows == true`).
pub(super) fn extract_series(
    wb: &WorkbookEngine,
    rect: &SheetRect,
    by_rows: bool,
    labels: bool,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<NamedSeries>, WhatIfError> {
    Ok(extract_aligned_series(wb, rect, by_rows, labels, cancel)?
        .into_iter()
        .map(|s| NamedSeries {
            label: s.label,
            values: s.values.into_iter().flatten().collect(),
        })
        .collect())
}

/// Extracts a single flat 1D series preserving blank positions (`None`) for row-aligned pairing.
pub(super) fn extract_aligned_single_series(
    wb: &WorkbookEngine,
    rect: &SheetRect,
    labels: bool,
    default_label: &str,
    cancel: Option<&AtomicBool>,
) -> Result<AlignedSeries, WhatIfError> {
    let grid = read_rect_eval(wb, rect, cancel)?;
    let nrows = grid.len();
    let ncols = grid.first().map_or(0, Vec::len);
    if nrows > 1 && ncols > 1 {
        return Err(WhatIfError::Invalid(
            "단일 행 또는 단일 열 범위를 지정하세요.".into(),
        ));
    }
    let mut flat: Vec<&EvaluatedCellValue> = Vec::with_capacity(nrows * ncols);
    for row in &grid {
        for cell in row {
            flat.push(cell);
        }
    }
    let start = usize::from(labels);
    if flat.len() <= start {
        return Err(WhatIfError::Invalid("입력 데이터가 부족합니다.".into()));
    }
    let label = if labels {
        label_text(flat[0], default_label.to_string())
    } else {
        default_label.to_string()
    };
    let mut values = Vec::with_capacity(flat.len() - start);
    for cell in &flat[start..] {
        values.push(to_number(cell)?);
    }
    Ok(AlignedSeries { label, values })
}

/// Extracts a single flat 1D series (row or column vector).
pub(super) fn extract_single_series(
    wb: &WorkbookEngine,
    rect: &SheetRect,
    labels: bool,
    default_label: &str,
    cancel: Option<&AtomicBool>,
) -> Result<NamedSeries, WhatIfError> {
    let aligned = extract_aligned_single_series(wb, rect, labels, default_label, cancel)?;
    Ok(NamedSeries {
        label: aligned.label,
        values: aligned.values.into_iter().flatten().collect(),
    })
}

pub(super) fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}

pub(super) fn sample_variance(xs: &[f64], mu: f64) -> f64 {
    let ss: f64 = xs.iter().map(|&x| (x - mu).powi(2)).sum();
    ss / (xs.len() - 1) as f64
}

pub(super) fn check_alpha(alpha: f64) -> Result<f64, WhatIfError> {
    if !alpha.is_finite() || alpha <= 0.0 || alpha >= 1.0 {
        return Err(WhatIfError::Invalid(
            "유의 수준(알파)은 0보다 크고 1보다 작아야 합니다.".into(),
        ));
    }
    Ok(alpha)
}

pub(super) fn t_dist_rt(t_abs: f64, df: f64) -> Result<f64, WhatIfError> {
    dist_value("T.DIST.RT", &[t_abs.abs(), df])
        .map_err(|_| WhatIfError::Invalid("t 분포 계산에 실패했습니다.".into()))
}

pub(super) fn t_dist_2t(t_abs: f64, df: f64) -> Result<f64, WhatIfError> {
    dist_value("T.DIST.2T", &[t_abs.abs(), df])
        .map_err(|_| WhatIfError::Invalid("t 분포 계산에 실패했습니다.".into()))
}

pub(super) fn t_inv_2t(alpha: f64, df: f64) -> Result<f64, WhatIfError> {
    dist_value("T.INV.2T", &[alpha, df])
        .map_err(|_| WhatIfError::Invalid("t 기각치 계산에 실패했습니다.".into()))
}

pub(super) fn t_inv_rt(alpha: f64, df: f64) -> Result<f64, WhatIfError> {
    dist_value("T.INV", &[1.0 - alpha, df])
        .map_err(|_| WhatIfError::Invalid("단측 t 기각치 계산에 실패했습니다.".into()))
}

pub(super) fn f_dist_rt(f: f64, d1: f64, d2: f64) -> Result<f64, WhatIfError> {
    dist_value("F.DIST.RT", &[f, d1, d2])
        .map_err(|_| WhatIfError::Invalid("F 분포 계산에 실패했습니다.".into()))
}

pub(super) fn f_inv_rt(alpha: f64, d1: f64, d2: f64) -> Result<f64, WhatIfError> {
    dist_value("F.INV.RT", &[alpha, d1, d2])
        .map_err(|_| WhatIfError::Invalid("F 기각치 계산에 실패했습니다.".into()))
}

/// Executes the requested statistical analysis tool against `wb` fail-closed.
pub fn run_analysis(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    check_cancel(cancel)?;
    let out = match req.tool {
        AnalysisTool::Descriptive => tools::descriptive(wb, req, cancel)?,
        AnalysisTool::AnovaSingle => tools::anova_single(wb, req, cancel)?,
        AnalysisTool::Correlation => tools::correlation(wb, req, cancel)?,
        AnalysisTool::Covariance => tools::covariance(wb, req, cancel)?,
        AnalysisTool::Regression => tools::regression(wb, req, cancel)?,
        AnalysisTool::Histogram => tools::histogram(wb, req, cancel)?,
        AnalysisTool::MovingAverage => tools::moving_average(wb, req, cancel)?,
        AnalysisTool::ExponentialSmoothing => tools::exponential_smoothing(wb, req, cancel)?,
        AnalysisTool::TTestEqual => tools::t_test_two_sample(wb, req, true, cancel)?,
        AnalysisTool::TTestUnequal => tools::t_test_two_sample(wb, req, false, cancel)?,
        AnalysisTool::TTestPaired => tools::t_test_paired(wb, req, cancel)?,
        AnalysisTool::FTest => tools::f_test(wb, req, cancel)?,
    };
    if out.rows.len() > MAX_ANALYSIS_ROWS_OUT {
        return Err(WhatIfError::Limit(format!(
            "분석 결과 행 수({})가 허용 상한({MAX_ANALYSIS_ROWS_OUT})을 초과했습니다.",
            out.rows.len()
        )));
    }
    Ok(out)
}
