//! Preview picture inside a saved document (PD-132, PD-239).
//!
//! File managers and recent-document lists show the picture a program stored in the file itself:
//! the `PrvImage` stream of an HWP 5.0 OLE2 container, `Preview/PrvImage.png` of an HWPX package
//! (KS X 6101), `docProps/thumbnail.png` of an OOXML package (`DOCX`, `XLSX`, `PPTX`, `PPSX`),
//! which the package root points to with a `metadata/thumbnail` relationship (ECMA-376 Part 2
//! section 10.1.3.2), and `Thumbnails/thumbnail.png` of an ODF package (`ODT`, `ODS`, `ODP`,
//! ODF 1.2 Part 3 section 3.8). The engine draws no pages, so it never makes the picture: the
//! caller hands over PNG bytes and this module puts them in the file. Every input is checked
//! before anything is parsed (Fail-Closed): the picture must be a structurally valid PNG within
//! the byte and pixel limits, and the document within the size the rewrite is allowed to hold in
//! memory.

use crate::rich_image_probe::probe_png;
use crate::{
    DocumentFormat, EasyOfficeError, Ole2ContainerCodec, ZipArchiveCodec, ZipSecurityPolicy,
    HANGUL_EDITOR_MAX_ENTRY_BYTES,
};

/// Largest picture accepted (encoded bytes). Half of the reader's limit for a start-window card,
/// so a picture this module wrote is always shown.
pub const MAX_THUMBNAIL_PNG_BYTES: usize = 128 * 1024;
/// Longest side accepted, in pixels. File managers scale a stored preview to what they show; a
/// larger picture only grows every saved file.
pub const MAX_THUMBNAIL_SIDE_PX: u32 = 256;
/// Largest document the rewrite handles. Unpacking holds the decoded parts next to the packed
/// result, so a very large document keeps the picture it already has (the caller saves it as it
/// is) instead of tripling its memory use.
pub const MAX_EMBED_DOCUMENT_BYTES: usize = 64 * 1_048_576;

const HWP_PREVIEW_STREAM: &str = "PrvImage";
const HWPX_PREVIEW_ENTRY: &str = "Preview/PrvImage.png";
const HWP_FILE_HEADER_STREAM: &str = "FileHeader";
/// Byte offset of the property flags in the 256-byte `FileHeader` (after the 32-byte signature and the version).
const HWP_PROPERTIES_AT: usize = 36;
/// Property bits: encrypted (0x02), DRM (0x10) and public-key encrypted (0x100).
const HWP_PROTECTED_FLAGS: u32 = 0x02 | 0x10 | 0x100;
const HWPX_MANIFEST: &str = "META-INF/manifest.xml";
const HWPX_ENCRYPTION_MARK: &str = "encryption-data";
const OOXML_THUMBNAIL_ENTRY: &str = "docProps/thumbnail.png";
const OOXML_CONTENT_TYPES: &str = "[Content_Types].xml";
const OOXML_ROOT_RELS: &str = "_rels/.rels";
const OOXML_THUMBNAIL_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
const PNG_CONTENT_TYPE_DEFAULT: &str = "<Default Extension=\"png\" ContentType=\"image/png\"/>";
/// Relationship id of a thumbnail the module adds (a number follows when the id is taken).
const OOXML_THUMBNAIL_REL_ID: &str = "rIdThumbnail";
const ODF_THUMBNAIL_PREFIX: &str = "Thumbnails/thumbnail.";
const ODF_THUMBNAIL_ENTRY: &str = "Thumbnails/thumbnail.png";
const ODF_MANIFEST: &str = "META-INF/manifest.xml";
const ODF_MANIFEST_FILE_ENTRY: &str =
    "<manifest:file-entry manifest:full-path=\"Thumbnails/thumbnail.png\" manifest:media-type=\"image/png\"/>";

