//! Tables in SpreadsheetML (PD-224): the `tableParts` element of a worksheet part, the sheet's
//! relationships of type `table` and the table parts `xl/tables/tableN.xml` (ECMA-376 18.5.1.2
//! `table`, 18.5.1.3 `tableColumn`, 18.5.1.5 `tableStyleInfo`, 18.3.1.88 `tableParts`). The model is
//! `sheet_table`; its header lists the reference implementations.
//!
//! The reader takes the tables a sheet lists in order, resolves each relationship against the sheet's
//! directory and reads the part with the event stream. A part that cannot be read, a table that
//! breaks a bound of the model or shares a cell with an earlier table is turned away and counted; a
//! workbook that lists more tables or columns than the budgets is refused as a whole. The writer
//! gives every table an id that is unique in the workbook, names its columns from the header cells
//! (the spreadsheet program refuses a table whose column names differ from its header cells) and writes the header
//! cells as strings.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::sheet_filter::SheetFilter;
use crate::sheet_names::fold_name;
use crate::sheet_styling::sheet_rules::xlsx_rules::DxfTable;
use crate::sheet_styling::table_style::TableStyleDef;
use crate::sheet_styling::xlsx_filter::{autofilter_xml, FilterScan};
use crate::sheet_styling::xlsx_filter_dxf::DxfColors;
use crate::sheet_styling::xlsx_sheet::decode_xlsx_escapes;
use crate::sheet_styling::{from_file_formula, to_file_formula};
use crate::sheet_table::xlsx_table_totals::{
    column_totals, formula_child, write_attributes, ColumnTotals, MAX_TOTALS_FORMULA_CHARS,
};
use crate::sheet_table::{SheetTable, TableRegistry, MAX_TABLES, MAX_TABLE_TEXT_CHARS};
use crate::xml_stream::{unescape_cow, Attrs, XmlEvent, XmlReader};
use crate::{CellBox, EasyOfficeError, XlsxCachedValue, XlsxFormulaCache, XmlSanitizer};

const TABLE_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
const REL_NAMESPACE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TABLE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
/// Events of one table part: a table of every column the grid has, with room for the rest.
const MAX_TABLE_PART_EVENTS: usize = 262_144;

// ---- reading -------------------------------------------------------------------------------------------

fn flag(attrs: &Attrs<'_>, name: &str) -> bool {
    matches!(attrs.get(name).as_deref(), Some("1" | "true"))
}

/// `0` or `1` (the counts of header and totals rows); `default` when the attribute is absent, `None`
/// for any other value.
fn count_flag(attrs: &Attrs<'_>, name: &str, default: bool) -> Option<bool> {
    match attrs.get(name).as_deref() {
        None => Some(default),
        Some("0") => Some(false),
        Some("1") => Some(true),
        Some(_) => None,
    }
}

/// The table of one part, or `None` when the part is not a table this model can hold.
#[cfg(test)]
fn parse_table(xml: &str) -> Option<SheetTable> {
    parse_table_with(xml, &[]).map(|(t, _)| t)
}

