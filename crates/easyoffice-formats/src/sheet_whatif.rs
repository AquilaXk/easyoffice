//! 가상 분석 모델과 XLSX 읽기·쓰기 (PD-464): 시나리오 관리자의 시나리오와 데이터 테이블.
//!
//! - 시나리오: 워크시트의 `<scenarios current show><scenario name locked hidden count user comment><inputCells r val/></scenario></scenarios>`
//!   (ECMA-376 18.3.1.80·18.3.1.81·18.3.1.46). 값은 글자 그대로다(수식도 글자로 둔다).
//! - 데이터 테이블: 결과 영역 왼쪽 위 셀의 `<f t="dataTable" ref="B2:B6" dt2D dtr r1 r2/>`(18.3.1.40). 나머지 칸은 계산된 값만 가진 보통 셀이다.
//!   1변수는 `dtr`이 1이면 행 입력 셀, 0이면 열 입력 셀이 `r1`이고, 2변수(`dt2D` 1)는 `r1`이 행 입력 셀, `r2`가 열 입력 셀이다.
//!
//! 한도는 먼저 본다. 시나리오 [`MAX_SCENARIOS`]개, 시나리오당 변경 셀 [`MAX_SCENARIO_CELLS`]개(공식 한도), 데이터 테이블 [`MAX_DATA_TABLES`]개,
//! 결과 칸 [`MAX_DATA_TABLE_CELLS`]개. 넘거나 읽을 수 없는 항목은 버리고 `rejected`에 센다. 참조 구현은 없고 명세만 따랐다.

use std::collections::HashMap;
use std::fmt::Write;

use crate::rtf_xml_helpers::{
    extract_attr_from_fragment, extract_balanced_elements, parse_a1_zero_based, write_col_letters,
};
use crate::XmlSanitizer;

pub const MAX_SCENARIOS: usize = 256;
pub const MAX_SCENARIO_CELLS: usize = 32;
pub const MAX_DATA_TABLES: usize = 256;
pub const MAX_DATA_TABLE_CELLS: u64 = 20_000;
/// Result cells of all the data tables of one sheet (a recalculation with F9 computes them all).
pub const MAX_SHEET_DATA_TABLE_CELLS: u64 = 20_000;
pub const MAX_WHATIF_TEXT_CHARS: usize = 1_024;

/// 시나리오가 바꾸는 셀 하나와 넣을 값(0부터 센 행·열).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScenarioCell {
    pub row: u32,
    pub col: u32,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetScenario {
    pub name: String,
    pub locked: bool,
    pub hidden: bool,
    pub user: String,
    pub comment: String,
    pub cells: Vec<ScenarioCell>,
}

/// 데이터 테이블 하나. 결과 영역(`ref`)은 0부터 세는 닫힌 구간이고, 입력 셀은 같은 시트의 A1 글자다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetDataTable {
    pub first_row: u32,
    pub first_col: u32,
    pub last_row: u32,
    pub last_col: u32,
    pub row_input: Option<String>,
    pub col_input: Option<String>,
}

/// 한 시트의 가상 분석 자료.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetWhatIf {
    pub scenarios: Vec<SheetScenario>,
    pub data_tables: Vec<SheetDataTable>,
    /// 읽다가 버린 항목 수(한도 초과·잘못된 참조).
    pub rejected: u32,
}

impl SheetWhatIf {
    pub fn is_empty(&self) -> bool {
        self.scenarios.is_empty() && self.data_tables.is_empty()
    }

    /// 한도 안인지(저장 전 확인).
    pub fn within_bounds(&self) -> bool {
        self.scenarios.len() <= MAX_SCENARIOS
            && self
                .scenarios
                .iter()
                .all(|s| s.cells.len() <= MAX_SCENARIO_CELLS)
            && self.data_tables.len() <= MAX_DATA_TABLES
            && self
                .data_tables
                .iter()
                .all(|t| t.cells() <= MAX_DATA_TABLE_CELLS)
    }
}

