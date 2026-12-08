//! 루프백(127.0.0.1 / [::1]) 모델 서버용 HTTP/1.1 직접 소켓 전송 및 청크·취소 처리기.
//!
//! 루프백 모델 서버용 HTTP/1.1 전송. 응답 헤더·본문 크기 상한, 리다이렉트 거부, 청크 상한 해석을 한다.
//! 요청이 연 소켓은 `CancelHandle`에 등록해 취소 때 끊는다.

use easyoffice_formats::EasyOfficeError;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use super::cancel::CANCELLED_MESSAGE;
use super::types::{ChunkSink, CopilotLlmRequest, HttpMethod, MAX_LLM_RESPONSE_BYTES};

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_CHUNK_LINE_BYTES: usize = 4 * 1024;
const LOCAL_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const LOCAL_IO_TIMEOUT: Duration = Duration::from_secs(90);
/// 읽기가 이 간격마다 깨어나 취소 여부를 본다. Windows에서는 다른 스레드의 `shutdown`이 막힌 `recv`를
/// 늘 깨우지는 않아서 소켓 닫기에만 기댈 수 없다.
pub const CANCEL_POLL: Duration = Duration::from_millis(200);
/// 스트림은 읽기 사이에 이만큼 조용하면 끊긴 것으로 본다(모델이 첫 글자를 내기까지의 시간도 여기에 든다).
pub const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// 조각이 끊기지 않고 와도 스트림 전체가 이 시간을 넘으면 끝낸다. 출력 상한(8,192 토큰)을 느린 로컬 모델이 채우는 시간을 넉넉히 덮는다.
pub const STREAM_TOTAL_LIMIT: Duration = Duration::from_secs(600);
pub const STREAM_DEADLINE_MESSAGE: &str = "모델 응답이 허용 시간(10분)을 넘었습니다.";

/// 이미 연결된 스트림 위 HTTP/1.1 교환의 실행 옵션.
#[derive(Clone, Copy)]
pub struct StreamIoConfig<'a> {
    pub user_agent: Option<&'a str>,
    pub idle_limit: Duration,
    pub total_limit: Duration,
    /// `true`면 `WouldBlock`/`TimedOut` 시 `idle_limit` 이내에서 재시도한다(평문 TCP 취소 폴링).
    /// `false`면 소켓 읽기 타임아웃을 즉시 유휴 시간 초과로 처리한다(TLS 레코드 보호).
    pub retry_on_timeout: bool,
}

impl<'a> StreamIoConfig<'a> {
    pub fn for_request(
        req: &CopilotLlmRequest,
        user_agent: Option<&'a str>,
        retry_on_timeout: bool,
    ) -> Self {
        Self {
            user_agent,
            idle_limit: if req.stream {
                STREAM_IDLE_TIMEOUT
            } else {
                LOCAL_IO_TIMEOUT
            },
            total_limit: if req.stream {
                STREAM_TOTAL_LIMIT
            } else {
                LOCAL_IO_TIMEOUT
            },
            retry_on_timeout,
        }
    }
}

fn format_host_header(host: &str, port: u16, is_https: bool) -> String {
    let bare = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let is_default_port = (is_https && port == 443) || (!is_https && port == 80);
    if is_default_port {
        bare
    } else {
        format!("{bare}:{port}")
    }
}

/// 루프백 HTTP 요청을 보내고 본문을 돌려준다. 취소되면 소켓이 닫히고 `CANCELLED_MESSAGE`로 끝난다.
pub fn send_local_http(req: &CopilotLlmRequest) -> Result<String, EasyOfficeError> {
    send_local_http_streaming(req, None)
}

/// 읽기를 멈추라는 신호를 받아 끝낸 전송의 오류 문구. 호출한 쪽이 멈춘 이유를 알고 있다.
pub const STREAM_STOPPED_MESSAGE: &str = "모델 응답 스트림 읽기를 멈췄습니다.";

