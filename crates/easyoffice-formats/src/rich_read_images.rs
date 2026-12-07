//! DOCX picture import: resolves `w:drawing` -> `a:blip r:embed` through the part's
//! relationships to a `word/media` entry and builds a validated [`RichImage`]. A picture that is
//! not PNG/JPEG, is damaged or exceeds a size limit is skipped with a warning; the whole-document
//! count and byte limits are enforced by the caller.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::rich_doc_design::{
    RichImageArrange, RichImageMask, DOCX_BASE_RELATIVE_HEIGHT, MAX_DOC_IMAGE_Z_INDEX,
    MAX_DOC_OBJECT_GROUP_ID,
};
use crate::rich_document::safe_link_target;
use crate::rich_image_layout::{
    degrees_of_drawing_angle, RichImageCrop, RichImageLayout, RichImageWrap,
};
use crate::xml_stream::{attr, XmlEvent, XmlReader};
use crate::{EasyOfficeError, RichImage, XmlSanitizer, ZipArchiveEntry};

const DOCUMENT_RELS_PATH: &str = "word/_rels/document.xml.rels";
const WORD_DIR: &str = "word/";
const IMAGE_REL_SUFFIX: &str = "/image";
const CHART_REL_SUFFIX: &str = "/chart";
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
        let mut charts_by_rel = HashMap::new();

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
                } else if rel_type.ends_with(CHART_REL_SUFFIX) && !external {
                    let entry = resolve_target(&target)
                        .and_then(|path| entry_by_path.get(path.as_str()).copied());
                    if let Some(entry) = entry {
                        charts_by_rel.insert(id.to_string(), entry);
                    }
                }
            }
        }

        Ok(Self {
            links,
            frame_targets,
            media: DocxMedia::new(by_rel, charts_by_rel),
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

/// Relationship id -> media/chart entry of `word/document.xml`.
pub(crate) struct DocxMedia<'a> {
    by_rel: HashMap<String, &'a ZipArchiveEntry>,
    charts_by_rel: HashMap<String, &'a ZipArchiveEntry>,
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

    fn new(
        by_rel: HashMap<String, &'a ZipArchiveEntry>,
        charts_by_rel: HashMap<String, &'a ZipArchiveEntry>,
    ) -> Self {
        Self {
            by_rel,
            charts_by_rel,
            pictures: RefCell::default(),
        }
    }

    /// Validated UTF-8 XML of a `word/charts/chart*.xml` part referenced by `rel_id`.
    pub(crate) fn chart_xml(&self, rel_id: &str) -> Result<Option<&'a str>, EasyOfficeError> {
        let Some(entry) = self.charts_by_rel.get(rel_id).copied() else {
            return Ok(None);
        };
        let xml = std::str::from_utf8(&entry.data)
            .map_err(|_| EasyOfficeError::InvalidUtf8(format!("{} UTF-8 오류", entry.path)))?;
        XmlSanitizer::validate_safe_xml(xml)?;
        Ok(Some(xml))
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
    /// Floating position offsets (`wp:positionH/wp:posOffset`, `wp:positionV/wp:posOffset` in EMU; PD-429).
    pos_x_emu: Option<i64>,
    pos_y_emu: Option<i64>,
    mask_shape: Option<RichImageMask>,
    z_index: Option<i32>,
    locked: bool,
    hidden: bool,
    group_id: Option<u16>,
}

impl DrawingFields<'_> {
    fn arrange(&self) -> RichImageArrange {
        RichImageArrange {
            mask_shape: self.mask_shape,
            z_index: if self.anchored { self.z_index } else { None },
            locked: self.locked,
            hidden: self.hidden,
            group_id: self.group_id,
        }
        .checked()
        .unwrap_or_default()
    }
    /// The picture's wrap, crop, rotation and floating position offsets; out-of-range values fall back safely.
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
        let clamp_pos = |p: Option<i64>| {
            p.filter(|v| {
                (-crate::rich_image_layout::MAX_IMAGE_POS_EMU
                    ..=crate::rich_image_layout::MAX_IMAGE_POS_EMU)
                    .contains(v)
            })
        };
        let layout = RichImageLayout {
            wrap,
            crop: self.crop.unwrap_or_default(),
            rotation_degrees: self.rotation.unwrap_or(0),
            pos_x_emu: if self.anchored {
                clamp_pos(self.pos_x_emu)
            } else {
                None
            },
            pos_y_emu: if self.anchored {
                clamp_pos(self.pos_y_emu).filter(|v| *v != 0)
            } else {
                None
            },
        };
        layout.checked().unwrap_or(RichImageLayout {
            crop: RichImageCrop::default(),
            ..layout
        })
    }
}