/// Whether [`embed_thumbnail`] writes a preview picture into files of `format`.
pub fn supports_thumbnail(format: DocumentFormat) -> bool {
    matches!(
        format,
        DocumentFormat::Hwp
            | DocumentFormat::Hwt
            | DocumentFormat::Hwpx
            | DocumentFormat::Hwtx
            | DocumentFormat::Docx
            | DocumentFormat::Xlsx
            | DocumentFormat::Pptx
            | DocumentFormat::Ppsx
            | DocumentFormat::Odt
            | DocumentFormat::Ods
            | DocumentFormat::Odp
    )
}

fn invalid(detail: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(detail.to_string())
}

/// Requires a structurally valid PNG (every chunk CRC) within the byte and pixel limits.
pub fn check_thumbnail_png(png: &[u8]) -> Result<(), EasyOfficeError> {
    if png.len() > MAX_THUMBNAIL_PNG_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: png.len(),
            max: MAX_THUMBNAIL_PNG_BYTES,
        });
    }
    let header = probe_png(png)?;
    let side = header.width.max(header.height);
    if header.width == 0 || header.height == 0 || side > MAX_THUMBNAIL_SIDE_PX {
        return Err(invalid("미리보기 그림의 크기가 허용 범위를 벗어났습니다."));
    }
    Ok(())
}

/// Returns `document` with `png` as its preview picture, replacing the one it has. Nothing else
/// in the document changes; a document the format's own reader would refuse is an error.
pub fn embed_thumbnail(
    format: DocumentFormat,
    document: &[u8],
    png: &[u8],
) -> Result<Vec<u8>, EasyOfficeError> {
    check_thumbnail_png(png)?;
    if !supports_thumbnail(format) {
        return Err(EasyOfficeError::UnsupportedExtension(
            format.extension().to_string(),
        ));
    }
    if document.len() > MAX_EMBED_DOCUMENT_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: document.len(),
            max: MAX_EMBED_DOCUMENT_BYTES,
        });
    }
    match format {
        DocumentFormat::Hwp | DocumentFormat::Hwt => embed_hwp(document, png),
        DocumentFormat::Hwpx | DocumentFormat::Hwtx => {
            embed_zip(format, document, png, &hangul_zip_policy())
        }
        DocumentFormat::Docx
        | DocumentFormat::Xlsx
        | DocumentFormat::Pptx
        | DocumentFormat::Ppsx
            if crate::encrypted_container::is_ole2_offcrypto_encrypted(document) =>
        {
            Err(protected_error())
        }
        _ => embed_zip(format, document, png, &ZipSecurityPolicy::default()),
    }
}

/// Inserts or replaces `png` directly in unpacked ZIP `entries` before packing (single-pass path
/// for [`crate::UniversalFormatConverter::encode_rich_with_thumbnail`]).
pub(crate) fn embed_thumbnail_entries(
    format: DocumentFormat,
    entries: &mut Vec<(String, Vec<u8>)>,
    png: &[u8],
) -> Result<(), EasyOfficeError> {
    check_thumbnail_png(png)?;
    match format {
        DocumentFormat::Hwpx | DocumentFormat::Hwtx => {
            upsert(
                entries,
                HWPX_PREVIEW_ENTRY,
                (HWPX_PREVIEW_ENTRY.to_string(), png.to_vec()),
                |(path, _)| path,
            );
            Ok(())
        }
        DocumentFormat::Docx
        | DocumentFormat::Xlsx
        | DocumentFormat::Pptx
        | DocumentFormat::Ppsx => add_ooxml_thumbnail(entries, png),
        DocumentFormat::Odt | DocumentFormat::Ods | DocumentFormat::Odp => {
            add_odf_thumbnail(entries, png)
        }
        _ => Err(EasyOfficeError::UnsupportedExtension(
            format.extension().to_string(),
        )),
    }
}

/// Replaces the entry named `name` (CFB and ZIP names are compared without regard to case by the
/// readers that matter here) or appends it.
fn upsert<T>(items: &mut Vec<T>, name: &str, item: T, name_of: impl Fn(&T) -> &str) {
    match items
        .iter_mut()
        .find(|existing| name_of(existing).eq_ignore_ascii_case(name))
    {
        Some(existing) => *existing = item,
        None => items.push(item),
    }
}