/// `send_local_http`와 같고, `sink`가 있으면 성공(2xx) 응답의 본문(청크 해석을 마친 바이트)을 오는 대로 넘긴다.
/// `sink`가 `false`를 돌려주면 읽기를 멈추고 `STREAM_STOPPED_MESSAGE`로 끝난다. 끝나면 전체 본문도 돌려주고 상한(512 KiB)은 그대로다.
pub fn send_local_http_streaming(
    req: &CopilotLlmRequest,
    sink: Option<&mut ChunkSink<'_>>,
) -> Result<String, EasyOfficeError> {
    req.cancel
        .check()
        .map_err(EasyOfficeError::InvalidArgument)?;
    let addr: SocketAddr = *req.resolved_addrs.first().ok_or_else(|| {
        EasyOfficeError::InvalidArgument("로컬 엔드포인트 주소를 확인할 수 없습니다.".to_string())
    })?;
    let mut stream = TcpStream::connect_timeout(&addr, LOCAL_CONNECT_TIMEOUT)
        .map_err(|err| io_failure(req, format!("로컬 모델 서버에 연결할 수 없습니다: {err}")))?;
    req.cancel.attach(&stream);
    let _ = stream.set_read_timeout(Some(CANCEL_POLL));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let cfg = StreamIoConfig::for_request(req, None, true);
    exchange_http_over_stream_with_config(&mut stream, req, cfg, sink)
}

/// 이미 연결된 TCP 또는 TLS 스트림 위에서 HTTP/1.1 요청을 전송하고 응답 본문을 읽는다.
///
/// 리다이렉트(3xx) 거부, `Content-Encoding: identity` 검증, 청크·`Content-Length`·EOF 해석,
/// `CancelHandle` 취소 감지, 유휴/전체 시간 상한, 512 KiB 응답 크기 상한을 일관되게 강제한다.
pub fn exchange_http_over_stream<S: Read + Write>(
    stream: &mut S,
    req: &CopilotLlmRequest,
    user_agent: Option<&str>,
    sink: Option<&mut ChunkSink<'_>>,
) -> Result<String, EasyOfficeError> {
    let cfg = StreamIoConfig::for_request(req, user_agent, true);
    exchange_http_over_stream_with_config(stream, req, cfg, sink)
}

