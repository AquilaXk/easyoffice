use super::*;

fn sheet(ext_list: &str) -> String {
    format!("<worksheet><sheetData/>{ext_list}</worksheet>")
}

fn group_ext(group: &str) -> String {
    format!(
        "<extLst><ext uri=\"{SPARKLINE_EXT_URI}\" xmlns:x14=\"{X14_NS}\"><x14:sparklineGroups xmlns:xm=\"{XM_NS}\">{group}</x14:sparklineGroups></ext></extLst>"
    )
}

fn one(data: &str, cell: &str) -> String {
    format!("<x14:sparkline><xm:f>{data}</xm:f><xm:sqref>{cell}</xm:sqref></x14:sparkline>")
}

fn read(xml: &str) -> SheetSparklines {
    read_sparklines(xml, &ColorScheme::default())
}

#[test]
fn a_group_is_read_with_its_options_colours_and_sparklines() {
    let xml = sheet(&group_ext(&format!(
        "<x14:sparklineGroup displayEmptyCellsAs=\"gap\" markers=\"1\" high=\"1\" negative=\"1\" lineWeight=\"1.5\" type=\"column\" minAxisType=\"custom\" manualMin=\"-2\" maxAxisType=\"group\" rightToLeft=\"1\"><x14:colorSeries rgb=\"FF112233\"/><x14:colorNegative rgb=\"FFAA0000\"/><x14:colorMarkers rgb=\"FF00FF00\"/><x14:sparklines>{}{}</x14:sparklines></x14:sparklineGroup>",
        one("Sheet1!A1:E1", "F1"),
        one("'My sheet'!$A$2:$E$2", "F2")
    )));
    let read = read(&xml);
    assert_eq!(read.rejected, 0);
    let g = &read.groups[0];
    assert_eq!(g.kind, SparklineKind::Column);
    assert_eq!(g.empty_cells, EmptyCells::Gap);
    assert!(g.markers && g.high && g.negative && g.right_to_left);
    assert!(!g.low && !g.first && !g.last && !g.display_hidden && !g.display_x_axis);
    assert_eq!(g.line_weight, 1.5);
    assert_eq!((g.min, g.max), (AxisBound::Custom(-2.0), AxisBound::Group));
    assert_eq!(
        (g.colors.series, g.colors.negative, g.colors.markers),
        (0x112233, 0xAA0000, 0x00FF00)
    );
    assert_eq!(
        g.colors.high,
        SparklineColors::default().high,
        "a missing colour is the default"
    );
    assert_eq!(g.sparklines.len(), 2);
    assert_eq!(
        (
            g.sparklines[1].data.as_str(),
            g.sparklines[1].row,
            g.sparklines[1].col
        ),
        ("'My sheet'!$A$2:$E$2", 1, 5)
    );
}

#[test]
fn the_defaults_of_the_schema_hold_without_attributes() {
    let xml = sheet(&group_ext(&format!(
        "<x14:sparklineGroup><x14:sparklines>{}</x14:sparklines></x14:sparklineGroup>",
        one("A1:C1", "D1")
    )));
    let g = &read(&xml).groups[0];
    assert_eq!(
        (g.kind, g.empty_cells, g.line_weight),
        (SparklineKind::Line, EmptyCells::Zero, 0.75)
    );
    assert_eq!(
        (g.min, g.max),
        (AxisBound::Individual, AxisBound::Individual)
    );
    assert!(!g.markers && !g.display_hidden);
}

#[test]
fn what_is_written_is_read_back_the_same() {
    let group = SparklineGroup {
        kind: SparklineKind::WinLoss,
        line_weight: 2.25,
        empty_cells: EmptyCells::Span,
        display_hidden: true,
        markers: true,
        high: true,
        low: true,
        first: true,
        last: true,
        negative: true,
        display_x_axis: true,
        right_to_left: true,
        min: AxisBound::Custom(-1.5),
        max: AxisBound::Custom(9.0),
        date_axis: Some("Dates!A1:E1".to_string()),
        colors: SparklineColors {
            series: 1,
            negative: 2,
            axis: 3,
            markers: 4,
            first: 5,
            last: 6,
            high: 7,
            low: 8,
        },
        sparklines: vec![
            Sparkline {
                data: "Sheet1!A1:E1".to_string(),
                row: 0,
                col: 5,
            },
            Sparkline {
                data: "'A&B'!A2:E2".to_string(),
                row: 1,
                col: 5,
            },
        ],
    };
    let model = SheetSparklines {
        groups: vec![group, SparklineGroup::default()],
        ..SheetSparklines::default()
    };
    let mut with_cell = model.clone();
    with_cell.groups[1].sparklines.push(Sparkline {
        data: "B1:B9".to_string(),
        row: 9,
        col: 1,
    });
    let xml = format!(
        "<worksheet><sheetData/><extLst>{}</extLst></worksheet>",
        sparkline_ext_xml(&with_cell)
    );
    assert_eq!(read(&xml), with_cell);
    assert!(
        xml.contains("type=\"stacked\"") && xml.contains("&amp;"),
        "{xml}"
    );
}