/// [`parse_table`] with the colours of the workbook's differential formats, which a colour filter names,
/// plus the optional 1-based `<table id="...">` attribute for `[MS-XLSX]` `tableSlicerCache` resolution.
fn parse_table_with(xml: &str, dxfs: &[DxfColors]) -> Option<(SheetTable, Option<u32>)> {
    let mut reader = XmlReader::with_budget(xml, MAX_TABLE_PART_EVENTS);
    let mut table: Option<SheetTable> = None;
    let mut table_id: Option<u32> = None;
    let mut filter = FilterScan::new(dxfs);
    let mut has_filter = false;
    let mut columns: Vec<String> = Vec::new();
    let mut calc_formulas: Vec<Option<String>> = Vec::new();
    let mut slicers = Vec::new();
    let mut in_calc_formula = false;
    let mut calc_buf = String::new();
    let mut max_columns = 0usize;
    while let Ok(Some(event)) = reader.next_event() {
        filter.feed(&event);
        match event {
            XmlEvent::Text(text) if in_calc_formula => {
                if calc_buf.len() + text.len() > MAX_TOTALS_FORMULA_CHARS * 4 {
                    return None;
                }
                calc_buf.push_str(&text);
                continue;
            }
            XmlEvent::End("calculatedColumnFormula") if in_calc_formula => {
                in_calc_formula = false;
                let trimmed = calc_buf.trim();
                if !trimmed.is_empty() {
                    let converted = format!("={}", from_file_formula(trimmed));
                    if converted.chars().count() > MAX_TOTALS_FORMULA_CHARS {
                        return None;
                    }
                    if let Some(slot) = calc_formulas.last_mut() {
                        *slot = Some(converted);
                    }
                }
                calc_buf.clear();
                continue;
            }
            _ => {}
        }
        let XmlEvent::Start { name, attrs } = event else {
            continue;
        };
        let local = name.rsplit(':').next().unwrap_or(name);
        match name {
            "table" if table.is_none() => {
                let range = attrs
                    .get("ref")
                    .filter(|r| r.contains(':'))
                    .and_then(|r| CellBox::parse(&r))?;
                let name = attrs.get("displayName").or_else(|| attrs.get("name"))?;
                table_id = attrs.get("id").and_then(|s| s.trim().parse::<u32>().ok());
                let mut t = SheetTable::new(name.into_owned(), range);
                t.header = count_flag(&attrs, "headerRowCount", true)?;
                t.totals = count_flag(&attrs, "totalsRowCount", false)?;
                max_columns = t.width() as usize;
                t.row_stripes = false;
                table = Some(t);
            }
            "autoFilter" => has_filter = true,
            "tableColumn" => {
                if columns.len() >= max_columns {
                    return None;
                }
                columns.push(decode_xlsx_escapes(attrs.get("name")?));
                calc_formulas.push(None);
            }
            "calculatedColumnFormula" if !columns.is_empty() => {
                in_calc_formula = true;
                calc_buf.clear();
            }
            "tableStyleInfo" => {
                let t = table.as_mut()?;
                t.style = attrs
                    .get("name")
                    .map(|n| n.into_owned())
                    .filter(|n| !n.is_empty());
                t.first_column = flag(&attrs, "showFirstColumn");
                t.last_column = flag(&attrs, "showLastColumn");
                t.row_stripes = flag(&attrs, "showRowStripes");
                t.column_stripes = flag(&attrs, "showColumnStripes");
            }
            _ if local == "slicer" && max_columns > 0 => {
                if slicers.len() >= crate::sheet_styling::xlsx_slicers::MAX_SLICERS_PER_TABLE {
                    return None;
                }
                if let Some(s) =
                    crate::sheet_styling::xlsx_slicers::parse_eo_slicer(&attrs, max_columns as u32)
                {
                    slicers.push(s);
                }
            }
            _ => {}
        }
    }
    let mut table = table?;
    if columns.len() != table.width() as usize {
        return None;
    }
    table.columns = columns;
    if calc_formulas.iter().any(Option::is_some) {
        table.calculated_columns = calc_formulas;
    }
    if table.header && !slicers.is_empty() {
        table.slicers = slicers;
    }
    if has_filter && table.header {
        let parsed = filter.finish_unbounded();
        table.hidden_buttons = parsed
            .as_ref()
            .map(|f| f.hidden_buttons.clone())
            .unwrap_or_default();
        table.filter = Some(parsed.map(|f| f.columns).unwrap_or_default());
    }
    Some((table, table_id))
}

/// The directory of a part and a relationship target resolved against it: an absolute target
/// (`/xl/tables/table1.xml`) is taken from the package root, `..` and `.` segments are folded.
fn resolve_target(dir: &str, target: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let joined;
    let path = if let Some(absolute) = target.strip_prefix('/') {
        absolute
    } else {
        joined = format!("{dir}/{target}");
        &joined
    };
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// The ids of the `tablePart` elements of a worksheet part; an error when it lists more than the
/// workbook's budget.
fn table_part_ids(sheet_xml: &str) -> Result<Vec<String>, EasyOfficeError> {
    let Some(start) = sheet_xml.rfind("<tableParts") else {
        return Ok(Vec::new());
    };
    let rest = &sheet_xml[start..];
    let block = rest.find("</tableParts>").map_or(rest, |end| &rest[..end]);
    let mut reader = XmlReader::unbounded(block);
    let mut ids = Vec::new();
    while let Ok(Some(event)) = reader.next_event() {
        let XmlEvent::Start {
            name: "tablePart",
            attrs,
        } = event
        else {
            continue;
        };
        if ids.len() >= MAX_TABLES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트가 나열한 표 수가 허용 상한({MAX_TABLES})을 초과했습니다."
            )));
        }
        // A part without an id is a dangling element: a placeholder keeps it counted as turned away.
        ids.push(
            attrs
                .get("r:id")
                .map(|v| v.into_owned())
                .unwrap_or_default(),
        );
    }
    Ok(ids)
}

