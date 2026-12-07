//! The page setup of a document in the open and save JSON (PD-213): `"pageSetup":{"paper":{"width","height"},
//! "margins":{"top","bottom","header","footer","left","right"}}` in twips. `top` and `bottom` are the
//! distances from the page edge to the body, `header` and `footer` those to the header and footer areas
//! (`easyoffice_formats::RichPageMargins`). Either key may be absent; a setup that leaves less than
//! `MIN_PAGE_BODY_TWIPS` of text room, a side over `MAX_PAGE_MARGIN_TWIPS` or a header or footer distance
//! beyond its body distance rejects the save.

use easyoffice_formats::json_out::push_json;
use easyoffice_formats::rich_word_features::MAX_SECTION_BREAKS;
use easyoffice_formats::{
    EasyOfficeError, RichBinding, RichBindingKind, RichPageFrame, RichPageMargins, RichPaper,
    RichSectionSetup, MAX_PAGE_MARGIN_TWIPS,
};

use crate::convert_structured::{field, invalid, opt_bounded, JsonObject};
use crate::page_look_json::{parse_page_border_obj, write_page_border_value};
use serde::Serialize;

#[derive(Serialize)]
struct PaperOut {
    width: u32,
    height: u32,
}

#[derive(Serialize)]
struct MarginsOut {
    top: u32,
    bottom: u32,
    header: u32,
    footer: u32,
    left: u32,
    right: u32,
}

#[derive(Serialize)]
struct BindingOut {
    kind: &'static str,
    gutter: u32,
}

#[derive(Serialize)]
struct PageSetupOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    paper: Option<PaperOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    margins: Option<MarginsOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    binding: Option<BindingOut>,
}

fn binding_out_explicit(binding: RichBinding) -> BindingOut {
    BindingOut {
        kind: match binding.kind {
            RichBindingKind::Single => "single",
            RichBindingKind::Duplex => "duplex",
            RichBindingKind::Top => "top",
            RichBindingKind::BookFold => "bookfold",
        },
        gutter: binding.gutter,
    }
}

fn binding_out(binding: RichBinding) -> Option<BindingOut> {
    (binding != RichBinding::default()).then_some(binding_out_explicit(binding))
}

/// `"pageSetup":{…},` (and `"sectionSetups":[…],` when distinct per-section setups exist) for the open JSON.
pub(crate) fn write_page_setup(out: &mut String, frame: &RichPageFrame) {
    if frame.margins.is_some() || frame.paper.is_some() {
        let setup = PageSetupOut {
            paper: frame.paper.map(|p| PaperOut {
                width: p.width,
                height: p.height,
            }),
            margins: frame.margins.map(|m| MarginsOut {
                top: m.top,
                bottom: m.bottom,
                header: m.header,
                footer: m.footer,
                left: m.left,
                right: m.right,
            }),
            binding: binding_out(frame.binding),
        };
        out.push_str("\"pageSetup\":");
        push_json(out, &setup);
        out.push(',');
    }
    if !frame.section_setups.is_empty() {
        out.push_str("\"sectionSetups\":[");
        for (idx, sec) in frame.section_setups.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push('{');
            let mut need_comma = false;
            if let Some(p) = sec.paper {
                out.push_str("\"paper\":");
                push_json(
                    out,
                    &PaperOut {
                        width: p.width,
                        height: p.height,
                    },
                );
                need_comma = true;
            }
            if let Some(m) = sec.margins {
                if need_comma {
                    out.push(',');
                }
                out.push_str("\"margins\":");
                push_json(
                    out,
                    &MarginsOut {
                        top: m.top,
                        bottom: m.bottom,
                        header: m.header,
                        footer: m.footer,
                        left: m.left,
                        right: m.right,
                    },
                );
                need_comma = true;
            }
            if let Some(raw_b) = sec.binding {
                if raw_b != frame.binding || raw_b != RichBinding::default() {
                    if need_comma {
                        out.push(',');
                    }
                    out.push_str("\"binding\":");
                    push_json(out, &binding_out_explicit(raw_b));
                    need_comma = true;
                }
            }
            if let Some(border_opt) = &sec.page_border {
                if need_comma {
                    out.push(',');
                }
                out.push_str("\"pageBorder\":");
                match border_opt {
                    Some(border) => write_page_border_value(out, border),
                    None => out.push_str("null"),
                }
            }
            out.push('}');
        }
        out.push_str("],");
    }
}

fn object<'a>(
    value: &'a easyoffice_formats::StrictJsonValue,
    key: &str,
) -> Result<&'a JsonObject, EasyOfficeError> {
    value
        .as_object()
        .ok_or_else(|| invalid(format!("구조화 저장: '{key}'는 객체여야 합니다.")))
}

fn twips(obj: &JsonObject, key: &str, min: i64, scope: &str) -> Result<u32, EasyOfficeError> {
    opt_bounded(obj, key, min, i64::from(MAX_PAGE_MARGIN_TWIPS))?
        .map(|v| v as u32)
        .ok_or_else(|| invalid(format!("구조화 저장: '{scope}.{key}'가 필요합니다.")))
}

fn parse_paper(obj: &JsonObject) -> Result<RichPaper, EasyOfficeError> {
    Ok(RichPaper {
        width: twips(obj, "width", 1, "pageSetup.paper")?,
        height: twips(obj, "height", 1, "pageSetup.paper")?,
    })
}