impl SheetDataTable {
    pub fn cells(&self) -> u64 {
        (u64::from(self.last_row) + 1).saturating_sub(u64::from(self.first_row))
            * (u64::from(self.last_col) + 1).saturating_sub(u64::from(self.first_col))
    }
}

fn a1(row: u32, col: u32) -> String {
    let mut buf = [0u8; 4];
    format!("{}{}", write_col_letters(&mut buf, col as usize), row + 1)
}

fn flag(attrs: &str, name: &str) -> bool {
    matches!(extract_attr_from_fragment(attrs, name), Some("1" | "true"))
}

fn text(attrs: &str, name: &str) -> String {
    extract_attr_from_fragment(attrs, name)
        .map(XmlSanitizer::unescape)
        .unwrap_or_default()
}

fn short(value: &str) -> bool {
    value.chars().count() <= MAX_WHATIF_TEXT_CHARS
}

fn read_scenario(attrs: &str, inner: &str) -> Option<SheetScenario> {
    let name = text(attrs, "name");
    if name.is_empty() || !short(&name) {
        return None;
    }
    let mut cells = Vec::new();
    for (cell_attrs, _) in extract_balanced_elements(inner, "inputCells") {
        if cells.len() >= MAX_SCENARIO_CELLS {
            return None;
        }
        let (row, col) = parse_a1_zero_based(&text(cell_attrs, "r"))?;
        let value = text(cell_attrs, "val");
        if !short(&value) {
            return None;
        }
        cells.push(ScenarioCell { row, col, value });
    }
    let user = text(attrs, "user");
    let comment = text(attrs, "comment");
    (short(&user) && short(&comment)).then_some(SheetScenario {
        name,
        locked: flag(attrs, "locked"),
        hidden: flag(attrs, "hidden"),
        user,
        comment,
        cells,
    })
}

fn read_ref(text: &str) -> Option<(u32, u32, u32, u32)> {
    let (first, last) = text.split_once(':').unwrap_or((text, text));
    let (r1, c1) = parse_a1_zero_based(first)?;
    let (r2, c2) = parse_a1_zero_based(last)?;
    Some((r1.min(r2), c1.min(c2), r1.max(r2), c1.max(c2)))
}

fn read_input(attrs: &str, name: &str) -> Option<String> {
    let value = text(attrs, name);
    parse_a1_zero_based(&value).map(|_| value)
}

/// `<f t="dataTable" .../>`의 속성에서 데이터 테이블 하나를 만든다.
fn read_data_table(attrs: &str) -> Option<SheetDataTable> {
    let (first_row, first_col, last_row, last_col) = read_ref(&text(attrs, "ref"))?;
    // The inputs and headers lie above and left of the result cells, so a table on the first row or column has no room for them.
    if first_row == 0 || first_col == 0 {
        return None;
    }
    let r1 = read_input(attrs, "r1")?;
    let (row_input, col_input) = if flag(attrs, "dt2D") {
        (Some(r1), Some(read_input(attrs, "r2")?))
    } else if flag(attrs, "dtr") {
        (Some(r1), None)
    } else {
        (None, Some(r1))
    };
    let table = SheetDataTable {
        first_row,
        first_col,
        last_row,
        last_col,
        row_input,
        col_input,
    };
    (table.cells() <= MAX_DATA_TABLE_CELLS).then_some(table)
}

/// 워크시트 XML에서 시나리오와 데이터 테이블을 읽는다.
pub(crate) fn read_whatif(sheet_xml: &str) -> SheetWhatIf {
    let mut out = SheetWhatIf::default();
    for (_, block) in extract_balanced_elements(sheet_xml, "scenarios") {
        for (attrs, inner) in extract_balanced_elements(block, "scenario") {
            match read_scenario(attrs, inner) {
                Some(s) if out.scenarios.len() < MAX_SCENARIOS => out.scenarios.push(s),
                _ => out.rejected = out.rejected.saturating_add(1),
            }
        }
    }
    let mut steps = 0;
    scan_data_tables(sheet_xml, &mut out, &mut steps);
    out
}

