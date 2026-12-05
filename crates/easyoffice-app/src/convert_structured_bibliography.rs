//! The sources of the citations in the structured document JSON (PD-457), both ways.
//!
//! Document: `"bibliography"` is `{"style", "sources":[{"tag", "type", "authors":[{"last","first","middle"}], "corporate",
//! "fields":{"Title": "…"}}]}`. A list past the bounds of `easyoffice_formats::rich_bibliography` (a style that is not
//! listed, more than `MAX_SOURCES` sources, a repeated tag, a text that is long or holds a control character, a field that is
//! not listed) rejects the save instead of being cut.

use std::fmt::Write;

use easyoffice_formats::json_out::push_json_string as push_json_str;
use easyoffice_formats::rich_bibliography::{RichBibliography, RichPerson, RichSource};
use easyoffice_formats::{EasyOfficeError, RichDocument};

use super::{as_array, as_object, field, invalid, opt_str, JsonObject};

fn text(obj: &JsonObject, key: &str) -> Result<String, EasyOfficeError> {
    Ok(opt_str(obj, key)?.unwrap_or_default().to_string())
}

fn person(value: &easyoffice_formats::StrictJsonValue) -> Result<RichPerson, EasyOfficeError> {
    let obj = as_object(value, "bibliography.authors")?;
    Ok(RichPerson {
        last: text(obj, "last")?,
        first: text(obj, "first")?,
        middle: text(obj, "middle")?,
    })
}

fn source(value: &easyoffice_formats::StrictJsonValue) -> Result<RichSource, EasyOfficeError> {
    let obj = as_object(value, "bibliography.sources")?;
    let authors = match field(obj, "authors") {
        Some(list) => as_array(list, "bibliography.authors")?
            .iter()
            .map(person)
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    let fields = match field(obj, "fields") {
        Some(map) => as_object(map, "bibliography.fields")?
            .iter()
            .map(|(key, value)| {
                value
                    .as_str()
                    .map(|v| (key.clone(), v.to_string()))
                    .ok_or_else(|| invalid("구조화 저장: 인용 원본의 항목은 문자열이어야 합니다."))
            })
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    Ok(RichSource {
        tag: text(obj, "tag")?,
        source_type: text(obj, "type")?,
        authors,
        corporate: opt_str(obj, "corporate")?
            .filter(|c| !c.is_empty())
            .map(str::to_string),
        fields,
    })
}

/// The list of a document payload, checked; `None` when the payload has none.
pub(crate) fn parse_bibliography(
    entries: &JsonObject,
) -> Result<Option<RichBibliography>, EasyOfficeError> {
    let Some(value) = field(entries, "bibliography") else {
        return Ok(None);
    };
    let obj = as_object(value, "bibliography")?;
    let sources = match field(obj, "sources") {
        Some(list) => as_array(list, "bibliography.sources")?
            .iter()
            .map(source)
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    RichBibliography {
        style: text(obj, "style")?,
        sources,
    }
    .checked()
    .map(Some)
    .ok_or_else(|| invalid("구조화 저장: 'bibliography'가 범위를 벗어났습니다."))
}

/// `,"bibliography":{…}` of the open JSON when the document has a list.
pub(crate) fn write_bibliography(out: &mut String, doc: &RichDocument) {
    let Some(list) = &doc.bibliography else {
        return;
    };
    out.push_str(",\"bibliography\":{\"style\":");
    push_json_str(out, &list.style);
    out.push_str(",\"sources\":[");
    for (i, s) in list.sources.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"tag\":");
        push_json_str(out, &s.tag);
        out.push_str(",\"type\":");
        push_json_str(out, &s.source_type);
        out.push_str(",\"authors\":[");
        for (j, p) in s.authors.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str("{\"last\":");
            push_json_str(out, &p.last);
            out.push_str(",\"first\":");
            push_json_str(out, &p.first);
            out.push_str(",\"middle\":");
            push_json_str(out, &p.middle);
            out.push('}');
        }
        out.push(']');
        if let Some(corporate) = &s.corporate {
            out.push_str(",\"corporate\":");
            push_json_str(out, corporate);
        }
        out.push_str(",\"fields\":{");
        for (j, (key, value)) in s.fields.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            let _ = write!(out, "\"{key}\":");
            push_json_str(out, value);
        }
        out.push_str("}}");
    }
    out.push_str("]}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<Option<RichBibliography>, EasyOfficeError> {
        let value = easyoffice_formats::StrictJsonValue::parse(json).unwrap();
        parse_bibliography(value.as_object().unwrap())
    }

    #[test]
    fn a_list_goes_through_the_payload_and_back() {
        let list = parse(
            r#"{"bibliography":{"style":"APA","sources":[{"tag":"Kim20","type":"Book","authors":[{"last":"김","first":"철수","middle":""}],"fields":{"Title":"책","Year":"2020"}}]}}"#,
        )
        .unwrap()
        .unwrap();
        let doc = RichDocument {
            bibliography: Some(list.clone()),
            ..RichDocument::default()
        };
        let mut json = String::from("{");
        write_bibliography(&mut json, &doc);
        json = json.replacen("{,", "{", 1) + "}";
        assert_eq!(parse(&json).unwrap().unwrap(), list);
    }

    #[test]
    fn a_broken_list_rejects_the_save() {
        for json in [
            r#"{"bibliography":{"style":"X","sources":[]}}"#,
            r#"{"bibliography":{"style":"APA","sources":[{"tag":"a b","type":"Book"}]}}"#,
            r#"{"bibliography":{"style":"APA","sources":[{"tag":"a","type":"Nope"}]}}"#,
            r#"{"bibliography":{"style":"APA","sources":[{"tag":"a","type":"Book","fields":{"Evil":"x"}}]}}"#,
            r#"{"bibliography":{"style":"APA","sources":[{"tag":"a","type":"Book"},{"tag":"a","type":"Book"}]}}"#,
        ] {
            assert!(parse(json).is_err(), "{json}");
        }
    }
}
