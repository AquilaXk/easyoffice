//! Structured JSON codec for native WordprocessingML chart blocks (`RichBlock::Chart`, PD-427 / PD-474).

use std::fmt::Write;

use easyoffice_formats::json_out::push_json_string as push_json_str;
use easyoffice_formats::{
    ChartKind, ChartLegendPos, EasyOfficeError, RichDocChart, RichDocChartSeries,
    RichDocChartValue, StrictJsonValue, DEFAULT_DOC_CHART_HEIGHT_EMU, DEFAULT_DOC_CHART_WIDTH_EMU,
    MAX_ALT_TEXT_BYTES, MAX_DOC_CHARTS, MAX_DOC_CHART_CATEGORIES, MAX_DOC_CHART_EMU,
    MAX_DOC_CHART_SERIES, MAX_DOC_CHART_TEXT_BYTES, MIN_DOC_CHART_EMU,
};

use super::{as_array, as_object, field, invalid, opt_bounded, opt_str, JsonObject};

fn parse_chart_kind(raw: &str) -> Option<ChartKind> {
    match raw.trim() {
        "column" | "col" => Some(ChartKind::Column),
        "bar" => Some(ChartKind::Bar),
        "line" => Some(ChartKind::Line),
        "pie" => Some(ChartKind::Pie),
        "scatter" => Some(ChartKind::Scatter),
        "doughnut" => Some(ChartKind::Doughnut),
        "radar" => Some(ChartKind::Radar),
        "bubble" => Some(ChartKind::Bubble),
        "stock" => Some(ChartKind::Stock),
        "combo" => Some(ChartKind::Combo),
        _ => None,
    }
}

fn chart_kind_wire(kind: ChartKind) -> &'static str {
    match kind {
        ChartKind::Column => "column",
        ChartKind::Bar => "bar",
        ChartKind::Line => "line",
        ChartKind::Pie => "pie",
        ChartKind::Scatter => "scatter",
        ChartKind::Doughnut => "doughnut",
        ChartKind::Radar => "radar",
        ChartKind::Bubble => "bubble",
        ChartKind::Stock => "stock",
        ChartKind::Combo => "combo",
    }
}

fn parse_legend(raw: Option<&str>) -> Result<ChartLegendPos, EasyOfficeError> {
    match raw.map(str::trim) {
        None | Some("") | Some("right") => Ok(ChartLegendPos::Right),
        Some("bottom") => Ok(ChartLegendPos::Bottom),
        Some("top") => Ok(ChartLegendPos::Top),
        Some("left") => Ok(ChartLegendPos::Left),
        Some("none") => Ok(ChartLegendPos::None),
        Some(other) => Err(invalid(format!(
            "구조화 저장: 알 수 없는 차트 범례 위치 '{other}'"
        ))),
    }
}

fn legend_wire(pos: ChartLegendPos) -> &'static str {
    match pos {
        ChartLegendPos::Right => "right",
        ChartLegendPos::Bottom => "bottom",
        ChartLegendPos::Top => "top",
        ChartLegendPos::Left => "left",
        ChartLegendPos::None => "none",
    }
}

