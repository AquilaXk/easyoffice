//! The per-sheet format tables of an open answer (PD-193, PD-244): the number format codes and font family names a sheet's cells use, in
//! first-use order, with a constant-time lookup from a cell's id to its 1-based entry. Moved out of `convert_open.rs` (PD-404) to keep it
//! under the line ceiling.

use easyoffice_formats::{resolve_code, resolve_font_name, SheetStyling, CUSTOM_BASE};

/// The number format codes a sheet's cells use, in first-use order, with a constant-time lookup
/// from a cell's format id to its 1-based entry (PD-193). Built-in ids resolve to their code, so
/// the page never needs the id table.
pub(crate) struct NumFmtIndex<'a> {
    pub(crate) codes: Vec<&'a str>,
    entry_of: Vec<u16>,
}

impl<'a> NumFmtIndex<'a> {
    pub(crate) fn build(styling: Option<&'a SheetStyling>) -> Self {
        let mut index = Self {
            codes: Vec::new(),
            entry_of: Vec::new(),
        };
        let Some(styling) = styling else {
            return index;
        };
        let slots = usize::from(CUSTOM_BASE) + styling.num_fmts.len();
        for style in styling.cells.values() {
            let id = usize::from(style.num_fmt);
            if id == 0 || id >= slots {
                continue;
            }
            if index.entry_of.is_empty() {
                index.entry_of = vec![0; slots];
            }
            if index.entry_of[id] != 0 {
                continue;
            }
            if let Some(code) = resolve_code(style.num_fmt, &styling.num_fmts) {
                index.codes.push(code);
                index.entry_of[id] = index.codes.len() as u16;
            }
        }
        index
    }

    pub(crate) fn entry(&self, num_fmt: u16) -> Option<u16> {
        self.entry_of
            .get(usize::from(num_fmt))
            .copied()
            .filter(|&e| e != 0)
    }
}

/// The non-default font family names a sheet's cells use, in first-use order, with an `O(1)` lookup
/// from `CellStyle::font` to its 1-based `"fn"` entry (PD-244).
pub(crate) struct FontIndex<'a> {
    pub(crate) names: Vec<&'a str>,
    entry_of: Vec<u16>,
}

impl<'a> FontIndex<'a> {
    pub(crate) fn build(styling: Option<&'a SheetStyling>) -> Self {
        let mut index = Self {
            names: Vec::new(),
            entry_of: Vec::new(),
        };
        let Some(styling) = styling.filter(|s| !s.fonts.is_empty()) else {
            return index;
        };
        let slots = styling.fonts.len() + 1;
        for style in styling.cells.values() {
            let id = usize::from(style.font);
            if id == 0 || id >= slots {
                continue;
            }
            if index.entry_of.is_empty() {
                index.entry_of = vec![0; slots];
            }
            if index.entry_of[id] != 0 {
                continue;
            }
            if let Some(name) = resolve_font_name(style.font, &styling.fonts) {
                index.names.push(name);
                index.entry_of[id] = index.names.len() as u16;
            }
        }
        index
    }

    pub(crate) fn entry(&self, font: u16) -> Option<u16> {
        self.entry_of
            .get(usize::from(font))
            .copied()
            .filter(|&e| e != 0)
    }
}
