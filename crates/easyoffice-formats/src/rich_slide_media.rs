// 참조 구현: scanny/python-pptx (MIT, Copyright (c) 2013 Steve Canny; see THIRD_PARTY_NOTICES.md).
// 원본 지정 커밋 278b47b1: `src/pptx/oxml/shapes/picture.py` 74-90(`new_video_pic`)·215-250(`_pic_video_tmpl`), `src/pptx/shapes/shapetree.py` 870-990(`_MoviePicElementCreator`),
// `src/pptx/parts/slide.py` 191-203(`get_or_add_video_media_part`), `src/pptx/opc/constants.py` 198·262·320(관계 형식 `audio`·`media`·`video`).
// 3단계 판단: (1) 슬라이드 미디어를 읽고 쓰는 허용 라이선스 Rust 크레이트가 없고 새 의존성을 두지 않는다. (2) 이미 쓰는 의존성에 해당 기능이 없다.
// (3) XML 규약과 부품 구성만 이식했고 코드를 복사하지 않았다. 형식 검사(매직 바이트)는 ISO/IEC 14496-12 `ftyp` 상자, ID3v2·MPEG 프레임 동기, RIFF/WAVE 규격을 따른다.

//! Audio and video clips of a slide (`PD-404`): the clip is the file bytes of an allowed format, kept on the picture element it
//! plays from (`ElementFx::media`; the picture is the clip's poster frame). Every clip is checked against its format's magic
//! bytes and the per-clip and per-deck byte budgets; nothing outside the file is followed.

use std::collections::{HashMap, HashSet};
use std::fmt::{self, Write};
use std::sync::Arc;

use crate::rich_slide::SlideElement;
use crate::rich_slide_ext::SlideExt;
use crate::{deflate_zlib, EasyOfficeError, IeeeCrc32, RichImage};

const MIB: usize = 1024 * 1024;
/// Largest clip a slide keeps.
pub const MAX_MEDIA_CLIP_BYTES: usize = 8 * MIB;
/// Largest total of the distinct clips of a deck: the largest file the page opens (`MAX_FILE_BYTES` in `ui/file-open.js`),
/// and with the base64 of the pictures it still fits one IPC request.
pub const MAX_SLIDE_TOTAL_MEDIA_BYTES: usize = 10 * MIB;
/// Smallest file that can hold the header of any allowed format.
const MIN_MEDIA_BYTES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Audio,
}

impl MediaKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }
}

/// The formats a slide accepts (`mov` is QuickTime with H.264 video, the others are the usual presentation set).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaFormat {
    Mp4,
    M4v,
    Mov,
    Mp3,
    M4a,
    Wav,
}

impl MediaFormat {
    pub const ALL: [Self; 6] = [
        Self::Mp4,
        Self::M4v,
        Self::Mov,
        Self::Mp3,
        Self::M4a,
        Self::Wav,
    ];

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::M4v => "m4v",
            Self::Mov => "mov",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Wav => "wav",
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::M4v => "video/x-m4v",
            Self::Mov => "video/quicktime",
            Self::Mp3 => "audio/mpeg",
            Self::M4a => "audio/mp4",
            Self::Wav => "audio/wav",
        }
    }

    pub const fn kind(self) -> MediaKind {
        match self {
            Self::Mp4 | Self::M4v | Self::Mov => MediaKind::Video,
            Self::Mp3 | Self::M4a | Self::Wav => MediaKind::Audio,
        }
    }

    /// The format of a file extension (without the dot, any case) or a media type.
    pub fn parse(name: &str) -> Option<Self> {
        let t = name.trim();
        Self::ALL.into_iter().find(|f| {
            f.extension().eq_ignore_ascii_case(t)
                || f.mime().eq_ignore_ascii_case(t)
                || (*f == Self::Wav && t.eq_ignore_ascii_case("audio/x-wav"))
                || (*f == Self::M4a && t.eq_ignore_ascii_case("audio/x-m4a"))
                || (*f == Self::Mp4 && t.eq_ignore_ascii_case("application/vnd.sun.star.media"))
        })
    }

    /// The format of a part or link name by its extension.
    pub fn of_path(path: &str) -> Option<Self> {
        path.rsplit_once('.').and_then(|(_, ext)| Self::parse(ext))
    }

    /// True when the first bytes are those of this format.
    pub fn matches(self, b: &[u8]) -> bool {
        if b.len() < MIN_MEDIA_BYTES {
            return false;
        }
        match self {
            Self::Mp4 | Self::M4v | Self::M4a => iso_ftyp(b),
            Self::Mov => iso_ftyp(b) || quicktime_atom(b),
            Self::Mp3 => (b.starts_with(b"ID3") && b[3] < 0xFF) || mpeg_frame_sync(b),
            Self::Wav => b.starts_with(b"RIFF") && &b[8..12] == b"WAVE",
        }
    }
}

