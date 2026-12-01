//! Word-processor and shared office native menu items kept outside `items.rs` (`PD-417`).

use super::items::item;
use super::MenuItemSpec;

macro_rules! sc {
    ($id:literal, $label:literal, $cmd:literal) => {
        item($id, $label, None, concat!("studio-cmd:", $cmd))
    };
}

pub const DOC_ITEMS: &[MenuItemSpec] = &[
    sc!("file:doc-properties", "문서 속성…", "doc-properties"),
    sc!("tool:doc-compare", "문서 비교…", "doc-compare"),
];