/// Whether `document` is a password-protected Hangul container (PD-396) or `[MS-OFFCRYPTO]`
/// encrypted OOXML container: an HWP 5.0 container whose `FileHeader` says encrypted, DRM or
/// public-key encrypted, an HWPX package whose manifest holds `encryption-data`, or an OOXML
/// format (`DOCX`, `XLSX`, `PPTX`, `PPSX`) wrapped in an OLE2 `[MS-OFFCRYPTO]` container. Such a
/// file is never given a preview picture: the picture is plain text for anyone (an HWP `PrvImage`
/// stream sits outside the encrypted streams), rewriting an HWPX package breaks manifest digests,
/// and encrypted OOXML is an OLE2 container rather than a ZIP archive. Other formats, and bytes
/// that cannot be read as a container, are not password-protected here (the embedding itself
/// refuses unreadable ones).
pub fn is_password_protected(format: DocumentFormat, document: &[u8]) -> bool {
    match format {
        DocumentFormat::Hwp | DocumentFormat::Hwt => hwp_is_protected(document),
        DocumentFormat::Hwpx | DocumentFormat::Hwtx => hwpx_is_protected(document),
        DocumentFormat::Docx
        | DocumentFormat::Xlsx
        | DocumentFormat::Pptx
        | DocumentFormat::Ppsx => crate::encrypted_container::is_ole2_offcrypto_encrypted(document),
        _ => false,
    }
}

fn hwp_is_protected(document: &[u8]) -> bool {
    let Ok(streams) = Ole2ContainerCodec::unpack(document) else {
        return false;
    };
    streams
        .iter()
        .any(|stream| stream.name == HWP_FILE_HEADER_STREAM && header_is_protected(&stream.data))
}

fn hwpx_is_protected(document: &[u8]) -> bool {
    let Ok(entries) = ZipArchiveCodec::unpack(document, &hangul_zip_policy()) else {
        return false;
    };
    entries
        .iter()
        .any(|entry| entry.path == HWPX_MANIFEST && manifest_is_encrypted(&entry.data))
}

fn header_is_protected(file_header: &[u8]) -> bool {
    file_header
        .get(HWP_PROPERTIES_AT..HWP_PROPERTIES_AT + 4)
        .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
        .is_some_and(|bytes| u32::from_le_bytes(bytes) & HWP_PROTECTED_FLAGS != 0)
}

fn manifest_is_encrypted(manifest: &[u8]) -> bool {
    String::from_utf8_lossy(manifest).contains(HWPX_ENCRYPTION_MARK)
}

fn protected_error() -> EasyOfficeError {
    invalid("암호 문서에는 미리보기 그림을 넣지 않습니다.")
}

fn embed_hwp(document: &[u8], png: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    let mut streams: Vec<(String, Vec<u8>)> = Ole2ContainerCodec::unpack(document)?
        .into_iter()
        .map(|stream| (stream.name, stream.data))
        .collect();
    if streams
        .iter()
        .any(|(name, data)| name == HWP_FILE_HEADER_STREAM && header_is_protected(data))
    {
        return Err(protected_error());
    }
    upsert(
        &mut streams,
        HWP_PREVIEW_STREAM,
        (HWP_PREVIEW_STREAM.to_string(), png.to_vec()),
        |stream| &stream.0,
    );
    Ole2ContainerCodec::pack(&streams)
}

/// The policy the Hangul editor's own reader applies (capped compression ratio, its entry limit):
/// the same one a save is verified with, so a package the editor wrote can be rewritten safely.
fn hangul_zip_policy() -> ZipSecurityPolicy {
    ZipSecurityPolicy {
        max_compression_ratio: 1024.0,
        max_single_entry_uncompressed_bytes: HANGUL_EDITOR_MAX_ENTRY_BYTES,
        ..ZipSecurityPolicy::default()
    }
}

