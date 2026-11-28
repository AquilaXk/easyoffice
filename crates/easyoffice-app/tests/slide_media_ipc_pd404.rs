//! PD-404: the `media` table and a picture's `mediaRef` cross the structured save wire and come back from PPTX and ODP; a clip
//! that is not an allowed format, is over a limit or hangs on anything but a picture refuses the save.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::{base64_codec, StrictJsonValue, MAX_MEDIA_CLIP_BYTES};

const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn mp4(len: usize) -> Vec<u8> {
    let mut b = vec![0, 0, 0, 20];
    b.extend_from_slice(b"ftypisom");
    b.resize(len.max(20), 5);
    b
}

fn field<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a StrictJsonValue {
    StrictJsonValue::get_field(obj, key).unwrap_or_else(|| panic!("missing JSON field '{key}'"))
}

fn save_req(target: &str, media: &str, element: &str) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"{target}","title":"미디어","aspect":"16:9",{media}"slides":[{{"title":"","bullets":[],"notes":"","layout":"blank","transition":"none","elements":[{{"id":"p1","x":40,"y":60,"w":200,"h":100,{element}}}]}}]}}"#
    )
}

fn picture(extra: &str) -> String {
    format!(r#""kind":"image","mime":"image/png","data":"{PNG_B64}","alt":"영상"{extra}"#)
}

fn table(ext: &str, bytes: &[u8]) -> String {
    format!(
        r#""media":[{{"id":"med-1","ext":"{ext}","dataBase64":"{}"}}],"#,
        base64_codec::encode(bytes)
    )
}

fn decoded(target: &str, req: &str) -> Vec<(String, StrictJsonValue)> {
    let save = EasyOfficeIpcRouter::dispatch("convert_document_format", req).unwrap();
    let parsed = StrictJsonValue::parse(&save).unwrap();
    let b64 = field(parsed.as_object().unwrap(), "convertedBase64")
        .as_str()
        .unwrap()
        .to_string();
    let dec = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"m.{target}","sourceBase64":"{b64}"}}"#),
    )
    .unwrap();
    StrictJsonValue::parse(&dec)
        .unwrap()
        .as_object()
        .unwrap()
        .to_vec()
}

fn first_element(deck: &[(String, StrictJsonValue)]) -> Vec<(String, StrictJsonValue)> {
    let slides = field(deck, "slides").as_array().unwrap();
    let els = field(slides[0].as_object().unwrap(), "elements")
        .as_array()
        .unwrap();
    els[0].as_object().unwrap().to_vec()
}

fn str_of<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a str {
    field(obj, key).as_str().unwrap()
}

#[test]
fn a_clip_round_trips_through_pptx_and_odp_with_its_bytes() {
    let clip = mp4(300);
    for target in ["pptx", "odp"] {
        let req = save_req(
            target,
            &table("mp4", &clip),
            &picture(r#","mediaRef":"med-1""#),
        );
        let deck = decoded(target, &req);
        let el = first_element(&deck);
        assert_eq!(str_of(&el, "mediaRef"), "med-1", "{target}");
        let media = field(&deck, "media").as_array().unwrap();
        let entry = media[0].as_object().unwrap();
        assert_eq!(str_of(entry, "ext"), "mp4");
        assert_eq!(str_of(entry, "mime"), "video/mp4");
        assert_eq!(str_of(entry, "kind"), "video");
        assert_eq!(
            base64_codec::decode(str_of(entry, "dataBase64")).unwrap(),
            clip,
            "{target}"
        );
    }
}

#[test]
fn a_deck_without_a_clip_has_no_media_table() {
    let deck = decoded("pptx", &save_req("pptx", "", &picture("")));
    assert!(StrictJsonValue::get_field(&deck, "media").is_none());
    assert!(StrictJsonValue::get_field(&first_element(&deck), "mediaRef").is_none());
}

fn refused(req: &str, why: &str) {
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", req).is_err(),
        "{why} must refuse the save"
    );
}

