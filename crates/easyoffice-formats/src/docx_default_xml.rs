//! The document defaults of `word/styles.xml` (`w:docDefaults`): the fonts and the paragraph look a file names, moved out of the
//! DOCX writer to keep it under the file size ceiling.

use crate::{RichAlignment, RichDefaults, XmlSanitizer};

/// `<w:rFonts>` of the document defaults: the Latin face for `ascii`/`hAnsi`, the East Asian one
/// for `eastAsia`; none when the file names no typeface.
pub(crate) fn docx_default_fonts(defaults: &RichDefaults) -> String {
    let mut attrs = String::new();
    if let Some(latin) = defaults.font.as_deref() {
        let f = XmlSanitizer::escape(latin);
        attrs.push_str(&format!(" w:ascii=\"{f}\" w:hAnsi=\"{f}\""));
    }
    if let Some(asian) = defaults.east_asian_font.as_deref() {
        attrs.push_str(&format!(" w:eastAsia=\"{}\"", XmlSanitizer::escape(asian)));
    }
    format!("<w:rFonts{attrs} w:cs=\"Times New Roman\"/>")
}

/// `w:pPr` of the document defaults: spacing and, when it is not the start edge, `w:jc`.
pub(crate) fn docx_default_paragraph(defaults: &RichDefaults) -> String {
    let jc = match defaults.alignment {
        Some(RichAlignment::Justify) => "<w:jc w:val=\"both\"/>",
        Some(RichAlignment::Center) => "<w:jc w:val=\"center\"/>",
        Some(RichAlignment::Right) => "<w:jc w:val=\"right\"/>",
        Some(RichAlignment::Left) | None => "",
    };
    let before = match defaults.space_before_twips {
        0 => String::new(),
        twips => format!(" w:before=\"{twips}\""),
    };
    format!(
        "<w:spacing{before} w:after=\"{}\" w:line=\"{}\" w:lineRule=\"auto\"/>{jc}",
        defaults.space_after_twips, defaults.line_240ths
    )
}