#[test]
fn a_sheet_with_no_group_writes_no_extension() {
    assert_eq!(sparkline_ext_xml(&SheetSparklines::default()), "");
    assert_eq!(kept_ext_xml(&SheetSparklines::default()), "");
}

#[test]
fn an_unknown_extension_is_kept_and_written_back_beside_the_groups() {
    let unknown = "<ext uri=\"{DEADBEEF-0000-4000-8000-000000000001}\" xmlns:x15=\"urn:x15\"><x15:thing a=\"1\"><x15:inner/></x15:thing></ext>";
    let xml = format!(
        "<worksheet><sheetData/><extLst>{unknown}<ext uri=\"{SPARKLINE_EXT_URI}\" xmlns:x14=\"{X14_NS}\"><x14:sparklineGroups xmlns:xm=\"{XM_NS}\"><x14:sparklineGroup><x14:sparklines>{}</x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst></worksheet>",
        one("A1:C1", "D1")
    );
    let read = read(&xml);
    assert_eq!(read.kept_ext, vec![unknown.to_string()]);
    assert_eq!(read.groups.len(), 1);
    let again = format!(
        "<worksheet><sheetData/><extLst>{}{}</extLst></worksheet>",
        sparkline_ext_xml(&read),
        kept_ext_xml(&read)
    );
    assert!(again.contains(unknown));
    assert_eq!(self::read(&again), read);
}

#[test]
fn an_extension_other_readers_consume_is_not_kept_as_text() {
    for uri in HANDLED_EXT_URIS {
        let xml = sheet(&format!(
            "<extLst><ext uri=\"{uri}\" xmlns:x14=\"urn:x\"><x14:a/></ext></extLst>"
        ));
        assert!(read(&xml).kept_ext.is_empty(), "{uri}");
    }
}

