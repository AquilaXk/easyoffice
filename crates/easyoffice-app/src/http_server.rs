use easyoffice_formats::{EasyOfficeError, StrictJsonValue};
use std::borrow::Cow;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::hwp_bundle;
use crate::webui_assets;
use crate::EasyOfficeIpcRouter;

const SERVE_DEV_ONLY_NOTICE: &str = "NOTICE: --serve is a developer/testing mode only, not for end users; install the EasyOffice desktop app instead.\n안내: --serve는 개발·테스트 전용 모드이며 일반 사용자용이 아닙니다. 설치형 EasyOffice 앱을 사용하세요.";

/// Body ceiling for static routes and the request-header block.
pub const MAX_HTTP_BODY_BYTES: usize = 1_048_576;
/// Body ceiling for `POST /api/ipc`: the WebUI sends whole workbooks on recalculation
/// (20,000 numbers + 4,000 formulas is about 1.4 MB), so IPC gets a bounded 16 MiB budget.
pub const MAX_IPC_HTTP_BODY_BYTES: usize = 16 * 1_048_576;
pub const MAX_CONCURRENT_HTTP_THREADS: usize = 32;
pub const MAX_CONNECTION_DURATION: Duration = Duration::from_secs(3);
const MAX_KEEP_ALIVE_REQUESTS: usize = 128;
const KEEP_ALIVE_IDLE_TIMEOUT: Duration = Duration::from_millis(1100);
const HEADER_READ_STACK_BYTES: usize = 4096;
const SMALL_RESPONSE_COALESCE_BYTES: usize = 64 * 1024;

pub type IpcDispatchFn =
    dyn Fn(&str, &str) -> Result<String, EasyOfficeError> + Send + Sync + 'static;

pub struct ConnectionSlotGuard {
    active: Arc<AtomicUsize>,
}

impl ConnectionSlotGuard {
    pub fn try_acquire(active: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        let mut current = active.load(Ordering::Acquire);
        loop {
            if current >= max {
                return None;
            }
            match active.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(Self {
                        active: Arc::clone(active),
                    });
                }
                Err(observed) => current = observed,
            }
        }
    }
}

impl Drop for ConnectionSlotGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::Release);
    }
}

pub fn parse_ipc_http_body(body: &str) -> Result<(String, String), EasyOfficeError> {
    let trimmed = body.strip_prefix('\u{FEFF}').unwrap_or(body).trim();
    if trimmed.starts_with('{') {
        let root = StrictJsonValue::parse(trimmed)?;
        let entries = root.as_object().ok_or_else(|| {
            EasyOfficeError::InvalidArgument(
                "IPC HTTP 요청 본문은 JSON 객체여야 합니다.".to_string(),
            )
        })?;
        let cmd = StrictJsonValue::get_str(entries, "command")
            .ok_or_else(|| {
                EasyOfficeError::InvalidArgument(
                    "IPC JSON 요청에 문자열 'command' 필드가 필요합니다.".to_string(),
                )
            })?
            .to_string();
        let payload = match StrictJsonValue::get_field(entries, "payload") {
            Some(v) => v.to_scalar_string().unwrap_or_else(|| v.to_json_string()),
            None => String::new(),
        };
        Ok((cmd, payload))
    } else if let Some((c, p)) = trimmed.split_once('|') {
        Ok((c.trim().to_string(), p.to_string()))
    } else {
        Ok((trimmed.to_string(), String::new()))
    }
}

#[inline]
fn is_loopback_name(name: &str) -> bool {
    name == "127.0.0.1" || name == "[::1]" || name.eq_ignore_ascii_case("localhost")
}

pub fn is_allowed_host(host: &str, port: u16) -> bool {
    let h = host.trim();
    if is_loopback_name(h) {
        return true;
    }
    if let Some((name, port_str)) = h.rsplit_once(':') {
        is_loopback_name(name) && port_str.parse::<u16>() == Ok(port)
    } else {
        false
    }
}