fn parse_margins(obj: &JsonObject) -> Result<RichPageMargins, EasyOfficeError> {
    let value = |key: &str| twips(obj, key, 0, "pageSetup.margins");
    let margins = RichPageMargins {
        top: value("top")?,
        bottom: value("bottom")?,
        header: value("header")?,
        footer: value("footer")?,
        left: value("left")?,
        right: value("right")?,
    };
    if margins.header > margins.top || margins.footer > margins.bottom {
        return Err(invalid(
            "구조화 저장: 머리말·꼬리말 간격은 위·아래 여백보다 클 수 없습니다.",
        ));
    }
    Ok(margins)
}

pub(crate) type ParsedSetup = (
    Option<RichPageMargins>,
    Option<RichPaper>,
    RichBinding,
    Vec<RichSectionSetup>,
);

fn parse_section_setups(
    entries: &JsonObject,
    base_paper: Option<RichPaper>,
    base_margins: Option<RichPageMargins>,
    base_binding: RichBinding,
) -> Result<Vec<RichSectionSetup>, EasyOfficeError> {
    let Some(value) = field(entries, "sectionSetups") else {
        return Ok(Vec::new());
    };
    let arr = value
        .as_array()
        .ok_or_else(|| invalid("구조화 저장: 'sectionSetups'는 배열이어야 합니다."))?;
    if arr.len() > MAX_SECTION_BREAKS + 1 {
        return Err(invalid(format!(
            "구조화 저장: 'sectionSetups'는 최대 {}개 구역까지만 허용됩니다.",
            MAX_SECTION_BREAKS + 1
        )));
    }
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = object(item, "sectionSetups[]")?;
        let paper = field(obj, "paper")
            .map(|v| object(v, "sectionSetups.paper").and_then(parse_paper))
            .transpose()?;
        let margins = field(obj, "margins")
            .map(|v| object(v, "sectionSetups.margins").and_then(parse_margins))
            .transpose()?;
        let binding = field(obj, "binding")
            .map(|v| object(v, "sectionSetups.binding").and_then(parse_binding))
            .transpose()?;
        let page_border = match easyoffice_formats::StrictJsonValue::get_field(obj, "pageBorder") {
            None => None,
            Some(easyoffice_formats::StrictJsonValue::Null) => Some(None),
            Some(v) => Some(Some(parse_page_border_obj(v, "sectionSetups.pageBorder")?)),
        };
        let eff_p = paper.or(base_paper);
        let eff_m = margins.or(base_margins);
        let eff_b = binding.unwrap_or(base_binding);
        if let (Some(p), Some(m)) = (eff_p, eff_m) {
            if !p.holds_bound(&m, eff_b) {
                return Err(invalid(format!(
                    "구조화 저장: 구역 {}의 여백이 커서 본문이 남지 않습니다.",
                    idx + 1
                )));
            }
        }
        let sec = RichSectionSetup {
            paper,
            margins,
            binding,
            page_border,
        }
        .checked()
        .ok_or_else(|| {
            invalid(format!(
                "구조화 저장: 구역 {}의 쪽 설정이 허용 범위를 벗어났습니다.",
                idx + 1
            ))
        })?;
        out.push(sec);
    }
    Ok(out)
}

/// The `"pageSetup"` and `"sectionSetups"` of a document payload.
pub(crate) fn parse_page_setup(entries: &JsonObject) -> Result<ParsedSetup, EasyOfficeError> {
    let (margins, paper, binding) = match field(entries, "pageSetup") {
        None => (None, None, RichBinding::default()),
        Some(value) => {
            let setup = object(value, "pageSetup")?;
            let paper = field(setup, "paper")
                .map(|v| object(v, "pageSetup.paper").and_then(parse_paper))
                .transpose()?;
            let margins = field(setup, "margins")
                .map(|v| object(v, "pageSetup.margins").and_then(parse_margins))
                .transpose()?;
            let binding = field(setup, "binding")
                .map(|v| object(v, "pageSetup.binding").and_then(parse_binding))
                .transpose()?
                .unwrap_or_default();
            if let (Some(p), Some(m)) = (paper, margins) {
                if !p.holds_bound(&m, binding) {
                    return Err(invalid("구조화 저장: 여백이 커서 본문이 남지 않습니다."));
                }
            }
            (margins, paper, binding)
        }
    };
    let section_setups = parse_section_setups(entries, paper, margins, binding)?;
    Ok((margins, paper, binding, section_setups))
}

fn parse_binding(obj: &JsonObject) -> Result<RichBinding, EasyOfficeError> {
    let kind = match crate::convert_structured::opt_str(obj, "kind")? {
        Some("single") | None => RichBindingKind::Single,
        Some("duplex") => RichBindingKind::Duplex,
        Some("top") => RichBindingKind::Top,
        Some("bookfold") => RichBindingKind::BookFold,
        Some(_) => {
            return Err(invalid(
                "구조화 저장: 'pageSetup.binding.kind'가 올바르지 않습니다.",
            ))
        }
    };
    let gutter =
        opt_bounded(obj, "gutter", 0, i64::from(MAX_PAGE_MARGIN_TWIPS))?.unwrap_or(0) as u32;
    Ok(RichBinding { kind, gutter })
}
