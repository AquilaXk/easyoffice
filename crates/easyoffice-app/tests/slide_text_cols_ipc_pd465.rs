//! PD-465: `textCols` of a text object crosses the structured save wire and comes back from PPTX; an ODP save says it leaves
//! the columns out; a count or gap outside the limits refuses the save.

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

fn save_req(target: &str, element: &str) -> String {
    format!(
        r#"{{"sourceFormat":"pptx","targetFormat":"{target}","title":"열","aspect":"16:9","slides":[{{"title":"제목","bullets":["가","나"],"notes":"","layout":"blank","transition":"fade","elements":[{element}]}}]}}"#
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

fn decoded(req: &str) -> Obj {
    let b64 = field(&saved(req), "convertedBase64")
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

fn first_element(deck: &Obj) -> Obj {
    let slide = field(deck, "slides").as_array().unwrap()[0]
        .as_object()
        .unwrap()
        .to_vec();
    field(&slide, "elements").as_array().unwrap()[0]
        .as_object()
        .unwrap()
        .to_vec()
}

#[test]
fn the_columns_of_the_text_come_back_from_pptx() {
    let el = text(r#","textCols":{"count":3,"spacingCpt":3600}"#);
    let t = first_element(&decoded(&save_req("pptx", &el)));
    let cols = field(&t, "textCols").as_object().unwrap().to_vec();
    assert_eq!(field(&cols, "count").as_u64(), Some(3));
    assert_eq!(field(&cols, "spacingCpt").as_u64(), Some(3600));
    let plain = first_element(&decoded(&save_req("pptx", &text(""))));
    assert!(StrictJsonValue::get_field(&plain, "textCols").is_none());
}

#[test]
fn a_gap_left_out_is_no_gap() {
    let el = text(r#","textCols":{"count":2}"#);
    let t = first_element(&decoded(&save_req("pptx", &el)));
    let cols = field(&t, "textCols").as_object().unwrap().to_vec();
    assert_eq!(field(&cols, "spacingCpt").as_u64(), Some(0));
}

#[test]
fn columns_outside_the_limits_refuse_the_save() {
    for extra in [
        r#","textCols":{"count":1}"#,
        r#","textCols":{"count":0}"#,
        r#","textCols":{"count":17}"#,
        r#","textCols":{"count":2.5}"#,
        r#","textCols":{"count":-2}"#,
        r#","textCols":{"count":"2"}"#,
        r#","textCols":{"count":2,"spacingCpt":20001}"#,
        r#","textCols":{"count":2,"spacingCpt":-1}"#,
        r#","textCols":{"count":2,"spacingCpt":1.5}"#,
        r#","textCols":{"spacingCpt":0}"#,
        r#","textCols":{}"#,
        r#","textCols":[2]"#,
        r#","textCols":2"#,
        r#","textCols":{"count":1e30}"#,
    ] {
        let req = save_req("pptx", &text(extra));
        assert!(
            EasyOfficeIpcRouter::dispatch("convert_document_format", &req).is_err(),
            "{extra}"
        );
    }
}

#[test]
fn an_odp_save_round_trips_columns_without_loss_warnings() {
    let el = text(r#","textCols":{"count":2,"spacingCpt":3600}"#);
    let odp = saved(&save_req("odp", &el));
    let warnings = format!("{:?}", field(&odp, "warnings"));
    assert!(!warnings.contains("텍스트 열"), "{warnings}");
    let round = first_element(&decoded(&save_req("odp", &el)));
    let tc = StrictJsonValue::get_field(&round, "textCols")
        .and_then(|v| v.as_object())
        .expect("textCols in ODP");
    assert_eq!(
        StrictJsonValue::get_field(tc, "count").and_then(|v| v.as_u64()),
        Some(2)
    );
    assert_eq!(
        StrictJsonValue::get_field(tc, "spacingCpt").and_then(|v| v.as_u64()),
        Some(3600)
    );
}

#[test]
fn image_element_strips_text_cols_and_does_not_warn_on_odp() {
    const PNG_B64: &str =
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let img = format!(
        r#"{{"id":"p1","kind":"image","x":40,"y":60,"w":200,"h":100,"mime":"image/png","data":"{PNG_B64}","alt":"그림","textCols":{{"count":2,"spacingCpt":3600}}}}"#
    );
    let odp = saved(&save_req("odp", &img));
    let warnings = format!("{:?}", field(&odp, "warnings"));
    assert!(!warnings.contains("텍스트 열"), "{warnings}");

    let round = first_element(&decoded(&save_req("pptx", &img)));
    assert!(StrictJsonValue::get_field(&round, "textCols").is_none());
}
