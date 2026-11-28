//! Cleanroom ISO 32000-1 §7.9.6 & §7.11.4 `/EmbeddedFiles` name tree reader and merger (PD-266).
//!
//! Reads `/Catalog /Names /EmbeddedFiles` via [`crate::pdf_edit_tree`], keeps bounded `/EF` file
//! specifications intact, disambiguates duplicate names across merged sources with encoding-matched
//! `\x01` suffixes, and emits a flat sorted `/Names` array.

use crate::pdf_edit_budget::MAX_ATTACHMENTS;
use crate::pdf_edit_preserve::decode_pdf_text;
use crate::pdf_edit_tree::{self as tree, Entries, Key, KeyKind};
use crate::pdf_edit_value::{Budget, Value};
use hayro_syntax::object::{Dict, ObjRef, Object};
use hayro_syntax::Pdf as ReadPdf;
use pdf_writer::Ref;
use std::collections::{HashMap, HashSet};

const WHAT: &str = "첨부 파일";
const TREE: &str = "첨부 파일 이름 트리";
/// Longest attachment name used for sorting and for telling names apart (characters).
const MAX_NAME_CHARS: usize = 256;

/// One attachment: its name in the tree (the bytes as the file has them, and the text they stand
/// for) and its file specification (a reference or a direct dictionary).
#[derive(Debug)]
pub struct Attachment {
    raw: Vec<u8>,
    name: String,
    spec: Value,
}

impl Attachment {
    /// The same with the references swapped for those of the result.
    pub fn translate(&self, map: &dyn Fn(ObjRef) -> Option<Ref>) -> Self {
        Self {
            raw: self.raw.clone(),
            name: self.name.clone(),
            spec: self.spec.translate(map),
        }
    }

    /// The file specification, whose references are the objects to copy.
    pub fn spec(&self) -> &Value {
        &self.spec
    }

    /// Appends `times` encoding-matched disambiguator suffixes (`0x00, 0x01` for UTF-16BE,
    /// `0x01` otherwise) to derive a distinct name-tree key preserving original bytes.
    fn with_disambiguator(&mut self, original: &Self, times: usize) {
        self.name = format!("{}{}", original.name, "\u{1}".repeat(times));
        self.raw = original.raw.clone();
        if original.raw.starts_with(&[0xFE, 0xFF]) {
            self.raw.reserve(times * 2);
            for _ in 0..times {
                self.raw.extend_from_slice(&[0x00, 0x01]);
            }
        } else {
            self.raw.resize(self.raw.len() + times, 0x01);
        }
    }
}

/// The sentence for more attachments in all the sources of a result than a source may list.
pub fn too_many_in_all() -> String {
    format!("{WHAT}의 합계가 한도({MAX_ATTACHMENTS})를 초과합니다.")
}

fn is_dict(object: &Object<'_>) -> bool {
    matches!(object, Object::Dict(_))
}

/// The attachments of `pdf`.
pub fn read(pdf: &ReadPdf, budget: &mut Budget) -> Result<Vec<Attachment>, String> {
    let xref = pdf.xref();
    let Some(root) = xref
        .get::<Dict<'_>>(xref.root_id())
        .and_then(|catalog| tree::child(pdf, &catalog, b"Names"))
        .and_then(|(_, names)| tree::child(pdf, &names, b"EmbeddedFiles"))
    else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for entry in Entries::new(pdf, root, KeyKind::Text, is_dict, MAX_ATTACHMENTS) {
        let entry = entry.map_err(|why| why.sentence(TREE))?;
        if found.len() >= MAX_ATTACHMENTS {
            return Err(format!(
                "{WHAT}의 수가 한도({MAX_ATTACHMENTS})를 초과합니다."
            ));
        }
        let Key::Text(raw) = entry.key else {
            continue;
        };
        let spec = Value::read(&entry.value, budget)
            .map_err(|refused| refused.sentence("첨부 파일 정보"))?;
        found.push(Attachment {
            name: decode_pdf_text(&raw, false, MAX_NAME_CHARS),
            raw,
            spec,
        });
    }
    Ok(found)
}

