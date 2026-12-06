use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

#[test]
fn sheet_shapes_roundtrip_via_ipc_save_decode_structure_and_ods_warning() {
    let payload = r##"{
        "sourceFormat": "xlsx",
        "targetFormat": "xlsx",
        "forSave": true,
        "title": "shapes",
        "sheets": [{
            "name": "Sheet1",
            "cells": [{"ref": "A1", "raw": "항목"}],
            "shapes": [
                {
                    "id": "shape-1",
                    "name": "도형 1",
                    "kind": "diamond",
                    "text": "승인",
                    "fill": "#FEF3C7",
                    "stroke": "#D97706",
                    "strokeWidthPt": 2,
                    "textColor": "#92400E",
                    "fontSizePt": 12,
                    "bold": true,
                    "italic": false,
                    "anchor": {"fromCol": 2, "fromRow": 3, "toCol": 4, "toRow": 6, "leftPx": 144, "topPx": 66, "widthPx": 144, "heightPx": 66}
                },
                {
                    "id": "shape-2",
                    "name": "텍스트 상자 2",
                    "kind": "textBox",
                    "text": "설명 주석",
                    "fill": "none",
                    "stroke": "none",
                    "strokeWidthPt": 0,
                    "textColor": "#111827",
                    "fontSizePt": 10,
                    "anchor": {"fromCol": 0, "fromRow": 1, "toCol": 2, "toRow": 3, "leftPx": 0, "topPx": 22, "widthPx": 144, "heightPx": 44}
                }
            ]
        }]
    }"##;
    let saved =
        EasyOfficeIpcRouter::dispatch("convert_document_format", payload).expect("save xlsx");
    let saved_json = StrictJsonValue::parse(&saved).expect("parse saved");
    let b64 = saved_json
        .as_object()
        .and_then(|o| StrictJsonValue::get_field(o, "convertedBase64"))
        .and_then(StrictJsonValue::as_str)
        .expect("b64");

    let decoded = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"shapes.xlsx","sourceBase64":"{b64}"}}"#),
    )
    .expect("decode xlsx");
    assert!(decoded.contains(r#""kind":"diamond""#), "{decoded}");
    assert!(decoded.contains(r#""text":"승인""#), "{decoded}");
    assert!(decoded.contains(r##""fill":"#FEF3C7""##), "{decoded}");
    assert!(decoded.contains(r#""kind":"textBox""#), "{decoded}");
    assert!(decoded.contains(r#""fill":"none""#), "{decoded}");

    // ODS save now roundtrips `<table:shapes>` without emitting a shape-loss warning (PD-468)
    let ods_payload = payload.replace(r#""targetFormat": "xlsx""#, r#""targetFormat": "ods""#);
    let ods_res =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &ods_payload).expect("save ods");
    assert!(
        !ods_res.contains("도형 2개는 ODS에 저장하지 않았습니다"),
        "{ods_res}"
    );
    let ods_json = StrictJsonValue::parse(&ods_res).expect("parse ods saved");
    let ods_b64 = ods_json
        .as_object()
        .and_then(|o| StrictJsonValue::get_field(o, "convertedBase64"))
        .and_then(StrictJsonValue::as_str)
        .expect("ods b64");
    let ods_decoded = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"shapes.ods","sourceBase64":"{ods_b64}"}}"#),
    )
    .expect("decode ods");
    assert!(ods_decoded.contains(r#""kind":"diamond""#), "{ods_decoded}");
    assert!(ods_decoded.contains(r#""text":"승인""#), "{ods_decoded}");
    assert!(ods_decoded.contains(r#""kind":"textBox""#), "{ods_decoded}");

    // XLS save still emits structured loss warning for shapes
    let xls_payload = payload.replace(r#""targetFormat": "xlsx""#, r#""targetFormat": "xls""#);
    let xls_res =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &xls_payload).expect("save xls");
    assert!(
        xls_res.contains("도형 2개는 XLS에 저장하지 않았습니다"),
        "{xls_res}"
    );

    // Hostile unknown shape kind fails closed
    let bad = payload.replace(r#""kind": "diamond""#, r#""kind": "malicious""#);
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", &bad).is_err());

    // Hostile whitespace-only shape id fails closed
    let bad_ws_id = payload.replace(r#""id": "shape-1""#, r#""id": "   ""#);
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", &bad_ws_id).is_err(),
        "whitespace-only shape id must fail closed"
    );

    // Hostile empty or oversized identity transform key fails closed
    let bad_empty_tf = payload.replace(
        r#""shapes": ["#,
        r#""objectArrange": {"transforms": {"": {"rot": 0, "flipH": false, "flipV": false}}}, "shapes": ["#,
    );
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", &bad_empty_tf).is_err(),
        "empty transform key must fail closed even for identity transform"
    );

    // Structure row insert shifts shape anchor down by 2 rows
    let open = EasyOfficeIpcRouter::dispatch(
        "evaluate_sheet",
        r#"{"sessionAction":"open","sheets":["Sheet1"]}"#,
    )
    .expect("open session");
    let open_json = StrictJsonValue::parse(&open).unwrap();
    let sid = open_json
        .as_object()
        .and_then(|o| StrictJsonValue::get_field(o, "session"))
        .and_then(StrictJsonValue::as_str)
        .unwrap();
    let moved = EasyOfficeIpcRouter::dispatch(
        "evaluate_sheet",
        &format!(
            r#"{{"sessionAction":"structure","session":"{sid}","sheet":"Sheet1","axis":"row","op":"insert","at":2,"count":2,"shapes":[{{"id":"shape-1","kind":"rect","text":"A","anchor":{{"fromCol":1,"fromRow":3,"toCol":3,"toRow":6,"leftPx":72,"topPx":66,"widthPx":144,"heightPx":66}}}}]}}"#
        ),
    )
    .expect("structure shift");
    assert!(moved.contains(r#""fromRow":5"#), "{moved}");
    assert!(moved.contains(r#""toRow":8"#), "{moved}");
}
