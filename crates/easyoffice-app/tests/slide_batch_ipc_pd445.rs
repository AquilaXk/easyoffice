//! PD-445: `name` and `hidden` of an object, and the `customShows` and `sections` of a deck cross the structured save wire and
//! come back from PPTX and ODP; a list past its limit or a malformed value refuses the save, a reference to a slide the deck
//! lacks is dropped.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

type Obj = Vec<(String, StrictJsonValue)>;

fn field<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a StrictJsonValue {
    StrictJsonValue::get_field(obj, key).unwrap_or_else(|| panic!("missing JSON field '{key}'"))
}

fn text(id: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","kind":"textbox","x":40,"y":60,"w":300,"h":80,"text":"가나","fontSizePt":18,"bold":false,"italic":false,"underline":false,"align":"left","color":"1F2937","fill":"","role":null{extra}}}"#
    )
}

fn table_el(id: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","kind":"table","x":40,"y":160,"w":300,"h":80,"rows":[["a","b"],["c","d"]]{extra}}}"#
    )
}

fn slide(title: &str, elements: &str) -> String {
    format!(
        r#"{{"title":"{title}","bullets":[],"notes":"","layout":"blank","transition":"none","elements":[{elements}]}}"#
    )
}

fn save_req(target: &str, deck_extra: &str, slides: &[String]) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"{target}","title":"목록","aspect":"16:9"{deck_extra},"slides":[{}]}}"#,
        slides.join(",")
    )
}

fn three(target: &str, deck_extra: &str) -> String {
    save_req(
        target,
        deck_extra,
        &[slide("하나", ""), slide("둘", ""), slide("셋", "")],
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

fn refused(req: &str, why: &str) {
    assert!(
        EasyOfficeIpcRouter::dispatch("convert_document_format", req).is_err(),
        "{why} must refuse the save"
    );
}

fn numbers(v: &StrictJsonValue) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|n| match n {
            StrictJsonValue::Number(raw) => raw.parse().unwrap(),
            _ => panic!("not a number"),
        })
        .collect()
}

