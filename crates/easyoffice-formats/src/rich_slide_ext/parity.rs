//! Slide parity model extensions (`PD-427` / `PD-428`):
//! - Deck theme fonts (`a:fontScheme`), master text defaults (`p:txStyles`), and master canvas objects (`slideMaster1.xml`)
//! - Gradient/picture element fills (`a:gradFill`, `a:blipFill`) and WordArt fill/3D extrusion (`a:sp3d`)
//! - Per-run and per-paragraph rich slide text with outline indentation levels (`0..=4`)
//! - Media playback/trim options (`p:cMediaNode`, `p14:trim`) and animation sounds (`p:stSnd`/`p:snd`)
//!
//! Reuse (구현 원칙 3단계):
//! (1) No maintained permissive Rust crate models PresentationML master elements, `a:fontScheme`, rich runs,
//!     or `p:stSnd` sounds; (2) reuses existing `RichImage`, `MediaClip`, `SlideElement`, `SlideParaFmt`,
//!     `SlideTextAlign`, `clean_face`, and `normalize_hex_color`; (3) clean-room ECMA-376 Part 1 (§§19.3, 19.5,
//!     20.1, 21.1) and ODF 1.3 data structures with Fail-Closed bounds.

use super::{
    check_hex, check_range, clean_face, SlideParaFmt, MAX_FACE_CHARS, MAX_SCHEME_NAME_CHARS,
};
use crate::rich_document::normalize_hex_color;
use crate::rich_slide::{SlideElement, SlideTextAlign, MAX_SLIDE_TEXT_BYTES};
use crate::rich_slide_media::MediaClip;
use crate::{EasyOfficeError, RichImage};

pub const MAX_MASTER_ELEMENTS: usize = 32;
pub const MAX_SLIDE_RICH_PARAS: usize = 256;
pub const MAX_SLIDE_RUNS_PER_PARA: usize = 128;
pub const MAX_SLIDE_OUTLINE_LEVEL: u8 = 4;
pub const MAX_TEXT_EXTRUSION_PT: f64 = 144.0;
pub const MAX_MEDIA_TRIM_MS: u32 = 86_400_000;
pub const DEFAULT_MASTER_TITLE_PT: f64 = 44.0;
pub const DEFAULT_MASTER_BODY_PT: f64 = 28.0;

/// Built-in animation sound presets supported in PPTX (`p:stSnd`/`p:snd`) and WebUI audio synth.
pub const ANIM_SOUND_PRESETS: [&str; 7] = [
    "chime", "applause", "click", "laser", "whoosh", "drumroll", "camera",
];

/// Theme font pair (`a:fontScheme`: major heading fonts and minor body fonts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeFontScheme {
    pub name: String,
    pub major_latin: String,
    pub major_ea: String,
    pub minor_latin: String,
    pub minor_ea: String,
}

impl ThemeFontScheme {
    pub fn checked(
        name: &str,
        major_latin: &str,
        major_ea: &str,
        minor_latin: &str,
        minor_ea: &str,
    ) -> Option<Self> {
        let clean_name: String = name
            .trim()
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '"' | '&'))
            .take(MAX_SCHEME_NAME_CHARS)
            .collect();
        Some(Self {
            name: if clean_name.is_empty() {
                "EasyOffice".to_string()
            } else {
                clean_name
            },
            major_latin: clean_face(major_latin)?,
            major_ea: clean_face(major_ea)?,
            minor_latin: clean_face(minor_latin)?,
            minor_ea: clean_face(minor_ea)?,
        })
    }

    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        let faces = [
            &self.major_latin,
            &self.major_ea,
            &self.minor_latin,
            &self.minor_ea,
        ];
        if self.name.chars().count() > MAX_SCHEME_NAME_CHARS
            || faces
                .iter()
                .any(|f| clean_face(f).as_deref() != Some(f.as_str()))
        {
            return Err(EasyOfficeError::InvalidArgument(
                "슬라이드 테마 글꼴 구성이 올바르지 않습니다.".to_string(),
            ));
        }
        Ok(())
    }
}

/// Master placeholder default text sizing and color (`p:txStyles` on `slideMaster1.xml`).
#[derive(Debug, Clone, PartialEq)]
pub struct MasterTextDefaults {
    pub title_size_pt: f64,
    pub title_color: Option<String>,
    pub body_size_pt: f64,
    pub body_color: Option<String>,
}

impl Default for MasterTextDefaults {
    fn default() -> Self {
        Self {
            title_size_pt: DEFAULT_MASTER_TITLE_PT,
            title_color: None,
            body_size_pt: DEFAULT_MASTER_BODY_PT,
            body_color: None,
        }
    }
}