/// The targets of the `table` relationships of the sheet part `part_path` that are in `wanted`.
fn table_targets(
    entries: &HashMap<&str, &[u8]>,
    part_path: &str,
    wanted: &HashSet<&str>,
) -> HashMap<String, String> {
    let (dir, file) = part_path.rsplit_once('/').unwrap_or(("", part_path));
    let mut out = HashMap::new();
    let Some(rels) = entries
        .get(format!("{dir}/_rels/{file}.rels").as_str())
        .and_then(|data| std::str::from_utf8(data).ok())
    else {
        return out;
    };
    let mut reader = XmlReader::unbounded(rels);
    while let Ok(Some(event)) = reader.next_event() {
        let XmlEvent::Start {
            name: "Relationship",
            attrs,
        } = event
        else {
            continue;
        };
        let (mut is_table, mut id, mut target) = (false, None, None);
        for (name, value) in attrs.iter_raw() {
            match name {
                "Type" => is_table = value == TABLE_RELATIONSHIP,
                "Id" => id = Some(unescape_cow(value)),
                "Target" => target = Some(unescape_cow(value)),
                _ => {}
            }
        }
        if let (true, Some(id), Some(target)) = (is_table, id, target) {
            if wanted.contains(id.as_ref()) {
                out.insert(id.into_owned(), target.into_owned());
            }
        }
    }
    out
}

/// Reads the tables of the worksheet part `part_path` into `tables`; returns how many it turned away.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_sheet_tables(
    sheet_idx: usize,
    sheet_xml: &str,
    part_path: &str,
    entries: &HashMap<&str, &[u8]>,
    registry: &mut TableRegistry,
    tables: &mut Vec<SheetTable>,
    dxfs: &[DxfColors],
    styles: &HashMap<String, TableStyleDef>,
) -> Result<u32, EasyOfficeError> {
    let ids = table_part_ids(sheet_xml)?;
    if ids.is_empty() {
        return Ok(0);
    }
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let targets = table_targets(entries, part_path, &wanted);
    let dir = part_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let mut rejected = 0u32;
    for id in &ids {
        // A table part is one table of one sheet: a part listed again is turned away without being read.
        let parsed = targets
            .get(id)
            .and_then(|target| resolve_target(dir, target))
            .filter(|path| registry.claim_part(path))
            .and_then(|path| entries.get(path.as_str()).copied())
            .and_then(|data| std::str::from_utf8(data).ok())
            .and_then(|xml| parse_table_with(xml, dxfs))
            .map(|(mut table, table_id)| {
                table.style_def = table
                    .style
                    .as_ref()
                    .and_then(|name| styles.get(name))
                    .cloned();
                (table, table_id)
            });
        let admitted = match parsed {
            Some((table, table_id)) => {
                let ok = registry.admit(tables, table)?;
                if ok {
                    if let Some(tid) = table_id {
                        registry.table_ids.push((tid, sheet_idx, tables.len() - 1));
                    }
                }
                ok
            }
            None => {
                registry.note_turned_away()?;
                false
            }
        };
        rejected += u32::from(!admitted);
    }
    Ok(rejected)
}

// ---- writing -------------------------------------------------------------------------------------------

/// The header cells of the tables of one sheet, to write them as strings.
#[derive(Debug, Default)]
pub(crate) struct HeaderCells {
    /// `(row, first column, last column)`, sorted.
    spans: Vec<(u32, u32, u32)>,
}

impl HeaderCells {
    pub(crate) fn new(tables: &[SheetTable]) -> Self {
        let mut spans: Vec<_> = tables
            .iter()
            .filter(|t| t.header)
            .map(|t| (t.range.row0, t.range.col0, t.range.col1))
            .collect();
        spans.sort_unstable();
        Self { spans }
    }

    pub(crate) fn contains(&self, row: u32, col: u32) -> bool {
        let from = self.spans.partition_point(|s| s.0 < row);
        self.spans[from..]
            .iter()
            .take_while(|s| s.0 == row)
            .any(|&(_, c0, c1)| (c0..=c1).contains(&col))
    }
}

/// `text` as a table column name: a line break, a carriage return and a tab are written as `_xHHHH_`.
fn escape_column_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' | '\r' | '\t' => {
                let _ = write!(out, "_x{:04x}_", c as u32);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Whether `text` can be a column name as it stands: not empty, not a formula, not too long.
fn usable_header(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('=') && text.chars().count() <= MAX_TABLE_TEXT_CHARS
}

