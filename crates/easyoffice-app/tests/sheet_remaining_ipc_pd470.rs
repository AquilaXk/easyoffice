use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

const TINY_PNG_B64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

fn parse(json: &str) -> StrictJsonValue {
    StrictJsonValue::parse(json).expect("valid json")
}

fn dispatch(cmd: &str, payload: &str) -> String {
    EasyOfficeIpcRouter::dispatch_for_owner(cmd, payload, "pd470-test").expect("ipc dispatch ok")
}

#[test]
fn sheet_save_and_open_round_trips_view_mode_background_pivot_chart_equation_and_theme() {
    let omml = r#"<m:oMath><m:r><m:t>x</m:t></m:r><m:r><m:t>+</m:t></m:r><m:r><m:t>1</m:t></m:r></m:oMath>"#;
    let payload = format!(
        r#"{{
            "sourceFormat": "xlsx",
            "targetFormat": "xlsx",
            "forSave": true,
            "title": "pd470",
            "workbookTheme": ["ffffff","000000","ebebeb","2c3c43","90c226","54a021","e6b91e","e76618","c42f1a","918655","99ca3c","b9d181"],
            "defaultFont": {{"name":"나눔고딕","size":11}},
            "sheets": [{{
                "name": "Sheet1",
                "cells": [
                    {{"ref":"A1","raw":"항목"}},{{"ref":"B1","raw":"값"}},
                    {{"ref":"A2","raw":"A"}},{{"ref":"B2","raw":"10"}},
                    {{"ref":"A3","raw":"B"}},{{"ref":"B3","raw":"20"}}
                ],
                "view": {{"mode":"pageLayout"}},
                "background": {{"mime":"image/png","data":"{TINY_PNG_B64}"}},
                "charts": [{{
                    "id": "chart-1",
                    "chartType": "column",
                    "title": "피벗 차트",
                    "dataRange": "A1:B3",
                    "pivotSource": "Sheet1!PivotTable1",
                    "anchor": {{"fromCol":3,"fromRow":1,"toCol":8,"toRow":10,"left":216,"top":22,"width":360,"height":200}}
                }}],
                "shapes": [{{
                    "id": "shape-eq-1",
                    "name": "수식 1",
                    "kind": "textBox",
                    "text": "x+1",
                    "mathOmml": "{omml}",
                    "anchor": {{"fromCol":3,"fromRow":12,"toCol":6,"toRow":15,"leftPx":216,"topPx":264,"widthPx":200,"heightPx":66}}
                }}]
            }}]
        }}"#,
        omml = omml.replace('"', "\\\"")
    );

    let encoded = parse(&dispatch("convert_document_format", &payload));
    let enc_obj = encoded.as_object().unwrap();
    let b64 = StrictJsonValue::get_field(enc_obj, "convertedBase64")
        .and_then(StrictJsonValue::as_str)
        .expect("xlsx base64");

    let decoded = parse(&dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"pd470.xlsx","sourceBase64":"{b64}"}}"#),
    ));
    let dec_obj = decoded.as_object().unwrap();
    let theme = StrictJsonValue::get_field(dec_obj, "workbookTheme")
        .and_then(StrictJsonValue::as_array)
        .expect("workbookTheme kept");
    assert_eq!(theme[4].as_str(), Some("90c226"));

    let sheets = StrictJsonValue::get_field(dec_obj, "sheets")
        .and_then(StrictJsonValue::as_array)
        .unwrap();
    let s0 = sheets[0].as_object().unwrap();
    let view = StrictJsonValue::get_field(s0, "view")
        .and_then(StrictJsonValue::as_object)
        .unwrap();
    assert_eq!(
        StrictJsonValue::get_field(view, "mode").and_then(StrictJsonValue::as_str),
        Some("pageLayout")
    );
    let bg = StrictJsonValue::get_field(s0, "background")
        .and_then(StrictJsonValue::as_object)
        .expect("background kept");
    assert_eq!(
        StrictJsonValue::get_field(bg, "mime").and_then(StrictJsonValue::as_str),
        Some("image/png")
    );
    let charts = StrictJsonValue::get_field(s0, "charts")
        .and_then(StrictJsonValue::as_array)
        .unwrap();
    assert_eq!(
        StrictJsonValue::get_field(charts[0].as_object().unwrap(), "pivotSource")
            .and_then(StrictJsonValue::as_str),
        Some("Sheet1!PivotTable1")
    );
    let shapes = StrictJsonValue::get_field(s0, "shapes")
        .and_then(StrictJsonValue::as_array)
        .unwrap();
    assert!(
        StrictJsonValue::get_field(shapes[0].as_object().unwrap(), "mathOmml")
            .and_then(StrictJsonValue::as_str)
            .is_some_and(|s| s.contains("<m:oMath"))
    );

    // ODS save emits explicit save-loss warnings for XLSX-only items while preserving pageLayout view
    let ods_payload = payload.replace("\"targetFormat\": \"xlsx\"", "\"targetFormat\": \"ods\"");
    let ods_enc = parse(&dispatch("convert_document_format", &ods_payload));
    let ods_obj = ods_enc.as_object().unwrap();
    let warnings = StrictJsonValue::get_field(ods_obj, "warnings")
        .and_then(StrictJsonValue::as_array)
        .expect("ods warnings");
    let joined: String = warnings
        .iter()
        .filter_map(StrictJsonValue::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("배경 그림"), "warnings={joined}");
    assert!(joined.contains("수식 서식"), "warnings={joined}");
    assert!(joined.contains("테마 색"), "warnings={joined}");
}

