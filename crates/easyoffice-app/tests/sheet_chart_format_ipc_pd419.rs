//! Sheet chart axis formatting & data-label IPC round-trip and hostile input tests (`PD-419`).

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::{inflate_zlib, StrictJsonValue};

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

#[test]
fn sheet_chart_format_rejects_overflowing_axis_span_and_guards_single_bound_pdf() {
    let overflow_ipc = r#"{
        "sourceFormat":"xlsx","targetFormat":"xlsx","title":"bad",
        "sheets":[{"name":"S","cells":[{"ref":"A1","raw":"1"},{"ref":"B1","raw":"2"}],
        "charts":[{"id":"c1","chartType":"column","dataRange":"A1:B1","yMin":-1e308,"yMax":1e308}]}]
    }"#;
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", overflow_ipc).is_err(),
        "IPC must reject yMin=-1e308/yMax=1e308 whose span overflows f64"
    );

    let max_overflow_ipc = r#"{
        "sourceFormat":"xlsx","targetFormat":"pdf","title":"bad",
        "sheets":[{"name":"S","cells":[{"ref":"A1","raw":"1"},{"ref":"B1","raw":"2"}],
        "charts":[{"id":"c1","chartType":"line","dataRange":"A1:B1","yMin":-1.7976931348623157e308,"yMax":1.7976931348623157e308}]}]
    }"#;
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", max_overflow_ipc).is_err(),
        "IPC PDF export must reject f64::MAX overflowing axis span"
    );

    // Single bound yMin=-1e308 paired with extreme cell value 1e308 is valid on input
    // and must render a PDF with zero NaN/inf tokens in every content stream.
    let single_bound_pdf_req = r#"{
        "sourceFormat":"xlsx","targetFormat":"pdf","title":"단일경계",
        "sheets":[{"name":"Sheet1",
        "cells":[
            {"ref":"A1","raw":"항목"},{"ref":"B1","raw":"값"},
            {"ref":"A2","raw":"A"},{"ref":"B2","raw":"1e308"},
            {"ref":"A3","raw":"B"},{"ref":"B3","raw":"5e307"}
        ],
        "charts":[{
            "id":"c1","chartType":"column","title":"단일경계","dataRange":"A1:B3",
            "yMin":-1e308,"showGridlines":true,"showDataLabels":true,
            "anchor":{"fromCol":0,"fromRow":4,"toCol":6,"toRow":15,"left":10,"top":100,"width":360,"height":220}
        }]}]
    }"#;
    let resp_raw = EasyOfficeIpcRouter::dispatch("convert_document_format", single_bound_pdf_req)
        .expect("single-bound extreme PDF export");
    let resp = StrictJsonValue::parse(&resp_raw).unwrap();
    let b64 = StrictJsonValue::get_str(resp.as_object().unwrap(), "convertedBase64")
        .expect("convertedBase64");
    let pdf = EasyOfficeIpcRouter::decode_base64(b64).expect("decode pdf base64");
    assert!(pdf.starts_with(b"%PDF-"));

    let mut checked = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = pdf[pos..].windows(6).position(|w| w == b"stream") {
        let mut start = pos + rel + 6;
        if pdf.get(start) == Some(&b'\r') {
            start += 1;
        }
        if pdf.get(start) == Some(&b'\n') {
            start += 1;
        } else {
            pos = start;
            continue;
        }
        let Some(end_rel) = pdf[start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let mut end = start + end_rel;
        while end > start && matches!(pdf[end - 1], b'\n' | b'\r') {
            end -= 1;
        }
        let decoded = inflate_zlib(&pdf[start..end], 4 * 1024 * 1024)
            .unwrap_or_else(|_| pdf[start..end].to_vec());
        let text = String::from_utf8_lossy(&decoded);
        checked += 1;
        for tok in text.split(|c: char| {
            c.is_ascii_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '/')
        }) {
            let lower = tok.to_ascii_lowercase();
            assert!(
                !matches!(
                    lower.as_str(),
                    "nan"
                        | "-nan"
                        | "+nan"
                        | "inf"
                        | "-inf"
                        | "+inf"
                        | "infinity"
                        | "-infinity"
                        | "+infinity"
                ),
                "non-finite token `{tok}` found in IPC PDF stream:\n{text}"
            );
        }
        pos = start + end_rel + 9;
    }
    assert!(checked > 0, "expected PDF content streams");
}
