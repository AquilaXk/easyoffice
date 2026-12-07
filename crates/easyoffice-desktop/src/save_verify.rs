//! Checks a document's bytes before they may replace a file (PD-109).
//!
//! The page builds the bytes; the shell does not trust them. A save that would put a truncated or
//! mislabelled document where a good one used to be is refused before any file is touched
//! (Fail-Closed). The reference implementation (MIT, Copyright (c) 2025-2026 Edward Kim; see
//! THIRD_PARTY_NOTICES.md; `apps/desktop/src-tauri/src/state.rs` lines 189-215) re-parses the
//! bytes with its native Hangul core before committing. This shell has no such core
//! (the Hangul editor runs inside the page), so the check is the engine's own structure parsers:
//!
//! * every format: the signature for the file extension (`FormatDetector::detect` with the extension
//!   as hint; text formats must be UTF-8 without NUL);
//! * ZIP formats (OOXML, ODF, HWPX): the full central directory and local header walk with CRC,
//!   size, ratio and path checks of `ZipArchiveCodec::verify` (one entry in memory at a time),
//!   plus the format's main part; password-encrypted OOXML (`[MS-OFFCRYPTO]` OLE2 CFBF containers)
//!   is verified structurally via `verify_encrypted_ooxml_container` (OLE2 CFBF unpack, root
//!   `EncryptionInfo`/`EncryptedPackage` streams, XML safety, required `<dataIntegrity>`, bounds);
//! * OLE2 formats (HWP, DOC, XLS, PPT): the full container walk of `Ole2ContainerCodec::unpack`;
//!   HWP also needs a `FileHeader` stream that starts with the HWP signature;
//! * PDF: the header, a `startxref` and the `%%EOF` marker within the last kilobyte.
//!
//! * `.eobase` / `.eoboard` (PD-265): the package reader of the engine itself, which refuses a
//!   package whose model, manifest or pictures it would not open.
//! * Pages (experimental writer, PD-162): the ZIP walk and the engine's own Pages reader, which must
//!   open the bytes as a document. This is circular: the reader is the engine's, not the app's, so
//!   it shows that the next EasyOffice open accepts the file, not that Pages does.
//!
//! Hangul documents are checked at container level only: decoding their records needs rhwp, so a
//! record-level fault in the page's HWP/HWPX output is not caught here.

use easyoffice_formats::native_package::{read_package, PackageKind};
use easyoffice_formats::{
    verify_encrypted_ooxml_container, ContainerFamily, DecodedContent, DocumentFormat,
    EasyOfficeError, FormatDetector, Ole2ContainerCodec, Ole2SecurityGuard,
    UniversalFormatConverter, ZipArchiveCodec, ZipSecurityPolicy,
};

/// What the user is told when the bytes are refused: no internal terms, and the file is untouched.
pub const REFUSED_MESSAGE: &str =
    "문서 형식을 확인하지 못해 저장하지 않았습니다. 기존 파일은 그대로 두었습니다.";

/// The PDF end-of-file marker must sit in this many trailing bytes (ISO 32000 asks for 1024).
const PDF_TAIL_BYTES: usize = 1024;

/// Entry that identifies each ZIP format; a package missing it is some other kind of package.
/// HWPX only needs something under `Contents/` because the Hangul editor chooses its file names.
const ZIP_MAIN_PARTS: [(DocumentFormat, &str); 9] = [
    (DocumentFormat::Docx, "word/document.xml"),
    (DocumentFormat::Xlsx, "xl/workbook.xml"),
    (DocumentFormat::Pptx, "ppt/presentation.xml"),
    (DocumentFormat::Ppsx, "ppt/presentation.xml"),
    (DocumentFormat::Odt, "content.xml"),
    (DocumentFormat::Ods, "content.xml"),
    (DocumentFormat::Odp, "content.xml"),
    (DocumentFormat::Hwpx, "Contents/"),
    (DocumentFormat::Hwtx, "Contents/"),
];

const HWP_FILE_HEADER_STREAM: &str = "FileHeader";

/// Refuses bytes that are not a complete document of the format the extension names.
pub fn verify_document_bytes(extension: &str, bytes: &[u8]) -> Result<(), EasyOfficeError> {
    // The BASE and BOARD edit packages (PD-265): the reader that opens them next is the check.
    if let Some(kind) = PackageKind::from_extension(extension) {
        return read_package(kind, bytes).map(|_| ());
    }
    let format = DocumentFormat::from_extension(extension)
        .ok_or_else(|| EasyOfficeError::UnsupportedExtension(extension.to_string()))?;
    if format.container_family() == ContainerFamily::ZipOoxml
        && bytes.starts_with(&FormatDetector::OLE2_MAGIC)
    {
        return verify_encrypted_ooxml_container(bytes);
    }
    FormatDetector::detect(bytes, Some(extension))?;
    match format.container_family() {
        ContainerFamily::ZipOoxml | ContainerFamily::ZipOdf | ContainerFamily::ZipHwpx => {
            verify_zip(format, bytes)
        }
        ContainerFamily::Ole2Cfbf => verify_ole2(format, bytes),
        ContainerFamily::PdfIso32000 => verify_pdf_tail(bytes),
        ContainerFamily::PlainTextUtf8 => Ok(()),
        ContainerFamily::ZipIwork => verify_pages(bytes),
    }
}