/// An ISO base media `ftyp` box first: its size covers the brand and fits the file.
fn iso_ftyp(b: &[u8]) -> bool {
    let size = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    &b[4..8] == b"ftyp"
        && size >= 16
        && size <= b.len()
        && b[8..12].iter().all(u8::is_ascii_graphic)
}

/// A QuickTime file that starts with an atom other than `ftyp`.
fn quicktime_atom(b: &[u8]) -> bool {
    let size = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    size >= 8 && [b"moov", b"mdat", b"wide", b"free", b"skip"].contains(&&[b[4], b[5], b[6], b[7]])
}

/// An MPEG audio frame header: 11 sync bits, a real layer, a real bitrate and sample rate.
fn mpeg_frame_sync(b: &[u8]) -> bool {
    b[0] == 0xFF
        && b[1] & 0xE0 == 0xE0
        && b[1] >> 1 & 3 != 0
        && b[2] >> 4 != 0xF
        && b[2] >> 2 & 3 != 3
}

/// A validated clip: file bytes of an allowed format, shared by clones (a clip used twice is one buffer).
#[derive(Clone, PartialEq, Eq)]
pub struct MediaClip {
    format: MediaFormat,
    bytes: Arc<Vec<u8>>,
}

impl fmt::Debug for MediaClip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaClip")
            .field("format", &self.format)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl MediaClip {
    /// A clip of `format`; refuses a file over [`MAX_MEDIA_CLIP_BYTES`] or whose first bytes are not that format's.
    pub fn new(bytes: Vec<u8>, format: MediaFormat) -> Result<Self, EasyOfficeError> {
        if bytes.len() > MAX_MEDIA_CLIP_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "슬라이드 미디어 파일이 상한({}MiB)을 초과했습니다.",
                MAX_MEDIA_CLIP_BYTES / MIB
            )));
        }
        if !format.matches(&bytes) {
            return Err(EasyOfficeError::InvalidArgument(format!(
                "슬라이드 미디어 파일이 {} 형식이 아닙니다.",
                format.extension()
            )));
        }
        Ok(Self {
            format,
            bytes: Arc::new(bytes),
        })
    }

    pub fn format(&self) -> MediaFormat {
        self.format
    }

    pub fn kind(&self) -> MediaKind {
        self.format.kind()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Identity of the shared buffer, to count a clip used again once.
    pub fn key(&self) -> usize {
        self.bytes.as_ptr() as usize
    }
}

/// The clips of a deck as package parts `<dir>/mediaN.ext`; a clip used again (one shared buffer) is one part.
pub(crate) struct ClipParts {
    dir: &'static str,
    parts: Vec<(String, MediaClip)>,
    by_buffer: HashMap<usize, usize>,
}

impl ClipParts {
    pub(crate) fn new(dir: &'static str) -> Self {
        Self {
            dir,
            parts: Vec::new(),
            by_buffer: HashMap::new(),
        }
    }

    /// The part path of `clip`, stored on first use.
    pub(crate) fn add(&mut self, clip: &MediaClip) -> String {
        if let Some(&at) = self.by_buffer.get(&clip.key()) {
            return self.parts[at].0.clone();
        }
        let path = format!(
            "{}/media{}.{}",
            self.dir,
            self.parts.len() + 1,
            clip.format().extension()
        );
        self.by_buffer.insert(clip.key(), self.parts.len());
        self.parts.push((path.clone(), clip.clone()));
        path
    }

    /// `<Default>` content types of the clip extensions in use (OOXML `[Content_Types].xml`).
    pub(crate) fn content_type_defaults(&self) -> String {
        let mut out = String::new();
        for fmt in MediaFormat::ALL {
            if self.parts.iter().any(|(_, c)| c.format() == fmt) {
                let _ = write!(
                    out,
                    "<Default Extension=\"{}\" ContentType=\"{}\"/>",
                    fmt.extension(),
                    fmt.mime()
                );
            }
        }
        out
    }

