//! PD-464: the scenarios and data tables of a sheet cross the structured save wire into XLSX and come back from a file, the solver
//! settings (`solver_*` names) ride the names, and a request that breaks a limit refuses the whole save.

use easyoffice_app::EasyOfficeIpcRouter;

const WHAT_IF: &str = r#""whatIf":{"scenarios":[{"name":"높음","locked":true,"hidden":false,"user":"QA","comment":"메모","cells":[{"ref":"A1","value":"250"}]}],"dataTables":[{"top":0,"left":0,"bottom":2,"right":1,"colInput":"A1"}]},"#;
const NAMES: &str = r#""names":[{"name":"solver_opt","scope":"시트","refersTo":"='시트'!$B$1"},{"name":"solver_typ","scope":"시트","refersTo":"=1"}],"#;

fn json_str_field<'a>(json: &'a str, key: &str) -> &'a str {
    let marker = format!("\"{key}\":\"");
    let start = json.find(&marker).unwrap() + marker.len();
    let end = json[start..].find('"').unwrap() + start;
    &json[start..end]
}

fn save(what_if: &str, names: &str, dst: &str) -> Result<Vec<u8>, String> {
    let payload = format!(
        r#"{{"sourceFormat":"xlsx","targetFormat":"{dst}","title":"t",{names}"sheets":[{{"name":"시트",{what_if}"cells":[{{"ref":"A1","raw":"1"}},{{"ref":"B1","raw":"=A1*2"}},{{"ref":"A2","raw":"5"}},{{"ref":"B2","raw":"10"}},{{"ref":"A3","raw":"7"}},{{"ref":"B3","raw":"14"}}]}}]}}"#
    );
    let json = EasyOfficeIpcRouter::dispatch("convert_document_format", &payload)
        .map_err(|e| e.to_string())?;
    Ok(EasyOfficeIpcRouter::decode_base64(json_str_field(&json, "convertedBase64")).unwrap())
}

fn open(bytes: &[u8]) -> String {
    let payload = format!(
        r#"{{"action":"decode","fileName":"s.xlsx","sourceBase64":"{}"}}"#,
        EasyOfficeIpcRouter::encode_base64(bytes)
    );
    EasyOfficeIpcRouter::dispatch("convert_document_format", &payload).unwrap()
}

#[test]
fn scenarios_data_tables_and_solver_names_round_trip_through_xlsx() {
    let opened = open(&save(WHAT_IF, NAMES, "xlsx").unwrap());
    assert!(opened.contains(r#""whatIf":{"scenarios":[{"name":"높음","locked":true,"hidden":false,"user":"QA","comment":"메모","cells":[{"ref":"A1","value":"250"}]}]"#), "{opened}");
    assert!(
        opened
            .contains(r#""dataTables":[{"top":0,"left":0,"bottom":2,"right":1,"colInput":"A1"}]"#),
        "{opened}"
    );
    assert!(
        opened.contains(r#""name":"solver_opt""#) && opened.contains(r#""name":"solver_typ""#),
        "{opened}"
    );
    // The data table's values stay plain cells.
    assert!(opened.contains(r#""ref":"B2","raw":"10""#), "{opened}");
}

#[test]
fn a_sheet_without_what_if_data_has_none_on_the_way_back() {
    let opened = open(&save("", "", "xlsx").unwrap());
    assert!(!opened.contains("whatIf"), "{opened}");
}

#[test]
fn a_request_over_the_limits_refuses_the_whole_save() {
    let wide = r#""whatIf":{"dataTables":[{"top":0,"left":0,"bottom":900000,"right":9000,"colInput":"A1"}]},"#;
    assert!(save(wide, "", "xlsx").is_err());
    let nameless = r#""whatIf":{"scenarios":[{"name":"","cells":[]}]},"#;
    assert!(save(nameless, "", "xlsx").is_err());
}