/// 실행 옵션(`StreamIoConfig`)을 지정해 연결된 스트림 위에서 HTTP/1.1 요청·응답을 교환한다.
pub fn exchange_http_over_stream_with_config<S: Read + Write>(
    stream: &mut S,
    req: &CopilotLlmRequest,
    cfg: StreamIoConfig<'_>,
    mut sink: Option<&mut ChunkSink<'_>>,
) -> Result<String, EasyOfficeError> {
    req.cancel
        .check()
        .map_err(EasyOfficeError::InvalidArgument)?;
    let deadline = Instant::now() + cfg.total_limit;

    let host_hdr = format_host_header(&req.host, req.port, req.is_https);
    let mut wire = String::with_capacity(256 + req.body_json.len());
    let _ = write!(
        wire,
        "{} {} HTTP/1.1\r\nHost: {host_hdr}\r\nAccept: {}\r\nAccept-Encoding: identity\r\n",
        req.method.as_str(),
        req.path,
        req.accept_header()
    );
    if let Some(ua) = cfg.user_agent {
        let _ = write!(wire, "User-Agent: {ua}\r\n");
    }
    if req.method == HttpMethod::Post {
        let _ = write!(
            wire,
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            req.body_json.len()
        );
    }
    for (k, v) in &req.headers {
        let _ = write!(wire, "{k}: {v}\r\n");
    }
    wire.push_str("Connection: close\r\n\r\n");
    if req.method == HttpMethod::Post {
        wire.push_str(&req.body_json);
    }

    stream
        .write_all(wire.as_bytes())
        .map_err(|err| io_failure(req, format!("모델 요청 전송에 실패했습니다: {err}")))?;
    let _ = stream.flush();

    let mut hdr_buf = Vec::with_capacity(4096);
    let mut decoder: Option<BodyDecoder> = None;
    let mut buf = [0u8; 8192];
    let mut last_data = Instant::now();

    loop {
        req.cancel
            .check()
            .map_err(EasyOfficeError::InvalidArgument)?;
        if Instant::now() >= deadline {
            return Err(EasyOfficeError::InvalidArgument(if req.stream {
                STREAM_DEADLINE_MESSAGE.to_string()
            } else {
                "모델 엔드포인트 요청에 실패했습니다 (네트워크 입출력 시간이 초과되었습니다)."
                    .to_string()
            }));
        }
        match stream.read(&mut buf) {
            Ok(0) => break,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err(EasyOfficeError::InvalidArgument(if req.stream {
                        STREAM_DEADLINE_MESSAGE.to_string()
                    } else {
                        "모델 엔드포인트 요청에 실패했습니다 (네트워크 입출력 시간이 초과되었습니다)."
                            .to_string()
                    }));
                }
                if cfg.retry_on_timeout && last_data.elapsed() < cfg.idle_limit {
                    continue;
                }
                return Err(io_failure(
                    req,
                    format!("모델 응답 본문을 읽지 못했습니다: {err}"),
                ));
            }
            Ok(n) => {
                last_data = Instant::now();
                if let Some(dec) = decoder.as_mut() {
                    match dec.push(&buf[..n], sink.as_deref_mut())? {
                        PushStatus::NeedMore => {}
                        PushStatus::Complete => break,
                        PushStatus::Stopped => {
                            return Err(EasyOfficeError::InvalidArgument(
                                STREAM_STOPPED_MESSAGE.to_string(),
                            ));
                        }
                    }
                    continue;
                }

                let prev_len = hdr_buf.len();
                hdr_buf.extend_from_slice(&buf[..n]);
                let scan_from = prev_len.saturating_sub(3);
                let found = hdr_buf[scan_from..]
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|rel| scan_from + rel);
                let Some(hdr_end) = found else {
                    if hdr_buf.len() > MAX_HTTP_HEADER_BYTES {
                        return Err(EasyOfficeError::ResourceBudgetExceeded(
                            "모델 서버 HTTP 응답 헤더가 너무 큽니다.".to_string(),
                        ));
                    }
                    continue;
                };

                let head = parse_head(&hdr_buf, hdr_end)?;
                if !(200..300).contains(&head.status) {
                    return Err(EasyOfficeError::InvalidArgument(format!(
                        "모델 서버가 HTTP {} 오류를 반환했습니다.",
                        head.status
                    )));
                }
                if let Some(cl) = head.content_length {
                    if cl > MAX_LLM_RESPONSE_BYTES {
                        return Err(EasyOfficeError::ResourceBudgetExceeded(
                            "모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.".to_string(),
                        ));
                    }
                }
                let mut dec = BodyDecoder::new(&head);
                let status = dec.push(&hdr_buf[hdr_end + 4..], sink.as_deref_mut())?;
                hdr_buf.clear();
                hdr_buf.shrink_to(0);
                decoder = Some(dec);
                match status {
                    PushStatus::NeedMore => {}
                    PushStatus::Complete => break,
                    PushStatus::Stopped => {
                        return Err(EasyOfficeError::InvalidArgument(
                            STREAM_STOPPED_MESSAGE.to_string(),
                        ));
                    }
                }
            }
            Err(err) => {
                return Err(io_failure(
                    req,
                    format!("모델 응답 본문을 읽지 못했습니다: {err}"),
                ));
            }
        }
    }

    // 소켓을 닫으면 읽기가 오류 없이 끝으로 돌아올 수 있다. 취소를 불완전한 응답보다 먼저 판정한다.
    req.cancel
        .check()
        .map_err(EasyOfficeError::InvalidArgument)?;

    let Some(dec) = decoder else {
        return Err(EasyOfficeError::InvalidArgument(
            "모델 서버의 HTTP 응답 헤더가 올바르지 않습니다.".to_string(),
        ));
    };
    let body_bytes = dec.finish()?;
    String::from_utf8(body_bytes).map_err(|_| {
        EasyOfficeError::InvalidArgument("모델 응답 본문이 유효한 UTF-8이 아닙니다.".to_string())
    })
}

