//! Native WordprocessingML embedded chart (`word/charts/chart*.xml`, `ECMA-376 Part 1 §21.2`, `PD-427` / `PD-474`).
//!
//! Reuses [`crate::chart_kinds`] (`plot_groups`, `axes_xml_with_format`) and [`crate::sheet_chart`]
//! (`ChartKind`, `ChartLegendPos`) from the spreadsheet chart writer so DOCX charts emit standard
//! `c:chartSpace` parts with self-contained literal caches (`c:strLit`/`c:numLit`) and read back
//! both literal (`c:strLit`/`c:numLit`) and spreadsheet-backed (`c:strCache`/`c:numCache`) charts
//! under strict fail-closed bounds.

use std::fmt::Write;

use crate::chart_kinds::{axes_xml_with_format, plot_groups, ChartFormatOptions};
use crate::ooxml_presentation::{AX_ID_CAT, AX_ID_VAL};
use crate::rich_image::MAX_ALT_TEXT_BYTES;
use crate::rich_table::RichTable;
use crate::sheet_chart::{ChartKind, ChartLegendPos};
use crate::xlsx_charts::{local_name, CHART_CONTENT_TYPE, CHART_REL_TYPE};
use crate::xml_stream::{attr, XmlEvent, XmlReader};
use crate::{EasyOfficeError, XmlSanitizer};

pub const MAX_DOC_CHARTS: usize = 64;
pub const MAX_DOC_CHART_SERIES: usize = 32;
pub const MAX_DOC_CHART_CATEGORIES: usize = 256;
pub const MAX_DOC_CHART_TEXT_BYTES: usize = 1024;
pub const DEFAULT_DOC_CHART_WIDTH_EMU: u32 = 4_572_000;
pub const DEFAULT_DOC_CHART_HEIGHT_EMU: u32 = 2_743_200;
pub const MIN_DOC_CHART_EMU: u32 = 360_000;
pub const MAX_DOC_CHART_EMU: u32 = 20_116_800;

const MAX_DOC_CHART_XML_EVENTS: usize = 65_536;
const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DRAWING_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Finite IEEE-754 numeric value stored as normalized bits so [`RichDocChart`] implements `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RichDocChartValue(u64);

impl RichDocChartValue {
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

    pub fn format_display(self) -> String {
        let v = self.get();
        if v.fract() == 0.0 && v.abs() < 1e15 {
            format!("{v:.0}")
        } else {
            format!("{v}")
        }
    }
}

/// One data series of a document chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichDocChartSeries {
    pub name: String,
    pub values: Vec<RichDocChartValue>,
}

/// A native WordprocessingML chart block (`word/charts/chart*.xml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichDocChart {
    pub kind: ChartKind,
    pub title: String,
    pub legend: ChartLegendPos,
    pub categories: Vec<String>,
    pub series: Vec<RichDocChartSeries>,
    pub alt: Option<String>,
    pub width_emu: u32,
    pub height_emu: u32,
}

fn clean_chart_text(raw: &str, max_bytes: usize) -> String {
    let clean: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    let mut cut = clean.len().min(max_bytes);
    while !clean.is_char_boundary(cut) {
        cut -= 1;
    }
    clean[..cut].to_string()
}

impl RichDocChart {
    pub fn is_valid(&self) -> bool {
        let side = MIN_DOC_CHART_EMU..=MAX_DOC_CHART_EMU;
        !self.categories.is_empty()
            && self.categories.len() <= MAX_DOC_CHART_CATEGORIES
            && !self.series.is_empty()
            && self.series.len() <= MAX_DOC_CHART_SERIES
            && self.title.len() <= MAX_DOC_CHART_TEXT_BYTES
            && !self.title.chars().any(char::is_control)
            && self.categories.iter().all(|c| {
                !c.is_empty()
                    && c.len() <= MAX_DOC_CHART_TEXT_BYTES
                    && !c.chars().any(char::is_control)
            })
            && self.series.iter().all(|s| {
                !s.name.is_empty()
                    && s.name.len() <= MAX_DOC_CHART_TEXT_BYTES
                    && !s.name.chars().any(char::is_control)
                    && !s.values.is_empty()
                    && s.values.len() <= MAX_DOC_CHART_CATEGORIES
            })
            && self
                .alt
                .as_deref()
                .is_none_or(|a| a.len() <= MAX_ALT_TEXT_BYTES && !a.chars().any(char::is_control))
            && side.contains(&self.width_emu)
            && side.contains(&self.height_emu)
    }

