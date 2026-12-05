//! What a generated block of a document lists (ECMA-376-1 §17.16.5.68 `TOC`, §17.16.5.30 `INDEX`): the headings of
//! the outline (the table of contents), the captions of one label (`TOC \c "그림"`, a table of figures) or the
//! entries marked with `XE` fields (an index). The instruction of the field around the block is read and written
//! as this value. The switches the editor does not set (`\b \f \p \r \s \t`, the language of `\z`, ...) are kept as
//! checked text in `switches` and written back as they were. A file's instruction is untrusted: only the shapes below
//! are taken and every bound is checked (a value past one reads as no block, fail-closed).

/// Longest caption label of a table of figures, in characters.
pub const MAX_CAPTION_LABEL_CHARS: usize = 40;
/// Most columns of an index (the dialog of the reference offers 1 to 4).
pub const MAX_INDEX_COLUMNS: u8 = 4;
/// Longest block instruction taken from a file, in bytes (the same bound as other kept fields).
const MAX_BLOCK_INSTRUCTION_BYTES: usize = 256;
/// Longest text of kept switches, in bytes.
pub const MAX_SWITCHES_BYTES: usize = 200;
/// The switches a new table of figures and a new index get (the lists link to their entries; Korean, heading letters).
const DEFAULT_CAPTION_SWITCHES: &str = "\\h \\z";
/// Language id of Korean (`\z`), written so the reference sorts the index by Korean rules.
const DEFAULT_INDEX_SWITCHES: &str = "\\h \"A\" \\z \"1042\"";
/// The language of a new bibliography (`\l`, Korean).
const DEFAULT_BIBLIOGRAPHY_SWITCHES: &str = "\\l 1042";

/// The source a generated block is made from. `switches` is the instruction's other switches as the file had them
/// (`None`: the defaults of a block made in the editor).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RichTocSource {
    /// The headings of the outline (`TOC \o "1-3" \h`).
    #[default]
    Headings,
    /// The captions of one label (`TOC \h \z \c "그림"`).
    Captions {
        label: String,
        switches: Option<String>,
    },
    /// The marked entries (`INDEX \e "<tab>" \c "2"`); `right_align` puts the page numbers at the right margin.
    Index {
        columns: u8,
        right_align: bool,
        switches: Option<String>,
    },
    /// The bibliography (`BIBLIOGRAPHY \l 1042`, ECMA-376-1 §17.16.5.5): the formatted sources of the document, one paragraph each.
    Bibliography { switches: Option<String> },
}

/// A caption label as the block keeps it: 1 to [`MAX_CAPTION_LABEL_CHARS`] characters without a quote or a control
/// character.
pub fn safe_caption_label(label: &str) -> Option<&str> {
    let valid = !label.is_empty()
        && label.chars().count() <= MAX_CAPTION_LABEL_CHARS
        && !label.chars().any(|c| c == '"' || c.is_control());
    valid.then_some(label)
}

/// Kept switches as the block keeps them: at most [`MAX_SWITCHES_BYTES`], no control character but a tab, quotes in pairs.
pub fn safe_switches(switches: &str) -> Option<&str> {
    let valid = switches.len() <= MAX_SWITCHES_BYTES
        && !switches.chars().any(|c| c.is_control() && c != '\t')
        && switches.matches('"').count().is_multiple_of(2)
        && instruction_words(switches).is_some();
    valid.then_some(switches)
}

impl RichTocSource {
    /// The source checked against its bounds: a label of [`safe_caption_label`], 1 to [`MAX_INDEX_COLUMNS`] columns and
    /// switches of [`safe_switches`].
    pub fn checked(self) -> Option<Self> {
        let valid = match &self {
            Self::Headings => true,
            Self::Captions { label, switches } => {
                safe_caption_label(label).is_some()
                    && switches
                        .as_deref()
                        .is_none_or(|s| safe_switches(s).is_some())
            }
            Self::Index {
                columns, switches, ..
            } => {
                (1..=MAX_INDEX_COLUMNS).contains(columns)
                    && switches
                        .as_deref()
                        .is_none_or(|s| safe_switches(s).is_some())
            }
            Self::Bibliography { switches } => switches
                .as_deref()
                .is_none_or(|s| safe_switches(s).is_some()),
        };
        valid.then_some(self)
    }