#[test]
fn an_extension_that_cannot_travel_alone_is_dropped() {
    // A relationship id, a prefix declared on the worksheet, a comment, a processing instruction and a size over the limit.
    let cases = [
        format!("<ext uri=\"{{DEADBEEF-0000-4000-8000-000000000002}}\" xmlns:x14=\"urn:x\" xmlns:r=\"{REL}\"><x14:slicer r:id=\"rId7\"/></ext>"),
        "<ext uri=\"{DEADBEEF-0000-4000-8000-000000000003}\"><x14ac:thing/></ext>".to_string(),
        "<ext uri=\"{DEADBEEF-0000-4000-8000-000000000004}\" xmlns:a=\"urn:a\"><a:t x:y=\"1\"/></ext>".to_string(),
        "<ext uri=\"{DEADBEEF-0000-4000-8000-000000000005}\" xmlns:a=\"urn:a\"><a:t><!-- c --></a:t></ext>".to_string(),
        format!("<ext uri=\"{{DEADBEEF-0000-4000-8000-000000000006}}\" xmlns:a=\"urn:a\"><a:t>{}</a:t></ext>", "x".repeat(MAX_KEPT_ONE_BYTES)),
    ];
    for case in cases {
        let kept = read(&sheet(&format!("<extLst>{case}</extLst>"))).kept_ext;
        assert!(kept.is_empty(), "{case}");
    }
}

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The inputs of the review: each is text a reader or a save request could hand `keepable`, and each must be refused.
#[test]
fn a_kept_extension_is_checked_as_strictly_as_a_view_part() {
    let uri = "{DEADBEEF-0000-4000-8000-0000000000B0}";
    let cases = [
        // An end name that is not the start name, an end tag with no start, a loose `&`, an unknown or empty-number reference.
        format!("<ext uri=\"{uri}\" xmlns:a=\"urn:a\"><a:x></a:y></ext>"),
        format!("<ext uri=\"{uri}\"><a></b></ext>"),
        format!("<ext uri=\"{uri}\"></a></ext>"),
        format!("<ext uri=\"{uri}\">a & b</ext>"),
        format!("<ext uri=\"{uri}\">&foo;</ext>"),
        format!("<ext uri=\"{uri}\">&#0;</ext>"),
        format!("<ext uri=\"{uri}\">&#1;</ext>"),
        format!("<ext uri=\"{uri}\">&#xFFFE;</ext>"),
        format!("<ext uri=\"{uri}\" note=\"&foo;\"/>"),
        format!("<ext uri=\"{uri}\" note=\"&#1;\"/>"),
        // A control character in the text or in a value.
        format!("<ext uri=\"{uri}\">a\u{1}b</ext>"),
        format!("<ext uri=\"{uri}\" note=\"a\u{b}b\"/>"),
        // A prefix that only a string inside a value seems to declare; one declared on a sibling or a child, not above.
        format!("<ext uri=\"{uri}\" note=\"xmlns:a='urn:a'\"><a:x/></ext>"),
        format!("<ext uri=\"{uri}\" xmlns:p=\"urn:p\"><b xmlns:q=\"urn:q\"/><q:c/></ext>"),
        format!("<ext uri=\"{uri}\"><b xmlns:q=\"urn:q\"/><q:c/></ext>"),
        format!("<ext uri=\"{uri}\"><b q:attr=\"1\"/></ext>"),
        // A relationship attribute under the usual prefix and under another, in single or double quotes, with any value.
        format!("<ext uri=\"{uri}\" xmlns:r=\"{REL}\"><b r:id='rId1'/></ext>"),
        format!("<ext uri=\"{uri}\" xmlns:r=\"{REL}\"><b r:id=\"rel1\"/></ext>"),
        format!("<ext uri=\"{uri}\" xmlns:rel=\"{REL}\"><b rel:embed=\"x\"/></ext>"),
        format!("<ext uri=\"{uri}\"><b xmlns:r=\"{REL}\" r:link=\"x\"/></ext>"),
        // A comment, CDATA, a processing instruction, a DOCTYPE, an XML declaration.
        format!("<ext uri=\"{uri}\"><!-- c --></ext>"),
        format!("<ext uri=\"{uri}\"><![CDATA[x]]></ext>"),
        format!("<ext uri=\"{uri}\"><?pi x?></ext>"),
        format!("<?xml version=\"1.0\"?><ext uri=\"{uri}\"/>"),
        // Not one `ext` element: another root, two roots, text around it, no `uri`, an empty `uri`.
        "<other uri=\"{X}\"/>".to_string(),
        format!("<ext uri=\"{uri}\"/><ext uri=\"{uri}\"/>"),
        format!("x<ext uri=\"{uri}\"/>"),
        "<ext/>".to_string(),
        "<ext uri=\"\"/>".to_string(),
    ];
    for case in &cases {
        assert!(!keepable(case), "{case:?}");
        let model = SheetSparklines {
            kept_ext: vec![case.clone()],
            ..SheetSparklines::default()
        };
        assert!(!model.within_bounds(1_048_576, 16_384), "{case:?}");
    }
    // What the same checks let through.
    for good in [
        format!("<ext uri=\"{uri}\"/>"),
        format!("<ext uri=\"{uri}\" xmlns:a=\"urn:a\" a:v=\"&amp;&#65;&#x42;\"><a:t>x &lt; y</a:t><a:u xmlns:a=\"urn:b\"/></ext>\n"),
        format!("<ext uri='{uri}' xml:lang=\"ko\">한 글</ext>"),
    ] {
        assert!(keepable(&good), "{good:?}");
    }
}

#[test]
fn an_extension_with_the_uri_of_a_handled_one_is_not_kept() {
    for handled in HANDLED_EXT_URIS {
        let xml = format!("<ext uri=\"{handled}\" xmlns:a=\"urn:a\"><a:t/></ext>");
        assert!(!keepable(&xml), "{handled}");
        assert!(!keepable(&xml.to_lowercase()), "{handled} in lower case");
    }
}

#[test]
fn a_group_of_a_sheet_keeps_to_a_budget_of_cells() {
    let item = |n: usize| one(&format!("Sheet1!A1:A{n}"), "D1");
    let group = format!(
        "<x14:sparklineGroup><x14:sparklines>{}</x14:sparklines></x14:sparklineGroup>",
        (0..130).map(|_| item(16_384)).collect::<String>()
    );
    let read = read(&sheet(&group_ext(&group)));
    assert_eq!(
        read.groups[0].sparklines.len(),
        (MAX_GROUP_DATA_CELLS / 16_384) as usize,
        "122 of 130 fit the 2,000,000 cells"
    );
    assert_eq!(read.rejected, 8);
    let over = SheetSparklines {
        groups: vec![SparklineGroup {
            sparklines: vec![
                Sparkline {
                    data: "Sheet1!A1:A16384".into(),
                    row: 0,
                    col: 3
                };
                123
            ],
            ..SparklineGroup::default()
        }],
        ..SheetSparklines::default()
    };
    assert!(!over.within_bounds(1_048_576, 16_384));
}

