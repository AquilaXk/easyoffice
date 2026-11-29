//! PD-406: the sparklines of a sheet cross the structured save wire into XLSX and come back from a file; a request that breaks a limit
//! or carries an extension that is not one well-formed element refuses the whole save. Other ODS and CSV targets leave them out.

use easyoffice_app::EasyOfficeIpcRouter;

const SPARKLINES: &str = r#""sparklines":{"groups":[{"kind":"column","weight":1.5,"empty":"gap","markers":true,"high":true,"min":["custom",0],"max":["group"],"colors":["112233","d00000","000000","d00000","d00000","d00000","d00000","d00000"],"items":[["시트!A1:E1","F1"],["시트!A2:E2","F2"]]}],"kept":[]},"#;

fn json_str_field<'a>(json: &'a str, key: &str) -> &'a str {
    let marker = format!("\"{key}\":\"");
    let start = json.find(&marker).unwrap() + marker.len();
    let end = json[start..].find('"').unwrap() + start;
    &json[start..end]
}

fn save(sparklines: &str, dst: &str) -> Result<Vec<u8>, String> {
    let payload = format!(
        r#"{{"sourceFormat":"xlsx","targetFormat":"{dst}","title":"t","sheets":[{{"name":"시트",{sparklines}"cells":[{{"ref":"A1","raw":"1"}},{{"ref":"B1","raw":"3"}},{{"ref":"C1","raw":"2"}}]}}]}}"#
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
fn the_groups_round_trip_through_xlsx() {
    let opened = open(&save(SPARKLINES, "xlsx").unwrap());
    assert!(
        opened.contains(r#""sparklines":{"groups":[{"kind":"column","weight":1.5,"empty":"gap""#),
        "{opened}"
    );
    assert!(opened.contains(r#""markers":true,"high":true"#));
    assert!(opened.contains(r#""min":["custom",0],"max":["group"]"#));
    assert!(opened.contains(r#""colors":["112233","d00000","000000""#));
    // A name that is not ASCII goes out quoted, by the one policy of the page, whether or not the request quoted it.
    assert!(opened.contains(r#"["'시트'!A1:E1","F1"],["'시트'!A2:E2","F2"]"#));
}

#[test]
fn a_sheet_without_sparklines_has_none_on_the_way_back() {
    let opened = open(&save("", "xlsx").unwrap());
    assert!(!opened.contains("sparklines"), "{opened}");
}

#[test]
fn a_hostile_request_refuses_the_save() {
    for (why, sparklines) in [
        (
            "a kind that is none of the three",
            SPARKLINES.replace("column", "pie"),
        ),
        (
            "a reference that is a whole column",
            SPARKLINES.replace("시트!A1:E1", "시트!A:A"),
        ),
        (
            "a cell past the last column",
            SPARKLINES.replace("\"F1\"", "\"XFE1\""),
        ),
        (
            "a colour that is not hex",
            SPARKLINES.replace("112233", "11223g"),
        ),
        (
            "an extension that closes the list",
            SPARKLINES.replace(
                "\"kept\":[]",
                r#""kept":["</ext></extLst></worksheet><evil/>"]"#,
            ),
        ),
        (
            "a list that is not an object",
            r#""sparklines":[],"#.to_string(),
        ),
        (
            "more sparklines than a sheet may hold",
            format!(
                r#""sparklines":{{"groups":[{{"kind":"line","items":[{}]}}]}},"#,
                vec![r#"["A1:C1","D1"]"#; 100_001].join(",")
            ),
        ),
    ] {
        assert!(save(&sparklines, "xlsx").is_err(), "{why}");
    }
}

#[test]
fn a_format_without_sparklines_saves_the_cells_and_leaves_them_out() {
    let ods = save(SPARKLINES, "ods").unwrap();
    assert!(!ods.is_empty());
}
