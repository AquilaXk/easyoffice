//! The sources of a document's citations (PD-457): the list a word processor keeps beside the text and the `CITATION` and
//! `BIBLIOGRAPHY` fields point at. DOCX keeps it as a custom XML part (`customXml/item1.xml`) whose root is `b:Sources`
//! of the bibliography schema (ECMA-376-1 Part 1, 22.6 "Bibliography"); the other formats do not carry it.
//!
//! A file's list is untrusted: at most [`MAX_SOURCES`] sources of at most [`MAX_AUTHORS`] authors are taken, every text is
//! bounded and free of control characters, a tag is a short word that no earlier source has, and an element that is not one of
//! the listed fields is left out (fail-closed: what is refused is counted and reported as a warning of the open). Every
//! string that goes into the part is escaped.

use crate::xml_stream::{attr, local_name, XmlEvent, XmlReader};
use crate::{EasyOfficeError, XmlSanitizer};

/// Most sources a document keeps.
pub const MAX_SOURCES: usize = 500;
/// Most authors of one source.
pub const MAX_AUTHORS: usize = 20;
/// Longest text of a field, in characters.
pub const MAX_FIELD_CHARS: usize = 512;
/// Longest part of a name (last, first, middle), in characters.
pub const MAX_NAME_CHARS: usize = 128;
/// Longest tag of a source (the word a `CITATION` field names), in characters.
pub const MAX_TAG_CHARS: usize = 40;
/// Most XML events of the part that are read before the rest is left out.
const MAX_PART_EVENTS: usize = 200_000;
/// The style a list gets when the file names none.
pub const DEFAULT_STYLE: &str = "APA";

/// The namespace of the bibliography schema.
const NAMESPACE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
/// The item id of the part (any GUID is valid; one value keeps the package the same for the same list).
const ITEM_ID: &str = "{B8B1E43C-6B9B-4A5C-9F25-3C1D2E7A4B10}";
const ITEM_PART: &str = "customXml/item1.xml";
const PROPS_PART: &str = "customXml/itemProps1.xml";
const ITEM_RELS_PART: &str = "customXml/_rels/item1.xml.rels";
/// The relationship id of the part in `word/_rels/document.xml.rels`.
const DOCUMENT_REL_ID: &str = "rIdBib1";

/// `b:SourceType` values of the schema (a value not listed reads as [`MISC_TYPE`]).
pub const SOURCE_TYPES: [&str; 17] = [
    "Book",
    "BookSection",
    "JournalArticle",
    "ArticleInAPeriodical",
    "ConferenceProceedings",
    "Report",
    "SoundRecording",
    "Performance",
    "Art",
    "DocumentFromInternetSite",
    "InternetSite",
    "Film",
    "Interview",
    "Patent",
    "ElectronicSource",
    "Case",
    "Misc",
];
pub const MISC_TYPE: &str = "Misc";

/// The text fields a source keeps, as the elements of the schema name them.
pub const FIELD_NAMES: [&str; 25] = [
    "Title",
    "Year",
    "Month",
    "Day",
    "Publisher",
    "City",
    "StateProvince",
    "CountryRegion",
    "Edition",
    "Volume",
    "Issue",
    "Pages",
    "URL",
    "JournalName",
    "PeriodicalTitle",
    "BookTitle",
    "ConferenceName",
    "Institution",
    "ReportType",
    "ProductionCompany",
    "InternetSiteTitle",
    "YearAccessed",
    "MonthAccessed",
    "DayAccessed",
    "Comments",
];

/// The styles of the list as `(name, SelectedStyle path of the DOCX part)`.
const STYLES: [(&str, &str); 4] = [
    ("APA", "\\APA.XSL"),
    ("MLA", "\\MLA.XSL"),
    ("Chicago", "\\Chicago.XSL"),
    ("IEEE", "\\IEEE2006OfficeOnline.xsl"),
];

/// One person of the authors of a source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichPerson {
    pub last: String,
    pub first: String,
    pub middle: String,
}

