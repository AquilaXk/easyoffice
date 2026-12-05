//! Limits and cleaning of two values an element effect carries from a file: the padded `a:srcRect` of a picture and a typeface
//! name. They sit here so `rich_slide_ext.rs` stays under the file-size ceiling.

/// Furthest a padded `a:srcRect` side may reach out of the picture, in thousandths of a percent.
pub const MAX_SRC_PAD: i32 = 1_000_000;

/// True when `rect` (`[l, t, r, b]`) is a padded `a:srcRect`: a side is negative, every side stays within
/// [`MAX_SRC_PAD`] and the cut sides leave at least 1% of the picture across and down.
pub fn is_valid_src_pad(rect: [i32; 4]) -> bool {
    let max_cut = crate::MAX_CROP_SIDE as i32;
    rect.iter().any(|v| *v < 0)
        && rect.iter().all(|v| (-MAX_SRC_PAD..=max_cut).contains(v))
        && rect[0] + rect[2] <= max_cut
        && rect[1] + rect[3] <= max_cut
}

/// Longest typeface name a slide keeps (in characters).
pub const MAX_FACE_CHARS: usize = 64;

/// A typeface name a file can carry: one line, no markup characters, within [`MAX_FACE_CHARS`].
pub fn clean_face(raw: &str) -> Option<String> {
    let face: String = raw
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '"' | '&'))
        .collect();
    let face = face.trim();
    (!face.is_empty()).then(|| face.chars().take(MAX_FACE_CHARS).collect())
}
