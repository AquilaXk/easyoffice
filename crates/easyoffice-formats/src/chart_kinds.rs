//! DrawingML plot group schemas (`ECMA-376 Part 1 §21.2.2`) shared by XLSX and PPTX chart writers (`PD-402`).
//!
//! Each [`ChartKind`] maps to one plot group except `ChartKind::Combo`, which pairs a bar plot group
//! for series `0` with a line plot group for series `1..n` sharing the same category and value axes.
//! For `ChartKind::Stock`, four or more series emit open-high-low-close (`c:upDownBars` +
//! `c:hiLowLines`), while fewer emit high-low-close (`c:hiLowLines`).

use crate::ooxml_presentation::{AX_ID_CAT, AX_ID_VAL};
use crate::sheet_chart::ChartKind;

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

/// Emits `<c:catAx>` / `<c:valAx>` XML inside `<c:plotArea>` per [`axes_of`].
pub(crate) fn axes_xml(kind: ChartKind) -> String {
    fn write_axis(tag: &str, id: &str, cross: &str, pos: &str, grid: &str) -> String {
        format!(
            "<c:{tag}><c:axId val=\"{id}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling>\
             <c:delete val=\"0\"/><c:axPos val=\"{pos}\"/>{grid}<c:crossAx val=\"{cross}\"/></c:{tag}>"
        )
    }
    match axes_of(kind) {
        Axes::None => String::new(),
        Axes::CatVal { cat_pos, val_pos } => {
            write_axis("catAx", AX_ID_CAT, AX_ID_VAL, cat_pos, "")
                + &write_axis(
                    "valAx",
                    AX_ID_VAL,
                    AX_ID_CAT,
                    val_pos,
                    "<c:majorGridlines/>",
                )
        }
        Axes::ValVal => {
            write_axis("valAx", AX_ID_CAT, AX_ID_VAL, "b", "")
                + &write_axis("valAx", AX_ID_VAL, AX_ID_CAT, "l", "<c:majorGridlines/>")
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