/// One source: its tag, its type, who wrote it (people, or one organization) and its text fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RichSource {
    pub tag: String,
    pub source_type: String,
    pub authors: Vec<RichPerson>,
    /// The organization that wrote it (`b:Corporate`), used when `authors` is empty.
    pub corporate: Option<String>,
    /// `(element name of FIELD_NAMES, text)` in the order the file had them; a name appears once.
    pub fields: Vec<(String, String)>,
}

impl RichSource {
    /// The text of a field, if the source has it.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// The list of sources of a document and the style its bibliography is written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichBibliography {
    pub style: String,
    pub sources: Vec<RichSource>,
}

/// A tag as a `CITATION` field takes it: 1 to [`MAX_TAG_CHARS`] letters, digits, underscores or hyphens.
pub fn safe_tag(tag: &str) -> Option<&str> {
    let valid = !tag.is_empty()
        && tag.chars().count() <= MAX_TAG_CHARS
        && tag
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    valid.then_some(tag)
}

/// A text as the list keeps it: at most `max` characters and no control character.
fn safe_text(text: &str, max: usize) -> Option<&str> {
    (text.chars().count() <= max && !text.chars().any(char::is_control)).then_some(text)
}

fn known_type(name: &str) -> &str {
    SOURCE_TYPES
        .iter()
        .find(|known| **known == name)
        .copied()
        .unwrap_or(MISC_TYPE)
}

/// What the part of a file gave: the list, and how many sources and fields were left out.
#[derive(Debug)]
pub struct ParsedBibliography {
    pub bibliography: RichBibliography,
    pub dropped_sources: usize,
    pub dropped_fields: usize,
}

impl RichBibliography {
    /// The list checked against its bounds, or `None` when one is broken (a save that sends it is refused): a known style,
    /// at most [`MAX_SOURCES`] sources with distinct tags, known types and fields, bounded texts.
    pub fn checked(self) -> Option<Self> {
        let known_style = STYLES.iter().any(|(name, _)| *name == self.style);
        let mut tags = std::collections::HashSet::new();
        let sources_ok = self.sources.len() <= MAX_SOURCES
            && self.sources.iter().all(|s| {
                let mut names = std::collections::HashSet::new();
                safe_tag(&s.tag).is_some()
                    && tags.insert(s.tag.as_str())
                    && SOURCE_TYPES.contains(&s.source_type.as_str())
                    && s.authors.len() <= MAX_AUTHORS
                    && s.authors.iter().all(|p| {
                        [&p.last, &p.first, &p.middle]
                            .iter()
                            .all(|n| safe_text(n, MAX_NAME_CHARS).is_some())
                    })
                    && s.corporate
                        .as_deref()
                        .is_none_or(|c| safe_text(c, MAX_FIELD_CHARS).is_some())
                    && s.fields.iter().all(|(key, value)| {
                        FIELD_NAMES.contains(&key.as_str())
                            && names.insert(key.as_str())
                            && safe_text(value, MAX_FIELD_CHARS).is_some()
                    })
            });
        (known_style && sources_ok).then_some(self)
    }

    /// The list of a `b:Sources` part. `None` when the root is not `Sources`.
    pub(crate) fn parse(xml: &str) -> Result<Option<ParsedBibliography>, EasyOfficeError> {
        let mut state = Parse::default();
        for (index, event) in XmlReader::new(xml).enumerate() {
            if index >= MAX_PART_EVENTS {
                state.truncated = true;
                break;
            }
            match event? {
                XmlEvent::Start { name, attrs } => {
                    let name = local_name(name);
                    if state.path.is_empty() {
                        if name != "Sources" {
                            return Ok(None);
                        }
                        state.style = attr(&attrs, "StyleName").map(|s| s.into_owned());
                    }
                    state.start(name);
                }
                XmlEvent::End(_) => state.end(),
                XmlEvent::Text(text) => state.text(&text),
            }
        }
        Ok(state.finish())
    }

