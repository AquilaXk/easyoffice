//! PD-443: `strike` and `spc` of a text object and of a run, and `transitionMs` and `transitionSound` of a slide cross the
//! structured save wire and come back from PPTX and ODP; a value outside the limits or a sound that is not an audio clip of the
//! `media` table refuses the save.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::{base64_codec, StrictJsonValue, MAX_MEDIA_CLIP_BYTES};

type Obj = Vec<(String, StrictJsonValue)>;

fn wav(len: usize) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.extend_from_slice(b"WAVEfmt ");
    b.resize(len.max(44), 3);
    b
}

fn mp4() -> Vec<u8> {
    let mut b = vec![0, 0, 0, 20];
    b.extend_from_slice(b"ftypisom");
    b.resize(40, 5);
    b
}

fn field<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a StrictJsonValue {
    StrictJsonValue::get_field(obj, key).unwrap_or_else(|| panic!("missing JSON field '{key}'"))
}

fn number(v: &StrictJsonValue) -> Option<f64> {
    match v {
        StrictJsonValue::Number(raw) => raw.parse().ok(),
        _ => None,
    }
}

fn text(extra: &str) -> String {
    format!(
        r#"{{"id":"t1","kind":"textbox","x":40,"y":60,"w":300,"h":80,"text":"가나","fontSizePt":18,"bold":false,"italic":false,"underline":false,"align":"left","color":"1F2937","fill":"","role":null{extra}}}"#
    )
}

fn save_req(target: &str, media: &str, element: &str, slide_extra: &str) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"{target}","title":"서식","aspect":"16:9",{media}"slides":[{{"title":"","bullets":[],"notes":"","layout":"blank","transition":"fade","elements":[{element}]{slide_extra}}}]}}"#
    )
}

fn table(ext: &str, bytes: &[u8]) -> String {
    format!(
        r#""media":[{{"id":"med-1","ext":"{ext}","dataBase64":"{}"}}],"#,
        base64_codec::encode(bytes)
    )
}

fn decoded(target: &str, req: &str) -> Obj {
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

fn slide0(deck: &Obj) -> Obj {
    field(deck, "slides").as_array().unwrap()[0]
        .as_object()
        .unwrap()
        .to_vec()
}

fn element0(deck: &Obj) -> Obj {
    field(&slide0(deck), "elements").as_array().unwrap()[0]
        .as_object()
        .unwrap()
        .to_vec()
}

fn element_sound_name(req: &str) -> String {
    let s = slide0(&decoded("pptx", req));
    let snd = field(&s, "transitionSound").as_object().unwrap().to_vec();
    field(&snd, "name").as_str().unwrap().to_string()
}

fn refused(req: &str, why: &str) {
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", req).is_err(),
        "{why} must refuse the save"
    );
}

