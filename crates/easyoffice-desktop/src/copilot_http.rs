//! 데스크톱 HTTPS(OS `native-tls` + 직접 HTTP/1.1 소켓)·DNS 핀 고정·0-리다이렉트 모델 전송기 및 로컬 루프백 브리지.
//!
//! Desktop HTTP(S) model transport using direct pinned `TcpStream` + OS `native-tls` + clean-room
//! HTTP/1.1 wire exchange (`easyoffice_app::copilot::wire`), zero-redirect enforcement,
//! `Accept-Encoding: identity`, and a 512 KiB request/response ceiling.
//!
//! Cancellation: loopback HTTP attaches the TCP socket and polls with `CANCEL_POLL`, while remote
//! HTTPS attaches the TCP socket before the TLS handshake and uses the idle timeout (`60s`/`90s`)
//! rather than a short `SO_RCVTIMEO` so OS TLS record framing is never interrupted mid-record.
//! `copilot_cancel` shuts down the attached socket to unblock handshake, write, and read promptly.

use easyoffice_app::copilot::cancel::{CancelHandle, CANCELLED_MESSAGE};
use easyoffice_app::copilot::llm_client::{send_local_http_streaming, validate_wire_headers};
use easyoffice_app::copilot::ssrf::is_public_ip;
use easyoffice_app::copilot::types::{ChunkSink, MAX_LLM_REQUEST_BYTES};
use easyoffice_app::copilot::wire::{
    exchange_http_over_stream_with_config, StreamIoConfig, WireStream,
};
use easyoffice_app::{CopilotLlmRequest, CopilotStreamEvent};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// What the page receives for one piece of the answer (`requestId` ties it to the question, `seq` counts from 0).
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamPayload {
    request_id: String,
    seq: u32,
    text: String,
}

/// The page's stream channel: a Tauri IPC channel the page names in the request (`onStream`). Pieces reach that
/// page only and in order, and the page needs no event permission to receive them.
pub type StreamChannel = tauri::ipc::Channel<StreamPayload>;

/// Sends one piece of the streamed answer to the page that asked.
pub fn send_stream_piece(channel: &StreamChannel, event: &CopilotStreamEvent<'_>) {
    let _ = channel.send(StreamPayload {
        request_id: event.request_id.to_string(),
        seq: event.seq,
        text: event.text.to_string(),
    });
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(15);

/// 오류 문구가 말하는 대로 `127.0.0.1`과 `::1`만 받는다(`127.0.0.0/8` 나머지는 받지 않는다).
fn is_exact_loopback(ip: IpAddr) -> bool {
    ip == IpAddr::V4(Ipv4Addr::LOCALHOST) || ip == IpAddr::V6(Ipv6Addr::LOCALHOST)
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host)
}

fn hosts_match(a: &str, b: &str) -> bool {
    if let (Ok(ip_a), Ok(ip_b)) = (a.parse::<IpAddr>(), b.parse::<IpAddr>()) {
        ip_a == ip_b
    } else {
        a.eq_ignore_ascii_case(b)
    }
}

