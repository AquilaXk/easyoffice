//! PD-408: the equation, the WordArt and the animation path and trigger of a slide cross the structured save wire, come back from
//! a PPTX, and hostile values (an equation past its bounds, an unknown warp, a path that is not the canonical text, a trigger that
//! names nothing) refuse the save.

use easyoffice_app::EasyOfficeIpcRouter;
use easyoffice_formats::StrictJsonValue;

const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const FRACTION: &str = "<m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath>";

type Obj = Vec<(String, StrictJsonValue)>;

fn field<'a>(obj: &'a [(String, StrictJsonValue)], key: &str) -> &'a StrictJsonValue {
    StrictJsonValue::get_field(obj, key).unwrap_or_else(|| panic!("missing JSON field '{key}'"))
}

fn save_req(images: &str, elements: &str, anims: &str) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"pptx","title":"PD-408","aspect":"16:9",{images}"slides":[{{"title":"","bullets":[],"notes":"","layout":"blank","transition":"none","elements":[{elements}]{anims}}}]}}"#
    )
}

fn textbox(id: &str, extra: &str) -> String {
    format!(
        r#"{{"kind":"textbox","id":"{id}","x":40,"y":60,"w":300,"h":80,"text":"가","fontSizePt":28{extra}}}"#
    )
}