    /// Fallback data table used by formats without native DrawingML charts (ODT, RTF, HWPX, PDF, Markdown).
    pub fn fallback_table(&self) -> RichTable {
        let mut rows = Vec::with_capacity(self.categories.len() + 1);
        let mut header = Vec::with_capacity(self.series.len() + 1);
        header.push("항목".to_string());
        for ser in &self.series {
            header.push(ser.name.clone());
        }
        rows.push(header);
        for (idx, cat) in self.categories.iter().enumerate() {
            let mut row = Vec::with_capacity(self.series.len() + 1);
            row.push(cat.clone());
            for ser in &self.series {
                let text = ser
                    .values
                    .get(idx)
                    .copied()
                    .map_or_else(|| "0".to_string(), RichDocChartValue::format_display);
                row.push(text);
            }
            rows.push(row);
        }
        RichTable::new(rows)
    }

    pub fn fallback_title(&self) -> &str {
        if self.title.is_empty() {
            "차트"
        } else {
            &self.title
        }
    }

    /// Serializes this chart as an ECMA-376 `§21.2.2.29 c:chartSpace` XML document.
    pub fn build_docx_chart_xml(&self) -> String {
        let mut xml = String::with_capacity(2048);
        let _ = write!(
            xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <c:chartSpace xmlns:c=\"{CHART_NS}\" xmlns:a=\"{DRAWING_NS}\" xmlns:r=\"{REL_NS}\">\
             <c:lang val=\"ko-KR\"/><c:chart>"
        );
        if self.title.is_empty() {
            xml.push_str("<c:autoTitleDeleted val=\"1\"/>");
        } else {
            let _ = write!(
                xml,
                "<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr>\
                 <a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>\
                 <c:autoTitleDeleted val=\"0\"/>",
                XmlSanitizer::escape(&self.title)
            );
        }
        xml.push_str("<c:plotArea><c:layout/>");
        let n_series = self.series.len().min(MAX_DOC_CHART_SERIES);
        let cat_count = self.categories.len().min(MAX_DOC_CHART_CATEGORIES);
        let (cat_tag, val_tag) = if self.kind.has_numeric_x() {
            ("c:xVal", "c:yVal")
        } else {
            ("c:cat", "c:val")
        };
        for group in plot_groups(self.kind, n_series) {
            let _ = write!(xml, "<{}>{}", group.tag, group.header);
            let series_range = if self.kind == ChartKind::Bubble {
                0..n_series
            } else {
                group.series
            };
            for idx in series_range {
                let Some(ser) = self.series.get(idx) else {
                    break;
                };
                let _ = write!(
                    xml,
                    "<c:ser><c:idx val=\"{idx}\"/><c:order val=\"{idx}\"/><c:tx><c:v>{}</c:v></c:tx>",
                    XmlSanitizer::escape(&ser.name)
                );
                let _ = write!(xml, "<{cat_tag}><c:strLit><c:ptCount val=\"{cat_count}\"/>");
                for (c_idx, cat) in self.categories.iter().take(cat_count).enumerate() {
                    let _ = write!(
                        xml,
                        "<c:pt idx=\"{c_idx}\"><c:v>{}</c:v></c:pt>",
                        XmlSanitizer::escape(cat)
                    );
                }
                let _ = write!(xml, "</c:strLit></{cat_tag}>");
                let _ = write!(
                    xml,
                    "<{val_tag}><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val=\"{cat_count}\"/>"
                );
                for c_idx in 0..cat_count {
                    let v = ser.values.get(c_idx).map_or(0.0, |n| n.get());
                    let _ = write!(xml, "<c:pt idx=\"{c_idx}\"><c:v>{v}</c:v></c:pt>");
                }
                let _ = write!(xml, "</c:numLit></{val_tag}></c:ser>");
            }
            xml.push_str(group.tail);
            if group.has_axes {
                let _ = write!(
                    xml,
                    "<c:axId val=\"{AX_ID_CAT}\"/><c:axId val=\"{AX_ID_VAL}\"/>"
                );
            }
            let _ = write!(xml, "</{}>", group.tag);
        }
        xml.push_str(&axes_xml_with_format(
            self.kind,
            &ChartFormatOptions::default(),
        ));
        xml.push_str("</c:plotArea>");
        if let Some(pos) = self.legend.ooxml_val() {
            let _ = write!(
                xml,
                "<c:legend><c:legendPos val=\"{pos}\"/><c:overlay val=\"0\"/></c:legend>"
            );
        }
        xml.push_str("<c:plotVisOnly val=\"1\"/></c:chart></c:chartSpace>");
        xml
    }
}

