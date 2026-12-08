//! ODS scenarios (`<table:scenario>`) and data tables (`MULTIPLE.OPERATIONS`) roundtrip
//! and fail-closed hostile-input tests (`PD-476`).

use easyoffice_formats::{
    read_sheet_styling, Credential, DocumentFormat, OdfCodec, OoxmlCodec, PasswordCheck,
    ScenarioCell, SheetDataTable, SheetProtection, SheetScenario, SheetStyling, SheetWhatIf,
    DELETE_ROWS, INSERT_ROWS, MAX_SCENARIOS, SELECT_LOCKED_CELLS, SELECT_UNLOCKED_CELLS,
};

#[test]
fn ods_scenarios_and_all_three_data_table_shapes_roundtrip_without_extra_sheets() {
    let st = SheetStyling {
        what_if: SheetWhatIf {
            scenarios: vec![
                SheetScenario {
                    name: "낙관안".to_string(),
                    locked: true,
                    hidden: false,
                    user: "QA".to_string(),
                    comment: "매출 20% 증가".to_string(),
                    cells: vec![
                        ScenarioCell {
                            row: 0,
                            col: 0,
                            value: "120".to_string(),
                        },
                        ScenarioCell {
                            row: 1,
                            col: 0,
                            value: "=A1*2".to_string(),
                        },
                    ],
                },
                SheetScenario {
                    name: "비관안".to_string(),
                    locked: false,
                    hidden: true,
                    user: String::new(),
                    comment: String::new(),
                    cells: vec![ScenarioCell {
                        row: 0,
                        col: 0,
                        value: "80".to_string(),
                    }],
                },
            ],
            data_tables: vec![
                // 1-var col input (result B2:B3, col input A1)
                SheetDataTable {
                    first_row: 1,
                    first_col: 1,
                    last_row: 2,
                    last_col: 1,
                    row_input: None,
                    col_input: Some("A1".to_string()),
                },
                // 1-var row input (result E2:F2, row input D1)
                SheetDataTable {
                    first_row: 1,
                    first_col: 4,
                    last_row: 1,
                    last_col: 5,
                    row_input: Some("D1".to_string()),
                    col_input: None,
                },
                // 2-var (result B6:C7, row input E1, col input E2)
                SheetDataTable {
                    first_row: 5,
                    first_col: 1,
                    last_row: 6,
                    last_col: 2,
                    row_input: Some("E1".to_string()),
                    col_input: Some("E2".to_string()),
                },
            ],
            rejected: 0,
        },
        ..SheetStyling::default()
    };

    let cells = vec![
        (0, 0, "100".to_string()),
        (0, 1, "=A1*10".to_string()),
        (1, 0, "10".to_string()),
        (1, 1, "100".to_string()),
        (2, 0, "20".to_string()),
        (2, 1, "200".to_string()),
        (1, 4, "50".to_string()),
        (1, 5, "60".to_string()),
        (5, 1, "11".to_string()),
        (5, 2, "12".to_string()),
        (6, 1, "21".to_string()),
        (6, 2, "22".to_string()),
    ];

    let bytes = OdfCodec::pack_ods_multi_styled(
        &[("요약".to_string(), cells.clone())],
        std::slice::from_ref(&st),
    )
    .expect("pack ods");

    let (sheets, stylings) = OdfCodec::unpack_ods_with_styling(&bytes).expect("unpack ods");
    assert_eq!(
        sheets.len(),
        1,
        "scenario tables must not leak as user sheets"
    );
    assert_eq!(sheets[0].0, "요약");
    // Cached values of data table result cells stay as values (not raw MULTIPLE.OPERATIONS formulas).
    assert!(
        sheets[0]
            .1
            .iter()
            .any(|(r, c, v)| *r == 1 && *c == 1 && v == "100"),
        "cached data table value preserved: {:?}",
        sheets[0].1
    );
    assert!(
        !sheets[0]
            .1
            .iter()
            .any(|(_, _, v)| v.contains("MULTIPLE.OPERATIONS")),
        "raw MULTIPLE.OPERATIONS formula must not leak into display cell text"
    );

    let got = &stylings[0].1.what_if;
    assert_eq!(got.rejected, 0);
    assert_eq!(got.scenarios, st.what_if.scenarios);
    let mut got_tables = got.data_tables.clone();
    let mut exp_tables = st.what_if.data_tables.clone();
    got_tables.sort_by_key(|t| (t.first_row, t.first_col));
    exp_tables.sort_by_key(|t| (t.first_row, t.first_col));
    assert_eq!(got_tables, exp_tables);

    // `read_sheet_styling` / `unpack_ods_styling` must also exclude scenario tables and attach what_if identically.
    let style_only = read_sheet_styling(&bytes, DocumentFormat::Ods).expect("read_sheet_styling");
    assert_eq!(
        style_only.len(),
        1,
        "unpack_ods_styling must not leak scenario tables as extra sheets"
    );
    assert_eq!(style_only[0].1.what_if.scenarios, st.what_if.scenarios);
    let mut style_only_tables = style_only[0].1.what_if.data_tables.clone();
    style_only_tables.sort_by_key(|t| (t.first_row, t.first_col));
    assert_eq!(style_only_tables, exp_tables);

    // Cross-format roundtrip: ODS -> XLSX -> readback preserves scenarios and data tables identically.
    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[stylings[0].1.clone()])
        .expect("pack xlsx from ods");
    let (_, xlsx_stylings) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).expect("unpack xlsx");
    assert_eq!(xlsx_stylings[0].1.what_if.scenarios, st.what_if.scenarios);
    let mut xlsx_tables = xlsx_stylings[0].1.what_if.data_tables.clone();
    xlsx_tables.sort_by_key(|t| (t.first_row, t.first_col));
    assert_eq!(xlsx_tables, exp_tables);
}

