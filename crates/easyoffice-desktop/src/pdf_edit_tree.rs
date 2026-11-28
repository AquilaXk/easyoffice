//! Cleanroom iterative reader for ISO 32000-1 §7.9.6 name trees and §7.9.7 number trees (PD-266).
//!
//! Enforces strict traversal bounds across `/Kids`, `/Names`, and `/Nums`: ancestor-stack cycle
//! detection, maximum depth (`MAX_OUTLINE_DEPTH`), and node/item visit ceilings
//! (`MAX_NAME_TREE_NODES`) failing closed on crafted or circular tree structures.

use crate::pdf_edit_budget::{MAX_NAME_TREE_NODES, MAX_OUTLINE_DEPTH};
use hayro_syntax::object::{Array, Dict, MaybeRef, Object, ObjectIdentifier};
use hayro_syntax::Pdf as ReadPdf;

/// Why a tree walk was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Deep,
    Nodes,
    Cycle,
}

impl Refused {
    /// Human-readable message naming the rejected tree (`what`, e.g. "페이지 레이블 트리").
    pub fn sentence(self, what: &str) -> String {
        match self {
            Self::Deep => format!("{what}가 허용 깊이({MAX_OUTLINE_DEPTH}단계)를 초과합니다."),
            Self::Nodes => format!("{what}의 노드 수가 한도({MAX_NAME_TREE_NODES})를 초과합니다."),
            Self::Cycle => format!("{what}에 순환 참조가 있습니다."),
        }
    }
}

/// Tree key encoding: byte strings for name trees (§7.9.6) or integers for number trees (§7.9.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Text,
    Number,
}

impl KeyKind {
    fn items_key(self) -> &'static [u8] {
        match self {
            Self::Text => b"Names",
            Self::Number => b"Nums",
        }
    }
}

/// A decoded entry key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Text(Vec<u8>),
    Number(i64),
}

/// One key-value pair yielded in tree traversal order (preserving indirect values as `MaybeRef`).
pub struct Entry<'a> {
    pub key: Key,
    pub value: MaybeRef<Object<'a>>,
}

/// A resolved tree dictionary along with its source object identifier, if indirect.
pub type Reached<'a> = (Option<ObjectIdentifier>, Dict<'a>);

/// Resolves dictionary `key` inside `parent`, preserving its indirect object identifier if any.
pub fn child<'a>(pdf: &'a ReadPdf, parent: &Dict<'a>, key: &[u8]) -> Option<Reached<'a>> {
    resolve(pdf, &parent.get_raw::<Object<'a>>(key)?)
}

fn clone_raw<'a>(raw: &MaybeRef<Object<'a>>) -> MaybeRef<Object<'a>> {
    match raw {
        MaybeRef::Ref(r) => MaybeRef::Ref(*r),
        MaybeRef::NotRef(object) => MaybeRef::NotRef(object.clone()),
    }
}

fn resolve<'a>(pdf: &'a ReadPdf, raw: &MaybeRef<Object<'a>>) -> Option<Reached<'a>> {
    match raw {
        MaybeRef::Ref(r) => {
            let id = ObjectIdentifier::from(*r);
            match pdf.xref().get::<Object<'a>>(id)? {
                Object::Dict(dict) => Some((Some(id), dict)),
                _ => None,
            }
        }
        MaybeRef::NotRef(Object::Dict(dict)) => Some((None, dict.clone())),
        MaybeRef::NotRef(_) => None,
    }
}

struct NodeFrame<'a> {
    id: Option<ObjectIdentifier>,
    items: Vec<MaybeRef<Object<'a>>>,
    item_pos: usize,
    kids: Vec<MaybeRef<Object<'a>>>,
    kid_pos: usize,
}

/// Depth-first pre-order iterator over leaf entries in an ISO 32000-1 name or number tree.
pub struct Entries<'a> {
    pdf: &'a ReadPdf,
    kind: KeyKind,
    value_valid: fn(&Object<'_>) -> bool,
    max_items: usize,
    root: Option<Reached<'a>>,
    stack: Vec<NodeFrame<'a>>,
    visited_nodes: usize,
    started: bool,
    failed: bool,
}