#[test]
fn name_and_hidden_of_every_object_kind_round_trip() {
    for target in ["pptx", "odp"] {
        let els = format!(
            "{},{}",
            text("t1", r#","name":"제목 상자","hidden":true"#),
            table_el("tb", r#","name":"표 하나","hidden":true"#)
        );
        let deck = decoded(target, &save_req(target, "", &[slide("s", &els)]));
        let slides = field(&deck, "slides").as_array().unwrap();
        let elements = field(slides[0].as_object().unwrap(), "elements")
            .as_array()
            .unwrap();
        let first = elements[0].as_object().unwrap();
        assert_eq!(field(first, "id").as_str(), Some("제목 상자"), "{target}");
        assert_eq!(field(first, "hidden").as_bool(), Some(true), "{target}");
        let second = elements[1].as_object().unwrap();
        assert_eq!(field(second, "id").as_str(), Some("표 하나"), "{target}");
        assert_eq!(field(second, "hidden").as_bool(), Some(true), "{target}");
    }
    let plain = decoded(
        "pptx",
        &save_req("pptx", "", &[slide("s", &text("t1", ""))]),
    );
    let slides = field(&plain, "slides").as_array().unwrap();
    let el = field(slides[0].as_object().unwrap(), "elements")
        .as_array()
        .unwrap()[0]
        .as_object()
        .unwrap()
        .to_vec();
    assert!(StrictJsonValue::get_field(&el, "hidden").is_none());
    assert!(StrictJsonValue::get_field(&el, "name").is_none());
}

#[test]
fn a_very_long_object_name_is_cut_and_a_non_boolean_hidden_is_refused() {
    let long = "가".repeat(10_000);
    let req = save_req(
        "pptx",
        "",
        &[slide("s", &text("t1", &format!(r#","name":"{long}""#)))],
    );
    let deck = decoded("pptx", &req);
    let slides = field(&deck, "slides").as_array().unwrap();
    let id = field(
        field(slides[0].as_object().unwrap(), "elements")
            .as_array()
            .unwrap()[0]
            .as_object()
            .unwrap(),
        "id",
    )
    .as_str()
    .unwrap()
    .to_string();
    assert_eq!(id.chars().count(), 64);
    refused(
        &save_req("pptx", "", &[slide("s", &text("t1", r#","hidden":"yes""#))]),
        "hidden as text",
    );
}

#[test]
fn custom_shows_and_sections_round_trip_in_pptx_and_shows_in_odp() {
    let lists = r#","customShows":[{"name":"짧게","slides":[2,0]}],"sections":[{"name":"앞","first":0},{"name":"뒤","first":2}]"#;
    let pptx = decoded("pptx", &three("pptx", lists));
    let shows = field(&pptx, "customShows").as_array().unwrap();
    let show = shows[0].as_object().unwrap();
    assert_eq!(field(show, "name").as_str(), Some("짧게"));
    assert_eq!(numbers(field(show, "slides")), vec![2.0, 0.0]);
    let sections = field(&pptx, "sections").as_array().unwrap();
    assert_eq!(sections.len(), 2);
    assert_eq!(
        field(sections[1].as_object().unwrap(), "name").as_str(),
        Some("뒤")
    );

    let odp = decoded("odp", &three("odp", lists));
    let shows = field(&odp, "customShows").as_array().unwrap();
    assert_eq!(
        numbers(field(shows[0].as_object().unwrap(), "slides")),
        vec![2.0, 0.0]
    );
    assert!(StrictJsonValue::get_field(&odp, "sections").is_none());
}

#[test]
fn references_past_the_last_slide_are_dropped_and_an_empty_show_goes() {
    let lists = r#","customShows":[{"name":"A","slides":[1,7,2]},{"name":"B","slides":[9]}],"sections":[{"name":"x","first":0},{"name":"far","first":40}]"#;
    let deck = decoded("pptx", &three("pptx", lists));
    let shows = field(&deck, "customShows").as_array().unwrap();
    assert_eq!(shows.len(), 1);
    assert_eq!(
        numbers(field(shows[0].as_object().unwrap(), "slides")),
        vec![1.0, 2.0]
    );
    assert_eq!(field(&deck, "sections").as_array().unwrap().len(), 1);
}

#[test]
fn hostile_lists_refuse_the_save() {
    let many_shows = (0..65)
        .map(|i| format!(r#"{{"name":"s{i}","slides":[0]}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let many_refs = vec!["0"; 2001].join(",");
    let many_sections = (0..129)
        .map(|i| format!(r#"{{"name":"s{i}","first":0}}"#))
        .collect::<Vec<_>>()
        .join(",");
    for (why, extra) in [
        ("65 shows", format!(r#","customShows":[{many_shows}]"#)),
        (
            "2001 slides in a show",
            format!(r#","customShows":[{{"name":"x","slides":[{many_refs}]}}]"#),
        ),
        ("129 sections", format!(r#","sections":[{many_sections}]"#)),
        (
            "text place",
            r#","customShows":[{"name":"x","slides":["1"]}]"#.to_string(),
        ),
        (
            "negative place",
            r#","customShows":[{"name":"x","slides":[-1]}]"#.to_string(),
        ),
        (
            "fractional place",
            r#","customShows":[{"name":"x","slides":[1.5]}]"#.to_string(),
        ),
        (
            "show without slides",
            r#","customShows":[{"name":"x"}]"#.to_string(),
        ),
        (
            "section without first",
            r#","sections":[{"name":"x"}]"#.to_string(),
        ),
        ("shows as object", r#","customShows":{}"#.to_string()),
    ] {
        refused(&three("pptx", &extra), why);
    }
}

#[test]
fn hostile_names_are_escaped_through_both_formats() {
    let lists = r#","customShows":[{"name":"a\"<b>&'c","slides":[0]}],"sections":[{"name":"a\"<b>&'c","first":0}]"#;
    for target in ["pptx", "odp"] {
        let deck = decoded(target, &three(target, lists));
        let shows = field(&deck, "customShows").as_array().unwrap();
        assert_eq!(
            field(shows[0].as_object().unwrap(), "name").as_str(),
            Some("a\"<b>&'c"),
            "{target}"
        );
    }
}