pub fn is_allowed_origin(origin: &str, port: u16) -> bool {
    let o = origin.trim().trim_end_matches('/');
    if o.len() <= 7 || !o[..7].eq_ignore_ascii_case("http://") {
        return false;
    }
    let authority = &o[7..];
    if let Some((name, port_str)) = authority.rsplit_once(':') {
        is_loopback_name(name) && port_str.parse::<u16>() == Ok(port)
    } else {
        false
    }
}

/// CSP of the main page and every API/error response. A same-origin <iframe> is already allowed by
/// the `default-src` fallback (`frame-src` -> `child-src` -> `default-src`), so the editor frame
/// needs no relaxation here; only `/hwp-studio/*` gets its own policy (`hwp_bundle::STUDIO_CSP`).
/// The equation page (`/math-editor.html`, PD-405) has a policy of its own too, for the same reason: see
/// `hwp_bundle::MATH_EDITOR_CSP`. This one has no inline style and no inline script.
const MAIN_CSP: &str =
    "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; base-uri 'none'; object-src 'none'; frame-ancestors 'none'";

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    write_http_bytes_mode(
        stream,
        status,
        content_type,
        MAIN_CSP,
        "",
        body.as_bytes(),
        false,
    );
}

fn write_http_bytes(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    csp: &str,
    extra_headers: &str,
    body: &[u8],
) {
    write_http_bytes_mode(
        stream,
        status,
        content_type,
        csp,
        extra_headers,
        body,
        false,
    );
}

fn write_http_bytes_mode(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    csp: &str,
    extra_headers: &str,
    body: &[u8],
    keep_alive: bool,
) -> bool {
    let x_frame_options = if csp.contains("frame-ancestors 'none'") {
        "X-Frame-Options: DENY\r\n"
    } else {
        "X-Frame-Options: SAMEORIGIN\r\n"
    };
    let conn_header = if keep_alive {
        "Connection: keep-alive\r\nKeep-Alive: timeout=1, max=128\r\n"
    } else {
        "Connection: close\r\n"
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nContent-Security-Policy: {csp}\r\n{x_frame_options}X-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\n{extra_headers}{conn_header}\r\n",
        body.len()
    );
    let wrote_ok = if body.len() <= SMALL_RESPONSE_COALESCE_BYTES {
        let mut combined = Vec::with_capacity(head.len() + body.len());
        combined.extend_from_slice(head.as_bytes());
        combined.extend_from_slice(body);
        stream.write_all(&combined).is_ok()
    } else {
        stream.write_all(head.as_bytes()).is_ok() && stream.write_all(body).is_ok()
    };
    let flushed_ok = wrote_ok && stream.flush().is_ok();
    if !keep_alive || !flushed_ok {
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_nonblocking(true);
        let mut drain = [0u8; 1024];
        while let Ok(n) = stream.read(&mut drain) {
            if n == 0 {
                break;
            }
        }
        return false;
    }
    true
}

fn write_http_413(stream: &mut TcpStream) {
    write_http_response(
        stream,
        "413 Payload Too Large",
        "application/json; charset=utf-8",
        "{\"status\":\"payload_too_large\",\"message\":\"HTTP 본문 크기가 허용 한도(IPC 16MiB, 기타 1MiB)를 초과했습니다.\"}",
    );
}

fn write_http_400_framing(stream: &mut TcpStream) {
    write_http_response(
        stream,
        "400 Bad Request",
        "application/json; charset=utf-8",
        "{\"status\":\"bad_request\",\"message\":\"요청 헤더가 올바르지 않습니다.\"}",
    );
}

fn apply_remaining_read_timeout(stream: &TcpStream, deadline: Instant, max_step: Duration) -> bool {
    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
        return false;
    };
    if remaining.is_zero() {
        return false;
    }
    let step_timeout = remaining.min(max_step);
    stream.set_read_timeout(Some(step_timeout)).is_ok()
}

