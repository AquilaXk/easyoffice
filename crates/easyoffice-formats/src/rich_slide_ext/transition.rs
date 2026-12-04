//! Duration and sound of a slide transition (`p14:dur` and `p:sndAc` of `p:transition`, ODF `smil:dur` and
//! `presentation:sound`), PD-443.
//!
//! Reuse (구현 원칙 3단계): (1) no maintained permissive Rust crate models PresentationML transitions; (2) the sound is the
//! existing [`SlideAnimSound`] (name and validated [`crate::MediaClip`]) and its limits (`MAX_MEDIA_CLIP_BYTES`, the deck
//! total of `check_slide_media`); (3) names and units follow ECMA-376 Part 1 §19.5 and `[MS-PPTX]` `p14:dur`.

use super::SlideAnimSound;
use crate::rich_slide_media::MediaKind;
use crate::EasyOfficeError;

/// Longest transition duration in milliseconds (the animation limit, one minute).
pub const MAX_TRANSITION_MS: u32 = 60_000;

/// Fails when the duration is past [`MAX_TRANSITION_MS`] or the sound has no audio clip.
pub(super) fn validate_transition_timing(
    ms: Option<u32>,
    sound: Option<&SlideAnimSound>,
) -> Result<(), EasyOfficeError> {
    if ms.is_some_and(|v| v > MAX_TRANSITION_MS) {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "슬라이드 전환 기간은 {MAX_TRANSITION_MS}ms 이하여야 합니다."
        )));
    }
    if let Some(s) = sound {
        s.validate()?;
        if s.audio
            .as_ref()
            .is_none_or(|c| c.kind() != MediaKind::Audio)
        {
            return Err(EasyOfficeError::InvalidArgument(
                "슬라이드 전환 소리는 오디오 파일이어야 합니다.".to_string(),
            ));
        }
    }
    Ok(())
}
