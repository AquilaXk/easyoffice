//! ECMA-376 Part 1 `§21.2` DrawingML chart part codec (`xl/charts/chart*.xml`)
//! with modular XML builders, streaming parser, fail-closed limits, and XML validation (`PD-254`).

use std::fmt::Write;

use crate::chart_kinds::{
    axes_xml_with_format, combo_plot_groups, data_labels_xml, plot_groups, secondary_axes_xml,
    ChartAxisBound, ChartFormatOptions, ComboSeriesKind, ComboSeriesSpec, AX_ID_CAT2, AX_ID_VAL2,
    STOCK_SERIES_LOOK,
};
use crate::sheet_styling::sheet_chart::{
    parse_sheet_and_box, ChartAnchor, ChartKind, ChartLegendPos, ChartSeriesRef, SheetCellIndex,
    SheetChart, MAX_CHART_TEXT_BYTES, MAX_POINTS_PER_SERIES, MAX_SERIES_PER_CHART,
};
use crate::xml_stream::{XmlEvent, XmlReader};
use crate::{CellBox, EasyOfficeError, OdsUnpacked, XlsxFormulaCache, XmlSanitizer};

pub(crate) const CHART_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
pub(crate) const CHART_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";

const AX_ID_CAT: &str = "64052224";
const AX_ID_VAL: &str = "64055552";
const MAX_CHART_XML_EVENTS: usize = 65_536;

#[inline]
pub(crate) fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Serializes an ECMA-376 `§21.2.2.29 c:chartSpace` part with cached values resolved via `cell_index`.
pub(crate) fn build_chart_xml(
    chart: &SheetChart,
    sheet_name: &str,
    sheets: &[OdsUnpacked],
    caches: &[XlsxFormulaCache],
    cell_index: &SheetCellIndex<'_>,
) -> String {
    let mut xml = String::with_capacity(2_048);
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <c:lang val=\"ko-KR\"/>",
    );
    if let Some(pivot_name) = chart
        .pivot_source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_CHART_TEXT_BYTES)
    {
        let _ = write!(
            xml,
            "<c:pivotSource><c:name>{}</c:name><c:fmtId val=\"0\"/></c:pivotSource>",
            XmlSanitizer::escape(pivot_name)
        );
    }
    xml.push_str("<c:chart>");
    write_chart_title(&mut xml, &chart.title);

    xml.push_str("<c:plotArea><c:layout/>");
    let series_list = chart.resolved_series(sheet_name, sheets);
    let series_list = &series_list[..series_list.len().min(MAX_SERIES_PER_CHART)];
    let dlbls = data_labels_xml(&chart.format);
    let mut has_secondary = false;
    if chart.kind == ChartKind::Combo {
        for group in combo_plot_groups(&chart.format.combo_series, series_list.len()) {
            let _ = write!(xml, "<{}>{}", group.tag, group.header);
            write_plot_series(
                &mut xml,
                series_list,
                sheet_name,
                caches,
                cell_index,
                chart.kind,
                &group.indices,
            );
            xml.push_str(&dlbls);
            xml.push_str(group.tail);
            if group.secondary_axis {
                has_secondary = true;
                let _ = write!(
                    xml,
                    "<c:axId val=\"{AX_ID_CAT2}\"/><c:axId val=\"{AX_ID_VAL2}\"/>"
                );
            } else {
                let _ = write!(
                    xml,
                    "<c:axId val=\"{AX_ID_CAT}\"/><c:axId val=\"{AX_ID_VAL}\"/>"
                );
            }
            let _ = write!(xml, "</{}>", group.tag);
        }
    } else {
        for group in plot_groups(chart.kind, series_list.len()) {
            let _ = write!(xml, "<{}>{}", group.tag, group.header);
            let indices: Vec<usize> = group.series.clone().collect();
            write_plot_series(
                &mut xml,
                series_list,
                sheet_name,
                caches,
                cell_index,
                chart.kind,
                &indices,
            );
            xml.push_str(&dlbls);
            xml.push_str(group.tail);
            if group.has_axes {
                let _ = write!(
                    xml,
                    "<c:axId val=\"{AX_ID_CAT}\"/><c:axId val=\"{AX_ID_VAL}\"/>"
                );
            }
            let _ = write!(xml, "</{}>", group.tag);
        }
    }
    xml.push_str(&axes_xml_with_format(chart.kind, &chart.format));
    if has_secondary {
        xml.push_str(&secondary_axes_xml(true));
    }
    xml.push_str("</c:plotArea>");
    if let Some(pos) = chart.legend.ooxml_val() {
        let _ = write!(
            xml,
            "<c:legend><c:legendPos val=\"{pos}\"/><c:overlay val=\"0\"/></c:legend>"
        );
    }
    xml.push_str("<c:plotVisOnly val=\"1\"/></c:chart></c:chartSpace>");
    xml
}