/// CSP of the editor document. It names the origin the page was opened from instead of `'self'`:
/// the editor frame has an opaque origin and WebKit does not match `'self'` there, so it would
/// block the frame's scripts before any request (see `hwp_bundle::studio_csp_for_origin`). The
/// origin comes from the `Host` header, which `forbidden_header_message` already limited to
/// loopback names; without a usable one the page is taken to be at `127.0.0.1`.
fn studio_csp_for_host(host: Option<&str>, port: u16) -> String {
    hwp_bundle::studio_csp_for_origin(&origin_of_host(host, port))
        .unwrap_or_else(|| hwp_bundle::STUDIO_CSP.to_string())
}

/// CSP of the equation page (`hwp_bundle::MATH_EDITOR_CSP`) for the origin it was opened from.
fn math_editor_csp_for_host(host: Option<&str>, port: u16) -> String {
    hwp_bundle::math_editor_csp_for_origin(&origin_of_host(host, port))
        .unwrap_or_else(|| hwp_bundle::MATH_EDITOR_CSP.to_string())
}

/// The origin a page was opened from, taken from the `Host` header when it is a loopback name with this server's port.
fn origin_of_host(host: Option<&str>, port: u16) -> String {
    host.map(str::trim)
        .filter(|host| is_allowed_host(host, port) && host.ends_with(&format!(":{port}")))
        .map_or_else(
            || format!("http://127.0.0.1:{port}"),
            |host| format!("http://{host}"),
        )
}

/// Serves one file of the hwp-studio bundle (binary body, exact MIME type, iframe CSP). Anything
/// that is not a plain file path inside the bundle, or a bundle that is not present, is a 404.
fn write_bundle_file(
    stream: &mut TcpStream,
    request_path: &str,
    csp: &str,
    keep_alive: bool,
) -> bool {
    let path_only = request_path.split(['?', '#']).next().unwrap_or("");
    let file =
        hwp_bundle::sanitize_relative_path(path_only).and_then(|rel| hwp_bundle::lookup(&rel));
    match file {
        Some(file) => write_http_bytes_mode(
            stream,
            "200 OK",
            file.content_type,
            csp,
            hwp_bundle::STUDIO_CORS_HEADER,
            &file.bytes,
            keep_alive,
        ),
        None => {
            write_http_bytes(
                stream,
                "404 Not Found",
                "application/json; charset=utf-8",
                csp,
                hwp_bundle::STUDIO_CORS_HEADER,
                b"{\"status\":\"not_found\"}",
            );
            false
        }
    }
}

/// Why reading a request stopped early.
enum ReadStop {
    /// Connection closed, timed out or failed: drop silently.
    Drop,
    /// Request exceeded the size budget: answer 413.
    TooLarge,
}

const READ_CHUNK_BYTES: usize = 64 * 1024;
const HEADER_TERMINATOR: &[u8; 4] = b"\r\n\r\n";

/// The header length when `buf` holds the terminator; the first `before` bytes were searched already
/// (a terminator may begin up to three bytes before the new data), so a byte-at-a-time client costs one scan step per byte.
fn header_end_after(buf: &[u8], before: usize) -> Option<usize> {
    let from = before.saturating_sub(HEADER_TERMINATOR.len() - 1);
    buf[from..]
        .windows(HEADER_TERMINATOR.len())
        .position(|w| w == HEADER_TERMINATOR)
        .map(|pos| from + pos + HEADER_TERMINATOR.len())
}

/// Reads from `stream` until the header terminator arrives; returns the header length.
fn read_until_headers(
    stream: &mut TcpStream,
    deadline: Instant,
    max_step: Duration,
    buf: &mut Vec<u8>,
    chunk: &mut [u8],
) -> Result<usize, ReadStop> {
    loop {
        if !apply_remaining_read_timeout(stream, deadline, max_step) {
            return Err(ReadStop::Drop);
        }
        let n = match stream.read(chunk) {
            Ok(0) | Err(_) => return Err(ReadStop::Drop),
            Ok(n) => n,
        };
        let before = buf.len();
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = header_end_after(buf, before) {
            return Ok(end);
        }
        if buf.len() > MAX_HTTP_BODY_BYTES {
            return Err(ReadStop::TooLarge);
        }
    }
}