#[test]
fn strike_and_spacing_of_a_text_object_round_trip() {
    for target in ["pptx", "odp"] {
        let req = save_req(target, "", &text(r#","strike":true,"spc":-150"#), "");
        let el = element0(&decoded(target, &req));
        assert_eq!(field(&el, "strike").as_bool(), Some(true), "{target}");
        assert_eq!(number(field(&el, "spc")), Some(-150.0), "{target}");
    }
    let plain = element0(&decoded("pptx", &save_req("pptx", "", &text(""), "")));
    assert!(StrictJsonValue::get_field(&plain, "strike").is_none());
    assert!(StrictJsonValue::get_field(&plain, "spc").is_none());
}

#[test]
fn a_run_keeps_its_own_strike_and_spacing_in_pptx() {
    let paragraphs = r#","paragraphs":[{"level":0,"runs":[{"text":"가"},{"text":"나","strike":true,"spc":450}]}]"#;
    let el = element0(&decoded(
        "pptx",
        &save_req("pptx", "", &text(paragraphs), ""),
    ));
    let runs = field(
        field(&el, "paragraphs").as_array().unwrap()[0]
            .as_object()
            .unwrap(),
        "runs",
    )
    .as_array()
    .unwrap();
    let second = runs[1].as_object().unwrap();
    assert_eq!(field(second, "strike").as_bool(), Some(true));
    assert_eq!(number(field(second, "spc")), Some(450.0));
}

#[test]
fn hostile_spacing_refuses_the_save() {
    for spc in ["400001", "-400001", "1.5", "1e12", "\"3\""] {
        refused(
            &save_req("pptx", "", &text(&format!(r#","spc":{spc}"#)), ""),
            spc,
        );
    }
    let run = |spc: &str| {
        format!(r#","paragraphs":[{{"level":0,"runs":[{{"text":"가","spc":{spc}}}]}}]"#)
    };
    refused(
        &save_req("pptx", "", &text(&run("400001")), ""),
        "a run spacing past the limit",
    );
    refused(
        &save_req("pptx", "", &text(r#","strike":"yes""#), ""),
        "a strike that is not a boolean",
    );
}

#[test]
fn run_time_and_sound_of_a_transition_round_trip() {
    let clip = wav(256);
    let slide = r#","transitionMs":2500,"transitionSound":{"name":"ding","mediaRef":"med-1"}"#;
    for target in ["pptx", "odp"] {
        let req = save_req(target, &table("wav", &clip), &text(""), slide);
        let deck = decoded(target, &req);
        let s = slide0(&deck);
        assert_eq!(number(field(&s, "transitionMs")), Some(2500.0), "{target}");
        let snd = field(&s, "transitionSound").as_object().unwrap().to_vec();
        let id = field(&snd, "mediaRef").as_str().unwrap().to_string();
        if target == "pptx" {
            assert_eq!(field(&snd, "name").as_str(), Some("ding"));
        }
        let media = field(&deck, "media").as_array().unwrap();
        let entry = media[0].as_object().unwrap();
        assert_eq!(field(entry, "id").as_str(), Some(id.as_str()));
        assert_eq!(field(entry, "kind").as_str(), Some("audio"));
        assert_eq!(
            base64_codec::decode(field(entry, "dataBase64").as_str().unwrap()).unwrap(),
            clip,
            "{target}"
        );
    }
}

#[test]
fn a_hostile_transition_duration_or_sound_refuses_the_save() {
    let clip = wav(256);
    let ok_media = table("wav", &clip);
    for ms in ["60001", "-1", "1.5", "1e12", "\"2\""] {
        refused(
            &save_req("pptx", "", &text(""), &format!(r#","transitionMs":{ms}"#)),
            ms,
        );
    }
    let with = |snd: &str| {
        save_req(
            "pptx",
            &ok_media,
            &text(""),
            &format!(r#","transitionSound":{snd}"#),
        )
    };
    refused(&with(r#"{"name":"ding"}"#), "a sound without a clip");
    refused(&with(r#"{"mediaRef":"med-1"}"#), "a sound without a name");
    refused(
        &with(r#"{"name":"ding","mediaRef":"nope"}"#),
        "a ref the table lacks",
    );
    refused(
        &with(r#"{"name":"<>/","mediaRef":"med-1"}"#),
        "a name of markup only",
    );
    // Markup characters of a name are cut, not written.
    let cut = element_sound_name(&with(r#"{"name":"<b>d/ing","mediaRef":"med-1"}"#));
    assert_eq!(cut, "bding");
    refused(&with(r#""ding""#), "a sound that is not an object");
    // A video clip is no sound.
    refused(
        &save_req(
            "pptx",
            &table("mp4", &mp4()),
            &text(""),
            r#","transitionSound":{"name":"v","mediaRef":"med-1"}"#,
        ),
        "a video as the sound",
    );
    // The clip limit of the media table holds for a sound as for a picture's clip.
    refused(
        &save_req(
            "pptx",
            &table("wav", &wav(MAX_MEDIA_CLIP_BYTES + 1)),
            &text(""),
            r#","transitionSound":{"name":"big","mediaRef":"med-1"}"#,
        ),
        "a clip past the limit",
    );
}