/// Longest `<f ...>` start tag a data table is read from.
const MAX_F_TAG_BYTES: usize = 1_024;

/// Reads the `<f t="dataTable" .../>` start tags in one pass from the front. `steps` counts the bytes the scan moves over (the
/// deterministic cost: at most three times the input, whatever it repeats). The scan stops at the first tag past [`MAX_DATA_TABLES`] and
/// keeps the result cells of one sheet within [`MAX_SHEET_DATA_TABLE_CELLS`].
pub(crate) fn scan_data_tables(sheet_xml: &str, out: &mut SheetWhatIf, steps: &mut u64) {
    let mut cursor = 0;
    // The next `>` at or after `cursor`, searched for again only once the scan has passed it.
    let mut next_gt = 0;
    let mut cells = 0u64;
    let mut tags = 0usize;
    while let Some(found) = sheet_xml[cursor..].find("<f ") {
        let open = cursor + found;
        *steps += (found + 3) as u64;
        cursor = open + 3;
        if next_gt < cursor {
            let Some(gt) = sheet_xml[cursor..].find('>') else {
                *steps += (sheet_xml.len() - cursor) as u64;
                break;
            };
            *steps += gt as u64;
            next_gt = cursor + gt;
        }
        if next_gt - open > MAX_F_TAG_BYTES {
            continue;
        }
        let attrs = &sheet_xml[open + 2..next_gt];
        // Reading the attributes costs the length of the tag; a `<` inside means this is not a start tag of the file.
        *steps += attrs.len() as u64;
        if attrs.contains('<') || extract_attr_from_fragment(attrs, "t") != Some("dataTable") {
            continue;
        }
        tags += 1;
        if tags > MAX_DATA_TABLES {
            out.rejected = out.rejected.saturating_add(1);
            break;
        }
        match read_data_table(attrs) {
            Some(t) if cells + t.cells() <= MAX_SHEET_DATA_TABLE_CELLS => {
                cells += t.cells();
                out.data_tables.push(t);
            }
            _ => out.rejected = out.rejected.saturating_add(1),
        }
    }
}

/// `<scenarios>` 요소(없으면 빈 글자).
pub(crate) fn scenarios_xml(what_if: &SheetWhatIf) -> String {
    if what_if.scenarios.is_empty() {
        return String::new();
    }
    let mut out = String::from("<scenarios>");
    for s in what_if.scenarios.iter().take(MAX_SCENARIOS) {
        let _ = write!(
            out,
            "<scenario name=\"{}\" locked=\"{}\" hidden=\"{}\" count=\"{}\"",
            XmlSanitizer::escape(&s.name),
            u8::from(s.locked),
            u8::from(s.hidden),
            s.cells.len().min(MAX_SCENARIO_CELLS)
        );
        if !s.user.is_empty() {
            let _ = write!(out, " user=\"{}\"", XmlSanitizer::escape(&s.user));
        }
        if !s.comment.is_empty() {
            let _ = write!(out, " comment=\"{}\"", XmlSanitizer::escape(&s.comment));
        }
        out.push('>');
        for c in s.cells.iter().take(MAX_SCENARIO_CELLS) {
            let _ = write!(
                out,
                "<inputCells r=\"{}\" val=\"{}\"/>",
                a1(c.row, c.col),
                XmlSanitizer::escape(&c.value)
            );
        }
        out.push_str("</scenario>");
    }
    out.push_str("</scenarios>");
    out
}