/// Reads the body until `header_end + content_length` bytes are buffered.
fn read_request_body(
    stream: &mut TcpStream,
    deadline: Instant,
    buf: &mut Vec<u8>,
    (header_end, content_length, body_limit): (usize, usize, usize),
) -> Result<(), ReadStop> {
    if buf.len() >= header_end + content_length {
        return Ok(());
    }
    // Grow toward the declared length as bytes arrive; never pre-commit the full IPC budget
    // for a client that has only sent headers.
    buf.reserve(
        (header_end + content_length)
            .saturating_sub(buf.len())
            .min(MAX_HTTP_BODY_BYTES),
    );
    let mut chunk = vec![0u8; READ_CHUNK_BYTES.min(content_length.max(HEADER_READ_STACK_BYTES))];
    while buf.len() < header_end + content_length {
        if !apply_remaining_read_timeout(stream, deadline, Duration::from_millis(1500)) {
            return Err(ReadStop::Drop);
        }
        let n = match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(ReadStop::Drop),
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > header_end + body_limit {
            return Err(ReadStop::TooLarge);
        }
    }
    Ok(())
}

fn finish_read_stop(stream: &mut TcpStream, stop: ReadStop) {
    if matches!(stop, ReadStop::TooLarge) {
        write_http_413(stream);
    }
}

/// Request headers that influence routing and limits.
#[derive(Default)]
struct RequestHeaders {
    content_length: usize,
    host: Option<String>,
    origin: Option<String>,
    /// The page's IPC client sent [`IPC_REQUEST_HEADER`].
    ipc_marker: bool,
    /// Client requested `Connection: close`.
    wants_close: bool,
}

/// Why the header block was refused.
enum HeaderError {
    /// `Content-Length` above the body limit: 413.
    TooLarge,
    /// A bad or repeated `Content-Length`, a `Transfer-Encoding`, or a repeated `Host` or `Origin`
    /// (RFC 9112 3.2, 6.3): 400.
    BadFraming,
}

/// Header of a `POST /api/ipc` request that only the page's own IPC client sends. A script on
/// another origin cannot add a custom header without a CORS preflight, which this server never
/// answers, so a request without it (an Origin-less one from a plain HTTP client included) is
/// refused.
const IPC_REQUEST_HEADER: &str = "x-easyoffice-ipc";

/// Parses the header lines. A repeated `Content-Length`, `Host` or `Origin` is refused even when the
/// values agree: the one to trust would be a guess. So is any `Transfer-Encoding`.
fn parse_request_headers<'a>(
    lines: impl Iterator<Item = &'a str>,
    body_limit: usize,
) -> Result<RequestHeaders, HeaderError> {
    let mut headers = RequestHeaders::default();
    let mut length_seen = false;
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let value = v.trim();
        if key.eq_ignore_ascii_case("content-length") {
            if length_seen || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HeaderError::BadFraming);
            }
            length_seen = true;
            headers.content_length = value
                .parse::<usize>()
                .ok()
                .filter(|&len| len <= body_limit)
                .ok_or(HeaderError::TooLarge)?;
        } else if key.eq_ignore_ascii_case("transfer-encoding") {
            // Only a body with a `Content-Length` is read; another framing is refused.
            return Err(HeaderError::BadFraming);
        } else if key.eq_ignore_ascii_case("host") {
            // The checks look at one value: with two, the one in use may be the unchecked one.
            if headers.host.replace(value.to_string()).is_some() {
                return Err(HeaderError::BadFraming);
            }
        } else if key.eq_ignore_ascii_case("origin") {
            if headers.origin.replace(value.to_string()).is_some() {
                return Err(HeaderError::BadFraming);
            }
        } else if key.eq_ignore_ascii_case(IPC_REQUEST_HEADER) {
            headers.ipc_marker = value == "1";
        } else if key.eq_ignore_ascii_case("connection")
            && value
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("close"))
        {
            headers.wants_close = true;
        }
    }
    Ok(headers)
}