fn checked_text(raw: &str, key: &str, max_bytes: usize) -> Result<String, EasyOfficeError> {
    let trimmed = raw.trim();
    if trimmed.len() > max_bytes || trimmed.chars().any(char::is_control) {
        return Err(invalid(format!(
            "구조화 저장: '{key}'가 허용 길이를 초과했거나 제어 문자를 포함합니다."
        )));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn parse_doc_chart(
    obj: &JsonObject,
    chart_count: &mut usize,
) -> Result<RichDocChart, EasyOfficeError> {
    *chart_count += 1;
    if *chart_count > MAX_DOC_CHARTS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "구조화 저장: 문서 차트 수가 상한({MAX_DOC_CHARTS}개)을 초과했습니다."
        )));
    }
    let kind_raw = opt_str(obj, "chartType")?.unwrap_or("column");
    let kind = parse_chart_kind(kind_raw)
        .ok_or_else(|| invalid(format!("구조화 저장: 알 수 없는 차트 종류 '{kind_raw}'")))?;
    let title = checked_text(
        opt_str(obj, "title")?.unwrap_or(""),
        "chart.title",
        MAX_DOC_CHART_TEXT_BYTES,
    )?;
    let legend = parse_legend(opt_str(obj, "legend")?)?;
    let alt = match opt_str(obj, "alt")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(a) => Some(checked_text(a, "chart.alt", MAX_ALT_TEXT_BYTES)?),
    };
    let width_emu = opt_bounded(
        obj,
        "widthEmu",
        i64::from(MIN_DOC_CHART_EMU),
        i64::from(MAX_DOC_CHART_EMU),
    )?
    .map_or(DEFAULT_DOC_CHART_WIDTH_EMU, |v| v as u32);
    let height_emu = opt_bounded(
        obj,
        "heightEmu",
        i64::from(MIN_DOC_CHART_EMU),
        i64::from(MAX_DOC_CHART_EMU),
    )?
    .map_or(DEFAULT_DOC_CHART_HEIGHT_EMU, |v| v as u32);

    let raw_cats = field(obj, "categories")
        .ok_or_else(|| invalid("구조화 저장: 'chart.categories'가 필요합니다."))?;
    let cat_items = as_array(raw_cats, "chart.categories")?;
    if cat_items.is_empty() || cat_items.len() > MAX_DOC_CHART_CATEGORIES {
        return Err(invalid(format!(
            "구조화 저장: 'chart.categories'는 1~{MAX_DOC_CHART_CATEGORIES}개여야 합니다."
        )));
    }
    let mut categories = Vec::with_capacity(cat_items.len());
    for item in cat_items {
        let s = item.as_str().ok_or_else(|| {
            invalid("구조화 저장: 'chart.categories' 항목은 문자열이어야 합니다.")
        })?;
        let clean = checked_text(s, "chart.categories", MAX_DOC_CHART_TEXT_BYTES)?;
        if clean.is_empty() {
            return Err(invalid(
                "구조화 저장: 'chart.categories' 항목은 비어 있을 수 없습니다.",
            ));
        }
        categories.push(clean);
    }

    let raw_series =
        field(obj, "series").ok_or_else(|| invalid("구조화 저장: 'chart.series'가 필요합니다."))?;
    let ser_items = as_array(raw_series, "chart.series")?;
    if ser_items.is_empty() || ser_items.len() > MAX_DOC_CHART_SERIES {
        return Err(invalid(format!(
            "구조화 저장: 'chart.series'는 1~{MAX_DOC_CHART_SERIES}개여야 합니다."
        )));
    }
    let mut series = Vec::with_capacity(ser_items.len());
    for item in ser_items {
        let s_obj = as_object(item, "chart.series")?;
        let name = checked_text(
            opt_str(s_obj, "name")?.unwrap_or(""),
            "chart.series.name",
            MAX_DOC_CHART_TEXT_BYTES,
        )?;
        if name.is_empty() {
            return Err(invalid("구조화 저장: 'chart.series.name'이 비어 있습니다."));
        }
        let raw_vals = field(s_obj, "values")
            .ok_or_else(|| invalid("구조화 저장: 'chart.series.values'가 필요합니다."))?;
        let val_items = as_array(raw_vals, "chart.series.values")?;
        if val_items.is_empty() || val_items.len() > MAX_DOC_CHART_CATEGORIES {
            return Err(invalid(format!(
                "구조화 저장: 'chart.series.values'는 1~{MAX_DOC_CHART_CATEGORIES}개여야 합니다."
            )));
        }
        let mut values = Vec::with_capacity(val_items.len());
        for v in val_items {
            let num = match v {
                StrictJsonValue::Number(t) => t
                    .parse::<f64>()
                    .ok()
                    .and_then(RichDocChartValue::new)
                    .ok_or_else(|| {
                        invalid("구조화 저장: 'chart.series.values'는 유한한 숫자여야 합니다.")
                    })?,
                _ => {
                    return Err(invalid(
                        "구조화 저장: 'chart.series.values' 항목은 숫자여야 합니다.",
                    ))
                }
            };
            values.push(num);
        }
        series.push(RichDocChartSeries { name, values });
    }

    let chart = RichDocChart {
        kind,
        title,
        legend,
        categories,
        series,
        alt,
        width_emu,
        height_emu,
    };
    if !chart.is_valid() {
        return Err(invalid(
            "구조화 저장: 차트 데이터가 허용 범위를 벗어났습니다.",
        ));
    }
    Ok(chart)
}

pub(crate) fn write_doc_chart(out: &mut String, chart: &RichDocChart) {
    let _ = write!(
        out,
        "{{\"type\":\"chart\",\"chartType\":\"{}\",\"title\":",
        chart_kind_wire(chart.kind)
    );
    push_json_str(out, &chart.title);
    let _ = write!(
        out,
        ",\"legend\":\"{}\",\"widthEmu\":{},\"heightEmu\":{},\"categories\":[",
        legend_wire(chart.legend),
        chart.width_emu,
        chart.height_emu
    );
    for (idx, cat) in chart.categories.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_json_str(out, cat);
    }
    out.push_str("],\"series\":[");
    for (s_idx, ser) in chart.series.iter().enumerate() {
        if s_idx > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_json_str(out, &ser.name);
        out.push_str(",\"values\":[");
        for (v_idx, val) in ser.values.iter().enumerate() {
            if v_idx > 0 {
                out.push(',');
            }
            let _ = write!(out, "{}", val.get());
        }
        out.push_str("]}");
    }
    out.push(']');
    if let Some(alt) = chart.alt.as_deref().filter(|a| !a.is_empty()) {
        out.push_str(",\"alt\":");
        push_json_str(out, alt);
    }
    out.push('}');
}
