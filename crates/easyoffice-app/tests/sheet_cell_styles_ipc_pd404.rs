//! PD-404: the workbook's `cellStyles` list and a cell's `cs` cross the structured save wire into XLSX and come back from a file;
//! a list or reference that is out of bounds refuses the whole save.

use easyoffice_app::EasyOfficeIpcRouter;

const STYLES: &str = r##""cellStyles":[{"name":"강조 숫자","parts":63,"style":{"bold":true,"sizePt":14,"nf":"#,##0.0","font":"Georgia","fill":"ffeb9c","fc":"9c6500","ha":"center"}},{"name":"좋음","builtin":26,"parts":20,"style":{"fill":"c6efce","fc":"006100"}}],"##;

fn json_str_field<'a>(json: &'a str, key: &str) -> &'a str {
    let marker = format!("\"{key}\":\"");
    let start = json.find(&marker).unwrap() + marker.len();
    let end = json[start..].find('"').unwrap() + start;
    &json[start..end]
}

fn save(styles: &str, cell_style: &str, dst: &str) -> Result<Vec<u8>, String> {
    let payload = format!(
        r#"{{"sourceFormat":"xlsx","targetFormat":"{dst}","title":"t",{styles}"sheets":[{{"name":"시트","cells":[{{"ref":"A1","raw":"1","style":{cell_style}}},{{"ref":"B1","raw":"2","style":{{"cs":2,"fill":"c6efce","fc":"006100"}}}}]}}]}}"#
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
fn the_list_and_the_cell_references_round_trip_through_xlsx() {
    let bytes = save(
        STYLES,
        r#"{"cs":1,"bold":true,"sizePt":14,"fill":"ffeb9c"}"#,
        "xlsx",
    )
    .unwrap();
    let opened = open(&bytes);
    assert!(
        opened.contains(
            r#""cellStyles":[{"name":"강조 숫자","parts":63,"style":{"bold":true,"sizePt":14,"nf":"#
        ),
        "{opened}"
    );
    assert!(opened.contains(r#""nf":"#), "the code travels as text");
    assert!(opened.contains(r#""font":"Georgia""#));
    assert!(opened.contains(r#"{"name":"좋음","builtin":26,"parts":20,"style":{"#));
    assert!(
        opened.contains(r#""cs":1"#) && opened.contains(r#""cs":2"#),
        "{opened}"
    );
}

#[test]
fn a_name_with_markup_characters_is_text_and_comes_back_whole() {
    let styles =
        r#""cellStyles":[{"name":"<b> & \"q\" 'x'","style":{"fill":"ffeb9c"}},{"name":"b"}],"#;
    let bytes = save(styles, r#"{"cs":1,"fill":"ffeb9c"}"#, "xlsx").unwrap();
    let opened = open(&bytes);
    assert!(opened.contains(r#""name":"<b> & \"q\" 'x'""#), "{opened}");
}

#[test]
fn a_workbook_without_styles_has_no_list_and_no_cs() {
    let bytes = save("", r#"{"bold":true}"#, "xlsx").ok();
    // `B1` points at style 2 of an empty list: refused.
    assert!(bytes.is_none());
    let payload = r#"{"sourceFormat":"xlsx","targetFormat":"xlsx","title":"t","sheets":[{"name":"시트","cells":[{"ref":"A1","raw":"1","style":{"bold":true}}]}]}"#;
    let json = EasyOfficeIpcRouter::dispatch("convert_document_format", payload).unwrap();
    let opened = open(
        &EasyOfficeIpcRouter::decode_base64(json_str_field(&json, "convertedBase64")).unwrap(),
    );
    assert!(!opened.contains("cellStyles") && !opened.contains(r#""cs":"#));
}

#[test]
fn a_hostile_list_or_reference_refuses_the_save() {
    let ok_cell = r#"{"cs":1}"#;
    for (why, styles) in [
        (
            "a duplicate name",
            r#""cellStyles":[{"name":"a"},{"name":"A"}],"#.to_string(),
        ),
        (
            "the standard style",
            r#""cellStyles":[{"name":"Normal"}],"#.to_string(),
        ),
        (
            "an empty name",
            r#""cellStyles":[{"name":""}],"#.to_string(),
        ),
        (
            "a hyperlink builtin id",
            r#""cellStyles":[{"name":"a","builtin":8}],"#.to_string(),
        ),
        (
            "a control character in a name",
            "\"cellStyles\":[{\"name\":\"a\\u0007b\"}],".to_string(),
        ),
        (
            "parts past the bits",
            r#""cellStyles":[{"name":"a","parts":64}],"#.to_string(),
        ),
        (
            "a builtin past the list",
            r#""cellStyles":[{"name":"a","builtin":99}],"#.to_string(),
        ),
        (
            "a font with markup",
            r#""cellStyles":[{"name":"a","style":{"font":"<x>"}}],"#.to_string(),
        ),
        (
            "a size past the limit",
            r#""cellStyles":[{"name":"a","style":{"sizePt":900}}],"#.to_string(),
        ),
        (
            "a list that is not a list",
            r#""cellStyles":{"name":"a"},"#.to_string(),
        ),
        (
            "more styles than the limit",
            format!(
                r#""cellStyles":[{}],"#,
                (0..1001)
                    .map(|i| format!(r#"{{"name":"s{i}"}}"#))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ),
    ] {
        assert!(save(&styles, ok_cell, "xlsx").is_err(), "{why}");
    }
    for (why, cell) in [
        ("a reference past the list", r#"{"cs":9}"#),
        ("a negative one", r#"{"cs":-1}"#),
        ("a text", r#"{"cs":"1"}"#),
        ("a fraction", r#"{"cs":1.5}"#),
    ] {
        assert!(save(STYLES, cell, "xlsx").is_err(), "{why}");
    }
}

#[test]
fn other_formats_save_with_the_list_and_drop_the_names() {
    for dst in ["ods", "csv"] {
        assert!(
            save(STYLES, r#"{"cs":1,"bold":true}"#, dst).is_ok(),
            "{dst}"
        );
    }
}