/// Validates all chart blocks in a [`crate::RichDocument`] fail-closed before writing.
pub(crate) fn check_document_charts(doc: &crate::RichDocument) -> Result<(), EasyOfficeError> {
    let mut count = 0usize;
    for block in &doc.blocks {
        if let crate::RichBlock::Chart(chart) = block {
            count += 1;
            if count > MAX_DOC_CHARTS {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "문서 차트 수가 상한({MAX_DOC_CHARTS}개)을 초과했습니다."
                )));
            }
            if !chart.is_valid() {
                return Err(EasyOfficeError::InvalidArgument(
                    "문서 차트 데이터가 허용 범위를 벗어났습니다.".to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Emits `<w:p><w:r><w:drawing><wp:inline>...<c:chart r:id="..."/>...</w:p>` for a DOCX chart block.
pub(crate) fn docx_chart_paragraph_xml(
    chart: &RichDocChart,
    ordinal: usize,
    rel_id: &str,
) -> String {
    let doc_pr_id = 20_000usize.saturating_add(ordinal);
    let descr = chart
        .alt
        .as_deref()
        .filter(|a| !a.is_empty())
        .map(|a| format!(" descr=\"{}\"", XmlSanitizer::escape(a)))
        .unwrap_or_default();
    format!(
        concat!(
            "<w:p><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">",
            "<wp:extent cx=\"{cx}\" cy=\"{cy}\"/>",
            "<wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>",
            "<wp:docPr id=\"{doc_pr_id}\" name=\"Chart {ordinal}\"{descr}/>",
            "<wp:cNvGraphicFramePr/>",
            "<a:graphic><a:graphicData uri=\"{chart_ns}\">",
            "<c:chart xmlns:c=\"{chart_ns}\" xmlns:r=\"{rel_ns}\" r:id=\"{rel_id}\"/>",
            "</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
        ),
        cx = chart.width_emu,
        cy = chart.height_emu,
        doc_pr_id = doc_pr_id,
        ordinal = ordinal,
        descr = descr,
        chart_ns = CHART_NS,
        rel_ns = REL_NS,
        rel_id = rel_id,
    )
}

/// Relationship XML and `[Content_Types].xml` override for `word/charts/chart{ordinal}.xml`.
pub(crate) fn docx_chart_rel_and_type(ordinal: usize, rel_id: &str) -> (String, String, String) {
    let part = format!("word/charts/chart{ordinal}.xml");
    let rel = format!(
        "<Relationship Id=\"{rel_id}\" Type=\"{CHART_REL_TYPE}\" Target=\"charts/chart{ordinal}.xml\"/>"
    );
    let ct = format!("<Override PartName=\"/{part}\" ContentType=\"{CHART_CONTENT_TYPE}\"/>");
    (part, rel, ct)
}

/// Accumulates native DOCX chart parts (`word/charts/chart*.xml`), relationships, and content types.
#[derive(Default)]
pub(crate) struct DocxCharts {
    pub entries: Vec<(String, Vec<u8>)>,
    pub relationships: String,
    pub content_types: String,
}

impl DocxCharts {
    pub(crate) fn add(&mut self, chart: &RichDocChart) -> Result<String, EasyOfficeError> {
        let ordinal = self.entries.len() + 1;
        let rel_id = format!("rIdChart{ordinal}");
        let chart_xml = chart.build_docx_chart_xml();
        XmlSanitizer::validate_safe_xml(&chart_xml)?;
        let (part, rel, ct) = docx_chart_rel_and_type(ordinal, &rel_id);
        self.relationships.push_str(&rel);
        self.content_types.push_str(&ct);
        self.entries.push((part, chart_xml.into_bytes()));
        Ok(docx_chart_paragraph_xml(chart, ordinal, &rel_id))
    }
}

/// Extracts `(r:id, width_emu, height_emu, alt)` from a `<w:drawing>` subtree if it contains `<c:chart>`.
pub(crate) fn drawing_chart_ref(
    events: &[XmlEvent<'_>],
) -> Option<(String, u32, u32, Option<String>)> {
    let mut rel_id: Option<String> = None;
    let mut width = DEFAULT_DOC_CHART_WIDTH_EMU;
    let mut height = DEFAULT_DOC_CHART_HEIGHT_EMU;
    let mut alt: Option<String> = None;
    for ev in events {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        match local_name(name) {
            "chart" if rel_id.is_none() => {
                rel_id = attr(attrs, "r:id").map(|v| v.into_owned());
            }
            "extent" => {
                let cx = attr(attrs, "cx").and_then(|v| v.trim().parse::<u32>().ok());
                let cy = attr(attrs, "cy").and_then(|v| v.trim().parse::<u32>().ok());
                if let (Some(w), Some(h)) = (cx, cy) {
                    width = w.clamp(MIN_DOC_CHART_EMU, MAX_DOC_CHART_EMU);
                    height = h.clamp(MIN_DOC_CHART_EMU, MAX_DOC_CHART_EMU);
                }
            }
            "docPr" if alt.is_none() => {
                if let Some(d) = attr(attrs, "descr") {
                    let clean = clean_chart_text(&d, MAX_ALT_TEXT_BYTES);
                    if !clean.is_empty() {
                        alt = Some(clean);
                    }
                }
            }
            _ => {}
        }
    }
    rel_id.map(|id| (id, width, height, alt))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocChartSlot {
    Tx,
    Cat,
    Val,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DocChartText {
    None,
    Title,
    Value,
}

/// Parses an ECMA-376 `word/charts/chart*.xml` stream into [`RichDocChart`].
/// Supports both inline literals (`c:strLit`/`c:numLit`) and cached references (`c:strCache`/`c:numCache`).
pub(crate) fn parse_docx_chart_xml(
    xml: &str,
    width_emu: u32,
    height_emu: u32,
    alt: Option<String>,
) -> Result<Option<RichDocChart>, EasyOfficeError> {
    let mut reader = XmlReader::with_budget(xml, MAX_DOC_CHART_XML_EVENTS);
    let (
        mut depth,
        mut chart_d,
        mut plot_d,
        mut title_d,
        mut leg_d,
        mut bar_d,
        mut ser_d,
        mut slot_d,
    ) = (0usize, 0, 0, 0, 0, 0, 0, 0);
    let mut slot: Option<DocChartSlot> = None;
    let mut txt = DocChartText::None;
    let mut cur_pt_idx: Option<usize> = None;
    let mut buf = String::new();

    let mut kind: Option<ChartKind> = None;
    let mut title = String::new();
    let mut legend = ChartLegendPos::None;
    let mut categories: Vec<String> = Vec::new();
    let mut series: Vec<RichDocChartSeries> = Vec::new();

    let mut ser_name = String::new();
    let mut ser_cats: Vec<(usize, String)> = Vec::new();
    let mut ser_vals: Vec<(usize, RichDocChartValue)> = Vec::new();

    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start { name, attrs } => {
                depth += 1;
                match local_name(name) {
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
                        txt = DocChartText::Title;
                        buf.clear();
                    }
                    "barChart" | "bar3DChart"
                        if plot_d > 0 && kind == Some(ChartKind::Line) && !series.is_empty() =>
                    {
                        kind = Some(ChartKind::Combo);
                    }
                    "barChart" | "bar3DChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Column);
                        bar_d = depth;
                    }
                    "barDir" if bar_d > 0 && attrs.get("val").as_deref() == Some("bar") => {
                        kind = Some(ChartKind::Bar);
                    }
                    "lineChart" | "line3DChart"
                        if plot_d > 0 && kind == Some(ChartKind::Column) && !series.is_empty() =>
                    {
                        kind = Some(ChartKind::Combo);
                    }
                    "lineChart" | "line3DChart" | "areaChart" | "area3DChart"
                        if plot_d > 0 && kind.is_none() =>
                    {
                        kind = Some(ChartKind::Line);
                    }
                    "pieChart" | "pie3DChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Pie);
                    }
                    "doughnutChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Doughnut);
                    }
                    "scatterChart" if plot_d > 0 && kind.is_none() => {
                        kind = Some(ChartKind::Scatter);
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
                    "ser" if plot_d > 0 && ser_d == 0 => {
                        ser_d = depth;
                        ser_name.clear();
                        ser_cats.clear();
                        ser_vals.clear();
                    }
                    "tx" if ser_d > 0 && slot_d == 0 => {
                        slot = Some(DocChartSlot::Tx);
                        slot_d = depth;
                    }
                    "cat" | "xVal" if ser_d > 0 && slot_d == 0 => {
                        slot = Some(DocChartSlot::Cat);
                        slot_d = depth;
                    }
                    "val" | "yVal" if ser_d > 0 && slot_d == 0 => {
                        slot = Some(DocChartSlot::Val);
                        slot_d = depth;
                    }
                    "pt" if slot_d > 0 => {
                        cur_pt_idx = attrs
                            .get("idx")
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .filter(|&i| i < MAX_DOC_CHART_CATEGORIES);
                    }
                    "v" if slot_d > 0 => {
                        txt = DocChartText::Value;
                        buf.clear();
                    }
                    _ => {}
                }
            }
            XmlEvent::Text(t) if txt != DocChartText::None => {
                if buf.len() < MAX_DOC_CHART_TEXT_BYTES {
                    let take = MAX_DOC_CHART_TEXT_BYTES - buf.len();
                    if t.len() <= take {
                        buf.push_str(&t);
                    } else {
                        let mut cut = take;
                        while !t.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        buf.push_str(&t[..cut]);
                    }
                }
            }
            XmlEvent::Text(_) => {}
            XmlEvent::End(name) => {
                let loc = local_name(name);
                if txt == DocChartText::Title && (loc == "t" || loc == "v") {
                    if title.len() < MAX_DOC_CHART_TEXT_BYTES {
                        title.push_str(&buf);
                    }
                    buf.clear();
                    txt = DocChartText::None;
                } else if txt == DocChartText::Value && loc == "v" {
                    let val_str = buf.trim().to_string();
                    buf.clear();
                    txt = DocChartText::None;
                    match slot {
                        Some(DocChartSlot::Tx) if ser_name.is_empty() => {
                            ser_name = clean_chart_text(&val_str, MAX_DOC_CHART_TEXT_BYTES);
                        }
                        Some(DocChartSlot::Cat) => {
                            if let Some(i) = cur_pt_idx {
                                if ser_cats.len() < MAX_DOC_CHART_CATEGORIES {
                                    ser_cats.push((
                                        i,
                                        clean_chart_text(&val_str, MAX_DOC_CHART_TEXT_BYTES),
                                    ));
                                }
                            }
                        }
                        Some(DocChartSlot::Val) => {
                            if let Some(i) = cur_pt_idx {
                                if ser_vals.len() < MAX_DOC_CHART_CATEGORIES {
                                    if let Some(num) =
                                        val_str.parse::<f64>().ok().and_then(RichDocChartValue::new)
                                    {
                                        ser_vals.push((i, num));
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if loc == "pt" {
                    cur_pt_idx = None;
                }
                if depth == slot_d {
                    slot = None;
                    slot_d = 0;
                }
                if depth == ser_d {
                    if series.len() < MAX_DOC_CHART_SERIES && !ser_vals.is_empty() {
                        if categories.is_empty() && !ser_cats.is_empty() {
                            let max_c = ser_cats.iter().map(|(i, _)| *i).max().unwrap_or(0);
                            let mut dense = vec![String::new(); max_c + 1];
                            for (i, label) in ser_cats.drain(..) {
                                dense[i] = label;
                            }
                            for (i, label) in dense.iter_mut().enumerate() {
                                if label.is_empty() {
                                    *label = format!("항목 {}", i + 1);
                                }
                            }
                            categories = dense;
                        }
                        let max_v = ser_vals
                            .iter()
                            .map(|(i, _)| *i)
                            .max()
                            .unwrap_or(0)
                            .max(categories.len().saturating_sub(1));
                        let zero = RichDocChartValue::new(0.0).unwrap_or(RichDocChartValue(0));
                        let mut dense_v = vec![zero; max_v + 1];
                        for (i, num) in ser_vals.drain(..) {
                            if i < dense_v.len() {
                                dense_v[i] = num;
                            }
                        }
                        let name = if ser_name.is_empty() {
                            format!("계열 {}", series.len() + 1)
                        } else {
                            std::mem::take(&mut ser_name)
                        };
                        series.push(RichDocChartSeries {
                            name,
                            values: dense_v,
                        });
                    }
                    ser_d = 0;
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
        }
    }

    let Some(kind) = kind else {
        return Ok(None);
    };
    if series.is_empty() {
        return Ok(None);
    }
    let max_val_len = series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0)
        .min(MAX_DOC_CHART_CATEGORIES);
    while categories.len() < max_val_len {
        let next = categories.len() + 1;
        categories.push(format!("항목 {next}"));
    }
    let clean_title = clean_chart_text(&title, MAX_DOC_CHART_TEXT_BYTES);
    let chart = RichDocChart {
        kind,
        title: clean_title,
        legend,
        categories,
        series,
        alt,
        width_emu: width_emu.clamp(MIN_DOC_CHART_EMU, MAX_DOC_CHART_EMU),
        height_emu: height_emu.clamp(MIN_DOC_CHART_EMU, MAX_DOC_CHART_EMU),
    };
    Ok(chart.is_valid().then_some(chart))
}
