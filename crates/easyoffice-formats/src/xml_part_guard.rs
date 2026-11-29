//! The strict pieces that the checks of a whole XML part share (PD-402 viewProps, PD-406 worksheet extensions): a part that is read,
//! kept and written back as text must be well-formed in the way a parser would take it, and must not be able to carry anything out
//! of its own place. One tokenizer setup and the rules around it, all Fail-Closed:
//!
//! - end names are checked, an end tag with no start is an error, and a `&` that starts no reference is an error ([`strict_reader`]);
//! - a general reference is one of the five predefined ones or a character reference to an XML 1.0 character ([`general_ref_ok`]);
//!   `&foo;` and `&#0;` are refused;
//! - no character outside the XML 1.0 `Char` production, in the text or in the decoded attribute values ([`has_forbidden_char`]);
//! - the XML declaration is accepted only at the very start and in UTF-8 ([`decl_ok`]);
//! - an element stack of namespace declarations ([`Scopes`]): a prefix has to be bound by the element or one above it, a declaration
//!   goes out of scope with its element, and an attribute whose prefix is bound to the relationships namespace is reported, because
//!   it names a part of the package and the text cannot be moved to another package.
//!
//! The tokenizer is the `quick-xml` crate the other readers use (see `xml_stream.rs`).

use quick_xml::events::{BytesDecl, BytesRef, BytesStart};
use quick_xml::reader::Reader;
use quick_xml::XmlVersion;

/// The namespaces whose attributes (`r:id`, `r:embed`, ...) point at a part of the package (strict and transitional).
const RELATIONSHIP_NAMESPACES: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];

/// A tokenizer over `xml` with the checks that make a text well-formed: end names match, no end tag without a start, no loose `&`.
pub(crate) fn strict_reader(xml: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(xml);
    let config = reader.config_mut();
    config.check_end_names = true;
    config.allow_unmatched_ends = false;
    config.allow_dangling_amp = false;
    reader
}

/// XML 1.0 `Char`: tab, line feed, carriage return, U+0020..=U+D7FF, U+E000..=U+FFFD (U+FFFE and U+FFFF are not) and U+10000 up.
pub(crate) const fn is_xml10_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// Whether `text` holds a character that XML 1.0 does not allow (the control characters other than tab, line feed and carriage return).
pub(crate) fn has_forbidden_char(text: &str) -> bool {
    text.chars().any(|c| !is_xml10_char(c))
}

/// A general reference outside an attribute: one of the five predefined ones, or a character reference to an XML 1.0 character.
pub(crate) fn general_ref_ok(r: &BytesRef<'_>) -> bool {
    if r.is_char_ref() {
        return r
            .resolve_char_ref()
            .ok()
            .flatten()
            .is_some_and(is_xml10_char);
    }
    ["amp", "lt", "gt", "quot", "apos"].contains(&&**r)
}

/// An XML declaration that stands at the very start (`at_start`) and says UTF-8 or nothing.
pub(crate) fn decl_ok(d: &BytesDecl<'_>, at_start: bool) -> bool {
    let utf8 = d
        .encoding()
        .is_none_or(|e| e.is_ok_and(|v| v.eq_ignore_ascii_case("utf-8")));
    at_start && utf8
}

/// The attributes of a start tag as `(name, decoded value)`; `None` for a malformed attribute, an unknown or unresolvable reference in a
/// value, or a character no XML 1.0 text may hold.
pub(crate) fn attrs_of(e: &BytesStart<'_>) -> Option<Vec<(String, String)>> {
    e.attributes()
        .map(|a| {
            let a = a.ok()?;
            let value = a.normalized_value(XmlVersion::Implicit1_0).ok()?;
            let name = a.key.as_ref().to_string();
            (!has_forbidden_char(&value) && !has_forbidden_char(&name))
                .then(|| (name, value.into_owned()))
        })
        .collect()
}

/// Why a name is refused by [`Scopes::enter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameProblem {
    /// A prefix that no element up to the root declares.
    Undeclared,
    /// An attribute whose prefix is bound to the relationships namespace.
    Relationship,
}

