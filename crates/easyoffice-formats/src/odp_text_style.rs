//! Text properties of an ODP text style (`style:text-properties` of a `text` family style): size, weight, color, faces
//! and, since PD-443, the single line-through and the letter spacing.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained permissive Rust ODF presentation crate exists; (2) the length parser
//! (`parse_length_pt`) and the face filter (`odp_own_face`) of the slide reader are used as they are; (3) the attribute
//! names follow ODF 1.3 §20 (`style:text-line-through-style`, `fo:letter-spacing`).

use std::fmt::Write;

use crate::odp_parity_ext::odp_own_face;
use crate::rich_document::normalize_hex_color;
use crate::rich_slide::{parse_length_pt, MAX_SLIDE_FONT_PT, MIN_SLIDE_FONT_PT};
use crate::rich_slide_ext::{ElementFx, MAX_SPACING_CPT};
use crate::xml_stream::{attr, Attrs};

#[derive(Clone, Default)]
pub(crate) struct OdfTextStyle {
    pub font_size_pt: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub bold_opt: Option<bool>,
    pub italic_opt: Option<bool>,
    pub underline_opt: Option<bool>,
    pub color: Option<String>,
    pub font: Option<String>,
    pub east_font: Option<String>,
    /// Single line-through.
    pub strike: bool,
    pub strike_opt: Option<bool>,
    /// `fo:letter-spacing` in hundredths of a point; a value outside the `spc` range is dropped.
    pub spacing_cpt: Option<i32>,
    pub spacing_set: bool,
}

/// `fo:letter-spacing` as hundredths of a point (`normal` and zero are no spacing).
fn spacing_cpt(raw: &str) -> Option<i32> {
    let cpt = (parse_length_pt(raw)? * 100.0).round();
    (cpt != 0.0 && cpt.abs() <= f64::from(MAX_SPACING_CPT)).then_some(cpt as i32)
}

impl OdfTextStyle {
    /// The style of one `style:text-properties` element.
    pub(crate) fn read(attrs: &Attrs<'_>) -> Self {
        let line_through = attr(attrs, "style:text-line-through-style");
        let bold_opt = attr(attrs, "fo:font-weight").map(|v| v == "bold" || v == "700");
        let italic_opt = attr(attrs, "fo:font-style").map(|v| v == "italic" || v == "oblique");
        let underline_opt = attr(attrs, "style:text-underline-style").map(|v| v != "none");
        let strike_opt = line_through.as_deref().map(|v| {
            v != "none" && attr(attrs, "style:text-line-through-type").is_none_or(|t| t == "single")
        });
        let raw_spacing = attr(attrs, "fo:letter-spacing");
        Self {
            font_size_pt: attr(attrs, "fo:font-size")
                .and_then(|s| parse_length_pt(&s))
                .map(|pt| pt.clamp(MIN_SLIDE_FONT_PT, MAX_SLIDE_FONT_PT)),
            bold: bold_opt.unwrap_or(false),
            italic: italic_opt.unwrap_or(false),
            underline: underline_opt.unwrap_or(false),
            bold_opt,
            italic_opt,
            underline_opt,
            color: attr(attrs, "fo:color").and_then(|v| normalize_hex_color(&v)),
            font: attr(attrs, "fo:font-family")
                .or_else(|| attr(attrs, "style:font-name"))
                .and_then(|v| odp_own_face(&v)),
            east_font: attr(attrs, "style:font-family-asian")
                .or_else(|| attr(attrs, "style:font-name-asian"))
                .and_then(|v| odp_own_face(&v)),
            strike: strike_opt.unwrap_or(false),
            strike_opt,
            spacing_cpt: raw_spacing.as_deref().and_then(spacing_cpt),
            spacing_set: raw_spacing.is_some(),
        }
    }

    /// Merges a nested child span's explicit properties over this parent style.
    pub(crate) fn overlay(&self, child: &Self) -> Self {
        let bold_opt = child.bold_opt.or(self.bold_opt);
        let italic_opt = child.italic_opt.or(self.italic_opt);
        let underline_opt = child.underline_opt.or(self.underline_opt);
        let strike_opt = child.strike_opt.or(self.strike_opt);
        let (spacing_cpt, spacing_set) = if child.spacing_set {
            (child.spacing_cpt, true)
        } else {
            (self.spacing_cpt, self.spacing_set)
        };
        Self {
            font_size_pt: child.font_size_pt.or(self.font_size_pt),
            bold: bold_opt.unwrap_or(false),
            italic: italic_opt.unwrap_or(false),
            underline: underline_opt.unwrap_or(false),
            bold_opt,
            italic_opt,
            underline_opt,
            color: child.color.clone().or_else(|| self.color.clone()),
            font: child.font.clone().or_else(|| self.font.clone()),
            east_font: child.east_font.clone().or_else(|| self.east_font.clone()),
            strike: strike_opt.unwrap_or(false),
            strike_opt,
            spacing_cpt,
            spacing_set,
        }
    }
}

/// `style:text-line-through-*` and `fo:letter-spacing` attributes for a run or element (each with a leading space).
pub(crate) fn char_attrs_raw(strike: bool, spacing_cpt: Option<i32>) -> String {
    let mut out = String::new();
    if strike {
        out.push_str(
            " style:text-line-through-style=\"solid\" style:text-line-through-type=\"single\"",
        );
    }
    if let Some(cpt) = spacing_cpt.filter(|v| *v != 0) {
        let cpt = cpt.clamp(-MAX_SPACING_CPT, MAX_SPACING_CPT);
        let _ = write!(
            out,
            " fo:letter-spacing=\"{:.2}pt\"",
            f64::from(cpt) / 100.0
        );
    }
    out
}

impl OdfTextStyle {
    /// The element-wide text properties the style gives: the faces, the strikethrough and the spacing.
    pub(crate) fn apply_to(&self, fx: &mut ElementFx) {
        fx.font = self.font.clone();
        fx.east_font = self.east_font.clone();
        fx.strike = self.strike;
        fx.spacing_cpt = self.spacing_cpt;
    }
}

#[cfg(test)]
mod tests {
    use super::spacing_cpt;

    #[test]
    fn letter_spacing_is_read_in_hundredths_of_a_point_within_the_limit() {
        assert_eq!(spacing_cpt("3pt"), Some(300));
        assert_eq!(spacing_cpt("-1.5pt"), Some(-150));
        assert_eq!(spacing_cpt("0pt"), None);
        assert_eq!(spacing_cpt("normal"), None);
        assert_eq!(spacing_cpt("4000pt"), Some(400_000));
        assert_eq!(spacing_cpt("4000.01pt"), None);
        assert_eq!(spacing_cpt("-99999999cm"), None);
        assert_eq!(spacing_cpt("NaNpt"), None);
    }
}
