//! Run time and sound of a slide transition in JSON (`PD-443`): `transitionMs` (milliseconds) and `transitionSound`
//! (`{ "name", "mediaRef" }`, the clip is in the deck-level `media` table of `slide_media_json.rs` and so counts toward its
//! clip and deck byte limits). A duration past the limit, a sound with no table entry or a clip that is not audio refuses
//! the request (Fail-Closed).

use std::fmt::Write;

use easyoffice_formats::{EasyOfficeError, MediaKind, SlideAnimSound, SlideExt, MAX_TRANSITION_MS};

use crate::convert_structured::{as_object, field, invalid, opt_str, JsonObject};
use crate::slide_media_json::{MediaRefs, MediaTable};
use crate::slide_parity_json::num;

/// `transitionMs` and `transitionSound` of one slide object, set on `ext`.
pub(crate) fn parse_transition_timing(
    obj: &JsonObject,
    ext: &mut SlideExt,
    media: &MediaRefs,
) -> Result<(), EasyOfficeError> {
    ext.transition_ms = match num(obj, "transitionMs")? {
        None => None,
        Some(v) if v.fract() == 0.0 && (0.0..=f64::from(MAX_TRANSITION_MS)).contains(&v) => {
            Some(v as u32)
        }
        Some(_) => {
            return Err(invalid(format!(
                "슬라이드 전환 기간은 0~{MAX_TRANSITION_MS}ms여야 합니다."
            )))
        }
    };
    let Some(v) = field(obj, "transitionSound") else {
        return Ok(());
    };
    let o = as_object(v, "transitionSound")?;
    let name = opt_str(o, "name")?
        .and_then(SlideAnimSound::checked_name)
        .ok_or_else(|| invalid("전환 소리 이름이 올바르지 않습니다."))?;
    let id =
        opt_str(o, "mediaRef")?.ok_or_else(|| invalid("전환 소리에 'mediaRef'가 필요합니다."))?;
    let clip = media
        .get(id)
        .filter(|c| c.kind() == MediaKind::Audio)
        .cloned()
        .ok_or_else(|| {
            invalid(format!(
                "전환 소리가 가리키는 오디오가 미디어 표에 없습니다: {id}"
            ))
        })?;
    ext.transition_sound = Some(SlideAnimSound {
        name,
        audio: Some(clip),
    });
    Ok(())
}

/// `,"transitionMs":N` and `,"transitionSound":{...}` of a slide.
pub(crate) fn write_transition_timing(
    out: &mut String,
    ext: &SlideExt,
    media: &MediaTable<'_>,
    push_str: fn(&mut String, &str),
) {
    if let Some(ms) = ext.transition_ms {
        let _ = write!(out, ",\"transitionMs\":{ms}");
    }
    let Some(sound) = &ext.transition_sound else {
        return;
    };
    let Some(id) = sound.audio.as_ref().and_then(|c| media.id_of(c)) else {
        return;
    };
    out.push_str(",\"transitionSound\":{\"name\":");
    push_str(out, &sound.name);
    let _ = write!(out, ",\"mediaRef\":\"med-{id}\"}}");
}