impl<'a> Entries<'a> {
    /// Creates an iterator starting at `root`, rejecting nodes whose `/Kids` or `/Names`/`/Nums`
    /// exceed `MAX_NAME_TREE_NODES` or `max_items`.
    pub fn new(
        pdf: &'a ReadPdf,
        root: Reached<'a>,
        kind: KeyKind,
        value_valid: fn(&Object<'_>) -> bool,
        max_items: usize,
    ) -> Self {
        Self {
            pdf,
            kind,
            value_valid,
            max_items,
            root: Some(root),
            stack: Vec::new(),
            visited_nodes: 0,
            started: false,
            failed: false,
        }
    }

    fn is_tree_node(&self, dict: &Dict<'a>) -> bool {
        dict.contains_key(b"Kids") || dict.contains_key(self.kind.items_key())
    }

    fn push_node(&mut self, (id, dict): Reached<'a>) -> Result<(), Refused> {
        self.visited_nodes += 1;
        if self.visited_nodes > MAX_NAME_TREE_NODES {
            return Err(Refused::Nodes);
        }
        if self.stack.len() >= MAX_OUTLINE_DEPTH {
            return Err(Refused::Deep);
        }
        if let Some(oid) = id {
            if self.stack.iter().any(|frame| frame.id == Some(oid)) {
                return Err(Refused::Cycle);
            }
        }
        let kids = match dict.get::<Array<'a>>(b"Kids") {
            Some(arr) => {
                let collected: Vec<_> = arr.raw_iter().take(MAX_NAME_TREE_NODES + 1).collect();
                if collected.len() > MAX_NAME_TREE_NODES {
                    return Err(Refused::Nodes);
                }
                collected
            }
            None => Vec::new(),
        };
        let items = dict
            .get::<Array<'a>>(self.kind.items_key())
            .map(|arr| arr.raw_iter().take(self.max_items * 2 + 2).collect())
            .unwrap_or_default();
        self.stack.push(NodeFrame {
            id,
            items,
            item_pos: 0,
            kids,
            kid_pos: 0,
        });
        Ok(())
    }

    fn parse_key(&self, raw: &MaybeRef<Object<'a>>) -> Option<Key> {
        let obj = self.resolve_raw(raw)?;
        match (self.kind, obj) {
            (KeyKind::Text, Object::String(text)) => Some(Key::Text(text.as_bytes().to_vec())),
            (KeyKind::Number, Object::Number(number)) => Some(Key::Number(number.as_i64())),
            _ => None,
        }
    }

    fn resolve_raw(&self, raw: &MaybeRef<Object<'a>>) -> Option<Object<'a>> {
        match raw {
            MaybeRef::NotRef(object) => Some(object.clone()),
            MaybeRef::Ref(r) => self.pdf.xref().get::<Object<'a>>((*r).into()),
        }
    }

    fn step(&mut self) -> Result<Option<Entry<'a>>, Refused> {
        if !self.started {
            self.started = true;
            let Some(root) = self.root.take() else {
                return Ok(None);
            };
            if self.is_tree_node(&root.1) {
                self.push_node(root)?;
            } else {
                return Ok(None);
            }
        }

        while !self.stack.is_empty() {
            let next_pair = {
                let frame = self.stack.last_mut().expect("stack non-empty");
                if frame.item_pos + 1 < frame.items.len() {
                    let k_raw = clone_raw(&frame.items[frame.item_pos]);
                    let v_raw = clone_raw(&frame.items[frame.item_pos + 1]);
                    frame.item_pos += 2;
                    Some(Ok((k_raw, v_raw)))
                } else if frame.kid_pos < frame.kids.len() {
                    let kid_raw = clone_raw(&frame.kids[frame.kid_pos]);
                    frame.kid_pos += 1;
                    Some(Err(kid_raw))
                } else {
                    None
                }
            };

            match next_pair {
                Some(Ok((k_raw, v_raw))) => {
                    if let Some(key) = self.parse_key(&k_raw) {
                        if self
                            .resolve_raw(&v_raw)
                            .is_some_and(|resolved| (self.value_valid)(&resolved))
                        {
                            return Ok(Some(Entry { key, value: v_raw }));
                        }
                    }
                }
                Some(Err(kid_raw)) => {
                    if let Some(kid) = resolve(self.pdf, &kid_raw) {
                        if self.is_tree_node(&kid.1) {
                            self.push_node(kid)?;
                        }
                    }
                }
                None => {
                    self.stack.pop();
                }
            }
        }
        Ok(None)
    }
}