impl MasterTextDefaults {
    pub fn is_default(&self) -> bool {
        (self.title_size_pt - DEFAULT_MASTER_TITLE_PT).abs() < 0.01
            && (self.body_size_pt - DEFAULT_MASTER_BODY_PT).abs() < 0.01
            && self.title_color.is_none()
            && self.body_color.is_none()
    }

    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        for (sz, label) in [
            (self.title_size_pt, "마스터 제목 크기"),
            (self.body_size_pt, "마스터 본문 크기"),
        ] {
            if !sz.is_finite() || !(6.0..=144.0).contains(&sz) {
                return Err(EasyOfficeError::InvalidArgument(format!(
                    "{label}는 6~144pt여야 합니다."
                )));
            }
        }
        if let Some(c) = &self.title_color {
            check_hex(c, "masterDefaults.titleColor")?;
        }
        if let Some(c) = &self.body_color {
            check_hex(c, "masterDefaults.bodyColor")?;
        }
        Ok(())
    }
}

/// Gradient or picture fill for a slide shape, text box, or WordArt glyph fill (`a:gradFill`/`a:blipFill`).
#[derive(Debug, Clone, PartialEq)]
pub enum SlideElementFill {
    Gradient {
        from: String,
        to: String,
        angle_deg: u16,
    },
    Picture(RichImage),
}

impl SlideElementFill {
    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        match self {
            Self::Gradient {
                from,
                to,
                angle_deg,
            } => {
                check_hex(from, "fillExt.from")?;
                check_hex(to, "fillExt.to")?;
                if *angle_deg >= 360 {
                    return Err(EasyOfficeError::InvalidArgument(
                        "채우기 그라데이션 각도는 0 이상 360 미만이어야 합니다.".to_string(),
                    ));
                }
                Ok(())
            }
            Self::Picture(_) => Ok(()),
        }
    }
}

/// One formatted text run inside a slide paragraph (`a:r` / `text:span`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlideTextRun {
    pub text: String,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub color: Option<String>,
    pub font_size_pt: Option<f64>,
    pub font: Option<String>,
    pub east_font: Option<String>,
    /// Single strikethrough (`strike="sngStrike"`), PD-443.
    pub strike: Option<bool>,
    /// Space added after each character in hundredths of a point (`a:rPr spc`), PD-443.
    pub spacing_cpt: Option<i32>,
}

/// Largest character spacing either way, in hundredths of a point (`spc` of `ST_TextPoint`: 4,000 pt), PD-443.
pub const MAX_SPACING_CPT: i32 = 400_000;

/// Fails when `spacing_cpt` is outside the `spc` range of `ST_TextPoint`.
pub fn check_spacing_cpt(spacing_cpt: Option<i32>) -> Result<(), EasyOfficeError> {
    match spacing_cpt {
        Some(v) if !(-MAX_SPACING_CPT..=MAX_SPACING_CPT).contains(&v) => {
            Err(EasyOfficeError::InvalidArgument(format!(
                "슬라이드 문자 간격은 -{MAX_SPACING_CPT}~{MAX_SPACING_CPT}(1/100pt)여야 합니다."
            )))
        }
        _ => Ok(()),
    }
}

impl SlideTextRun {
    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        check_spacing_cpt(self.spacing_cpt)?;
        if self.text.len() > MAX_SLIDE_TEXT_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "슬라이드 텍스트 런 길이가 상한을 초과했습니다.".to_string(),
            ));
        }
        if let Some(c) = &self.color {
            if normalize_hex_color(c).is_none() {
                return Err(EasyOfficeError::InvalidArgument(format!(
                    "슬라이드 텍스트 런 색이 올바르지 않습니다: {c}"
                )));
            }
        }
        if let Some(sz) = self.font_size_pt {
            if !sz.is_finite() || !(6.0..=144.0).contains(&sz) {
                return Err(EasyOfficeError::InvalidArgument(
                    "슬라이드 텍스트 런 크기는 6~144pt여야 합니다.".to_string(),
                ));
            }
        }
        for f in [&self.font, &self.east_font].into_iter().flatten() {
            if f.chars().count() > MAX_FACE_CHARS || clean_face(f).as_deref() != Some(f.as_str()) {
                return Err(EasyOfficeError::InvalidArgument(
                    "슬라이드 텍스트 런 글꼴 이름이 올바르지 않습니다.".to_string(),
                ));
            }
        }
        Ok(())
    }
}