#[test]
fn ods_hostile_scenarios_past_limit_are_rejected_fail_closed() {
    let mut st = SheetStyling::default();
    for i in 0..MAX_SCENARIOS {
        st.what_if.scenarios.push(SheetScenario {
            name: format!("S{i}"),
            locked: false,
            hidden: false,
            user: String::new(),
            comment: String::new(),
            cells: vec![ScenarioCell {
                row: 0,
                col: 0,
                value: i.to_string(),
            }],
        });
    }
    let bytes = OdfCodec::pack_ods_multi_styled(
        &[("Sheet1".to_string(), vec![(0, 0, "1".to_string())])],
        &[st],
    )
    .expect("pack max scenarios");
    let (sheets, stylings) =
        OdfCodec::unpack_ods_with_styling(&bytes).expect("unpack max scenarios");
    assert_eq!(sheets.len(), 1);
    assert_eq!(stylings[0].1.what_if.scenarios.len(), MAX_SCENARIOS);
    assert_eq!(stylings[0].1.what_if.rejected, 0);

    // Hostile ODS with 257 scenario tables + a 33-cell scenario + invalid MULTIPLE.OPERATIONS at row 0:
    let mut extra_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:eo=\"urn:easyoffice:xmlns:1.0\" office:version=\"1.2\"><office:body><office:spreadsheet><table:table table:name=\"Sheet1\"><table:table-row><table:table-cell table:formula=\"of:=MULTIPLE.OPERATIONS([.A1];[.B1];[.A1])\" office:value-type=\"float\" office:value=\"1\"><text:p>1</text:p></table:table-cell></table:table-row></table:table>",
    );
    // 33-cell scenario (past MAX_SCENARIO_CELLS=32 -> rejected)
    extra_xml.push_str("<table:table table:name=\"TooWide\" eo:scenario-host=\"Sheet1\"><table:scenario table:scenario-ranges=\"Sheet1.A1:Sheet1.A33\" table:is-active=\"false\"/>");
    for r in 0..33 {
        extra_xml.push_str(&format!("<table:table-row><table:table-cell office:value-type=\"float\" office:value=\"{r}\"><text:p>{r}</text:p></table:table-cell></table:table-row>"));
    }
    extra_xml.push_str("</table:table>");
    // 258 valid scenarios -> only 256 kept, 2 rejected
    for i in 0..(MAX_SCENARIOS + 2) {
        extra_xml.push_str(&format!(
            "<table:table table:name=\"Sc{i}\" eo:scenario-host=\"Sheet1\"><table:scenario table:scenario-ranges=\"Sheet1.A1:Sheet1.A1\" table:is-active=\"false\"/><table:table-row><table:table-cell office:value-type=\"float\" office:value=\"{i}\"><text:p>{i}</text:p></table:table-cell></table:table-row></table:table>"
        ));
    }
    extra_xml.push_str("</office:spreadsheet></office:body></office:document-content>");
    let hostile_bytes = easyoffice_formats::ZipArchiveCodec::pack_deflate(&[
        (
            "mimetype".to_string(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        ),
        ("content.xml".to_string(), extra_xml.into_bytes()),
    ])
    .expect("zip hostile ods");
    let (h_sheets, h_stylings) =
        OdfCodec::unpack_ods_with_styling(&hostile_bytes).expect("unpack hostile ods");
    assert_eq!(h_sheets.len(), 1);
    assert_eq!(h_stylings[0].1.what_if.scenarios.len(), MAX_SCENARIOS);
    assert_eq!(h_stylings[0].1.what_if.rejected, 3, "1 too-wide + 2 excess");
    assert!(h_stylings[0].1.what_if.data_tables.is_empty());
}