    /// The part `customXml/item1.xml`: every text is escaped.
    pub(crate) fn to_xml(&self) -> String {
        let style = STYLES
            .iter()
            .find(|(name, _)| *name == self.style)
            .unwrap_or(&STYLES[0]);
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?><b:Sources SelectedStyle=\"{}\" StyleName=\"{}\" Version=\"6\" xmlns:b=\"{NAMESPACE}\" xmlns=\"{NAMESPACE}\">",
            XmlSanitizer::escape(style.1),
            XmlSanitizer::escape(style.0)
        );
        for (order, source) in self.sources.iter().enumerate() {
            push_source(&mut xml, source, order + 1);
        }
        xml.push_str("</b:Sources>");
        xml
    }

    /// The parts a DOCX package adds for the list.
    pub(crate) fn docx_parts(&self) -> DocxBibliographyParts {
        let props = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?><ds:datastoreItem ds:itemID=\"{ITEM_ID}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{NAMESPACE}\"/></ds:schemaRefs></ds:datastoreItem>"
        );
        let item_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps\" Target=\"itemProps1.xml\"/></Relationships>";
        DocxBibliographyParts {
            entries: vec![
                (ITEM_PART.to_string(), self.to_xml().into_bytes()),
                (PROPS_PART.to_string(), props.into_bytes()),
                (ITEM_RELS_PART.to_string(), item_rels.as_bytes().to_vec()),
            ],
            document_relationship: format!(
                "<Relationship Id=\"{DOCUMENT_REL_ID}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml\" Target=\"../{ITEM_PART}\"/>"
            ),
            content_type_override: "<Override PartName=\"/customXml/itemProps1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.customXmlProperties+xml\"/>".to_string(),
        }
    }
}

/// Most bytes of custom XML items that are looked at for a list of sources before the search stops (the items before the list
/// count, so a package of many large items cannot make the open read them all).
const MAX_SEARCH_BYTES: usize = 8 * 1024 * 1024;

const MSG_UNREADABLE: &str = "인용 원본 목록을 읽지 못해 불러오지 않았고 저장하면 사라집니다.";
const MSG_NOT_FOUND: &str =
    "사용자 지정 XML이 많아 인용 원본 목록을 찾지 못했고 저장하면 사라집니다.";

/// The list of a DOCX package (`parts` are its checked XML parts) and the warning of the open: a bound left something out, the
/// part of the list cannot be read (the document opens without it), or the search for it met its byte bound.
pub(crate) fn read_docx_bibliography(
    parts: &[(&str, &str)],
) -> (Option<RichBibliography>, Option<String>) {
    let items = parts.iter().filter(|(path, _)| {
        path.strip_prefix("customXml/item").is_some_and(|rest| {
            rest.ends_with(".xml") && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
        })
    });
    let mut read_bytes = 0usize;
    let mut unreadable = false;
    for (_, xml) in items {
        read_bytes = read_bytes.saturating_add(xml.len());
        if read_bytes > MAX_SEARCH_BYTES {
            return (None, Some(MSG_NOT_FOUND.to_string()));
        }
        match RichBibliography::parse(xml) {
            Ok(Some(parsed)) => {
                let warning = (parsed.dropped_sources + parsed.dropped_fields > 0).then(|| {
                    format!(
                        "인용 원본 {}개와 항목 {}개는 한도({MAX_SOURCES}개)를 넘거나 올바르지 않거나 목록이 다루지 않는 것이라 불러오지 않았고 저장하면 사라집니다.",
                        parsed.dropped_sources, parsed.dropped_fields
                    )
                });
                return (Some(parsed.bibliography), warning);
            }
            Ok(None) => {}
            Err(_) => unreadable = true,
        }
    }
    (None, unreadable.then(|| MSG_UNREADABLE.to_string()))
}

/// What the DOCX writer adds to the package for the list.
pub(crate) struct DocxBibliographyParts {
    pub(crate) entries: Vec<(String, Vec<u8>)>,
    pub(crate) document_relationship: String,
    pub(crate) content_type_override: String,
}

fn push_element(xml: &mut String, name: &str, text: &str) {
    xml.push_str(&format!(
        "<b:{name}>{}</b:{name}>",
        XmlSanitizer::escape(text)
    ));
}