#[test]
fn a_sheet_name_is_quoted_by_the_one_policy_of_the_charts() {
    // Names that read as a cell, a boolean or R1C1, or hold a space, need quotes: unquoted they are no sheet name.
    for unquoted in [
        "Q1!A1:B1",
        "TRUE!A1",
        "false!A1",
        "R1C1!A1",
        "1분기!A1",
        "a b!A1",
    ] {
        assert!(valid_data_ref(unquoted).is_none(), "{unquoted}");
    }
    // A name a program wrote without quotes (letters of any script, digits not first, `_`, `.`) is read.
    for plain in [
        "Sheet1!A1:B1",
        "시트1!A1:B1",
        "Data_2!A1",
        "a.b!A1",
        "XFDA!A1",
    ] {
        assert!(valid_data_ref(plain).is_some(), "{plain}");
    }
    // Quotes come back by the policy: kept where the name needs them, taken off where it does not.
    assert_eq!(
        requoted_data_ref("'Q1'!$A$1:$B$1").unwrap(),
        "'Q1'!$A$1:$B$1"
    );
    assert_eq!(requoted_data_ref("'TRUE'!A1").unwrap(), "'TRUE'!A1");
    assert_eq!(requoted_data_ref("'R1C1'!A1").unwrap(), "'R1C1'!A1");
    assert_eq!(
        requoted_data_ref("' Q1 '!A1").unwrap(),
        "' Q1 '!A1",
        "edge spaces are part of the name"
    );
    assert_eq!(requoted_data_ref("'Sheet1'!A1").unwrap(), "Sheet1!A1");
    assert_eq!(requoted_data_ref("'O''Neil'!A1").unwrap(), "'O''Neil'!A1");
    assert_eq!(requoted_data_ref("시트1!A1:B1").unwrap(), "'시트1'!A1:B1");
    assert_eq!(requoted_data_ref("B2:F2").unwrap(), "B2:F2");
    // A file's references are re-quoted when they are read.
    let xml = sheet(&group_ext(&format!(
        "<x14:sparklineGroup><x14:sparklines>{}{}</x14:sparklines></x14:sparklineGroup>",
        one("'Sheet1'!A1:C1", "D1"),
        one("시트1!A2:C2", "D2")
    )));
    let items: Vec<String> = read(&xml).groups[0]
        .sparklines
        .iter()
        .map(|s| s.data.clone())
        .collect();
    assert_eq!(items, ["Sheet1!A1:C1", "'시트1'!A2:C2"]);
}

#[test]
fn the_kept_extensions_stop_at_their_count_and_size() {
    let make = |n: usize, pad: usize| {
        (0..n)
            .map(|i| format!("<ext uri=\"{{DEADBEEF-0000-4000-8000-{i:012}}}\" xmlns:a=\"urn:a\"><a:t>{}</a:t></ext>", "x".repeat(pad)))
            .collect::<String>()
    };
    let many = read(&sheet(&format!(
        "<extLst>{}</extLst>",
        make(MAX_KEPT_EXTENSIONS + 10, 1)
    )));
    assert_eq!(many.kept_ext.len(), MAX_KEPT_EXTENSIONS);
    let big = read(&sheet(&format!("<extLst>{}</extLst>", make(8, 40_000))));
    assert!(big.kept_ext.iter().map(String::len).sum::<usize>() <= MAX_KEPT_EXTENSION_BYTES);
    assert!(big.kept_ext.len() < 8);
}

#[test]
fn an_extension_list_inside_a_rule_is_not_the_worksheets() {
    let xml = "<worksheet><sheetData/><conditionalFormatting sqref=\"A1\"><cfRule type=\"dataBar\"><extLst><ext uri=\"{DEADBEEF-0000-4000-8000-000000000009}\" xmlns:a=\"urn:a\"><a:t/></ext></extLst></cfRule></conditionalFormatting></worksheet>";
    assert_eq!(read(xml), SheetSparklines::default());
}

