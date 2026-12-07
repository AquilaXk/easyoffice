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

/// Normalizes an ISO-8601 comment timestamp from modern PPTX (`p188`) or ODF (`dc:date`),
/// trimming a trailing `Z` and capping fractional seconds to millisecond precision (3 digits).
pub(crate) fn clean_iso_comment_date(raw: &str) -> String {
    let trimmed = raw.trim();
    let no_z = trimmed.strip_suffix('Z').unwrap_or(trimmed);
    let b = no_z.as_bytes();
    if b.len() > MAX_COMMENT_DATE_BYTES && b[19] == b'.' && b[20..].iter().all(u8::is_ascii_digit) {
        return clean_comment_date(&no_z[..MAX_COMMENT_DATE_BYTES]);
    }
    clean_comment_date(no_z)
}

/// An author name a file can carry: one line, no control characters, within [`MAX_COMMENT_AUTHOR_CHARS`]; `None` when
/// nothing is left. The cut at the limit is trimmed again, so a name that ends in a space after the cut is still a fixed
/// point of this function (the validator compares a name with its own cleaned form).
pub fn clean_comment_author(raw: &str) -> Option<String> {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let cut: String = name.trim().chars().take(MAX_COMMENT_AUTHOR_CHARS).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// What a PPTX comment read left out, shown as warnings when the file is opened (they are lost when it is saved).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommentLoss {
    /// Comments kept so far in the deck (the deck limit counts these).
    pub kept: u32,
    /// Comments past the limit of a slide or of the deck.
    pub over_limit: u32,
    /// Comments without a known author, without a text, or with a text over the limit.
    pub unreadable: u32,
    /// Slides that carry modern (threaded) comments, which the editor does not read.
    pub modern_slides: u32,
}

impl CommentLoss {
    /// One warning for each kind of loss; empty when nothing was left out.
    pub fn warnings(&self) -> Vec<String> {
        [
            (self.over_limit, format!("메모 {{}}개는 한도(슬라이드당 {MAX_SLIDE_COMMENTS}개, 덱 {MAX_DECK_COMMENTS}개)를 넘어 불러오지 않았고 저장하면 사라집니다.")),
            (self.unreadable, format!("메모 {{}}개는 작성자를 찾지 못했거나 내용이 비었거나 {MAX_COMMENT_TEXT_BYTES}바이트를 넘어 불러오지 않았고 저장하면 사라집니다.")),
            (self.modern_slides, "스레드 메모가 있는 슬라이드 {}장의 메모는 불러오지 못했고 저장하면 사라집니다.".to_string()),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, text)| text.replace("{}", &n.to_string()))
        .collect()
    }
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
