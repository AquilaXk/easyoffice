use crate::odf_hwpx_codecs::OdsUnpacked;
use crate::rtf_xml_helpers::{extract_attr_from_fragment, extract_tags_or_self_closing_with_attrs};
use crate::sheet_styling::{SheetState, SheetStyling};
use crate::XmlSanitizer;

pub(super) const XLSX_ROOT_RELS: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
    "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>",
    "</Relationships>"
);

pub(super) type SharedStringMap<'a> = crate::sheet_styling::xlsx_sheet_writer::SharedStringMap<'a>;

/// Whether `workbookPr` of the workbook part says the dates count from 1904.
pub(super) fn read_date1904(wb_xml: &str) -> bool {
    extract_tags_or_self_closing_with_attrs(wb_xml, "workbookPr")
        .into_iter()
        .next()
        .and_then(|(attrs, _)| extract_attr_from_fragment(attrs, "date1904"))
        .is_some_and(|v| matches!(v.trim(), "1" | "true"))
}

/// `xl/workbook.xml` and `xl/_rels/workbook.xml.rels` contents. A hidden sheet is written as
/// `state="hidden"` or `state="veryHidden"`, and the book opens on the first sheet that is shown
/// (ECMA-376 18.2.19 `sheet@state`, 18.2.1 `bookViews`).
pub(super) fn build_workbook_parts(
    active_sheets: &[OdsUnpacked],
    states: &[SheetState],
    stylings: &[SheetStyling],
) -> (String, String) {
    let first_shown = states
        .iter()
        .position(|&s| s == SheetState::Visible)
        .unwrap_or(0);
    let mut workbook_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
    );
    if stylings.first().is_some_and(|st| st.date1904) {
        workbook_xml.push_str("<workbookPr date1904=\"1\"/>");
    }
    if let Some(protect) = stylings.first().and_then(|st| st.workbook_protect.as_ref()) {
        workbook_xml
            .push_str(&crate::sheet_styling::xlsx_protect::workbook_protection_xml(protect));
    }
    if first_shown > 0 {
        workbook_xml.push_str(&format!(
            "<bookViews><workbookView activeTab=\"{first_shown}\"/></bookViews>"
        ));
    }
    workbook_xml.push_str("<sheets>");
    let mut wb_rels_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (i, (s_name, _)) in active_sheets.iter().enumerate() {
        let num = i + 1;
        let clean_name = if s_name.is_empty() {
            format!("Sheet{num}")
        } else {
            s_name.clone()
        };
        let state = states[i]
            .xlsx()
            .map_or(String::new(), |text| format!(" state=\"{text}\""));
        workbook_xml.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{num}\"{state} r:id=\"rId{num}\"/>",
            XmlSanitizer::escape(&clean_name)
        ));
        wb_rels_xml.push_str(&format!(
            "<Relationship Id=\"rId{num}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{num}.xml\"/>"
        ));
    }
    workbook_xml.push_str("</sheets>");
    let names: Vec<String> = active_sheets
        .iter()
        .enumerate()
        .map(|(i, (name, _))| {
            if name.is_empty() {
                format!("Sheet{}", i + 1)
            } else {
                name.clone()
            }
        })
        .collect();
    workbook_xml.push_str(&crate::sheet_styling::xlsx_names::defined_names_xml(
        &names, stylings,
    ));
    let calc_xml = crate::sheet_styling::sheet_calc_options::xlsx_calc_pr_xml(
        stylings
            .first()
            .map(|st| &st.calc_options)
            .unwrap_or(&crate::CalcOptions::default()),
    );
    workbook_xml.push_str(&calc_xml);
    workbook_xml.push_str("</workbook>");
    let styles_rid = active_sheets.len() + 1;
    let sst_rid = active_sheets.len() + 2;
    wb_rels_xml.push_str(&format!(
        "<Relationship Id=\"rId{styles_rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>"
    ));
    wb_rels_xml.push_str(&format!(
        "<Relationship Id=\"rId{sst_rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>"
    ));
    (workbook_xml, wb_rels_xml)
}

/// Unique `(text, phonetic)` entries with their SST indices and the total occurrence count.
pub(super) fn collect_shared_strings<'a>(
    active_sheets: &'a [OdsUnpacked],
    stylings: &'a [SheetStyling],
) -> (
    Vec<(&'a str, Option<&'a crate::CellPhonetic>)>,
    SharedStringMap<'a>,
    usize,
) {
    let mut shared_strings: Vec<(&'a str, Option<&'a crate::CellPhonetic>)> = Vec::new();
    let mut sst_map = SharedStringMap::new();
    let mut total_str_count = 0usize;
    for (sheet_idx, (_, cells)) in active_sheets.iter().enumerate() {
        let styling = stylings.get(sheet_idx);
        for &(row, col, ref val) in cells {
            if val.is_empty() {
                continue;
            }
            let kind = styling.map_or_else(
                || crate::CellValueKind::infer(val),
                |st| st.cell_kind(row, col, val),
            );
            let needs_sst = matches!(kind, crate::CellValueKind::Text)
                || (kind == crate::CellValueKind::Number
                    && crate::cell_numbers::numeric_cell_value(val).is_none()
                    && !val.trim().parse::<f64>().is_ok_and(f64::is_finite));
            if !needs_sst {
                continue;
            }
            let key = (
                val.as_str(),
                styling.and_then(|st| st.cell_phonetic(row, col, val)),
            );
            total_str_count += 1;
            if let std::collections::hash_map::Entry::Vacant(e) = sst_map.entry(key) {
                e.insert(shared_strings.len());
                shared_strings.push(key);
            }
        }
    }
    (shared_strings, sst_map, total_str_count)
}

pub(super) fn build_shared_strings_xml(
    shared_strings: &[(&str, Option<&crate::CellPhonetic>)],
    total_str_count: usize,
) -> String {
    let mut sst_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{total_str_count}\" uniqueCount=\"{}\">",
        shared_strings.len()
    );
    for &(s, ph) in shared_strings {
        crate::sheet_styling::xlsx_phonetic::push_si_xml(&mut sst_xml, s, ph);
    }
    sst_xml.push_str("</sst>");
    sst_xml
}
