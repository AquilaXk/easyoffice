//! Implementations of the 12 spreadsheet Analysis ToolPak (`데이터 분석`) tools (PD-470).

use super::{
    aligned_pair_moments, check_alpha, check_cancel, extract_aligned_series,
    extract_aligned_single_series, extract_series, extract_single_series, f_dist_rt, f_inv_rt,
    label_text, mean, read_rect_eval, sample_variance, t_dist_2t, t_dist_rt, t_inv_2t, t_inv_rt,
    to_number, AnalysisCell, AnalysisChartHint, AnalysisOutput, AnalysisRequest, MAX_ANALYSIS_BINS,
    MAX_REGRESSION_PREDICTORS,
};
use crate::functions_regression::fit;
use crate::whatif::WhatIfError;
use crate::WorkbookEngine;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

fn h(s: impl Into<String>) -> AnalysisCell {
    AnalysisCell::Header(s.into())
}
fn t(s: impl Into<String>) -> AnalysisCell {
    AnalysisCell::Text(s.into())
}
fn n(v: f64) -> AnalysisCell {
    if v.is_finite() {
        AnalysisCell::Number(v)
    } else {
        AnalysisCell::Text("#NUM!".into())
    }
}

fn median(sorted: &[f64]) -> f64 {
    let m = sorted.len();
    if m % 2 == 1 {
        sorted[m / 2]
    } else {
        0.5 * (sorted[m / 2 - 1] + sorted[m / 2])
    }
}

fn mode(xs: &[f64]) -> Option<f64> {
    let mut counts: HashMap<u64, (usize, f64)> = HashMap::new();
    for &x in xs {
        let key = if x == 0.0 {
            0.0f64.to_bits()
        } else {
            x.to_bits()
        };
        counts.entry(key).and_modify(|e| e.0 += 1).or_insert((1, x));
    }
    let mut best: Option<(usize, f64)> = None;
    for &(cnt, val) in counts.values() {
        if cnt < 2 {
            continue;
        }
        match best {
            None => best = Some((cnt, val)),
            Some((bc, bv)) if cnt > bc || (cnt == bc && val < bv) => best = Some((cnt, val)),
            _ => {}
        }
    }
    best.map(|(_, v)| v)
}

pub(super) fn descriptive(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    if !req.confidence_pct.is_finite() || req.confidence_pct <= 0.0 || req.confidence_pct >= 100.0 {
        return Err(WhatIfError::Invalid(
            "신뢰 수준은 0보다 크고 100보다 작아야 합니다.".into(),
        ));
    }
    let series = extract_series(wb, &req.input_range, req.by_rows, req.labels, cancel)?;
    let conf_alpha = 1.0 - req.confidence_pct / 100.0;
    let stat_labels = [
        "평균",
        "표준 오차",
        "중앙값",
        "최빈값",
        "표준 편차",
        "표본 분산",
        "첨도",
        "왜도",
        "범위",
        "최소값",
        "최대값",
        "합",
        "관측수",
    ];
    let conf_label = format!("신뢰 수준({}%)", req.confidence_pct);

    let mut rows: Vec<Vec<AnalysisCell>> = vec![Vec::new(); stat_labels.len() + 2];
    for (idx, s) in series.iter().enumerate() {
        check_cancel(cancel)?;
        if s.values.is_empty() {
            return Err(WhatIfError::Invalid(format!(
                "'{}'에 숫자 데이터가 없습니다.",
                s.label
            )));
        }
        if idx > 0 {
            for r in &mut rows {
                r.push(AnalysisCell::Empty);
            }
        }
        let count = s.values.len();
        let sum: f64 = s.values.iter().sum();
        let mu = sum / count as f64;
        let mut sorted = s.values.clone();
        sorted.sort_by(f64::total_cmp);
        let min_v = sorted[0];
        let max_v = sorted[count - 1];
        let range = max_v - min_v;
        let med = median(&sorted);
        let var_cell = if count >= 2 {
            let v = sample_variance(&s.values, mu);
            Some(v)
        } else {
            None
        };
        let sd = var_cell.map(f64::sqrt);
        let se = sd.map(|s_val| s_val / (count as f64).sqrt());
        let skew = if let Some(s_val) = sd.filter(|&v| v > 0.0 && count >= 3) {
            let nf = count as f64;
            let m3: f64 = s.values.iter().map(|&x| ((x - mu) / s_val).powi(3)).sum();
            Some(nf / ((nf - 1.0) * (nf - 2.0)) * m3)
        } else {
            None
        };
        let kurt = if let Some(s_val) = sd.filter(|&v| v > 0.0 && count >= 4) {
            let nf = count as f64;
            let m4: f64 = s.values.iter().map(|&x| ((x - mu) / s_val).powi(4)).sum();
            let term1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * m4;
            let term2 = 3.0 * (nf - 1.0).powi(2) / ((nf - 2.0) * (nf - 3.0));
            Some(term1 - term2)
        } else {
            None
        };
        let conf = match se {
            Some(se_val) if count >= 2 => t_inv_2t(conf_alpha, (count - 1) as f64)
                .ok()
                .map(|tc| tc * se_val),
            _ => None,
        };

        rows[0].push(h(&s.label));
        rows[0].push(AnalysisCell::Empty);
        let vals: [AnalysisCell; 14] = [
            n(mu),
            se.map_or_else(|| t("#DIV/0!"), n),
            n(med),
            mode(&s.values).map_or_else(|| t("#N/A"), n),
            sd.map_or_else(|| t("#DIV/0!"), n),
            var_cell.map_or_else(|| t("#DIV/0!"), n),
            kurt.map_or_else(|| t("#DIV/0!"), n),
            skew.map_or_else(|| t("#DIV/0!"), n),
            n(range),
            n(min_v),
            n(max_v),
            n(sum),
            n(count as f64),
            conf.map_or_else(|| t("#NUM!"), n),
        ];
        for (i, label) in stat_labels.iter().enumerate() {
            rows[i + 1].push(t(*label));
            rows[i + 1].push(vals[i].clone());
        }
        rows[stat_labels.len() + 1].push(t(&conf_label));
        rows[stat_labels.len() + 1].push(vals[13].clone());
    }
    Ok(AnalysisOutput {
        title: "기술 통계법".into(),
        rows,
        chart_hint: None,
    })
}