#[test]
fn a_group_or_sparkline_that_does_not_parse_is_left_out_and_counted() {
    let bad = [
        "<x14:sparklineGroup type=\"pie\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup displayEmptyCellsAs=\"sometimes\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup lineWeight=\"-1\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup lineWeight=\"NaN\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup lineWeight=\"1e9\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup markers=\"yes\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup minAxisType=\"huge\">S</x14:sparklineGroup>",
        "<x14:sparklineGroup maxAxisType=\"custom\" manualMax=\"inf\">S</x14:sparklineGroup>",
    ];
    for group in bad {
        let list = format!("<x14:sparklines>{}</x14:sparklines>", one("A1:C1", "D1"));
        let read = read(&sheet(&group_ext(&group.replace('S', &list))));
        assert!(read.groups.is_empty() && read.rejected == 1, "{group}");
    }
    let refs = [
        ("Sheet1!A:A", "B1"),
        ("Sheet1!1:1", "B1"),
        ("Sheet1!A1:A99999", "B1"),
        ("Name", "B1"),
        ("Sheet1!A1:C1", "B1:C2"),
        ("Sheet1!A1:C1", "B"),
        ("Sheet1!A1:C1", ""),
        ("Sheet1!#REF!", "B1"),
    ];
    for (data, cell) in refs {
        let xml = sheet(&group_ext(&format!(
            "<x14:sparklineGroup><x14:sparklines>{}{}</x14:sparklines></x14:sparklineGroup>",
            one(data, cell),
            one("A1:C1", "D1")
        )));
        let read = read(&xml);
        assert_eq!((read.rejected, read.count()), (1, 1), "{data} {cell}");
    }
    let empty = read(&sheet(&group_ext(
        "<x14:sparklineGroup><x14:sparklines/></x14:sparklineGroup>",
    )));
    assert_eq!(
        (empty.groups.len(), empty.rejected),
        (0, 1),
        "a group with no sparkline"
    );
}

#[test]
fn the_groups_of_a_sheet_stop_at_the_limit() {
    let one_group = format!(
        "<x14:sparklineGroup><x14:sparklines>{}</x14:sparklines></x14:sparklineGroup>",
        one("A1:C1", "D1")
    );
    let read = read(&sheet(&group_ext(
        &one_group.repeat(MAX_SPARKLINE_GROUPS_PER_SHEET + 50),
    )));
    assert_eq!(read.groups.len(), MAX_SPARKLINE_GROUPS_PER_SHEET);
    assert!(read.rejected >= 1);
}

#[test]
fn the_sparklines_of_a_sheet_stop_at_the_limit_over_all_of_its_groups() {
    let cells = one("A1:C1", "D1").repeat(MAX_SPARKLINES_PER_SHEET / 2 + 10);
    let group = format!(
        "<x14:sparklineGroup><x14:sparklines>{cells}</x14:sparklines></x14:sparklineGroup>"
    );
    let read = read(&sheet(&group_ext(&group.repeat(3))));
    assert_eq!(read.count(), MAX_SPARKLINES_PER_SHEET);
    assert!(read.rejected > 0);
}

#[test]
fn a_kept_extension_the_page_sends_back_must_be_one_well_formed_element() {
    let good = "<ext uri=\"{DEADBEEF-0000-4000-8000-0000000000AC}\" xmlns:a=\"urn:a\"><a:t/></ext>";
    let with = |kept: &str| SheetSparklines {
        kept_ext: vec![kept.to_string()],
        ..SheetSparklines::default()
    };
    assert!(with(good).within_bounds(1_048_576, 16_384));
    for injected in [
        "</ext></extLst></worksheet><evil/>",
        "<ext uri=\"a\"/><ext uri=\"b\"/>",
        "<ext uri=\"a\"><a/></ext><x/>",
        "<ext uri=\"a\"><a></ext>",
        "<other uri=\"a\"/>",
        "<ext uri=\"a\">text",
        "text<ext uri=\"a\"><a/></ext>",
        "",
    ] {
        assert!(
            !with(injected).within_bounds(1_048_576, 16_384),
            "{injected}"
        );
    }
}

#[test]
fn a_model_past_a_limit_or_off_the_sheet_fails_the_save_check() {
    let ok = SheetSparklines {
        groups: vec![SparklineGroup {
            sparklines: vec![Sparkline {
                data: "A1:C1".to_string(),
                row: 0,
                col: 3,
            }],
            ..SparklineGroup::default()
        }],
        ..SheetSparklines::default()
    };
    assert!(ok.within_bounds(1_048_576, 16_384));
    assert!(
        !ok.within_bounds(1_048_576, 3),
        "the cell is past the last column"
    );
    let mut bad = ok.clone();
    bad.groups[0].sparklines[0].data = "A:A".to_string();
    assert!(!bad.within_bounds(1_048_576, 16_384));
    let mut weight = ok.clone();
    weight.groups[0].line_weight = f64::NAN;
    assert!(!weight.within_bounds(1_048_576, 16_384));
    let mut many = ok.clone();
    many.groups = vec![ok.groups[0].clone(); MAX_SPARKLINE_GROUPS_PER_SHEET + 1];
    assert!(!many.within_bounds(1_048_576, 16_384));
}
