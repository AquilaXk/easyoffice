//! Window model of the desktop shell (PD-088): one window per document. This module holds the
//! pure state and rules (kinds, launch URLs, titles, the path registry, the pending-open queue and
//! the close decision); `window_commands.rs` wires them to Tauri. File system paths live only here
//! and in `recent.rs`: nothing in this module is ever serialized to the WebView with a path in it.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// What a window hosts. `Start` is a regular-size window showing the start screen (PD-098); the
/// others are document windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    Start,
    Doc,
    Hwp,
    Sheet,
    Slide,
    Base,
    Board,
    Pdf,
    Conv,
}

/// Largest file a Hangul editor window opens: `MAX_HWP_BYTES` of the page (it hands the bytes to
/// the editor frame, not through the IPC body).
const MAX_HWP_OPEN_BYTES: u64 = 64 * 1_048_576;
/// Largest file any other window opens: `MAX_FILE_BYTES` of the page and `MAX_SOURCE_BYTES` of the
/// engine, which decodes it through the IPC body. `scripts/test-file-size-limits.mjs` keeps the
/// numbers equal.
const MAX_ENGINE_OPEN_BYTES: u64 = 10 * 1_048_576;

impl WindowKind {
    /// Largest file a window of this kind opens. The shell reads the file whole and hands it to the
    /// page as Base64, so a limit above the page's own would only read, encode and copy a file
    /// that the page then refuses.
    pub fn max_open_bytes(self) -> u64 {
        match self {
            Self::Hwp => MAX_HWP_OPEN_BYTES,
            _ => MAX_ENGINE_OPEN_BYTES,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().as_bytes();
        if trimmed.len() > 8 {
            return None;
        }
        let mut buf = [0u8; 8];
        for (dst, &b) in buf.iter_mut().zip(trimmed) {
            *dst = b.to_ascii_lowercase();
        }
        match &buf[..trimmed.len()] {
            b"start" => Some(Self::Start),
            b"doc" => Some(Self::Doc),
            b"hwp" => Some(Self::Hwp),
            b"sheet" => Some(Self::Sheet),
            b"slide" => Some(Self::Slide),
            b"base" => Some(Self::Base),
            b"board" => Some(Self::Board),
            b"pdf" => Some(Self::Pdf),
            b"conv" => Some(Self::Conv),
            _ => None,
        }
    }

    /// The `module` launch parameter the WebUI reads.
    pub fn param(self) -> &'static str {
        match self {
            Self::Start => "START",
            Self::Doc => "DOC",
            Self::Hwp => "HWP",
            Self::Sheet => "SHEET",
            Self::Slide => "SLIDE",
            Self::Base => "BASE",
            Self::Board => "BOARD",
            Self::Pdf => "PDF",
            Self::Conv => "CONV",
        }
    }

