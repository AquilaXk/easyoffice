//! Named cell styles (`ECMA-376-1` §§18.8.7 `cellStyles`, 18.8.9 `cellStyleXfs`, `PD-404` / `PD-415`):
//! workbook-wide named style registry pairing a display name, optional Annex G `builtinId`,
//! applied-component bitmask (`PART_*`), base `CellStyle`, and workbook-portable format/font strings.
//! Cell references use 1-based style indices (`CellStyle::cell_style`) packed into `StyleKey` bits.

use crate::sheet_styling::{clean_font_name, code_within_bounds, CellStyle, SheetStyling};
use crate::EasyOfficeError;

/// Most named cell styles a workbook keeps (the id packs into 14 bits of the style key; a spreadsheet program keeps far fewer).
pub const MAX_CELL_STYLES: usize = 1_000;
/// Longest style name, in characters (the limit of the file format).
pub const MAX_CELL_STYLE_NAME_CHARS: usize = 255;
/// Largest `builtinId` of ECMA-376 18.8.7.
pub const MAX_BUILTIN_ID: u8 = 53;

/// The groups of a format a style carries (the 포함 항목 of the 스타일 대화상자): number format, alignment, font, border, fill, protection.
pub const PART_NUMBER: u8 = 1 << 0;
pub const PART_ALIGNMENT: u8 = 1 << 1;
pub const PART_FONT: u8 = 1 << 2;
pub const PART_BORDER: u8 = 1 << 3;
pub const PART_FILL: u8 = 1 << 4;
pub const PART_PROTECTION: u8 = 1 << 5;
pub const ALL_PARTS: u8 = 0x3F;

/// One named cell style. The number format and the font travel as their text (the ids of a sheet's tables mean nothing to the
/// other sheets of a workbook); `style.num_fmt` and `style.font` stay 0 and `style.cell_style` is 0.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NamedCellStyle {
    pub name: String,
    /// `builtinId` of a style of the standard list (ECMA-376 18.8.7); `None` for a style a user made.
    pub builtin_id: Option<u8>,
    /// The groups the style carries: bits of the `PART_*` constants.
    pub parts: u8,
    pub style: CellStyle,
    pub num_fmt_code: Option<String>,
    pub font_name: Option<String>,
}

/// A name a style can have, as the text a user sees (a reader hands it over decoded): one to 255 characters, trimmed, with no
/// control character, and not the standard style's. `& < > "` are allowed; the file writer and the JSON writer escape them.
pub fn valid_cell_style_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && name.chars().count() <= MAX_CELL_STYLE_NAME_CHARS
        && !name.chars().any(char::is_control)
        && !trimmed.eq_ignore_ascii_case("normal")
        && trimmed != "표준"
}

impl NamedCellStyle {
    /// The style is well formed: a valid name, a `builtinId` of the list, only known parts, a format code and font within the
    /// bounds, and no id of its own.
    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        let bad_name = !valid_cell_style_name(&self.name);
        let bad_parts = self.parts & !ALL_PARTS != 0;
        let bad_builtin = self
            .builtin_id
            // 8 and 9 are the hyperlink styles, which the links of a sheet keep and the list does not.
            .is_some_and(|id| id == 0 || id > MAX_BUILTIN_ID || matches!(id, 8 | 9));
        let bad_code = self
            .num_fmt_code
            .as_deref()
            .is_some_and(|c| !code_within_bounds(c));
        let bad_font = self
            .font_name
            .as_deref()
            .is_some_and(|f| clean_font_name(f) != Some(f));
        let own_id = self.style.cell_style != 0 || self.style.num_fmt != 0 || self.style.font != 0;
        if bad_name || bad_parts || bad_builtin || bad_code || bad_font || own_id {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "셀 스타일 '{}'이 올바르지 않습니다.",
                self.name
            )));
        }
        Ok(())
    }
}

