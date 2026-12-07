//! Worksheet XML post-`<sheetData>` slicing and relationship-id extraction helpers for
//! `xlsx_drawings.rs`.

use crate::sheet_styling::xlsx_charts::local_name;
use crate::xml_stream::{unescape_cow, Attrs};

fn is_sheet_data_name(name: &[u8]) -> bool {
    if name == b"sheetData" {
        return true;
    }
    let Some(prefix) = name.strip_suffix(b":sheetData") else {
        return false;
    };
    !prefix.is_empty()
        && prefix
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn scan_xml_tag_end(bytes: &[u8], start: usize) -> Option<(usize, bool)> {
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'>' => {
                    let self_closing = i > start + 1 && bytes[i - 1] == b'/';
                    return Some((i + 1, self_closing));
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

enum MarkupSkip {
    NotSpecial,
    Advanced(usize),
    Unclosed,
}

fn skip_special_markup(xml: &str, start: usize) -> MarkupSkip {
    let rest = &xml[start..];
    let marker = if rest.starts_with("<!--") {
        Some("-->")
    } else if rest.starts_with("<![CDATA[") {
        Some("]]>")
    } else if rest.starts_with("<?") {
        Some("?>")
    } else if rest.starts_with("<!") {
        Some(">")
    } else {
        None
    };
    let Some(end_marker) = marker else {
        return MarkupSkip::NotSpecial;
    };
    match rest.find(end_marker) {
        Some(off) => MarkupSkip::Advanced(start + off + end_marker.len()),
        None => MarkupSkip::Unclosed,
    }
}

fn find_closing_sheet_data(xml: &str, mut pos: usize, open_name: &str) -> Option<usize> {
    let rest = &xml[pos..];
    if !rest.contains("<!--") && !rest.contains("<![CDATA[") {
        for (idx, _) in rest.match_indices(open_name) {
            let before = &rest.as_bytes()[..idx];
            if before.len() < 2
                || before[before.len() - 2] != b'<'
                || before[before.len() - 1] != b'/'
            {
                continue;
            }
            let after = &rest[idx + open_name.len()..];
            let Some(gt) = after.find('>') else {
                continue;
            };
            if after[..gt].bytes().all(|b| b.is_ascii_whitespace()) {
                return Some(pos + idx + open_name.len() + gt + 1);
            }
        }
        return None;
    }
    let bytes = xml.as_bytes();
    let name_bytes = open_name.as_bytes();
    while let Some(rel) = xml[pos..].find('<') {
        let tag_start = pos + rel;
        match skip_special_markup(xml, tag_start) {
            MarkupSkip::Advanced(next) => {
                pos = next;
                continue;
            }
            MarkupSkip::Unclosed => return None,
            MarkupSkip::NotSpecial => {}
        }
        if bytes.get(tag_start + 1) == Some(&b'/') {
            let after_slash = tag_start + 2;
            let gt_rel = xml[after_slash..].find('>')?;
            let close_name = xml[after_slash..after_slash + gt_rel]
                .trim_end_matches(|c: char| c.is_ascii_whitespace());
            if close_name.as_bytes() == name_bytes {
                return Some(after_slash + gt_rel + 1);
            }
            pos = after_slash + gt_rel + 1;
            continue;
        }
        let (after_gt, _) = scan_xml_tag_end(bytes, tag_start)?;
        pos = after_gt;
    }
    None
}

/// Returns the worksheet XML slice immediately following `</[prefix:]sheetData>` or
/// `<[prefix:]sheetData .../>` so post-data elements (`<drawing>`, `<picture>`) can be scanned
/// without burning `MAX_DRAWING_XML_EVENTS` on large `<sheetData>` bodies.
pub(super) fn sheet_post_data_tail(sheet_xml: &str) -> &str {
    let bytes = sheet_xml.as_bytes();
    let mut pos = 0;
    while let Some(rel) = sheet_xml[pos..].find('<') {
        let tag_start = pos + rel;
        match skip_special_markup(sheet_xml, tag_start) {
            MarkupSkip::Advanced(next) => {
                pos = next;
                continue;
            }
            MarkupSkip::Unclosed => break,
            MarkupSkip::NotSpecial => {}
        }
        if bytes.get(tag_start + 1) == Some(&b'/') {
            let Some(gt_rel) = sheet_xml[tag_start + 2..].find('>') else {
                break;
            };
            pos = tag_start + 2 + gt_rel + 1;
            continue;
        }
        let name_start = tag_start + 1;
        let mut name_end = name_start;
        while name_end < bytes.len()
            && !matches!(bytes[name_end], b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n')
        {
            name_end += 1;
        }
        let Some((after_gt, self_closing)) = scan_xml_tag_end(bytes, tag_start) else {
            break;
        };
        let tag_name = &sheet_xml[name_start..name_end];
        if is_sheet_data_name(tag_name.as_bytes()) {
            if self_closing {
                return &sheet_xml[after_gt..];
            }
            if let Some(end_pos) = find_closing_sheet_data(sheet_xml, after_gt, tag_name) {
                return &sheet_xml[end_pos..];
            }
            return sheet_xml;
        }
        pos = after_gt;
    }
    sheet_xml
}

pub(super) fn rel_id_attr(attrs: &Attrs<'_>) -> Option<String> {
    attrs
        .get("r:id")
        .or_else(|| attrs.get("id"))
        .or_else(|| {
            attrs
                .iter_raw()
                .find(|(k, _)| local_name(k) == "id")
                .map(|(_, v)| unescape_cow(v))
        })
        .map(|s| s.into_owned())
        .filter(|s| !s.trim().is_empty())
}