fn write_chart_title(xml: &mut String, title: &str) {
    if title.is_empty() {
        xml.push_str("<c:autoTitleDeleted val=\"1\"/>");
    } else {
        let _ = write!(
            xml,
            "<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr>\
             <a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>\
             <c:autoTitleDeleted val=\"0\"/>",
            XmlSanitizer::escape(title)
        );
    }
}

fn write_plot_series(
    xml: &mut String,
    series_list: &[ChartSeriesRef],
    sheet_name: &str,
    caches: &[XlsxFormulaCache],
    cell_index: &SheetCellIndex<'_>,
    kind: ChartKind,
    emitted: &[usize],
) {
    let (cat_tag, val_tag) = if kind.has_numeric_x() {
        ("c:xVal", "c:yVal")
    } else {
        ("c:cat", "c:val")
    };
    let step = if kind == ChartKind::Bubble { 2 } else { 1 };
    for &idx in emitted {
        let ser = &series_list[idx * step];
        let resolved = cell_index.resolve_series(sheet_name, caches, ser);
        let _ = write!(xml, "<c:ser><c:idx val=\"{idx}\"/><c:order val=\"{idx}\"/>");
        let tx_name = if ser.name.is_empty() {
            resolved.name.as_str()
        } else {
            ser.name.as_str()
        };
        if let Some(nref) = ser.name_ref.as_deref() {
            let _ = write!(
                xml,
                "<c:tx><c:strRef><c:f>{}</c:f>",
                XmlSanitizer::escape(nref)
            );
            if !tx_name.is_empty() {
                write_text_cache(xml, &[tx_name], false);
            }
            xml.push_str("</c:strRef></c:tx>");
        } else {
            let _ = write!(
                xml,
                "<c:tx><c:v>{}</c:v></c:tx>",
                XmlSanitizer::escape(tx_name)
            );
        }
        if kind == ChartKind::Stock {
            xml.push_str(STOCK_SERIES_LOOK);
        }

        if let Some(cref) = ser.categories_ref.as_deref() {
            let ref_tag = if resolved.categories_numeric {
                "c:numRef"
            } else {
                "c:strRef"
            };
            let _ = write!(
                xml,
                "<{cat_tag}><{ref_tag}><c:f>{}</c:f>",
                XmlSanitizer::escape(cref)
            );
            write_text_cache(xml, &resolved.categories, resolved.categories_numeric);
            let _ = write!(xml, "</{ref_tag}></{cat_tag}>");
        }

        let _ = write!(xml, "<{val_tag}>");
        if !ser.values_ref.is_empty() {
            let _ = write!(
                xml,
                "<c:numRef><c:f>{}</c:f>",
                XmlSanitizer::escape(&ser.values_ref)
            );
            write_num_cache(xml, &resolved.values);
            xml.push_str("</c:numRef>");
        } else {
            xml.push_str(
                "<c:numLit><c:formatCode>General</c:formatCode><c:ptCount val=\"0\"/></c:numLit>",
            );
        }
        let _ = write!(xml, "</{val_tag}>");
        if let Some(size_ser) = series_list
            .get(idx * step + 1)
            .filter(|s| step == 2 && !s.values_ref.is_empty())
        {
            let sizes = cell_index.resolve_series(sheet_name, caches, size_ser);
            let _ = write!(
                xml,
                "<c:bubbleSize><c:numRef><c:f>{}</c:f>",
                XmlSanitizer::escape(&size_ser.values_ref)
            );
            write_num_cache(xml, &sizes.values);
            xml.push_str("</c:numRef></c:bubbleSize>");
        }
        xml.push_str("</c:ser>");
    }
}