    /// The instruction of the field around a block of this source, with the page numbers off when `no_pages`.
    /// `None` for the headings, whose instruction depends on the levels of the block.
    pub(crate) fn instruction(&self, no_pages: bool) -> Option<String> {
        match self {
            Self::Headings => None,
            Self::Captions { label, switches } => Some(format!(
                " TOC {}{} \\c \"{label}\" ",
                switches.as_deref().unwrap_or(DEFAULT_CAPTION_SWITCHES),
                if no_pages { " \\n" } else { "" }
            )),
            Self::Index {
                columns,
                right_align,
                switches,
            } => {
                let separator = if *right_align { "\t" } else { ", " };
                Some(format!(
                    " INDEX \\e \"{separator}\" {} \\c \"{columns}\" ",
                    switches.as_deref().unwrap_or(DEFAULT_INDEX_SWITCHES)
                ))
            }
            Self::Bibliography { switches } => Some(format!(
                " BIBLIOGRAPHY {} ",
                switches.as_deref().unwrap_or(DEFAULT_BIBLIOGRAPHY_SWITCHES)
            )),
        }
    }
}

/// The words of an instruction: a switch (`\c`), a quoted text (its content, with a tab kept) or a bare word.
fn instruction_words(instruction: &str) -> Option<Vec<(bool, String)>> {
    let mut words = Vec::new();
    let mut chars = instruction.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut text = String::new();
            let mut closed = false;
            for q in chars.by_ref() {
                if q == '"' {
                    closed = true;
                    break;
                }
                text.push(q);
            }
            if !closed {
                return None;
            }
            words.push((true, text));
        } else {
            let mut word = String::new();
            while let Some(&b) = chars.peek() {
                if b.is_whitespace() || b == '"' {
                    break;
                }
                word.push(b);
                chars.next();
            }
            words.push((false, word));
        }
    }
    Some(words)
}

/// The words after the verb that are not one of `own` (a switch the editor sets, with its quoted argument when it has one),
/// as text again.
fn other_switches(words: &[(bool, String)], own: &[(&str, bool)]) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut at = 1;
    while at < words.len() {
        let (quoted, word) = &words[at];
        let own_switch = own
            .iter()
            .find(|(name, _)| !quoted && word.eq_ignore_ascii_case(name));
        at += 1;
        match own_switch {
            Some((_, true)) if words.get(at).is_some_and(|(q, _)| *q) => at += 1,
            Some(_) => {}
            None if *quoted => kept.push(format!("\"{word}\"")),
            None => kept.push(word.clone()),
        }
    }
    kept.join(" ")
}