    /// `(path, media type)` of every part (ODF manifest).
    pub(crate) fn listing(&self) -> Vec<(String, &'static str)> {
        self.parts
            .iter()
            .map(|(p, c)| (p.clone(), c.format().mime()))
            .collect()
    }

    pub(crate) fn into_entries(self) -> Vec<(String, Vec<u8>)> {
        self.parts
            .into_iter()
            .map(|(path, clip)| (path, clip.bytes().to_vec()))
            .collect()
    }
}

/// What a deck read keeps of its clips: each part read once, a running byte total, and the count of clips left out.
#[derive(Default)]
pub(crate) struct ClipReads {
    cache: HashMap<String, Option<MediaClip>>,
    total: usize,
    pub(crate) dropped: u32,
}

impl ClipReads {
    /// Counts a clip the file named and the reader did not keep.
    pub(crate) fn drop_one(&mut self) {
        self.dropped = self.dropped.saturating_add(1);
    }

    /// The clip of the part `path`, read once; `None` (and counted) when it is missing, over a limit or not its format.
    pub(crate) fn get(&mut self, path: &str, data: Option<&[u8]>) -> Option<MediaClip> {
        if let Some(known) = self.cache.get(path) {
            return known.clone();
        }
        let clip = data.and_then(|bytes| {
            let fits = bytes.len() <= MAX_MEDIA_CLIP_BYTES
                && self.total.saturating_add(bytes.len()) <= MAX_SLIDE_TOTAL_MEDIA_BYTES;
            let format = MediaFormat::of_path(path)?;
            // The header is checked before the bytes are copied, so a part that is not its format costs nothing.
            (fits && format.matches(bytes)).then(|| MediaClip::new(bytes.to_vec(), format).ok())?
        });
        match &clip {
            Some(c) => self.total += c.bytes().len(),
            None => self.drop_one(),
        }
        self.cache.insert(path.to_string(), clip.clone());
        clip
    }
}

/// The deck's media budget: every clip sits on a picture element, and the distinct clips stay within the deck total.
pub(crate) fn check_slide_media(
    elements: &[SlideElement],
    ext: &SlideExt,
    seen: &mut HashSet<usize>,
    total: &mut usize,
) -> Result<(), EasyOfficeError> {
    for fx in &ext.fx {
        let Some(clip) = &fx.media else { continue };
        let on_picture = elements
            .iter()
            .any(|e| e.id() == fx.id && matches!(e, SlideElement::Image { .. }));
        if !on_picture || !clip.format.matches(&clip.bytes) {
            return Err(EasyOfficeError::InvalidArgument(
                "슬라이드 미디어는 그림 개체에만 붙고 허용 형식이어야 합니다.".to_string(),
            ));
        }
        if seen.insert(clip.key()) {
            *total = total.saturating_add(clip.bytes.len());
        }
    }
    if *total > MAX_SLIDE_TOTAL_MEDIA_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "슬라이드 전체 미디어 크기가 상한({}MiB)을 초과했습니다.",
            MAX_SLIDE_TOTAL_MEDIA_BYTES / MIB
        )));
    }
    Ok(())
}

const POSTER_SIDE: usize = 64;