/// The column names of `table`: the header cells' text when it is usable and not taken, else the name the
/// model holds, else `ColumnN`; a taken name gets a number appended as the spreadsheet program does. With
/// `header_text` the cells whose text differs are listed in the second result with the name they get.
fn resolve_columns<'a>(
    table: &SheetTable,
    header_text: impl Fn(u32) -> Option<&'a str>,
) -> (Vec<String>, Vec<(u32, String)>) {
    let mut taken = HashSet::new();
    let mut next_suffix: HashMap<String, u32> = HashMap::new();
    let mut names = Vec::with_capacity(table.columns.len());
    let mut fixes = Vec::new();
    for (i, model) in table.columns.iter().enumerate() {
        let col = table.range.col0 + i as u32;
        let text = header_text(col);
        let base = match text {
            Some(t) if table.header && usable_header(t) => t,
            _ if !model.is_empty() => model,
            _ => "",
        };
        let base = if base.is_empty() {
            format!("Column{}", i + 1)
        } else {
            base.to_string()
        };
        let mut name = base.clone();
        if !taken.insert(fold_name(&name)) {
            // The next number to try for this name continues where the last repeat stopped, so a run of equal
            // headers costs one step each.
            let next = next_suffix.entry(fold_name(&base)).or_insert(1);
            loop {
                *next += 1;
                let suffix = next.to_string();
                let keep = MAX_TABLE_TEXT_CHARS - suffix.len();
                name = base.chars().take(keep).collect::<String>() + &suffix;
                if taken.insert(fold_name(&name)) {
                    break;
                }
            }
        }
        if table.header && text != Some(name.as_str()) {
            fixes.push((col, name.clone()));
        }
        names.push(name);
    }
    (names, fixes)
}

/// Serializes an OOXML `<table xmlns="...">` part (`ECMA-376 Part 1 §18.5.1.2-5`).
fn table_xml(
    id: usize,
    table: &SheetTable,
    columns: &[String],
    calc: &[Option<String>],
    totals: &[ColumnTotals],
    dxf: &DxfTable,
) -> String {
    let esc_name = XmlSanitizer::escape(&table.name);
    let mut out = String::with_capacity(512 + columns.len() * 64);
    let _ = write!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <table xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         id=\"{id}\" name=\"{esc_name}\" displayName=\"{esc_name}\" ref=\"{}\"",
        table.range.to_a1()
    );
    if !table.header {
        out.push_str(" headerRowCount=\"0\"");
    }
    out.push_str(if table.totals {
        " totalsRowCount=\"1\">"
    } else {
        " totalsRowShown=\"0\">"
    });
    if let Some(conditions) = &table.filter {
        let mut filter = SheetFilter::new(table.filter_range());
        filter.columns.clone_from(conditions);
        filter.hidden_buttons.clone_from(&table.hidden_buttons);
        out.push_str(&autofilter_xml(&filter, dxf));
    }
    write_table_columns(&mut out, table, columns, calc, totals);
    write_table_style_info(&mut out, table, dxf);
    crate::sheet_styling::xlsx_slicers::write_table_slicers_ext(&mut out, &table.slicers);
    out.push_str("</table>");
    out
}

fn write_table_columns(
    out: &mut String,
    table: &SheetTable,
    columns: &[String],
    calc: &[Option<String>],
    totals: &[ColumnTotals],
) {
    let _ = write!(out, "<tableColumns count=\"{}\">", columns.len());
    for (i, column) in columns.iter().enumerate() {
        let _ = write!(
            out,
            "<tableColumn id=\"{}\" name=\"{}\"",
            i + 1,
            XmlSanitizer::escape(&escape_column_name(column))
        );
        let tot = totals.get(i).filter(|_| table.totals);
        if let Some(t) = tot {
            write_attributes(out, t);
        }
        let calc_body = calc.get(i).and_then(Option::as_deref);
        let tot_elem = tot.and_then(formula_child);
        if calc_body.is_some() || tot_elem.is_some() {
            out.push('>');
            if let Some(f) = calc_body {
                let _ = write!(
                    out,
                    "<calculatedColumnFormula>{}</calculatedColumnFormula>",
                    XmlSanitizer::escape(f)
                );
            }
            if let Some(t) = tot_elem {
                out.push_str(&t);
            }
            out.push_str("</tableColumn>");
        } else {
            out.push_str("/>");
        }
    }
    out.push_str("</tableColumns>");
}

