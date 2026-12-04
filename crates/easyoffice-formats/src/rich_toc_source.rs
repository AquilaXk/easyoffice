//! What a generated block of a document lists (ECMA-376-1 §17.16.5.68 `TOC`, §17.16.5.30 `INDEX`): the headings of
//! the outline (the table of contents), the captions of one label (`TOC \c "그림"`, a table of figures) or the
//! entries marked with `XE` fields (an index). The instruction of the field around the block is read and written
//! as this value, never kept as text: a file's instruction is untrusted, so only the switches below are taken
//! and every bound is checked (a value past one reads as no block, fail-closed).

/// Longest caption label of a table of figures, in characters.
pub const MAX_CAPTION_LABEL_CHARS: usize = 40;
/// Most columns of an index (the dialog of the reference offers 1 to 4).
pub const MAX_INDEX_COLUMNS: u8 = 4;
/// Longest block instruction taken from a file, in bytes (the same bound as other kept fields).
const MAX_BLOCK_INSTRUCTION_BYTES: usize = 256;
/// Language id of Korean (`\z`), written so the reference sorts the index by Korean rules.
const INDEX_LANGUAGE_KOREAN: u16 = 1042;

/// The source a generated block is made from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RichTocSource {
    /// The headings of the outline (`TOC \o "1-3" \h`).
    #[default]
    Headings,
    /// The captions of one label (`TOC \h \z \c "그림"`).
    Captions { label: String },
    /// The marked entries (`INDEX \e "<tab>" \c "2"`); `right_align` puts the page numbers at the right margin.
    Index { columns: u8, right_align: bool },
}

/// A caption label as the block keeps it: 1 to [`MAX_CAPTION_LABEL_CHARS`] characters without a quote or a control
/// character.
pub fn safe_caption_label(label: &str) -> Option<&str> {
    let valid = !label.is_empty()
        && label.chars().count() <= MAX_CAPTION_LABEL_CHARS
        && !label.chars().any(|c| c == '"' || c.is_control());
    valid.then_some(label)
}

impl RichTocSource {
    /// The source checked against its bounds: a label of [`safe_caption_label`] and 1 to [`MAX_INDEX_COLUMNS`] columns.
    pub fn checked(self) -> Option<Self> {
        let valid = match &self {
            Self::Headings => true,
            Self::Captions { label } => safe_caption_label(label).is_some(),
            Self::Index { columns, .. } => (1..=MAX_INDEX_COLUMNS).contains(columns),
        };
        valid.then_some(self)
    }

    /// The instruction of the field around a block of this source, with the page numbers off when `no_pages`.
    /// `None` for the headings, whose instruction depends on the levels of the block.
    pub(crate) fn instruction(&self, no_pages: bool) -> Option<String> {
        match self {
            Self::Headings => None,
            Self::Captions { label } => Some(format!(
                " TOC \\h \\z{} \\c \"{label}\" ",
                if no_pages { " \\n" } else { "" }
            )),
            Self::Index {
                columns,
                right_align,
            } => {
                let separator = if *right_align { "\t" } else { ", " };
                Some(format!(
                    " INDEX \\e \"{separator}\" \\h \"A\" \\c \"{columns}\" \\z \"{INDEX_LANGUAGE_KOREAN}\" "
                ))
            }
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

/// The source an instruction names: `TOC` with `\c "label"` (a table of figures) or `INDEX`. `None` for the headings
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
            Some(RichTocSource::Captions {
                label: label.to_string(),
            })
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
            }
            .checked()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_instruction_round_trips() {
        let source = RichTocSource::Captions {
            label: "그림".to_string(),
        };
        let text = source.instruction(false).unwrap();
        assert_eq!(parse_block_instruction(&text), Some(source));
    }

    #[test]
    fn index_instruction_round_trips() {
        for right_align in [false, true] {
            let source = RichTocSource::Index {
                columns: 2,
                right_align,
            };
            let text = source.instruction(false).unwrap();
            assert_eq!(parse_block_instruction(&text), Some(source));
        }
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
    }
}
