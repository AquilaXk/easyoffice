//! The 메모 (comments) of a slide, PD-449: the list the 검토 > 메모 commands add to, step through and delete from. A comment is an
//! author, a text and a date. The lists are bounded and every field is checked fail-closed, so a hostile save request or PPTX
//! cannot carry an unbounded list, a huge text or markup in a name.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML comments; (2) the XML event reader, the
//! sanitizer and the relationship writer of the deck are used as they are (`pptx_comments.rs`); (3) the part layout is the
//! legacy comment format of ECMA-376 Part 1 19.4 (`p:cmLst`, `p:cmAuthorLst`).

use crate::EasyOfficeError;

pub const MAX_SLIDE_COMMENTS: usize = 64;
pub const MAX_DECK_COMMENTS: usize = 2_048;
pub const MAX_COMMENT_TEXT_BYTES: usize = 4_096;
pub const MAX_COMMENT_AUTHOR_CHARS: usize = 64;
const MAX_COMMENT_DATE_BYTES: usize = 23;

/// One comment of a slide: who wrote it, what, and when (`YYYY-MM-DDTHH:MM:SS`, optionally with `.fff`; empty when unknown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideComment {
    pub author: String,
    pub text: String,
    pub date: String,
}

/// True for `YYYY-MM-DDTHH:MM:SS` with optional `.f`, `.ff` or `.fff` (the `dt` of `p:cm`), by shape only.
fn is_date_shape(d: &str) -> bool {
    let b = d.as_bytes();
    if b.len() < 19 || b.len() > MAX_COMMENT_DATE_BYTES {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let base = digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    base && (b.len() == 19
        || (b[19] == b'.' && b.len() <= 23 && b.len() > 20 && digits(20..b.len())))
}

/// The date of a file or a request when it has the shape of one, else empty (the comment is kept without its date).
pub fn clean_comment_date(raw: &str) -> String {
    if is_date_shape(raw) {
        raw.to_string()
    } else {
        String::new()
    }
}

/// An author name a file can carry: one line, no control characters, within [`MAX_COMMENT_AUTHOR_CHARS`]; `None` when
/// nothing is left.
pub fn clean_comment_author(raw: &str) -> Option<String> {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.chars().take(MAX_COMMENT_AUTHOR_CHARS).collect())
}

impl SlideComment {
    fn validate(&self) -> Result<(), EasyOfficeError> {
        let author_ok = clean_comment_author(&self.author).as_deref() == Some(self.author.as_str());
        let text_ok = !self.text.trim().is_empty()
            && self.text.len() <= MAX_COMMENT_TEXT_BYTES
            && !self.text.chars().any(|c| c.is_control() && c != '\n');
        let date_ok = self.date.is_empty() || is_date_shape(&self.date);
        if author_ok && text_ok && date_ok {
            Ok(())
        } else {
            Err(EasyOfficeError::InvalidArgument(format!(
                "슬라이드 메모는 작성자 이름({MAX_COMMENT_AUTHOR_CHARS}자 이하)과 내용({MAX_COMMENT_TEXT_BYTES}바이트 이하)이 있어야 하고 날짜는 YYYY-MM-DDTHH:MM:SS 꼴이어야 합니다."
            )))
        }
    }
}

/// Checks the comments of one slide: at most [`MAX_SLIDE_COMMENTS`], each one well formed.
pub(super) fn validate_list(comments: &[SlideComment]) -> Result<(), EasyOfficeError> {
    if comments.len() > MAX_SLIDE_COMMENTS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 메모 수가 상한({MAX_SLIDE_COMMENTS})을 초과했습니다."
        )));
    }
    comments.iter().try_for_each(SlideComment::validate)
}