#[test]
fn data_analysis_ipc_runs_and_rejects_hostile_inputs() {
    let open = parse(&dispatch(
        "evaluate_sheet",
        r#"{"sessionAction":"open","sheets":["Sheet1"]}"#,
    ));
    let sid = StrictJsonValue::get_field(open.as_object().unwrap(), "session")
        .and_then(StrictJsonValue::as_str)
        .expect("session id")
        .to_string();

    let _ = dispatch(
        "evaluate_sheet",
        &format!(
            r#"{{
                "sessionAction":"apply",
                "session":"{sid}",
                "recalc":true,
                "changes":[
                    {{"sheet":"Sheet1","cell":"A1","value":"점수"}},
                    {{"sheet":"Sheet1","cell":"A2","value":"10"}},
                    {{"sheet":"Sheet1","cell":"A3","value":"20"}},
                    {{"sheet":"Sheet1","cell":"A4","value":"30"}},
                    {{"sheet":"Sheet1","cell":"A5","value":"40"}},
                    {{"sheet":"Sheet1","cell":"B1","value":"비교"}},
                    {{"sheet":"Sheet1","cell":"B2","value":"12"}},
                    {{"sheet":"Sheet1","cell":"B3","value":"24"}},
                    {{"sheet":"Sheet1","cell":"B4","value":"35"}},
                    {{"sheet":"Sheet1","cell":"B5","value":"45"}}
                ]
            }}"#
        ),
    );

    let res = parse(&dispatch(
        "evaluate_sheet",
        &format!(
            r#"{{
                "sessionAction": "whatIf",
                "session": "{sid}",
                "sheet": "Sheet1",
                "job": "da-1",
                "op": "dataAnalysis",
                "tool": "descriptive",
                "inputRange": "A1:A5",
                "labels": true,
                "confidencePct": 95
            }}"#
        ),
    ));
    let obj = res.as_object().unwrap();
    assert_eq!(
        StrictJsonValue::get_field(obj, "title").and_then(StrictJsonValue::as_str),
        Some("기술 통계법")
    );
    let rows = StrictJsonValue::get_field(obj, "rows")
        .and_then(StrictJsonValue::as_array)
        .unwrap();
    assert!(rows.len() >= 14);

    // Invalid tool fails closed
    let bad = EasyOfficeIpcRouter::dispatch_for_owner(
        "evaluate_sheet",
        &format!(
            r#"{{
                "sessionAction": "whatIf",
                "session": "{sid}",
                "sheet": "Sheet1",
                "job": "da-bad",
                "op": "dataAnalysis",
                "tool": "unknownTool",
                "inputRange": "A1:A5"
            }}"#
        ),
        "pd470-test",
    );
    assert!(bad.is_err());

    // Explicit null numeric parameters fail closed instead of falling back to defaults
    for (tool, range1, range2, field) in [
        ("anovaSingle", "A1:B5", "", "alpha"),
        ("descriptive", "A1:A5", "", "confidencePct"),
        ("movingAverage", "A1:A5", "", "interval"),
        ("exponentialSmoothing", "A1:A5", "", "damping"),
        ("tTestPaired", "A1:A5", "B1:B5", "hypothesizedMeanDiff"),
    ] {
        let r2_part = if range2.is_empty() {
            String::new()
        } else {
            format!(r#""inputRange2": "{range2}","#)
        };
        let null_param = EasyOfficeIpcRouter::dispatch_for_owner(
            "evaluate_sheet",
            &format!(
                r#"{{
                    "sessionAction": "whatIf",
                    "session": "{sid}",
                    "sheet": "Sheet1",
                    "job": "da-null-{field}",
                    "op": "dataAnalysis",
                    "tool": "{tool}",
                    "inputRange": "{range1}",
                    {r2_part}
                    "labels": true,
                    "{field}": null
                }}"#
            ),
            "pd470-test",
        );
        assert!(
            null_param.is_err(),
            "explicit null {field} for {tool} must fail closed"
        );
    }

    let _ = dispatch(
        "evaluate_sheet",
        &format!(r#"{{"sessionAction":"close","session":"{sid}"}}"#),
    );
}
