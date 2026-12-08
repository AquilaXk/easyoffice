//! DrawingML plot group schemas (`ECMA-376 Part 1 §21.2.2`) shared by XLSX and PPTX chart writers (`PD-402`).
//!
//! Each [`ChartKind`] maps to one plot group except `ChartKind::Combo`, which pairs a bar plot group
//! for series `0` with a line plot group for series `1..n` sharing the same category and value axes.
//! For `ChartKind::Stock`, four or more series emit open-high-low-close (`c:upDownBars` +
//! `c:hiLowLines`), while fewer emit high-low-close (`c:hiLowLines`).

use std::fmt::Write;

use crate::ooxml_presentation::{AX_ID_CAT, AX_ID_VAL};
use crate::sheet_chart::{ChartKind, MAX_CHART_TEXT_BYTES, MAX_SERIES_PER_CHART};
use crate::XmlSanitizer;

/// Secondary category and value axis DrawingML IDs for combo charts (`ECMA-376 §21.2.2`, PD-476).
pub(crate) const AX_ID_CAT2: &str = "64058880";
pub(crate) const AX_ID_VAL2: &str = "64057776";

/// Per-series chart type inside a combo chart (`PD-476`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComboSeriesKind {
    #[default]
    Column,
    Line,
    Area,
}

impl ComboSeriesKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Column => "column",
            Self::Line => "line",
            Self::Area => "area",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("column") || t.eq_ignore_ascii_case("col") {
            Some(Self::Column)
        } else if t.eq_ignore_ascii_case("line") {
            Some(Self::Line)
        } else if t.eq_ignore_ascii_case("area") {
            Some(Self::Area)
        } else {
            None
        }
    }
}

/// Per-series configuration inside a combo chart: chart kind + optional secondary value axis (`PD-476`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ComboSeriesSpec {
    pub kind: ComboSeriesKind,
    pub secondary_axis: bool,
}

/// Ordered plot group emitted for a combo chart (`PD-476`).
#[derive(Debug, Clone)]
pub(crate) struct ComboPlotGroup {
    pub tag: &'static str,
    pub header: &'static str,
    pub tail: &'static str,
    pub indices: Vec<usize>,
    pub secondary_axis: bool,
}

/// Finite axis bound stored as normalized IEEE-754 bits so [`SheetChart`] keeps sound `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChartAxisBound(u64);

impl ChartAxisBound {
    pub fn new(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let normalized = if value == 0.0 { 0.0 } else { value };
        Some(Self(normalized.to_bits()))
    }

    #[inline]
    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}

/// Axis titles, value bounds, gridlines, data-label, and combo series options of a spreadsheet chart (`PD-419`, `PD-476`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartFormatOptions {
    pub x_axis_title: String,
    pub y_axis_title: String,
    pub y_min: Option<ChartAxisBound>,
    pub y_max: Option<ChartAxisBound>,
    pub show_gridlines: bool,
    pub show_data_labels: bool,
    pub show_data_label_cat: bool,
    pub show_data_label_pct: bool,
    pub combo_series: Vec<ComboSeriesSpec>,
}

impl Default for ChartFormatOptions {
    fn default() -> Self {
        Self {
            x_axis_title: String::new(),
            y_axis_title: String::new(),
            y_min: None,
            y_max: None,
            show_gridlines: true,
            show_data_labels: false,
            show_data_label_cat: false,
            show_data_label_pct: false,
            combo_series: Vec::new(),
        }
    }
}

impl ChartFormatOptions {
    #[inline]
    pub fn any_data_labels(&self) -> bool {
        self.show_data_labels || self.show_data_label_cat || self.show_data_label_pct
    }

    pub fn is_default(&self) -> bool {
        self.x_axis_title.is_empty()
            && self.y_axis_title.is_empty()
            && self.y_min.is_none()
            && self.y_max.is_none()
            && self.show_gridlines
            && !self.any_data_labels()
            && self.combo_series.is_empty()
    }

