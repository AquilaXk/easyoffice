//! Audio and video clips of a slide deck in JSON (`PD-404`), the way pictures travel (`slide_image_table.rs`): each distinct clip
//! is once in a deck-level `media` table of `{ id, ext, mime, kind, dataBase64 }` and a picture element names it with `mediaRef`
//! (its picture is the clip's poster frame). A clip is checked against its format's header and the clip and deck byte limits
//! before it is kept.

use std::collections::HashMap;
use std::fmt::Write;

use easyoffice_formats::{
    base64_codec, EasyOfficeError, ElementFx, MediaClip, MediaFormat, RichSlideDeck, SlideElement,
    MAX_ELEMENTS_PER_DECK, MAX_MEDIA_CLIP_BYTES, MAX_SLIDE_TOTAL_MEDIA_BYTES,
};

use crate::convert_structured::{as_array, as_object, field, invalid, opt_str, Budget, JsonObject};

/// The distinct clips of a deck in the order they are first used, told apart by the buffer they share.
pub(crate) struct MediaTable<'a> {
    ids: HashMap<usize, usize>,
    list: Vec<&'a MediaClip>,
}

impl<'a> MediaTable<'a> {
    pub(crate) fn from_deck(deck: &'a RichSlideDeck) -> Self {
        let mut table = Self {
            ids: HashMap::new(),
            list: Vec::new(),
        };
        for slide in &deck.slides {
            let sound = slide
                .ext
                .transition_sound
                .as_ref()
                .and_then(|s| s.audio.as_ref());
            for clip in slide
                .ext
                .fx
                .iter()
                .filter_map(|f| f.media.as_ref())
                .chain(sound)
            {
                if !table.ids.contains_key(&clip.key()) {
                    table.ids.insert(clip.key(), table.list.len() + 1);
                    table.list.push(clip);
                }
            }
        }
        table
    }

    /// The number the table gives `clip` (`med-N`), when the deck has it.
    pub(crate) fn id_of(&self, clip: &MediaClip) -> Option<usize> {
        self.ids.get(&clip.key()).copied()
    }

    /// `"media":[...],` for the deck object (nothing when the deck has no clip).
    pub(crate) fn write(&self, out: &mut String) {
        if self.list.is_empty() {
            return;
        }
        out.push_str("\"media\":[");
        for (i, clip) in self.list.iter().enumerate() {
            let sep = if i > 0 { "," } else { "" };
            let _ = write!(
                out,
                "{sep}{{\"id\":\"med-{}\",\"ext\":\"{}\",\"mime\":\"{}\",\"kind\":\"{}\",\"dataBase64\":\"{}\"}}",
                i + 1,
                clip.format().extension(),
                clip.format().mime(),
                clip.kind().as_str(),
                base64_codec::encode(clip.bytes())
            );
        }
        out.push_str("],");
    }

    /// `,"mediaRef":"med-N"` of a picture that plays a clip.
    pub(crate) fn write_ref(&self, out: &mut String, fx: Option<&ElementFx>) {
        if let Some(id) = fx
            .and_then(|f| f.media.as_ref())
            .and_then(|clip| self.ids.get(&clip.key()))
        {
            let _ = write!(out, ",\"mediaRef\":\"med-{id}\"");
        }
    }
}

/// The decoded `media` table by id.
pub(crate) type MediaRefs = HashMap<String, MediaClip>;

/// The clips of the `media` table, each decoded once; a clip or a deck total past the limits refuses the request.
pub(crate) fn parse_media_table(
    deck: &JsonObject,
    budget: &mut Budget,
) -> Result<MediaRefs, EasyOfficeError> {
    let mut table = HashMap::new();
    let Some(v) = field(deck, "media") else {
        return Ok(table);
    };
    let entries = as_array(v, "media")?;
    if entries.len() > MAX_ELEMENTS_PER_DECK {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "슬라이드 미디어 표 항목 수가 상한을 초과했습니다.".to_string(),
        ));
    }
    budget.take(entries.len())?;
    let mut total = 0usize;
    for e in entries {
        let o = as_object(e, "media[]")?;
        let id = opt_str(o, "id")?
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("미디어 표 항목에 'id'가 필요합니다."))?;
        let format = opt_str(o, "ext")?
            .and_then(MediaFormat::parse)
            .ok_or_else(|| invalid("미디어 표 항목의 'ext'가 허용 형식이 아닙니다."))?;
        let b64 = opt_str(o, "dataBase64")?
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("미디어 표 항목에 'dataBase64'가 필요합니다."))?;
        // The decoded size is known from the text before anything is decoded.
        let decoded = b64.len() / 4 * 3;
        total = total.saturating_add(decoded);
        if decoded > MAX_MEDIA_CLIP_BYTES + 3 || total > MAX_SLIDE_TOTAL_MEDIA_BYTES + 3 {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "슬라이드 미디어 크기가 상한을 초과했습니다.".to_string(),
            ));
        }
        let bytes = base64_codec::decode(b64)
            .ok_or_else(|| invalid("슬라이드 미디어 Base64 디코딩에 실패했습니다."))?;
        if table
            .insert(id.to_string(), MediaClip::new(bytes, format)?)
            .is_some()
        {
            return Err(invalid(format!("미디어 표 id가 겹칩니다: {id}")));
        }
    }
    Ok(table)
}

/// The element's effects with the clip its `mediaRef` names; a `mediaRef` on anything but a picture or one the table does not
/// have refuses the request.
pub(crate) fn attach_media(
    obj: &JsonObject,
    el: &SlideElement,
    fx: Option<ElementFx>,
    table: &MediaRefs,
) -> Result<Option<ElementFx>, EasyOfficeError> {
    let Some(id) = opt_str(obj, "mediaRef")? else {
        return Ok(fx);
    };
    if !matches!(el, SlideElement::Image { .. }) {
        return Err(invalid("미디어는 그림 개체에만 붙일 수 있습니다."));
    }
    let clip = table
        .get(id)
        .cloned()
        .ok_or_else(|| invalid(format!("미디어 표에 없는 mediaRef입니다: {id}")))?;
    let mut fx = fx.unwrap_or_else(|| ElementFx::new(el.id()));
    fx.media = Some(clip);
    Ok(Some(fx))
}