fn write_text_cache<S: AsRef<str>>(xml: &mut String, items: &[S], numeric: bool) {
    let (tag, hdr) = if numeric {
        ("c:numCache", "<c:formatCode>General</c:formatCode>")
    } else {
        ("c:strCache", "")
    };
    let _ = write!(xml, "<{tag}>{hdr}<c:ptCount val=\"{}\"/>", items.len());
    for (i, item) in items.iter().enumerate() {
        let s = item.as_ref();
        let val = if numeric { s.trim() } else { s };
        if !val.is_empty() {
            let _ = write!(
                xml,
                "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>",
                XmlSanitizer::escape(val)
            );
        }
    }
    let _ = write!(xml, "</{tag}>");
}

fn write_num_cache(xml: &mut String, values: &[Option<f64>]) {
    let _ = write!(
        xml,
        "<c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"{}\"/>",
        values.len()
    );
    for (i, v) in values.iter().enumerate() {
        if let Some(n) = v.filter(|x| x.is_finite()) {
            let _ = write!(xml, "<c:pt idx=\"{i}\"><c:v>{n}</c:v></c:pt>");
        }
    }
    xml.push_str("</c:numCache>");
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeriesSlot {
    Tx,
    Cat,
    Val,
    Size,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChartTextTarget {
    None,
    Title,
    AxisTitle,
    Formula,
    Value,
    PivotSource,
}

#[derive(Default)]
struct AxisParseState {
    depth: usize,
    is_val: bool,
    id: String,
    pos: Option<char>,
    title_depth: usize,
    scaling_depth: usize,
    title: String,
    min: Option<ChartAxisBound>,
    max: Option<ChartAxisBound>,
    invalid_bound: bool,
    has_gridlines: bool,
}

struct ParsedPlotGroup {
    kind: ComboSeriesKind,
    ax_ids: Vec<String>,
    series_indices: Vec<usize>,
}

fn finalize_combo_groups(
    parsed_groups: &[ParsedPlotGroup],
    val_axes: &[(String, Option<char>)],
    ser_orders: &[Option<usize>],
    series: &mut Vec<ChartSeriesRef>,
    format: &mut ChartFormatOptions,
) {
    let primary_val_id = val_axes
        .iter()
        .find(|(_, pos)| *pos != Some('r'))
        .or_else(|| val_axes.first())
        .map(|(id, _)| id.as_str());
    let mut secondary_ids: Vec<&str> = Vec::new();
    for (id, pos) in val_axes {
        if *pos == Some('r') || (val_axes.len() >= 2 && Some(id.as_str()) != primary_val_id) {
            secondary_ids.push(id.as_str());
        }
    }
    let mut specs = vec![ComboSeriesSpec::default(); series.len()];
    for grp in parsed_groups {
        let secondary_axis = grp
            .ax_ids
            .iter()
            .any(|id| secondary_ids.iter().any(|sec| *sec == id));
        for &idx in &grp.series_indices {
            if let Some(slot) = specs.get_mut(idx) {
                *slot = ComboSeriesSpec {
                    kind: grp.kind,
                    secondary_axis,
                };
            }
        }
    }
    let mut items: Vec<(usize, usize, ChartSeriesRef, ComboSeriesSpec)> = series
        .drain(..)
        .enumerate()
        .map(|(i, s)| {
            let ord = ser_orders.get(i).copied().flatten().unwrap_or(i);
            (ord, i, s, specs[i])
        })
        .collect();
    items.sort_by_key(|(ord, i, _, _)| (*ord, *i));
    format.combo_series = items.iter().map(|(_, _, _, sp)| *sp).collect();
    *series = items.into_iter().map(|(_, _, s, _)| s).collect();
}

fn ooxml_bool_val(raw: Option<&str>) -> bool {
    !matches!(raw.map(str::trim), Some("0" | "false" | "FALSE"))
}

/// Parses an ECMA-376 `xl/charts/chart*.xml` stream into [`SheetChart`], returning `Ok(None)` on
/// unsupported or over-budget elements.
pub(crate) fn parse_chart_xml(
    xml: &str,
    default_sheet: &str,
    chart_id: String,
    anchor: ChartAnchor,
) -> Result<Option<SheetChart>, EasyOfficeError> {
    let mut reader = XmlReader::with_budget(xml, MAX_CHART_XML_EVENTS);
    let (mut chart_d, mut plot_d, mut title_d, mut leg_d, mut bar_d, mut ser_d, mut slot_d) =
        (0, 0, 0, 0, 0, 0, 0);
    let mut dlbls_d = 0usize;
    let mut pivot_d = 0usize;
    let mut pivot_source: Option<String> = None;
    let mut ax = AxisParseState::default();
    let mut saw_val_axis = false;
    let mut val_axis_gridlines = false;
    let mut format = ChartFormatOptions::default();
    let mut slot: Option<SeriesSlot> = None;
    let mut txt_target = ChartTextTarget::None;

    let mut kind: Option<ChartKind> = None;
    let mut title = String::new();
    let mut legend = ChartLegendPos::None;
    let mut series: Vec<ChartSeriesRef> = Vec::new();
    let mut ser_orders: Vec<Option<usize>> = Vec::new();
    let mut cur_ser = ChartSeriesRef::default();
    let mut cur_ser_order: Option<usize> = None;
    let mut size_ref: Option<String> = None;
    let mut parsed_groups: Vec<ParsedPlotGroup> = Vec::new();
    let mut cur_group: Option<(usize, ParsedPlotGroup)> = None;
    let mut val_axes: Vec<(String, Option<char>)> = Vec::new();
    let mut text_buf = String::new();
    let (mut depth, mut pt_count) = (0usize, 0usize);

    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start { name, attrs } => {
                depth += 1;
                match local_name(name) {
                    "pivotSource" if chart_d == 0 && pivot_d == 0 => pivot_d = depth,
                    "name" if pivot_d > 0 => {
                        txt_target = ChartTextTarget::PivotSource;
                        text_buf.clear();
                    }
                    "chart" if chart_d == 0 => chart_d = depth,
                    "plotArea" if chart_d > 0 && plot_d == 0 => plot_d = depth,
                    "title" if chart_d > 0 && plot_d == 0 && title_d == 0 => title_d = depth,
                    "legend" if chart_d > 0 && plot_d == 0 && leg_d == 0 => {
                        leg_d = depth;
                        legend = ChartLegendPos::Right;
                    }
                    "legendPos" if leg_d > 0 => {
                        if let Some(val) = attrs.get("val") {
                            legend = ChartLegendPos::from_ooxml(&val);
                        }
                    }
                    "t" | "v" if title_d > 0 => {
                        txt_target = ChartTextTarget::Title;
                        text_buf.clear();
                    }
                    "dLbls" if plot_d > 0 && ax.depth == 0 && dlbls_d == 0 => dlbls_d = depth,
                    "showVal" if dlbls_d > 0 => {
                        format.show_data_labels |= ooxml_bool_val(attrs.get("val").as_deref());
                    }
                    "showCatName" if dlbls_d > 0 => {
                        format.show_data_label_cat |= ooxml_bool_val(attrs.get("val").as_deref());
                    }
                    "showPercent" if dlbls_d > 0 => {
                        format.show_data_label_pct |= ooxml_bool_val(attrs.get("val").as_deref());
                    }
                    tag @ ("catAx" | "valAx" | "dateAx") if plot_d > 0 && ax.depth == 0 => {
                        ax = AxisParseState {
                            depth,
                            is_val: tag == "valAx",
                            ..AxisParseState::default()
                        };
                    }
                    "axId" if ax.depth > 0 && ax.id.is_empty() => {
                        if let Some(val) = attrs.get("val") {
                            let trimmed = val.trim();
                            if trimmed.len() <= 64 {
                                ax.id = trimmed.to_string();
                            }
                        }
                    }
                    "axId" if cur_group.is_some() && ser_d == 0 => {
                        if let Some((_, ref mut grp)) = cur_group {
                            if grp.ax_ids.len() < 4 {
                                if let Some(val) = attrs.get("val") {
                                    let trimmed = val.trim();
                                    if !trimmed.is_empty() && trimmed.len() <= 64 {
                                        grp.ax_ids.push(trimmed.to_string());
                                    }
                                }
                            }
                        }
                    }
                    "axPos" if ax.depth > 0 => {
                        ax.pos = attrs.get("val").and_then(|v| v.trim().chars().next());
                    }
                    "scaling" if ax.depth > 0 && ax.scaling_depth == 0 => ax.scaling_depth = depth,
                    "min" if ax.scaling_depth > 0 => {
                        if let Some(raw) = attrs.get("val").filter(|v| !v.trim().is_empty()) {
                            match raw.trim().parse::<f64>().ok().and_then(ChartAxisBound::new) {
                                Some(b) => ax.min = Some(b),
                                None => ax.invalid_bound = true,
                            }
                        }
                    }
                    "max" if ax.scaling_depth > 0 => {
                        if let Some(raw) = attrs.get("val").filter(|v| !v.trim().is_empty()) {
                            match raw.trim().parse::<f64>().ok().and_then(ChartAxisBound::new) {
                                Some(b) => ax.max = Some(b),
                                None => ax.invalid_bound = true,
                            }
                        }
                    }
                    "majorGridlines" if ax.depth > 0 => ax.has_gridlines = true,
                    "title" if ax.depth > 0 && ax.title_depth == 0 => ax.title_depth = depth,
                    "t" | "v" if ax.title_depth > 0 => {
                        txt_target = ChartTextTarget::AxisTitle;
                        text_buf.clear();
                    }
                    "barChart" | "bar3DChart" if plot_d > 0 && cur_group.is_none() => {
                        if kind.is_none() {
                            kind = Some(ChartKind::Column);
                        }
                        bar_d = depth;
                        cur_group = Some((
                            depth,
                            ParsedPlotGroup {
                                kind: ComboSeriesKind::Column,
                                ax_ids: Vec::new(),
                                series_indices: Vec::new(),
                            },
                        ));
                    }
                    "barDir" if bar_d > 0 && attrs.get("val").as_deref() == Some("bar") => {
                        if parsed_groups.is_empty() {
                            kind = Some(ChartKind::Bar);
                            cur_group = None;
                        }
                    }
                    "lineChart" | "line3DChart" if plot_d > 0 && cur_group.is_none() => {
                        if kind.is_none() {
                            kind = Some(ChartKind::Line);
                        }
                        cur_group = Some((
                            depth,
                            ParsedPlotGroup {
                                kind: ComboSeriesKind::Line,
                                ax_ids: Vec::new(),
                                series_indices: Vec::new(),
                            },
                        ));
                    }
                    "areaChart" | "area3DChart" if plot_d > 0 && cur_group.is_none() => {
                        if kind.is_none() {
                            kind = Some(ChartKind::Combo);
                        }
                        cur_group = Some((
                            depth,
                            ParsedPlotGroup {
                                kind: ComboSeriesKind::Area,
                                ax_ids: Vec::new(),
                                series_indices: Vec::new(),
                            },
                        ));
                    }
                    "pieChart" | "pie3DChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Pie);
                    }
                    "doughnutChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Doughnut);
                    }
                    "radarChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Radar);
                    }
                    "bubbleChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Bubble);
                    }
                    "stockChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Stock);
                    }
                    "scatterChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Scatter);
                    }
                    "ser" if plot_d > 0 && ser_d == 0 => {
                        if series.len() >= MAX_SERIES_PER_CHART {
                            return Ok(None);
                        }
                        ser_d = depth;
                        cur_ser = ChartSeriesRef::default();
                        cur_ser_order = None;
                        slot = None;
                        slot_d = 0;
                    }
                    "order" if ser_d > 0 && depth == ser_d + 1 => {
                        if let Some(ord) = attrs.get("val").and_then(|v| v.trim().parse().ok()) {
                            cur_ser_order = Some(ord);
                        }
                    }
                    "idx" if ser_d > 0 && depth == ser_d + 1 && cur_ser_order.is_none() => {
                        cur_ser_order = attrs.get("val").and_then(|v| v.trim().parse().ok());
                    }
                    tag @ ("tx" | "cat" | "xVal" | "val" | "yVal" | "bubbleSize")
                        if ser_d > 0 && depth == ser_d + 1 && slot.is_none() =>
                    {
                        slot = Some(match tag {
                            "tx" => SeriesSlot::Tx,
                            "cat" | "xVal" => SeriesSlot::Cat,
                            "bubbleSize" => SeriesSlot::Size,
                            _ => SeriesSlot::Val,
                        });
                        slot_d = depth;
                        pt_count = 0;
                    }
                    "ptCount" if slot.is_some() => {
                        let count = attrs
                            .get("val")
                            .and_then(|s| s.trim().parse().ok())
                            .unwrap_or(0);
                        if count > MAX_POINTS_PER_SERIES {
                            return Ok(None);
                        }
                    }
                    "pt" if slot.is_some() => {
                        pt_count += 1;
                        if pt_count > MAX_POINTS_PER_SERIES {
                            return Ok(None);
                        }
                    }
                    "f" if slot.is_some() => {
                        txt_target = ChartTextTarget::Formula;
                        text_buf.clear();
                    }
                    "v" if slot.is_some() => {
                        txt_target = ChartTextTarget::Value;
                        text_buf.clear();
                    }
                    _ => {}
                }
            }
            XmlEvent::Text(t) if txt_target != ChartTextTarget::None => {
                if text_buf.len() + t.len() > MAX_CHART_TEXT_BYTES * 2 {
                    return Ok(None);
                }
                text_buf.push_str(&t);
            }
            XmlEvent::End(name) => {
                let loc = local_name(name);
                match (txt_target, loc) {
                    (ChartTextTarget::Title, "t" | "v") => {
                        txt_target = ChartTextTarget::None;
                        if title.len() + text_buf.len() > MAX_CHART_TEXT_BYTES {
                            return Ok(None);
                        }
                        title.push_str(&text_buf);
                        text_buf.clear();
                    }
                    (ChartTextTarget::AxisTitle, "t" | "v") => {
                        txt_target = ChartTextTarget::None;
                        if ax.title.len() + text_buf.len() > MAX_CHART_TEXT_BYTES {
                            return Ok(None);
                        }
                        ax.title.push_str(&text_buf);
                        text_buf.clear();
                    }
                    (ChartTextTarget::Formula, "f") => {
                        txt_target = ChartTextTarget::None;
                        let f = text_buf.trim().to_string();
                        text_buf.clear();
                        if f.len() > MAX_CHART_TEXT_BYTES {
                            return Ok(None);
                        }
                        match slot {
                            Some(SeriesSlot::Tx) => cur_ser.name_ref = (!f.is_empty()).then_some(f),
                            Some(SeriesSlot::Cat) => {
                                cur_ser.categories_ref = (!f.is_empty()).then_some(f);
                            }
                            Some(SeriesSlot::Val) => cur_ser.values_ref = f,
                            Some(SeriesSlot::Size) => size_ref = (!f.is_empty()).then_some(f),
                            None => {}
                        }
                    }
                    (ChartTextTarget::Value, "v") => {
                        txt_target = ChartTextTarget::None;
                        if slot == Some(SeriesSlot::Tx) && cur_ser.name.is_empty() {
                            let val_text = text_buf.trim().to_string();
                            if val_text.len() > MAX_CHART_TEXT_BYTES {
                                return Ok(None);
                            }
                            cur_ser.name = val_text;
                        }
                        text_buf.clear();
                    }
                    (ChartTextTarget::PivotSource, "name") => {
                        txt_target = ChartTextTarget::None;
                        let p = text_buf.trim();
                        if p.len() > MAX_CHART_TEXT_BYTES {
                            return Ok(None);
                        }
                        if !p.is_empty() && pivot_source.is_none() {
                            pivot_source = Some(p.to_string());
                        }
                        text_buf.clear();
                    }
                    _ => {}
                }

                if depth == pivot_d {
                    pivot_d = 0;
                }

                if depth == slot_d {
                    slot = None;
                    slot_d = 0;
                }
                if depth == ser_d {
                    if !cur_ser.within_bounds() {
                        return Ok(None);
                    }
                    let size_ref = size_ref.take();
                    let sizes =
                        (size_ref.is_some() || kind == Some(ChartKind::Bubble)).then(|| {
                            ChartSeriesRef {
                                name: format!("{} (크기)", cur_ser.name),
                                categories_ref: cur_ser.categories_ref.clone(),
                                values_ref: size_ref.unwrap_or_default(),
                                ..ChartSeriesRef::default()
                            }
                        });
                    let ser_idx = series.len();
                    series.push(std::mem::take(&mut cur_ser));
                    ser_orders.push(cur_ser_order.take());
                    if let Some((_, ref mut grp)) = cur_group {
                        grp.series_indices.push(ser_idx);
                    }
                    if let Some(sizes) = sizes {
                        if series.len() >= MAX_SERIES_PER_CHART || !sizes.within_bounds() {
                            return Ok(None);
                        }
                        series.push(sizes);
                        ser_orders.push(None);
                    }
                    ser_d = 0;
                }
                if cur_group.as_ref().is_some_and(|(d, _)| *d == depth) {
                    if let Some((_, grp)) = cur_group.take() {
                        if parsed_groups.len() < MAX_SERIES_PER_CHART {
                            parsed_groups.push(grp);
                        }
                    }
                }
                if depth == dlbls_d {
                    dlbls_d = 0;
                }
                if depth == ax.title_depth {
                    ax.title_depth = 0;
                }
                if depth == ax.scaling_depth {
                    ax.scaling_depth = 0;
                }
                if depth == ax.depth {
                    let trimmed = ax.title.trim();
                    if !trimmed.is_empty() && ax.pos != Some('r') {
                        match ax.pos {
                            Some('b' | 't') => format.x_axis_title = trimmed.to_string(),
                            Some('l') => format.y_axis_title = trimmed.to_string(),
                            _ if !ax.is_val => format.x_axis_title = trimmed.to_string(),
                            _ => format.y_axis_title = trimmed.to_string(),
                        }
                    }
                    if ax.is_val {
                        if !ax.id.is_empty() && val_axes.len() < 8 {
                            val_axes.push((ax.id.clone(), ax.pos));
                        }
                        let is_primary_val = ax.pos != Some('r')
                            && (!kind.is_some_and(ChartKind::has_numeric_x) || ax.pos != Some('b'));
                        if is_primary_val {
                            saw_val_axis = true;
                            val_axis_gridlines |= ax.has_gridlines;
                            if ax.invalid_bound {
                                return Ok(None);
                            }
                            if ax.min.is_some() {
                                format.y_min = ax.min;
                            }
                            if ax.max.is_some() {
                                format.y_max = ax.max;
                            }
                        }
                    }
                    ax = AxisParseState::default();
                }
                if depth == bar_d {
                    bar_d = 0;
                }
                if depth == title_d {
                    title_d = 0;
                }
                if depth == leg_d {
                    leg_d = 0;
                }
                if depth == plot_d {
                    plot_d = 0;
                }
                if depth == chart_d {
                    chart_d = 0;
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }

    let mut kind = match kind {
        Some(k) => k,
        None => return Ok(None),
    };
    let has_secondary_axis = parsed_groups.iter().any(|grp| {
        grp.ax_ids.iter().any(|id| {
            val_axes
                .iter()
                .any(|(vid, pos)| vid == id && *pos == Some('r'))
        })
    });
    if parsed_groups.len() >= 2
        || (parsed_groups.len() == 1
            && (kind == ChartKind::Combo || has_secondary_axis)
            && !series.is_empty())
    {
        kind = ChartKind::Combo;
        finalize_combo_groups(
            &parsed_groups,
            &val_axes,
            &ser_orders,
            &mut series,
            &mut format,
        );
    }
    if saw_val_axis {
        format.show_gridlines = val_axis_gridlines;
    }
    let (data_range, switch_row_col) = infer_data_range_and_orientation(default_sheet, &series);
    let chart = SheetChart {
        id: chart_id,
        kind,
        title,
        alt: String::new(),
        data_range,
        switch_row_col,
        legend,
        anchor,
        series,
        format,
        pivot_source,
    };
    Ok(chart.within_bounds().then_some(chart))
}