fn write_table_style_info(out: &mut String, table: &SheetTable, dxf: &DxfTable) {
    out.push_str("<tableStyleInfo");
    if let Some(style) = dxf.table_style_name(table).or(table.style.as_deref()) {
        let _ = write!(out, " name=\"{}\"", XmlSanitizer::escape(style));
    }
    let _ = write!(
        out,
        " showFirstColumn=\"{}\" showLastColumn=\"{}\" showRowStripes=\"{}\" showColumnStripes=\"{}\"/>",
        u8::from(table.first_column),
        u8::from(table.last_column),
        u8::from(table.row_stripes),
        u8::from(table.column_stripes),
    );
}

/// What a sheet's tables add to the package.
#[derive(Debug, Default)]
pub(crate) struct SheetTables {
    /// The sheet's cells with the header cells that had to change, when any did.
    pub(crate) cells: Option<Vec<(u32, u32, String)>>,
    /// The `tableParts` element for the end of the worksheet part.
    pub(crate) parts_xml: String,
    /// `<ext uri="...">...</ext>` elements emitted inside the worksheet's single trailing `<extLst>`.
    pub(crate) ext_xml: String,
    /// `Relationship` elements for the sheet's relationships part.
    pub(crate) rels: String,
}

/// Writes the tables of a workbook: the parts and the content types are collected here, the sheets'
/// own pieces come from [`TableWriter::add_sheet`].
#[derive(Debug, Default)]
pub(crate) struct TableWriter {
    count: usize,
    pub(crate) parts: Vec<(String, Vec<u8>)>,
    pub(crate) content_types: String,
    pub(crate) slicers: crate::sheet_styling::xlsx_slicers::SlicerPackageWriter,
}