fn embed_zip(
    format: DocumentFormat,
    document: &[u8],
    png: &[u8],
    policy: &ZipSecurityPolicy,
) -> Result<Vec<u8>, EasyOfficeError> {
    let mut entries: Vec<(String, Vec<u8>)> = ZipArchiveCodec::unpack(document, policy)?
        .into_iter()
        .map(|entry| (entry.path, entry.data))
        .collect();
    if matches!(format, DocumentFormat::Hwpx | DocumentFormat::Hwtx)
        && entries
            .iter()
            .any(|(path, data)| path == HWPX_MANIFEST && manifest_is_encrypted(data))
    {
        return Err(protected_error());
    }
    embed_thumbnail_entries(format, &mut entries, png)?;
    ZipArchiveCodec::pack_compressed(&entries)
}

fn text_of(entries: &[(String, Vec<u8>)], path: &str) -> Result<String, EasyOfficeError> {
    let (_, data) = entries.iter().find(|(p, _)| p == path).ok_or_else(|| {
        EasyOfficeError::CorruptedContainer(format!("패키지에 {path}가 없습니다."))
    })?;
    String::from_utf8(data.clone()).map_err(|_| EasyOfficeError::InvalidUtf8(path.to_string()))
}

fn set_text(entries: &mut [(String, Vec<u8>)], path: &str, text: String) {
    if let Some((_, data)) = entries.iter_mut().find(|(p, _)| p == path) {
        *data = text.into_bytes();
    }
}

/// Value of the attribute `name` in one start tag (double or single quotes).
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let needle = format!(" {name}={quote}");
        if let Some(at) = tag.find(&needle) {
            let rest = &tag[at + needle.len()..];
            return rest.find(quote).map(|end| &rest[..end]);
        }
    }
    None
}

/// The `Relationship` start tags of a `.rels` part.
fn relationship_tags(rels: &str) -> impl Iterator<Item = &str> {
    rels.split("<Relationship")
        .skip(1)
        .filter(|rest| rest.starts_with([' ', '\t', '\r', '\n']))
        .filter_map(|rest| rest.find('>').map(|end| &rest[..end]))
}

fn free_relationship_id(rels: &str) -> String {
    let taken: Vec<&str> = relationship_tags(rels)
        .filter_map(|tag| attribute(tag, "Id"))
        .collect();
    let mut id = OOXML_THUMBNAIL_REL_ID.to_string();
    let mut number = 1_u32;
    while taken.contains(&id.as_str()) {
        number += 1;
        id = format!("{OOXML_THUMBNAIL_REL_ID}{number}");
    }
    id
}