/// The namespace declarations of the open elements, innermost last.
#[derive(Default)]
pub(crate) struct Scopes {
    open: Vec<Vec<(String, String)>>,
}

impl Scopes {
    /// The namespace `prefix` is bound to here (the empty prefix is the default namespace), `None` when nothing binds it.
    fn resolve(&self, prefix: &str) -> Option<&str> {
        self.open
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev())
            .find(|(bound, _)| bound == prefix)
            .map(|(_, uri)| uri.as_str())
    }

    /// Enters an element named `name` with `attrs`: its own `xmlns` declarations count for itself, its name and its attributes. The
    /// scope stays open until [`Scopes::leave`].
    pub(crate) fn enter(
        &mut self,
        name: &str,
        attrs: &[(String, String)],
    ) -> Result<(), NameProblem> {
        let declared = attrs
            .iter()
            .filter_map(|(k, v)| {
                if k == "xmlns" {
                    Some((String::new(), v.clone()))
                } else {
                    k.strip_prefix("xmlns:").map(|p| (p.to_string(), v.clone()))
                }
            })
            .collect();
        self.open.push(declared);
        let bound =
            |scopes: &Self, prefix: &str| prefix == "xml" || scopes.resolve(prefix).is_some();
        if let Some((prefix, _)) = name.split_once(':') {
            if !bound(self, prefix) {
                return Err(NameProblem::Undeclared);
            }
        }
        for (key, _) in attrs {
            let Some((prefix, _)) = key.split_once(':') else {
                continue;
            };
            if prefix == "xmlns" {
                continue;
            }
            if !bound(self, prefix) {
                return Err(NameProblem::Undeclared);
            }
            if self
                .resolve(prefix)
                .is_some_and(|uri| RELATIONSHIP_NAMESPACES.contains(&uri))
            {
                return Err(NameProblem::Relationship);
            }
        }
        Ok(())
    }

    pub(crate) fn leave(&mut self) {
        self.open.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_characters_of_xml_10() {
        assert!(!has_forbidden_char("a\tb\nc\rd \u{FFFD}\u{10000}"));
        for bad in ["\u{0}", "\u{1}", "\u{B}", "\u{1F}", "\u{FFFE}", "\u{FFFF}"] {
            assert!(has_forbidden_char(&format!("x{bad}y")), "{bad:?}");
        }
    }

    #[test]
    fn a_prefix_is_bound_by_its_own_element_or_one_above_and_only_there() {
        let attrs = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>()
        };
        let mut s = Scopes::default();
        assert_eq!(s.enter("a:root", &attrs(&[("xmlns:a", "urn:a")])), Ok(()));
        assert_eq!(s.enter("a:child", &[]), Ok(()));
        s.leave();
        assert_eq!(s.enter("b:child", &attrs(&[("xmlns:b", "urn:b")])), Ok(()));
        assert_eq!(s.enter("b:inner", &[]), Ok(()));
        s.leave();
        s.leave();
        assert_eq!(
            s.enter("b:later", &[]),
            Err(NameProblem::Undeclared),
            "the declaration went out of scope with its element"
        );
        let mut s = Scopes::default();
        assert_eq!(
            s.enter("x", &attrs(&[("u:attr", "1")])),
            Err(NameProblem::Undeclared)
        );
        let mut s = Scopes::default();
        assert_eq!(
            s.enter(
                "x",
                &attrs(&[("xml:lang", "ko"), ("xmlns:q", "urn:q"), ("q:a", "1")])
            ),
            Ok(())
        );
    }

    #[test]
    fn a_relationship_attribute_is_found_under_any_prefix() {
        let mut s = Scopes::default();
        let attrs = vec![
            (
                "xmlns:rel".to_string(),
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_string(),
            ),
            ("rel:id".to_string(), "x".to_string()),
        ];
        assert_eq!(s.enter("e", &attrs), Err(NameProblem::Relationship));
    }
}