/// Rejection message for a disallowed `Host` (any method) or `Origin` (POST only) header, or an IPC
/// request that lacks the page's marker header.
fn forbidden_header_message(
    headers: &RequestHeaders,
    method: &str,
    path: &str,
    port: u16,
) -> Option<&'static str> {
    if headers
        .host
        .as_deref()
        .is_none_or(|host| !is_allowed_host(host, port))
    {
        return Some("{\"status\":\"forbidden\",\"message\":\"허용되지 않은 Host 헤더입니다.\"}");
    }
    let bad_origin = method == "POST"
        && headers
            .origin
            .as_deref()
            .is_some_and(|origin| !is_allowed_origin(origin, port));
    if bad_origin {
        return Some("{\"status\":\"forbidden\",\"message\":\"허용되지 않은 Origin 헤더입니다.\"}");
    }
    (method == "POST" && is_ipc_path(path) && !headers.ipc_marker)
        .then_some("{\"status\":\"forbidden\",\"message\":\"IPC 요청 헤더가 없습니다.\"}")
}

/// Whether `path` addresses the IPC endpoint (launch parameters after `?` do not matter).
fn is_ipc_path(path: &str) -> bool {
    path.split('?').next() == Some("/api/ipc")
}

fn handle_http_connection(
    stream: &mut TcpStream,
    port: u16,
    ipc_handler: &IpcDispatchFn,
    stop: &AtomicBool,
) {
    let deadline = Instant::now() + MAX_CONNECTION_DURATION;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

    let mut buf = Vec::with_capacity(2048);
    let mut header_chunk = [0u8; HEADER_READ_STACK_BYTES];

    for req_index in 0..MAX_KEEP_ALIVE_REQUESTS {
        if stop.load(Ordering::Acquire) {
            break;
        }
        buf.clear();
        let header_step_timeout = if req_index == 0 {
            Duration::from_millis(1500)
        } else {
            KEEP_ALIVE_IDLE_TIMEOUT
        };
        let header_end = match read_until_headers(
            stream,
            deadline,
            header_step_timeout,
            &mut buf,
            &mut header_chunk,
        ) {
            Ok(end) => end,
            Err(stop_reason) => return finish_read_stop(stream, stop_reason),
        };

        let header_str = String::from_utf8_lossy(&buf[..header_end]).into_owned();
        let mut lines = header_str.lines();
        let Some(req_line) = lines.next() else {
            return;
        };
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("GET");
        let path = parts.next().unwrap_or("/");
        let version = parts.next().unwrap_or("HTTP/1.0");
        let body_limit = if method == "POST" && is_ipc_path(path) {
            MAX_IPC_HTTP_BODY_BYTES
        } else {
            MAX_HTTP_BODY_BYTES
        };

        let headers = match parse_request_headers(lines, body_limit) {
            Ok(headers) => headers,
            Err(HeaderError::TooLarge) => return write_http_413(stream),
            Err(HeaderError::BadFraming) => return write_http_400_framing(stream),
        };
        if let Some(message) = forbidden_header_message(&headers, method, path, port) {
            return write_http_response(
                stream,
                "403 Forbidden",
                "application/json; charset=utf-8",
                message,
            );
        }
        let content_length = headers.content_length;
        if let Err(stop_reason) = read_request_body(
            stream,
            deadline,
            &mut buf,
            (header_end, content_length, body_limit),
        ) {
            return finish_read_stop(stream, stop_reason);
        }

        // Only reuse the socket for clean, non-pipelined HTTP/1.1 static GETs while enough
        // connection lifetime remains to honor the advertised `Keep-Alive: timeout=1` window.
        let allow_keep_alive = version == "HTTP/1.1"
            && method == "GET"
            && content_length == 0
            && buf.len() == header_end
            && !headers.wants_close
            && req_index + 1 < MAX_KEEP_ALIVE_REQUESTS
            && deadline.saturating_duration_since(Instant::now()) > KEEP_ALIVE_IDLE_TIMEOUT
            && !stop.load(Ordering::Acquire);

        let body_slice = &buf[header_end..header_end + content_length];

        if method == "GET" && path.starts_with(hwp_bundle::BUNDLE_URL_PREFIX) {
            let kept = write_bundle_file(
                stream,
                path,
                &studio_csp_for_host(headers.host.as_deref(), port),
                allow_keep_alive,
            );
            if kept {
                continue;
            }
            return;
        }

        // Document windows are addressed with launch parameters (`/?module=DOC&win=...`); routing ignores them.
        let route = path.split('?').next().unwrap_or("/");
        if method == "GET" {
            if let Some((ct, bytes)) = webui_assets::static_binary_asset(route) {
                let extra = if hwp_bundle::is_math_font_request_path(route) {
                    hwp_bundle::STUDIO_CORS_HEADER
                } else {
                    ""
                };
                if write_http_bytes_mode(
                    stream,
                    "200 OK",
                    ct,
                    MAIN_CSP,
                    extra,
                    bytes,
                    allow_keep_alive,
                ) {
                    continue;
                }
                return;
            }
        }
        let static_hit = if method == "GET" {
            webui_assets::static_asset(route)
        } else {
            None
        };
        let (status, content_type, response_body) = match (method, route) {
            ("GET", _) if static_hit.is_some() => {
                let (ct, body) = static_hit.unwrap_or(("text/plain; charset=utf-8", ""));
                ("200 OK", ct, Cow::Borrowed(body))
            }
            ("POST", "/api/ipc") => {
                let dispatched = std::str::from_utf8(body_slice)
                    .map_err(|_| {
                        EasyOfficeError::InvalidArgument(
                            "HTTP 본문이 유효한 UTF-8 문자열이 아닙니다.".to_string(),
                        )
                    })
                    .and_then(parse_ipc_http_body)
                    .and_then(|(cmd, payload)| ipc_handler(&cmd, &payload));
                match dispatched {
                    Ok(json) => (
                        "200 OK",
                        "application/json; charset=utf-8",
                        Cow::Owned(json),
                    ),
                    Err(err) => {
                        let escaped = EasyOfficeIpcRouter::escape_json_str(&err.to_string());
                        (
                            "400 Bad Request",
                            "application/json; charset=utf-8",
                            Cow::Owned(format!(
                                "{{\"status\":\"error\",\"error\":\"{escaped}\",\"message\":\"{escaped}\"}}"
                            )),
                        )
                    }
                }
            }
            _ => (
                "404 Not Found",
                "application/json; charset=utf-8",
                Cow::Borrowed("{\"status\":\"not_found\"}"),
            ),
        };

        let keep_static = allow_keep_alive && status == "200 OK";
        let kept = if route == hwp_bundle::MATH_EDITOR_ROUTE && status == "200 OK" {
            let csp = math_editor_csp_for_host(headers.host.as_deref(), port);
            write_http_bytes_mode(
                stream,
                status,
                content_type,
                &csp,
                "",
                response_body.as_bytes(),
                keep_static,
            )
        } else {
            write_http_bytes_mode(
                stream,
                status,
                content_type,
                MAIN_CSP,
                "",
                response_body.as_bytes(),
                keep_static,
            )
        };
        if !kept {
            return;
        }
    }
}