/// The list is within [`MAX_CELL_STYLES`], every style is well formed and the names differ (case does not tell names apart).
pub fn check_cell_styles(list: &[NamedCellStyle]) -> Result<(), EasyOfficeError> {
    if list.len() > MAX_CELL_STYLES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "셀 스타일 수가 상한({MAX_CELL_STYLES})을 초과했습니다."
        )));
    }
    let mut seen = std::collections::HashSet::with_capacity(list.len());
    for style in list {
        style.validate()?;
        if !seen.insert(style.name.to_lowercase()) {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "셀 스타일 이름이 겹칩니다: {}",
                style.name
            )));
        }
    }
    Ok(())
}

/// The workbook's list is well formed and every cell names a style of it (the list is the first sheet's: the sheets share one).
pub fn check_style_refs(stylings: &[SheetStyling]) -> Result<(), EasyOfficeError> {
    let list = stylings
        .first()
        .map_or(&[][..], |s| s.cell_styles.as_slice());
    check_cell_styles(list)?;
    let dangling = stylings
        .iter()
        .flat_map(|s| s.cells.values())
        .any(|c| usize::from(c.cell_style) > list.len());
    if dangling {
        return Err(EasyOfficeError::InvalidArgument(
            "셀이 목록에 없는 셀 스타일을 가리킵니다.".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(name: &str) -> NamedCellStyle {
        NamedCellStyle {
            name: name.to_string(),
            parts: ALL_PARTS,
            ..NamedCellStyle::default()
        }
    }

    #[test]
    fn a_list_needs_distinct_well_formed_names() {
        assert!(check_cell_styles(&[style("강조"), style("제목 5")]).is_ok());
        for bad in ["", " 앞공백", "Normal", "표준", "a\nb", &"가".repeat(256)] {
            assert!(check_cell_styles(&[style(bad)]).is_err(), "{bad:?}");
        }
        assert!(check_cell_styles(&[style("Good"), style("good")]).is_err());
        // The characters of markup are text of a name; the writers escape them.
        assert!(check_cell_styles(&[style("<b> & \"q\"")]).is_ok());
        let mut odd = style("x");
        for hyperlink in [8, 9] {
            odd.builtin_id = Some(hyperlink);
            assert!(
                odd.validate().is_err(),
                "builtin {hyperlink} is the hyperlink style of the links"
            );
        }
        odd.builtin_id = None;
        odd.parts = 0x40;
        assert!(odd.validate().is_err());
        odd.parts = ALL_PARTS;
        odd.builtin_id = Some(54);
        assert!(odd.validate().is_err());
        odd.builtin_id = Some(26);
        odd.num_fmt_code = Some("0.00".into());
        assert!(odd.validate().is_ok());
        odd.font_name = Some("<font>".into());
        assert!(odd.validate().is_err());
    }

    #[test]
    fn the_style_id_packs_beside_the_colours_without_growing_the_key() {
        use crate::sheet_styling::{CellBorders, StyleKey};
        assert_eq!(
            std::mem::size_of::<StyleKey>(),
            2 * std::mem::size_of::<u64>() + std::mem::size_of::<CellBorders>()
        );
        let keys: Vec<StyleKey> = [0u16, 1, 999, 0x3FFF]
            .into_iter()
            .map(|id| {
                let style = CellStyle {
                    cell_style: id,
                    fill: Some(0xFF_FFFF),
                    font_color: Some(0x12_3456),
                    ..CellStyle::default()
                };
                let key = style.key();
                assert_eq!(key.cell_style(), id);
                assert_eq!(
                    (key.fill(), key.font_color()),
                    (Some(0xFF_FFFF), Some(0x12_3456))
                );
                key
            })
            .collect();
        assert!(
            keys.windows(2).all(|w| w[0] != w[1]),
            "each id is its own key"
        );
        assert!(
            keys.windows(2)
                .all(|w| w[0].font_part() == w[1].font_part()),
            "the font part ignores the id"
        );
    }

    #[test]
    fn the_list_has_a_limit() {
        let many: Vec<_> = (0..=MAX_CELL_STYLES)
            .map(|i| style(&format!("s{i}")))
            .collect();
        assert!(matches!(
            check_cell_styles(&many),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
    }
}