    pub fn within_bounds(&self) -> bool {
        self.x_axis_title.len() <= MAX_CHART_TEXT_BYTES
            && self.y_axis_title.len() <= MAX_CHART_TEXT_BYTES
            && self.combo_series.len() <= MAX_SERIES_PER_CHART
            && match (self.y_min, self.y_max) {
                (Some(lo), Some(hi)) => {
                    let span = hi.get() - lo.get();
                    lo.get() < hi.get() && span.is_finite() && span > 0.0
                }
                _ => true,
            }
    }

    /// Formats a chart data label combining enabled category, value, and percentage fields.
    pub(crate) fn format_label(
        &self,
        val: f64,
        cat: Option<&str>,
        pct: Option<f64>,
        fmt_num: impl Fn(f64) -> String,
    ) -> Option<String> {
        if !self.any_data_labels() {
            return None;
        }
        let mut parts: Vec<String> = Vec::with_capacity(3);
        if self.show_data_label_cat {
            if let Some(c) = cat.filter(|s| !s.trim().is_empty()) {
                parts.push(c.trim().to_string());
            }
        }
        if self.show_data_labels && val.is_finite() {
            parts.push(fmt_num(val));
        }
        if self.show_data_label_pct {
            if let Some(p) = pct.filter(|p| p.is_finite()) {
                let pct10 = (p * 1000.0).round() / 10.0;
                if pct10.is_finite() {
                    parts.push(format!("{pct10}%"));
                }
            }
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// Axis configuration attached to a plot group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axes {
    /// Pie and doughnut charts have no axes.
    None,
    /// Category axis paired with value axis and explicit DrawingML `c:axPos` sides.
    CatVal {
        cat_pos: &'static str,
        val_pos: &'static str,
    },
    /// Dual value axes for scatter and bubble charts.
    ValVal,
}

/// One DrawingML `<c:*Chart>` plot group descriptor.
#[derive(Debug, Clone)]
pub(crate) struct PlotGroup {
    pub tag: &'static str,
    pub header: &'static str,
    pub tail: &'static str,
    pub series: std::ops::Range<usize>,
    pub has_axes: bool,
}

pub(crate) const MAX_STOCK_SERIES: usize = 4;

const COL_HEADER: &str = "<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>";
const BAR_HEADER: &str = "<c:barDir val=\"bar\"/><c:grouping val=\"clustered\"/>";
const STOCK_HLC_TAIL: &str = "<c:hiLowLines/>";
const STOCK_OHLC_TAIL: &str =
    "<c:hiLowLines/><c:upDownBars><c:gapWidth val=\"150\"/><c:upBars/><c:downBars/></c:upDownBars>";

/// Unstyled `<c:spPr>` and `<c:marker>` emitted for stock chart series.
pub(crate) const STOCK_SERIES_LOOK: &str =
    "<c:spPr><a:ln w=\"19050\"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val=\"none\"/></c:marker>";

#[inline]
pub(crate) const fn axes_of(kind: ChartKind) -> Axes {
    match kind {
        ChartKind::Pie | ChartKind::Doughnut => Axes::None,
        ChartKind::Scatter | ChartKind::Bubble => Axes::ValVal,
        ChartKind::Bar => Axes::CatVal {
            cat_pos: "l",
            val_pos: "b",
        },
        _ => Axes::CatVal {
            cat_pos: "b",
            val_pos: "l",
        },
    }
}

/// Number of `<c:ser>` records written for `n` model series (`Bubble` consumes Y + size pairs).
#[inline]
pub(crate) const fn emitted_series(kind: ChartKind, n: usize) -> usize {
    if matches!(kind, ChartKind::Bubble) {
        n.div_ceil(2)
    } else {
        n
    }
}

/// Returns ordered DrawingML `<c:*Chart>` plot groups matching `ECMA-376 §21.2.2`.
pub(crate) fn plot_groups(kind: ChartKind, n: usize) -> Vec<PlotGroup> {
    let all = 0..emitted_series(kind, n);
    let single = |tag, header, tail, has_axes| {
        vec![PlotGroup {
            tag,
            header,
            tail,
            series: all.clone(),
            has_axes,
        }]
    };
    match kind {
        ChartKind::Column => single("c:barChart", COL_HEADER, "", true),
        ChartKind::Bar => single("c:barChart", BAR_HEADER, "", true),
        ChartKind::Line => single(
            "c:lineChart",
            "<c:grouping val=\"standard\"/>",
            "<c:marker val=\"1\"/>",
            true,
        ),
        ChartKind::Pie => single(
            "c:pieChart",
            "<c:varyColors val=\"1\"/>",
            "<c:firstSliceAng val=\"0\"/>",
            false,
        ),
        ChartKind::Doughnut => single(
            "c:doughnutChart",
            "<c:varyColors val=\"1\"/>",
            "<c:firstSliceAng val=\"0\"/><c:holeSize val=\"50\"/>",
            false,
        ),
        ChartKind::Scatter => single(
            "c:scatterChart",
            "<c:scatterStyle val=\"lineMarker\"/>",
            "",
            true,
        ),
        ChartKind::Radar => single(
            "c:radarChart",
            "<c:radarStyle val=\"marker\"/><c:varyColors val=\"0\"/>",
            "",
            true,
        ),
        ChartKind::Bubble => single(
            "c:bubbleChart",
            "<c:varyColors val=\"0\"/>",
            "<c:bubbleScale val=\"100\"/><c:showNegBubbles val=\"0\"/>",
            true,
        ),
        ChartKind::Stock => single(
            "c:stockChart",
            "",
            if n >= MAX_STOCK_SERIES {
                STOCK_OHLC_TAIL
            } else {
                STOCK_HLC_TAIL
            },
            true,
        ),
        ChartKind::Combo => {
            let split = n.min(1);
            vec![
                PlotGroup {
                    tag: "c:barChart",
                    header: COL_HEADER,
                    tail: "",
                    series: 0..split,
                    has_axes: true,
                },
                PlotGroup {
                    tag: "c:lineChart",
                    header: "<c:grouping val=\"standard\"/>",
                    tail: "<c:marker val=\"1\"/>",
                    series: split..n,
                    has_axes: true,
                },
            ]
        }
    }
}

/// Groups `0..n` combo series by `(kind, secondary_axis)` preserving original series order (`PD-476`).
/// When `specs` is shorter than `n`, missing entries fall back to PD-402 defaults (series 0 = column, rest = line, primary axis).
pub(crate) fn combo_plot_groups(specs: &[ComboSeriesSpec], n: usize) -> Vec<ComboPlotGroup> {
    let order = [
        (ComboSeriesKind::Column, false),
        (ComboSeriesKind::Column, true),
        (ComboSeriesKind::Area, false),
        (ComboSeriesKind::Area, true),
        (ComboSeriesKind::Line, false),
        (ComboSeriesKind::Line, true),
    ];
    let mut groups = Vec::new();
    for (kind, secondary_axis) in order {
        let indices: Vec<usize> = (0..n)
            .filter(|&i| {
                let spec = specs.get(i).copied().unwrap_or(ComboSeriesSpec {
                    kind: if i == 0 {
                        ComboSeriesKind::Column
                    } else {
                        ComboSeriesKind::Line
                    },
                    secondary_axis: false,
                });
                spec.kind == kind && spec.secondary_axis == secondary_axis
            })
            .collect();
        if indices.is_empty() {
            continue;
        }
        let (tag, header, tail) = match kind {
            ComboSeriesKind::Column => ("c:barChart", COL_HEADER, ""),
            ComboSeriesKind::Area => ("c:areaChart", "<c:grouping val=\"standard\"/>", ""),
            ComboSeriesKind::Line => (
                "c:lineChart",
                "<c:grouping val=\"standard\"/>",
                "<c:marker val=\"1\"/>",
            ),
        };
        groups.push(ComboPlotGroup {
            tag,
            header,
            tail,
            indices,
            secondary_axis,
        });
    }
    groups
}

/// Emits hidden secondary category axis (`AX_ID_CAT2`) and visible right secondary value axis (`AX_ID_VAL2`)
/// per `ECMA-376 §21.2.2` when any combo series plots on the secondary axis (`PD-476`).
pub(crate) fn secondary_axes_xml(has_secondary: bool) -> String {
    if !has_secondary {
        return String::new();
    }
    format!(
        "<c:catAx><c:axId val=\"{AX_ID_CAT2}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling>\
         <c:delete val=\"1\"/><c:axPos val=\"t\"/><c:crossAx val=\"{AX_ID_VAL2}\"/></c:catAx>\
         <c:valAx><c:axId val=\"{AX_ID_VAL2}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling>\
         <c:delete val=\"0\"/><c:axPos val=\"r\"/><c:crossAx val=\"{AX_ID_CAT2}\"/><c:crosses val=\"max\"/></c:valAx>"
    )
}

fn write_axis_title(xml: &mut String, title: &str) {
    if title.is_empty() {
        return;
    }
    let _ = write!(
        xml,
        "<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr>\
         <a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>",
        XmlSanitizer::escape(title)
    );
}

/// Emits `<c:dLbls>` inside a DrawingML plot group when any data-label option is enabled (`PD-419`).
pub(crate) fn data_labels_xml(format: &ChartFormatOptions) -> String {
    if !format.any_data_labels() {
        return String::new();
    }
    let val = u8::from(format.show_data_labels);
    let cat = u8::from(format.show_data_label_cat);
    let pct = u8::from(format.show_data_label_pct);
    format!(
        "<c:dLbls><c:showLegendKey val=\"0\"/><c:showVal val=\"{val}\"/>\
         <c:showCatName val=\"{cat}\"/><c:showSerName val=\"0\"/>\
         <c:showPercent val=\"{pct}\"/><c:showBubbleSize val=\"0\"/></c:dLbls>"
    )
}

/// Emits `<c:catAx>` / `<c:valAx>` XML inside `<c:plotArea>` per [`axes_of`] using default options.
pub(crate) fn axes_xml(kind: ChartKind) -> String {
    axes_xml_with_format(kind, &ChartFormatOptions::default())
}

/// Emits `<c:catAx>` / `<c:valAx>` XML inside `<c:plotArea>` carrying axis titles, scaling bounds,
/// and major gridline visibility (`PD-419`).
pub(crate) fn axes_xml_with_format(kind: ChartKind, format: &ChartFormatOptions) -> String {
    fn write_axis(
        tag: &str,
        id: &str,
        cross: &str,
        pos: &str,
        title: &str,
        scaling_bounds: (Option<ChartAxisBound>, Option<ChartAxisBound>),
        grid: bool,
    ) -> String {
        let mut out = String::with_capacity(256);
        let _ = write!(
            out,
            "<c:{tag}><c:axId val=\"{id}\"/><c:scaling><c:orientation val=\"minMax\"/>"
        );
        if let Some(hi) = scaling_bounds.1 {
            let _ = write!(out, "<c:max val=\"{}\"/>", hi.get());
        }
        if let Some(lo) = scaling_bounds.0 {
            let _ = write!(out, "<c:min val=\"{}\"/>", lo.get());
        }
        let _ = write!(
            out,
            "</c:scaling><c:delete val=\"0\"/><c:axPos val=\"{pos}\"/>"
        );
        if grid {
            out.push_str("<c:majorGridlines/>");
        }
        write_axis_title(&mut out, title);
        let _ = write!(out, "<c:crossAx val=\"{cross}\"/></c:{tag}>");
        out
    }
    let title_for_pos = |pos: &str| match pos {
        "b" | "t" => format.x_axis_title.as_str(),
        _ => format.y_axis_title.as_str(),
    };
    let val_bounds = (format.y_min, format.y_max);
    match axes_of(kind) {
        Axes::None => String::new(),
        Axes::CatVal { cat_pos, val_pos } => {
            write_axis(
                "catAx",
                AX_ID_CAT,
                AX_ID_VAL,
                cat_pos,
                title_for_pos(cat_pos),
                (None, None),
                false,
            ) + &write_axis(
                "valAx",
                AX_ID_VAL,
                AX_ID_CAT,
                val_pos,
                title_for_pos(val_pos),
                val_bounds,
                format.show_gridlines,
            )
        }
        Axes::ValVal => {
            write_axis(
                "valAx",
                AX_ID_CAT,
                AX_ID_VAL,
                "b",
                &format.x_axis_title,
                (None, None),
                false,
            ) + &write_axis(
                "valAx",
                AX_ID_VAL,
                AX_ID_CAT,
                "l",
                &format.y_axis_title,
                val_bounds,
                format.show_gridlines,
            )
        }
    }
}

/// Axis scale bounds and tick values guaranteed to have finite `min < max`, finite positive span,
/// and finite ticks within `[min, max]`.
pub(crate) struct NiceScale {
    pub min: f64,
    pub max: f64,
    pub ticks: Vec<f64>,
}

fn nice_num(range: f64, round: bool) -> f64 {
    if !range.is_finite() || range <= 0.0 {
        return 1.0;
    }
    let pow10 = 10.0_f64.powf(range.log10().floor());
    if !pow10.is_finite() || pow10 <= 0.0 {
        return range;
    }
    let frac = range / pow10;
    let nice = if round {
        if frac < 1.5 {
            1.0
        } else if frac < 3.0 {
            2.0
        } else if frac < 7.0 {
            5.0
        } else {
            10.0
        }
    } else if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    let out = nice * pow10;
    if out.is_finite() && out > 0.0 {
        out
    } else {
        range
    }
}

fn default_scale() -> NiceScale {
    NiceScale {
        min: 0.0,
        max: 1.0,
        ticks: vec![0.0, 0.25, 0.5, 0.75, 1.0],
    }
}

fn linear_scale(lo: f64, hi: f64, max_ticks: usize) -> Option<NiceScale> {
    let span = hi - lo;
    if !lo.is_finite() || !hi.is_finite() || !span.is_finite() || span <= 0.0 {
        return None;
    }
    let count = max_ticks.max(2);
    let step = span / (count - 1) as f64;
    if !step.is_finite() || step <= 0.0 {
        return None;
    }
    let eps = step * 1e-9;
    let mut ticks = Vec::with_capacity(count);
    for k in 0..count {
        let raw = match k {
            0 => lo,
            i if i + 1 == count => hi,
            i => (lo + step * i as f64).clamp(lo, hi),
        };
        let v = if raw.abs() < eps { 0.0 } else { raw };
        if !v.is_finite() {
            return None;
        }
        if ticks.last().is_none_or(|&prev| v > prev) {
            ticks.push(v);
        }
    }
    (ticks.len() >= 2).then_some(NiceScale {
        min: lo,
        max: hi,
        ticks,
    })
}

/// Maps `val` onto `[0.0, 1.0]` over `[min, min + span]`, returning `0.0` if inputs are invalid.
#[inline]
pub(crate) fn norm_ratio(val: f64, min: f64, span: f64) -> f64 {
    if !val.is_finite() || !min.is_finite() || !span.is_finite() || span <= 0.0 {
        return 0.0;
    }
    let r = (val - min) / span;
    if r.is_nan() {
        0.0
    } else {
        r.clamp(0.0, 1.0)
    }
}

pub(crate) fn build_nice_scale(raw_min: f64, raw_max: f64, max_ticks: usize) -> NiceScale {
    if !raw_min.is_finite() || !raw_max.is_finite() {
        return default_scale();
    }
    let (mut lo, mut hi) = if raw_min <= raw_max {
        (raw_min, raw_max)
    } else {
        (raw_max, raw_min)
    };
    if lo == hi {
        if lo == 0.0 {
            (lo, hi) = (0.0, 1.0);
        } else if lo > 0.0 {
            lo = 0.0;
        } else {
            hi = 0.0;
        }
    }
    let raw_span = hi - lo;
    if !raw_span.is_finite() || raw_span <= 0.0 {
        return default_scale();
    }
    let range = nice_num(raw_span, false);
    let step = nice_num(range / (max_ticks.saturating_sub(1).max(1) as f64), true);
    let nice_min = (lo / step).floor() * step;
    let nice_max = (hi / step).ceil() * step;
    let nice_span = nice_max - nice_min;
    let steps_f = (nice_span / step).round();
    if !step.is_finite()
        || step <= 0.0
        || !nice_min.is_finite()
        || !nice_max.is_finite()
        || !nice_span.is_finite()
        || nice_span <= 0.0
        || !steps_f.is_finite()
        || !(1.0..=16.0).contains(&steps_f)
        || !(nice_min + step > nice_min && nice_max - step < nice_max)
    {
        return linear_scale(lo, hi, max_ticks).unwrap_or_else(default_scale);
    }
    let steps = steps_f as usize;
    let eps = step * 1e-9;
    let mut ticks = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let raw = if i == 0 {
            nice_min
        } else if i == steps {
            nice_max
        } else {
            (nice_min + step * i as f64).clamp(nice_min, nice_max)
        };
        let v = if raw.abs() < eps { 0.0 } else { raw };
        if !v.is_finite() || ticks.last().is_some_and(|&prev| v <= prev) {
            return linear_scale(lo, hi, max_ticks).unwrap_or_else(default_scale);
        }
        ticks.push(v);
    }
    if ticks.len() < 2 {
        return linear_scale(lo, hi, max_ticks).unwrap_or_else(default_scale);
    }
    NiceScale {
        min: nice_min,
        max: nice_max,
        ticks,
    }
}

pub(crate) fn scale_with_format(
    raw_min: f64,
    raw_max: f64,
    max_ticks: usize,
    fmt: &ChartFormatOptions,
) -> NiceScale {
    let base = build_nice_scale(raw_min, raw_max, max_ticks);
    let (lo_opt, hi_opt) = (fmt.y_min.map(|b| b.get()), fmt.y_max.map(|b| b.get()));
    if lo_opt.is_none() && hi_opt.is_none() {
        return base;
    }
    let pad = |v: f64| 1.0_f64.max(v.abs() * 0.1);
    let lo = match (lo_opt, hi_opt) {
        (Some(l), _) => l,
        (None, Some(h)) if base.min >= h => h - pad(h),
        _ => base.min,
    };
    let hi = match (lo_opt, hi_opt) {
        (_, Some(h)) => h,
        (Some(l), None) if base.max <= l => l + pad(l),
        _ => base.max,
    };
    linear_scale(lo, hi, max_ticks).unwrap_or(base)
}

pub(crate) fn format_tick(v: f64) -> String {
    if !v.is_finite() || v == 0.0 {
        return "0".to_string();
    }
    if (v - v.round()).abs() < 1e-6 && v.abs() >= 1.0 && v.abs() < 1e12 {
        return format!("{}", v.round() as i64);
    }
    if v.abs() < 1e-2 || v.abs() >= 1e15 {
        return format!("{v:.2e}");
    }
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_groups_over_all_its_series() {
        for kind in ChartKind::ALL {
            let groups = plot_groups(kind, 5);
            let covered: usize = groups.iter().map(|g| g.series.len()).sum();
            assert_eq!(covered, emitted_series(kind, 5), "{kind:?}");
            assert!(!groups.is_empty());
        }
        assert_eq!(emitted_series(ChartKind::Bubble, 3), 2);
        let combo = plot_groups(ChartKind::Combo, 3);
        assert_eq!(
            (combo[0].series.clone(), combo[1].series.clone()),
            (0..1, 1..3)
        );
        assert!(plot_groups(ChartKind::Stock, 4)[0]
            .tail
            .contains("upDownBars"));
        assert!(!plot_groups(ChartKind::Stock, 3)[0]
            .tail
            .contains("upDownBars"));
        assert_eq!(plot_groups(ChartKind::Combo, 0)[0].series, 0..0);
    }

    #[test]
    fn scale_with_format_and_build_nice_scale_guard_non_finite_spans() {
        let assert_scale_safe = |label: &str, s: &NiceScale| {
            let span = s.max - s.min;
            assert!(s.min.is_finite(), "{label}: min not finite");
            assert!(s.max.is_finite(), "{label}: max not finite");
            assert!(
                span.is_finite() && span > 0.0,
                "{label}: invalid span {span}"
            );
            assert!(!s.ticks.is_empty(), "{label}: empty ticks");
            for &t in &s.ticks {
                assert!(t.is_finite(), "{label}: tick {t} not finite");
                assert!(
                    (t - s.min).is_finite(),
                    "{label}: tick {t} - min {} overflowed",
                    s.min
                );
            }
        };

        // Direct bypassed double-bound overflow: -1e308..1e308.
        let overflow_fmt = ChartFormatOptions {
            y_min: ChartAxisBound::new(-1e308),
            y_max: ChartAxisBound::new(1e308),
            ..ChartFormatOptions::default()
        };
        assert!(!overflow_fmt.within_bounds());
        assert_scale_safe(
            "bypassed_overflow_bounds",
            &scale_with_format(0.0, 100.0, 5, &overflow_fmt),
        );

        // Single bound + extreme cell value producing infinite span with base.
        let single_min = ChartFormatOptions {
            y_min: ChartAxisBound::new(-1e308),
            ..ChartFormatOptions::default()
        };
        assert_scale_safe(
            "single_min_extreme_pos",
            &scale_with_format(5e307, 1e308, 5, &single_min),
        );
        let single_max = ChartFormatOptions {
            y_max: ChartAxisBound::new(1e308),
            ..ChartFormatOptions::default()
        };
        assert_scale_safe(
            "single_max_extreme_neg",
            &scale_with_format(-1e308, -5e307, 5, &single_max),
        );

        // Extreme data values directly in build_nice_scale.
        for (label, lo, hi) in [
            ("extreme_both", -1e308, 1e308),
            ("near_max_narrow", 1.79e308, 1.797e308),
            ("half_to_1_5e308", 0.0, 1.5e308),
            ("subnormal", 1e-322, 2e-322),
            ("nan_inputs", f64::NAN, 10.0),
            ("inf_inputs", f64::NEG_INFINITY, f64::INFINITY),
        ] {
            assert_scale_safe(label, &build_nice_scale(lo, hi, 5));
        }

        // Subnormal explicit bounds where step underflows to 0.
        let subnormal_fmt = ChartFormatOptions {
            y_min: ChartAxisBound::new(0.0),
            y_max: ChartAxisBound::new(1e-323),
            ..ChartFormatOptions::default()
        };
        assert_scale_safe(
            "subnormal_bounds",
            &scale_with_format(0.0, 10.0, 5, &subnormal_fmt),
        );

        // norm_ratio never emits NaN or Infinity even when val - min overflows.
        assert_eq!(norm_ratio(1e308, -1e308, 1e308), 1.0);
        assert_eq!(norm_ratio(-1e308, 1e308, 1e308), 0.0);
        assert_eq!(norm_ratio(f64::NAN, 0.0, 1.0), 0.0);
        assert_eq!(norm_ratio(5.0, 0.0, f64::INFINITY), 0.0);
        assert_eq!(format_tick(f64::NAN), "0");
        assert_eq!(format_tick(f64::INFINITY), "0");
        assert!(format_tick(1e308).len() < 16);
    }

    #[test]
    fn scale_ticks_stay_strictly_increasing_for_small_ranges_ulp_spreads_and_single_bounds() {
        let assert_strict = |label: &str, s: &NiceScale| {
            let span = s.max - s.min;
            assert!(
                s.min.is_finite() && s.max.is_finite() && span.is_finite() && span > 0.0,
                "{label}: invalid bounds {}..{}",
                s.min,
                s.max
            );
            assert!(
                s.ticks.len() >= 2,
                "{label}: expected >=2 ticks, got {:?}",
                s.ticks
            );
            for w in s.ticks.windows(2) {
                assert!(
                    w[0].is_finite() && w[1].is_finite() && w[1] > w[0],
                    "{label}: non-monotonic or duplicate ticks {:?}",
                    s.ticks
                );
            }
            assert!(
                s.ticks.first().copied().unwrap() >= s.min
                    && s.ticks.last().copied().unwrap() <= s.max,
                "{label}: ticks {:?} out of {}..{}",
                s.ticks,
                s.min,
                s.max
            );
        };

        // 1. Small positive scientific range must preserve its scale rather than collapsing to 0..1.
        let small = build_nice_scale(1e-13, 5e-13, 5);
        assert_strict("small_range", &small);
        assert!(
            small.max <= 1e-11,
            "small range collapsed to wide scale: {}..{}",
            small.min,
            small.max
        );
        assert_ne!(format_tick(1e-13), "0");

        // 2. 1-ULP spread at 1e20 must not ULP-stall into 12 duplicate ticks.
        let ulp_spread = build_nice_scale(1e20, 1e20 + 16_384.0, 5);
        assert_strict("ulp_spread_1e20", &ulp_spread);

        // 3. Large single bound must not collapse lo + 1.0 == lo and drop user bound.
        let large_min = ChartFormatOptions {
            y_min: ChartAxisBound::new(1e20),
            ..ChartFormatOptions::default()
        };
        let sc_large_min = scale_with_format(0.0, 100.0, 5, &large_min);
        assert_strict("single_min_1e20", &sc_large_min);
        assert_eq!(sc_large_min.min, 1e20);
        assert!(sc_large_min.max > 1e20);

        let large_neg_max = ChartFormatOptions {
            y_max: ChartAxisBound::new(-1e20),
            ..ChartFormatOptions::default()
        };
        let sc_large_neg_max = scale_with_format(0.0, 100.0, 5, &large_neg_max);
        assert_strict("single_max_neg_1e20", &sc_large_neg_max);
        assert_eq!(sc_large_neg_max.max, -1e20);
        assert!(sc_large_neg_max.min < -1e20);

        // 4. Fractional range single bound must not force negative floor / +1 ceiling.
        let frac_max = ChartFormatOptions {
            y_max: ChartAxisBound::new(0.6),
            ..ChartFormatOptions::default()
        };
        let sc_frac_max = scale_with_format(0.0, 0.5, 5, &frac_max);
        assert_strict("frac_single_max", &sc_frac_max);
        assert_eq!(sc_frac_max.min, 0.0);
        assert_eq!(sc_frac_max.max, 0.6);

        let frac_min = ChartFormatOptions {
            y_min: ChartAxisBound::new(0.2),
            ..ChartFormatOptions::default()
        };
        let sc_frac_min = scale_with_format(0.1, 0.5, 5, &frac_min);
        assert_strict("frac_single_min", &sc_frac_min);
        assert_eq!(sc_frac_min.min, 0.2);
        assert_eq!(sc_frac_min.max, 0.5);
    }
}