#[test]
fn a_hostile_media_table_or_ref_refuses_the_save() {
    let clip = mp4(300);
    let on_picture = picture(r#","mediaRef":"med-1""#);
    refused(
        &save_req("pptx", &table("exe", &clip), &on_picture),
        "an exe",
    );
    refused(
        &save_req("pptx", &table("html", &clip), &on_picture),
        "html",
    );
    refused(
        &save_req(
            "pptx",
            &table("mp4", b"<html><script>1</script></html>"),
            &on_picture,
        ),
        "script bytes named mp4",
    );
    refused(
        &save_req("pptx", &table("wav", &clip), &on_picture),
        "mp4 bytes named wav",
    );
    refused(
        &save_req(
            "pptx",
            &table("mp4", &mp4(MAX_MEDIA_CLIP_BYTES + 1)),
            &on_picture,
        ),
        "one clip past the limit",
    );
    refused(
        &save_req(
            "pptx",
            &table("mp4", &clip),
            &picture(r#","mediaRef":"nope""#),
        ),
        "a ref the table lacks",
    );
    refused(
        &save_req(
            "pptx",
            &table("mp4", &clip),
            r#""kind":"textbox","text":"글","fontSizePt":18,"bold":false,"italic":false,"underline":false,"align":"left","color":"1F2937","fill":"","role":null,"mediaRef":"med-1""#,
        ),
        "a clip on a text box",
    );
    let dup = format!(
        r#""media":[{{"id":"med-1","ext":"mp4","dataBase64":"{b}"}},{{"id":"med-1","ext":"mp4","dataBase64":"{b}"}}],"#,
        b = base64_codec::encode(&clip)
    );
    refused(&save_req("pptx", &dup, &on_picture), "a duplicate id");
    refused(
        &save_req(
            "pptx",
            r#""media":[{"id":"med-1","ext":"mp4","dataBase64":"@@@@"}],"#,
            &on_picture,
        ),
        "base64 that does not decode",
    );
    // Two clips that each fit but together pass the 10 MiB deck total (and still fit one request).
    let big = base64_codec::encode(&mp4(11 * 1024 * 1024 / 2));
    let two = format!(
        r#""media":[{{"id":"a","ext":"mp4","dataBase64":"{big}"}},{{"id":"b","ext":"mp4","dataBase64":"{big}"}}],"#
    );
    refused(
        &save_req("pptx", &two, &on_picture),
        "a deck total past the limit",
    );
}

/// The `inspect` request of the layout lint and the Copilot check: the deck payload the page builds, with `"action":"inspect"`.
fn inspect_req(media: &str, element: &str) -> String {
    save_req("pptx", media, element).replacen(
        r#""sourceFormat":"pptx","targetFormat":"pptx""#,
        r#""action":"inspect","sourceFormat":"pptx""#,
        1,
    )
}

#[test]
fn a_deck_with_media_is_inspected_by_the_lint_and_the_copilot_check() {
    // What the page sends them: the picture alone, with no `mediaRef` (the table is for saves).
    let plain =
        EasyOfficeIpcRouter::dispatch("convert_document_format", &inspect_req("", &picture("")))
            .expect("the poster picture is inspected");
    assert!(plain.contains("layoutLint"), "{plain}");
    // A request that carries the table and the reference is inspected as well.
    let with_table = inspect_req(&table("mp4", &mp4(300)), &picture(r#","mediaRef":"med-1""#));
    let full = EasyOfficeIpcRouter::dispatch("convert_document_format", &with_table)
        .expect("a deck with its media table is inspected");
    assert!(full.contains("layoutLint"), "{full}");
    // A reference without its table is a malformed request, which is why the page does not send one.
    let dangling = inspect_req("", &picture(r#","mediaRef":"med-1""#));
    assert!(EasyOfficeIpcRouter::dispatch("convert_document_format", &dangling).is_err());
}

#[test]
fn a_file_with_media_is_inspected() {
    let saved = save_req(
        "pptx",
        &table("mp4", &mp4(300)),
        &picture(r#","mediaRef":"med-1""#),
    );
    let json = EasyOfficeIpcRouter::dispatch("convert_document_format", &saved).unwrap();
    let parsed = StrictJsonValue::parse(&json).unwrap();
    let b64 = field(parsed.as_object().unwrap(), "convertedBase64")
        .as_str()
        .unwrap();
    let req = format!(r#"{{"action":"inspect","fileName":"m.pptx","sourceBase64":"{b64}"}}"#);
    let resp = EasyOfficeIpcRouter::dispatch("convert_document_format", &req).unwrap();
    assert!(
        resp.contains("layoutLint") && resp.contains("\"slideCount\":1"),
        "{resp}"
    );
}
