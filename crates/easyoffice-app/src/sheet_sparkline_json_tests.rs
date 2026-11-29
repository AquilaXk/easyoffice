use super::*;
use easyoffice_sheet::{Axis, EditKind};

fn json(text: &str) -> StrictJsonValue {
    StrictJsonValue::parse(text).unwrap()
}

fn edit(axis: Axis, kind: EditKind, at: u32, count: u32) -> AxisEdit {
    AxisEdit::new(axis, kind, at, count).unwrap()
}

const FULL: &str = concat!(
    r#"{"groups":[{"kind":"winloss","weight":2.25,"empty":"span","hidden":true,"markers":true,"high":true,"low":true,"first":true,"last":true,"negative":true,"#,
    r#""xAxis":true,"rtl":true,"min":["custom",-1.5],"max":["group"],"dateAxis":"Dates!A1:E1","#,
    r#""colors":["010203","040506","070809","0a0b0c","0d0e0f","101112","131415","161718"],"#,
    r#""items":[["Sheet1!A2:E2","F2"],["'A&B'!$A$3:$E$3","F3"]]}],"kept":["<ext uri=\"{X}\"><a/></ext>"],"rejected":3}"#
);

#[test]
fn the_wire_form_is_read_and_written_the_same() {
    let mut parsed = parse_sparklines(&json(
        FULL.replace("{X}", "{DEADBEEF-0000-4000-8000-0000000000AD}")
            .as_str(),
    ))
    .unwrap();
    assert_eq!(parsed.groups[0].kind, SparklineKind::WinLoss);
    assert_eq!(parsed.groups[0].min, AxisBound::Custom(-1.5));
    assert_eq!(parsed.groups[0].colors.low, 0x161718);
    assert_eq!(
        (
            parsed.groups[0].sparklines[1].row,
            parsed.groups[0].sparklines[1].col
        ),
        (2, 5)
    );
    assert_eq!(parsed.kept_ext.len(), 1);
    // `rejected` is what a file reader counted; the page does not send it back as a fact.
    parsed.rejected = 0;
    let text = sparklines_json(&parsed);
    assert_eq!(parse_sparklines(&json(&text)).unwrap(), parsed);
    assert!(text.contains("\"min\":[\"custom\",-1.5]") && text.contains("\"max\":[\"group\"]"));
}

#[test]
fn an_empty_object_is_no_sparklines_and_defaults_fill_what_is_missing() {
    let none = parse_sparklines(&json("{}")).unwrap();
    assert!(none.is_empty());
    let one = parse_sparklines(&json(
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]]}]}"#,
    ))
    .unwrap();
    let g = &one.groups[0];
    assert_eq!(
        (g.line_weight, g.empty_cells, g.min),
        (0.75, EmptyCells::Zero, AxisBound::Individual)
    );
    assert_eq!(g.colors, SparklineColors::default());
}

