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

/// Most columns a text box keeps. The reference help names no maximum, so this is a bound of our own: far more columns than
/// any box is wide enough for, small enough that a hostile `numCol` cannot make the layout do unbounded work.
pub const MAX_TEXT_COLUMNS: u8 = 16;

/// Widest gap between columns, in hundredths of a point (200 pt, the bound of the paragraph spacing).
pub const MAX_COLUMN_SPACING_CPT: u32 = 20_000;

/// EMU in a hundredth of a point (12,700 EMU make a point).
const EMU_PER_CPT: i64 = 127;

/// The columns the text of a box runs in (`a:bodyPr@numCol` and `@spcCol`): two or more, with the gap between them. One
/// column has no value (`None` in [`super::ElementFx::text_cols`]), PD-465 (`열 추가 또는 제거`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextColumns {
    /// Number of columns, `2..=`[`MAX_TEXT_COLUMNS`].
    pub count: u8,
    /// Gap between two columns in hundredths of a point, `0..=`[`MAX_COLUMN_SPACING_CPT`].
    pub spacing_cpt: u32,
}

impl TextColumns {
    pub fn is_valid(self) -> bool {
        (2..=MAX_TEXT_COLUMNS).contains(&self.count) && self.spacing_cpt <= MAX_COLUMN_SPACING_CPT
    }

    /// The `spcCol` of the columns in EMU.
    pub fn spacing_emu(self) -> i64 {
        i64::from(self.spacing_cpt) * EMU_PER_CPT
    }

    /// The columns of a file's `numCol` and `spcCol`. A count that is not a whole number from 2 to the bound leaves one column
    /// (`None`); a gap that is not a whole number within the bound is no gap, and one that is not a whole hundredth of a point
    /// rounds to the nearest.
    pub fn from_ooxml(num_col: Option<&str>, spc_col: Option<&str>) -> Option<Self> {
        let count = num_col?.parse::<u8>().ok()?;
        let spacing_cpt = spc_col
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|emu| *emu >= 0)
            .map(|emu| emu.saturating_add(EMU_PER_CPT / 2) / EMU_PER_CPT)
            .and_then(|cpt| u32::try_from(cpt).ok())
            .filter(|cpt| *cpt <= MAX_COLUMN_SPACING_CPT)
            .unwrap_or(0);
        let cols = Self { count, spacing_cpt };
        cols.is_valid().then_some(cols)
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
