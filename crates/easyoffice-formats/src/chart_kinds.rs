//! DrawingML plot group schemas (`ECMA-376 Part 1 §21.2.2`) shared by XLSX and PPTX chart writers (`PD-402`).
//!
//! Each [`ChartKind`] maps to one plot group except `ChartKind::Combo`, which pairs a bar plot group
//! for series `0` with a line plot group for series `1..n` sharing the same category and value axes.
//! For `ChartKind::Stock`, four or more series emit open-high-low-close (`c:upDownBars` +
//! `c:hiLowLines`), while fewer emit high-low-close (`c:hiLowLines`).

use std::fmt::Write;

use crate::ooxml_presentation::{AX_ID_CAT, AX_ID_VAL};
use crate::sheet_chart::{ChartKind, MAX_CHART_TEXT_BYTES};
use crate::XmlSanitizer;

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

/// Axis titles, value bounds, gridlines, and data-label options of a spreadsheet chart (`PD-419`).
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
    }

    pub fn within_bounds(&self) -> bool {
        self.x_axis_title.len() <= MAX_CHART_TEXT_BYTES
            && self.y_axis_title.len() <= MAX_CHART_TEXT_BYTES
            && match (self.y_min, self.y_max) {
                (Some(lo), Some(hi)) => lo.get() < hi.get(),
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
                parts.push(format!("{pct10}%"));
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
}