/// Builds the merged `/Names << /EmbeddedFiles << /Names [...] >> >>` dictionary in decoded-key
/// sort order per ISO 32000-1 §7.9.6, returning `None` when empty.
pub fn combine(lists: Vec<Vec<Attachment>>) -> Option<Value> {
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut suffix_counts: HashMap<String, usize> = HashMap::new();
    let mut merged: Vec<Attachment> = Vec::new();
    for mut item in lists.into_iter().flatten() {
        if seen_names.contains(&item.name) {
            let base = Attachment {
                raw: item.raw.clone(),
                name: item.name.clone(),
                spec: Value::Null,
            };
            let count = suffix_counts.entry(base.name.clone()).or_insert(0);
            loop {
                *count += 1;
                item.with_disambiguator(&base, *count);
                if !seen_names.contains(&item.name) {
                    break;
                }
            }
        }
        seen_names.insert(item.name.clone());
        merged.push(item);
    }
    if merged.is_empty() {
        return None;
    }
    merged.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.raw.cmp(&b.raw)));
    let pairs = merged
        .into_iter()
        .flat_map(|item| [Value::Str(item.raw), item.spec])
        .collect();
    let tree = Value::Dict(vec![(b"Names".to_vec(), Value::Array(pairs))]);
    Some(Value::Dict(vec![(b"EmbeddedFiles".to_vec(), tree)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attachment(name: &str) -> Attachment {
        Attachment {
            raw: name.as_bytes().to_vec(),
            name: name.to_string(),
            spec: Value::Ref(ObjRef::new(7, 0)),
        }
    }

    fn keys(joined: &Value) -> Vec<Vec<u8>> {
        joined
            .get(b"EmbeddedFiles")
            .and_then(|tree| tree.get(b"Names"))
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .step_by(2)
            .map(|key| match key {
                Value::Str(bytes) => bytes.clone(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn names_are_sorted_and_a_shared_name_is_renamed() {
        let joined = combine(vec![
            vec![attachment("b"), attachment("a")],
            vec![attachment("a")],
        ])
        .unwrap();
        assert_eq!(
            keys(&joined),
            [b"a".to_vec(), b"a\x01".to_vec(), b"b".to_vec()]
        );
        assert!(combine(vec![Vec::new()]).is_none());
    }

    #[test]
    fn a_renamed_name_that_is_taken_too_is_renamed_again() {
        // Three files with the same name, and a fourth that already has the name the second gets.
        let joined = combine(vec![
            vec![attachment("a")],
            vec![attachment("a")],
            vec![attachment("a\u{1}")],
            vec![attachment("a")],
        ])
        .unwrap();
        assert_eq!(
            keys(&joined),
            [
                b"a".to_vec(),
                b"a\x01".to_vec(),
                b"a\x01\x01".to_vec(),
                b"a\x01\x01\x01".to_vec()
            ]
        );
    }

    #[test]
    fn many_files_with_one_name_are_renamed_without_a_search_for_each_name() {
        let lists: Vec<Vec<Attachment>> = (0..MAX_ATTACHMENTS)
            .map(|_| vec![attachment("a")])
            .collect();
        let started = std::time::Instant::now();
        let joined = combine(lists).unwrap();
        let all = keys(&joined);
        assert_eq!(all.len(), MAX_ATTACHMENTS);
        assert_eq!(all.last().map(Vec::len), Some(MAX_ATTACHMENTS));
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_utf16_name_is_renamed_in_its_own_encoding() {
        let mut korean = attachment("x");
        korean.raw = vec![0xFE, 0xFF, 0xD5, 0x5C];
        korean.name = "한".to_string();
        let mut same = attachment("x");
        same.raw = korean.raw.clone();
        same.name = korean.name.clone();
        let joined = combine(vec![vec![korean], vec![same]]).unwrap();
        assert_eq!(
            keys(&joined),
            [
                vec![0xFE, 0xFF, 0xD5, 0x5C],
                vec![0xFE, 0xFF, 0xD5, 0x5C, 0x00, 0x01]
            ]
        );
    }
}