/// 취소 때문에 끊긴 입출력은 취소 사유로, 그 밖에는 주어진 설명으로 보고한다.
fn io_failure(req: &CopilotLlmRequest, message: String) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(if req.cancel.is_cancelled() {
        CANCELLED_MESSAGE.to_string()
    } else {
        message
    })
}

/// 응답 헤더에서 읽는 것. 헤더 크기·UTF-8·상태 줄·리다이렉트·콘텐츠 인코딩 검사를 이 한 곳에서 한다.
struct HttpHead {
    status: u16,
    chunked: bool,
    content_length: Option<usize>,
}

fn parse_head(raw: &[u8], hdr_end: usize) -> Result<HttpHead, EasyOfficeError> {
    if hdr_end > MAX_HTTP_HEADER_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "모델 서버 HTTP 응답 헤더가 너무 큽니다.".to_string(),
        ));
    }
    let header_text = std::str::from_utf8(&raw[..hdr_end]).map_err(|_| {
        EasyOfficeError::InvalidArgument("모델 서버 HTTP 응답 헤더가 UTF-8이 아닙니다.".to_string())
    })?;
    let mut lines = header_text.split("\r\n");
    let status = lines
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            EasyOfficeError::InvalidArgument(
                "모델 서버의 HTTP 상태 줄을 해석할 수 없습니다.".to_string(),
            )
        })?;
    if (300..400).contains(&status) {
        return Err(EasyOfficeError::SecurityViolation(
            "모델 API 리다이렉트는 보안 정책상 허용되지 않습니다.".to_string(),
        ));
    }
    let mut head = HttpHead {
        status,
        chunked: false,
        content_length: None,
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        if name.eq_ignore_ascii_case("content-encoding") && !value.eq_ignore_ascii_case("identity")
        {
            return Err(EasyOfficeError::InvalidArgument(
                "지원하지 않는 콘텐츠 인코딩 응답입니다.".to_string(),
            ));
        }
        if name.eq_ignore_ascii_case("transfer-encoding") {
            let mut saw_coding = false;
            for token in value.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                saw_coding = true;
                if token.eq_ignore_ascii_case("chunked") {
                    head.chunked = true;
                } else {
                    return Err(EasyOfficeError::InvalidArgument(
                        "지원하지 않는 전송 인코딩 응답입니다.".to_string(),
                    ));
                }
            }
            if !saw_coding {
                return Err(EasyOfficeError::InvalidArgument(
                    "지원하지 않는 전송 인코딩 응답입니다.".to_string(),
                ));
            }
        }
        if name.eq_ignore_ascii_case("content-length") {
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(EasyOfficeError::InvalidArgument(
                    "모델 서버 HTTP 응답의 Content-Length가 올바르지 않습니다.".to_string(),
                ));
            }
            let parsed = value.parse::<usize>().map_err(|_| {
                EasyOfficeError::InvalidArgument(
                    "모델 서버 HTTP 응답의 Content-Length가 올바르지 않습니다.".to_string(),
                )
            })?;
            if let Some(prev) = head.content_length {
                if prev != parsed {
                    return Err(EasyOfficeError::InvalidArgument(
                        "모델 서버 HTTP 응답에 충돌하는 Content-Length 헤더가 있습니다."
                            .to_string(),
                    ));
                }
            }
            head.content_length = Some(parsed);
        }
    }
    if head.chunked && head.content_length.is_some() {
        return Err(EasyOfficeError::InvalidArgument(
            "모델 서버 HTTP 응답에 Transfer-Encoding과 Content-Length가 함께 있습니다.".to_string(),
        ));
    }
    Ok(head)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PushStatus {
    NeedMore,
    Complete,
    Stopped,
}

enum BodyMode {
    Fixed {
        expected: usize,
    },
    UntilEof,
    Chunked {
        state: ChunkState,
        line_buf: Vec<u8>,
        trailer_bytes: usize,
    },
}

