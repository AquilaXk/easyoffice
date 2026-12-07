//! End-to-end IPC tests for PD-474 document core enhancements:
//! - F2: `sectionSetups` round-trip (DOCX & ODT) + hostile rejection.
//! - F4: DOC native `chart` block round-trip (`word/charts/chart1.xml`) + hostile rejection.
//! - F5: Multi-sheet `.xlsx` decode via `convert_document_format` for mail merge.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

fn dispatch(payload: &str) -> StrictJsonValue {
    let raw =
        EasyOfficeIpcRouter::dispatch("convert_document_format", payload).expect("ipc dispatch ok");
    StrictJsonValue::parse(&raw).expect("valid response json")
}

fn field<'a>(v: &'a StrictJsonValue, key: &str) -> Option<&'a StrictJsonValue> {
    v.as_object()
        .and_then(|o| StrictJsonValue::get_field(o, key))
}

#[test]
fn section_setups_round_trip_through_docx_and_odt_ipc_and_hostile_fails_closed() {
    let payload_for = |target: &str| {
        format!(
            concat!(
                "{{\"sourceFormat\":\"docx\",\"targetFormat\":\"{target}\",\"title\":\"구역별\",",
                "\"pageSetup\":{{\"paper\":{{\"width\":11906,\"height\":16838}},",
                "\"margins\":{{\"top\":1440,\"bottom\":1440,\"header\":720,\"footer\":720,\"left\":1440,\"right\":1440}}}},",
                "\"pageBorder\":{{\"top\":{{\"style\":\"single\",\"eighths\":8,\"color\":\"1F4E79\",\"space\":12}},\"fromText\":false,\"effect\":\"none\"}},",
                "\"sectionSetups\":[",
                "{{\"paper\":{{\"width\":11906,\"height\":16838}},\"margins\":{{\"top\":1440,\"bottom\":1440,\"header\":720,\"footer\":720,\"left\":1440,\"right\":1440}},\"pageBorder\":{{\"top\":{{\"style\":\"single\",\"eighths\":8,\"color\":\"1F4E79\",\"space\":12}},\"fromText\":false,\"effect\":\"none\"}}}},",
                "{{\"paper\":{{\"width\":16838,\"height\":11906}},\"margins\":{{\"top\":720,\"bottom\":720,\"header\":360,\"footer\":360,\"left\":720,\"right\":720}},\"pageBorder\":null}}",
                "],",
                "\"blocks\":[",
                "{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"1구역\"}}],\"sectionBreak\":\"nextPage\"}},",
                "{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"2구역\"}}]}}",
                "]}}"
            ),
            target = target
        )
    };

    for target in ["docx", "odt"] {
        let saved = dispatch(&payload_for(target));
        let b64 = field(&saved, "convertedBase64")
            .and_then(StrictJsonValue::as_str)
            .expect("convertedBase64");
        let opened = dispatch(&format!(
            "{{\"action\":\"decode\",\"fileName\":\"sec.{target}\",\"sourceBase64\":\"{b64}\"}}"
        ));
        let setups = field(&opened, "sectionSetups")
            .and_then(StrictJsonValue::as_array)
            .expect("sectionSetups array");
        assert_eq!(setups.len(), 2, "{target} section count");
        let sec1_paper = field(&setups[1], "paper").expect("sec 1 paper");
        assert_eq!(
            field(sec1_paper, "width").and_then(StrictJsonValue::as_u64),
            Some(16_838)
        );
        assert_eq!(
            field(&setups[1], "pageBorder"),
            Some(&StrictJsonValue::Null),
            "{target} sec 1 pageBorder should be explicit null"
        );
    }

    // Hostile: margins leave no body in section 2 -> must fail closed
    let hostile = concat!(
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"bad\",",
        "\"sectionSetups\":[{},{\"paper\":{\"width\":2000,\"height\":2000},",
        "\"margins\":{\"top\":1000,\"bottom\":1000,\"header\":0,\"footer\":0,\"left\":1000,\"right\":1000}}],",
        "\"blocks\":[{\"type\":\"paragraph\",\"runs\":[{\"text\":\"x\"}]}]}"
    );
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", hostile).is_err());
}