    /// Document kind a file opens in, by extension (the same families the WebUI file open accepts).
    pub fn for_extension(ext: &str) -> Option<Self> {
        let raw = ext.as_bytes();
        if raw.len() > 8 {
            return None;
        }
        let mut buf = [0u8; 8];
        for (dst, &b) in buf.iter_mut().zip(raw) {
            *dst = b.to_ascii_lowercase();
        }
        match &buf[..raw.len()] {
            b"docx" | b"dotx" | b"doc" | b"odt" | b"rtf" | b"md" | b"markdown" | b"txt"
            | b"pages" => Some(Self::Doc),
            b"hwp" | b"hwpx" | b"hwt" | b"hwtx" => Some(Self::Hwp),
            b"xlsx" | b"xls" | b"ods" | b"csv" | b"tsv" => Some(Self::Sheet),
            b"pptx" | b"ppt" | b"ppsx" | b"odp" => Some(Self::Slide),
            b"eobase" => Some(Self::Base),
            b"eoboard" => Some(Self::Board),
            b"pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    pub fn for_path(path: &Path) -> Option<Self> {
        Self::for_extension(path.extension()?.to_str()?)
    }

    /// Inner size in logical pixels: every window, the start window included, is a workspace.
    pub fn inner_size(self) -> (f64, f64) {
        (1280.0, 860.0)
    }

    pub fn min_inner_size(self) -> (f64, f64) {
        (960.0, 720.0)
    }
}

/// Label of the first window (the start window, or the document window in `--smoke`).
pub const PRIMARY_LABEL: &str = "main";
/// Dynamic windows are labelled `doc-<counter>-<hex millis>`; the capability file grants `doc-*`.
pub const LABEL_PREFIX: &str = "doc-";

pub fn new_label(counter: u64, millis: u128) -> String {
    format!("{LABEL_PREFIX}{counter}-{millis:x}")
}

pub fn is_window_label(label: &str) -> bool {
    label == PRIMARY_LABEL
        || (label.starts_with(LABEL_PREFIX)
            && label.len() <= 64
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

/// Launch URL inside the embedded app origin. `win` doubles as the key of the page's own
/// recovery records, so it is the window label and nothing derived from a path.
pub fn window_url(kind: WindowKind, label: &str) -> String {
    format!("index.html?module={}&win={}", kind.param(), label)
}

/// "파일 이름 — EasyOffice", with a leading mark while the document has unsaved changes.
pub fn window_title(name: &str, dirty: bool) -> String {
    format!(
        "{}{} — EasyOffice",
        if dirty { "● " } else { "" },
        shown_name(name)
    )
}

/// The name a window shows for its document: the reported name, or "제목 없음" while it has none.
fn shown_name(name: &str) -> &str {
    let shown = name.trim();
    if shown.is_empty() {
        "제목 없음"
    } else {
        shown
    }
}

/// File name for display (never a directory), trimmed to a sane length.
pub fn display_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.chars().take(200).collect()
}

/// Normalizes a Windows path string for case-insensitive identity comparison: strips extended-length
/// verbatim prefixes (`\\?\UNC\` and `\\?\X:\`), normalizes `/` separators to `\`, and lowercases.
pub fn normalize_windows_path_key(raw: &str) -> String {
    let unified = raw.replace('/', "\\");
    let stripped = if unified
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case(r"\\?\UNC\"))
    {
        format!(r"\\{}", &unified[8..])
    } else if let Some(rest) = unified.strip_prefix(r"\\?\") {
        if rest.as_bytes().get(1) == Some(&b':') {
            rest.to_owned()
        } else {
            unified
        }
    } else {
        unified
    };
    stripped.to_lowercase()
}

/// Strips Windows `\\?\` verbatim prefix for display and recent-document persistence when the
/// resulting path is valid UTF-8 and stays safely under `MAX_PATH` (`< 248` UTF-16 code units).
/// Keeps `\\?\` on long or non-UTF-8 paths.
#[cfg(windows)]
pub fn strip_windows_verbatim(path: std::path::PathBuf) -> std::path::PathBuf {
    let Some(raw) = path.to_str() else {
        return path;
    };
    let candidate = if raw
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case(r"\\?\UNC\"))
    {
        Some(format!(r"\\{}", &raw[8..]))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        (rest.as_bytes().get(1) == Some(&b':')).then(|| rest.to_owned())
    } else {
        None
    };
    match candidate {
        Some(clean) if clean.encode_utf16().count() < 248 => std::path::PathBuf::from(clean),
        _ => path,
    }
}

#[cfg(not(windows))]
pub fn strip_windows_verbatim(path: std::path::PathBuf) -> std::path::PathBuf {
    path
}

/// Comparison key of a canonical path. Windows file names are case-insensitive and canonicalize
/// with `\\?\` verbatim prefixes.
pub fn path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if cfg!(windows) {
        normalize_windows_path_key(&raw)
    } else {
        raw.into_owned()
    }
}

#[derive(Debug)]
struct WindowEntry {
    kind: WindowKind,
    name: String,
    dirty: bool,
    path_key: Option<String>,
    close_prompt: Option<ClosePrompt>,
}

/// How long a page may take to confirm (`ack_close_prompt`) that it is showing the save prompt. A
/// page that stays silent this long is treated as hung, and only then may another close request
/// close the window without the prompt. Twice the five seconds after which the desktop systems
/// themselves call a window unresponsive, because closing unasked loses unsaved work (PD-113).
pub const CLOSE_ACK_TIMEOUT: Duration = Duration::from_secs(10);

/// The save prompt the shell asked a window to show.
#[derive(Debug)]
struct ClosePrompt {
    asked_at: Instant,
    /// The page answered that it is showing the prompt.
    acked: bool,
}

/// Where the save prompt of a window stands: none was asked (or it ended, or the page was reloaded
/// and lost it), the shell asked and the page has not confirmed, or the page confirmed it shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptState {
    None,
    Asked,
    Confirmed,
}

/// What to do when the user asks to close a window.
#[derive(Debug, PartialEq, Eq)]
pub enum CloseAction {
    /// Nothing unsaved, or the page never confirmed the prompt within [`CLOSE_ACK_TIMEOUT`]: close.
    CloseNow,
    /// Ask the page to run its 저장 / 저장 안 함 / 취소 flow.
    AskPage,
    /// The page is showing the prompt: keep the window open and bring it to the front.
    KeepPrompt,
}

/// Open windows, their reported state and the canonical path each document came from.
#[derive(Debug, Default)]
pub struct WindowRegistry {
    windows: HashMap<String, WindowEntry>,
    by_path: HashMap<String, String>,
}

impl WindowRegistry {
    pub fn register(&mut self, label: &str, kind: WindowKind) {
        self.windows.insert(
            label.to_string(),
            WindowEntry {
                kind,
                name: String::new(),
                dirty: false,
                path_key: None,
                close_prompt: None,
            },
        );
    }

    /// The window already showing the document at `key`, if any.
    pub fn find_by_path(&self, key: &str) -> Option<&str> {
        self.by_path.get(key).map(String::as_str)
    }

    /// Records that `label` shows the document at `key`. Fails with the label that already does.
    pub fn claim_path(&mut self, label: &str, key: String) -> Result<(), String> {
        if let Some(owner) = self.by_path.get(&key) {
            if owner != label {
                return Err(owner.clone());
            }
        }
        let Some(entry) = self.windows.get_mut(label) else {
            return Err(String::new());
        };
        if let Some(old) = entry.path_key.replace(key.clone()) {
            self.by_path.remove(&old);
        }
        self.by_path.insert(key, label.to_string());
        Ok(())
    }

    /// `label` no longer shows the document it claimed (its page could not open it): the path is
    /// free again. True when the window held one.
    pub fn release_path(&mut self, label: &str) -> bool {
        let Some(key) = self
            .windows
            .get_mut(label)
            .and_then(|entry| entry.path_key.take())
        else {
            return false;
        };
        self.by_path.remove(&key);
        true
    }

    /// The page reports its document name and unsaved state. A saved document has nothing left to
    /// ask about, so a pending close prompt ends; a report that is still unsaved leaves the prompt
    /// alone (it may be on screen).
    pub fn set_state(&mut self, label: &str, name: &str, dirty: bool) -> Option<String> {
        let entry = self.windows.get_mut(label)?;
        entry.name = name.chars().take(200).collect();
        entry.dirty = dirty;
        if !dirty {
            entry.close_prompt = None;
        }
        Some(window_title(&entry.name, dirty))
    }

    /// The document name of `label` as its title shows it (the native save prompt names it).
    pub fn shown_name(&self, label: &str) -> String {
        shown_name(self.windows.get(label).map_or("", |w| w.name.as_str())).to_string()
    }

    /// Some window holds changes that were not saved.
    pub fn has_unsaved(&self) -> bool {
        self.windows.values().any(|w| w.dirty)
    }

    #[cfg(test)]
    pub fn is_dirty(&self, label: &str) -> bool {
        self.windows.get(label).is_some_and(|w| w.dirty)
    }

    #[cfg(test)]
    pub fn kind(&self, label: &str) -> Option<WindowKind> {
        self.windows.get(label).map(|w| w.kind)
    }

    /// A close request at `now`. A prompt the page confirmed is kept (a second request never
    /// closes over it); one the page has not confirmed is asked again, and closes the window only
    /// once [`CLOSE_ACK_TIMEOUT`] has passed, so a hung page can never make a window unclosable.
    pub fn begin_close(&mut self, label: &str, now: Instant) -> CloseAction {
        let Some(entry) = self.windows.get_mut(label) else {
            return CloseAction::CloseNow;
        };
        if !entry.dirty {
            entry.close_prompt = None;
            return CloseAction::CloseNow;
        }
        match &entry.close_prompt {
            None => {
                entry.close_prompt = Some(ClosePrompt {
                    asked_at: now,
                    acked: false,
                });
                CloseAction::AskPage
            }
            Some(prompt) if prompt.acked => CloseAction::KeepPrompt,
            Some(prompt) if now.saturating_duration_since(prompt.asked_at) >= CLOSE_ACK_TIMEOUT => {
                CloseAction::CloseNow
            }
            Some(_) => CloseAction::AskPage,
        }
    }

    /// The page confirms it is showing the save prompt. Ignored when no prompt was asked (a late
    /// answer after the prompt already ended).
    pub fn ack_close_prompt(&mut self, label: &str) {
        if let Some(prompt) = self
            .windows
            .get_mut(label)
            .and_then(|w| w.close_prompt.as_mut())
        {
            prompt.acked = true;
        }
    }

    /// Where the save prompt of `label` stands.
    pub fn prompt_state(&self, label: &str) -> PromptState {
        match self
            .windows
            .get(label)
            .and_then(|w| w.close_prompt.as_ref())
        {
            None => PromptState::None,
            Some(prompt) if prompt.acked => PromptState::Confirmed,
            Some(_) => PromptState::Asked,
        }
    }

    /// The user answered the close prompt without closing (cancel, or the save failed): the next
    /// close request asks again instead of keeping a prompt that is no longer there.
    pub fn end_close_prompt(&mut self, label: &str) {
        if let Some(entry) = self.windows.get_mut(label) {
            entry.close_prompt = None;
        }
    }

    pub fn remove(&mut self, label: &str) -> bool {
        let Some(entry) = self.windows.remove(label) else {
            return false;
        };
        if let Some(key) = entry.path_key {
            self.by_path.remove(&key);
        }
        true
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// Start windows with nothing in them: no document and no unsaved state. The page closes its own
    /// start window once it opens a document; this is the same rule for the opens Rust starts
    /// (drag and drop, Finder, a second launch).
    pub fn empty_start_labels(&self) -> Vec<String> {
        self.windows
            .iter()
            .filter(|(_, w)| w.kind == WindowKind::Start && !w.dirty && w.path_key.is_none())
            .map(|(label, _)| label.clone())
            .collect()
    }

    pub fn document_window_count(&self) -> usize {
        self.windows
            .values()
            .filter(|w| w.kind != WindowKind::Start)
            .count()
    }
}

/// Bytes and display name queued for a window that is about to load its document. The path is not
/// part of this type: it is consumed in Rust (registry, recents) and never reaches the page.
#[derive(Debug, PartialEq, Eq)]
pub struct PendingOpen {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Queue keyed by window label; a window takes its entry exactly once.
#[derive(Debug, Default)]
pub struct PendingOpenQueue {
    by_label: HashMap<String, PendingOpen>,
}

impl PendingOpenQueue {
    pub fn push(&mut self, label: &str, open: PendingOpen) {
        self.by_label.insert(label.to_string(), open);
    }

    pub fn take(&mut self, label: &str) -> Option<PendingOpen> {
        self.by_label.remove(label)
    }

    pub fn discard(&mut self, label: &str) {
        self.by_label.remove(label);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.by_label.len()
    }
}

/// The shape the page receives for a pending open: a display name and the bytes. Nothing else.
#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct PendingOpenView {
    pub name: String,
    pub base64: String,
}

impl PendingOpenView {
    pub fn from_pending(open: &PendingOpen) -> Self {
        Self {
            name: open.name.clone(),
            base64: easyoffice_app::EasyOfficeIpcRouter::encode_base64(&open.bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn kinds_parse_and_map_extensions() {
        assert_eq!(WindowKind::parse("hwp"), Some(WindowKind::Hwp));
        assert_eq!(WindowKind::parse("base"), Some(WindowKind::Base));
        assert_eq!(WindowKind::parse("BOARD"), Some(WindowKind::Board));
        assert_eq!(WindowKind::parse(" START "), Some(WindowKind::Start));
        // PD-098: the start window is a regular workspace window, not a compact one.
        for kind in [
            WindowKind::Start,
            WindowKind::Doc,
            WindowKind::Hwp,
            WindowKind::Base,
            WindowKind::Board,
            WindowKind::Conv,
        ] {
            assert_eq!(kind.inner_size(), (1280.0, 860.0));
            assert_eq!(kind.min_inner_size(), (960.0, 720.0));
        }
        assert_eq!(WindowKind::parse("evil"), None);
        assert_eq!(WindowKind::for_extension("DOCX"), Some(WindowKind::Doc));
        assert_eq!(WindowKind::for_extension("dotx"), Some(WindowKind::Doc));
        assert_eq!(WindowKind::for_extension("pages"), Some(WindowKind::Doc));
        assert_eq!(WindowKind::for_extension("hwpx"), Some(WindowKind::Hwp));
        assert_eq!(WindowKind::for_extension("csv"), Some(WindowKind::Sheet));
        assert_eq!(WindowKind::for_extension("ppsx"), Some(WindowKind::Slide));
        assert_eq!(WindowKind::for_extension("pdf"), Some(WindowKind::Pdf));
        assert_eq!(WindowKind::for_extension("eobase"), Some(WindowKind::Base));
        assert_eq!(
            WindowKind::for_extension("EOBOARD"),
            Some(WindowKind::Board)
        );
        assert_eq!(WindowKind::for_extension("exe"), None);
        assert_eq!(
            WindowKind::for_path(&PathBuf::from("C:/문서/보고서.HWP")),
            Some(WindowKind::Hwp)
        );
        assert_eq!(WindowKind::for_path(&PathBuf::from("no-extension")), None);
    }

    #[test]
    fn launch_urls_carry_only_kind_and_label() {
        let label = new_label(3, 0xabc);
        assert_eq!(label, "doc-3-abc");
        assert!(is_window_label(&label));
        assert!(is_window_label("main"));
        assert!(!is_window_label("doc-../x"));
        assert!(!is_window_label("other"));
        assert_eq!(
            window_url(WindowKind::Sheet, &label),
            "index.html?module=SHEET&win=doc-3-abc"
        );
    }

    #[test]
    fn a_released_path_can_be_claimed_again() {
        let mut reg = WindowRegistry::default();
        reg.register("doc-1-a", WindowKind::Doc);
        reg.register("doc-2-b", WindowKind::Doc);
        reg.claim_path("doc-1-a", "/x/a.docx".to_string()).unwrap();
        assert!(reg.release_path("doc-1-a"));
        assert_eq!(reg.find_by_path("/x/a.docx"), None);
        assert!(reg.claim_path("doc-2-b", "/x/a.docx".to_string()).is_ok());
        assert!(!reg.release_path("doc-1-a"), "nothing left to release");
        assert!(!reg.release_path("missing"));
        assert_eq!(
            reg.find_by_path("/x/a.docx"),
            Some("doc-2-b"),
            "the other window keeps its claim"
        );
    }

    #[test]
    fn titles_show_the_file_name_and_the_unsaved_mark() {
        assert_eq!(
            window_title("보고서.docx", false),
            "보고서.docx — EasyOffice"
        );
        assert_eq!(
            window_title("보고서.docx", true),
            "● 보고서.docx — EasyOffice"
        );
        assert_eq!(window_title("  ", false), "제목 없음 — EasyOffice");
    }

    #[test]
    fn the_shown_name_of_a_window_falls_back_to_untitled() {
        let mut reg = WindowRegistry::default();
        reg.register("doc-1-a", WindowKind::Doc);
        assert_eq!(
            reg.shown_name("doc-1-a"),
            "제목 없음",
            "nothing reported yet"
        );
        reg.set_state("doc-1-a", "  예산.xlsx ", true);
        assert_eq!(reg.shown_name("doc-1-a"), "예산.xlsx");
        reg.set_state("doc-1-a", "   ", true);
        assert_eq!(reg.shown_name("doc-1-a"), "제목 없음");
        assert_eq!(reg.shown_name("missing"), "제목 없음");
    }

    #[test]
    fn display_name_is_a_file_name_never_a_directory() {
        assert_eq!(
            display_name(&PathBuf::from("C:/비밀/폴더/예산.xlsx")),
            "예산.xlsx"
        );
        assert_eq!(display_name(&PathBuf::from("/")), "");
    }

    #[test]
    fn reopening_a_file_focuses_the_window_that_has_it() {
        let mut reg = WindowRegistry::default();
        reg.register("doc-1-a", WindowKind::Doc);
        reg.register("doc-2-b", WindowKind::Doc);
        let key = path_key(&PathBuf::from("C:/문서/보고서.docx"));
        assert_eq!(reg.find_by_path(&key), None);
        reg.claim_path("doc-1-a", key.clone()).unwrap();
        assert_eq!(reg.find_by_path(&key), Some("doc-1-a"));
        assert_eq!(
            reg.claim_path("doc-2-b", key.clone()),
            Err("doc-1-a".to_string())
        );
        assert!(
            reg.claim_path("doc-1-a", key.clone()).is_ok(),
            "same window may claim again"
        );
        assert!(reg.remove("doc-1-a"));
        assert_eq!(reg.find_by_path(&key), None, "closing frees the path");
        assert!(reg.claim_path("doc-2-b", key).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn path_keys_ignore_case_on_windows() {
        assert_eq!(
            path_key(&PathBuf::from("C:/Docs/A.DOCX")),
            path_key(&PathBuf::from("c:/docs/a.docx"))
        );
        assert_eq!(
            path_key(&PathBuf::from(r"\\?\C:\Docs\A.DOCX")),
            path_key(&PathBuf::from(r"C:\docs\a.docx"))
        );
    }

    #[test]
    fn windows_path_key_unifies_verbatim_separators_and_unc() {
        assert_eq!(
            normalize_windows_path_key("C:/Docs/보고서.DOCX"),
            normalize_windows_path_key(r"\\?\c:\docs\보고서.docx")
        );
        assert_eq!(
            normalize_windows_path_key(r"\\?\UNC\Server\Share\Doc.HWPX"),
            normalize_windows_path_key(r"\\server\share\doc.hwpx")
        );
    }

    #[test]
    fn saving_under_a_new_name_moves_the_path_claim() {
        let mut reg = WindowRegistry::default();
        reg.register("doc-1-a", WindowKind::Doc);
        reg.claim_path("doc-1-a", "old".into()).unwrap();
        reg.claim_path("doc-1-a", "new".into()).unwrap();
        assert_eq!(reg.find_by_path("old"), None);
        assert_eq!(reg.find_by_path("new"), Some("doc-1-a"));
    }

    fn dirty_window() -> (WindowRegistry, Instant) {
        let mut reg = WindowRegistry::default();
        reg.register("doc-1-a", WindowKind::Doc);
        reg.set_state("doc-1-a", "계획.hwpx", true);
        (reg, Instant::now())
    }

    #[test]
    fn state_reports_set_the_title_and_drive_the_close_decision() {
        let mut reg = WindowRegistry::default();
        let now = Instant::now();
        reg.register("doc-1-a", WindowKind::Doc);
        assert_eq!(
            reg.begin_close("doc-1-a", now),
            CloseAction::CloseNow,
            "clean windows close"
        );
        assert_eq!(
            reg.set_state("doc-1-a", "계획.hwpx", true).as_deref(),
            Some("● 계획.hwpx — EasyOffice")
        );
        assert!(reg.is_dirty("doc-1-a"));
        assert_eq!(reg.begin_close("doc-1-a", now), CloseAction::AskPage);
        reg.set_state("doc-1-a", "계획.hwpx", false);
        assert_eq!(
            reg.begin_close("doc-1-a", now),
            CloseAction::CloseNow,
            "saved while asked"
        );
        reg.set_state("doc-1-a", "계획.hwpx", true);
        assert_eq!(
            reg.begin_close("doc-1-a", now),
            CloseAction::AskPage,
            "a prompt that ended with the save does not linger"
        );
        assert_eq!(reg.set_state("missing", "x", false), None);
        assert_eq!(reg.begin_close("missing", now), CloseAction::CloseNow);
    }

    #[test]
    fn a_second_close_while_the_prompt_is_shown_keeps_the_window() {
        let (mut reg, now) = dirty_window();
        assert_eq!(reg.begin_close("doc-1-a", now), CloseAction::AskPage);
        reg.ack_close_prompt("doc-1-a");
        for later in [Duration::ZERO, CLOSE_ACK_TIMEOUT, CLOSE_ACK_TIMEOUT * 100] {
            assert_eq!(
                reg.begin_close("doc-1-a", now + later),
                CloseAction::KeepPrompt,
                "Cmd+W, the close button and Cmd+Q never close over a shown prompt"
            );
        }
        reg.set_state("doc-1-a", "계획.hwpx", true);
        assert_eq!(
            reg.begin_close("doc-1-a", now),
            CloseAction::KeepPrompt,
            "an unsaved report while the prompt is open leaves it alone"
        );
    }

    #[test]
    fn a_page_that_never_confirms_the_prompt_can_be_closed_after_the_timeout() {
        let (mut reg, now) = dirty_window();
        assert_eq!(reg.begin_close("doc-1-a", now), CloseAction::AskPage);
        let almost = now + CLOSE_ACK_TIMEOUT - Duration::from_millis(1);
        assert_eq!(
            reg.begin_close("doc-1-a", almost),
            CloseAction::AskPage,
            "a slow page is asked again, not closed"
        );
        assert_eq!(
            reg.begin_close("doc-1-a", now + CLOSE_ACK_TIMEOUT),
            CloseAction::CloseNow,
            "the escape hatch for a hung page"
        );
    }

    /// The PDF window opens a file up to the page's limit, and the PDF editor takes the same file
    /// as its source: one number, so no file is opened that cannot be edited and none is refused
    /// by one side that the other would take.
    #[test]
    fn the_pdf_window_and_the_pdf_editor_take_the_same_source_size() {
        assert_eq!(
            crate::pdf_edit_budget::MAX_SOURCE_BYTES as u64,
            WindowKind::Pdf.max_open_bytes()
        );
    }

    #[test]
    fn a_prompt_is_confirmed_from_the_pages_answer_until_it_ends() {
        let (mut reg, now) = dirty_window();
        assert_eq!(reg.prompt_state("doc-1-a"), PromptState::None, "not asked");
        reg.begin_close("doc-1-a", now);
        assert_eq!(reg.prompt_state("doc-1-a"), PromptState::Asked);
        reg.ack_close_prompt("doc-1-a");
        assert_eq!(reg.prompt_state("doc-1-a"), PromptState::Confirmed);
        assert_eq!(reg.prompt_state("missing"), PromptState::None);
        reg.end_close_prompt("doc-1-a");
        assert_eq!(
            reg.prompt_state("doc-1-a"),
            PromptState::None,
            "the answer ended the prompt"
        );
    }

    #[test]
    fn a_late_confirmation_still_protects_the_prompt() {
        let (mut reg, now) = dirty_window();
        reg.begin_close("doc-1-a", now);
        reg.ack_close_prompt("doc-1-a");
        assert_eq!(
            reg.begin_close("doc-1-a", now + CLOSE_ACK_TIMEOUT),
            CloseAction::KeepPrompt
        );
    }

    #[test]
    fn a_prompt_the_page_opened_first_is_protected_once_the_shell_asks_and_the_page_confirms() {
        let (mut reg, now) = dirty_window();
        // The page's own close button opened the prompt: the shell has no request, the ack is lost.
        reg.ack_close_prompt("doc-1-a");
        // The window's close button asks the shell, which asks the page; the page confirms again.
        assert_eq!(reg.begin_close("doc-1-a", now), CloseAction::AskPage);
        reg.ack_close_prompt("doc-1-a");
        for later in [Duration::ZERO, CLOSE_ACK_TIMEOUT, CLOSE_ACK_TIMEOUT * 100] {
            assert_eq!(
                reg.begin_close("doc-1-a", now + later),
                CloseAction::KeepPrompt
            );
        }
    }

    #[test]
    fn a_saved_report_that_wipes_the_prompt_is_followed_by_a_fresh_ask() {
        let (mut reg, now) = dirty_window();
        reg.begin_close("doc-1-a", now);
        reg.ack_close_prompt("doc-1-a");
        reg.set_state("doc-1-a", "계획.hwpx", false);
        reg.set_state("doc-1-a", "계획.hwpx", true);
        assert_eq!(
            reg.begin_close("doc-1-a", now),
            CloseAction::AskPage,
            "the page is asked again and confirms its open prompt again"
        );
    }

    #[test]
    fn a_confirmation_without_a_prompt_changes_nothing() {
        let (mut reg, now) = dirty_window();
        reg.ack_close_prompt("doc-1-a");
        reg.ack_close_prompt("missing");
        assert_eq!(
            reg.begin_close("doc-1-a", now),
            CloseAction::AskPage,
            "an answer nobody asked for does not pre-confirm the next prompt"
        );
    }

    #[test]
    fn ending_the_close_prompt_makes_the_next_close_ask_again() {
        let (mut reg, now) = dirty_window();
        assert_eq!(reg.begin_close("doc-1-a", now), CloseAction::AskPage);
        reg.ack_close_prompt("doc-1-a");
        // The user cancelled: the next close asks again instead of keeping a prompt that is gone,
        // and instead of closing at once.
        reg.end_close_prompt("doc-1-a");
        assert_eq!(reg.begin_close("doc-1-a", now), CloseAction::AskPage);
        reg.end_close_prompt("doc-1-a");
        assert_eq!(
            reg.begin_close("doc-1-a", now + CLOSE_ACK_TIMEOUT),
            CloseAction::AskPage,
            "an unconfirmed old prompt does not carry its age into the new one"
        );
        reg.end_close_prompt("missing");
    }

    #[test]
    fn unsaved_changes_in_any_window_are_reported_until_saved_or_closed() {
        let mut reg = WindowRegistry::default();
        reg.register(PRIMARY_LABEL, WindowKind::Start);
        reg.register("doc-1-a", WindowKind::Doc);
        reg.register("doc-2-b", WindowKind::Hwp);
        assert!(!reg.has_unsaved());
        reg.set_state("doc-1-a", "계획.docx", true);
        assert!(reg.has_unsaved());
        reg.set_state("doc-2-b", "표.hwpx", true);
        reg.set_state("doc-1-a", "계획.docx", false);
        assert!(reg.has_unsaved(), "the other window is still dirty");
        assert!(reg.remove("doc-2-b"));
        assert!(!reg.has_unsaved());
    }

    #[test]
    fn registry_counts_document_windows_separately_from_the_start_window() {
        let mut reg = WindowRegistry::default();
        reg.register(PRIMARY_LABEL, WindowKind::Start);
        assert_eq!((reg.len(), reg.document_window_count()), (1, 0));
        reg.register("doc-1-a", WindowKind::Pdf);
        assert_eq!((reg.len(), reg.document_window_count()), (2, 1));
        assert_eq!(reg.kind("doc-1-a"), Some(WindowKind::Pdf));
    }

    #[test]
    fn only_empty_start_windows_are_listed_for_cleanup() {
        let mut registry = WindowRegistry::default();
        registry.register("main", WindowKind::Start);
        registry.register("doc-1", WindowKind::Doc);
        registry.register("doc-2", WindowKind::Start);
        assert!(registry.claim_path("doc-2", "k".into()).is_ok());
        registry.register("doc-3", WindowKind::Start);
        registry.set_state("doc-3", "x", true);
        assert_eq!(registry.empty_start_labels(), vec!["main".to_string()]);
    }

    #[test]
    fn pending_open_is_keyed_by_window_and_taken_once() {
        let mut queue = PendingOpenQueue::default();
        queue.push(
            "doc-1-a",
            PendingOpen {
                name: "a.docx".into(),
                bytes: vec![1, 2, 3],
            },
        );
        queue.push(
            "doc-2-b",
            PendingOpen {
                name: "b.hwp".into(),
                bytes: vec![9],
            },
        );
        assert_eq!(queue.take("doc-3-c"), None, "other windows get nothing");
        let first = queue.take("doc-1-a").unwrap();
        assert_eq!(
            (first.name.as_str(), first.bytes.as_slice()),
            ("a.docx", &[1u8, 2, 3][..])
        );
        assert_eq!(
            queue.take("doc-1-a"),
            None,
            "an entry is taken exactly once"
        );
        queue.discard("doc-2-b");
        assert_eq!(queue.len(), 0);
    }

    #[test]
    fn the_page_only_ever_receives_a_name_and_bytes() {
        let secret_dir = "C:/비밀 폴더/하위";
        let path = PathBuf::from(format!("{secret_dir}/계약서.pdf"));
        let open = PendingOpen {
            name: display_name(&path),
            bytes: b"%PDF-1.7".to_vec(),
        };
        let view = PendingOpenView::from_pending(&open);
        let json = serde_json::to_string(&view).unwrap();
        assert_eq!(json, r#"{"name":"계약서.pdf","base64":"JVBERi0xLjc="}"#);
        assert!(
            !json.contains("비밀") && !json.contains("C:"),
            "no directory or drive leaks: {json}"
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["base64", "name"]);
    }
}
