use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::base64_codec;

fn tiny_png_base64() -> String {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let push_chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = easyoffice_formats::IeeeCrc32::update(
            easyoffice_formats::IeeeCrc32::checksum(kind),
            data,
        );
        out.extend_from_slice(&crc.to_be_bytes());
    };
    push_chunk(
        &mut bytes,
        b"IHDR",
        &[0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0],
    );
    push_chunk(
        &mut bytes,
        b"IDAT",
        &[0x78, 0x9c, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01],
    );
    push_chunk(&mut bytes, b"IEND", &[]);
    base64_codec::encode(&bytes)
}

#[test]
fn ipc_save_and_open_roundtrips_doc_theme_protection_and_image_arrange() {
    let png_b64 = tiny_png_base64();
    let save_payload = format!(
        concat!(
            "{{\"targetFormat\":\"docx\",\"title\":\"디자인테스트\",",
            "\"docTheme\":{{\"name\":\"패싯\",\"colors\":[\"000000\",\"FFFFFF\",\"2C3C43\",\"EBEBEB\",\"90C226\",\"54A021\",\"E6B91E\",\"E76618\",\"C42F1A\",\"918655\",\"99CA3C\",\"B9D181\"],\"majorFont\":\"Noto Sans KR\",\"minorFont\":\"맑은 고딕\",\"styleSet\":\"modern\",\"paraSpacing\":\"open\",\"effect\":\"moderate\"}},",
            "\"docProtection\":{{\"edit\":\"trackedChanges\",\"enforcement\":true}},",
            "\"blocks\":[",
            "{{\"type\":\"paragraph\",\"runs\":[{{\"text\":\"머리 문단\"}}]}},",
            "{{\"type\":\"image\",\"format\":\"png\",\"base64\":\"{b64}\",\"alt\":\"배지\",\"wrap\":\"front\",\"maskShape\":\"hexagon\",\"zIndex\":5,\"locked\":true,\"hidden\":true,\"groupId\":3}}",
            "]}}"
        ),
        b64 = png_b64
    );

    let saved =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &save_payload).expect("save docx");
    let root = easyoffice_formats::StrictJsonValue::parse(&saved).expect("parse save json");
    let entries = root.as_object().expect("save obj");
    let docx_b64 = easyoffice_formats::StrictJsonValue::get_str(entries, "convertedBase64")
        .expect("convertedBase64");

    let open_payload = format!(
        "{{\"action\":\"decode\",\"fileName\":\"stage4.docx\",\"sourceBase64\":\"{docx_b64}\"}}"
    );
    let opened = EasyOfficeIpcRouter::dispatch("convert_document_format", &open_payload)
        .expect("decode docx");
    assert!(
        opened.contains("\"docTheme\":{\"name\":\"패싯\""),
        "{opened}"
    );
    assert!(opened.contains("\"90C226\""), "{opened}");
    assert!(
        opened.contains("\"docProtection\":{\"edit\":\"trackedChanges\",\"enforcement\":true}"),
        "{opened}"
    );
    assert!(opened.contains("\"maskShape\":\"hexagon\""), "{opened}");
    assert!(opened.contains("\"zIndex\":5"), "{opened}");
    assert!(opened.contains("\"locked\":true"), "{opened}");
    assert!(opened.contains("\"hidden\":true"), "{opened}");
    assert!(opened.contains("\"groupId\":3"), "{opened}");
}

#[test]
fn ipc_rejects_hostile_doc_theme_protection_and_image_arrange() {
    let png_b64 = tiny_png_base64();
    let bad_cases = [
        format!(
            "{{\"targetFormat\":\"docx\",\"blocks\":[{{\"type\":\"image\",\"format\":\"png\",\"base64\":\"{png_b64}\",\"maskShape\":\"evilShape\"}}]}}"
        ),
        format!(
            "{{\"targetFormat\":\"docx\",\"blocks\":[{{\"type\":\"image\",\"format\":\"png\",\"base64\":\"{png_b64}\",\"zIndex\":99999}}]}}"
        ),
        format!(
            "{{\"targetFormat\":\"docx\",\"blocks\":[{{\"type\":\"image\",\"format\":\"png\",\"base64\":\"{png_b64}\",\"groupId\":999}}]}}"
        ),
        "{\"targetFormat\":\"docx\",\"docTheme\":{\"name\":\"Bad\",\"colors\":[\"000000\"],\"majorFont\":\"A\",\"minorFont\":\"B\"},\"blocks\":[]}".to_string(),
        "{\"targetFormat\":\"docx\",\"docProtection\":{\"edit\":\"adminOnly\",\"enforcement\":true},\"blocks\":[]}".to_string(),
    ];
    for case in bad_cases {
        let res = EasyOfficeIpcRouter::dispatch("convert_document_format", &case);
        assert!(
            res.is_err(),
            "expected rejection for hostile payload: {case}"
        );
    }
}