pub(super) fn anova_single(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let alpha = check_alpha(req.alpha)?;
    let groups = extract_series(wb, &req.input_range, req.by_rows, req.labels, cancel)?;
    if groups.len() < 2 {
        return Err(WhatIfError::Invalid(
            "일원 분산 분석에는 2개 이상의 그룹이 필요합니다.".into(),
        ));
    }
    let mut total_n = 0usize;
    let mut total_sum = 0.0f64;
    for g in &groups {
        if g.values.is_empty() {
            return Err(WhatIfError::Invalid(format!(
                "그룹 '{}'에 데이터가 없습니다.",
                g.label
            )));
        }
        total_n += g.values.len();
        total_sum += g.values.iter().sum::<f64>();
    }
    let k = groups.len();
    if total_n <= k {
        return Err(WhatIfError::Invalid(
            "분산 분석 자유도가 부족합니다(표본 수가 그룹 수보다 커야 합니다).".into(),
        ));
    }
    let grand_mean = total_sum / total_n as f64;
    let mut ss_between = 0.0f64;
    let mut ss_within = 0.0f64;
    let mut rows = vec![
        vec![h("분산 분석: 일원 배치법")],
        vec![],
        vec![h("요약")],
        vec![h("그룹"), h("관측수"), h("합"), h("평균"), h("분산")],
    ];
    for g in &groups {
        let cnt = g.values.len();
        let s: f64 = g.values.iter().sum();
        let mu = s / cnt as f64;
        let var = if cnt >= 2 {
            sample_variance(&g.values, mu)
        } else {
            0.0
        };
        ss_between += cnt as f64 * (mu - grand_mean).powi(2);
        ss_within += g.values.iter().map(|&x| (x - mu).powi(2)).sum::<f64>();
        rows.push(vec![
            t(&g.label),
            n(cnt as f64),
            n(s),
            n(mu),
            if cnt >= 2 { n(var) } else { t("#DIV/0!") },
        ]);
    }
    let df_b = (k - 1) as f64;
    let df_w = (total_n - k) as f64;
    let ms_b = ss_between / df_b;
    let ms_w = ss_within / df_w;
    if ms_w <= 0.0 {
        return Err(WhatIfError::Invalid(
            "집단 내 분산이 0이라 F 비를 계산할 수 없습니다.".into(),
        ));
    }
    let f_stat = ms_b / ms_w;
    let p_val = f_dist_rt(f_stat, df_b, df_w)?;
    let f_crit = f_inv_rt(alpha, df_b, df_w)?;

    rows.push(vec![]);
    rows.push(vec![h("분산 분석")]);
    rows.push(vec![
        h("변동 요인"),
        h("제곱합"),
        h("자유도"),
        h("제곱 평균"),
        h("F 비"),
        h("P-값"),
        h("F 기각치"),
    ]);
    rows.push(vec![
        t("처리"),
        n(ss_between),
        n(df_b),
        n(ms_b),
        n(f_stat),
        n(p_val),
        n(f_crit),
    ]);
    rows.push(vec![t("잔차"), n(ss_within), n(df_w), n(ms_w)]);
    rows.push(vec![t("계"), n(ss_between + ss_within), n(df_b + df_w)]);
    Ok(AnalysisOutput {
        title: "분산 분석: 일원 배치법".into(),
        rows,
        chart_hint: None,
    })
}