/// The picture a clip shows when the file has no poster frame: a dark square with a play triangle (video) or a speaker (audio).
pub fn media_poster(kind: MediaKind) -> RichImage {
    let mut raw = Vec::with_capacity(POSTER_SIDE * (POSTER_SIDE * 4 + 1));
    for y in 0..POSTER_SIDE {
        raw.push(0);
        for x in 0..POSTER_SIDE {
            let on = match kind {
                MediaKind::Video => in_play_triangle(x, y),
                MediaKind::Audio => in_speaker(x, y),
            };
            raw.extend_from_slice(if on {
                &[255, 255, 255, 255]
            } else {
                &[55, 65, 81, 255]
            });
        }
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(POSTER_SIDE as u32).to_be_bytes());
    ihdr.extend_from_slice(&(POSTER_SIDE as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    for (tag, data) in [
        (b"IHDR", ihdr),
        (b"IDAT", deflate_zlib(&raw)),
        (b"IEND", Vec::new()),
    ] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        png.extend_from_slice(tag);
        png.extend_from_slice(&data);
        let crc = IeeeCrc32::update(IeeeCrc32::checksum(tag), &data);
        png.extend_from_slice(&crc.to_be_bytes());
    }
    RichImage::new(png, "").expect("the generated poster is a valid PNG")
}

fn in_play_triangle(x: usize, y: usize) -> bool {
    let (left, right, mid) = (24, 46, POSTER_SIDE / 2);
    (left..right).contains(&x) && y.abs_diff(mid) * (right - left) < (right - x) * 16
}

fn in_speaker(x: usize, y: usize) -> bool {
    let mid = POSTER_SIDE / 2;
    let body = (16..28).contains(&x) && y.abs_diff(mid) < 8;
    let cone = (28..44).contains(&x) && y.abs_diff(mid) < 8 + (x - 28);
    body || cone
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4() -> Vec<u8> {
        let mut b = vec![0, 0, 0, 20];
        b.extend_from_slice(b"ftypisom");
        b.extend_from_slice(&[0; 8]);
        b
    }

    #[test]
    fn each_format_accepts_its_own_header_only() {
        let wav = [b"RIFF".as_slice(), &[0; 4], b"WAVEfmt "].concat();
        let mp3_id3 = [b"ID3".as_slice(), &[3, 0, 0], &[0; 8]].concat();
        let mp3_frame = [0xFF, 0xFB, 0x90, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let mov = [&[0, 0, 0, 8][..], b"moov", &[0; 4]].concat();
        assert!(MediaFormat::Mp4.matches(&mp4()) && MediaFormat::M4a.matches(&mp4()));
        assert!(MediaFormat::Mov.matches(&mov) && !MediaFormat::Mp4.matches(&mov));
        assert!(MediaFormat::Wav.matches(&wav) && !MediaFormat::Mp3.matches(&wav));
        assert!(MediaFormat::Mp3.matches(&mp3_id3) && MediaFormat::Mp3.matches(&mp3_frame));
        assert!(!MediaFormat::Mp3.matches(&[0xFF, 0xFB, 0xF0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!MediaFormat::Mp4.matches(b"<html><body>not a movie</body>"));
    }

    #[test]
    fn a_clip_over_the_size_or_with_a_wrong_header_is_refused() {
        assert!(MediaClip::new(mp4(), MediaFormat::Mp4).is_ok());
        assert!(MediaClip::new(mp4(), MediaFormat::Wav).is_err());
        let mut huge = mp4();
        huge.resize(MAX_MEDIA_CLIP_BYTES + 1, 0);
        assert!(matches!(
            MediaClip::new(huge, MediaFormat::Mp4),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
        let mut short_box = mp4();
        short_box[3] = 200;
        assert!(MediaClip::new(short_box, MediaFormat::Mp4).is_err());
    }

    #[test]
    fn formats_are_found_by_extension_and_media_type() {
        assert_eq!(
            MediaFormat::of_path("ppt/media/media1.MP4"),
            Some(MediaFormat::Mp4)
        );
        assert_eq!(MediaFormat::parse("audio/x-wav"), Some(MediaFormat::Wav));
        assert_eq!(MediaFormat::of_path("a.exe"), None);
        assert_eq!(MediaFormat::of_path("noext"), None);
    }

    #[test]
    fn a_reader_keeps_clips_until_the_deck_total_and_counts_the_rest() {
        let mut big = mp4();
        big.resize(MAX_MEDIA_CLIP_BYTES, 9);
        let mut reads = ClipReads::default();
        assert!(reads.get("a.mp4", Some(&big)).is_some());
        // 8 MiB + 8 MiB is past the 10 MiB total; the same part again is the cached answer.
        assert!(reads.get("b.mp4", Some(&big)).is_none());
        assert!(reads.get("a.mp4", Some(&big)).is_some());
        assert!(reads.get("c.mp4", None).is_none());
        assert!(reads.get("d.exe", Some(&mp4())).is_none());
        assert_eq!(reads.dropped, 3);
    }

    #[test]
    fn the_generated_posters_are_pictures() {
        for kind in [MediaKind::Video, MediaKind::Audio] {
            assert_eq!(media_poster(kind).format().mime(), "image/png");
        }
    }
}