fn decoded(req: &str) -> Obj {
    let save = EasyOfficeIpcRouter::dispatch("convert_document_format", req).unwrap();
    let parsed = StrictJsonValue::parse(&save).unwrap();
    let b64 = field(parsed.as_object().unwrap(), "convertedBase64")
        .as_str()
        .unwrap()
        .to_string();
    let dec = EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &format!(r#"{{"action":"decode","fileName":"m.pptx","sourceBase64":"{b64}"}}"#),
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

fn element(deck: &Obj, i: usize) -> Obj {
    field(&slide0(deck), "elements").as_array().unwrap()[i]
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

#[test]
fn equation_and_wordart_cross_the_wire_and_come_back() {
    let images =
        format!(r#""images":[{{"id":"img-1","mime":"image/png","dataBase64":"{PNG_B64}"}}],"#);
    let math = format!(r#","math":{{"omml":"{FRACTION}","imageRef":"img-1"}}"#);
    let art = r#","wordArt":{"warp":{"preset":"textArchUp","adj":{"adj":10800000}},"outline":{"color":"C00000","widthPt":1.5},"glow":{"color":"FFC000","radiusPt":10,"alphaPct":60},"reflection":{"alphaPct":50,"sizePct":55,"distPt":0}}"#;
    let deck = decoded(&save_req(
        &images,
        &format!("{},{}", textbox("q1", &math), textbox("w1", art)),
        "",
    ));
    let eq = element(&deck, 0);
    let m = field(&eq, "math").as_object().unwrap();
    assert_eq!(field(m, "omml").as_str().unwrap(), FRACTION);
    assert!(
        StrictJsonValue::get_field(m, "imageRef").is_some(),
        "the fallback picture comes back by reference"
    );
    assert_eq!(
        field(&eq, "text").as_str().unwrap(),
        "ab",
        "the box shows the equation's linear text"
    );
    let wa = element(&deck, 1);
    let art = field(&wa, "wordArt").as_object().unwrap();
    let warp = field(art, "warp").as_object().unwrap();
    assert_eq!(field(warp, "preset").as_str().unwrap(), "textArchUp");
    let adj = field(warp, "adj").as_object().unwrap();
    assert!(matches!(field(adj, "adj"), StrictJsonValue::Number(n) if n == "10800000"));
    assert!(StrictJsonValue::get_field(art, "outline").is_some());
    assert!(StrictJsonValue::get_field(art, "glow").is_some());
    assert!(StrictJsonValue::get_field(art, "reflection").is_some());
}

#[test]
fn animation_path_and_trigger_cross_the_wire() {
    let anims = r#","anims":[{"target":"t1","class":"path","effect":"motionPath","start":"onClick","durationMs":1500,"delayMs":0,"direction":"bottom","path":"M 0 0 L 0.25 0.1 E"},{"target":"t2","class":"entrance","effect":"fade","start":"onClick","durationMs":500,"delayMs":0,"direction":"bottom","trigger":"t1"}]"#;
    let deck = decoded(&save_req(
        "",
        &format!("{},{}", textbox("t1", ""), textbox("t2", "")),
        anims,
    ));
    let list = field(&slide0(&deck), "anims").as_array().unwrap().to_vec();
    assert_eq!(list.len(), 2);
    let by = |effect: &str| {
        list.iter()
            .map(|v| v.as_object().unwrap().to_vec())
            .find(|o| field(o, "effect").as_str() == Some(effect))
            .unwrap()
    };
    assert_eq!(
        field(&by("motionPath"), "path").as_str().unwrap(),
        "M 0 0 L 0.25 0.1 E"
    );
    assert_eq!(field(&by("fade"), "trigger").as_str().unwrap(), "t1");
}

#[test]
fn hostile_values_refuse_the_save() {
    let ok_anim = |extra: &str| {
        format!(
            r#","anims":[{{"target":"t1","class":"path","effect":"motionPath","start":"onClick","durationMs":1500,"delayMs":0,"direction":"bottom"{extra}}}]"#
        )
    };
    let one = textbox("t1", "");
    refused(
        &save_req("", &one, &ok_anim(r#","path":"M 0 0 L 99 0 E""#)),
        "a coordinate past the bound",
    );
    refused(
        &save_req("", &one, &ok_anim(r#","path":"M 0 0 L 0.5 0.5""#)),
        "a path that is not the canonical text",
    );
    refused(
        &save_req("", &one, &ok_anim("")),
        "a motion path effect without a path",
    );
    // The bound is 256 commands (the closing `E` is not one): 256 save and 257 do not.
    let fits = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(255));
    let anims_ok = ok_anim(&format!(r#","path":"{fits}""#));
    assert!(EasyOfficeIpcRouter::dispatch(
        "convert_document_format",
        &save_req("", &one, &anims_ok)
    )
    .is_ok());
    let one_more = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(256));
    refused(
        &save_req("", &one, &ok_anim(&format!(r#","path":"{one_more}""#))),
        "257 commands",
    );
    let many = format!("M 0 0 {}E", "L 0.1 0.1 ".repeat(300));
    refused(
        &save_req("", &one, &ok_anim(&format!(r#","path":"{many}""#))),
        "more commands than the bound",
    );
    refused(
        &save_req(
            "",
            &textbox("t1", ""),
            r#","anims":[{"target":"t1","class":"entrance","effect":"fade","start":"onClick","durationMs":500,"delayMs":0,"direction":"bottom","trigger":"nobody"}]"#,
        ),
        "a trigger that names nothing",
    );
    refused(
        &save_req(
            "",
            &textbox("t1", r#","wordArt":{"warp":{"preset":"textEvil"}}"#),
            "",
        ),
        "an unknown warp",
    );
    refused(
        &save_req(
            "",
            &textbox(
                "t1",
                r#","wordArt":{"warp":{"preset":"textArchUp","adj":{"adj":99999999999}}}"#,
            ),
            "",
        ),
        "an adjust value past its bound",
    );
    refused(
        &save_req(
            "",
            &textbox("t1", r#","wordArt":{"glow":{"color":"red","radiusPt":4}}"#),
            "",
        ),
        "a color that is not a color",
    );
    refused(
        &save_req(
            "",
            &textbox("t1", r#","wordArt":{"reflection":{"alphaPct":500}}"#),
            "",
        ),
        "a percentage past 100",
    );
    let deep = format!(
        "<m:oMath>{}{}</m:oMath>",
        "<m:e>".repeat(40),
        "</m:e>".repeat(40)
    );
    refused(
        &save_req(
            "",
            &textbox("t1", &format!(r#","math":{{"omml":"{deep}"}}"#)),
            "",
        ),
        "an equation deeper than the bound",
    );
    refused(
        &save_req("", &textbox("t1", r#","math":{"omml":"<x:evil/>"}"#), ""),
        "OMML that is not an equation",
    );
}
