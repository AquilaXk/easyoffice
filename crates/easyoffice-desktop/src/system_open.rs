//! Clean-room cross-platform OS launcher for validated URLs and exported local files.
//!
//! Replaces the `open` crate (and its transitive `is-docker`/`is-wsl` crates) with direct OS
//! primitives: `/usr/bin/open` on macOS, Win32 `ShellExecuteW` on Windows (zero `cmd.exe` shell
//! expansion), and `xdg-open` (falling back to `gio open`) on Linux/Unix.

use std::ffi::OsStr;
use std::io;

#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

fn validate_target(target: &OsStr) -> io::Result<()> {
    if target.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "open target must not be empty",
        ));
    }
    #[cfg(unix)]
    if target.as_bytes().contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "open target must not contain NUL bytes",
        ));
    }
    #[cfg(windows)]
    if target.encode_wide().any(|unit| unit == 0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "open target must not contain NUL units",
        ));
    }
    Ok(())
}

/// Opens a validated URL (`http`/`https`/`mailto`) or local file path in the OS default handler.
pub fn open_target(target: impl AsRef<OsStr>) -> io::Result<()> {
    let target = target.as_ref();
    validate_target(target)?;
    open_platform(target)
}

#[cfg(target_os = "macos")]
fn open_platform(target: &OsStr) -> io::Result<()> {
    let status = Command::new("/usr/bin/open")
        .arg("--")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "/usr/bin/open exited with status {status}"
        )))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_platform(target: &OsStr) -> io::Result<()> {
    let run = |program: &str, prefix: &[&str]| -> io::Result<std::process::ExitStatus> {
        let mut cmd = Command::new(program);
        cmd.args(prefix)
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
    };
    let status = match run("xdg-open", &[]) {
        Ok(status) => status,
        Err(err) if err.kind() == io::ErrorKind::NotFound => run("gio", &["open", "--"])?,
        Err(err) => return Err(err),
    };
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "system opener exited with status {status}"
        )))
    }
}

#[cfg(windows)]
struct ComGuard(bool);

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: `self.0` is true only when `CoInitializeEx` returned `S_OK` or `S_FALSE` on
            // this thread, so pairing with `CoUninitialize` balances the per-thread COM count.
            unsafe {
                windows_sys::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(windows)]
fn open_platform(target: &OsStr) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{S_FALSE, S_OK};
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // SAFETY: null reserved pointer and STA + disable-OLE1DDE flags are valid per `CoInitializeEx`
    // docs; `ComGuard` uninitializes COM only when initialization succeeded (`S_OK` or `S_FALSE`).
    let hr = unsafe {
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    let _com_guard = ComGuard(hr == S_OK || hr == S_FALSE);

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let wide_target: Vec<u16> = target.encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `verb` and `wide_target` are valid NUL-terminated UTF-16 buffers that outlive the
    // Win32 call; null hwnd, parameters, and working directory are valid per ShellExecuteW docs.
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide_target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if rc > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "ShellExecuteW failed with code {rc}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_nul_targets_are_rejected_before_spawning() {
        assert_eq!(
            open_target("").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            open_target("https://example.com/\0bad").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