impl TableWriter {
    pub(crate) fn add_sheet(
        &mut self,
        tables: &[SheetTable],
        cells: &[(u32, u32, String)],
        cache: Option<&XlsxFormulaCache>,
        dxf: &DxfTable,
    ) -> SheetTables {
        if tables.is_empty() {
            return SheetTables::default();
        }
        let mut by_row: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, t) in tables.iter().enumerate().filter(|(_, t)| t.header) {
            by_row.entry(t.range.row0).or_default().push(i);
        }
        let mut totals_by_row: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, t) in tables.iter().enumerate().filter(|(_, t)| t.totals) {
            totals_by_row.entry(t.range.row1).or_default().push(i);
        }
        // Single pass over `cells` for header text, totals cells, and per-column data formulas (PD-232, PD-237).
        let mut totals_cells: HashMap<(usize, u32), &str> = HashMap::new();
        let mut data_formulas: HashMap<(usize, u32), (usize, Option<&str>, bool)> = HashMap::new();
        for (row, col, raw) in cells {
            for &i in totals_by_row.get(row).into_iter().flatten() {
                if (tables[i].range.col0..=tables[i].range.col1).contains(col) {
                    totals_cells.insert((i, *col), raw.as_str());
                }
            }
            for (i, t) in tables.iter().enumerate() {
                let d0 = t.range.row0 + u32::from(t.header);
                let d1 = t.range.row1.saturating_sub(u32::from(t.totals));
                if (*row >= d0 && *row <= d1) && (t.range.col0..=t.range.col1).contains(col) {
                    let entry = data_formulas.entry((i, *col)).or_insert((0, None, true));
                    entry.0 += 1;
                    if !raw.starts_with('=') || raw[1..].trim().is_empty() {
                        entry.2 = false;
                    } else if entry.1.is_none() {
                        entry.1 = Some(raw.as_str());
                    } else if entry.1 != Some(raw.as_str()) {
                        entry.2 = false;
                    }
                }
            }
        }
        // A header cell holds text: a formula there is its result, which the spreadsheet program also keeps
        // as fixed text.
        let mut texts: HashMap<(usize, u32), Cow<'_, str>> = HashMap::new();
        let mut formulas: Vec<Vec<u32>> = vec![Vec::new(); tables.len()];
        for (row, col, raw) in cells {
            for &i in by_row.get(row).into_iter().flatten() {
                if (tables[i].range.col0..=tables[i].range.col1).contains(col) {
                    let text = match (
                        raw.starts_with('='),
                        cache.and_then(|c| c.get(&(*row, *col))),
                    ) {
                        (true, Some(value)) => Cow::Owned(cached_text(value)),
                        _ => Cow::Borrowed(raw.as_str()),
                    };
                    texts.insert((i, *col), text);
                    if raw.starts_with('=') {
                        formulas[i].push(*col);
                    }
                }
            }
        }
        let mut fixes: HashMap<(u32, u32), String> = HashMap::new();
        let mut out = SheetTables::default();
        let _ = write!(
            out.parts_xml,
            "<tableParts xmlns:r=\"{REL_NAMESPACE}\" count=\"{}\">",
            tables.len()
        );
        for (i, table) in tables.iter().enumerate() {
            let (names, header_fixes) =
                resolve_columns(table, |col| texts.get(&(i, col)).map(|t| t.as_ref()));
            fixes.extend(
                header_fixes
                    .into_iter()
                    .map(|(col, name)| ((table.range.row0, col), name)),
            );
            // A formula in a header cell becomes the text of its name, whatever it computed.
            for &col in &formulas[i] {
                let name = &names[(col - table.range.col0) as usize];
                fixes.insert((table.range.row0, col), name.clone());
            }
            let data_rows = (table.range.row1
                - u32::from(table.totals)
                - (table.range.row0 + u32::from(table.header))
                + 1) as usize;
            let calc: Vec<Option<String>> = (0..names.len())
                .map(|k| {
                    let col = table.range.col0 + k as u32;
                    let model = table
                        .calculated_columns
                        .get(k)
                        .and_then(Option::as_deref)
                        .and_then(|s| s.strip_prefix('='))
                        .map(str::trim)
                        .filter(|b| !b.is_empty());
                    let uniform = data_formulas
                        .get(&(i, col))
                        .filter(|(cnt, f, same)| *same && *cnt == data_rows && f.is_some())
                        .and_then(|(_, f, _)| f.and_then(|s| s.strip_prefix('=')).map(str::trim));
                    let body = uniform.or(model)?;
                    let canonical = crate::structured_ref::to_file_refs(body, Some(&table.name));
                    let file_f = to_file_formula(canonical.as_deref().unwrap_or(body));
                    (file_f.chars().count() <= MAX_TOTALS_FORMULA_CHARS).then_some(file_f)
                })
                .collect();
            let totals: Vec<ColumnTotals> = names
                .iter()
                .enumerate()
                .map(|(k, name)| {
                    let col = table.range.col0 + k as u32;
                    column_totals(totals_cells.get(&(i, col)).copied(), &table.name, name)
                })
                .collect();
            self.count += 1;
            let n = self.count;
            let _ = write!(
                self.content_types,
                "<Override PartName=\"/xl/tables/table{n}.xml\" ContentType=\"{TABLE_CONTENT_TYPE}\"/>"
            );
            self.parts.push((
                format!("xl/tables/table{n}.xml"),
                table_xml(n, table, &names, &calc, &totals, dxf).into_bytes(),
            ));
            let _ = write!(out.parts_xml, "<tablePart r:id=\"rIdT{n}\"/>");
            let _ = write!(
                out.rels,
                "<Relationship Id=\"rIdT{n}\" Type=\"{TABLE_RELATIONSHIP}\" Target=\"../tables/table{n}.xml\"/>"
            );
            self.slicers.add_table(n, table, &names);
        }
        out.parts_xml.push_str("</tableParts>");
        out.ext_xml = self.slicers.finish_sheet(&mut out.rels);
        if !fixes.is_empty() {
            out.cells = Some(patched_cells(cells, fixes));
        }
        out
    }
}

/// The text a computed formula value shows in a header cell.
fn cached_text(value: &XlsxCachedValue) -> String {
    match value {
        XlsxCachedValue::Number(n) => n.to_string(),
        XlsxCachedValue::Text(text) => text.clone(),
        XlsxCachedValue::Boolean(b) => b.to_string().to_uppercase(),
    }
}

/// `cells` with the text of the cells in `fixes` replaced, and the ones that were missing added.
fn patched_cells(
    cells: &[(u32, u32, String)],
    mut fixes: HashMap<(u32, u32), String>,
) -> Vec<(u32, u32, String)> {
    let mut out: Vec<_> = cells
        .iter()
        .map(|(row, col, raw)| match fixes.remove(&(*row, *col)) {
            Some(text) => (*row, *col, text),
            None => (*row, *col, raw.clone()),
        })
        .collect();
    out.extend(fixes.into_iter().map(|((row, col), text)| (row, col, text)));
    out
}

