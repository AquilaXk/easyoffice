//! DOCX picture import: resolves `w:drawing` -> `a:blip r:embed` through the part's
//! relationships to a `word/media` entry and builds a validated [`RichImage`]. A picture that is
//! not PNG/JPEG, is damaged or exceeds a size limit is skipped with a warning; the whole-document
//! count and byte limits are enforced by the caller.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::rich_document::safe_link_target;
use crate::rich_image_layout::{
    degrees_of_drawing_angle, RichImageCrop, RichImageLayout, RichImageWrap,
};
use crate::rich_xml::toggle_on;
use crate::xml_stream::{attr, XmlEvent, XmlReader};
use crate::{EasyOfficeError, RichImage, XmlSanitizer, ZipArchiveEntry};

const DOCUMENT_RELS_PATH: &str = "word/_rels/document.xml.rels";
const WORD_DIR: &str = "word/";
const IMAGE_REL_SUFFIX: &str = "/image";
const HYPERLINK_REL_SUFFIX: &str = "/hyperlink";
const HEADER_REL_SUFFIX: &str = "/header";
const FOOTER_REL_SUFFIX: &str = "/footer";

/// Parsed relationships of `word/document.xml.rels`, extracted in a single pass.
pub(crate) struct DocxRelationships<'a> {
    pub(crate) links: HashMap<String, String>,
    pub(crate) frame_targets: HashMap<String, String>,
    pub(crate) media: DocxMedia<'a>,
}

impl<'a> DocxRelationships<'a> {
    pub(crate) fn load(entries: &'a [ZipArchiveEntry]) -> Result<Self, EasyOfficeError> {
        let mut links = HashMap::new();
        let mut frame_targets = HashMap::new();
        let mut by_rel = HashMap::new();

        let entry_by_path: HashMap<&str, &'a ZipArchiveEntry> =
            entries.iter().map(|e| (e.path.as_str(), e)).collect();

        if let Some(&rels) = entry_by_path.get(DOCUMENT_RELS_PATH) {
            let xml = std::str::from_utf8(&rels.data).map_err(|_| {
                EasyOfficeError::InvalidUtf8(format!("{DOCUMENT_RELS_PATH} UTF-8 오류"))
            })?;
            XmlSanitizer::validate_safe_xml(xml)?;
            for event in XmlReader::new(xml) {
                let XmlEvent::Start { name, attrs } = event? else {
                    continue;
                };
                if name != "Relationship" {
                    continue;
                }
                let (Some(id), Some(target)) = (attr(&attrs, "Id"), attr(&attrs, "Target")) else {
                    continue;
                };
                let rel_type = attr(&attrs, "Type").unwrap_or_default();
                let external = attr(&attrs, "TargetMode").as_deref() == Some("External");

                if rel_type.ends_with(HYPERLINK_REL_SUFFIX) {
                    if let Some(url) = safe_link_target(&target) {
                        links.insert(id.to_string(), url.to_string());
                    }
                } else if rel_type.ends_with(HEADER_REL_SUFFIX)
                    || rel_type.ends_with(FOOTER_REL_SUFFIX)
                {
                    if !external {
                        if let Some(path) = resolve_target(&target) {
                            frame_targets.insert(id.to_string(), path);
                        }
                    }
                } else if rel_type.ends_with(IMAGE_REL_SUFFIX) && !external {
                    let entry = resolve_target(&target)
                        .and_then(|path| entry_by_path.get(path.as_str()).copied());
                    if let Some(entry) = entry {
                        by_rel.insert(id.to_string(), entry);
                    }
                }
            }
        }

        Ok(Self {
            links,
            frame_targets,
            media: DocxMedia::new(by_rel),
        })
    }
}

/// Relationship id -> address of the external hyperlinks of `word/document.xml`. An address that
/// is not a [`safe_link_target`] is left out, so its text reads as plain text.
#[expect(
    dead_code,
    reason = "compatibility wrapper over DocxRelationships::load"
)]
pub(crate) fn load_docx_hyperlinks(
    entries: &[ZipArchiveEntry],
) -> Result<HashMap<String, String>, EasyOfficeError> {
    Ok(DocxRelationships::load(entries)?.links)
}

/// Relationship id -> part path of the header and footer parts of `word/document.xml`.
pub(crate) fn load_docx_frame_targets(
    entries: &[ZipArchiveEntry],
) -> Result<HashMap<String, String>, EasyOfficeError> {
    Ok(DocxRelationships::load(entries)?.frame_targets)
}

/// Result of reading one `w:drawing`.
pub(crate) enum DrawingOutcome {
    Picture(RichImage),
    /// Not an embedded picture, or a picture that was rejected; the text is the warning.
    Skipped(String),
}

/// Relationship id -> media entry of `word/document.xml`.
pub(crate) struct DocxMedia<'a> {
    by_rel: HashMap<String, &'a ZipArchiveEntry>,
    /// The picture of each media entry read so far, so one referenced again is neither checked
    /// (PNG CRC) nor copied again. Its alternative text is set per reference.
    pictures: RefCell<HashMap<&'a str, Result<RichImage, EasyOfficeError>>>,
}

/// Part path a relationship `target` refers to, or `None` when it could leave the package.
fn resolve_target(target: &str) -> Option<String> {
    let path = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_string(),
        None => format!("{WORD_DIR}{target}"),
    };
    let escapes = path.split('/').any(|seg| seg == ".." || seg == ".");
    (!escapes && !path.contains('\\')).then_some(path)
}