pub(super) fn correlation(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let vars = extract_aligned_series(wb, &req.input_range, req.by_rows, req.labels, cancel)?;
    let slots = vars.first().map_or(0, |v| v.values.len());
    if slots < 2
        || vars
            .iter()
            .all(|v| v.values.iter().filter(|x| x.is_some()).count() < 2)
    {
        return Err(WhatIfError::Invalid(
            "상관 분석은 2개 이상의 숫자 관측치가 필요합니다.".into(),
        ));
    }
    let mut header = vec![AnalysisCell::Empty];
    header.extend(vars.iter().map(|v| h(&v.label)));
    let mut rows = vec![header];
    for i in 0..vars.len() {
        check_cancel(cancel)?;
        let mut row = vec![h(&vars[i].label)];
        for j in 0..=i {
            if i == j {
                let has_data = vars[i].values.iter().any(Option::is_some);
                row.push(if has_data { n(1.0) } else { t("#DIV/0!") });
            } else {
                let pm = aligned_pair_moments(&vars[i].values, &vars[j].values);
                let denom = (pm.sxx * pm.syy).sqrt();
                row.push(if pm.count >= 2 && denom > 0.0 {
                    n((pm.sxy / denom).clamp(-1.0, 1.0))
                } else {
                    t("#DIV/0!")
                });
            }
        }
        rows.push(row);
    }
    Ok(AnalysisOutput {
        title: "상관 분석".into(),
        rows,
        chart_hint: None,
    })
}

pub(super) fn covariance(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let vars = extract_aligned_series(wb, &req.input_range, req.by_rows, req.labels, cancel)?;
    let slots = vars.first().map_or(0, |v| v.values.len());
    if slots < 1 || vars.iter().all(|v| v.values.iter().all(Option::is_none)) {
        return Err(WhatIfError::Invalid(
            "공분산 분석은 숫자 관측치가 필요합니다.".into(),
        ));
    }
    let mut header = vec![AnalysisCell::Empty];
    header.extend(vars.iter().map(|v| h(&v.label)));
    let mut rows = vec![header];
    for i in 0..vars.len() {
        check_cancel(cancel)?;
        let mut row = vec![h(&vars[i].label)];
        for j in 0..=i {
            let pm = aligned_pair_moments(&vars[i].values, &vars[j].values);
            row.push(if pm.count > 0 {
                n(pm.sxy / pm.count as f64)
            } else {
                t("#DIV/0!")
            });
        }
        rows.push(row);
    }
    Ok(AnalysisOutput {
        title: "공분산".into(),
        rows,
        chart_hint: None,
    })
}

