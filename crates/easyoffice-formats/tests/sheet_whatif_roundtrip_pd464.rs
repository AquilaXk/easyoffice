//! 시나리오와 데이터 테이블, 해 찾기 설정(`solver_*` 정의된 이름)이 XLSX 저장·다시 열기에서 살아남고, 악의적 파일이 목록을 늘리지 못한다(PD-464).

use easyoffice_formats::{
    DefinedName, OoxmlCodec, ScenarioCell, SheetDataTable, SheetScenario, SheetStyling,
    SheetWhatIf, ZipArchiveCodec, ZipSecurityPolicy, MAX_SCENARIOS,
};

type Sheet = (String, Vec<(u32, u32, String)>);

fn sheets() -> Vec<Sheet> {
    let cells = vec![
        (0, 0, "1".to_string()),
        (0, 1, "=A1*2".to_string()),
        (1, 0, "5".to_string()),
        (1, 1, "10".to_string()),
        (2, 0, "7".to_string()),
        (2, 1, "14".to_string()),
    ];
    vec![("Sheet1".to_string(), cells)]
}

fn what_if() -> SheetWhatIf {
    SheetWhatIf {
        scenarios: vec![SheetScenario {
            name: "높음".into(),
            locked: true,
            hidden: false,
            user: "QA".into(),
            comment: "a & b".into(),
            cells: vec![ScenarioCell {
                row: 0,
                col: 0,
                value: "250".into(),
            }],
        }],
        data_tables: vec![SheetDataTable {
            first_row: 1,
            first_col: 1,
            last_row: 2,
            last_col: 1,
            row_input: None,
            col_input: Some("A1".into()),
        }],
        rejected: 0,
    }
}

fn solver_names() -> Vec<DefinedName> {
    let local = |name: &str, refers_to: &str| DefinedName {
        name: name.to_string(),
        scope: Some("Sheet1".to_string()),
        refers_to: refers_to.to_string(),
        ..DefinedName::default()
    };
    vec![
        local("solver_opt", "Sheet1!$B$1"),
        local("solver_typ", "1"),
        local("solver_adj", "Sheet1!$A$1:$A$3"),
        local("solver_num", "1"),
        local("solver_lhs1", "Sheet1!$C$1"),
        local("solver_rel1", "1"),
        local("solver_rhs1", "4"),
    ]
}

fn part(bytes: &[u8], path: &str) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    String::from_utf8(
        entries
            .iter()
            .find(|e| e.path == path)
            .unwrap()
            .data
            .clone(),
    )
    .unwrap()
}

fn pack(what_if: SheetWhatIf, names: Vec<DefinedName>) -> Vec<u8> {
    let styling = SheetStyling {
        what_if,
        defined_names: names,
        ..SheetStyling::default()
    };
    OoxmlCodec::pack_xlsx_multi_styled(&sheets(), &[], &[styling]).unwrap()
}

#[test]
fn scenarios_data_tables_and_solver_names_round_trip_through_xlsx() {
    let bytes = pack(what_if(), solver_names());
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<scenarios><scenario name=\"높음\" locked=\"1\" hidden=\"0\" count=\"1\" user=\"QA\" comment=\"a &amp; b\"><inputCells r=\"A1\" val=\"250\"/>"), "{sheet}");
    assert!(
        sheet
            .contains("<f t=\"dataTable\" ref=\"B2:B3\" dt2D=\"0\" dtr=\"0\" r1=\"A1\"/><v>10</v>"),
        "{sheet}"
    );
    let (_, mut styled) = OoxmlCodec::unpack_xlsx_with_styling(&bytes).unwrap();
    let first = styled.remove(0).1;
    assert_eq!(first.what_if, what_if());
    let mut read: Vec<(String, String)> = first
        .defined_names
        .iter()
        .map(|d| (d.name.clone(), d.refers_to.clone()))
        .collect();
    read.sort();
    assert!(
        read.contains(&("solver_opt".to_string(), "Sheet1!$B$1".to_string())),
        "{read:?}"
    );
    assert!(
        read.contains(&("solver_typ".to_string(), "1".to_string())),
        "{read:?}"
    );
    assert!(first
        .defined_names
        .iter()
        .all(|d| d.scope.as_deref() == Some("Sheet1")));
    // The data table keeps its values as plain cells, and a second write is the same file content.
    assert_eq!(sheets()[0].1[3].2, "10");
    let again = pack(first.what_if.clone(), first.defined_names.clone());
    assert_eq!(part(&again, "xl/worksheets/sheet1.xml"), sheet);
}

#[test]
fn a_master_cell_that_became_a_formula_keeps_its_own_formula_and_gets_no_data_table_tag() {
    let mut cells = sheets()[0].1.clone();
    // B2 is the first result cell of the table in `what_if()`.
    cells[3].2 = "=A1+100".to_string();
    let styling = SheetStyling {
        what_if: what_if(),
        ..SheetStyling::default()
    };
    let bytes =
        OoxmlCodec::pack_xlsx_multi_styled(&[("Sheet1".to_string(), cells)], &[], &[styling])
            .unwrap();
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("dataTable"), "{sheet}");
    assert!(sheet.contains("<f>A1+100</f>"), "{sheet}");
    assert_eq!(sheet.matches("<f").count(), 2, "B1 and B2 only: {sheet}");
}

#[test]
fn a_sheet_without_what_if_data_writes_neither_element() {
    let bytes = pack(SheetWhatIf::default(), Vec::new());
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("<scenarios") && !sheet.contains("dataTable"));
}

#[test]
fn a_hostile_sheet_cannot_grow_the_lists_past_the_limits() {
    let bytes = pack(what_if(), Vec::new());
    let mut xml = part(&bytes, "xl/worksheets/sheet1.xml");
    let many: String = (0..MAX_SCENARIOS + 10)
        .map(|i| {
            format!(
                "<scenario name=\"s{i}\" count=\"1\"><inputCells r=\"A1\" val=\"1\"/></scenario>"
            )
        })
        .collect();
    xml = xml.replace("</scenarios>", &format!("{many}</scenarios>"));
    xml = xml.replace("ref=\"B2:B3\"", "ref=\"A1:XFD1048576\"");
    let entries = ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()).unwrap();
    let out: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            if e.path == "xl/worksheets/sheet1.xml" {
                (e.path, xml.as_bytes().to_vec())
            } else {
                (e.path, e.data)
            }
        })
        .collect();
    let hostile = ZipArchiveCodec::pack_compressed(&out).unwrap();
    let first = OoxmlCodec::unpack_xlsx_with_styling(&hostile)
        .unwrap()
        .1
        .remove(0)
        .1;
    assert_eq!(first.what_if.scenarios.len(), MAX_SCENARIOS);
    assert!(
        first.what_if.data_tables.is_empty(),
        "a table over the cell limit is dropped"
    );
    assert!(first.what_if.rejected >= 11);
}