impl<'a> DocxMedia<'a> {
    #[allow(dead_code, reason = "exercised by rich_read_ooxml unit tests")]
    pub(crate) fn load(entries: &'a [ZipArchiveEntry]) -> Result<Self, EasyOfficeError> {
        Ok(DocxRelationships::load(entries)?.media)
    }

    fn new(by_rel: HashMap<String, &'a ZipArchiveEntry>) -> Self {
        Self {
            by_rel,
            pictures: RefCell::default(),
        }
    }

    /// The picture stored in `entry`, validated on its first use only.
    fn picture(&self, entry: &'a ZipArchiveEntry, alt: &str) -> Result<RichImage, EasyOfficeError> {
        self.pictures
            .borrow_mut()
            .entry(entry.path.as_str())
            .or_insert_with(|| RichImage::new(entry.data.clone(), ""))
            .clone()
            .map(|image| image.with_alt(alt))
    }
}

/// Fields collected from the events of one drawing.
#[derive(Default)]
struct DrawingFields<'e> {
    embed: Option<Cow<'e, str>>,
    alt: Option<Cow<'e, str>>,
    extent: Option<(u64, u64)>,
    /// `wp:anchor` (a floating picture), its `behindDoc`, and the wrap element it holds.
    anchored: bool,
    behind: bool,
    wrap: Option<RichImageWrap>,
    /// `a:srcRect` (when it is a crop and not an overscan), and `rot` of the picture's `a:xfrm`.
    crop: Option<RichImageCrop>,
    rotation: Option<u16>,
}

impl DrawingFields<'_> {
    /// The picture's wrap, crop and rotation; a crop that leaves nothing of a side reads as no crop.
    fn layout(&self) -> RichImageLayout {
        let wrap = if !self.anchored {
            RichImageWrap::Inline
        } else {
            self.wrap.unwrap_or(if self.behind {
                RichImageWrap::Behind
            } else {
                RichImageWrap::InFront
            })
        };
        let layout = RichImageLayout {
            wrap,
            crop: self.crop.unwrap_or_default(),
            rotation_degrees: self.rotation.unwrap_or(0),
        };
        layout.checked().unwrap_or(RichImageLayout {
            crop: RichImageCrop::default(),
            ..layout
        })
    }
}

fn scan_drawing<'e>(events: &[XmlEvent<'e>]) -> DrawingFields<'e> {
    let mut fields = DrawingFields::default();
    for event in events {
        let XmlEvent::Start { name, attrs } = event else {
            continue;
        };
        match *name {
            "wp:anchor" => {
                fields.anchored = true;
                fields.behind = toggle_on(attr(attrs, "behindDoc").as_deref());
            }
            "wp:wrapSquare" | "wp:wrapTight" | "wp:wrapThrough" => {
                fields.wrap = fields.wrap.or(Some(RichImageWrap::Square));
            }
            "wp:wrapTopAndBottom" => {
                fields.wrap = fields.wrap.or(Some(RichImageWrap::TopBottom));
            }
            "a:srcRect" if fields.crop.is_none() => {
                // Each side is a whole number of thousandths of a percent; a missing one is 0 and a negative one (the
                // picture is padded, not cut) leaves the picture whole.
                let side = |key| match attr(attrs, key) {
                    None => Some(0),
                    Some(v) => v.trim().parse::<u32>().ok(),
                };
                fields.crop = Some(match (side("l"), side("t"), side("r"), side("b")) {
                    (Some(left), Some(top), Some(right), Some(bottom)) => RichImageCrop {
                        left,
                        top,
                        right,
                        bottom,
                    },
                    _ => RichImageCrop::default(),
                });
            }
            "a:xfrm" if fields.rotation.is_none() => {
                fields.rotation = Some(
                    attr(attrs, "rot")
                        .and_then(|v| v.trim().parse::<i64>().ok())
                        .map_or(0, degrees_of_drawing_angle),
                );
            }
            "a:blip" if fields.embed.is_none() => fields.embed = attr(attrs, "r:embed"),
            "wp:docPr" if fields.alt.is_none() => fields.alt = attr(attrs, "descr"),
            "wp:extent" if fields.extent.is_none() => {
                let side = |key| attr(attrs, key).and_then(|v| v.trim().parse::<u64>().ok());
                fields.extent = side("cx").zip(side("cy"));
            }
            _ => {}
        }
    }
    fields
}

/// Reads the picture of one `w:drawing` subtree (`events` spans its start to its end).
pub(crate) fn drawing_picture(events: &[XmlEvent<'_>], media: &DocxMedia<'_>) -> DrawingOutcome {
    let fields = scan_drawing(events);
    let Some(entry) = fields.embed.as_deref().and_then(|id| media.by_rel.get(id)) else {
        return DrawingOutcome::Skipped(
            "포함된 그림이 아닌 도형·차트 등 그리기 개체는 가져오지 않았습니다.".to_string(),
        );
    };
    let built = media
        .picture(entry, fields.alt.as_deref().unwrap_or_default())
        .map(|mut img| {
            if let Some((cx, cy)) = fields.extent {
                // An out-of-range extent keeps the default size derived from the pixels.
                let _ = img.set_display_emu(cx, cy);
            }
            let _ = img.set_layout(fields.layout());
            img
        });
    match built {
        Ok(img) => DrawingOutcome::Picture(img),
        Err(err) => DrawingOutcome::Skipped(format!(
            "그림 '{}'을 가져오지 않았습니다: {err}",
            entry.path
        )),
    }
}
