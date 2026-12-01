//! Sheet chart axis formatting & data-label IPC round-trip and hostile input tests (`PD-419`).

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

#[test]
fn sheet_chart_format_round_trips_through_xlsx_ipc() {
    let save_req = r#"{
        "sourceFormat":"xlsx",
        "targetFormat":"xlsx",
        "title":"차트서식",
        "sheets":[{
            "name":"Sheet1",
            "cells":[
                {"ref":"A1","raw":"월"},{"ref":"B1","raw":"매출"},
                {"ref":"A2","raw":"1월"},{"ref":"B2","raw":"100"},
                {"ref":"A3","raw":"2월"},{"ref":"B3","raw":"220"}
            ],
            "charts":[{
                "id":"c1",
                "chartType":"column",
                "title":"월별 매출",
                "dataRange":"A1:B3",
                "switchRowCol":false,
                "legend":"bottom",
                "xAxisTitle":"월",
                "yAxisTitle":"매출(만원)",
                "yMin":0,
                "yMax":300,
                "showGridlines":false,
                "showDataLabels":true,
                "showDataLabelCat":true,
                "showDataLabelPct":false,
                "anchor":{"fromCol":3,"fromRow":1,"toCol":9,"toRow":12,"left":240,"top":22,"width":420,"height":260}
            }]
        }]
    }"#;
    let saved_raw =
        EasyOfficeIpcRouter::dispatch("convert_document_format", save_req).expect("save xlsx");
    let saved = StrictJsonValue::parse(&saved_raw).unwrap();
    let b64 = StrictJsonValue::get_str(saved.as_object().unwrap(), "convertedBase64")
        .expect("convertedBase64");

    let open_req =
        format!("{{\"action\":\"decode\",\"fileName\":\"chart.xlsx\",\"sourceBase64\":\"{b64}\"}}");
    let opened_raw =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &open_req).expect("open xlsx");
    let opened = StrictJsonValue::parse(&opened_raw).unwrap();
    let sheets = StrictJsonValue::get_field(opened.as_object().unwrap(), "sheets")
        .unwrap()
        .as_array()
        .unwrap();
    let sheet_obj = sheets[0].as_object().unwrap();
    let charts = StrictJsonValue::get_field(sheet_obj, "charts")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(charts.len(), 1);
    let ch = charts[0].as_object().unwrap();
    assert_eq!(StrictJsonValue::get_str(ch, "xAxisTitle"), Some("월"));
    assert_eq!(
        StrictJsonValue::get_str(ch, "yAxisTitle"),
        Some("매출(만원)")
    );
    assert_eq!(
        StrictJsonValue::get_field(ch, "yMin").and_then(StrictJsonValue::as_u64),
        Some(0)
    );
    assert_eq!(
        StrictJsonValue::get_field(ch, "yMax").and_then(StrictJsonValue::as_u64),
        Some(300)
    );
    assert_eq!(
        StrictJsonValue::get_field(ch, "showGridlines").and_then(StrictJsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        StrictJsonValue::get_field(ch, "showDataLabels").and_then(StrictJsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        StrictJsonValue::get_field(ch, "showDataLabelCat").and_then(StrictJsonValue::as_bool),
        Some(true)
    );
}

#[test]
fn sheet_chart_format_rejects_inverted_bounds_and_oversize_titles() {
    let inverted = r#"{
        "sourceFormat":"xlsx","targetFormat":"xlsx","title":"bad",
        "sheets":[{"name":"S","cells":[{"ref":"A1","raw":"1"}],
        "charts":[{"id":"c1","chartType":"column","dataRange":"A1:A1","yMin":500,"yMax":100}]}]
    }"#;
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", inverted).is_err());

    let bad_type = r#"{
        "sourceFormat":"xlsx","targetFormat":"xlsx","title":"bad",
        "sheets":[{"name":"S","cells":[{"ref":"A1","raw":"1"}],
        "charts":[{"id":"c1","chartType":"column","dataRange":"A1:A1","showGridlines":"no"}]}]
    }"#;
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", bad_type).is_err());

    let huge = "가".repeat(200);
    let oversize = format!(
        r#"{{"sourceFormat":"xlsx","targetFormat":"xlsx","title":"bad",
        "sheets":[{{"name":"S","cells":[{{"ref":"A1","raw":"1"}}],
        "charts":[{{"id":"c1","chartType":"column","dataRange":"A1:A1","xAxisTitle":"{huge}"}}]}}]}}"#
    );
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", &oversize).is_err());
}