/// 데이터 테이블마다 결과 영역 왼쪽 위 셀에 넣을 `<f t="dataTable" .../>`.
pub(crate) fn data_table_masters(what_if: &SheetWhatIf) -> HashMap<(u32, u32), String> {
    let mut out = HashMap::new();
    for t in what_if.data_tables.iter().take(MAX_DATA_TABLES) {
        let Some(r1) = t.row_input.as_deref().or(t.col_input.as_deref()) else {
            continue;
        };
        let two_d = t.row_input.is_some() && t.col_input.is_some();
        let area = if t.cells() == 1 {
            a1(t.first_row, t.first_col)
        } else {
            format!(
                "{}:{}",
                a1(t.first_row, t.first_col),
                a1(t.last_row, t.last_col)
            )
        };
        let mut f = format!(
            "<f t=\"dataTable\" ref=\"{area}\" dt2D=\"{}\" dtr=\"{}\" r1=\"{r1}\"",
            u8::from(two_d),
            u8::from(t.row_input.is_some() && !two_d)
        );
        if let (true, Some(r2)) = (two_d, t.col_input.as_deref()) {
            let _ = write!(f, " r2=\"{r2}\"");
        }
        f.push_str("/>");
        out.insert((t.first_row, t.first_col), f);
    }
    out
}

