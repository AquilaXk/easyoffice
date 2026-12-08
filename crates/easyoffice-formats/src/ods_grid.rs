//! Streaming OASIS ODF 1.3 (`§9.1` Tables) `content.xml` table grid walker and sink pipeline.
//!
//! Traverses `table:table`, `table:table-column`, row/column groups, `table:table-row`, and
//! `table:table-cell` / `table:covered-table-cell` events in one linear pass while bounding row
//! repeats, column repeats, space expansions, cell counts, and decoded byte totals.

use std::borrow::Cow;

use crate::cell_type::CellValueKind;
use crate::decode_budget::DecodeBudget;
use crate::odf_hwpx_codecs::{ods_budget_error, OdsMultiUnpacked};
use crate::sheet_styling::ods_cell_styles::OdsNamedStyles;
use crate::sheet_styling::ods_default_style::OdsDefaultStyles;
use crate::sheet_styling::ods_styles::{parse_automatic_styles_with_named, with_rules, StyleSink};
use crate::sheet_styling::sheet_rules::ods_rules_read::ValidationSink;
use crate::sheet_styling::SheetStyling;
use crate::xml_stream::{unescape_cow, Attrs, XmlEvent, XmlReader};
use crate::{EasyOfficeError, OdfCodec, XmlSanitizer};

const MAX_TEXT_SPACES: usize = 4096;
pub(crate) const MAX_ODS_SHEETS: usize = 1_024;
pub(crate) const MAX_SPILLS_PER_SHEET: usize = crate::MAX_SPILL_REFS;

/// Parsed fields of a single `<table:table-cell>` or `<table:covered-table-cell>`.
pub(crate) struct OdsCell<'a> {
    pub(crate) covered: bool,
    pub(crate) col_repeat: u32,
    pub(crate) explicit_row: Option<u32>,
    pub(crate) explicit_col: Option<u32>,
    pub(crate) text: Option<String>,
    pub(crate) kind: Option<CellValueKind>,
    pub(crate) style: Option<&'a str>,
    pub(crate) validation: Option<&'a str>,
    pub(crate) matrix: (Option<u32>, Option<u32>),
    pub(crate) link: Option<(Cow<'a, str>, Cow<'a, str>)>,
    pub(crate) multi_op_formula: Option<String>,
}

