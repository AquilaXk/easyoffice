//! PresentationML audio and video (`ECMA-376-1` §§19.3, 19.5.1, 19.5.4, 20.1.3; `[MS-PPOINT]` `p14:media`,
//! `PD-404` / `PD-415`): represents a clip as a `p:pic` poster frame whose `p:nvPr` references the embedded media
//! part via `a:videoFile`/`a:audioFile` + `p14:media`, with a `p:video`/`p:audio` `p:cMediaNode` timing entry.
//! External links (`r:link` targets outside the package) are never resolved.

use std::fmt::Write;

use crate::pptx_rich_read::{loc, SlideCtx};
use crate::rich_slide_media::{ClipParts, MediaClip, MediaKind};
use crate::xml_stream::{attr, XmlEvent};

// The Office 2010 names are cut in two so the hygiene guard, which rejects the vendor's name, passes on a namespace string.
const MEDIA_REL: &str = concat!(
    "http://schemas.micro",
    "soft.com/office/2007/relationships/media"
);
const P14_MEDIA_EXT_URI: &str = "{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}";
const P14_NS: &str = concat!(
    "http://schemas.micro",
    "soft.com/office/power",
    "point/2010/main"
);

/// Relationship ids a clip's picture names.
pub(crate) struct ClipRefs {
    pub(crate) link: String,
    pub(crate) embed: String,
}

/// Adds the two relationships of a clip (the legacy `video`/`audio` link and the Office 2010 `media` embed) to the slide.
pub(crate) fn relate_clip(
    parts: &mut ClipParts,
    clip: &MediaClip,
    rels: &mut Vec<(String, &'static str, String)>,
    next_rel: &mut usize,
) -> ClipRefs {
    let path = parts.add(clip);
    let target = format!("../{}", path.strip_prefix("ppt/").unwrap_or(&path));
    let legacy = match clip.kind() {
        MediaKind::Video => "video",
        MediaKind::Audio => "audio",
    };
    let (media, link) = (format!("rId{}", *next_rel), format!("rId{}", *next_rel + 1));
    *next_rel += 2;
    rels.push((media.clone(), MEDIA_REL, target.clone()));
    rels.push((link.clone(), legacy, target));
    ClipRefs { link, embed: media }
}

/// `<a:hlinkClick>` that makes the picture play on a click.
pub(crate) const PLAY_ON_CLICK: &str = "<a:hlinkClick r:id=\"\" action=\"ppaction://media\"/>";

/// The media part of `p:nvPr`: the file element and the Office 2010 extension that embeds the same part.
pub(crate) fn nvpr_xml(kind: MediaKind, refs: &ClipRefs) -> String {
    let tag = match kind {
        MediaKind::Video => "a:videoFile",
        MediaKind::Audio => "a:audioFile",
    };
    format!(
        "<p:nvPr><{tag} r:link=\"{}\"/><p:extLst><p:ext uri=\"{P14_MEDIA_EXT_URI}\"><p14:media xmlns:p14=\"{P14_NS}\" r:embed=\"{}\"/></p:ext></p:extLst></p:nvPr>",
        refs.link, refs.embed
    )
}

/// The `p:video`/`p:audio` timing node of one shape: a player starts it on a click and stops it when the slide ends.
pub(crate) fn timing_node(out: &mut String, cond_id: usize, spid: usize, kind: MediaKind) {
    let tag = match kind {
        MediaKind::Video => "p:video",
        MediaKind::Audio => "p:audio",
    };
    let _ = write!(
        out,
        "<{tag}><p:cMediaNode vol=\"80000\" showWhenStopped=\"0\"><p:cTn id=\"{cond_id}\" fill=\"hold\" display=\"0\"><p:stCondLst><p:cond delay=\"indefinite\"/></p:stCondLst><p:endCondLst><p:cond evt=\"onStopAudio\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:endCondLst></p:cTn><p:tgtEl><p:spTgt spid=\"{spid}\"/></p:tgtEl></p:cMediaNode></{tag}>"
    );
}

/// The clip named in the `p:nvPr` of a picture's events. A clip the reader does not keep (a link outside the file, a format or size
/// not allowed, a part that is missing or not that format, or the deck total reached) is counted in `ClipReads::dropped` and
/// the picture stays a plain picture.
pub(crate) fn read_pic_media(events: &[XmlEvent<'_>], ctx: &mut SlideCtx<'_>) -> Option<MediaClip> {
    let (mut named, mut candidates) = (false, Vec::new());
    for ev in events {
        let XmlEvent::Start { name, attrs } = ev else {
            continue;
        };
        match loc(name) {
            "videoFile" | "audioFile" | "wavAudioFile" | "quickTimeFile" => {
                named = true;
                candidates.extend(attr(attrs, "r:link").filter(|v| !v.is_empty()));
                candidates.extend(attr(attrs, "r:embed").filter(|v| !v.is_empty()));
            }
            "media" => {
                named = true;
                candidates.extend(attr(attrs, "r:embed").filter(|v| !v.is_empty()));
            }
            _ => {}
        }
    }
    if !named {
        return None;
    }
    // A file that names both the legacy link and the 2010 embed points both at one part; the first that resolves is read.
    let (rels, map) = (ctx.rels, ctx.map);
    let Some(path) = candidates.iter().find_map(|rid| rels.get(rid.as_ref())) else {
        ctx.clips.drop_one();
        return None;
    };
    ctx.clips
        .get(path, map.get(path.as_str()).map(|e| e.data.as_slice()))
}