enum ChunkState {
    SizeLine,
    Data { remaining: usize },
    DataCr,
    DataLf,
    TrailerLine { line_len: usize, prev_cr: bool },
    Done,
}

/// 응답 본문을 한 패스(O(N))로 증분 디코딩하며 누적 512 KiB 상한을 넘기 전에 `sink` 전달을 차단한다.
struct BodyDecoder {
    mode: BodyMode,
    body: Vec<u8>,
}

impl BodyDecoder {
    fn new(head: &HttpHead) -> Self {
        let mode = if head.chunked {
            BodyMode::Chunked {
                state: ChunkState::SizeLine,
                line_buf: Vec::with_capacity(32),
                trailer_bytes: 0,
            }
        } else if let Some(expected) = head.content_length {
            BodyMode::Fixed { expected }
        } else {
            BodyMode::UntilEof
        };
        let initial_cap = head
            .content_length
            .map_or(4096, |cl| cl.min(MAX_LLM_RESPONSE_BYTES).min(16 * 1024));
        Self {
            mode,
            body: Vec::with_capacity(initial_cap),
        }
    }

    fn push(
        &mut self,
        data: &[u8],
        mut sink: Option<&mut ChunkSink<'_>>,
    ) -> Result<PushStatus, EasyOfficeError> {
        match &mut self.mode {
            BodyMode::Fixed { expected } => {
                let expected = *expected;
                let need = expected.saturating_sub(self.body.len());
                let take = data.len().min(need);
                let slice = &data[..take];
                if self.body.len().saturating_add(slice.len()) > MAX_LLM_RESPONSE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(
                        "모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.".to_string(),
                    ));
                }
                self.body.extend_from_slice(slice);
                if !slice.is_empty() {
                    if let Some(cb) = sink.as_deref_mut() {
                        if !cb(slice) {
                            return Ok(PushStatus::Stopped);
                        }
                    }
                }
                if self.body.len() >= expected {
                    Ok(PushStatus::Complete)
                } else {
                    Ok(PushStatus::NeedMore)
                }
            }
            BodyMode::UntilEof => {
                if self.body.len().saturating_add(data.len()) > MAX_LLM_RESPONSE_BYTES {
                    return Err(EasyOfficeError::ResourceBudgetExceeded(
                        "모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.".to_string(),
                    ));
                }
                self.body.extend_from_slice(data);
                if !data.is_empty() {
                    if let Some(cb) = sink.as_deref_mut() {
                        if !cb(data) {
                            return Ok(PushStatus::Stopped);
                        }
                    }
                }
                Ok(PushStatus::NeedMore)
            }
            BodyMode::Chunked {
                state,
                line_buf,
                trailer_bytes,
            } => {
                let mut pos = 0usize;
                while pos < data.len() {
                    match state {
                        ChunkState::SizeLine => {
                            let b = data[pos];
                            pos += 1;
                            if b == b'\n' {
                                if line_buf.last() != Some(&b'\r') {
                                    return Err(EasyOfficeError::InvalidArgument(
                                        "청크 크기 헤더가 올바르지 않습니다.".to_string(),
                                    ));
                                }
                                line_buf.pop();
                                let size_line = std::str::from_utf8(line_buf).map_err(|_| {
                                    EasyOfficeError::InvalidArgument(
                                        "청크 크기 헤더가 올바르지 않습니다.".to_string(),
                                    )
                                })?;
                                let hex_part = size_line.split(';').next().unwrap_or("").trim();
                                if hex_part.is_empty()
                                    || !hex_part.bytes().all(|c| c.is_ascii_hexdigit())
                                {
                                    return Err(EasyOfficeError::InvalidArgument(
                                        "청크 크기를 해석할 수 없습니다.".to_string(),
                                    ));
                                }
                                let chunk_size =
                                    usize::from_str_radix(hex_part, 16).map_err(|_| {
                                        EasyOfficeError::InvalidArgument(
                                            "청크 크기를 해석할 수 없습니다.".to_string(),
                                        )
                                    })?;
                                line_buf.clear();
                                if chunk_size == 0 {
                                    *state = ChunkState::TrailerLine {
                                        line_len: 0,
                                        prev_cr: false,
                                    };
                                } else {
                                    if self.body.len().saturating_add(chunk_size)
                                        > MAX_LLM_RESPONSE_BYTES
                                    {
                                        return Err(EasyOfficeError::ResourceBudgetExceeded(
                                            "모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다."
                                                .to_string(),
                                        ));
                                    }
                                    *state = ChunkState::Data {
                                        remaining: chunk_size,
                                    };
                                }
                            } else {
                                if line_buf.len() >= MAX_CHUNK_LINE_BYTES {
                                    return Err(EasyOfficeError::InvalidArgument(
                                        "청크 크기 헤더가 올바르지 않습니다.".to_string(),
                                    ));
                                }
                                line_buf.push(b);
                            }
                        }
                        ChunkState::Data { remaining } => {
                            let take = (*remaining).min(data.len() - pos);
                            let slice = &data[pos..pos + take];
                            self.body.extend_from_slice(slice);
                            pos += take;
                            *remaining -= take;
                            if !slice.is_empty() {
                                if let Some(cb) = sink.as_deref_mut() {
                                    if !cb(slice) {
                                        return Ok(PushStatus::Stopped);
                                    }
                                }
                            }
                            if *remaining == 0 {
                                *state = ChunkState::DataCr;
                            }
                        }
                        ChunkState::DataCr => {
                            if data[pos] != b'\r' {
                                return Err(EasyOfficeError::InvalidArgument(
                                    "청크 응답 종결자가 올바르지 않습니다.".to_string(),
                                ));
                            }
                            pos += 1;
                            *state = ChunkState::DataLf;
                        }
                        ChunkState::DataLf => {
                            if data[pos] != b'\n' {
                                return Err(EasyOfficeError::InvalidArgument(
                                    "청크 응답 종결자가 올바르지 않습니다.".to_string(),
                                ));
                            }
                            pos += 1;
                            *state = ChunkState::SizeLine;
                        }
                        ChunkState::TrailerLine { line_len, prev_cr } => {
                            let b = data[pos];
                            pos += 1;
                            if b == b'\r' && !*prev_cr {
                                *prev_cr = true;
                            } else if b == b'\n' && *prev_cr {
                                if *line_len == 0 {
                                    *state = ChunkState::Done;
                                    return Ok(PushStatus::Complete);
                                }
                                *line_len = 0;
                                *prev_cr = false;
                            } else {
                                if *prev_cr {
                                    *line_len += 1;
                                    *trailer_bytes += 1;
                                    *prev_cr = false;
                                }
                                *line_len += 1;
                                *trailer_bytes += 1;
                                if *trailer_bytes > MAX_HTTP_HEADER_BYTES {
                                    return Err(EasyOfficeError::ResourceBudgetExceeded(
                                        "모델 서버 HTTP 응답 헤더가 너무 큽니다.".to_string(),
                                    ));
                                }
                            }
                        }
                        ChunkState::Done => return Ok(PushStatus::Complete),
                    }
                }
                if matches!(state, ChunkState::Done) {
                    Ok(PushStatus::Complete)
                } else {
                    Ok(PushStatus::NeedMore)
                }
            }
        }
    }

    fn finish(self) -> Result<Vec<u8>, EasyOfficeError> {
        match self.mode {
            BodyMode::Fixed { expected } => {
                if self.body.len() < expected {
                    return Err(EasyOfficeError::InvalidArgument(
                        "모델 응답 본문이 불완전합니다.".to_string(),
                    ));
                }
                Ok(self.body)
            }
            BodyMode::UntilEof => Ok(self.body),
            BodyMode::Chunked { state, .. } => {
                if !matches!(state, ChunkState::Done) {
                    return Err(EasyOfficeError::InvalidArgument(
                        "청크 응답 본문이 불완전합니다.".to_string(),
                    ));
                }
                Ok(self.body)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copilot::cancel::CancelHandle;

    struct ScriptedStream {
        reads: Vec<Vec<u8>>,
        idx: usize,
        written: Vec<u8>,
    }

    impl ScriptedStream {
        fn new(reads: Vec<Vec<u8>>) -> Self {
            Self {
                reads,
                idx: 0,
                written: Vec::new(),
            }
        }
    }

    impl Read for ScriptedStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.idx >= self.reads.len() {
                return Ok(0);
            }
            let chunk = &mut self.reads[self.idx];
            let n = chunk.len().min(buf.len());
            buf[..n].copy_from_slice(&chunk[..n]);
            chunk.drain(..n);
            if chunk.is_empty() {
                self.idx += 1;
            }
            Ok(n)
        }
    }

    impl Write for ScriptedStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn sample_req(stream: bool) -> CopilotLlmRequest {
        CopilotLlmRequest {
            method: HttpMethod::Post,
            url: "http://127.0.0.1:11434/v1/chat/completions".to_string(),
            host: "127.0.0.1".to_string(),
            port: 11434,
            path: "/v1/chat/completions".to_string(),
            is_https: false,
            resolved_addrs: Vec::new(),
            headers: Vec::new(),
            body_json: "{}".to_string(),
            cancel: CancelHandle::default(),
            stream,
        }
    }

    #[test]
    fn eof_delimited_and_chunked_bodies_never_deliver_bytes_past_512_kib_to_sink() {
        // EOF-delimited body exceeding 512 KiB must fail without delivering overflow bytes.
        let mut resp = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        resp.resize(resp.len() + MAX_LLM_RESPONSE_BYTES + 128, b'a');
        let mut s = ScriptedStream::new(resp.chunks(4096).map(<[u8]>::to_vec).collect());
        let mut delivered = 0usize;
        let mut sink = |chunk: &[u8]| {
            delivered += chunk.len();
            true
        };
        let err = exchange_http_over_stream(&mut s, &sample_req(true), None, Some(&mut sink))
            .unwrap_err();
        assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
        assert!(delivered <= MAX_LLM_RESPONSE_BYTES, "{delivered}");

        // Cumulative chunked body exceeding 512 KiB must reject before delivering the overflowing chunk.
        let chunk_300k = vec![b'b'; 300 * 1024];
        let mut chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for _ in 0..2 {
            chunked.extend_from_slice(format!("{:x}\r\n", chunk_300k.len()).as_bytes());
            chunked.extend_from_slice(&chunk_300k);
            chunked.extend_from_slice(b"\r\n");
        }
        chunked.extend_from_slice(b"0\r\n\r\n");
        let mut s2 = ScriptedStream::new(chunked.chunks(4096).map(<[u8]>::to_vec).collect());
        let mut delivered2 = 0usize;
        let mut sink2 = |chunk: &[u8]| {
            delivered2 += chunk.len();
            true
        };
        let err2 = exchange_http_over_stream(&mut s2, &sample_req(true), None, Some(&mut sink2))
            .unwrap_err();
        assert!(matches!(err2, EasyOfficeError::ResourceBudgetExceeded(_)));
        assert!(delivered2 <= MAX_LLM_RESPONSE_BYTES, "{delivered2}");
    }

    #[test]
    fn premature_eof_and_conflicting_content_length_are_rejected() {
        let mut short = ScriptedStream::new(vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".to_vec(),
        ]);
        let err =
            exchange_http_over_stream(&mut short, &sample_req(false), None, None).unwrap_err();
        assert!(err.to_string().contains("불완전"), "{err}");

        let mut bad_cl = ScriptedStream::new(vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: nope\r\n\r\nabc".to_vec(),
        ]);
        assert!(exchange_http_over_stream(&mut bad_cl, &sample_req(false), None, None).is_err());

        let mut dup_cl = ScriptedStream::new(vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Length: 5\r\n\r\nabc".to_vec(),
        ]);
        assert!(exchange_http_over_stream(&mut dup_cl, &sample_req(false), None, None).is_err());

        let mut te_cl = ScriptedStream::new(vec![
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\n0\r\n\r\n"
                .to_vec(),
        ]);
        assert!(exchange_http_over_stream(&mut te_cl, &sample_req(false), None, None).is_err());
    }

    #[test]
    fn chunked_split_across_single_byte_reads_and_trailers_succeeds() {
        let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\nX-Check: ok\r\n\r\n";
        let mut s = ScriptedStream::new(wire.iter().map(|&b| vec![b]).collect());
        let mut seen = Vec::new();
        let mut sink = |chunk: &[u8]| {
            seen.extend_from_slice(chunk);
            true
        };
        let out =
            exchange_http_over_stream(&mut s, &sample_req(true), Some("Test/1"), Some(&mut sink))
                .unwrap();
        assert_eq!(out, "hello world");
        assert_eq!(seen, b"hello world");
        assert!(String::from_utf8_lossy(&s.written).contains("User-Agent: Test/1"));
    }

    #[test]
    fn non_2xx_errors_and_strict_framing_boundaries_fail_closed() {
        // 500 with oversized Content-Length or 401 with truncated body must report the HTTP status immediately.
        let mut big_500 = ScriptedStream::new(vec![
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 9999999\r\n\r\nerr".to_vec(),
        ]);
        let e500 =
            exchange_http_over_stream(&mut big_500, &sample_req(false), None, None).unwrap_err();
        assert!(e500.to_string().contains("HTTP 500"), "{e500}");

        let mut short_401 = ScriptedStream::new(vec![
            b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 50\r\n\r\n".to_vec(),
        ]);
        let e401 =
            exchange_http_over_stream(&mut short_401, &sample_req(false), None, None).unwrap_err();
        assert!(e401.to_string().contains("HTTP 401"), "{e401}");

        // Plus-signed Content-Length / chunk size and unsupported Transfer-Encoding must fail closed.
        for bad in [
            b"HTTP/1.1 200 OK\r\nContent-Length: +3\r\n\r\nabc".as_slice(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nabc".as_slice(),
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+3\r\nabc\r\n0\r\n\r\n"
                .as_slice(),
        ] {
            let mut s = ScriptedStream::new(vec![bad.to_vec()]);
            assert!(exchange_http_over_stream(&mut s, &sample_req(false), None, None).is_err());
        }

        // Exact 512 KiB passes; 512 KiB + 1 byte fails.
        let mut exact =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {MAX_LLM_RESPONSE_BYTES}\r\n\r\n")
                .into_bytes();
        exact.resize(exact.len() + MAX_LLM_RESPONSE_BYTES, b'z');
        let mut s_exact = ScriptedStream::new(vec![exact]);
        assert_eq!(
            exchange_http_over_stream(&mut s_exact, &sample_req(false), None, None)
                .unwrap()
                .len(),
            MAX_LLM_RESPONSE_BYTES
        );

        // Oversized chunk size line (> 4 KiB) and oversized trailer (> 16 KiB) must be rejected.
        let mut long_line = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;".to_vec();
        long_line.resize(long_line.len() + MAX_CHUNK_LINE_BYTES + 16, b'x');
        long_line.extend_from_slice(b"\r\nhello\r\n0\r\n\r\n");
        let mut s_line = ScriptedStream::new(vec![long_line]);
        assert!(exchange_http_over_stream(&mut s_line, &sample_req(false), None, None).is_err());

        let mut big_trailer =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-Pad: ".to_vec();
        big_trailer.resize(big_trailer.len() + MAX_HTTP_HEADER_BYTES + 64, b'y');
        big_trailer.extend_from_slice(b"\r\n\r\n");
        let mut s_trailer = ScriptedStream::new(vec![big_trailer]);
        assert!(matches!(
            exchange_http_over_stream(&mut s_trailer, &sample_req(false), None, None),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ));
    }
}
