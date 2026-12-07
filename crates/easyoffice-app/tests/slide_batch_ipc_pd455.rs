//! PD-455: the new animation effects with their `option`, and `actionClick` and `actionHover` of an object cross the structured
//! save wire and come back from PPTX; ODP says what it leaves out; a name, an option or a jump outside the lists, or a jump to a
//! slide the deck does not have, refuses the save.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

type Obj = Vec<(String, StrictJsonValue)>;

fn field<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a StrictJsonValue {
    StrictJsonValue::get_field(obj, key).unwrap_or_else(|| panic!("missing JSON field '{key}'"))
}

fn text(extra: &str) -> String {
    format!(
        r#"{{"id":"t1","kind":"textbox","x":40,"y":60,"w":300,"h":80,"text":"가나","fontSizePt":18,"bold":false,"italic":false,"underline":false,"align":"left","color":"1F2937","fill":"","role":null{extra}}}"#
    )
}

fn anim(class: &str, effect: &str, option: &str) -> String {
    format!(
        r#"{{"target":"t1","class":"{class}","effect":"{effect}","start":"onClick","durationMs":500,"delayMs":0,"direction":"bottom"{option}}}"#
    )
}

/// A deck of three slides; the first one carries `element` and `anims`.
fn save_req(target: &str, element: &str, anims: &str) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"{target}","title":"효과","aspect":"16:9","slides":[{{"title":"하나","bullets":[],"notes":"","layout":"blank","transition":"fade","elements":[{element}],"anims":[{anims}]}},{{"title":"둘","bullets":[],"notes":"","layout":"blank","transition":"none","elements":[]}},{{"title":"셋","bullets":[],"notes":"","layout":"blank","transition":"none","elements":[]}}]}}"#
    )
}

fn saved(req: &str) -> Obj {
    let save = EasyOfficeIpcRouter::dispatch("convert_document_format", req).unwrap();
    StrictJsonValue::parse(&save)
        .unwrap()
        .as_object()
        .unwrap()
        .to_vec()
}

fn decoded(target: &str, req: &str) -> Obj {
    let b64 = field(&saved(req), "convertedBase64")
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

fn refused(req: &str) -> bool {
    EasyOfficeIpcRouter::dispatch("convert_document_format", req).is_err()
}

#[test]
fn the_new_effects_and_their_options_come_back_from_pptx() {
    let anims = [
        anim("entrance", "shape", r#","option":3"#),
        anim("entrance", "wheel", r#","option":8"#),
        anim("exit", "split", r#","option":1"#),
        anim("entrance", "float", ""),
        anim("emphasis", "pulse", ""),
        anim("emphasis", "lineColor", ""),
        anim("emphasis", "teeter", ""),
    ]
    .join(",");
    let deck = decoded("pptx", &save_req("pptx", &text(""), &anims));
    let list = field(&slide0(&deck), "anims").as_array().unwrap().to_vec();
    let got: Vec<(String, String, String)> = list
        .iter()
        .map(|a| {
            let o = a.as_object().unwrap();
            (
                field(o, "class").as_str().unwrap().to_string(),
                field(o, "effect").as_str().unwrap().to_string(),
                format!("{:?}", field(o, "option")),
            )
        })
        .collect();
    assert_eq!(got.len(), 7);
    assert_eq!(
        (got[0].1.as_str(), got[1].1.as_str(), got[2].1.as_str()),
        ("shape", "wheel", "split")
    );
    assert_eq!(got[2].0, "exit");
    assert!(
        got[0].2.contains('3') && got[1].2.contains('8') && got[2].2.contains('1'),
        "{got:?}"
    );
}

#[test]
fn a_missing_option_is_the_default_of_the_effect() {
    let anims = [anim("entrance", "wheel", ""), anim("exit", "split", "")].join(",");
    let deck = decoded("pptx", &save_req("pptx", &text(""), &anims));
    let list = field(&slide0(&deck), "anims").as_array().unwrap().to_vec();
    let options: Vec<String> = list
        .iter()
        .map(|a| format!("{:?}", field(a.as_object().unwrap(), "option")))
        .collect();
    assert!(
        options[0].contains('4') && options[1].contains('3'),
        "{options:?}"
    );
}

#[test]
fn an_effect_class_or_option_outside_the_lists_refuses_the_save() {
    for bad in [
        anim("emphasis", "shape", ""),
        anim("entrance", "pulse", ""),
        anim("exit", "teeter", ""),
        anim("entrance", "shape", r#","option":4"#),
        anim("entrance", "wheel", r#","option":5"#),
        anim("entrance", "wheel", r#","option":0"#),
        anim("entrance", "split", r#","option":9"#),
        anim("entrance", "fade", r#","option":1"#),
        anim("entrance", "wheel", r#","option":-1"#),
        anim("entrance", "wheel", r#","option":256"#),
        anim("entrance", "wheel", r#","option":1.5"#),
        anim("entrance", "wheel", r#","option":"8""#),
        anim("entrance", "spiral", ""),
    ] {
        assert!(refused(&save_req("pptx", &text(""), &bad)), "{bad}");
    }
}

#[test]
fn the_jumps_of_an_object_come_back_from_pptx_and_odp() {
    let el = text(r#","actionClick":"last","actionHover":"slide:2""#);
    for target in ["pptx", "odp"] {
        let req = save_req(target, &el, &anim("entrance", "wheel", ""));
        let save = saved(&req);
        if target == "odp" {
            let warnings = format!("{:?}", field(&save, "warnings"));
            assert!(
                !warnings.contains("동작") && !warnings.contains("애니메이션"),
                "{warnings}"
            );
        }
        let deck = decoded(target, &req);
        let s0 = slide0(&deck);
        let els = field(&s0, "elements").as_array().unwrap().to_vec();
        let t = els[0].as_object().unwrap();
        assert_eq!(field(t, "actionClick").as_str(), Some("last"), "{target}");
        assert_eq!(
            field(t, "actionHover").as_str(),
            Some("slide:2"),
            "{target}"
        );
        let anims = field(&s0, "anims").as_array().unwrap().to_vec();
        assert_eq!(anims.len(), 1, "{target}");
        assert_eq!(
            field(anims[0].as_object().unwrap(), "effect").as_str(),
            Some("wheel"),
            "{target}"
        );
    }
    let plain = decoded("pptx", &save_req("pptx", &text(""), ""));
    let els = field(&slide0(&plain), "elements")
        .as_array()
        .unwrap()
        .to_vec();
    assert!(StrictJsonValue::get_field(els[0].as_object().unwrap(), "actionClick").is_none());
}

#[test]
fn a_jump_outside_the_list_or_to_a_missing_slide_refuses_the_save() {
    for extra in [
        r#","actionClick":"slide:4""#,
        r#","actionHover":"slide:3000""#,
        r#","actionClick":"slide:0""#,
        r#","actionClick":"Next""#,
        r#","actionClick":"ppaction://program""#,
        r#","actionClick":"https://example.test/""#,
        r#","actionHover":"""#,
        r#","actionClick":7"#,
        r#","actionClick":["next"]"#,
    ] {
        assert!(refused(&save_req("pptx", &text(extra), "")), "{extra}");
    }
    assert!(!refused(&save_req(
        "pptx",
        &text(r#","actionClick":"slide:3""#),
        ""
    )));
}