pub fn serve_http_on_listener(listener: TcpListener, stop: Arc<AtomicBool>) {
    serve_http_on_listener_with_handler(listener, stop, Arc::new(EasyOfficeIpcRouter::dispatch));
}

pub fn serve_http_on_listener_with_handler(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    ipc_handler: Arc<IpcDispatchFn>,
) {
    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(8787);
    let _ = listener.set_nonblocking(true);
    let active_threads = Arc::new(AtomicUsize::new(0));
    let mut workers: Vec<thread::JoinHandle<()>> = Vec::new();
    let mut idle_sleep_ms: u64 = 1;

    while !stop.load(Ordering::Acquire) {
        let mut idx = 0usize;
        while idx < workers.len() {
            if workers[idx].is_finished() {
                let _ = workers.swap_remove(idx).join();
            } else {
                idx += 1;
            }
        }

        match listener.accept() {
            Ok((mut stream, _)) => {
                idle_sleep_ms = 1;
                // BSD/macOS sockets inherit O_NONBLOCK from the listener; restore blocking mode so timeouts apply.
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                if let Some(slot_guard) =
                    ConnectionSlotGuard::try_acquire(&active_threads, MAX_CONCURRENT_HTTP_THREADS)
                {
                    let handler = Arc::clone(&ipc_handler);
                    let worker_stop = Arc::clone(&stop);
                    workers.push(thread::spawn(move || {
                        let _guard = slot_guard;
                        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            handle_http_connection(&mut stream, bound_port, &*handler, &worker_stop);
                        }));
                        if outcome.is_err() {
                            let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                            write_http_response(
                                &mut stream,
                                "500 Internal Server Error",
                                "application/json; charset=utf-8",
                                "{\"status\":\"internal_error\",\"message\":\"내부 요청 처리 중 오류가 발생했습니다.\"}",
                            );
                        }
                    }));
                } else {
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                    write_http_response(
                        &mut stream,
                        "503 Service Unavailable",
                        "application/json; charset=utf-8",
                        "{\"status\":\"service_unavailable\",\"message\":\"동시 요청 한도를 초과했습니다.\"}",
                    );
                }
            }
            Err(ref err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(idle_sleep_ms));
                idle_sleep_ms = (idle_sleep_ms * 2).min(15);
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(15));
            }
        }
    }

    for worker in workers {
        let _ = worker.join();
    }
}