fn scan_drawing<'e>(events: &[XmlEvent<'e>]) -> DrawingFields<'e> {
    let mut fields = DrawingFields::default();
    // 0 = none, 1 = inside wp:positionH, 2 = inside wp:positionV
    let mut pos_axis: u8 = 0;
    let mut in_pos_offset = false;
    for event in events {
        match event {
            XmlEvent::End(name) => match *name {
                "wp:positionH" | "wp:positionV" => {
                    pos_axis = 0;
                    in_pos_offset = false;
                }
                "wp:posOffset" => in_pos_offset = false,
                _ => {}
            },
            XmlEvent::Text(text) if in_pos_offset && pos_axis != 0 => {
                if let Ok(emu) = text.trim().parse::<i64>() {
                    if pos_axis == 1 && fields.pos_x_emu.is_none() {
                        fields.pos_x_emu = Some(emu);
                    } else if pos_axis == 2 && fields.pos_y_emu.is_none() {
                        fields.pos_y_emu = Some(emu);
                    }
                }
            }
            XmlEvent::Start { name, attrs } => match *name {
                "wp:anchor" => {
                    fields.anchored = true;
                    fields.behind = attr(attrs, "behindDoc")
                        .as_deref()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                    fields.locked = attr(attrs, "locked")
                        .as_deref()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                    if let Some(delta) = attr(attrs, "relativeHeight")
                        .and_then(|v| v.trim().parse::<i64>().ok())
                        .and_then(|rh| rh.checked_sub(DOCX_BASE_RELATIVE_HEIGHT))
                    {
                        if delta != 0
                            && (-i64::from(MAX_DOC_IMAGE_Z_INDEX)
                                ..=i64::from(MAX_DOC_IMAGE_Z_INDEX))
                                .contains(&delta)
                        {
                            fields.z_index = Some(delta as i32);
                        }
                    }
                }
                "wp:positionH" => pos_axis = 1,
                "wp:positionV" => pos_axis = 2,
                "wp:posOffset" if pos_axis != 0 => in_pos_offset = true,
                "wp:wrapSquare" | "wp:wrapTight" | "wp:wrapThrough" => {
                    fields.wrap = fields.wrap.or(Some(RichImageWrap::Square));
                }
                "wp:wrapTopAndBottom" => {
                    fields.wrap = fields.wrap.or(Some(RichImageWrap::TopBottom));
                }
                "a:srcRect" if fields.crop.is_none() => {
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
                "a:prstGeom" if fields.mask_shape.is_none() => {
                    fields.mask_shape = attr(attrs, "prst")
                        .as_deref()
                        .and_then(RichImageMask::from_ooxml_prst);
                }
                "a:picLocks" => {
                    let on = |k| {
                        attr(attrs, k)
                            .as_deref()
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    };
                    if on("noMove") || on("noResize") {
                        fields.locked = true;
                    }
                }
                "wp:docPr" => {
                    if fields.alt.is_none() {
                        fields.alt = attr(attrs, "descr");
                    }
                    if attr(attrs, "hidden")
                        .as_deref()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                    {
                        fields.hidden = true;
                    }
                    if fields.group_id.is_none() {
                        fields.group_id = attr(attrs, "title")
                            .and_then(|t| {
                                t.strip_prefix("eo-grp:")
                                    .and_then(|s| s.parse::<u16>().ok())
                            })
                            .filter(|g| (1..=MAX_DOC_OBJECT_GROUP_ID).contains(g));
                    }
                }
                "wp:extent" if fields.extent.is_none() => {
                    let side = |key| attr(attrs, key).and_then(|v| v.trim().parse::<u64>().ok());
                    fields.extent = side("cx").zip(side("cy"));
                }
                _ => {}
            },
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
            let _ = img.set_arrange(fields.arrange());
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