pub(super) fn regression(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let alpha = check_alpha(req.alpha)?;
    let x_rect = req
        .input_range_2
        .as_ref()
        .ok_or_else(|| WhatIfError::Invalid("X 축 입력 범위가 필요합니다.".into()))?;
    let y_series = extract_single_series(wb, &req.input_range, req.labels, "Y", cancel)?;
    let x_grid = read_rect_eval(wb, x_rect, cancel)?;
    let start = usize::from(req.labels);
    let x_rows = x_grid.len().saturating_sub(start);
    let x_cols = x_grid.first().map_or(0, Vec::len);
    if x_cols == 0 || x_cols > MAX_REGRESSION_PREDICTORS {
        return Err(WhatIfError::Limit(format!(
            "회귀 분석 X 변수 수({x_cols})는 1~{MAX_REGRESSION_PREDICTORS}개여야 합니다."
        )));
    }
    if x_rows != y_series.values.len() || x_rows <= x_cols + 1 {
        return Err(WhatIfError::Invalid(
            "Y와 X의 관측치 수가 같아야 하며 변수 수 + 1보다 커야 합니다.".into(),
        ));
    }
    let mut x_labels = Vec::with_capacity(x_cols);
    for (c, cell) in x_grid[0].iter().enumerate().take(x_cols) {
        x_labels.push(if req.labels {
            label_text(cell, format!("X 변수 {}", c + 1))
        } else {
            format!("X 변수 {}", c + 1)
        });
    }
    let mut xs = Vec::with_capacity(x_rows);
    for row in &x_grid[start..] {
        let mut rvec = Vec::with_capacity(x_cols);
        for cell in row {
            let v = to_number(cell)?
                .ok_or_else(|| WhatIfError::Invalid("X 범위에 빈 셀이 있습니다.".into()))?;
            rvec.push(v);
        }
        xs.push(rvec);
    }
    let ys: Vec<Vec<f64>> = y_series.values.iter().map(|&v| vec![v]).collect();
    let fitted = fit(&ys, &xs, &[], true, false, true).map_err(|_| {
        WhatIfError::Invalid("회귀 분석 계수를 계산할 수 없습니다(공선성 또는 특이 행렬).".into())
    })?;
    // `fit` returns coefficients in reverse X order followed by intercept: `[m_k, ..., m_1, b]`.
    let intercept = *fitted.coefficients.last().unwrap_or(&0.0);
    let slopes: Vec<f64> = fitted.coefficients[..x_cols]
        .iter()
        .rev()
        .copied()
        .collect();
    let n_obs = y_series.values.len();
    let y_mean = mean(&y_series.values);
    let mut ss_res = 0.0;
    let mut ss_tot = 0.0;
    for (i, &yi) in y_series.values.iter().enumerate() {
        let mut pred = intercept;
        for (j, &mj) in slopes.iter().enumerate() {
            pred += mj * xs[i][j];
        }
        ss_res += (yi - pred).powi(2);
        ss_tot += (yi - y_mean).powi(2);
    }
    let ss_reg = (ss_tot - ss_res).max(0.0);
    let df_reg = x_cols as f64;
    let df_res = (n_obs - x_cols - 1) as f64;
    let ms_reg = ss_reg / df_reg;
    let ms_res = ss_res / df_res;
    let r_sq = if ss_tot > 0.0 {
        (ss_reg / ss_tot).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let mult_r = r_sq.sqrt();
    let adj_r_sq = 1.0 - (1.0 - r_sq) * ((n_obs - 1) as f64 / df_res);
    let se_reg = ms_res.sqrt();
    let f_stat = if ms_res > 0.0 {
        ms_reg / ms_res
    } else {
        f64::NAN
    };
    let sig_f = if f_stat.is_finite() {
        f_dist_rt(f_stat, df_reg, df_res).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    let t_crit = t_inv_2t(alpha, df_res)?;
    let pct_label = format!("{}%", ((1.0 - alpha) * 100.0).round());

    let mut rows = vec![
        vec![h("요약 출력")],
        vec![],
        vec![h("회귀 통계량")],
        vec![t("다중 상관계수"), n(mult_r)],
        vec![t("결정 계수"), n(r_sq)],
        vec![t("조정된 결정 계수"), n(adj_r_sq)],
        vec![t("표준 오차"), n(se_reg)],
        vec![t("관측수"), n(n_obs as f64)],
        vec![],
        vec![h("분산 분석")],
        vec![
            AnalysisCell::Empty,
            h("자유도"),
            h("제곱합"),
            h("제곱 평균"),
            h("F 비"),
            h("유의한 F"),
        ],
        vec![
            t("회귀"),
            n(df_reg),
            n(ss_reg),
            n(ms_reg),
            n(f_stat),
            n(sig_f),
        ],
        vec![t("잔차"), n(df_res), n(ss_res), n(ms_res)],
        vec![t("계"), n(df_reg + df_res), n(ss_tot)],
        vec![],
        vec![
            AnalysisCell::Empty,
            h("계수"),
            h("표준 오차"),
            h("t 통계량"),
            h("P-값"),
            h(format!("하위 {pct_label}")),
            h(format!("상위 {pct_label}")),
        ],
    ];
    // `fitted.xtx_inverse` is ordered `[x_0, ..., x_{k-1}, intercept]`.
    let push_coef = |rows: &mut Vec<Vec<AnalysisCell>>, name: String, coef: f64, inv_idx: usize| {
        let diag = fitted
            .xtx_inverse
            .get(inv_idx)
            .and_then(|r| r.get(inv_idx))
            .copied()
            .unwrap_or(0.0)
            .max(0.0);
        let se = (ms_res * diag).sqrt();
        let t_stat = if se > 0.0 { coef / se } else { f64::NAN };
        let p_val = if t_stat.is_finite() {
            t_dist_2t(t_stat, df_res).unwrap_or(f64::NAN)
        } else {
            f64::NAN
        };
        rows.push(vec![
            t(name),
            n(coef),
            n(se),
            n(t_stat),
            n(p_val),
            n(coef - t_crit * se),
            n(coef + t_crit * se),
        ]);
    };
    push_coef(&mut rows, "Y 절편".into(), intercept, x_cols);
    for (j, lbl) in x_labels.into_iter().enumerate() {
        push_coef(&mut rows, lbl, slopes[j], j);
    }
    let chart_hint = if req.chart_output {
        rows.push(vec![]);
        rows.push(vec![h("잔차 출력")]);
        let header_row = rows.len() as u32;
        rows.push(vec![
            h("관측치"),
            h(&y_series.label),
            h("예측 Y"),
            h("잔차"),
        ]);
        for (i, &yi) in y_series.values.iter().enumerate() {
            let mut pred = intercept;
            for (j, &mj) in slopes.iter().enumerate() {
                pred += mj * xs[i][j];
            }
            rows.push(vec![n((i + 1) as f64), n(yi), n(pred), n(yi - pred)]);
        }
        let last_row = (rows.len() - 1) as u32;
        Some(AnalysisChartHint {
            chart_type: "line",
            title: "회귀 선 적합도".into(),
            r1: header_row,
            c1: 0,
            r2: last_row,
            c2: 2,
        })
    } else {
        None
    };
    Ok(AnalysisOutput {
        title: "회귀 분석".into(),
        rows,
        chart_hint,
    })
}

pub(super) fn histogram(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let data = extract_single_series(wb, &req.input_range, req.labels, "데이터", cancel)?;
    if data.values.is_empty() {
        return Err(WhatIfError::Invalid("입력 데이터가 비어 있습니다.".into()));
    }
    let bins: Vec<f64> = if let Some(bin_rect) = req.input_range_2.as_ref() {
        let b = extract_single_series(wb, bin_rect, req.labels, "계급 구간", cancel)?;
        if b.values.is_empty() || b.values.len() > MAX_ANALYSIS_BINS {
            return Err(WhatIfError::Limit(format!(
                "계급 구간 수({})는 1~{MAX_ANALYSIS_BINS}개여야 합니다.",
                b.values.len()
            )));
        }
        let mut sorted = b.values;
        sorted.sort_by(f64::total_cmp);
        sorted
    } else {
        let min_v = data.values.iter().copied().fold(f64::INFINITY, f64::min);
        let max_v = data
            .values
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let k = ((data.values.len() as f64).sqrt().round() as usize).clamp(1, 20);
        if (max_v - min_v).abs() <= f64::EPSILON || k == 1 {
            vec![max_v]
        } else {
            let step = (max_v - min_v) / k as f64;
            (0..=k).map(|i| min_v + step * i as f64).collect()
        }
    };
    let mut counts = vec![0usize; bins.len() + 1];
    for &x in &data.values {
        let idx = bins.partition_point(|&b| b < x);
        counts[idx] += 1;
    }
    let total = data.values.len() as f64;
    let mut rows = vec![vec![h("계급 구간"), h("빈도"), h("누적 %")]];
    let mut cum = 0usize;
    for (i, &b) in bins.iter().enumerate() {
        cum += counts[i];
        rows.push(vec![
            n(b),
            n(counts[i] as f64),
            n(cum as f64 / total * 100.0),
        ]);
    }
    cum += counts[bins.len()];
    rows.push(vec![
        t("기타"),
        n(counts[bins.len()] as f64),
        n(cum as f64 / total * 100.0),
    ]);
    let last_r = (rows.len() - 1) as u32;
    Ok(AnalysisOutput {
        title: "히스토그램".into(),
        rows,
        chart_hint: req.chart_output.then(|| AnalysisChartHint {
            chart_type: "column",
            title: "히스토그램".into(),
            r1: 0,
            c1: 0,
            r2: last_r,
            c2: 1,
        }),
    })
}

pub(super) fn moving_average(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let data = extract_single_series(wb, &req.input_range, req.labels, "데이터", cancel)?;
    let k = req.interval;
    if k < 1 || k > data.values.len() {
        return Err(WhatIfError::Invalid(
            "이동 평균 간격은 1 이상이며 데이터 길이 이하여야 합니다.".into(),
        ));
    }
    let mut rows = vec![vec![h(&data.label), h("예측"), h("표준 오차")]];
    let mut preds: Vec<Option<f64>> = Vec::with_capacity(data.values.len());
    let mut running = 0.0;
    for (i, &x) in data.values.iter().enumerate() {
        running += x;
        if i >= k {
            running -= data.values[i - k];
        }
        let pred = (i + 1 >= k).then_some(running / k as f64);
        preds.push(pred);
        let se = if i + 1 >= 2 * k {
            let start_j = i + 1 - k;
            let sq: f64 = preds[start_j..=i]
                .iter()
                .zip(&data.values[start_j..=i])
                .filter_map(|(p, &v)| p.map(|pv| (v - pv).powi(2)))
                .sum();
            Some((sq / k as f64).sqrt())
        } else {
            None
        };
        rows.push(vec![
            n(x),
            pred.map_or_else(|| t("#N/A"), n),
            se.map_or_else(|| t("#N/A"), n),
        ]);
    }
    let last_r = (rows.len() - 1) as u32;
    Ok(AnalysisOutput {
        title: "이동 평균".into(),
        rows,
        chart_hint: req.chart_output.then(|| AnalysisChartHint {
            chart_type: "line",
            title: "이동 평균".into(),
            r1: 0,
            c1: 0,
            r2: last_r,
            c2: 1,
        }),
    })
}

pub(super) fn exponential_smoothing(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    if !req.damping.is_finite() || req.damping < 0.0 || req.damping > 1.0 {
        return Err(WhatIfError::Invalid(
            "감쇠 계수는 0과 1 사이의 값이어야 합니다.".into(),
        ));
    }
    let data = extract_single_series(wb, &req.input_range, req.labels, "데이터", cancel)?;
    if data.values.is_empty() {
        return Err(WhatIfError::Invalid("입력 데이터가 비어 있습니다.".into()));
    }
    let d = req.damping;
    let alpha = 1.0 - d;
    let mut rows = vec![vec![h(&data.label), h("예측"), h("표준 오차")]];
    let mut forecasts: Vec<Option<f64>> = Vec::with_capacity(data.values.len());
    for (i, &x) in data.values.iter().enumerate() {
        let f = if i == 0 {
            None
        } else if i == 1 {
            Some(data.values[0])
        } else {
            let prev_f = forecasts[i - 1].unwrap_or(data.values[0]);
            Some(alpha * data.values[i - 1] + d * prev_f)
        };
        forecasts.push(f);
        let se = if i >= 3 {
            let sq: f64 = forecasts[(i - 2)..=i]
                .iter()
                .zip(&data.values[(i - 2)..=i])
                .filter_map(|(fj, &v)| fj.map(|fv| (v - fv).powi(2)))
                .sum();
            Some((sq / 3.0).sqrt())
        } else {
            None
        };
        rows.push(vec![
            n(x),
            f.map_or_else(|| t("#N/A"), n),
            se.map_or_else(|| t("#N/A"), n),
        ]);
    }
    let last_r = (rows.len() - 1) as u32;
    Ok(AnalysisOutput {
        title: "지수 평활법".into(),
        rows,
        chart_hint: req.chart_output.then(|| AnalysisChartHint {
            chart_type: "line",
            title: "지수 평활법".into(),
            r1: 0,
            c1: 0,
            r2: last_r,
            c2: 1,
        }),
    })
}

pub(super) fn t_test_two_sample(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    equal_var: bool,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let alpha = check_alpha(req.alpha)?;
    if !req.hypothesized_mean_diff.is_finite() {
        return Err(WhatIfError::Invalid(
            "가설 평균차는 유한한 숫자여야 합니다.".into(),
        ));
    }
    let r2 = req
        .input_range_2
        .as_ref()
        .ok_or_else(|| WhatIfError::Invalid("변수 2 입력 범위가 필요합니다.".into()))?;
    let s1 = extract_single_series(wb, &req.input_range, req.labels, "변수 1", cancel)?;
    let s2 = extract_single_series(wb, r2, req.labels, "변수 2", cancel)?;
    if s1.values.len() < 2 || s2.values.len() < 2 {
        return Err(WhatIfError::Invalid(
            "t-검정에는 각 변수에 2개 이상의 관측치가 필요합니다.".into(),
        ));
    }
    let (n1, n2) = (s1.values.len() as f64, s2.values.len() as f64);
    let (m1, m2) = (mean(&s1.values), mean(&s2.values));
    let (v1, v2) = (
        sample_variance(&s1.values, m1),
        sample_variance(&s2.values, m2),
    );
    let (df, se, pooled) = if equal_var {
        let df = n1 + n2 - 2.0;
        let sp2 = ((n1 - 1.0) * v1 + (n2 - 1.0) * v2) / df;
        let se = (sp2 * (1.0 / n1 + 1.0 / n2)).sqrt();
        (df, se, Some(sp2))
    } else {
        let a = v1 / n1;
        let b = v2 / n2;
        let se = (a + b).sqrt();
        let df = if a + b > 0.0 {
            ((a + b).powi(2) / (a * a / (n1 - 1.0) + b * b / (n2 - 1.0)))
                .round()
                .max(1.0)
        } else {
            1.0
        };
        (df, se, None)
    };
    if se <= 0.0 {
        return Err(WhatIfError::Invalid(
            "표준 오차가 0이라 t 통계량을 계산할 수 없습니다.".into(),
        ));
    }
    let t_stat = (m1 - m2 - req.hypothesized_mean_diff) / se;
    let p_one = t_dist_rt(t_stat, df)?;
    let t_crit_one = t_inv_rt(alpha, df)?;
    let p_two = t_dist_2t(t_stat, df)?;
    let t_crit_two = t_inv_2t(alpha, df)?;
    let title = if equal_var {
        "t-검정: 등분산 가정 두 집단"
    } else {
        "t-검정: 이분산 가정 두 집단"
    };
    let mut rows = vec![
        vec![h(title)],
        vec![],
        vec![AnalysisCell::Empty, h(&s1.label), h(&s2.label)],
        vec![t("평균"), n(m1), n(m2)],
        vec![t("분산"), n(v1), n(v2)],
        vec![t("관측수"), n(n1), n(n2)],
    ];
    if let Some(sp2) = pooled {
        rows.push(vec![t("풀링된 분산"), n(sp2)]);
    }
    rows.extend([
        vec![t("가설 평균차"), n(req.hypothesized_mean_diff)],
        vec![t("자유도"), n(df)],
        vec![t("t 통계량"), n(t_stat)],
        vec![t("P(T<=t) 단측 검정"), n(p_one)],
        vec![t("t 기각치 단측 검정"), n(t_crit_one)],
        vec![t("P(T<=t) 양측 검정"), n(p_two)],
        vec![t("t 기각치 양측 검정"), n(t_crit_two)],
    ]);
    Ok(AnalysisOutput {
        title: title.into(),
        rows,
        chart_hint: None,
    })
}

pub(super) fn t_test_paired(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let alpha = check_alpha(req.alpha)?;
    if !req.hypothesized_mean_diff.is_finite() {
        return Err(WhatIfError::Invalid(
            "가설 평균차는 유한한 숫자여야 합니다.".into(),
        ));
    }
    let r2 = req
        .input_range_2
        .as_ref()
        .ok_or_else(|| WhatIfError::Invalid("변수 2 입력 범위가 필요합니다.".into()))?;
    let s1 = extract_aligned_single_series(wb, &req.input_range, req.labels, "변수 1", cancel)?;
    let s2 = extract_aligned_single_series(wb, r2, req.labels, "변수 2", cancel)?;
    if s1.values.len() != s2.values.len() {
        return Err(WhatIfError::Invalid(
            "쌍체 t-검정은 두 입력 범위의 크기가 같아야 합니다.".into(),
        ));
    }
    let mut xs = Vec::with_capacity(s1.values.len());
    let mut ys = Vec::with_capacity(s2.values.len());
    for (&a, &b) in s1.values.iter().zip(&s2.values) {
        if let (Some(x), Some(y)) = (a, b) {
            xs.push(x);
            ys.push(y);
        }
    }
    if xs.len() < 2 {
        return Err(WhatIfError::Invalid(
            "쌍체 t-검정은 양쪽 모두 유효한 숫자 쌍이 2개 이상 필요합니다.".into(),
        ));
    }
    let n_obs = xs.len() as f64;
    let (m1, m2) = (mean(&xs), mean(&ys));
    let (v1, v2) = (sample_variance(&xs, m1), sample_variance(&ys, m2));
    let diffs: Vec<f64> = xs.iter().zip(&ys).map(|(a, b)| a - b).collect();
    let md = mean(&diffs);
    let vd = sample_variance(&diffs, md);
    let se = (vd / n_obs).sqrt();
    if se <= 0.0 {
        return Err(WhatIfError::Invalid(
            "차이 분산이 0이라 t 통계량을 계산할 수 없습니다.".into(),
        ));
    }
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for (&a, &b) in xs.iter().zip(&ys) {
        let dx = a - m1;
        let dy = b - m2;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    let corr = if dx2 * dy2 > 0.0 {
        (num / (dx2 * dy2).sqrt()).clamp(-1.0, 1.0)
    } else {
        f64::NAN
    };
    let df = n_obs - 1.0;
    let t_stat = (md - req.hypothesized_mean_diff) / se;
    let rows = vec![
        vec![h("t-검정: 쌍체 두 집단")],
        vec![],
        vec![AnalysisCell::Empty, h(&s1.label), h(&s2.label)],
        vec![t("평균"), n(m1), n(m2)],
        vec![t("분산"), n(v1), n(v2)],
        vec![t("관측수"), n(n_obs), n(n_obs)],
        vec![t("피어슨 상관계수"), n(corr)],
        vec![t("가설 평균차"), n(req.hypothesized_mean_diff)],
        vec![t("자유도"), n(df)],
        vec![t("t 통계량"), n(t_stat)],
        vec![t("P(T<=t) 단측 검정"), n(t_dist_rt(t_stat, df)?)],
        vec![t("t 기각치 단측 검정"), n(t_inv_rt(alpha, df)?)],
        vec![t("P(T<=t) 양측 검정"), n(t_dist_2t(t_stat, df)?)],
        vec![t("t 기각치 양측 검정"), n(t_inv_2t(alpha, df)?)],
    ];
    Ok(AnalysisOutput {
        title: "t-검정: 쌍체 두 집단".into(),
        rows,
        chart_hint: None,
    })
}

pub(super) fn f_test(
    wb: &WorkbookEngine,
    req: &AnalysisRequest,
    cancel: Option<&AtomicBool>,
) -> Result<AnalysisOutput, WhatIfError> {
    let alpha = check_alpha(req.alpha)?;
    let r2 = req
        .input_range_2
        .as_ref()
        .ok_or_else(|| WhatIfError::Invalid("변수 2 입력 범위가 필요합니다.".into()))?;
    let s1 = extract_single_series(wb, &req.input_range, req.labels, "변수 1", cancel)?;
    let s2 = extract_single_series(wb, r2, req.labels, "변수 2", cancel)?;
    if s1.values.len() < 2 || s2.values.len() < 2 {
        return Err(WhatIfError::Invalid(
            "F-검정에는 각 변수에 2개 이상의 관측치가 필요합니다.".into(),
        ));
    }
    let (n1, n2) = (s1.values.len() as f64, s2.values.len() as f64);
    let (m1, m2) = (mean(&s1.values), mean(&s2.values));
    let (v1, v2) = (
        sample_variance(&s1.values, m1),
        sample_variance(&s2.values, m2),
    );
    if v2 <= 0.0 || v1 <= 0.0 {
        return Err(WhatIfError::Invalid(
            "분산이 0이라 F-검정을 수행할 수 없습니다.".into(),
        ));
    }
    let (df1, df2) = (n1 - 1.0, n2 - 1.0);
    let f_stat = v1 / v2;
    let (p_one, f_crit) = if f_stat >= 1.0 {
        (f_dist_rt(f_stat, df1, df2)?, f_inv_rt(alpha, df1, df2)?)
    } else {
        (
            1.0 - f_dist_rt(f_stat, df1, df2)?,
            f_inv_rt(1.0 - alpha, df1, df2)?,
        )
    };
    let rows = vec![
        vec![h("F-검정: 분산에 대한 두 집단")],
        vec![],
        vec![AnalysisCell::Empty, h(&s1.label), h(&s2.label)],
        vec![t("평균"), n(m1), n(m2)],
        vec![t("분산"), n(v1), n(v2)],
        vec![t("관측수"), n(n1), n(n2)],
        vec![t("자유도"), n(df1), n(df2)],
        vec![t("F 비"), n(f_stat)],
        vec![t("P(F<=f) 단측 검정"), n(p_one)],
        vec![t("F 기각치 단측 검정"), n(f_crit)],
    ];
    Ok(AnalysisOutput {
        title: "F-검정: 분산에 대한 두 집단".into(),
        rows,
        chart_hint: None,
    })
}