/// The relationships part of a sheet: the hyperlink part `links` (a whole document, when the sheet has
/// external links) with the table relationships `tables` added, or a new part for the tables alone.
pub(crate) fn merge_relationships(links: Option<String>, tables: &str) -> Option<String> {
    if tables.is_empty() {
        return links;
    }
    Some(match links {
        Some(doc) => doc.replace("</Relationships>", &format!("{tables}</Relationships>")),
        None => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{tables}</Relationships>"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(name: &str, range: &str) -> SheetTable {
        SheetTable::new(name, CellBox::parse(range).unwrap())
    }

    #[test]
    fn a_written_table_reads_back_with_every_field() {
        let mut t = table("Sales2024", "B2:D9");
        t.totals = true;
        t.columns = vec!["Region".into(), "Q1".into(), "a\nb".into()];
        t.style = Some("TableStyleMedium9".into());
        t.first_column = true;
        t.column_stripes = true;
        t.filter = Some(Vec::new());
        let xml = table_xml(7, &t, &t.columns, &[], &[], &DxfTable::default());
        assert!(xml.contains("id=\"7\"") && xml.contains("totalsRowCount=\"1\""));
        assert!(xml.contains("<autoFilter ref=\"B2:D8\"/>"), "{xml}");
        assert!(xml.contains("name=\"a_x000a_b\""));
        XmlSanitizer::validate_safe_xml(&xml).unwrap();
        assert_eq!(parse_table(&xml), Some(t));
    }

    #[test]
    fn a_table_without_header_or_style_round_trips() {
        let mut t = table("T", "A1:B3");
        t.header = false;
        t.row_stripes = false;
        let xml = table_xml(1, &t, &t.columns, &[], &[], &DxfTable::default());
        assert!(xml.contains("headerRowCount=\"0\"") && !xml.contains("<autoFilter"));
        assert_eq!(parse_table(&xml), Some(t));
    }

    #[test]
    fn hostile_names_are_escaped_and_survive() {
        let mut t = table("Tab1", "A1:B2");
        t.columns = vec!["\"<>&".into(), "x' y".into()];
        t.style = Some("\"<>&'".into());
        let xml = table_xml(1, &t, &t.columns, &[], &[], &DxfTable::default());
        XmlSanitizer::validate_safe_xml(&xml).unwrap();
        assert_eq!(parse_table(&xml), Some(t));
    }

    #[test]
    fn the_reader_follows_the_schema_defaults_and_refuses_what_it_cannot_hold() {
        let plain = "<table id=\"1\" name=\"A\" displayName=\"A\" ref=\"A1:B3\"><tableColumns count=\"2\"><tableColumn id=\"1\" name=\"x\"/><tableColumn id=\"2\" name=\"y\"/></tableColumns></table>";
        let t = parse_table(plain).unwrap();
        assert!(t.header && !t.totals && t.style.is_none() && !t.row_stripes && t.filter.is_none());
        assert!(parse_table(&plain.replace("A1:B3", "A1:B")).is_none());
        assert!(parse_table(&plain.replace("A1:B3", "A1")).is_none());
        assert!(parse_table(&plain.replace("<tableColumn id=\"2\" name=\"y\"/>", "")).is_none());
        assert!(parse_table(&plain.replace("ref=", "headerRowCount=\"2\" ref=")).is_none());
        assert!(parse_table("<nothing/>").is_none());
    }

    #[test]
    fn the_filter_conditions_of_a_table_are_kept() {
        let xml = concat!(
            "<table id=\"1\" name=\"F\" displayName=\"F\" ref=\"B2:D400000\"><autoFilter ref=\"B2:D400000\">",
            "<filterColumn colId=\"1\"><filters blank=\"1\"><filter val=\"x\"/></filters></filterColumn></autoFilter>",
            "<tableColumns count=\"3\"><tableColumn id=\"1\" name=\"a\"/><tableColumn id=\"2\" name=\"b\"/>",
            "<tableColumn id=\"3\" name=\"c\"/></tableColumns></table>"
        );
        let t = parse_table(xml).unwrap();
        let conditions = t.filter.unwrap();
        assert_eq!(conditions.len(), 1);
        assert_eq!(conditions[0].col, 2);
    }

    #[test]
    fn targets_resolve_against_the_sheet_directory() {
        assert_eq!(
            resolve_target("xl/worksheets", "../tables/table1.xml").as_deref(),
            Some("xl/tables/table1.xml")
        );
        assert_eq!(
            resolve_target("xl/worksheets", "/xl/tables/table2.xml").as_deref(),
            Some("xl/tables/table2.xml")
        );
        assert_eq!(resolve_target("xl/worksheets", "../../../x.xml"), None);
    }

    #[test]
    fn columns_follow_the_header_cells_and_repair_what_cannot_be_a_name() {
        let t = table("T", "A1:E3");
        let headers = ["Name", "name", "", "=A1", "x"];
        let (names, fixes) = resolve_columns(&t, |c| headers.get(c as usize).copied());
        assert_eq!(names, ["Name", "name2", "Column3", "Column4", "x"]);
        let fixed: Vec<u32> = fixes.iter().map(|f| f.0).collect();
        assert_eq!(fixed, [1, 2, 3]);
        let mut headless = table("T", "A1:B3");
        headless.header = false;
        headless.columns = vec!["p".into(), "p".into()];
        let (names, fixes) = resolve_columns(&headless, |_| Some("ignored"));
        assert_eq!(names, ["p", "p2"]);
        assert!(fixes.is_empty());
    }

    #[test]
    fn repeated_names_count_on_from_the_last_repeat_and_skip_taken_numbers() {
        let t = table("T", "A1:F3");
        let headers = ["a", "a2", "a", "a", "A", "a"];
        let (names, _) = resolve_columns(&t, |c| headers.get(c as usize).copied());
        assert_eq!(names, ["a", "a2", "a3", "a4", "A5", "a6"]);
    }

    #[test]
    fn a_formula_in_a_header_cell_becomes_the_text_of_its_result() {
        let mut cache = XlsxFormulaCache::new();
        cache.insert((0, 0), XlsxCachedValue::Text("Total".into()));
        cache.insert((0, 1), XlsxCachedValue::Number(2024.0));
        cache.insert((0, 2), XlsxCachedValue::Boolean(true));
        let cells: Vec<(u32, u32, String)> = ["=B9", "=B8", "=B7", "=B6", "plain"]
            .iter()
            .enumerate()
            .map(|(c, t)| (0, c as u32, (*t).to_string()))
            .collect();
        let mut writer = TableWriter::default();
        let out = writer.add_sheet(
            &[table("T", "A1:E3")],
            &cells,
            Some(&cache),
            &DxfTable::default(),
        );
        let patched = out.cells.unwrap();
        let text = |c: u32| patched.iter().find(|x| x.1 == c).unwrap().2.clone();
        assert_eq!([text(0), text(1), text(2)], ["Total", "2024", "TRUE"]);
        // No computed value: the name the table had; the cell no longer holds the formula.
        assert_eq!(text(3), "Column4");
        assert_eq!(text(4), "plain");
        let xml = String::from_utf8(writer.parts[0].1.clone()).unwrap();
        assert!(
            xml.contains("name=\"Total\"")
                && xml.contains("name=\"2024\"")
                && xml.contains("name=\"TRUE\"")
        );
    }

    #[test]
    fn header_cells_are_found_by_row_and_column() {
        let mut other = table("U", "F5:G8");
        other.header = false;
        let headers = HeaderCells::new(&[table("T", "B2:D9"), other]);
        assert!(headers.contains(1, 1) && headers.contains(1, 3));
        assert!(!headers.contains(1, 4) && !headers.contains(2, 1) && !headers.contains(4, 5));
    }

    #[test]
    fn the_writer_gives_unique_ids_and_patches_header_cells() {
        let mut writer = TableWriter::default();
        let cells = vec![(0, 0, "A".to_string()), (0, 1, "A".to_string())];
        let first = writer.add_sheet(&[table("T", "A1:B3")], &cells, None, &DxfTable::default());
        let second = writer.add_sheet(&[table("U", "A1:B3")], &[], None, &DxfTable::default());
        assert_eq!(writer.parts.len(), 2);
        assert_eq!(writer.parts[1].0, "xl/tables/table2.xml");
        assert!(first.rels.contains("Target=\"../tables/table1.xml\""));
        assert!(second.parts_xml.contains("rIdT2"));
        let patched = first.cells.unwrap();
        assert!(patched.contains(&(0, 1, "A2".to_string())));
        let added = second.cells.unwrap();
        assert!(added.contains(&(0, 0, "Column1".to_string())) && added.len() == 2);
    }

    #[test]
    fn merged_relationships_keep_the_links_and_add_the_tables() {
        let links =
            "<Relationships xmlns=\"x\"><Relationship Id=\"rId1\"/></Relationships>".to_string();
        let merged = merge_relationships(Some(links), "<Relationship Id=\"rIdT1\"/>").unwrap();
        assert!(merged.contains("rId1") && merged.contains("rIdT1"));
        assert!(merge_relationships(None, "").is_none());
        assert!(merge_relationships(None, "<Relationship Id=\"a\"/>")
            .unwrap()
            .starts_with("<?xml"));
    }
}