/// 방금 쓴 `<c ...>` 요소의 열림 태그 바로 뒤에 `fragment`를 넣는다(빈 셀 `<c .../>`는 그대로 둔다).
pub(crate) fn insert_into_last_cell(sheet_xml: &mut String, fragment: &str) {
    let Some(start) = sheet_xml.rfind("<c r=") else {
        return;
    };
    let Some(gt) = sheet_xml[start..].find('>') else {
        return;
    };
    let at = start + gt;
    if sheet_xml.as_bytes()[at - 1] != b'/' {
        sheet_xml.insert_str(at + 1, fragment);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_round_trip_with_flags_text_and_escaping() {
        let model = SheetWhatIf {
            scenarios: vec![SheetScenario {
                name: "높음 & <낮음>".into(),
                locked: true,
                hidden: false,
                user: "QA".into(),
                comment: "메모 \"x\"".into(),
                cells: vec![
                    ScenarioCell {
                        row: 0,
                        col: 0,
                        value: "250".into(),
                    },
                    ScenarioCell {
                        row: 2,
                        col: 27,
                        value: "=B1*2".into(),
                    },
                ],
            }],
            ..SheetWhatIf::default()
        };
        let xml = format!(
            "<worksheet><sheetData/>{}</worksheet>",
            scenarios_xml(&model)
        );
        assert_eq!(read_whatif(&xml), model);
    }

    #[test]
    fn data_tables_round_trip_in_all_three_shapes() {
        let table = |first: (u32, u32), last: (u32, u32), row: Option<&str>, col: Option<&str>| {
            SheetDataTable {
                first_row: first.0,
                first_col: first.1,
                last_row: last.0,
                last_col: last.1,
                row_input: row.map(String::from),
                col_input: col.map(String::from),
            }
        };
        let model = SheetWhatIf {
            data_tables: vec![
                table((1, 1), (5, 1), None, Some("A1")),
                table((1, 3), (1, 6), Some("B1"), None),
                table((8, 1), (10, 3), Some("C1"), Some("C2")),
            ],
            ..SheetWhatIf::default()
        };
        let mut xml = String::from("<worksheet><sheetData>");
        let masters = data_table_masters(&model);
        let mut keys: Vec<_> = masters.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            xml.push_str(&format!("<c r=\"{}\"><v>1</v></c>", a1(key.0, key.1)));
            insert_into_last_cell(&mut xml, &masters[&key]);
        }
        xml.push_str("</sheetData></worksheet>");
        assert!(
            xml.contains(
                "<f t=\"dataTable\" ref=\"B2:B6\" dt2D=\"0\" dtr=\"0\" r1=\"A1\"/><v>1</v>"
            ),
            "{xml}"
        );
        let mut read = read_whatif(&xml);
        read.data_tables.sort_by_key(|t| (t.first_row, t.first_col));
        assert_eq!(read, model);
    }

    fn steps_of(xml: &str) -> (u64, SheetWhatIf) {
        let mut out = SheetWhatIf::default();
        let mut steps = 0;
        scan_data_tables(xml, &mut out, &mut steps);
        (steps, out)
    }

    #[test]
    fn the_data_table_scan_costs_a_bounded_multiple_of_the_input_whatever_it_repeats() {
        for unit in [
            "<f t=\"dataTable\" ",
            "<f <f <f ",
            "t=\"dataTable\" ",
            "<f t=\"dataTable\" ref=\"B2\" r1=\"A1\"/>",
        ] {
            let small = unit.repeat(4_000);
            let large = unit.repeat(40_000);
            let (a, _) = steps_of(&small);
            let (b, _) = steps_of(&large);
            assert!(
                b <= 3 * large.len() as u64,
                "{unit}: {b} steps over {} bytes",
                large.len()
            );
            assert!(b <= 11 * a, "{unit}: ten times the input, {a} -> {b} steps");
        }
    }

    #[test]
    fn a_start_tag_that_holds_another_tag_is_not_read_and_its_attributes_are_counted() {
        let broken = "<f t=\"dataTable\" ref=\"B2:B3\" dt2D=\"0\" dtr=\"0\" r1=\"A1\" <x/>";
        let (steps, out) = steps_of(broken);
        assert!(
            out.data_tables.is_empty() && out.rejected == 0,
            "a `<` inside the tag is not a start tag of the file"
        );
        assert!(
            steps >= broken.len() as u64 - 4,
            "the bytes of the tag are counted: {steps}"
        );
        let good = "<f t=\"dataTable\" ref=\"B2:B3\" dt2D=\"0\" dtr=\"0\" r1=\"A1\"/>";
        let (steps, out) = steps_of(&good.repeat(100));
        assert_eq!(out.data_tables.len(), 100);
        assert!(
            steps <= 3 * 100 * good.len() as u64,
            "reading the attributes costs the length of the tag once: {steps}"
        );
    }

    #[test]
    fn the_scan_stops_at_the_table_limit_and_a_sheet_total_of_result_cells() {
        let tag = "<f t=\"dataTable\" ref=\"B2:B3\" dt2D=\"0\" dtr=\"0\" r1=\"A1\"/>";
        let (_, many) = steps_of(&tag.repeat(MAX_DATA_TABLES + 50));
        assert_eq!(many.data_tables.len(), MAX_DATA_TABLES);
        assert_eq!(
            many.rejected, 1,
            "the scan stopped at the first tag past the limit"
        );
        let big = "<f t=\"dataTable\" ref=\"B2:B15001\" dt2D=\"0\" dtr=\"0\" r1=\"A1\"/>";
        let (_, sheet) = steps_of(&big.repeat(3));
        assert_eq!(
            sheet.data_tables.len(),
            1,
            "15,000 + 15,000 result cells pass the 20,000 of a sheet"
        );
        assert_eq!(sheet.rejected, 2);
    }

    #[test]
    fn a_table_that_starts_on_the_first_row_or_column_is_refused() {
        for r#ref in ["A2:A5", "B1:B5"] {
            let xml = format!(
                "<f t=\"dataTable\" ref=\"{}\" dt2D=\"0\" dtr=\"0\" r1=\"D1\"/>",
                r#ref
            );
            let (_, out) = steps_of(&xml);
            assert!(out.data_tables.is_empty() && out.rejected == 1, "{}", r#ref);
        }
    }

    #[test]
    fn hostile_input_is_dropped_and_counted() {
        let many = (0..40)
            .map(|i| format!("<inputCells r=\"A{}\" val=\"1\"/>", i + 1))
            .collect::<String>();
        let xml = format!(
            "<worksheet><scenarios><scenario name=\"n\" count=\"40\">{many}</scenario><scenario name=\"\"/><scenario name=\"bad\"><inputCells r=\"??\" val=\"1\"/></scenario></scenarios>\
             <sheetData><c r=\"B2\"><f t=\"dataTable\" ref=\"A1:XFD1048576\" dt2D=\"0\" dtr=\"0\" r1=\"A1\"/></c>\
             <c r=\"B3\"><f t=\"dataTable\" ref=\"B3:B4\" r1=\"Sheet2!A1\"/></c></sheetData></worksheet>"
        );
        let read = read_whatif(&xml);
        assert!(read.is_empty());
        assert_eq!(read.rejected, 5);
    }
}