/// The source an instruction names: `TOC` with `\c "label"` (a table of figures), `INDEX` or `BIBLIOGRAPHY`. `None` for the headings
/// (that is `TOC \o`), for an unknown instruction, one past the bounds or one with a control character other than the
/// tab of `\e`.
pub fn parse_block_instruction(instruction: &str) -> Option<RichTocSource> {
    if instruction.len() > MAX_BLOCK_INSTRUCTION_BYTES
        || instruction.chars().any(|c| c.is_control() && c != '\t')
    {
        return None;
    }
    let words = instruction_words(instruction)?;
    let verb = words
        .first()
        .filter(|(quoted, _)| !quoted)?
        .1
        .to_ascii_uppercase();
    // The text after a switch: the next word when it is quoted.
    let argument = |switch: &str| -> Option<&str> {
        let at = words
            .iter()
            .position(|(quoted, w)| !quoted && w.eq_ignore_ascii_case(switch))?;
        words
            .get(at + 1)
            .filter(|(quoted, _)| *quoted)
            .map(|(_, w)| w.as_str())
    };
    match verb.as_str() {
        "TOC" => {
            let label = safe_caption_label(argument("\\c")?)?;
            RichTocSource::Captions {
                label: label.to_string(),
                switches: Some(other_switches(&words, &[("\\c", true), ("\\n", false)])),
            }
            .checked()
        }
        "INDEX" => {
            let columns = match argument("\\c") {
                None => 1,
                Some(n) => n.parse::<u8>().ok()?,
            };
            let right_align = argument("\\e").is_some_and(|sep| sep.contains('\t'));
            RichTocSource::Index {
                columns,
                right_align,
                switches: Some(other_switches(&words, &[("\\c", true), ("\\e", true)])),
            }
            .checked()
        }
        "BIBLIOGRAPHY" => RichTocSource::Bibliography {
            switches: Some(other_switches(&words, &[])),
        }
        .checked(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captions(label: &str) -> RichTocSource {
        RichTocSource::Captions {
            label: label.to_string(),
            switches: None,
        }
    }

    #[test]
    fn caption_instruction_round_trips_through_its_defaults() {
        let text = captions("그림").instruction(false).unwrap();
        assert!(text.contains("\\h \\z"), "{text}");
        let Some(RichTocSource::Captions { label, switches }) = parse_block_instruction(&text)
        else {
            panic!("captions expected");
        };
        assert_eq!(
            (label.as_str(), switches.as_deref()),
            ("그림", Some("\\h \\z"))
        );
    }

    #[test]
    fn index_instruction_round_trips() {
        for right_align in [false, true] {
            let source = RichTocSource::Index {
                columns: 2,
                right_align,
                switches: None,
            };
            let text = source.instruction(false).unwrap();
            let Some(RichTocSource::Index {
                columns,
                right_align: back,
                switches,
            }) = parse_block_instruction(&text)
            else {
                panic!("index expected");
            };
            assert_eq!((columns, back), (2, right_align));
            assert_eq!(switches.as_deref(), Some("\\h \"A\" \\z \"1042\""));
        }
    }

    #[test]
    fn switches_of_a_file_are_written_back_as_they_were() {
        let file = "INDEX \\b \"부록\" \\f \"x\" \\h \"가\" \\z \"1033\" \\r \\e \"\t\" \\c \"3\"";
        let source = parse_block_instruction(file).unwrap();
        let again = source.instruction(false).unwrap();
        for kept in [
            "\\b \"부록\"",
            "\\f \"x\"",
            "\\h \"가\"",
            "\\z \"1033\"",
            "\\r",
        ] {
            assert!(again.contains(kept), "{kept}: {again}");
        }
        assert_eq!(parse_block_instruction(&again), Some(source));
        let figures = parse_block_instruction("TOC \\c \"표\" \\p \" \" \\t \"A,1\" \\n").unwrap();
        let text = figures.instruction(false).unwrap();
        assert!(
            text.contains("\\p \" \"") && text.contains("\\t \"A,1\""),
            "{text}"
        );
        assert!(
            !text.contains("\\n"),
            "the page switch follows the entries, not the file: {text}"
        );
    }

    #[test]
    fn heading_and_foreign_instructions_are_not_sources() {
        assert_eq!(parse_block_instruction("TOC \\o \"1-3\" \\h"), None);
        assert_eq!(parse_block_instruction("INCLUDETEXT \"x\""), None);
        assert_eq!(parse_block_instruction("TOC \\c \"\""), None);
    }

    #[test]
    fn hostile_instructions_are_refused() {
        assert_eq!(parse_block_instruction("INDEX \\c \"9\""), None);
        assert_eq!(parse_block_instruction("INDEX \\c \"-1\""), None);
        assert_eq!(parse_block_instruction("INDEX \\c \"x\""), None);
        assert_eq!(parse_block_instruction("TOC \\c \"a\u{0}b\""), None);
        let long = format!("TOC \\c \"{}\"", "가".repeat(41));
        assert_eq!(parse_block_instruction(&long), None);
        let huge = format!("INDEX \\z \"{}\"", "1".repeat(400));
        assert_eq!(parse_block_instruction(&huge), None);
        assert_eq!(parse_block_instruction("TOC \\c \"unterminated"), None);
        let long_switches = format!("TOC \\c \"x\" \\t \"{}\"", "a".repeat(220));
        assert_eq!(parse_block_instruction(&long_switches), None);
    }

    #[test]
    fn a_label_with_markup_characters_stays_a_label() {
        for label in ["A&B", "<", ">", "</w:instrText></w:r>"] {
            assert_eq!(
                parse_block_instruction(&captions(label).instruction(false).unwrap()),
                Some(RichTocSource::Captions {
                    label: label.to_string(),
                    switches: Some("\\h \\z".to_string())
                })
            );
        }
    }
}
