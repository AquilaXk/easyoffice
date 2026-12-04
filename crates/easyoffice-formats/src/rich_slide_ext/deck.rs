//! Deck-wide settings of a slide deck (`DeckSettings`) and the theme color scheme (`ColorScheme`).

use super::{CustomShow, DeckSection, HandoutFooter, MasterTextDefaults, ThemeFontScheme};
use crate::rich_document::normalize_hex_color;
use crate::rich_slide::SlideElement;
use crate::rich_slide_guides::SlideGuide;

/// Deck-wide settings that sit outside any one slide: the slide show's repeat flag (`p:showPr loop`), its manual advance
/// (`useTimings="0"`) and the color scheme (`a:clrScheme` of the theme), PD-398.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeckSettings {
    /// The show starts again after the last slide (`loop="1"`).
    pub show_loop: bool,
    /// The show moves on by hand only and ignores the slides' advance times (`useTimings="0"`).
    pub manual_advance: bool,
    /// The theme's color scheme when it is not the default one.
    pub color_scheme: Option<ColorScheme>,
    /// The drawing guides (`p:guideLst` of the view part) and whether they are shown, PD-402.
    pub guides: Vec<SlideGuide>,
    pub show_guides: bool,
    /// The view part a PPTX came with, kept so a save writes its other views back as they were (see `rich_slide_guides.rs`).
    pub view_props: Option<String>,
    /// Clips a file named but this reader did not keep (a link outside the file, a format or size not allowed), PD-404. Not written.
    pub media_dropped: u32,
    /// Presentation core properties (`docProps/core.xml` for PPTX, `meta.xml` for ODP, PD-417).
    pub properties: crate::CoreProperties,
    /// Theme font scheme (`a:fontScheme`: major/minor Latin & East Asian fonts), PD-427.
    pub font_scheme: Option<ThemeFontScheme>,
    /// Slide master text defaults (`p:txStyles` title/body font size and color), PD-427.
    pub master_defaults: Option<MasterTextDefaults>,
    /// Non-placeholder objects drawn on `slideMaster1.xml` behind every slide, PD-427.
    pub master_elements: Vec<SlideElement>,
    /// Notes and handout header/footer fields (`p:handoutMaster` / ODP `settings.xml`), PD-434.
    pub handout_footer: HandoutFooter,
    /// Custom slide shows (`p:custShowLst`, ODF `presentation:show`), PD-445.
    pub custom_shows: Vec<CustomShow>,
    /// Sections (`p14:sectionLst`; not saved to ODP), PD-445.
    pub sections: Vec<DeckSection>,
    /// Comments a PPTX read left out (over the limits, unreadable, or modern ones), warned about when it is opened. Not written, PD-449.
    pub comment_loss: super::CommentLoss,
}

/// Number of colors in a DrawingML color scheme: dk1, lt1, dk2, lt2, accent1 to accent6, hlink, folHlink.
pub const COLOR_SCHEME_SLOTS: usize = 12;
/// Longest color scheme name (in characters).
pub const MAX_SCHEME_NAME_CHARS: usize = 64;

/// A DrawingML color scheme: a name and twelve `RRGGBB` colors in the order of [`COLOR_SCHEME_SLOTS`].
#[derive(Debug, Clone, PartialEq)]
pub struct ColorScheme {
    pub name: String,
    pub colors: [String; COLOR_SCHEME_SLOTS],
}

impl ColorScheme {
    /// The scheme with every color normalized to `RRGGBB`; `None` when a color is not one or there are not twelve.
    pub fn checked(name: &str, colors: &[String]) -> Option<Self> {
        let colors: Vec<String> = colors
            .iter()
            .map(|c| normalize_hex_color(c))
            .collect::<Option<_>>()?;
        Some(Self {
            name: name
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_SCHEME_NAME_CHARS)
                .collect(),
            colors: colors.try_into().ok()?,
        })
    }
}