/// A Pages package passes when its ZIP is sound and the engine's reader opens it as a document.
fn verify_pages(bytes: &[u8]) -> Result<(), EasyOfficeError> {
    ZipArchiveCodec::verify(bytes, &ZipSecurityPolicy::default())?;
    let read = UniversalFormatConverter::decode_rich(bytes, Some("pages"))?;
    match read.content {
        DecodedContent::Document(_) if read.format == DocumentFormat::Pages => Ok(()),
        _ => Err(corrupted("Pages 문서 본문을 읽지 못했습니다.")),
    }
}

fn corrupted(detail: &str) -> EasyOfficeError {
    EasyOfficeError::CorruptedContainer(detail.to_string())
}

/// The policy the next reader applies: the engine's default for every format the engine opens, the
/// Hangul editor's own for the Hangul formats. That one has no ratio rule: the next reader of a
/// saved HWPX is the editor's rhwp, which has none, and the page has already re-parsed these exact
/// bytes with it before they get here (`exportVerified` in `hwp-session.js`, on every save path). A
/// flat picture the editor embeds legitimately deflates past 1000:1, so any number would refuse
/// real documents. Its size limits are the reader's too (PD-112): text parts 256 MiB each and
/// 512 MiB together, pictures 512 MiB each and, since the reader has no total for them, a total
/// that only bounds this check's own work.
fn zip_policy(format: DocumentFormat) -> ZipSecurityPolicy {
    match format {
        DocumentFormat::Hwpx | DocumentFormat::Hwtx => ZipSecurityPolicy::hangul_editor(),
        _ => ZipSecurityPolicy::default(),
    }
}

fn verify_zip(format: DocumentFormat, bytes: &[u8]) -> Result<(), EasyOfficeError> {
    let paths = ZipArchiveCodec::verify(bytes, &zip_policy(format))?;
    let main_part = ZIP_MAIN_PARTS
        .iter()
        .find(|(candidate, _)| *candidate == format)
        .map(|(_, part)| *part)
        .ok_or_else(|| EasyOfficeError::UnsupportedExtension(format.extension().to_string()))?;
    let present = paths.iter().any(|path| {
        if main_part.ends_with('/') {
            path.starts_with(main_part)
        } else {
            path == main_part
        }
    });
    if present {
        Ok(())
    } else {
        Err(corrupted("문서의 주 구성 요소가 없습니다."))
    }
}

fn verify_ole2(format: DocumentFormat, bytes: &[u8]) -> Result<(), EasyOfficeError> {
    let streams = Ole2ContainerCodec::unpack(bytes)?;
    if streams.is_empty() {
        return Err(corrupted("문서 스트림이 없습니다."));
    }
    let has_stream = |target: &str| {
        streams
            .iter()
            .any(|stream| stream.name.eq_ignore_ascii_case(target))
    };
    match format {
        DocumentFormat::Hwp | DocumentFormat::Hwt => {
            let header_ok = streams
                .iter()
                .find(|stream| stream.name.eq_ignore_ascii_case(HWP_FILE_HEADER_STREAM))
                .is_some_and(|stream| {
                    stream.data.len() >= Ole2SecurityGuard::HWP5_FILE_HEADER_LEN
                        && stream.data.starts_with(Ole2SecurityGuard::HWP5_SIGNATURE)
                });
            if header_ok {
                Ok(())
            } else {
                Err(corrupted("한글 문서 머리 정보가 없습니다."))
            }
        }
        DocumentFormat::Doc => {
            if has_stream("WordDocument") {
                Ok(())
            } else {
                Err(corrupted("문서 본문 스트림이 없습니다."))
            }
        }
        DocumentFormat::Xls => {
            if has_stream("Workbook") || has_stream("Book") {
                Ok(())
            } else {
                Err(corrupted("통합 문서 스트림이 없습니다."))
            }
        }
        DocumentFormat::Ppt => {
            if has_stream("PowerPoint Document") {
                Ok(())
            } else {
                Err(corrupted("프레젠테이션 본문 스트림이 없습니다."))
            }
        }
        _ => Ok(()),
    }
}

