//! PD-449: the four new layouts, `textDir` and `textAnchor` of a text object and the `comments` of a slide cross the structured
//! save wire and come back from PPTX; ODP keeps the layouts and says it leaves the rest out; a name or value outside the lists,
//! a hostile comment or an oversized list refuses the save.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::{StrictJsonValue, ZipArchiveCodec, ZipSecurityPolicy};

type Obj = Vec<(String, StrictJsonValue)>;

fn field<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a StrictJsonValue {
    StrictJsonValue::get_field(obj, key).unwrap_or_else(|| panic!("missing JSON field '{key}'"))
}

fn text(extra: &str) -> String {
    format!(
        r#"{{"id":"t1","kind":"textbox","x":40,"y":60,"w":300,"h":80,"text":"가나","fontSizePt":18,"bold":false,"italic":false,"underline":false,"align":"left","color":"1F2937","fill":"","role":null{extra}}}"#
    )
}

fn save_req(target: &str, layout: &str, element: &str, slide_extra: &str) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"{target}","title":"배치","aspect":"16:9","slides":[{{"title":"제목","bullets":["가","나"],"notes":"","layout":"{layout}","transition":"fade","elements":[{element}]{slide_extra}}}]}}"#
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
fn the_new_layouts_come_back_from_pptx_and_odp() {
    for layout in [
        "comparison",
        "titleOnly",
        "contentWithCaption",
        "pictureWithCaption",
    ] {
        for target in ["pptx", "odp"] {
            let deck = decoded(target, &save_req(target, layout, "", ""));
            assert_eq!(
                field(&slide0(&deck), "layout").as_str(),
                Some(layout),
                "{layout} {target}"
            );
        }
    }
    for hostile in ["twoTxTwoObjX", "comparison2", "picture", "vertTx", ""] {
        assert!(refused(&save_req("pptx", hostile, "", "")), "{hostile}");
    }
}

#[test]
fn direction_and_place_of_the_text_come_back_from_pptx() {
    let el = text(r#","textDir":"rotate270","textAnchor":"bottom""#);
    let deck = decoded("pptx", &save_req("pptx", "blank", &el, ""));
    let els = field(&slide0(&deck), "elements")
        .as_array()
        .unwrap()
        .to_vec();
    let t = els[0].as_object().unwrap();
    assert_eq!(field(t, "textDir").as_str(), Some("rotate270"));
    assert_eq!(field(t, "textAnchor").as_str(), Some("bottom"));
    let plain = decoded("pptx", &save_req("pptx", "blank", &text(""), ""));
    let els = field(&slide0(&plain), "elements")
        .as_array()
        .unwrap()
        .to_vec();
    assert!(StrictJsonValue::get_field(els[0].as_object().unwrap(), "textDir").is_none());
}

#[test]
fn a_direction_or_place_outside_the_lists_refuses_the_save() {
    for extra in [
        r#","textDir":"vert""#,
        r#","textDir":"horz""#,
        r#","textDir":"""#,
        r#","textDir":7"#,
        r#","textAnchor":"center""#,
        r#","textAnchor":"ctr""#,
        r#","textAnchor":null,"textDir":"Rotate90""#,
    ] {
        let req = save_req("pptx", "blank", &text(extra), "");
        // `null` is no value: only the second field of the last case is refused.
        assert!(refused(&req), "{extra}");
    }
}

#[test]
fn the_comments_of_a_slide_come_back_from_pptx_and_odp() {
    let comments = r#","comments":[{"author":"김하나","text":"첫 메모\n둘째 줄","date":"2026-12-04T10:30:00"},{"author":"이둘","text":"다른 메모","date":""}]"#;
    for target in ["pptx", "odp"] {
        let save = saved(&save_req(target, "blank", "", comments));
        if target == "odp" {
            let warnings = format!("{:?}", field(&save, "warnings"));
            assert!(!warnings.contains("메모"), "{warnings}");
        }
        let deck = decoded(target, &save_req(target, "blank", "", comments));
        let list = field(&slide0(&deck), "comments")
            .as_array()
            .unwrap()
            .to_vec();
        assert_eq!(list.len(), 2, "{target}");
        let first = list[0].as_object().unwrap();
        assert_eq!(field(first, "author").as_str(), Some("김하나"), "{target}");
        assert_eq!(
            field(first, "text").as_str(),
            Some("첫 메모\n둘째 줄"),
            "{target}"
        );
        assert_eq!(
            field(first, "date").as_str(),
            Some("2026-12-04T10:30:00"),
            "{target}"
        );
        assert_eq!(
            field(list[1].as_object().unwrap(), "date").as_str(),
            Some(""),
            "{target}"
        );
    }
}

#[test]
fn hostile_comments_refuse_the_save() {
    let long = "가".repeat(1400);
    let many = format!(
        ",\"comments\":[{}]",
        vec![r#"{"author":"김","text":"x"}"#; 65].join(",")
    );
    let bad = [
        r#","comments":{}"#.to_string(),
        r#","comments":[7]"#.to_string(),
        r#","comments":[{"text":"x"}]"#.to_string(),
        r#","comments":[{"author":"김"}]"#.to_string(),
        r#","comments":[{"author":"","text":"x"}]"#.to_string(),
        r#","comments":[{"author":"김","text":"   "}]"#.to_string(),
        r#","comments":[{"author":"김","text":"x","date":"어제"}]"#.to_string(),
        r#","comments":[{"author":"김","text":"x","date":7}]"#.to_string(),
        format!(r#","comments":[{{"author":"김","text":"{long}"}}]"#),
        many,
    ];
    for extra in bad {
        assert!(
            refused(&save_req("pptx", "blank", "", &extra)),
            "{extra:.80}"
        );
    }
}

#[test]
fn opening_a_deck_with_too_many_comments_keeps_the_limit_and_warns() {
    let comments = r#","comments":[{"author":"김하나","text":"하나","date":""}]"#;
    let b64 = field(
        &saved(&save_req("pptx", "blank", "", comments)),
        "convertedBase64",
    )
    .as_str()
    .unwrap()
    .to_string();
    let bytes = EasyOfficeIpcRouter::decode_base64(&b64).unwrap();
    let one = r#"<p:cm authorId="0" idx="1"><p:text>x</p:text></p:cm>"#;
    let pairs: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default())
            .unwrap()
            .into_iter()
            .map(|e| {
                if e.path == "ppt/comments/comment1.xml" {
                    let xml = String::from_utf8(e.data)
                        .unwrap()
                        .replace("</p:cmLst>", &format!("{}</p:cmLst>", one.repeat(20_000)));
                    (e.path, xml.into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
    let flooded = EasyOfficeIpcRouter::encode_base64(&ZipArchiveCodec::pack(&pairs).unwrap());
    let dec = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"m.pptx","sourceBase64":"{flooded}"}}"#),
    )
    .unwrap();
    let deck = StrictJsonValue::parse(&dec)
        .unwrap()
        .as_object()
        .unwrap()
        .to_vec();
    let kept = field(&slide0(&deck), "comments").as_array().unwrap().len();
    assert_eq!(kept, 64);
    let warnings = format!("{:?}", field(&deck, "warnings"));
    assert!(warnings.contains("저장하면 사라집니다"), "{warnings}");
}