fn push_source(xml: &mut String, source: &RichSource, order: usize) {
    xml.push_str("<b:Source>");
    push_element(xml, "Tag", &source.tag);
    push_element(xml, "SourceType", &source.source_type);
    if !source.authors.is_empty() || source.corporate.is_some() {
        xml.push_str("<b:Author><b:Author>");
        if source.authors.is_empty() {
            push_element(xml, "Corporate", source.corporate.as_deref().unwrap_or(""));
        } else {
            xml.push_str("<b:NameList>");
            for person in &source.authors {
                xml.push_str("<b:Person>");
                push_element(xml, "Last", &person.last);
                push_element(xml, "First", &person.first);
                push_element(xml, "Middle", &person.middle);
                xml.push_str("</b:Person>");
            }
            xml.push_str("</b:NameList>");
        }
        xml.push_str("</b:Author></b:Author>");
    }
    for (name, value) in &source.fields {
        push_element(xml, name, value);
    }
    push_element(xml, "RefOrder", &order.to_string());
    xml.push_str("</b:Source>");
}

/// The state of a read of the part: the open elements (local names), the text of the leaf that is open, and what is built.
#[derive(Default)]
struct Parse {
    path: Vec<String>,
    text: Option<String>,
    style: Option<String>,
    source: Option<RichSource>,
    person: Option<RichPerson>,
    sources: Vec<RichSource>,
    dropped_sources: usize,
    dropped_fields: usize,
    truncated: bool,
}

impl Parse {
    fn at(&self, tail: &[&str]) -> bool {
        self.path.len() >= tail.len()
            && self.path[self.path.len() - tail.len()..]
                .iter()
                .zip(tail)
                .all(|(have, want)| have == want)
    }

    fn start(&mut self, name: &str) {
        self.path.push(name.to_string());
        self.text = None;
        if self.at(&["Sources", "Source"]) {
            self.source = Some(RichSource::default());
        } else if self.at(&["Source", "Author", "Author", "NameList", "Person"]) {
            self.person = Some(RichPerson::default());
        }
        if self.source.is_some() && self.path.len() > 1 {
            self.text = Some(String::new());
        }
    }

    fn text(&mut self, text: &str) {
        let Some(buffer) = self.text.as_mut() else {
            return;
        };
        // A text far past the bound is not collected further; the check at the end of the element refuses it.
        if buffer.len() <= MAX_FIELD_CHARS * 4 {
            buffer.push_str(text);
        }
    }

    fn end(&mut self) {
        let text = self.text.take().unwrap_or_default();
        let is_corporate = self.at(&["Author", "Author", "Corporate"]);
        let under_author = self.path.get(2).is_some_and(|name| name == "Author");
        if self.at(&["Sources", "Source"]) {
            self.close_source();
        } else if self.at(&["Person"]) {
            self.close_person();
        } else if let Some(source) = self.source.as_mut() {
            let leaf = self.path.last().map(String::as_str).unwrap_or("");
            // Leaves only: an element that holds elements has no text of its own.
            match (leaf, self.path.len()) {
                ("Last" | "First" | "Middle", _) if self.person.is_some() => {
                    let value = text.trim();
                    match (self.person.as_mut(), safe_text(value, MAX_NAME_CHARS)) {
                        (Some(person), Some(value)) => {
                            let slot = match leaf {
                                "Last" => &mut person.last,
                                "First" => &mut person.first,
                                _ => &mut person.middle,
                            };
                            *slot = value.to_string();
                        }
                        // A part with a control character or past the bound is left out and counted.
                        _ => self.dropped_fields += 1,
                    }
                }
                ("Corporate", _) if is_corporate => {
                    let value = text.trim();
                    match safe_text(value, MAX_FIELD_CHARS) {
                        Some("") => {}
                        Some(value) => source.corporate = Some(value.to_string()),
                        None => self.dropped_fields += 1,
                    }
                }
                ("Tag", 3) => source.tag = text.trim().to_string(),
                ("SourceType", 3) => source.source_type = known_type(text.trim()).to_string(),
                (name, 3) if FIELD_NAMES.contains(&name) => {
                    let value = text.trim();
                    match safe_text(value, MAX_FIELD_CHARS) {
                        Some(value) if !value.is_empty() && source.field(name).is_none() => {
                            source.fields.push((name.to_string(), value.to_string()));
                        }
                        Some(_) => {}
                        None => self.dropped_fields += 1,
                    }
                }
                // An element of the schema that the list does not keep (`Guid`, `LCID`, a field not listed, `Editor`, `Translator`,
                // `BookAuthor`): counted, so the open says it is gone. The containers and our own `RefOrder` are not.
                (name, 3) if !matches!(name, "Author" | "RefOrder") => self.dropped_fields += 1,
                (name, 4) if under_author && name != "Author" => self.dropped_fields += 1,
                _ => {}
            }
        }
        self.path.pop();
    }

