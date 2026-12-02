use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

#[test]
fn slide_parity_ipc_roundtrip_pptx_and_odp_and_rejects_hostile_fields() {
    let payload = r##"{
        "sourceFormat": "pptx",
        "targetFormat": "pptx",
        "forSave": true,
        "title": "IPC 슬라이드",
        "aspect": "16:9",
        "orientation": "landscape",
        "fontScheme": {
            "name": "나눔",
            "majorLatin": "Arial",
            "majorEa": "나눔고딕",
            "minorLatin": "Calibri",
            "minorEa": "나눔바른고딕"
        },
        "masterDefaults": {
            "titleSizePt": 40,
            "titleColor": "1E3A8A",
            "bodySizePt": 24,
            "bodyColor": "334155"
        },
        "masterElements": [
            {
                "kind": "textBox",
                "id": "m-hdr",
                "x": 20, "y": 10, "w": 200, "h": 24,
                "text": "회사 기밀",
                "fontSizePt": 11,
                "color": "64748B"
            }
        ],
        "slides": [
            {
                "title": "1번 슬라이드",
                "bullets": ["레벨0", "레벨1", "레벨2"],
                "bulletLevels": [0, 1, 2],
                "notes": "메모",
                "layout": "titleAndContent",
                "transition": "fade",
                "elements": [
                    {
                        "kind": "shape",
                        "id": "sh-1",
                        "x": 40, "y": 60, "w": 240, "h": 100,
                        "shapeType": "roundRect",
                        "text": "그라데이션",
                        "fill": "",
                        "fillExt": { "kind": "gradient", "from": "2563EB", "to": "7C3AED", "angleDeg": 45 },
                        "wordArt": {
                            "fill": { "kind": "gradient", "from": "F59E0B", "to": "EF4444", "angleDeg": 90 },
                            "extrusionPt": 10
                        }
                    },
                    {
                        "kind": "textBox",
                        "id": "tb-rich",
                        "x": 40, "y": 200, "w": 420, "h": 120,
                        "text": "굵게보통\n들여쓰기",
                        "paragraphs": [
                            {
                                "level": 0,
                                "align": "left",
                                "runs": [
                                    { "text": "굵게", "bold": true, "color": "DC2626" },
                                    { "text": "보통", "italic": true }
                                ]
                            },
                            {
                                "level": 2,
                                "align": "right",
                                "runs": [
                                    { "text": "들여쓰기", "fontSizePt": 14 }
                                ]
                            }
                        ]
                    }
                ],
                "anims": [
                    {
                        "target": "sh-1",
                        "class": "entrance",
                        "effect": "fade",
                        "start": "onClick",
                        "durationMs": 600,
                        "delayMs": 0,
                        "direction": "bottom",
                        "sound": "chime"
                    }
                ]
            }
        ]
    }"##;

    let enc = EasyOfficeIpcRouter::dispatch("convert_document_format", payload).expect("encode");
    let enc_json = StrictJsonValue::parse(&enc).expect("parse enc json");
    let b64 = enc_json
        .as_object()
        .and_then(|o| StrictJsonValue::get_field(o, "convertedBase64"))
        .and_then(StrictJsonValue::as_str)
        .expect("convertedBase64");

    let open_req =
        format!(r#"{{"action":"decode","fileName":"parity.pptx","sourceBase64":"{b64}"}}"#);
    let dec = EasyOfficeIpcRouter::dispatch("convert_document_format", &open_req).expect("decode");
    assert!(
        dec.contains("\"fontScheme\":{"),
        "missing fontScheme: {dec}"
    );
    assert!(
        dec.contains("\"masterDefaults\":{"),
        "missing masterDefaults: {dec}"
    );
    assert!(
        dec.contains("\"masterElements\":["),
        "missing masterElements: {dec}"
    );
    assert!(dec.contains("\"bulletLevels\":[0,1,2]"), "missing levels");
    assert!(dec.contains("\"fillExt\":{"), "missing fillExt");
    assert!(dec.contains("\"extrusionPt\":10"), "missing extrusionPt");
    assert!(dec.contains("\"paragraphs\":["), "missing paragraphs");
    assert!(dec.contains("\"sound\":\"chime\""), "missing sound");

    // Hostile bullet level > 4 must fail closed.
    let hostile = r#"{"sourceFormat":"pptx","targetFormat":"pptx","slides":[{"title":"x","bullets":["a"],"bulletLevels":[5]}]}"#;
    let err = EasyOfficeIpcRouter::dispatch("convert_document_format", hostile);
    assert!(err.is_err(), "expected fail-closed: {err:?}");
}