/// One paragraph with per-paragraph alignment, outline level (`0..=4`), paragraph format, and runs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlideRichParagraph {
    pub level: u8,
    pub align: Option<SlideTextAlign>,
    pub para: Option<SlideParaFmt>,
    pub runs: Vec<SlideTextRun>,
}

impl SlideRichParagraph {
    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        if self.level > MAX_SLIDE_OUTLINE_LEVEL {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "슬라이드 문단 들여쓰기 수준은 0~{MAX_SLIDE_OUTLINE_LEVEL}이어야 합니다."
            )));
        }
        if self.runs.len() > MAX_SLIDE_RUNS_PER_PARA {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "슬라이드 문단 런 수가 상한({MAX_SLIDE_RUNS_PER_PARA})을 초과했습니다."
            )));
        }
        if let Some(p) = &self.para {
            p.validate()?;
        }
        for run in &self.runs {
            run.validate()?;
        }
        Ok(())
    }

    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        for run in &self.runs {
            s.push_str(&run.text);
        }
        s
    }
}

/// Playback and trim options for an embedded slide media clip (`p:cMediaNode` / `p14:trim`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaPlaybackOpts {
    pub auto_play: bool,
    pub loop_playback: bool,
    pub volume_pct: u8,
    pub hide_during_show: bool,
    pub trim_start_ms: u32,
    pub trim_end_ms: Option<u32>,
}

impl Default for MediaPlaybackOpts {
    fn default() -> Self {
        Self {
            auto_play: false,
            loop_playback: false,
            volume_pct: 80,
            hide_during_show: false,
            trim_start_ms: 0,
            trim_end_ms: None,
        }
    }
}

impl MediaPlaybackOpts {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        if self.volume_pct > 100 {
            return Err(EasyOfficeError::InvalidArgument(
                "미디어 볼륨은 0~100%여야 합니다.".to_string(),
            ));
        }
        if self.trim_start_ms > MAX_MEDIA_TRIM_MS
            || self.trim_end_ms.is_some_and(|e| e > MAX_MEDIA_TRIM_MS)
        {
            return Err(EasyOfficeError::InvalidArgument(
                "미디어 트리밍 시간이 상한을 초과했습니다.".to_string(),
            ));
        }
        if let Some(end) = self.trim_end_ms {
            if end < self.trim_start_ms {
                return Err(EasyOfficeError::InvalidArgument(
                    "미디어 종료 시간은 시작 시간보다 크거나 같아야 합니다.".to_string(),
                ));
            }
        }
        Ok(())
    }
}

/// Animation sound effect (`p:stSnd` / `p:snd` + optional embedded WAV/MP3 clip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideAnimSound {
    pub name: String,
    pub audio: Option<MediaClip>,
}

impl SlideAnimSound {
    pub fn checked_name(raw: &str) -> Option<String> {
        let s: String = raw
            .trim()
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '"' | '&' | '/' | '\\'))
            .take(64)
            .collect();
        (!s.is_empty()).then_some(s)
    }

    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        if Self::checked_name(&self.name).as_deref() != Some(self.name.as_str()) {
            return Err(EasyOfficeError::InvalidArgument(
                "애니메이션 소리 이름이 올바르지 않습니다.".to_string(),
            ));
        }
        Ok(())
    }
}

/// Validates master elements on a deck (no charts/tables/nested media on master, bounded <= 32).
pub fn validate_master_elements(elements: &[SlideElement]) -> Result<(), EasyOfficeError> {
    if elements.len() > MAX_MASTER_ELEMENTS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 마스터 개체 수가 상한({MAX_MASTER_ELEMENTS})을 초과했습니다."
        )));
    }
    let mut ids = std::collections::HashSet::with_capacity(elements.len());
    for el in elements {
        el.rect().validate()?;
        if !ids.insert(el.id()) {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "슬라이드 마스터 개체 ID가 중복되었습니다: {}",
                el.id()
            )));
        }
    }
    Ok(())
}

/// Validates a list of rich slide paragraphs.
pub fn validate_rich_paragraphs(paragraphs: &[SlideRichParagraph]) -> Result<(), EasyOfficeError> {
    if paragraphs.len() > MAX_SLIDE_RICH_PARAS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 서식 문단 수가 상한({MAX_SLIDE_RICH_PARAS})을 초과했습니다."
        )));
    }
    for p in paragraphs {
        p.validate()?;
    }
    Ok(())
}

/// Validates optional WordArt 3D extrusion depth (`a:sp3d`).
pub fn validate_extrusion(pt: Option<f64>) -> Result<(), EasyOfficeError> {
    if let Some(v) = pt {
        check_range(v, MAX_TEXT_EXTRUSION_PT, "글자 3차원 깊이")?;
    }
    Ok(())
}