#[test]
fn a_request_that_breaks_a_rule_is_refused_whole() {
    let item = r#"["A1:C1","D1"]"#;
    let bad = [
        "[]".to_string(),
        r#"{"groups":{}}"#.to_string(),
        r#"{"groups":[1]}"#.to_string(),
        format!(r#"{{"groups":[{{"kind":"pie","items":[{item}]}}]}}"#),
        r#"{"groups":[{"kind":"line"}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1"]]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["Sheet1!A:A","D1"]]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["Total","D1"]]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1:E2"]]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","XFE1"]]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"weight":1e999}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"weight":5000}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"min":["custom"]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"min":["custom",1e999]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"max":["weird"]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"colors":["000000"]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"colors":["zzzzzz","000000","000000","000000","000000","000000","000000","000000"]}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"high":1}]}"#.to_string(),
        r#"{"groups":[{"kind":"line","items":[["A1:C1","D1"]],"dateAxis":"Name"}]}"#.to_string(),
        format!(r#"{{"groups":[{{"kind":"line","items":[{item}]}}],"kept":["</ext></extLst></worksheet><evil/>"]}}"#),
        format!(r#"{{"groups":[{{"kind":"line","items":[{item}]}}],"kept":[1]}}"#),
    ];
    for text in bad {
        assert!(parse_sparklines(&json(&text)).is_err(), "{text}");
    }
}

#[test]
fn the_counts_stop_at_their_limits() {
    let group = r#"{"kind":"line","items":[["A1:C1","D1"]]}"#;
    let many_groups = format!(
        r#"{{"groups":[{}]}}"#,
        vec![group; MAX_SPARKLINE_GROUPS_PER_SHEET + 1].join(",")
    );
    assert!(matches!(
        parse_sparklines(&json(&many_groups)),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    let items = vec![r#"["A1:C1","D1"]"#; MAX_SPARKLINES_PER_SHEET / 2 + 1].join(",");
    let big = format!(r#"{{"kind":"line","items":[{items}]}}"#);
    let two = format!(r#"{{"groups":[{big},{big}]}}"#);
    assert!(matches!(
        parse_sparklines(&json(&two)),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn a_group_reads_at_most_two_million_cells_over_its_sparklines() {
    let group = |n: usize| {
        let items: Vec<String> = (1..=n)
            .map(|i| format!(r#"["Sheet1!A1:A16384","D{i}"]"#))
            .collect();
        format!(
            r#"{{"groups":[{{"kind":"line","items":[{}]}}]}}"#,
            items.join(",")
        )
    };
    assert!(parse_sparklines(&json(&group(122))).is_ok());
    assert!(matches!(
        parse_sparklines(&json(&group(123))),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    // A sheet name that reads as a cell has to come quoted.
    let named =
        |data: &str| format!(r#"{{"groups":[{{"kind":"line","items":[["{data}","D1"]]}}]}}"#);
    assert!(parse_sparklines(&json(&named("Q1!A1:C1"))).is_err());
    assert!(parse_sparklines(&json(&named("'Q1'!A1:C1"))).is_ok());
}

fn sheet_with(items: &[(&str, &str)]) -> SheetSparklines {
    let items: Vec<String> = items
        .iter()
        .map(|(d, c)| format!(r#"["{d}","{c}"]"#))
        .collect();
    parse_sparklines(&json(&format!(
        r#"{{"groups":[{{"kind":"line","items":[{}]}}]}}"#,
        items.join(",")
    )))
    .unwrap()
}

fn items(s: &SheetSparklines) -> Vec<(String, u32, u32)> {
    s.groups
        .iter()
        .flat_map(|g| g.sparklines.iter().map(|i| (i.data.clone(), i.row, i.col)))
        .collect()
}

#[test]
fn a_row_inserted_above_moves_the_cell_and_the_data() {
    let s = sheet_with(&[("Sheet1!B2:F2", "G2"), ("Sheet1!B5:F5", "G5")]);
    let moved = shift_sparklines(&s, "Sheet1", &edit(Axis::Row, EditKind::Insert, 2, 3));
    assert_eq!(
        items(&moved),
        vec![
            ("Sheet1!B2:F2".to_string(), 1, 6),
            ("Sheet1!B8:F8".to_string(), 7, 6)
        ]
    );
}

#[test]
fn a_column_inserted_before_the_data_moves_the_data_but_not_a_cell_to_its_left() {
    let s = sheet_with(&[("B2:F2", "A2")]);
    let moved = shift_sparklines(&s, "Sheet1", &edit(Axis::Col, EditKind::Insert, 1, 2));
    assert_eq!(items(&moved), vec![("D2:H2".to_string(), 1, 0)]);
}

#[test]
fn a_deletion_takes_the_sparkline_whose_cell_or_data_goes_and_the_group_with_it() {
    let s = sheet_with(&[
        ("Sheet1!B2:F2", "G2"),
        ("Sheet1!B3:F3", "G3"),
        ("Sheet1!B4:F4", "G4"),
    ]);
    // Row 3 (index 2) deleted: the second sparkline loses cell and data.
    let moved = shift_sparklines(&s, "Sheet1", &edit(Axis::Row, EditKind::Delete, 2, 1));
    assert_eq!(
        items(&moved),
        vec![
            ("Sheet1!B2:F2".to_string(), 1, 6),
            ("Sheet1!B3:F3".to_string(), 2, 6)
        ]
    );
    // Columns B to F deleted: the data is gone, the cells stay but nothing reads.
    let cols = shift_sparklines(&s, "Sheet1", &edit(Axis::Col, EditKind::Delete, 1, 5));
    assert!(cols.groups.is_empty(), "a group with no sparkline goes");
    // Data of another sheet does not move for an edit of this one.
    let other = sheet_with(&[("Other!B2:F2", "G2")]);
    let same = shift_sparklines(&other, "Sheet1", &edit(Axis::Row, EditKind::Insert, 0, 4));
    assert_eq!(items(&same), vec![("Other!B2:F2".to_string(), 5, 6)]);
}

#[test]
fn the_data_of_another_sheet_follows_an_edit_of_the_sheet_it_reads() {
    let request = json(
        r#"{"Report":[[0,0,"Sheet1!B2:F2"],[0,1,"Sheet1!B9:F9"],[1,0,"Elsewhere!A1:B1"],[1,1,"B2:F2"]]}"#,
    );
    let answer =
        shift_other_refs(&request, "Sheet1", &edit(Axis::Row, EditKind::Delete, 1, 1)).unwrap();
    assert_eq!(
        answer,
        r#"{"Report":[[0,0,null],[0,1,"Sheet1!B8:F8"],[1,0,"Elsewhere!A1:B1"],[1,1,"B2:F2"]]}"#
    );
    for hostile in [
        r#"[]"#,
        r#"{"S":{}}"#,
        r#"{"S":[[0,0]]}"#,
        r#"{"S":[[0,0,"Name"]]}"#,
        r#"{"S":[["a",0,"A1:B1"]]}"#,
    ] {
        assert!(
            shift_other_refs(
                &json(hostile),
                "Sheet1",
                &edit(Axis::Row, EditKind::Insert, 0, 1)
            )
            .is_err(),
            "{hostile}"
        );
    }
}