/// Sink receiving ODS table structure and row events during a single XML walk.
pub(crate) trait OdsSink {
    fn table(&mut self, attrs: &Attrs<'_>);
    fn scenario(&mut self, _attrs: &Attrs<'_>) {}
    fn column(&mut self, _attrs: &Attrs<'_>) {}
    fn group(&mut self, _columns: bool, _display: bool, _open: bool) {}
    fn row_filtered(&mut self, _filtered: bool) {}
    fn row_style(&mut self, _style: Option<&str>) {}
    fn row(&mut self, repeat: u32, cells: &[OdsCell<'_>]) -> Result<(), EasyOfficeError>;
    fn table_end(&mut self);
}

impl<A: OdsSink, B: OdsSink> OdsSink for (A, B) {
    fn table(&mut self, attrs: &Attrs<'_>) {
        self.0.table(attrs);
        self.1.table(attrs);
    }
    fn scenario(&mut self, attrs: &Attrs<'_>) {
        self.0.scenario(attrs);
        self.1.scenario(attrs);
    }
    fn column(&mut self, attrs: &Attrs<'_>) {
        self.0.column(attrs);
        self.1.column(attrs);
    }
    fn group(&mut self, columns: bool, display: bool, open: bool) {
        self.0.group(columns, display, open);
        self.1.group(columns, display, open);
    }
    fn row_filtered(&mut self, filtered: bool) {
        self.0.row_filtered(filtered);
        self.1.row_filtered(filtered);
    }
    fn row_style(&mut self, style: Option<&str>) {
        self.0.row_style(style);
        self.1.row_style(style);
    }
    fn row(&mut self, repeat: u32, cells: &[OdsCell<'_>]) -> Result<(), EasyOfficeError> {
        self.0.row(repeat, cells)?;
        self.1.row(repeat, cells)
    }
    fn table_end(&mut self) {
        self.0.table_end();
        self.1.table_end();
    }
}

/// Parses an ODF repeat count attribute, clamped to at least `1`.
#[inline]
pub(crate) fn repeat_value(value: &str) -> u32 {
    value.parse::<u32>().unwrap_or(1).max(1)
}

#[inline]
fn plain_name(name: &str) -> &str {
    name.strip_prefix("eo:").unwrap_or(name)
}

#[derive(Default)]
struct OdsCellFields<'a> {
    formula: Option<Cow<'a, str>>,
    value_type: Option<&'a str>,
    calcext_type: Option<&'a str>,
    boolean: Option<&'a str>,
    value: Option<Cow<'a, str>>,
    string_value: Option<Cow<'a, str>>,
    date_value: Option<Cow<'a, str>>,
    paragraphs: String,
    paragraph_count: usize,
}

struct CellAccumulator<'a> {
    cell: OdsCell<'a>,
    fields: OdsCellFields<'a>,
    depth: usize,
    paragraph_depth: usize,
    empty_paragraph: bool,
    want_text: bool,
    date1904: bool,
}

impl<'a> CellAccumulator<'a> {
    fn open(attrs: &Attrs<'a>, covered: bool, want_text: bool, date1904: bool) -> Self {
        let mut cell = OdsCell {
            covered,
            col_repeat: 1,
            explicit_row: None,
            explicit_col: None,
            text: None,
            kind: None,
            style: None,
            validation: None,
            matrix: (None, None),
            link: None,
            multi_op_formula: None,
        };
        let mut fields = OdsCellFields::default();
        for (name, value) in attrs.iter_raw() {
            match (plain_name(name), want_text) {
                ("table:number-columns-repeated", _) => cell.col_repeat = repeat_value(value),
                ("row", _) if cell.explicit_row.is_none() => cell.explicit_row = value.parse().ok(),
                ("col", _) if cell.explicit_col.is_none() => cell.explicit_col = value.parse().ok(),
                ("table:style-name", _) if cell.style.is_none() => cell.style = Some(value),
                ("table:number-matrix-rows-spanned", _) => cell.matrix.0 = value.parse().ok(),
                ("table:number-matrix-columns-spanned", _) => cell.matrix.1 = value.parse().ok(),
                ("table:content-validation-name", _) if cell.validation.is_none() => {
                    cell.validation = Some(value);
                }
                ("office:value-type" | "value-type", _) => {
                    fields.value_type.get_or_insert(value);
                }
                ("calcext:value-type", _) => {
                    fields.calcext_type.get_or_insert(value);
                }
                ("table:formula", true) => {
                    fields.formula.get_or_insert_with(|| unescape_cow(value));
                }
                ("office:boolean-value", true) => {
                    fields.boolean.get_or_insert(value);
                }
                ("office:value", true) => {
                    fields.value.get_or_insert_with(|| unescape_cow(value));
                }
                ("office:string-value", true) => {
                    fields
                        .string_value
                        .get_or_insert_with(|| unescape_cow(value));
                }
                ("office:date-value", true) => {
                    fields.date_value.get_or_insert_with(|| unescape_cow(value));
                }
                _ => {}
            }
        }
        Self {
            cell,
            fields,
            depth: 1,
            paragraph_depth: 0,
            empty_paragraph: false,
            want_text: want_text && !covered,
            date1904,
        }
    }

    fn feed(
        &mut self,
        event: &XmlEvent<'a>,
        empty_start: bool,
        budget: &mut DecodeBudget,
    ) -> Result<bool, EasyOfficeError> {
        match event {
            XmlEvent::Start { name, attrs } => {
                self.depth += 1;
                self.start_child(name, attrs, empty_start, budget)?;
            }
            XmlEvent::End(name) => {
                self.depth -= 1;
                if *name == "text:p" {
                    if self.empty_paragraph {
                        self.empty_paragraph = false;
                    } else {
                        self.paragraph_depth = self.paragraph_depth.saturating_sub(1);
                    }
                }
            }
            XmlEvent::Text(text) if self.want_text && self.paragraph_depth > 0 => {
                budget.charge(text.len(), "ODS 셀 텍스트")?;
                self.fields.paragraphs.push_str(text);
            }
            XmlEvent::Text(_) => {}
        }
        Ok(self.depth == 0)
    }

    fn start_child(
        &mut self,
        name: &str,
        attrs: &Attrs<'a>,
        empty_start: bool,
        budget: &mut DecodeBudget,
    ) -> Result<(), EasyOfficeError> {
        match name {
            "text:p" => {
                if self.paragraph_depth == 0 {
                    if self.want_text && self.fields.paragraph_count > 0 {
                        budget.charge(1, "ODS 단락 개행")?;
                        self.fields.paragraphs.push('\n');
                    }
                    self.fields.paragraph_count += 1;
                }
                if empty_start {
                    self.empty_paragraph = true;
                } else {
                    self.paragraph_depth += 1;
                }
            }
            _ if !self.want_text || self.paragraph_depth == 0 => {}
            "text:s" => {
                let count = attrs
                    .iter_raw()
                    .find(|(n, _)| matches!(*n, "text:c" | "c"))
                    .and_then(|(_, v)| unescape_cow(v).trim().parse::<usize>().ok())
                    .unwrap_or(1);
                budget.charge(count, "ODS 공백 확장")?;
                self.fields
                    .paragraphs
                    .extend(std::iter::repeat_n(' ', count.min(MAX_TEXT_SPACES)));
            }
            "text:a" if self.cell.link.is_none() => {
                let (mut href, mut title) = (None, Cow::Borrowed(""));
                for (attr, value) in attrs.iter_raw() {
                    match attr {
                        "xlink:href" => href = Some(unescape_cow(value)),
                        "office:title" => title = unescape_cow(value),
                        _ => {}
                    }
                }
                self.cell.link = href.map(|href| (href, title));
            }
            "text:tab" => {
                budget.charge(1, "ODS 탭")?;
                self.fields.paragraphs.push('\t');
            }
            "text:line-break" => {
                budget.charge(1, "ODS 줄바꿈")?;
                self.fields.paragraphs.push('\n');
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(mut self, want_text: bool) -> OdsCell<'a> {
        if want_text && !self.cell.covered {
            if let Some(raw_f) = self.fields.formula.as_deref() {
                if crate::sheet_styling::ods_whatif::is_multiple_operations_formula(raw_f) {
                    self.cell.multi_op_formula = self.fields.formula.take().map(Cow::into_owned);
                }
            }
            self.cell.kind = self.resolve_kind();
            self.cell.text = self.resolve_text();
        }
        self.cell
    }

    fn resolve_kind(&self) -> Option<CellValueKind> {
        let f = &self.fields;
        if f.formula.is_some() {
            return Some(CellValueKind::Formula);
        }
        match f.value_type.map(str::trim) {
            Some("string") => Some(CellValueKind::Text),
            Some("boolean") => Some(CellValueKind::Boolean),
            Some("float" | "currency" | "percentage") => Some(CellValueKind::Number),
            _ if f.boolean.is_some() => Some(CellValueKind::Boolean),
            _ if f.calcext_type.map(str::trim) == Some("error") => Some(CellValueKind::Error),
            _ => None,
        }
    }

    fn resolve_text(&mut self) -> Option<String> {
        let date1904 = self.date1904;
        let f = &mut self.fields;
        if let Some(raw) = f.formula.take() {
            return Some(OdfCodec::normalize_ods_formula(&raw));
        }
        if let Some(flag) = f.boolean {
            let trimmed = flag.trim();
            let truthy = trimmed.eq_ignore_ascii_case("true") || trimmed == "1";
            return Some(if truthy { "TRUE" } else { "FALSE" }.to_string());
        }
        if let Some(raw) = f.value.take() {
            return Some(raw.into_owned());
        }
        if let Some(date) = f.date_value.take() {
            return Some(
                crate::iso_serial::iso_to_serial(&date, date1904)
                    .unwrap_or_else(|| date.into_owned()),
            );
        }
        if let Some(raw) = f.string_value.take() {
            return Some(raw.into_owned());
        }
        let has_paragraph = f.paragraph_count > 0;
        if has_paragraph && !f.paragraphs.is_empty() {
            return Some(std::mem::take(&mut f.paragraphs));
        }
        let explicit = self.cell.explicit_row.is_some() || self.cell.explicit_col.is_some();
        (has_paragraph || explicit).then(String::new)
    }
}

/// Walks every top-level `<table:table>` in `xml` once, emitting events into `sink`.
pub(crate) fn walk_ods<S: OdsSink>(
    xml: &str,
    want_text: bool,
    date1904: bool,
    sink: &mut S,
    budget: &mut DecodeBudget,
) -> Result<(), EasyOfficeError> {
    let mut reader = XmlReader::unbounded(xml);
    let mut table_nesting = 0usize;
    let mut table_count = 0usize;
    let mut seen_row = false;
    let mut row_repeat: Option<u32> = None;
    let mut row_filtered = false;
    let mut row_style: Option<String> = None;
    let mut cells: Vec<OdsCell<'_>> = Vec::new();
    let mut cell: Option<CellAccumulator<'_>> = None;

    while let Some(event) = reader.next_event()? {
        if let Some(open) = cell.as_mut() {
            if open.feed(&event, reader.last_start_was_empty(), budget)? {
                if let Some(done) = cell.take() {
                    cells.push(done.finish(want_text));
                }
            }
            continue;
        }
        match event {
            XmlEvent::Start {
                name: "table:table",
                ref attrs,
            } => {
                if table_nesting == 0 {
                    table_count += 1;
                    if table_count > MAX_ODS_SHEETS {
                        return Err(ods_budget_error(
                            "ODS 시트 개수가 허용 상한(1,024)을 초과했습니다.",
                        ));
                    }
                    seen_row = false;
                    sink.table(attrs);
                }
                table_nesting += 1;
            }
            XmlEvent::End("table:table") if table_nesting > 0 => {
                table_nesting -= 1;
                if table_nesting == 0 {
                    sink.table_end();
                }
            }
            _ if table_nesting == 0 => {}
            XmlEvent::Start {
                name: name @ ("table:table-row-group" | "table:table-column-group"),
                ref attrs,
            } if row_repeat.is_none() => {
                let shown = attrs
                    .iter_raw()
                    .find(|(n, _)| *n == "table:display")
                    .is_none_or(|(_, v)| v != "false");
                sink.group(name == "table:table-column-group", shown, true);
            }
            XmlEvent::End(name @ ("table:table-row-group" | "table:table-column-group"))
                if row_repeat.is_none() =>
            {
                sink.group(name == "table:table-column-group", true, false);
            }
            XmlEvent::Start {
                name: "table:scenario",
                ref attrs,
            } if table_nesting == 1 && row_repeat.is_none() => sink.scenario(attrs),
            XmlEvent::Start {
                name: "table:table-column",
                ref attrs,
            } if !seen_row && row_repeat.is_none() => sink.column(attrs),
            XmlEvent::Start {
                name: "table:table-row",
                ref attrs,
            } if row_repeat.is_none() => {
                seen_row = true;
                cells.clear();
                row_filtered = attrs
                    .iter_raw()
                    .any(|(n, v)| n == "table:visibility" && v == "filter");
                row_style = attrs.get("table:style-name").map(Cow::into_owned);
                row_repeat = Some(
                    attrs
                        .iter_raw()
                        .find(|(n, _)| *n == "table:number-rows-repeated")
                        .map_or(1, |(_, v)| repeat_value(v)),
                );
            }
            XmlEvent::End("table:table-row") => {
                if let Some(repeat) = row_repeat.take() {
                    sink.row_filtered(row_filtered);
                    sink.row_style(row_style.take().as_deref());
                    sink.row(repeat, &cells)?;
                }
            }
            XmlEvent::Start {
                name: name @ ("table:table-cell" | "table:covered-table-cell"),
                ref attrs,
            } if row_repeat.is_some() => {
                cell = Some(CellAccumulator::open(
                    attrs,
                    name == "table:covered-table-cell",
                    want_text,
                    date1904,
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Extracts a sheet tab name from `table:name` or fallback `name`.
pub(crate) fn table_name(attrs: &Attrs<'_>) -> Option<String> {
    let find = |key: &str| {
        attrs
            .iter_raw()
            .find(|(n, _)| plain_name(n) == key)
            .map(|(_, v)| XmlSanitizer::unescape(v))
    };
    find("table:name").or_else(|| find("name"))
}

type MultiOpEntry = (u32, u32, crate::sheet_styling::ods_whatif::ParsedMultiOp);

struct GridTextSink {
    sheets: OdsMultiUnpacked,
    name: String,
    scenario_host_attr: Option<String>,
    scenario_name_attr: Option<String>,
    scenario_meta: Option<crate::sheet_styling::ods_whatif::OdsScenarioMeta>,
    raw_table_idx: usize,
    scenario_table_indices: Vec<usize>,
    scenarios: Vec<crate::sheet_styling::ods_whatif::OdsScenarioEntry>,
    cur_multi_ops: Vec<MultiOpEntry>,
    cur_multi_op_overflow: bool,
    table_multi_ops: Vec<(Vec<MultiOpEntry>, bool)>,
    cells: Vec<(u32, u32, String)>,
    current_row: u32,
    total_cells: usize,
    budget: DecodeBudget,
    want_spills: bool,
    spills: Vec<crate::SpillRef>,
    table_spills: Vec<Vec<crate::SpillRef>>,
}

impl GridTextSink {
    fn new(want_spills: bool) -> Self {
        Self {
            sheets: Vec::new(),
            name: String::new(),
            scenario_host_attr: None,
            scenario_name_attr: None,
            scenario_meta: None,
            raw_table_idx: 0,
            scenario_table_indices: Vec::new(),
            scenarios: Vec::new(),
            cur_multi_ops: Vec::new(),
            cur_multi_op_overflow: false,
            table_multi_ops: Vec::new(),
            cells: Vec::new(),
            current_row: 0,
            total_cells: 0,
            budget: DecodeBudget::new(),
            want_spills,
            spills: Vec::new(),
            table_spills: Vec::new(),
        }
    }

    fn emit_row(
        &mut self,
        cells: &[OdsCell<'_>],
        last_populated: usize,
        target_row: u32,
    ) -> Result<(), EasyOfficeError> {
        let mut current_col: u32 = 0;
        for (index, cell) in cells.iter().enumerate() {
            let next_col = current_col
                .checked_add(cell.col_repeat)
                .ok_or_else(|| ods_budget_error("ODS 열 반복 횟수가 허용 범위를 초과했습니다."))?;
            if index <= last_populated && next_col > OdfCodec::MAX_COLS + 1 {
                return Err(ods_budget_error(
                    "ODS 열 인덱스가 허용 범위를 초과했습니다.",
                ));
            }
            if cell.text.is_some() || cell.multi_op_formula.is_some() {
                for offset in 0..cell.col_repeat {
                    let r = cell.explicit_row.unwrap_or(target_row);
                    let c = cell
                        .explicit_col
                        .map(|ec| ec.saturating_add(offset))
                        .unwrap_or(current_col + offset);
                    if r > OdfCodec::MAX_ROWS || c > OdfCodec::MAX_COLS {
                        return Err(ods_budget_error("ODS 셀 좌표가 허용 범위를 초과했습니다."));
                    }
                    if let Some(raw_mo) = cell.multi_op_formula.as_deref() {
                        if cell.text.is_none() {
                            self.total_cells += 1;
                            if self.total_cells > OdfCodec::MAX_CELLS {
                                return Err(ods_budget_error(
                                    "ODS 셀 개수가 허용 예산(200,000)을 초과했습니다.",
                                ));
                            }
                        }
                        if self.cur_multi_ops.len()
                            >= crate::sheet_styling::sheet_whatif::MAX_SHEET_DATA_TABLE_CELLS
                                as usize
                        {
                            self.cur_multi_op_overflow = true;
                        } else if let Some(parsed) =
                            crate::sheet_styling::ods_whatif::parse_multiple_operations(
                                raw_mo, r, c,
                            )
                        {
                            self.cur_multi_ops.push((r, c, parsed));
                        }
                    }
                    let Some(text) = &cell.text else {
                        continue;
                    };
                    self.total_cells += 1;
                    if self.total_cells > OdfCodec::MAX_CELLS {
                        return Err(ods_budget_error(
                            "ODS 셀 개수가 허용 예산(200,000)을 초과했습니다.",
                        ));
                    }
                    self.budget.charge_cell(text.len(), "ODS 셀 텍스트")?;
                    if let (true, (Some(rows), Some(cols)), true) =
                        (self.want_spills, cell.matrix, text.starts_with('='))
                    {
                        if rows > 1 || cols > 1 {
                            if self.spills.len() >= MAX_SPILLS_PER_SHEET {
                                return Err(ods_budget_error(
                                    "ODS 시트당 배열 수식 스필 개수가 허용 상한을 초과했습니다.",
                                ));
                            }
                            self.spills.push(crate::SpillRef {
                                row: r,
                                col: c,
                                rows,
                                cols,
                            });
                        }
                    }
                    self.cells.push((r, c, text.clone()));
                }
            }
            current_col = next_col;
        }
        Ok(())
    }

    fn into_sheets(self) -> OdsMultiUnpacked {
        if self.sheets.is_empty() {
            vec![("Sheet1".to_string(), Vec::new())]
        } else {
            self.sheets
        }
    }
}

impl OdsSink for GridTextSink {
    fn table(&mut self, attrs: &Attrs<'_>) {
        self.name = table_name(attrs).unwrap_or_else(|| format!("Sheet{}", self.sheets.len() + 1));
        self.scenario_host_attr = attrs
            .iter_raw()
            .find(|(n, _)| *n == "eo:scenario-host")
            .map(|(_, v)| XmlSanitizer::unescape(v));
        self.scenario_name_attr = attrs
            .iter_raw()
            .find(|(n, _)| *n == "eo:scenario-name")
            .map(|(_, v)| XmlSanitizer::unescape(v));
        self.scenario_meta = None;
        self.cur_multi_ops = Vec::new();
        self.cur_multi_op_overflow = false;
        self.cells = Vec::new();
        self.current_row = 0;
    }

    fn scenario(&mut self, attrs: &Attrs<'_>) {
        if self.scenario_meta.is_none() {
            let prev = self.sheets.len().checked_sub(1);
            self.scenario_meta = Some(crate::sheet_styling::ods_whatif::parse_scenario_meta(
                &self.name,
                self.scenario_host_attr.as_deref(),
                self.scenario_name_attr.as_deref(),
                prev,
                attrs,
            ));
        }
    }

    fn row(&mut self, repeat: u32, cells: &[OdsCell<'_>]) -> Result<(), EasyOfficeError> {
        if repeat > OdfCodec::MAX_ROWS + 1 {
            return Err(ods_budget_error(
                "ODS 행 반복 횟수가 허용 범위를 초과했습니다.",
            ));
        }
        let mut last_populated = None;
        for (index, cell) in cells.iter().enumerate() {
            if cell.col_repeat > OdfCodec::MAX_COLS + 1 {
                return Err(ods_budget_error(
                    "ODS 열 반복 횟수가 허용 범위를 초과했습니다.",
                ));
            }
            if cell.text.is_some() || cell.multi_op_formula.is_some() {
                last_populated = Some(index);
            }
        }
        let Some(last_populated) = last_populated else {
            self.current_row = self.current_row.saturating_add(repeat);
            return Ok(());
        };
        let next_row = self
            .current_row
            .checked_add(repeat)
            .ok_or_else(|| ods_budget_error("ODS 행 반복 횟수가 허용 범위를 초과했습니다."))?;
        if next_row > OdfCodec::MAX_ROWS + 1 {
            return Err(ods_budget_error(
                "ODS 행 인덱스가 허용 범위를 초과했습니다.",
            ));
        }
        for offset in 0..repeat {
            let target_row = self.current_row + offset;
            if target_row > OdfCodec::MAX_ROWS {
                return Err(ods_budget_error("ODS 행 좌표가 허용 범위를 초과했습니다."));
            }
            self.emit_row(cells, last_populated, target_row)?;
        }
        self.current_row = next_row;
        Ok(())
    }

    fn table_end(&mut self) {
        let cur_idx = self.raw_table_idx;
        self.raw_table_idx += 1;
        let name = std::mem::take(&mut self.name);
        let mut cells = std::mem::take(&mut self.cells);
        let multi_ops = std::mem::take(&mut self.cur_multi_ops);
        let multi_op_overflow = std::mem::take(&mut self.cur_multi_op_overflow);
        let spills = crate::normalize_spills(
            &std::mem::take(&mut self.spills),
            OdfCodec::MAX_ROWS + 1,
            OdfCodec::MAX_COLS + 1,
        );
        if let Some(meta) = self.scenario_meta.take() {
            self.scenario_table_indices.push(cur_idx);
            self.scenarios.push((meta, cells));
            return;
        }
        if !spills.is_empty() {
            cells.retain(|(row, col, _)| {
                let before = spills.partition_point(|r| r.row <= *row);
                !crate::is_covered_by_spills(&spills[..before], *row, *col)
            });
        }
        self.table_spills.push(spills);
        self.table_multi_ops.push((multi_ops, multi_op_overflow));
        self.sheets.push((name, cells));
    }
}

/// Reads every worksheet table in `content_xml`.
pub(crate) fn read_ods_sheets(content_xml: &str) -> Result<OdsMultiUnpacked, EasyOfficeError> {
    let mut sink = GridTextSink::new(false);
    let mut budget = DecodeBudget::new();
    let date1904 = crate::sheet_styling::ods_date_system::is_date1904(content_xml);
    walk_ods(content_xml, true, date1904, &mut sink, &mut budget)?;
    Ok(sink.into_sheets())
}

#[cfg(test)]
pub(crate) fn read_ods_sheets_with_styling(
    content_xml: &str,
) -> Result<(OdsMultiUnpacked, Vec<(String, SheetStyling)>), EasyOfficeError> {
    let defaults = crate::sheet_styling::ods_default_style::read_default_styles(None, content_xml)?;
    read_ods_sheets_with_named(content_xml, &defaults, None)
}

/// Reads worksheets and their resolved styles (including named cell styles) from a single walk of `content_xml`.
pub(crate) fn read_ods_sheets_with_named(
    content_xml: &str,
    defaults: &OdsDefaultStyles,
    named: Option<&OdsNamedStyles>,
) -> Result<(OdsMultiUnpacked, Vec<(String, SheetStyling)>), EasyOfficeError> {
    let styles = parse_automatic_styles_with_named(content_xml, named);
    let mut sinks = (
        GridTextSink::new(true),
        (
            StyleSink::new_with_defaults(&styles, defaults.font.as_ref(), defaults.row_height),
            ValidationSink::default(),
        ),
    );
    let mut budget = DecodeBudget::new();
    let date1904 = crate::sheet_styling::ods_date_system::is_date1904(content_xml);
    walk_ods(content_xml, true, date1904, &mut sinks, &mut budget)?;
    let (mut text, (style, validation)) = sinks;
    let table_spills = std::mem::take(&mut text.table_spills);
    let table_multi_ops = std::mem::take(&mut text.table_multi_ops);
    let scenarios = std::mem::take(&mut text.scenarios);
    let scenario_indices = std::mem::take(&mut text.scenario_table_indices);
    let mut tables = with_rules(content_xml, style.into_tables(), validation);
    if !scenario_indices.is_empty() {
        let mut idx = 0usize;
        tables.retain(|_| {
            let keep = scenario_indices.binary_search(&idx).is_err();
            idx += 1;
            keep
        });
    }
    for (((_, styling), spills), (multi_ops, multi_op_overflow)) in
        tables.iter_mut().zip(table_spills).zip(table_multi_ops)
    {
        if !spills.is_empty() && !styling.cell_types.is_empty() {
            styling.cell_types.retain(|&packed, _| {
                let (row, col) = crate::cell_type::unpack_cell_pos(packed);
                let before = spills.partition_point(|r| r.row <= row);
                !crate::is_covered_by_spills(&spills[..before], row, col)
            });
        }
        styling.spills = spills;
        if multi_op_overflow {
            styling.what_if.rejected = styling.what_if.rejected.saturating_add(1);
        } else {
            crate::sheet_styling::ods_whatif::build_ods_data_tables(
                &multi_ops,
                &mut styling.what_if,
            );
        }
    }
    crate::sheet_styling::ods_whatif::attach_ods_scenarios(scenarios, &mut tables);
    Ok((text.into_sheets(), tables))
}

#[cfg(test)]
#[path = "ods_grid/tests.rs"]
mod tests;