impl<'a> Iterator for Entries<'a> {
    type Item = Result<Entry<'a>, Refused>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.failed {
            return None;
        }
        match self.step() {
            Ok(entry) => entry.map(Ok),
            Err(refused) => {
                self.failed = true;
                Some(Err(refused))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf_edit_fixtures::hand_written_with_xref;
    use std::sync::Arc;

    fn is_dict(object: &Object<'_>) -> bool {
        matches!(object, Object::Dict(_))
    }

    /// The numbers of a `/Nums` tree whose root is object 5 of a file with `objects` from 5 on.
    fn numbers(objects: &[&str]) -> Result<Vec<i64>, Refused> {
        let mut all = vec![
            (1, "<< /Type /Catalog /Pages 2 0 R /T 5 0 R >>".to_string()),
            (2, "<< /Type /Pages /Kids [] /Count 0 >>".to_string()),
            (3, "null".to_string()),
            (4, "null".to_string()),
        ];
        all.extend((5u32..).zip(objects.iter().map(|o| (*o).to_string())));
        let pdf = ReadPdf::new(Arc::new(hand_written_with_xref(&all, ""))).unwrap();
        let catalog = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id()).unwrap();
        let root = child(&pdf, &catalog, b"T").unwrap();
        Entries::new(&pdf, root, KeyKind::Number, is_dict, 64)
            .map(|entry| {
                entry.map(|entry| match entry.key {
                    Key::Number(n) => n,
                    Key::Text(_) => -1,
                })
            })
            .collect()
    }

    #[test]
    fn entries_come_in_the_order_of_the_tree_across_kids() {
        let tree = [
            "<< /Kids [6 0 R 7 0 R] >>",
            "<< /Nums [1 << >> 2 << >>] >>",
            "<< /Kids [8 0 R] >>",
            "<< /Nums [5 << >> 7 << >>] >>",
        ];
        assert_eq!(numbers(&tree), Ok(vec![1, 2, 5, 7]));
    }

    #[test]
    fn nodes_and_entries_that_are_wrong_are_skipped() {
        // A kid that is no dictionary, a node without entries, a key of the wrong type and a value
        // that is no dictionary.
        let tree = [
            "<< /Kids [99 0 R 6 0 R 7 0 R 8 0 R] >>",
            "<< /Foo 1 >>",
            "<< /Nums [(x) << >> 3 5 4 << >>] >>",
            "<< /Nums [9 << >>] >>",
        ];
        assert_eq!(numbers(&tree), Ok(vec![4, 9]));
        assert_eq!(numbers(&["<< /Nums [] >>"]), Ok(vec![]));
    }

    #[test]
    fn a_loop_nesting_and_a_width_past_the_limits_are_refused() {
        assert_eq!(numbers(&["<< /Kids [5 0 R] >>"]), Err(Refused::Cycle));
        let a_chain: Vec<String> = (0..=MAX_OUTLINE_DEPTH)
            .map(|n| format!("<< /Kids [{} 0 R] >>", 6 + n))
            .collect();
        let refs: Vec<&str> = a_chain.iter().map(String::as_str).collect();
        assert_eq!(numbers(&refs), Err(Refused::Deep));
        let wide = format!("<< /Kids [{}] >>", "6 0 R ".repeat(MAX_NAME_TREE_NODES + 1));
        assert_eq!(
            numbers(&[&wide, "<< /Nums [1 << >>] >>"]),
            Err(Refused::Nodes)
        );
        // A shared kid is not a loop, but every visit counts: a fan of the same node ends in the limit.
        let fan = format!("<< /Kids [{}] >>", "6 0 R ".repeat(MAX_NAME_TREE_NODES));
        assert_eq!(
            numbers(&[&fan, "<< /Nums [1 << >>] >>"]),
            Err(Refused::Nodes)
        );
        assert!(Refused::Cycle
            .sentence("첨부 파일 이름 트리")
            .contains("순환"));
    }
}