/// Binds the loopback listener. A user-specified port (`allow_fallback == false`)
/// is bound exactly or the error is returned; only the default port may move to
/// 8788..=8800 and finally an ephemeral port.
pub(crate) fn bind_with_fallback(
    preferred_port: u16,
    allow_fallback: bool,
) -> std::io::Result<TcpListener> {
    let first = TcpListener::bind(format!("127.0.0.1:{preferred_port}"));
    if first.is_ok() || !allow_fallback {
        return first;
    }
    for candidate in 8788..=8800 {
        if let Ok(listener) = TcpListener::bind(format!("127.0.0.1:{candidate}")) {
            return Ok(listener);
        }
    }
    TcpListener::bind("127.0.0.1:0")
}

fn try_open_desktop_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

pub fn serve_webui(port: crate::cli_args::ServePort, open_browser: bool) -> ExitCode {
    let preferred_port = port.port();
    let listener = match bind_with_fallback(preferred_port, port.allows_fallback()) {
        Ok(l) => l,
        Err(err) if !port.allows_fallback() => {
            eprintln!(
                "error: port {preferred_port} on 127.0.0.1 is unavailable ({err}). \
                 Choose another port with --serve <PORT>, or use --serve without a port \
                 to try the default {} with automatic fallback.",
                crate::cli_args::DEFAULT_SERVE_PORT
            );
            return ExitCode::FAILURE;
        }
        Err(err) => {
            eprintln!("Failed to bind 127.0.0.1:{preferred_port}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let bound_port = listener
        .local_addr()
        .map(|a| a.port())
        .unwrap_or(preferred_port);
    let url = format!("http://127.0.0.1:{bound_port}");
    println!("EasyOffice WebUI Server listening on {url}");
    println!("{SERVE_DEV_ONLY_NOTICE}");
    if open_browser {
        try_open_desktop_browser(&url);
    }
    serve_http_on_listener(listener, Arc::new(AtomicBool::new(false)));
    ExitCode::SUCCESS
}

#[cfg(test)]
#[path = "http_server_tests.rs"]
mod tests;