fn is_safe_wire_token(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

fn validate_request_guards(req: &CopilotLlmRequest) -> Result<Vec<SocketAddr>, String> {
    if req.body_json.len() > MAX_LLM_REQUEST_BYTES {
        return Err("모델 요청 본문이 허용 상한(512 KiB)을 초과했습니다.".to_string());
    }
    validate_wire_headers(&req.headers).map_err(|err| err.to_string())?;
    if !is_safe_wire_token(&req.host)
        || !is_safe_wire_token(&req.path)
        || !req.path.starts_with('/')
    {
        return Err("보안 정책상 허용되지 않는 모델 엔드포인트 URL입니다.".to_string());
    }

    let parsed = tauri::Url::parse(&req.url)
        .map_err(|_| "모델 엔드포인트 URL을 해석할 수 없습니다.".to_string())?;
    let expected_scheme = if req.is_https { "https" } else { "http" };
    let parsed_host = parsed
        .host_str()
        .map(strip_ipv6_brackets)
        .ok_or_else(|| "모델 엔드포인트 URL을 해석할 수 없습니다.".to_string())?;
    let req_host = strip_ipv6_brackets(&req.host);
    if parsed.scheme() != expected_scheme
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !hosts_match(parsed_host, req_host)
        || parsed.port_or_known_default() != Some(req.port)
        || parsed.path() != req.path
    {
        return Err("보안 정책상 허용되지 않는 모델 엔드포인트 URL입니다.".to_string());
    }

    if req.resolved_addrs.is_empty() {
        return Err("확인된 모델 엔드포인트 IP 주소가 없습니다.".to_string());
    }

    for addr in &req.resolved_addrs {
        if addr.port() != req.port {
            return Err("보안 정책상 허용되지 않는 모델 엔드포인트 URL입니다.".to_string());
        }
        if req.is_https {
            if !is_public_ip(addr.ip()) {
                return Err(
                    "사설·루프백 또는 내부 네트워크 모델 엔드포인트는 차단되었습니다.".to_string(),
                );
            }
        } else if !is_exact_loopback(addr.ip()) {
            return Err("로컬 HTTP 엔드포인트는 127.0.0.1 또는 [::1]만 허용됩니다.".to_string());
        }
    }

    Ok(req.resolved_addrs.clone())
}

/// Attaches the TCP socket to `cancel`, enforces handshake timeouts, and runs the OS TLS handshake.
fn connect_tls_cancellable(
    tls: &native_tls::TlsConnector,
    dns_name: &str,
    tcp: TcpStream,
    cancel: &CancelHandle,
) -> Result<native_tls::TlsStream<TcpStream>, String> {
    let sni_host = strip_ipv6_brackets(dns_name);
    cancel.attach(&tcp);
    cancel.check()?;
    let _ = tcp.set_read_timeout(Some(CONNECT_TIMEOUT));
    let _ = tcp.set_write_timeout(Some(CONNECT_TIMEOUT));
    tls.connect(sni_host, tcp).map_err(|_| {
        if cancel.is_cancelled() {
            CANCELLED_MESSAGE.to_string()
        } else {
            "모델 엔드포인트 요청에 실패했습니다 (TLS 연결에 실패했습니다).".to_string()
        }
    })
}

struct TlsWire(native_tls::TlsStream<TcpStream>);

impl Read for TlsWire {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for TlsWire {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl WireStream for TlsWire {
    fn clamp_read_timeout(&self, timeout: Duration) {
        let _ = self.0.get_ref().set_read_timeout(Some(timeout));
    }

    fn clamp_write_timeout(&self, timeout: Duration) {
        let _ = self.0.get_ref().set_write_timeout(Some(timeout));
    }
}

fn connect_pinned_tcp(
    pinned_addrs: &[SocketAddr],
    cancel: &CancelHandle,
) -> Result<TcpStream, String> {
    let mut last_err = None;
    for addr in pinned_addrs {
        cancel.check()?;
        match TcpStream::connect_timeout(addr, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    let _ = last_err;
    if cancel.is_cancelled() {
        Err(CANCELLED_MESSAGE.to_string())
    } else {
        Err("모델 엔드포인트 요청에 실패했습니다 (서버에 연결할 수 없습니다).".to_string())
    }
}

/// Executes a validated chat-completion request: loopback HTTP over the engine's socket client,
/// HTTPS over pinned TCP + OS `native-tls` + the same clean-room HTTP/1.1 wire exchange.
pub fn complete(req: &CopilotLlmRequest) -> Result<String, String> {
    run(req, None)
}

/// Same as [`complete`] for a streamed answer: the body goes to `sink` as it arrives (only for a 2xx
/// response), the whole body is still returned at the end, and the 512 KiB ceiling, the pinned address,
/// the zero redirects and the cancel handle apply as before. A sink that returns `false` stops the read.
pub fn complete_stream(
    req: &CopilotLlmRequest,
    sink: &mut ChunkSink<'_>,
) -> Result<String, String> {
    run(req, Some(sink))
}

fn run(req: &CopilotLlmRequest, sink: Option<&mut ChunkSink<'_>>) -> Result<String, String> {
    let pinned_addrs = validate_request_guards(req)?;
    req.cancel.check()?;
    if !req.is_https {
        return send_local_http_streaming(req, sink).map_err(|err| err.to_string());
    }
    complete_https(req, &pinned_addrs, sink)
}

fn complete_https(
    req: &CopilotLlmRequest,
    pinned_addrs: &[SocketAddr],
    sink: Option<&mut ChunkSink<'_>>,
) -> Result<String, String> {
    let tls = native_tls::TlsConnector::new()
        .map_err(|_| "OS TLS 커넥터를 초기화하지 못했습니다.".to_string())?;
    let tcp = connect_pinned_tcp(pinned_addrs, &req.cancel)?;
    let tls_host = strip_ipv6_brackets(&req.host);
    let tls_stream = connect_tls_cancellable(&tls, tls_host, tcp, &req.cancel)?;
    let ua = format!("EasyOffice/{}", env!("CARGO_PKG_VERSION"));
    let cfg = StreamIoConfig::for_request(req, Some(&ua), false);
    // Keep OS TLS record reads intact: use the idle timeout clamped to the total deadline rather
    // than 200ms polling, while `cancel.attach(&tcp)` shuts down the socket on cancellation.
    let initial_read_timeout = cfg
        .idle_limit
        .min(cfg.total_limit)
        .max(Duration::from_millis(1));
    let _ = tls_stream
        .get_ref()
        .set_read_timeout(Some(initial_read_timeout));
    let initial_write_timeout = WRITE_TIMEOUT
        .min(cfg.total_limit)
        .max(Duration::from_millis(1));
    let _ = tls_stream
        .get_ref()
        .set_write_timeout(Some(initial_write_timeout));

    let mut wire_stream = TlsWire(tls_stream);
    exchange_http_over_stream_with_config(&mut wire_stream, req, cfg, sink)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_app::copilot::types::{HttpMethod, MAX_LLM_RESPONSE_BYTES};
    use easyoffice_app::copilot::wire::{exchange_http_over_stream, STREAM_STOPPED_MESSAGE};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_once(raw_response: String) -> (u16, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(hdr_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let hdr_str = String::from_utf8_lossy(&buf[..hdr_end]);
                            let content_len = hdr_str
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    if k.trim().eq_ignore_ascii_case("content-length") {
                                        v.trim().parse::<usize>().ok()
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(0);
                            if buf.len() >= hdr_end + 4 + content_len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = stream.write_all(raw_response.as_bytes());
            let _ = stream.flush();
            String::from_utf8_lossy(&buf).into_owned()
        });
        (port, handle)
    }

    fn base_local_req(port: u16) -> CopilotLlmRequest {
        CopilotLlmRequest {
            method: HttpMethod::Post,
            url: format!("http://127.0.0.1:{port}/v1/chat/completions"),
            host: "127.0.0.1".to_string(),
            port,
            path: "/v1/chat/completions".to_string(),
            is_https: false,
            resolved_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)],
            headers: vec![("Authorization".to_string(), "Bearer secret-key".to_string())],
            body_json: r#"{"model":"m1","messages":[]}"#.to_string(),
            cancel: CancelHandle::default(),
            stream: false,
        }
    }

    #[test]
    fn local_http_accepts_only_127_0_0_1_and_ipv6_loopback() {
        for (ip, accepted) in [
            (IpAddr::V4(Ipv4Addr::LOCALHOST), true),
            (IpAddr::V6(Ipv6Addr::LOCALHOST), true),
            (IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)), false),
            (IpAddr::V4(Ipv4Addr::new(127, 255, 255, 254)), false),
            (IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped()), false),
        ] {
            let mut req = base_local_req(11434);
            req.resolved_addrs = vec![SocketAddr::new(ip, 11434)];
            let verdict = validate_request_guards(&req);
            assert_eq!(verdict.is_ok(), accepted, "{ip}: {verdict:?}");
            if !accepted {
                assert!(verdict.unwrap_err().contains("127.0.0.1 또는 [::1]만"));
            }
        }
    }

    #[test]
    fn desktop_http_complete_roundtrip_and_security_rejections() {
        let ok_body = r#"{"choices":[{"message":{"content":"ok"}}]}"#;
        let ok_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            ok_body.len(),
            ok_body
        );
        let (port, handle) = spawn_once(ok_resp);
        let out = complete(&base_local_req(port)).unwrap();
        let captured = handle.join().unwrap();
        assert_eq!(out, ok_body);
        assert!(captured
            .to_ascii_lowercase()
            .contains("accept-encoding: identity"));
        assert!(captured.contains("Authorization: Bearer secret-key"));

        // Redirect 302 must be rejected.
        let (r_port, r_handle) = spawn_once(
            "HTTP/1.1 302 Found\r\nLocation: https://example.com\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
        );
        let r_err = complete(&base_local_req(r_port)).unwrap_err();
        let _ = r_handle.join();
        assert!(r_err.contains("리다이렉트"), "{r_err}");

        // Non-identity encoding must be rejected.
        let (g_port, g_handle) = spawn_once(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                .to_string(),
        );
        let g_err = complete(&base_local_req(g_port)).unwrap_err();
        let _ = g_handle.join();
        assert!(g_err.contains("인코딩"), "{g_err}");

        // Body > 512 KiB must be rejected.
        let big = "a".repeat(MAX_LLM_RESPONSE_BYTES + 16);
        let big_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            big.len(),
            big
        );
        let (b_port, b_handle) = spawn_once(big_resp);
        let b_err = complete(&base_local_req(b_port)).unwrap_err();
        let _ = b_handle.join();
        assert!(b_err.contains("512 KiB"), "{b_err}");

        // Private IP pinned onto HTTPS request must be rejected.
        let mut https_private = base_local_req(443);
        https_private.url = "https://api.example.com/v1/chat/completions".to_string();
        https_private.host = "api.example.com".to_string();
        https_private.is_https = true;
        https_private.resolved_addrs =
            vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 443)];
        assert!(complete(&https_private).is_err());

        // Non-ASCII / control-char header must be rejected without leaking the secret in the error.
        let mut bad_key = base_local_req(443);
        bad_key.headers = vec![(
            "x-api-key".to_string(),
            "sk-secret-\u{200B}leak".to_string(),
        )];
        let k_err = complete(&bad_key).unwrap_err();
        assert!(!k_err.contains("sk-secret"), "{k_err}");

        // GET /v1/models roundtrip with Anthropic headers
        let models_body =
            r#"{"data":[{"id":"claude-sonnet-4-6","display_name":"Claude Sonnet 4.6"}]}"#;
        let models_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            models_body.len(),
            models_body
        );
        let (m_port, m_handle) = spawn_once(models_resp);
        let get_req = CopilotLlmRequest {
            method: HttpMethod::Get,
            url: format!("http://127.0.0.1:{m_port}/v1/models"),
            host: "127.0.0.1".to_string(),
            port: m_port,
            path: "/v1/models".to_string(),
            is_https: false,
            resolved_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), m_port)],
            headers: vec![
                ("x-api-key".to_string(), "ant-key".to_string()),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
            ],
            body_json: String::new(),
            cancel: CancelHandle::default(),
            stream: false,
        };
        let get_out = complete(&get_req).unwrap();
        let get_cap = m_handle.join().unwrap();
        assert_eq!(get_out, models_body);
        assert!(get_cap.starts_with("GET /v1/models HTTP/1.1"));
        assert!(get_cap.contains("x-api-key: ant-key"));
        assert!(get_cap.contains("anthropic-version: 2023-06-01"));
    }

    /// A server that accepts the connection and never answers; `accepted` fires once it is connected.
    fn spawn_silent_server() -> (u16, std::sync::mpsc::Receiver<()>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = tx.send(());
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let mut buf = [0u8; 4096];
            while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
        });
        (port, rx, handle)
    }

    #[test]
    fn cancel_unblocks_a_loopback_request_that_never_gets_an_answer() {
        let (port, accepted, server) = spawn_silent_server();
        let req = base_local_req(port);
        let cancel = req.cancel.clone();
        let worker = thread::spawn(move || complete(&req));
        accepted.recv_timeout(Duration::from_secs(5)).unwrap();
        let started = std::time::Instant::now();
        cancel.cancel();
        let err = worker.join().unwrap().unwrap_err();
        assert!(err.contains("취소"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(5));
        server.join().unwrap();

        let done = base_local_req(1);
        done.cancel.cancel();
        assert!(
            complete(&done).unwrap_err().contains("취소"),
            "a cancelled request never connects"
        );
    }

    #[test]
    fn cancel_unblocks_a_tls_handshake_through_the_connector_hook() {
        let (port, accepted, server) = spawn_silent_server();
        let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let cancel = CancelHandle::default();
        let tls = native_tls::TlsConnector::new().unwrap();
        let cancel_worker = cancel.clone();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            let outcome = connect_tls_cancellable(&tls, "example.com", client, &cancel_worker);
            let _ = done_tx.send(outcome.err());
        });
        accepted.recv_timeout(Duration::from_secs(5)).unwrap();
        // The handshake waits for a server hello that never comes.
        assert!(done_rx.recv_timeout(Duration::from_millis(300)).is_err());
        cancel.cancel();
        let err = done_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .expect("cancelled handshake must fail");
        assert!(err.contains("취소"), "{err}");
        worker.join().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn a_streamed_answer_reaches_the_sink_in_pieces_and_is_still_returned_whole() {
        let body = "data: {\"a\":1}\n\ndata: [DONE]\n\n";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (port, handle) = spawn_once(resp);
        let mut req = base_local_req(port);
        req.stream = true;
        let mut pieces = Vec::new();
        let mut sink = |chunk: &[u8]| {
            pieces.push(chunk.to_vec());
            true
        };
        let out = complete_stream(&req, &mut sink).unwrap();
        let captured = handle.join().unwrap();
        assert_eq!(out, body);
        assert_eq!(pieces.concat(), body.as_bytes());
        assert!(captured
            .to_ascii_lowercase()
            .contains("accept: text/event-stream"));
    }

    #[test]
    fn a_stream_the_sink_stops_ends_with_the_stop_reason() {
        let body = "data: x\n\n".repeat(50);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (port, handle) = spawn_once(resp);
        let mut req = base_local_req(port);
        req.stream = true;
        let err = complete_stream(&req, &mut |_| false).unwrap_err();
        let _ = handle.join();
        assert!(err.contains("멈췄습니다"), "{err}");
    }

    struct MemoryStream<R>(R);

    impl<R: std::io::Read> std::io::Read for MemoryStream<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl<R> Write for MemoryStream<R> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<R: std::io::Read> WireStream for MemoryStream<R> {}

    #[test]
    fn url_fields_must_match_parsed_url_and_reject_crlf() {
        let mut host_mismatch = base_local_req(11434);
        host_mismatch.host = "evil.example".to_string();
        assert!(validate_request_guards(&host_mismatch).is_err());

        let mut port_mismatch = base_local_req(11434);
        port_mismatch.port = 11435;
        assert!(validate_request_guards(&port_mismatch).is_err());

        let mut path_mismatch = base_local_req(11434);
        path_mismatch.path = "/v1/other".to_string();
        assert!(validate_request_guards(&path_mismatch).is_err());

        let mut crlf_path = base_local_req(11434);
        crlf_path.path = "/v1/chat\r\nX-Injected: 1".to_string();
        assert!(validate_request_guards(&crlf_path).is_err());

        let mut crlf_host = base_local_req(11434);
        crlf_host.host = "127.0.0.1\r\nX-Injected: 1".to_string();
        assert!(validate_request_guards(&crlf_host).is_err());

        let mut ipv6_expanded = base_local_req(11434);
        ipv6_expanded.url = "http://[0:0:0:0:0:0:0:1]:11434/v1/chat/completions".to_string();
        ipv6_expanded.host = "0:0:0:0:0:0:0:1".to_string();
        ipv6_expanded.resolved_addrs =
            vec![SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 11434)];
        assert!(validate_request_guards(&ipv6_expanded).is_ok());
    }

    #[test]
    fn the_wire_exchange_stops_at_the_ceiling_and_hands_pieces_to_the_sink() {
        let mut resp = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        resp.resize(resp.len() + MAX_LLM_RESPONSE_BYTES + 10_000, b'x');
        let mut stream = MemoryStream(std::io::Cursor::new(resp));
        let mut req = base_local_req(11434);
        req.stream = true;
        let mut seen = 0usize;
        let mut sink = |chunk: &[u8]| {
            seen += chunk.len();
            true
        };
        let err = exchange_http_over_stream(&mut stream, &req, None, Some(&mut sink)).unwrap_err();
        assert!(err.to_string().contains("512 KiB"), "{err}");
        assert!(
            seen <= MAX_LLM_RESPONSE_BYTES,
            "no piece over the ceiling reaches the page: {seen}"
        );

        let mut ok_stream = MemoryStream(std::io::Cursor::new(
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec(),
        ));
        let stopped =
            exchange_http_over_stream(&mut ok_stream, &req, None, Some(&mut |_: &[u8]| false))
                .unwrap_err();
        assert!(
            matches!(
                stopped,
                easyoffice_formats::EasyOfficeError::InvalidArgument(ref msg)
                    if msg == STREAM_STOPPED_MESSAGE
            ),
            "{stopped}"
        );
    }

    #[test]
    fn a_stream_past_its_total_limit_ends_even_while_data_keeps_coming() {
        // 조각이 끊기지 않고 계속 와도(유휴 타임아웃에 걸리지 않아도) 전체 상한을 넘으면 끝낸다.
        let header = std::io::Cursor::new(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec());
        let endless = std::io::Read::chain(header, std::io::repeat(b'x'));
        let mut stream = MemoryStream(endless);
        let mut req = base_local_req(11434);
        req.stream = true;
        let expired = StreamIoConfig {
            user_agent: None,
            idle_limit: Duration::from_secs(60),
            total_limit: Duration::ZERO,
            retry_on_timeout: false,
        };
        let err = exchange_http_over_stream_with_config(
            &mut stream,
            &req,
            expired,
            Some(&mut |_: &[u8]| true),
        )
        .unwrap_err();
        assert!(err.to_string().contains("허용 시간"), "{err}");

        let mut ok_stream = MemoryStream(std::io::Cursor::new(
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec(),
        ));
        let generous = StreamIoConfig {
            user_agent: None,
            idle_limit: Duration::from_secs(60),
            total_limit: Duration::from_secs(60),
            retry_on_timeout: false,
        };
        let body =
            exchange_http_over_stream_with_config(&mut ok_stream, &req, generous, None).unwrap();
        assert_eq!(body, "abc");
    }

    #[test]
    fn bracketed_ipv6_host_is_stripped_for_tls_sni_and_matches_request_guards() {
        assert_eq!(
            strip_ipv6_brackets("[2001:4860:4860::8888]"),
            "2001:4860:4860::8888"
        );
        assert_eq!(strip_ipv6_brackets("api.example.com"), "api.example.com");

        let mut req = base_local_req(443);
        req.is_https = true;
        req.url = "https://[2001:4860:4860::8888]/v1/chat/completions".to_string();
        req.host = "[2001:4860:4860::8888]".to_string();
        req.resolved_addrs = vec![SocketAddr::new(
            "2001:4860:4860::8888".parse::<IpAddr>().unwrap(),
            443,
        )];
        assert!(validate_request_guards(&req).is_ok());
        assert_eq!(strip_ipv6_brackets(&req.host), "2001:4860:4860::8888");

        // Oversized request headers (> 16 KiB) must fail in validate_request_guards before TCP/TLS.
        req.headers = vec![(
            "Authorization".to_string(),
            format!("Bearer secret-{}", "a".repeat(20_000)),
        )];
        let err = validate_request_guards(&req).unwrap_err();
        assert!(err.contains("허용 상한"), "{err}");
        assert!(!err.contains("secret-"), "{err}");
    }
}