    fn close_person(&mut self) {
        let Some(person) = self.person.take() else {
            return;
        };
        let named = !(person.last.is_empty() && person.first.is_empty());
        if let Some(source) = self.source.as_mut().filter(|_| named) {
            if source.authors.len() < MAX_AUTHORS {
                source.authors.push(person);
            } else {
                self.dropped_fields += 1;
            }
        }
    }

    fn close_source(&mut self) {
        let Some(mut source) = self.source.take() else {
            return;
        };
        if source.source_type.is_empty() {
            source.source_type = MISC_TYPE.to_string();
        }
        let accepted = safe_tag(&source.tag).is_some()
            && self.sources.len() < MAX_SOURCES
            && self.sources.iter().all(|s| s.tag != source.tag);
        if accepted {
            self.sources.push(source);
        } else {
            self.dropped_sources += 1;
        }
    }

    fn finish(self) -> Option<ParsedBibliography> {
        let style = self
            .style
            .as_deref()
            .and_then(|name| STYLES.iter().find(|(known, _)| *known == name))
            .map_or(DEFAULT_STYLE, |(name, _)| *name);
        Some(ParsedBibliography {
            bibliography: RichBibliography {
                style: style.to_string(),
                sources: self.sources,
            },
            dropped_sources: self.dropped_sources + usize::from(self.truncated),
            dropped_fields: self.dropped_fields,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> RichSource {
        RichSource {
            tag: "Kim20".to_string(),
            source_type: "Book".to_string(),
            authors: vec![RichPerson {
                last: "김".to_string(),
                first: "철수".to_string(),
                middle: String::new(),
            }],
            corporate: None,
            fields: vec![
                ("Title".to_string(), "A & B <책>".to_string()),
                ("Year".to_string(), "2020".to_string()),
            ],
        }
    }

    fn list(sources: Vec<RichSource>) -> RichBibliography {
        RichBibliography {
            style: "MLA".to_string(),
            sources,
        }
    }

    #[test]
    fn a_list_comes_back_from_its_part() {
        let original = list(vec![book()]);
        let parsed = RichBibliography::parse(&original.to_xml())
            .unwrap()
            .unwrap();
        assert_eq!(parsed.bibliography, original);
        assert_eq!((parsed.dropped_sources, parsed.dropped_fields), (0, 0));
    }

    #[test]
    fn markup_in_a_text_is_escaped() {
        let mut hostile = book();
        hostile.tag = "T1".to_string();
        hostile.fields[0].1 = "</b:Title><b:Evil>x</b:Evil>".to_string();
        hostile.authors[0].last = "\"><x/>".to_string();
        let xml = list(vec![hostile.clone()]).to_xml();
        assert!(!xml.contains("<b:Evil>") && !xml.contains("<x/>"), "{xml}");
        let back = RichBibliography::parse(&xml).unwrap().unwrap();
        assert_eq!(back.bibliography.sources, vec![hostile]);
    }

    #[test]
    fn a_flood_of_sources_keeps_the_first_ones() {
        let mut xml = String::from("<b:Sources StyleName=\"APA\" xmlns:b=\"x\">");
        for n in 0..MAX_SOURCES + 25 {
            xml.push_str(&format!("<b:Source><b:Tag>T{n}</b:Tag></b:Source>"));
        }
        xml.push_str("</b:Sources>");
        let parsed = RichBibliography::parse(&xml).unwrap().unwrap();
        assert_eq!(parsed.bibliography.sources.len(), MAX_SOURCES);
        assert_eq!(parsed.dropped_sources, 25);
    }

    #[test]
    fn hostile_sources_are_left_out() {
        let long = "가".repeat(MAX_FIELD_CHARS + 1);
        let xml = format!(
            "<b:Sources xmlns:b=\"x\"><b:Source><b:Tag>bad tag</b:Tag></b:Source>\
             <b:Source><b:Tag>ok</b:Tag><b:Title>{long}</b:Title><b:Year>20\u{1}20</b:Year><b:Nope>1</b:Nope></b:Source>\
             <b:Source><b:Tag>ok</b:Tag></b:Source></b:Sources>"
        );
        let parsed = RichBibliography::parse(&xml).unwrap().unwrap();
        assert_eq!(parsed.bibliography.sources.len(), 1);
        assert!(parsed.bibliography.sources[0].fields.is_empty());
        assert_eq!(parsed.dropped_sources, 2);
        // The long title, the year with a control character and the element that is not listed.
        assert_eq!(parsed.dropped_fields, 3);
        assert!(RichBibliography::parse("<b:Other xmlns:b=\"x\"/>")
            .unwrap()
            .is_none());
    }

    #[test]
    fn what_the_list_does_not_keep_is_counted() {
        let xml = "<b:Sources xmlns:b=\"x\"><b:Source><b:Tag>t</b:Tag><b:Guid>{1}</b:Guid><b:LCID>1042</b:LCID>\
             <b:Author><b:Author><b:NameList><b:Person><b:Last>김</b:Last></b:Person></b:NameList></b:Author>\
             <b:Editor><b:NameList><b:Person><b:Last>E</b:Last></b:Person></b:NameList></b:Editor>\
             <b:Translator><b:NameList/></b:Translator><b:BookAuthor><b:NameList/></b:BookAuthor></b:Author>\
             <b:RefOrder>1</b:RefOrder><b:Title>x</b:Title></b:Source></b:Sources>";
        let parsed = RichBibliography::parse(xml).unwrap().unwrap();
        assert_eq!(parsed.bibliography.sources[0].authors.len(), 1);
        // Guid, LCID, Editor, Translator and BookAuthor; the containers and RefOrder are not counted.
        assert_eq!(parsed.dropped_fields, 5);
    }

    #[test]
    fn an_empty_organization_is_nothing_and_a_name_with_a_control_character_is_counted() {
        let xml = "<b:Sources xmlns:b=\"x\"><b:Source><b:Tag>t</b:Tag>\
             <b:Author><b:Author><b:Corporate/></b:Author></b:Author></b:Source>\
             <b:Source><b:Tag>u</b:Tag><b:Author><b:Author><b:NameList><b:Person>\
             <b:Last>K\u{1}</b:Last><b:First>철수</b:First></b:Person></b:NameList></b:Author></b:Author></b:Source></b:Sources>";
        let parsed = RichBibliography::parse(xml).unwrap().unwrap();
        assert_eq!(parsed.bibliography.sources[0].corporate, None);
        assert_eq!(parsed.dropped_fields, 1);
        assert_eq!(parsed.bibliography.sources[1].authors[0].first, "철수");
    }

    #[test]
    fn the_editor_list_is_checked_before_it_is_saved() {
        assert!(list(vec![book()]).checked().is_some());
        let mut twice = vec![book(), book()];
        assert!(list(twice.clone()).checked().is_none());
        twice[1].tag = "Kim21".to_string();
        assert!(list(twice).checked().is_some());
        let mut bad = book();
        bad.fields.push(("Evil".to_string(), "x".to_string()));
        assert!(list(vec![bad]).checked().is_none());
        let unknown_style = RichBibliography {
            style: "../x".to_string(),
            sources: vec![],
        };
        assert!(unknown_style.checked().is_none());
    }
}