/// Puts `png` into an OOXML package as `docProps/thumbnail.png`: the part, the `png` default
/// content type when the package has none, and the relationship from the package root. A package
/// that already points at a PNG thumbnail gets that part replaced; one whose thumbnail is another
/// kind of picture is refused rather than left with two.
fn add_ooxml_thumbnail(
    entries: &mut Vec<(String, Vec<u8>)>,
    png: &[u8],
) -> Result<(), EasyOfficeError> {
    let rels = text_of(entries, OOXML_ROOT_RELS)?;
    let content_types = text_of(entries, OOXML_CONTENT_TYPES)?;
    let existing = relationship_tags(&rels)
        .find(|tag| attribute(tag, "Type") == Some(OOXML_THUMBNAIL_REL_TYPE))
        .map(|tag| {
            let external = attribute(tag, "TargetMode")
                .is_some_and(|mode| mode.eq_ignore_ascii_case("External"));
            let target = attribute(tag, "Target").unwrap_or_default().to_string();
            (external, target)
        });
    let (part, rels) = match existing {
        Some((external, target)) => {
            if external || target.contains('?') || target.contains('#') {
                return Err(EasyOfficeError::SecurityViolation(
                    "미리보기 관계 대상이 안전하지 않습니다.".to_string(),
                ));
            }
            let part = target.trim_start_matches('/').to_string();
            crate::ZipSecurityGuard::validate_entry_path(&part)?;
            if !part.to_ascii_lowercase().ends_with(".png") {
                return Err(invalid("패키지의 미리보기 그림이 PNG가 아닙니다."));
            }
            (part, rels)
        }
        None => {
            let id = free_relationship_id(&rels);
            let relationship = format!(
                "<Relationship Id=\"{id}\" Type=\"{OOXML_THUMBNAIL_REL_TYPE}\" Target=\"{OOXML_THUMBNAIL_ENTRY}\"/>"
            );
            let at = rels
                .rfind("</Relationships>")
                .ok_or_else(|| EasyOfficeError::CorruptedContainer("관계 목록 형식".to_string()))?;
            let mut patched = rels.clone();
            patched.insert_str(at, &relationship);
            (OOXML_THUMBNAIL_ENTRY.to_string(), patched)
        }
    };
    let content_types = ensure_png_default(content_types)?;
    for xml in [&rels, &content_types] {
        crate::XmlSanitizer::validate_safe_xml(xml)?;
    }
    set_text(entries, OOXML_ROOT_RELS, rels);
    set_text(entries, OOXML_CONTENT_TYPES, content_types);
    upsert(entries, &part, (part.clone(), png.to_vec()), |(path, _)| {
        path
    });
    Ok(())
}

fn ensure_png_default(content_types: String) -> Result<String, EasyOfficeError> {
    let has_png = content_types
        .split("<Default")
        .skip(1)
        .filter_map(|rest| rest.find('>').map(|end| &rest[..end]))
        .any(|tag| attribute(tag, "Extension").is_some_and(|ext| ext.eq_ignore_ascii_case("png")));
    if has_png {
        return Ok(content_types);
    }
    let at = content_types
        .rfind("</Types>")
        .ok_or_else(|| EasyOfficeError::CorruptedContainer("콘텐츠 형식 목록 형식".to_string()))?;
    let mut patched = content_types;
    patched.insert_str(at, PNG_CONTENT_TYPE_DEFAULT);
    Ok(patched)
}

fn is_odf_thumbnail_stem(path: &str) -> bool {
    let trimmed = path.trim_start_matches('/');
    trimmed
        .get(..ODF_THUMBNAIL_PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(ODF_THUMBNAIL_PREFIX))
}

/// Puts `png` into an ODF package as `Thumbnails/thumbnail.png` and registers it in
/// `META-INF/manifest.xml` (ODF 1.2 Part 3 section 3.8). A non-PNG thumbnail entry is refused
/// rather than left alongside the new PNG.
fn add_odf_thumbnail(
    entries: &mut Vec<(String, Vec<u8>)>,
    png: &[u8],
) -> Result<(), EasyOfficeError> {
    if entries.iter().any(|(path, _)| {
        is_odf_thumbnail_stem(path) && !path.eq_ignore_ascii_case(ODF_THUMBNAIL_ENTRY)
    }) {
        return Err(invalid("패키지의 미리보기 그림이 PNG가 아닙니다."));
    }
    let manifest = text_of(entries, ODF_MANIFEST)?;
    let mut has_png_entry = false;
    for tag in manifest
        .split("<manifest:file-entry")
        .skip(1)
        .filter(|rest| rest.starts_with([' ', '\t', '\r', '\n']))
        .filter_map(|rest| rest.find('>').map(|end| &rest[..end]))
    {
        if let Some(full_path) = attribute(tag, "manifest:full-path") {
            let clean = full_path.trim_start_matches('/');
            if clean.eq_ignore_ascii_case(ODF_THUMBNAIL_ENTRY) {
                has_png_entry = true;
            } else if is_odf_thumbnail_stem(clean) {
                return Err(invalid("패키지의 미리보기 그림이 PNG가 아닙니다."));
            }
        }
    }
    if !has_png_entry {
        let at = manifest
            .rfind("</manifest:manifest>")
            .ok_or_else(|| EasyOfficeError::CorruptedContainer("매니페스트 형식".to_string()))?;
        let mut patched = manifest;
        patched.insert_str(at, ODF_MANIFEST_FILE_ENTRY);
        crate::XmlSanitizer::validate_safe_xml(&patched)?;
        set_text(entries, ODF_MANIFEST, patched);
    } else {
        crate::XmlSanitizer::validate_safe_xml(&manifest)?;
    }
    upsert(
        entries,
        ODF_THUMBNAIL_ENTRY,
        (ODF_THUMBNAIL_ENTRY.to_string(), png.to_vec()),
        |(path, _)| path,
    );
    Ok(())
}