fn infer_data_range_and_orientation(
    default_sheet: &str,
    series: &[ChartSeriesRef],
) -> (String, bool) {
    let mut union: Option<CellBox> = None;
    let mut ref_sheet: Option<String> = None;
    let mut switch_row_col = false;

    for (idx, ser) in series.iter().enumerate() {
        for r in [
            ser.name_ref.as_deref(),
            ser.categories_ref.as_deref(),
            Some(ser.values_ref.as_str()),
        ]
        .into_iter()
        .flatten()
        {
            let Some((sh, b)) = parse_sheet_and_box(default_sheet, r) else {
                continue;
            };
            if ref_sheet
                .as_ref()
                .is_some_and(|first| !first.eq_ignore_ascii_case(&sh))
            {
                continue;
            }
            if ref_sheet.is_none() {
                ref_sheet = Some(sh);
            }
            if idx == 0 && r == ser.values_ref && b.row0 == b.row1 && b.col1 > b.col0 {
                switch_row_col = true;
            }
            union = Some(match union {
                None => b,
                Some(p) => CellBox {
                    row0: p.row0.min(b.row0),
                    col0: p.col0.min(b.col0),
                    row1: p.row1.max(b.row1),
                    col1: p.col1.max(b.col1),
                },
            });
        }
    }
    (
        union.map_or_else(String::new, |b| b.to_a1()),
        switch_row_col,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversize_point_count_fails_closed_as_none() {
        let hostile = format!(
            "<c:chartSpace><c:chart><c:plotArea><c:lineChart><c:ser><c:val><c:numRef><c:f>Sheet1!$A$1:$A$2</c:f><c:numCache><c:ptCount val=\"{}\"/></c:numCache></c:numRef></c:val></c:ser></c:lineChart></c:plotArea></c:chart></c:chartSpace>",
            MAX_POINTS_PER_SERIES + 1
        );
        assert!(
            parse_chart_xml(&hostile, "Sheet1", "c1".into(), ChartAnchor::default())
                .unwrap()
                .is_none()
        );
    }
}