#[test]
fn ods_third_party_quoted_utf8_sheet_scenario_and_empty_multiop_flood_are_handled_safely() {
    // 1. Third-party ODS without eo:scenario-host where scenario-ranges quotes a Korean sheet name with spaces.
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" office:version=\"1.2\">\
<office:body><office:spreadsheet>\
<table:table table:name=\"매출 요약\"><table:table-row><table:table-cell office:value-type=\"float\" office:value=\"10\"><text:p>10</text:p></table:table-cell></table:table-row></table:table>\
<table:table table:name=\"다른 시트\"><table:table-row><table:table-cell office:value-type=\"float\" office:value=\"1\"><text:p>1</text:p></table:table-cell></table:table-row></table:table>\
<table:table table:name=\"상향안\"><table:scenario table:scenario-ranges=\"'매출 요약'.A1:'매출 요약'.A1\" table:is-active=\"false\"/>\
<table:table-row><table:table-cell office:value-type=\"float\" office:value=\"99\"><text:p>99</text:p></table:table-cell></table:table-row></table:table>\
</office:spreadsheet></office:body></office:document-content>";
    let ods_bytes = easyoffice_formats::ZipArchiveCodec::pack_deflate(&[
        (
            "mimetype".to_string(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        ),
        ("content.xml".to_string(), xml.as_bytes().to_vec()),
    ])
    .expect("zip utf8 sheet scenario ods");
    let (sheets, stylings) = OdfCodec::unpack_ods_with_styling(&ods_bytes).expect("unpack");
    assert_eq!(sheets.len(), 2);
    assert_eq!(sheets[0].0, "매출 요약");
    assert_eq!(
        stylings[0].1.what_if.scenarios.len(),
        1,
        "scenario must attach to '매출 요약' (index 0), not fall back to prev sheet '다른 시트'"
    );
    assert_eq!(stylings[0].1.what_if.scenarios[0].name, "상향안");
    assert!(stylings[1].1.what_if.scenarios.is_empty());

    // 2. Hostile ODS with empty MULTIPLE.OPERATIONS repeated past MAX_CELLS (200,000) must fail closed on cell budget!
    let flood_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" office:version=\"1.2\">\
<office:body><office:spreadsheet><table:table table:name=\"Flood\">\
<table:table-row table:number-rows-repeated=\"500\">\
<table:table-cell table:number-columns-repeated=\"500\" table:formula=\"of:=MULTIPLE.OPERATIONS([.$A$1];[.$B$1];[.$A2])\"/>\
</table:table-row></table:table></office:spreadsheet></office:body></office:document-content>";
    let flood_bytes = easyoffice_formats::ZipArchiveCodec::pack_deflate(&[
        (
            "mimetype".to_string(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        ),
        ("content.xml".to_string(), flood_xml.as_bytes().to_vec()),
    ])
    .expect("zip flood ods");
    assert!(
        OdfCodec::unpack_ods_with_styling(&flood_bytes).is_err(),
        "empty MULTIPLE.OPERATIONS flood exceeding MAX_CELLS must fail closed"
    );

    // 3. Moderate flood (20,500 valid MULTIPLE.OPERATIONS cells > MAX_SHEET_DATA_TABLE_CELLS=20,000, < MAX_CELLS)
    // rejects data table cleanly without unbounded allocation.
    let mut overflow_xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" office:version=\"1.2\">\
<office:body><office:spreadsheet><table:table table:name=\"OverDT\">\
<table:table-row><table:table-cell/></table:table-row>",
    );
    for r in 2..=206 {
        overflow_xml.push_str(&format!(
            "<table:table-row><table:table-cell/><table:table-cell table:number-columns-repeated=\"100\" table:formula=\"of:=MULTIPLE.OPERATIONS([.B$1];[.$A$1];[.$A{r}])\"/></table:table-row>"
        ));
    }
    overflow_xml
        .push_str("</table:table></office:spreadsheet></office:body></office:document-content>");
    let overflow_bytes = easyoffice_formats::ZipArchiveCodec::pack_deflate(&[
        (
            "mimetype".to_string(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        ),
        ("content.xml".to_string(), overflow_xml.into_bytes()),
    ])
    .expect("zip overflow dt ods");
    let (_s, o_st) =
        OdfCodec::unpack_ods_with_styling(&overflow_bytes).expect("unpack overflow dt");
    assert!(o_st[0].1.what_if.data_tables.is_empty());
    assert!(o_st[0].1.what_if.rejected >= 1);
}

#[test]
fn ods_dollar_quoted_scenario_non_dt_formula_and_side_by_side_1d_tables_stay_intact() {
    // 1. Absolute quoted sheet ref ($'매출 요약'.A1) and a regular string formula mentioning MULTIPLE.OPERATIONS(
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" office:version=\"1.2\">\
<office:body><office:spreadsheet>\
<table:table table:name=\"매출 요약\"><table:table-row>\
<table:table-cell table:formula=\"of:=&quot;See MULTIPLE.OPERATIONS()&quot;\" office:value-type=\"string\"><text:p>See MULTIPLE.OPERATIONS()</text:p></table:table-cell>\
</table:table-row></table:table>\
<table:table table:name=\"보조\"><table:table-row><table:table-cell office:value-type=\"float\" office:value=\"1\"><text:p>1</text:p></table:table-cell></table:table-row></table:table>\
<table:table table:name=\"절대참조안\"><table:scenario table:scenario-ranges=\"$'매출 요약'.A1:$'매출 요약'.A1\" table:is-active=\"false\"/>\
<table:table-row><table:table-cell office:value-type=\"float\" office:value=\"77\"><text:p>77</text:p></table:table-cell></table:table-row></table:table>\
</office:spreadsheet></office:body></office:document-content>";
    let ods_bytes = easyoffice_formats::ZipArchiveCodec::pack_deflate(&[
        (
            "mimetype".to_string(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        ),
        ("content.xml".to_string(), xml.as_bytes().to_vec()),
    ])
    .expect("zip");
    let (sheets, stylings) = OdfCodec::unpack_ods_with_styling(&ods_bytes).expect("unpack");
    assert_eq!(sheets.len(), 2);
    assert_eq!(
        sheets[0].1[0].2, "=\"See MULTIPLE.OPERATIONS()\"",
        "regular formula containing MULTIPLE.OPERATIONS( must not be stripped"
    );
    assert_eq!(stylings[0].1.what_if.scenarios.len(), 1);
    assert_eq!(stylings[0].1.what_if.scenarios[0].name, "절대참조안");
    assert!(stylings[1].1.what_if.scenarios.is_empty());

    // 2. Two distinct 1D column-input data tables on the same row sharing col_input="A1" (B2:B3 and E2:E3)
    //    must roundtrip as TWO separate tables instead of merging across columns C:D.
    let st = SheetStyling {
        what_if: SheetWhatIf {
            scenarios: Vec::new(),
            data_tables: vec![
                SheetDataTable {
                    first_row: 1,
                    first_col: 1,
                    last_row: 2,
                    last_col: 1,
                    row_input: None,
                    col_input: Some("A1".to_string()),
                },
                SheetDataTable {
                    first_row: 1,
                    first_col: 4,
                    last_row: 2,
                    last_col: 4,
                    row_input: None,
                    col_input: Some("A1".to_string()),
                },
            ],
            rejected: 0,
        },
        ..SheetStyling::default()
    };
    let packed = OdfCodec::pack_ods_multi_styled(
        &[(
            "TwoTables".to_string(),
            vec![
                (1, 1, "10".to_string()),
                (2, 1, "20".to_string()),
                (1, 4, "30".to_string()),
                (2, 4, "40".to_string()),
            ],
        )],
        std::slice::from_ref(&st),
    )
    .expect("pack two 1d tables");
    let (_, back) = OdfCodec::unpack_ods_with_styling(&packed).expect("unpack two 1d tables");
    let mut got = back[0].1.what_if.data_tables.clone();
    got.sort_by_key(|t| (t.first_row, t.first_col));
    assert_eq!(got, st.what_if.data_tables);
}

#[test]
fn ods_sheet1_scenario_preserves_sheet2_protection_on_roundtrip() {
    let sheet1_style = SheetStyling {
        what_if: SheetWhatIf {
            scenarios: vec![SheetScenario {
                name: "낙관안".to_string(),
                locked: true,
                hidden: false,
                user: "QA".to_string(),
                comment: "Sheet1 시나리오".to_string(),
                cells: vec![ScenarioCell {
                    row: 0,
                    col: 0,
                    value: "200".to_string(),
                }],
            }],
            data_tables: Vec::new(),
            rejected: 0,
        },
        ..SheetStyling::default()
    };
    let key = Credential::new_odf("secret").expect("odf key");
    let mut prot = SheetProtection::locked_with(key);
    prot.deny &= !(INSERT_ROWS | SELECT_LOCKED_CELLS | SELECT_UNLOCKED_CELLS);
    let sheet2_style = SheetStyling {
        protect: Some(prot),
        ..SheetStyling::default()
    };

    let bytes = OdfCodec::pack_ods_multi_styled(
        &[
            ("Sheet1".to_string(), vec![(0, 0, "100".to_string())]),
            ("Sheet2".to_string(), vec![(0, 0, "보호셀".to_string())]),
        ],
        &[sheet1_style.clone(), sheet2_style],
    )
    .expect("pack ods with scenario on Sheet1 and protection on Sheet2");

    let (sheets, stylings) = OdfCodec::unpack_ods_with_styling(&bytes).expect("unpack ods");
    assert_eq!(sheets.len(), 2);
    assert_eq!(stylings.len(), 2);
    assert_eq!(stylings[0].0, "Sheet1");
    assert_eq!(stylings[1].0, "Sheet2");
    assert_eq!(
        stylings[0].1.what_if.scenarios,
        sheet1_style.what_if.scenarios
    );
    assert!(
        stylings[0].1.protect.is_none(),
        "Sheet1 must remain unprotected"
    );
    let got_prot = stylings[1]
        .1
        .protect
        .as_ref()
        .expect("Sheet2 protection must survive Sheet1 scenario table");
    assert!(got_prot.on);
    assert!(got_prot.allows(INSERT_ROWS));
    assert!(!got_prot.allows(DELETE_ROWS));
    assert_eq!(
        got_prot.credential.verify("secret"),
        PasswordCheck::Accepted
    );
    assert_eq!(got_prot.credential.verify("wrong"), PasswordCheck::Rejected);

    let style_only = read_sheet_styling(&bytes, DocumentFormat::Ods).expect("read_sheet_styling");
    assert_eq!(style_only.len(), 2);
    assert!(style_only[0].1.protect.is_none());
    assert!(style_only[1].1.protect.as_ref().is_some_and(|p| p.on));
}

#[test]
fn ods_xml_entity_and_utf8_sheet_names_preserve_scenario_and_protection_roundtrip() {
    let host_name = "매출 & 이익 '26";
    let prot_name = "보호 & 검증 '26";
    let sheet1_style = SheetStyling {
        what_if: SheetWhatIf {
            scenarios: vec![SheetScenario {
                name: "낙관 & 성장".to_string(),
                locked: true,
                hidden: false,
                user: "QA".to_string(),
                comment: "XML 엔티티 & 공백".to_string(),
                cells: vec![ScenarioCell {
                    row: 0,
                    col: 0,
                    value: "350".to_string(),
                }],
            }],
            data_tables: Vec::new(),
            rejected: 0,
        },
        ..SheetStyling::default()
    };
    let key = Credential::new_odf("pw&'26").expect("odf key");
    let mut prot = SheetProtection::locked_with(key);
    prot.deny &= !(INSERT_ROWS | SELECT_LOCKED_CELLS | SELECT_UNLOCKED_CELLS);
    let sheet2_style = SheetStyling {
        protect: Some(prot),
        ..SheetStyling::default()
    };

    let bytes = OdfCodec::pack_ods_multi_styled(
        &[
            (host_name.to_string(), vec![(0, 0, "100".to_string())]),
            (prot_name.to_string(), vec![(0, 0, "잠금셀".to_string())]),
        ],
        &[sheet1_style.clone(), sheet2_style],
    )
    .expect("pack ods with XML-entity sheet names");

    let (sheets, stylings) = OdfCodec::unpack_ods_with_styling(&bytes).expect("unpack ods");
    assert_eq!(sheets.len(), 2);
    assert_eq!(stylings.len(), 2);
    assert_eq!(stylings[0].0, host_name);
    assert_eq!(stylings[1].0, prot_name);
    assert_eq!(
        stylings[0].1.what_if.scenarios,
        sheet1_style.what_if.scenarios
    );
    assert!(stylings[0].1.protect.is_none());
    let got = stylings[1]
        .1
        .protect
        .as_ref()
        .expect("XML-entity named sheet protection must survive roundtrip");
    assert!(got.on && got.allows(INSERT_ROWS) && !got.allows(DELETE_ROWS));
    assert_eq!(got.credential.verify("pw&'26"), PasswordCheck::Accepted);
    assert_eq!(got.credential.verify("wrong"), PasswordCheck::Rejected);
}