#[test]
fn doc_native_chart_round_trips_through_docx_ipc_and_hostile_chart_fails_closed() {
    let payload = concat!(
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"차트문서\",",
        "\"blocks\":[",
        "{\"type\":\"paragraph\",\"runs\":[{\"text\":\"서론\"}]},",
        "{\"type\":\"chart\",\"chartType\":\"column\",\"title\":\"분기 실적\",\"legend\":\"bottom\",",
        "\"categories\":[\"1분기\",\"2분기\"],",
        "\"series\":[{\"name\":\"매출\",\"values\":[120,185]}],",
        "\"alt\":\"분기 실적 차트\"}",
        "]}"
    );
    let saved = dispatch(payload);
    let b64 = field(&saved, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("convertedBase64");
    let opened = dispatch(&format!(
        "{{\"action\":\"decode\",\"fileName\":\"chart.docx\",\"sourceBase64\":\"{b64}\"}}"
    ));
    let blocks = field(&opened, "blocks")
        .and_then(StrictJsonValue::as_array)
        .expect("blocks");
    let chart = blocks
        .iter()
        .find(|b| field(b, "type").and_then(StrictJsonValue::as_str) == Some("chart"))
        .expect("decoded chart block");
    assert_eq!(
        field(chart, "chartType").and_then(StrictJsonValue::as_str),
        Some("column")
    );
    assert_eq!(
        field(chart, "title").and_then(StrictJsonValue::as_str),
        Some("분기 실적")
    );
    assert_eq!(
        field(chart, "alt").and_then(StrictJsonValue::as_str),
        Some("분기 실적 차트")
    );

    // Hostile: empty categories -> fail closed
    let bad_chart = concat!(
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"bad\",",
        "\"blocks\":[{\"type\":\"chart\",\"chartType\":\"column\",\"title\":\"x\",",
        "\"categories\":[],\"series\":[{\"name\":\"s\",\"values\":[]}]}]}"
    );
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", bad_chart).is_err());
}

#[test]
fn xlsx_workbook_decodes_multi_sheet_recipients_for_mail_merge_ipc() {
    let encode_req = concat!(
        "{\"sourceFormat\":\"xlsx\",\"targetFormat\":\"xlsx\",\"title\":\"recipients\",",
        "\"sheets\":[",
        "{\"name\":\"고객\",\"cells\":[",
        "{\"ref\":\"A1\",\"raw\":\"이름\"},{\"ref\":\"B1\",\"raw\":\"부서\"},",
        "{\"ref\":\"A2\",\"raw\":\"김민수\"},{\"ref\":\"B2\",\"raw\":\"영업팀\"}]},",
        "{\"name\":\"VIP\",\"cells\":[",
        "{\"ref\":\"A1\",\"raw\":\"이름\"},{\"ref\":\"B1\",\"raw\":\"등급\"},",
        "{\"ref\":\"A2\",\"raw\":\"이서연\"},{\"ref\":\"B2\",\"raw\":\"골드\"}]}",
        "]}"
    );
    let saved = dispatch(encode_req);
    let b64 = field(&saved, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("xlsx base64");
    let decoded = dispatch(&format!(
        "{{\"action\":\"decode\",\"fileName\":\"recipients.xlsx\",\"sourceBase64\":\"{b64}\",\"maxRows\":502,\"maxCols\":64}}"
    ));
    assert_eq!(
        field(&decoded, "status").and_then(StrictJsonValue::as_str),
        Some("OK")
    );
    assert_eq!(
        field(&decoded, "module").and_then(StrictJsonValue::as_str),
        Some("SHEET")
    );
    let sheets = field(&decoded, "sheets")
        .and_then(StrictJsonValue::as_array)
        .expect("sheets");
    assert_eq!(sheets.len(), 2);
    assert_eq!(
        field(&sheets[0], "name").and_then(StrictJsonValue::as_str),
        Some("고객")
    );
    assert_eq!(
        field(&sheets[1], "name").and_then(StrictJsonValue::as_str),
        Some("VIP")
    );
}

#[test]
fn doc_chart_left_legend_and_section_default_gutter_override_round_trip_via_ipc() {
    let payload = concat!(
        "{\"sourceFormat\":\"docx\",\"targetFormat\":\"docx\",\"title\":\"회귀\",",
        "\"pageSetup\":{\"paper\":{\"width\":11906,\"height\":16838},",
        "\"margins\":{\"top\":1440,\"bottom\":1440,\"header\":720,\"footer\":720,\"left\":1440,\"right\":1440},",
        "\"binding\":{\"kind\":\"single\",\"gutter\":720}},",
        "\"sectionSetups\":[",
        "{\"binding\":{\"kind\":\"single\",\"gutter\":720}},",
        "{\"binding\":{\"kind\":\"single\",\"gutter\":0}}",
        "],",
        "\"blocks\":[",
        "{\"type\":\"paragraph\",\"runs\":[{\"text\":\"1구역\"}],\"sectionBreak\":\"nextPage\"},",
        "{\"type\":\"chart\",\"chartType\":\"combo\",\"title\":\"복합\",\"legend\":\"left\",",
        "\"categories\":[\"Q1, 2026\",\"Q2, 2026\"],",
        "\"series\":[{\"name\":\"매출: 국내\",\"values\":[10,20]},{\"name\":\"목표\",\"values\":[12,18]}]}",
        "]}"
    );
    let saved = dispatch(payload);
    let b64 = field(&saved, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("convertedBase64");
    let opened = dispatch(&format!(
        "{{\"action\":\"decode\",\"fileName\":\"reg.docx\",\"sourceBase64\":\"{b64}\"}}"
    ));
    let setups = field(&opened, "sectionSetups")
        .and_then(StrictJsonValue::as_array)
        .expect("sectionSetups");
    assert_eq!(setups.len(), 2);
    let b1 = field(&setups[1], "binding").expect("sec 1 explicit default binding");
    assert_eq!(
        field(b1, "gutter").and_then(StrictJsonValue::as_u64),
        Some(0)
    );

    let blocks = field(&opened, "blocks")
        .and_then(StrictJsonValue::as_array)
        .expect("blocks");
    let chart = blocks
        .iter()
        .find(|b| field(b, "type").and_then(StrictJsonValue::as_str) == Some("chart"))
        .expect("chart");
    assert_eq!(
        field(chart, "chartType").and_then(StrictJsonValue::as_str),
        Some("combo")
    );
    assert_eq!(
        field(chart, "legend").and_then(StrictJsonValue::as_str),
        Some("left")
    );
}

#[test]
fn xlsx_mail_merge_strict_grid_limits_reject_600_rows_and_65_cols_fail_closed() {
    // Build a 600-row xlsx workbook (exceeds 500 records / 502 maxRows)
    let mut cells_600 = String::from("[{\"ref\":\"A1\",\"raw\":\"이름\"}");
    for r in 2..=600 {
        cells_600.push_str(&format!(",{{\"ref\":\"A{r}\",\"raw\":\"수신자{r}\"}}"));
    }
    cells_600.push(']');
    let req_600 = format!(
        "{{\"sourceFormat\":\"xlsx\",\"targetFormat\":\"xlsx\",\"title\":\"big600\",\"sheets\":[{{\"name\":\"목록\",\"cells\":{cells_600}}}]}}"
    );
    let saved_600 = dispatch(&req_600);
    let b64_600 = field(&saved_600, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("b64_600");

    // Strict mode MUST reject fail-closed
    let strict_err = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(
            "{{\"action\":\"decode\",\"fileName\":\"big600.xlsx\",\"sourceBase64\":\"{b64_600}\",\"maxRows\":502,\"maxCols\":64,\"strictGridLimits\":true}}"
        ),
    );
    assert!(
        strict_err.is_err(),
        "600-row xlsx with strictGridLimits:true must fail closed"
    );

    // Non-strict mode still succeeds with the grid truncation warning
    let non_strict = dispatch(&format!(
        "{{\"action\":\"decode\",\"fileName\":\"big600.xlsx\",\"sourceBase64\":\"{b64_600}\",\"maxRows\":502,\"maxCols\":64}}"
    ));
    let warnings = field(&non_strict, "warnings")
        .and_then(StrictJsonValue::as_array)
        .expect("warnings");
    assert!(warnings.iter().any(|w| {
        w.as_str()
            .is_some_and(|s| s.contains("편집기 격자") && s.contains("가져오지 않았습니다"))
    }));

    // Build a 65-column xlsx workbook (column BM = index 64, exceeds maxCols: 64)
    let req_65 = concat!(
        "{\"sourceFormat\":\"xlsx\",\"targetFormat\":\"xlsx\",\"title\":\"wide65\",",
        "\"sheets\":[{\"name\":\"목록\",\"cells\":[",
        "{\"ref\":\"A1\",\"raw\":\"이름\"},{\"ref\":\"A2\",\"raw\":\"김민수\"},{\"ref\":\"BM1\",\"raw\":\"초과열\"}",
        "]}]}"
    );
    let saved_65 = dispatch(req_65);
    let b64_65 = field(&saved_65, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("b64_65");
    let strict_65_err = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(
            "{{\"action\":\"decode\",\"fileName\":\"wide65.xlsx\",\"sourceBase64\":\"{b64_65}\",\"maxRows\":502,\"maxCols\":64,\"strictGridLimits\":true}}"
        ),
    );
    assert!(
        strict_65_err.is_err(),
        "65-column xlsx with strictGridLimits:true must fail closed"
    );
}
