//! Direction and vertical place of the text of a text box or shape (`a:bodyPr` `vert` and `anchor`), PD-449: the `텍스트 방향`
//! and `텍스트 맞춤` commands of the 홈 > 단락 group. Both are read from files, so a value the editor does not offer is not
//! kept (the text then runs horizontally and starts at the top or the shape's own default).
//!
//! Reuse (구현 원칙 3단계): (1) no maintained Rust crate reads PresentationML text bodies; (2) the shape reader and writer of the
//! deck already carry `a:bodyPr` (`pptx_ext_read.rs`, `pptx_ext_write/text_fx.rs`) and take these two attributes in; (3) the
//! values are the ECMA-376 Part 1 20.1.10.83 `ST_TextVerticalType` and 20.1.10.59 `ST_TextAnchoringType` names.

/// How the lines of a text run: turned a quarter to the right or the left, or one letter above the other. Horizontal text
/// has no value (`None` in [`super::ElementFx::text_dir`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideTextDir {
    /// `vert`: all text turned 90 degrees.
    Rotate90,
    /// `vert270`: all text turned 270 degrees.
    Rotate270,
    /// `wordArtVert`: the letters stacked.
    Stacked,
}

impl SlideTextDir {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rotate90 => "rotate90",
            Self::Rotate270 => "rotate270",
            Self::Stacked => "stacked",
        }
    }

    /// The editor's name (`as_str`); `None` for anything else, the horizontal `horz` included.
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Rotate90, Self::Rotate270, Self::Stacked]
            .into_iter()
            .find(|d| s == d.as_str())
    }

    pub const fn ooxml_vert(self) -> &'static str {
        match self {
            Self::Rotate90 => "vert",
            Self::Rotate270 => "vert270",
            Self::Stacked => "wordArtVert",
        }
    }

    /// The `vert` of a file; the other values (`horz`, `eaVert`, `mongolianVert`, ...) read as horizontal.
    pub fn from_ooxml(vert: &str) -> Option<Self> {
        [Self::Rotate90, Self::Rotate270, Self::Stacked]
            .into_iter()
            .find(|d| vert == d.ooxml_vert())
    }
}

/// Where the text sits in the height of its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideTextAnchor {
    Top,
    Middle,
    Bottom,
}

impl SlideTextAnchor {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Middle => "middle",
            Self::Bottom => "bottom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Top, Self::Middle, Self::Bottom]
            .into_iter()
            .find(|a| s == a.as_str())
    }

    pub const fn ooxml_anchor(self) -> &'static str {
        match self {
            Self::Top => "t",
            Self::Middle => "ctr",
            Self::Bottom => "b",
        }
    }

    /// The `anchor` of a file; the justified and distributed values (`just`, `dist`) and unknown ones are not kept.
    pub fn from_ooxml(anchor: &str) -> Option<Self> {
        [Self::Top, Self::Middle, Self::Bottom]
            .into_iter()
            .find(|a| anchor == a.ooxml_anchor())
    }
}