/// Reads the embedded preview picture (PNG) from `document`, if any, using selective unpack.
pub fn read_thumbnail(
    format: DocumentFormat,
    document: &[u8],
) -> Result<Option<Vec<u8>>, EasyOfficeError> {
    if !supports_thumbnail(format) || document.is_empty() {
        return Ok(None);
    }
    let raw = match format {
        DocumentFormat::Hwp | DocumentFormat::Hwt => {
            let streams = Ole2ContainerCodec::unpack(document)?;
            streams
                .into_iter()
                .find(|s| s.name.eq_ignore_ascii_case(HWP_PREVIEW_STREAM))
                .map(|s| s.data)
        }
        DocumentFormat::Hwpx | DocumentFormat::Hwtx => {
            let entries =
                ZipArchiveCodec::unpack_selected(document, &hangul_zip_policy(), |path| {
                    path.eq_ignore_ascii_case(HWPX_PREVIEW_ENTRY)
                })?;
            entries.into_iter().next().map(|e| e.data)
        }
        DocumentFormat::Odt | DocumentFormat::Ods | DocumentFormat::Odp => {
            let entries = ZipArchiveCodec::unpack_selected(
                document,
                &ZipSecurityPolicy::default(),
                |path| path.eq_ignore_ascii_case(ODF_THUMBNAIL_ENTRY),
            )?;
            entries.into_iter().next().map(|e| e.data)
        }
        DocumentFormat::Docx
        | DocumentFormat::Xlsx
        | DocumentFormat::Pptx
        | DocumentFormat::Ppsx
            if crate::encrypted_container::is_ole2_offcrypto_encrypted(document) =>
        {
            None
        }
        _ => {
            let entries = ZipArchiveCodec::unpack_selected(
                document,
                &ZipSecurityPolicy::default(),
                |path| {
                    path.eq_ignore_ascii_case(OOXML_THUMBNAIL_ENTRY)
                        || path.eq_ignore_ascii_case(OOXML_ROOT_RELS)
                },
            )?;
            if let Some(thumb) = entries
                .iter()
                .find(|e| e.path.eq_ignore_ascii_case(OOXML_THUMBNAIL_ENTRY))
            {
                Some(thumb.data.clone())
            } else if let Some(rels_entry) = entries
                .iter()
                .find(|e| e.path.eq_ignore_ascii_case(OOXML_ROOT_RELS))
            {
                if let Ok(rels) = std::str::from_utf8(&rels_entry.data) {
                    if let Some(tag) = relationship_tags(rels)
                        .find(|tag| attribute(tag, "Type") == Some(OOXML_THUMBNAIL_REL_TYPE))
                    {
                        if let Some(target) = attribute(tag, "Target") {
                            if target.contains("..") {
                                None
                            } else {
                                let part = target.trim_start_matches('/');
                                let custom = ZipArchiveCodec::unpack_selected(
                                    document,
                                    &ZipSecurityPolicy::default(),
                                    |path| path.eq_ignore_ascii_case(part),
                                )?;
                                custom.into_iter().next().map(|e| e.data)
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        }
    };
    if let Some(data) = raw {
        check_thumbnail_png(&data)?;
        Ok(Some(data))
    } else {
        Ok(None)
    }
}