fn verify_pdf_tail(bytes: &[u8]) -> Result<(), EasyOfficeError> {
    let tail = &bytes[bytes.len().saturating_sub(PDF_TAIL_BYTES)..];
    let mut has_xref = false;
    let mut has_eof = false;
    for i in 0..tail.len() {
        if !has_xref && tail[i..].starts_with(b"startxref") {
            has_xref = true;
        } else if !has_eof && tail[i..].starts_with(b"%%EOF") {
            has_eof = true;
        }
        if has_xref && has_eof {
            if easyoffice_formats::is_pdf_encrypted(bytes) {
                easyoffice_formats::verify_encrypted_pdf_structure(bytes)?;
            }
            return Ok(());
        }
    }
    Err(corrupted("PDF 끝 표시가 없습니다."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_formats::{
        UniversalDocumentModel, UniversalFormatConverter, ZipArchiveEntry, ZipEntryDescriptor,
        ZipSecurityGuard, HANGUL_EDITOR_MAX_ENTRY_BYTES as HANGUL_PICTURE_LIMIT,
    };

    fn sample_model() -> UniversalDocumentModel {
        UniversalDocumentModel {
            title: "검증 문서".to_string(),
            paragraphs: vec!["첫 문단".to_string(), "둘째 문단".to_string()],
            tables: vec![vec![vec!["a".to_string(), "b".to_string()]]],
            sheet_cells: vec![(0, 0, "x".to_string()), (1, 1, "=1+1".to_string())],
            slides: vec![(
                "제목".to_string(),
                vec!["항목".to_string()],
                "노트".to_string(),
            )],
            official_agency: None,
        }
    }

    fn encoded(format: DocumentFormat) -> Vec<u8> {
        UniversalFormatConverter::encode(&sample_model(), format).unwrap()
    }

    #[test]
    fn every_format_the_engine_writes_passes() {
        for format in DocumentFormat::ALL {
            let bytes = encoded(format);
            verify_document_bytes(format.extension(), &bytes)
                .unwrap_or_else(|err| panic!(".{} refused: {err}", format.extension()));
        }
    }

    #[test]
    fn the_edit_packages_pass_under_their_own_extension_only() {
        use easyoffice_formats::native_package::{write_package, NativePackage};
        let package = |kind| NativePackage {
            kind,
            model: "{}".to_string(),
            media: Vec::new(),
        };
        let base = write_package(&package(PackageKind::Base)).unwrap();
        let board = write_package(&package(PackageKind::Board)).unwrap();
        verify_document_bytes("eobase", &base).unwrap();
        verify_document_bytes("EOBOARD", &board).unwrap();
        assert!(verify_document_bytes("eoboard", &base).is_err());
        assert!(verify_document_bytes("eobase", &base[..base.len() / 2]).is_err());
        assert!(verify_document_bytes("xlsx", &base).is_err());
        assert!(verify_document_bytes("eobase", &encoded(DocumentFormat::Xlsx)).is_err());
    }

    #[test]
    fn zip_variants_of_an_extension_pass() {
        let docx = encoded(DocumentFormat::Docx);
        for extension in ["DOCX", "docm", "dotx"] {
            assert!(
                verify_document_bytes(extension, &docx).is_ok(),
                "{extension}"
            );
        }
    }

    #[test]
    fn unknown_extensions_are_refused() {
        assert!(verify_document_bytes("xyz", b"text").is_err());
        assert!(verify_document_bytes("docx", b"").is_err());
    }

    fn pages_bytes() -> Vec<u8> {
        let doc = easyoffice_formats::RichDocument {
            page_frame: Default::default(),
            title: "t".to_string(),
            blocks: vec![easyoffice_formats::RichBlock::Paragraph(
                easyoffice_formats::RichParagraph {
                    runs: vec![easyoffice_formats::RichRun::plain("본문")],
                    ..Default::default()
                },
            )],
            official_agency: None,
            ..easyoffice_formats::RichDocument::default()
        };
        UniversalFormatConverter::encode_rich(&doc, DocumentFormat::Pages, None).unwrap()
    }

    #[test]
    fn a_pages_package_the_engine_wrote_passes_and_anything_else_under_that_name_is_refused() {
        let pages = pages_bytes();
        verify_document_bytes("pages", &pages).unwrap();
        verify_document_bytes("PAGES", &pages).unwrap();
        assert!(verify_document_bytes("pages", &encoded(DocumentFormat::Docx)).is_err());
        assert!(verify_document_bytes("docx", &pages).is_err());
        for cut in [pages.len() - 16, pages.len() / 2, 64, 8] {
            assert!(
                verify_document_bytes("pages", &pages[..cut]).is_err(),
                "cut {cut}"
            );
        }
        // A sound ZIP that holds the marker part but no readable document.
        let hollow =
            ZipArchiveCodec::pack(&[("Index/Document.iwa".to_string(), vec![0, 1, 0, 0, 7])])
                .unwrap();
        assert!(verify_document_bytes("pages", &hollow).is_err());
    }

    #[test]
    fn a_package_of_another_kind_is_refused() {
        let xlsx = encoded(DocumentFormat::Xlsx);
        assert!(verify_document_bytes("docx", &xlsx).is_err());
        assert!(verify_document_bytes("odt", &xlsx).is_err());
        assert!(verify_document_bytes("hwpx", &xlsx).is_err());
        assert!(verify_document_bytes("hwp", &xlsx).is_err());
        assert!(verify_document_bytes("pdf", &xlsx).is_err());
        assert!(verify_document_bytes("txt", &xlsx).is_err());
    }

    #[test]
    fn truncated_containers_are_refused() {
        for format in [
            DocumentFormat::Docx,
            DocumentFormat::Hwpx,
            DocumentFormat::Odt,
            DocumentFormat::Hwp,
            DocumentFormat::Xls,
            DocumentFormat::Pdf,
        ] {
            let bytes = encoded(format);
            // A PDF may lack its final line break, so its last cut is further in.
            for cut in [bytes.len() - 16, bytes.len() / 2, 64, 8] {
                assert!(
                    verify_document_bytes(format.extension(), &bytes[..cut]).is_err(),
                    ".{} cut to {cut} of {}",
                    format.extension(),
                    bytes.len()
                );
            }
        }
    }

    #[test]
    fn a_false_signature_with_no_structure_is_refused() {
        assert!(verify_document_bytes("docx", b"PK\x03\x04 and then nothing useful").is_err());
        assert!(
            verify_document_bytes("hwp", &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
                .is_err()
        );
        assert!(verify_document_bytes("pdf", b"%PDF-1.7 no trailer").is_err());
        assert!(verify_document_bytes("rtf", b"plain text, not rich").is_err());
    }

    #[test]
    fn a_declared_size_far_beyond_the_data_is_refused() {
        let mut bytes = encoded(DocumentFormat::Docx);
        // Central directory entry: uncompressed size field (offset 24 of the 0x02014B50 record).
        let cd = bytes
            .windows(4)
            .position(|w| w == [0x50, 0x4B, 0x01, 0x02])
            .unwrap();
        bytes[cd + 24..cd + 28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(verify_document_bytes("docx", &bytes).is_err());
    }

    /// What the Hangul editor writes for a flat 3000x2000 24-bit picture: one entry of 18 MB that
    /// deflates by more than 1000:1 (1025.6 measured on the editor's own output).
    fn flat_picture_package(main_part: &str) -> Vec<u8> {
        let entries = vec![
            ZipArchiveEntry::new("mimetype", b"application/hwp+zip".to_vec()),
            ZipArchiveEntry::new(main_part, b"<head/>".to_vec()),
            ZipArchiveEntry::new("BinData/image1.bmp", vec![0xFF_u8; 18_000_054]),
        ];
        ZipArchiveCodec::pack_deflate(&entries).unwrap()
    }

    #[test]
    fn a_hangul_package_with_a_flat_picture_passes_without_a_ratio_rule() {
        let bytes = flat_picture_package("Contents/header.xml");
        let ratio = 18_000_054.0 / bytes.len() as f64;
        assert!(ratio > 1000.0, "fixture is a high-ratio package: {ratio}");
        // The engine's open policy would call it a bomb; the Hangul editor opens it.
        assert!(matches!(
            ZipArchiveCodec::unpack(&bytes, &ZipSecurityPolicy::default()),
            Err(EasyOfficeError::DecompressionBombDetected { .. })
        ));
        verify_document_bytes("hwpx", &bytes).unwrap();
        verify_document_bytes("hwtx", &bytes).unwrap();
    }

    #[test]
    fn formats_the_engine_opens_keep_the_open_policy() {
        // The same kind of package under an extension the engine opens is held to its policy...
        let bytes = flat_picture_package("word/document.xml");
        assert!(verify_document_bytes("docx", &bytes).is_err());
        // ...and the repetitive documents the engine itself writes stay within it, because its
        // writer stores an entry that would compress past the limit.
        let repetitive = UniversalDocumentModel {
            title: "반복".to_string(),
            paragraphs: vec!["같은 문장이 계속 반복됩니다. ".repeat(20); 20_000],
            sheet_cells: (0..20_000).map(|r| (r, 0, "same".to_string())).collect(),
            slides: vec![(
                "제목".to_string(),
                vec!["항목".to_string(); 5_000],
                String::new(),
            )],
            ..Default::default()
        };
        for format in [
            DocumentFormat::Docx,
            DocumentFormat::Odt,
            DocumentFormat::Xlsx,
            DocumentFormat::Ods,
            DocumentFormat::Pptx,
            DocumentFormat::Odp,
            DocumentFormat::Hwpx,
        ] {
            let bytes = UniversalFormatConverter::encode(&repetitive, format).unwrap();
            verify_document_bytes(format.extension(), &bytes)
                .unwrap_or_else(|err| panic!(".{} refused: {err}", format.extension()));
        }
    }

    #[test]
    fn the_size_limits_still_apply_to_hangul_packages() {
        let mut bytes = flat_picture_package("Contents/header.xml");
        // Declare the picture 600 MiB large in its central directory record: over the editor's limit.
        let mut at = bytes
            .windows(4)
            .position(|w| w == [0x50, 0x4B, 0x01, 0x02])
            .unwrap();
        while &bytes[at + 46..at + 46 + 18] != b"BinData/image1.bmp" {
            at += 46 + usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
        }
        bytes[at + 24..at + 28].copy_from_slice(&(600_u32 * 1_048_576).to_le_bytes());
        assert!(matches!(
            verify_document_bytes("hwpx", &bytes),
            Err(EasyOfficeError::DecompressionBombDetected { .. })
        ));
    }

    const MIB: u64 = 1_048_576;
    const PICTURE_NAMES: [&str; 10] = [
        "BinData/image0.bmp",
        "BinData/image1.bmp",
        "BinData/image2.bmp",
        "BinData/image3.bmp",
        "BinData/image4.bmp",
        "BinData/image5.bmp",
        "BinData/image6.bmp",
        "BinData/image7.bmp",
        "BinData/image8.bmp",
        "BinData/image9.bmp",
    ];

    /// Verdict of the Hangul policy on a package declared as these `(path, size)` parts (stored,
    /// so the compressed size is the size), without building the data.
    fn hangul_verdict(parts: &[(&str, u64)]) -> Result<(), EasyOfficeError> {
        let descriptors: Vec<_> = parts
            .iter()
            .map(|(path, size)| ZipEntryDescriptor::new(*path, *size, *size, false))
            .collect();
        ZipSecurityGuard::validate_archive(&descriptors, &zip_policy(DocumentFormat::Hwpx))
    }

    fn is_bomb(verdict: Result<(), EasyOfficeError>) -> bool {
        matches!(
            verdict,
            Err(EasyOfficeError::DecompressionBombDetected { .. })
        )
    }

    #[test]
    fn the_hangul_picture_limit_is_the_editors_not_the_engines() {
        let engine = 128 * MIB;
        let picture = |size: u64| hangul_verdict(&[("BinData/image1.bmp", size)]);
        // Over the engine's default but within what the editor opens: kept.
        assert!(picture(engine + 1).is_ok());
        assert!(picture(HANGUL_PICTURE_LIMIT).is_ok());
        let docx = vec![ZipEntryDescriptor::new(
            "BinData/image1.bmp",
            engine + 1,
            engine + 1,
            false,
        )];
        assert!(
            ZipSecurityGuard::validate_archive(&docx, &zip_policy(DocumentFormat::Docx)).is_err()
        );
        // Past the editor's limit: refused.
        assert!(is_bomb(picture(HANGUL_PICTURE_LIMIT + 1)));
    }

    #[test]
    fn hangul_text_parts_are_limited_like_the_editors_reader() {
        let xml = |size: u64| hangul_verdict(&[("Contents/section0.xml", size)]);
        assert!(xml(256 * MIB).is_ok());
        assert!(is_bomb(xml(256 * MIB + 1)));
        // 256 + 256 MiB of text is the editor's total; one byte more is refused.
        let section = |size| ("Contents/section0.xml", size);
        let header = |size| ("Contents/header.xml", size);
        assert!(hangul_verdict(&[section(256 * MIB), header(256 * MIB)]).is_ok());
        assert!(is_bomb(hangul_verdict(&[
            section(256 * MIB),
            header(256 * MIB),
            ("Contents/content.hpf", 1),
        ])));
        // The OPF package file counts as text whatever the case of its name.
        assert!(is_bomb(hangul_verdict(&[
            section(256 * MIB),
            ("Contents/content.HPF", 256 * MIB),
            ("version.xml", 1),
        ])));
    }

    #[test]
    fn hangul_pictures_beyond_the_old_total_pass_when_the_editor_opens_them() {
        // Ten 100 MiB pictures: 1000 MiB of picture data, almost twice the old 512 MiB total.
        // The editor inflates a picture only when a page needs it, so it opens this package.
        let mut parts = vec![("Contents/header.xml", 1_u64), ("Contents/section0.xml", 1)];
        parts.extend(PICTURE_NAMES.iter().map(|name| (*name, 100 * MIB)));
        assert!(hangul_verdict(&parts).is_ok());
        // Eight pictures of the editor's per-part limit are the verification's whole budget.
        let eight: Vec<_> = PICTURE_NAMES[..8]
            .iter()
            .map(|name| (*name, HANGUL_PICTURE_LIMIT))
            .collect();
        assert!(hangul_verdict(&eight).is_ok());
        let mut nine = eight;
        nine.push((PICTURE_NAMES[8], 1));
        assert!(is_bomb(hangul_verdict(&nine)));
    }

    #[test]
    fn pictures_and_text_have_separate_budgets() {
        let section = ("Contents/section0.xml", 256 * MIB);
        let header = ("Contents/header.xml", 256 * MIB);
        let picture = |index: usize| (PICTURE_NAMES[index], HANGUL_PICTURE_LIMIT);
        assert!(hangul_verdict(&[section, header, picture(0), picture(1), picture(2)]).is_ok());
    }

    #[test]
    fn a_picture_bomb_is_refused_by_its_declared_sizes_before_anything_is_inflated() {
        // A few KiB of data declared as many gigabytes of pictures: over the budget by size alone.
        let descriptors: Vec<_> = (0..9)
            .map(|index| {
                ZipEntryDescriptor::new(
                    format!("BinData/bomb{index}.bmp"),
                    500_000,
                    HANGUL_PICTURE_LIMIT,
                    false,
                )
            })
            .collect();
        assert!(is_bomb(ZipSecurityGuard::validate_archive(
            &descriptors,
            &zip_policy(DocumentFormat::Hwpx)
        )));
        // A real package: one picture whose data inflates past the size its header declares.
        let mut bytes = flat_picture_package("Contents/header.xml");
        let mut at = bytes
            .windows(4)
            .position(|w| w == [0x50, 0x4B, 0x01, 0x02])
            .unwrap();
        while &bytes[at + 46..at + 46 + 18] != b"BinData/image1.bmp" {
            at += 46 + usize::from(u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]));
        }
        bytes[at + 24..at + 28].copy_from_slice(&1_000_u32.to_le_bytes());
        assert!(verify_document_bytes("hwpx", &bytes).is_err());
    }

    /// The stored or deflate stream of some data with its CRC-32 and size, to be written into a package any
    /// number of times: `ZipArchiveCodec::pack_deflate` refuses a sum over its own 512 MiB policy.
    struct Stream {
        method: u16,
        deflated: Vec<u8>,
        crc: u32,
        size: u32,
    }

    impl Stream {
        fn of(data: &[u8]) -> Self {
            // Take it from a one-entry package: CRC at 14, compressed size at 18, data at 31.
            let single = ZipArchiveCodec::pack_deflate(&[("p", data)]).unwrap();
            let word = |at: usize| u32::from_le_bytes(single[at..at + 4].try_into().unwrap());
            Self {
                method: u16::from_le_bytes([single[8], single[9]]),
                deflated: single[31..31 + word(18) as usize].to_vec(),
                crc: word(14),
                size: data.len() as u32,
            }
        }
    }

    fn package_of_streams(parts: &[(&str, &Stream)]) -> Vec<u8> {
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        for (name, stream) in parts {
            let offset = out.len() as u32;
            let header = |signature: u32, central: bool| {
                let mut h = signature.to_le_bytes().to_vec();
                if central {
                    h.extend_from_slice(&20_u16.to_le_bytes());
                }
                h.extend_from_slice(&20_u16.to_le_bytes());
                h.extend_from_slice(&[0, 0]);
                h.extend_from_slice(&stream.method.to_le_bytes());
                h.extend_from_slice(&[0, 0, 0x21, 0]);
                h.extend_from_slice(&stream.crc.to_le_bytes());
                h.extend_from_slice(&(stream.deflated.len() as u32).to_le_bytes());
                h.extend_from_slice(&stream.size.to_le_bytes());
                h.extend_from_slice(&(name.len() as u16).to_le_bytes());
                h
            };
            out.extend(header(ZipArchiveCodec::LOCAL_FILE_HEADER_SIG, false));
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&stream.deflated);
            directory.extend(header(ZipArchiveCodec::CENTRAL_DIR_HEADER_SIG, true));
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let count = (parts.len() as u16).to_le_bytes();
        let offset = out.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&ZipArchiveCodec::END_OF_CENTRAL_DIR_SIG.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&count);
        out.extend_from_slice(&count);
        out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn a_real_package_with_more_picture_data_than_the_old_total_is_verified() {
        // Six flat 100 MiB pictures (600 MiB, over the old 512 MiB total) plus a text part.
        // Verification inflates one picture at a time and keeps none of them.
        let picture = Stream::of(&vec![0xAB_u8; 100 * MIB as usize]);
        let text = Stream::of(b"<head/>");
        let mut parts = vec![("Contents/header.xml", &text)];
        parts.extend(PICTURE_NAMES[..6].iter().map(|name| (*name, &picture)));
        let bytes = package_of_streams(&parts);
        assert!(bytes.len() < MIB as usize);
        verify_document_bytes("hwpx", &bytes).unwrap();
        // The old policy (one shared 512 MiB total) refused exactly this package.
        let old = ZipSecurityPolicy {
            max_single_entry_uncompressed_bytes: HANGUL_PICTURE_LIMIT,
            max_compression_ratio: f64::INFINITY,
            ..ZipSecurityPolicy::default()
        };
        assert!(ZipArchiveCodec::verify(&bytes, &old).is_err());
    }

    #[test]
    fn a_declared_container_size_far_beyond_the_data_is_refused() {
        let mut bytes = encoded(DocumentFormat::Hwp);
        // OLE2 header: number of FAT sectors (offset 44) claims millions of sectors.
        bytes[44..48].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(verify_document_bytes("hwp", &bytes).is_err());
    }

    #[test]
    fn a_hangul_container_without_its_header_stream_is_refused() {
        let streams = [("BodyText/Section0".to_string(), vec![0_u8; 16])];
        let bytes = Ole2ContainerCodec::pack(&streams).unwrap();
        assert!(verify_document_bytes("hwp", &bytes).is_err());
        assert!(matches!(
            verify_document_bytes("doc", &bytes),
            Err(EasyOfficeError::CorruptedContainer(_))
        ));
        let doc_bytes =
            Ole2ContainerCodec::pack(&[("WordDocument".to_string(), vec![0_u8; 16])]).unwrap();
        assert!(verify_document_bytes("doc", &doc_bytes).is_ok());
    }

    #[test]
    fn legacy_xls_and_ppt_containers_require_their_main_streams() {
        let foreign =
            Ole2ContainerCodec::pack(&[("WordDocument".to_string(), vec![0_u8; 16])]).unwrap();
        assert!(matches!(
            verify_document_bytes("xls", &foreign),
            Err(EasyOfficeError::CorruptedContainer(_))
        ));
        assert!(matches!(
            verify_document_bytes("ppt", &foreign),
            Err(EasyOfficeError::CorruptedContainer(_))
        ));

        let xls_workbook =
            Ole2ContainerCodec::pack(&[("workbook".to_string(), vec![0_u8; 16])]).unwrap();
        assert!(verify_document_bytes("xls", &xls_workbook).is_ok());

        let xls_book = Ole2ContainerCodec::pack(&[("Book".to_string(), vec![0_u8; 16])]).unwrap();
        assert!(verify_document_bytes("xls", &xls_book).is_ok());

        let ppt_bytes =
            Ole2ContainerCodec::pack(&[("PowerPoint Document".to_string(), vec![0_u8; 16])])
                .unwrap();
        assert!(verify_document_bytes("ppt", &ppt_bytes).is_ok());
    }

    #[test]
    fn text_formats_need_valid_utf8_without_nul() {
        assert!(verify_document_bytes("txt", "한글 text".as_bytes()).is_ok());
        assert!(verify_document_bytes("csv", b"a,b\r\n1,2\r\n").is_ok());
        assert!(verify_document_bytes("txt", &[0xFF, 0xFE, 0x41]).is_err());
        assert!(verify_document_bytes("md", b"# title\0hidden").is_err());
    }

    #[test]
    fn password_encrypted_ooxml_containers_pass_save_verification() {
        use easyoffice_formats::{
            encrypt_ooxml_agile, pack_dotx_rich, RichBlock, RichDocument, RichParagraph, RichRun,
        };
        let dotx_plain = pack_dotx_rich(&RichDocument {
            title: "서식".to_string(),
            blocks: vec![RichBlock::Paragraph(RichParagraph {
                runs: vec![RichRun::plain("서식 본문")],
                ..Default::default()
            })],
            ..Default::default()
        })
        .unwrap();
        let cases = [
            ("docx", encoded(DocumentFormat::Docx)),
            ("DOCX", encoded(DocumentFormat::Docx)),
            ("dotx", dotx_plain),
            ("xlsx", encoded(DocumentFormat::Xlsx)),
            ("pptx", encoded(DocumentFormat::Pptx)),
            ("ppsx", encoded(DocumentFormat::Ppsx)),
        ];
        for (ext, plain) in cases {
            let encrypted = encrypt_ooxml_agile(&plain, "SaveVerify#2026").unwrap();
            verify_document_bytes(ext, &encrypted).unwrap_or_else(|err| {
                panic!("encrypted .{ext} must pass save verification: {err}")
            });
        }
    }

    #[test]
    fn malformed_or_mislabelled_encrypted_ooxml_containers_fail_closed() {
        use easyoffice_formats::encrypt_ooxml_agile;
        let plain = encoded(DocumentFormat::Docx);
        let encrypted = encrypt_ooxml_agile(&plain, "SaveVerify#2026").unwrap();

        // 1. Valid encrypted OOXML under non-OOXML extensions is refused.
        for wrong_ext in [
            "odt", "ods", "odp", "hwpx", "hwp", "doc", "pdf", "pages", "txt",
        ] {
            assert!(
                verify_document_bytes(wrong_ext, &encrypted).is_err(),
                "encrypted OOXML under .{wrong_ext} must be refused"
            );
        }

        // 2. Legacy OLE2 .doc mislabelled as .docx is refused.
        let legacy_doc =
            Ole2ContainerCodec::pack(&[("WordDocument".to_string(), vec![0_u8; 32])]).unwrap();
        assert!(verify_document_bytes("docx", &legacy_doc).is_err());

        // 3. Truncated encrypted OLE2 container is refused.
        for cut in [encrypted.len() - 32, encrypted.len() / 2, 64, 8] {
            assert!(
                verify_document_bytes("docx", &encrypted[..cut]).is_err(),
                "truncated encrypted docx ({cut}) must be refused"
            );
        }

        // 4. Missing EncryptionInfo or missing EncryptedPackage or nested storage is refused.
        let streams = Ole2ContainerCodec::unpack(&encrypted).unwrap();
        let info = streams
            .iter()
            .find(|s| s.name == "EncryptionInfo")
            .unwrap()
            .data
            .clone();
        let pkg = streams
            .iter()
            .find(|s| s.name == "EncryptedPackage")
            .unwrap()
            .data
            .clone();

        let only_info =
            Ole2ContainerCodec::pack(&[("EncryptionInfo".to_string(), info.clone())]).unwrap();
        assert!(verify_document_bytes("docx", &only_info).is_err());

        let only_pkg =
            Ole2ContainerCodec::pack(&[("EncryptedPackage".to_string(), pkg.clone())]).unwrap();
        assert!(verify_document_bytes("docx", &only_pkg).is_err());

        let nested = Ole2ContainerCodec::pack(&[
            ("Sub/EncryptionInfo".to_string(), info.clone()),
            ("Sub/EncryptedPackage".to_string(), pkg.clone()),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &nested).is_err());

        // 5. XXE DTD inside EncryptionInfo XML is refused.
        let xml = String::from_utf8(info[8..].to_vec()).unwrap();
        let mut xxe_info = info[..8].to_vec();
        xxe_info.extend_from_slice(
            b"<!DOCTYPE encryption [<!ENTITY x SYSTEM \"file:///etc/passwd\">]>",
        );
        xxe_info.extend_from_slice(xml.as_bytes());
        let xxe = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), xxe_info),
            ("EncryptedPackage".to_string(), pkg.clone()),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &xxe).is_err());

        // 6. Omitted <dataIntegrity> or excessive spinCount is refused.
        let start = xml.find("<dataIntegrity ").unwrap();
        let end = start + xml[start..].find("/>").unwrap() + 2;
        let mut no_di_info = info[..8].to_vec();
        no_di_info.extend_from_slice(format!("{}{}", &xml[..start], &xml[end..]).as_bytes());
        let no_di = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), no_di_info),
            ("EncryptedPackage".to_string(), pkg.clone()),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &no_di).is_err());

        let mut high_spin_info = info[..8].to_vec();
        high_spin_info.extend_from_slice(
            xml.replace("spinCount=\"100000\"", "spinCount=\"2000000\"")
                .as_bytes(),
        );
        let high_spin = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), high_spin_info),
            ("EncryptedPackage".to_string(), pkg.clone()),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &high_spin).is_err());

        // 7. Oversized EncryptionInfo (> 64 KiB) is refused.
        let mut huge_info = info.clone();
        huge_info.resize(70 * 1024, b' ');
        let huge_enc_info = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), huge_info),
            ("EncryptedPackage".to_string(), pkg.clone()),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &huge_enc_info).is_err());

        // 8. Truncated / unaligned / declared-too-large EncryptedPackage is refused.
        let mut bad_pkg_len = pkg.clone();
        bad_pkg_len[..8].copy_from_slice(&999_999_999_u64.to_le_bytes());
        let bad_len = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), info.clone()),
            ("EncryptedPackage".to_string(), bad_pkg_len),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &bad_len).is_err());

        let unaligned_pkg = pkg[..pkg.len() - 3].to_vec();
        let unaligned = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), info),
            ("EncryptedPackage".to_string(), unaligned_pkg),
        ])
        .unwrap();
        assert!(verify_document_bytes("docx", &unaligned).is_err());
    }

    #[test]
    fn password_encrypted_pdf_passes_save_verification_and_third_party_hayro_decryption() {
        use easyoffice_formats::encrypt_pdf_aes256;
        use std::sync::Arc;

        let plain = encoded(DocumentFormat::Pdf);
        let encrypted = encrypt_pdf_aes256(&plain, "Interop#2026").unwrap();
        verify_document_bytes("pdf", &encrypted).expect("valid AES-256 PDF must pass save verify");

        // Independent third-party parser (hayro-syntax) decrypts our AES-256 V=5 R=6 PDF.
        assert!(hayro_syntax::Pdf::new(Arc::new(encrypted.clone())).is_err());
        assert!(
            hayro_syntax::Pdf::new_with_password(Arc::new(encrypted.clone()), "WrongPw").is_err()
        );
        let parsed = hayro_syntax::Pdf::new_with_password(Arc::new(encrypted), "Interop#2026")
            .expect("hayro-syntax must decrypt EasyOffice AES-256 R6 PDF");
        assert_eq!(parsed.pages().len(), 1);

        // PDF 1.5 with /ObjStm + /XRef also round-trips through encrypt -> hayro decrypt and decrypt -> hayro plain.
        let obj1 = b"<< /Type /Catalog /Pages 2 0 R >>";
        let obj2 = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>";
        let obj3 = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>";
        let hdr = format!(
            "1 0 2 {} 3 {}\n",
            obj1.len() + 1,
            obj1.len() + obj2.len() + 2
        );
        let mut stm = hdr.as_bytes().to_vec();
        stm.extend_from_slice(obj1);
        stm.push(b'\n');
        stm.extend_from_slice(obj2);
        stm.push(b'\n');
        stm.extend_from_slice(obj3);
        let mut pdf15 = b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let o4 = pdf15.len();
        pdf15.extend_from_slice(
            b"4 0 obj\n<< /Length 22 >>\nstream\nBT (OBJSTM_HAYRO) Tj ET\nendstream\nendobj\n",
        );
        let o5 = pdf15.len();
        pdf15.extend_from_slice(
            format!(
                "5 0 obj\n<< /Type /ObjStm /N 3 /First {} /Length {} >>\nstream\n",
                hdr.len(),
                stm.len()
            )
            .as_bytes(),
        );
        pdf15.extend_from_slice(&stm);
        pdf15.extend_from_slice(b"\nendstream\nendobj\n");
        let ox = pdf15.len();
        let mut xdata = Vec::new();
        for (t, f2, f3) in [
            (0u8, 0u32, 255u8),
            (2, 5, 0),
            (2, 5, 1),
            (2, 5, 2),
            (1, o4 as u32, 0),
            (1, o5 as u32, 0),
            (1, ox as u32, 0),
        ] {
            xdata.push(t);
            xdata.extend_from_slice(&f2.to_be_bytes());
            xdata.push(f3);
        }
        pdf15.extend_from_slice(
            format!(
                "6 0 obj\n<< /Type /XRef /Size 7 /W [1 4 1] /Root 1 0 R /Length {} >>\nstream\n",
                xdata.len()
            )
            .as_bytes(),
        );
        pdf15.extend_from_slice(&xdata);
        pdf15
            .extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{ox}\n%%EOF\n").as_bytes());
        let enc15 = encrypt_pdf_aes256(&pdf15, "ObjStmHayro#1").unwrap();
        let hayro_enc15 =
            hayro_syntax::Pdf::new_with_password(Arc::new(enc15.clone()), "ObjStmHayro#1")
                .expect("hayro-syntax must open encrypted PDF 1.5 ObjStm");
        assert_eq!(hayro_enc15.pages().len(), 1);
        let dec15 = easyoffice_formats::decrypt_pdf(&enc15, "ObjStmHayro#1").unwrap();
        let hayro_dec15 = hayro_syntax::Pdf::new(Arc::new(dec15))
            .expect("hayro-syntax must open decrypted PDF 1.5 ObjStm");
        assert_eq!(hayro_dec15.pages().len(), 1);

        // Legacy weak RC4 encrypted PDF fails closed at save verification.
        let legacy_rc4 = b"%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n\
3 0 obj\n<< /Filter /Standard /V 2 /R 3 /Length 128 /P -4 /O <0000000000000000000000000000000000000000000000000000000000000000> /U <0000000000000000000000000000000000000000000000000000000000000000> >>\nendobj\n\
xref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000107 00000 n \n\
trailer\n<< /Size 4 /Root 1 0 R /Encrypt 3 0 R >>\nstartxref\n320\n%%EOF\n";
        assert!(verify_document_bytes("pdf", legacy_rc4).is_err());
    }
}
