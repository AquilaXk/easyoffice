use super::*;
use crate::copilot::cancel::CancelHandle;
use std::cell::RefCell;

struct ScriptedStream {
    reads: Vec<Vec<u8>>,
    idx: usize,
    written: Vec<u8>,
    clamped_timeouts: RefCell<Vec<Duration>>,
    clamped_write_timeouts: RefCell<Vec<Duration>>,
}

impl ScriptedStream {
    fn new(reads: Vec<Vec<u8>>) -> Self {
        Self {
            reads,
            idx: 0,
            written: Vec::new(),
            clamped_timeouts: RefCell::new(Vec::new()),
            clamped_write_timeouts: RefCell::new(Vec::new()),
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

impl WireStream for ScriptedStream {
    fn clamp_read_timeout(&self, timeout: Duration) {
        self.clamped_timeouts.borrow_mut().push(timeout);
    }

    fn clamp_write_timeout(&self, timeout: Duration) {
        self.clamped_write_timeouts.borrow_mut().push(timeout);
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
    let mut resp = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    resp.resize(resp.len() + MAX_LLM_RESPONSE_BYTES + 128, b'a');
    let mut s = ScriptedStream::new(resp.chunks(4096).map(<[u8]>::to_vec).collect());
    let mut delivered = 0usize;
    let mut sink = |chunk: &[u8]| {
        delivered += chunk.len();
        true
    };
    let err =
        exchange_http_over_stream(&mut s, &sample_req(true), None, Some(&mut sink)).unwrap_err();
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
    assert!(delivered <= MAX_LLM_RESPONSE_BYTES, "{delivered}");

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
    let err2 =
        exchange_http_over_stream(&mut s2, &sample_req(true), None, Some(&mut sink2)).unwrap_err();
    assert!(matches!(err2, EasyOfficeError::ResourceBudgetExceeded(_)));
    assert!(delivered2 <= MAX_LLM_RESPONSE_BYTES, "{delivered2}");
}

#[test]
fn premature_eof_and_conflicting_content_length_are_rejected() {
    let mut short = ScriptedStream::new(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".to_vec()
    ]);
    let err = exchange_http_over_stream(&mut short, &sample_req(false), None, None).unwrap_err();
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
    let out = exchange_http_over_stream(&mut s, &sample_req(true), Some("Test/1"), Some(&mut sink))
        .unwrap();
    assert_eq!(out, "hello world");
    assert_eq!(seen, b"hello world");
    assert!(String::from_utf8_lossy(&s.written).contains("User-Agent: Test/1"));
}

#[test]
fn non_2xx_errors_and_strict_framing_boundaries_fail_closed() {
    let mut big_500 = ScriptedStream::new(vec![
        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 9999999\r\n\r\nerr".to_vec(),
    ]);
    let e500 = exchange_http_over_stream(&mut big_500, &sample_req(false), None, None).unwrap_err();
    assert!(e500.to_string().contains("HTTP 500"), "{e500}");

    let mut short_401 = ScriptedStream::new(vec![
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 50\r\n\r\n".to_vec(),
    ]);
    let e401 =
        exchange_http_over_stream(&mut short_401, &sample_req(false), None, None).unwrap_err();
    assert!(e401.to_string().contains("HTTP 401"), "{e401}");

    for bad in [
        b"HTTP/1.1 200 OK\r\nContent-Length: +3\r\n\r\nabc".as_slice(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nabc".as_slice(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
            .as_slice(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+3\r\nabc\r\n0\r\n\r\n".as_slice(),
    ] {
        let mut s = ScriptedStream::new(vec![bad.to_vec()]);
        assert!(exchange_http_over_stream(&mut s, &sample_req(false), None, None).is_err());
    }

    let mut exact =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {MAX_LLM_RESPONSE_BYTES}\r\n\r\n").into_bytes();
    exact.resize(exact.len() + MAX_LLM_RESPONSE_BYTES, b'z');
    let mut s_exact = ScriptedStream::new(vec![exact]);
    assert_eq!(
        exchange_http_over_stream(&mut s_exact, &sample_req(false), None, None)
            .unwrap()
            .len(),
        MAX_LLM_RESPONSE_BYTES
    );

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

#[test]
fn wire_entry_points_validate_crlf_headers_and_request_size_before_io() {
    let ok_resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec();

    // CR/LF in path, host, headers, or user_agent must fail before writing any wire bytes.
    let mut bad_path = sample_req(false);
    bad_path.path = "/v1/chat\r\nX-Injected: 1".to_string();
    let mut s1 = ScriptedStream::new(vec![ok_resp.clone()]);
    assert!(matches!(
        exchange_http_over_stream(&mut s1, &bad_path, None, None),
        Err(EasyOfficeError::SecurityViolation(_))
    ));
    assert!(s1.written.is_empty());
    assert!(matches!(
        send_local_http(&bad_path),
        Err(EasyOfficeError::SecurityViolation(_))
    ));

    let mut bad_host = sample_req(false);
    bad_host.host = "127.0.0.1\r\nHost: evil".to_string();
    let mut s2 = ScriptedStream::new(vec![ok_resp.clone()]);
    assert!(matches!(
        exchange_http_over_stream(&mut s2, &bad_host, None, None),
        Err(EasyOfficeError::SecurityViolation(_))
    ));
    assert!(s2.written.is_empty());
    assert!(matches!(
        send_local_http_streaming(&bad_host, None),
        Err(EasyOfficeError::SecurityViolation(_))
    ));

    let mut bad_hdr = sample_req(false);
    bad_hdr.headers = vec![("x-api-key".to_string(), "ok\r\nX-Bad: 1".to_string())];
    let mut s3 = ScriptedStream::new(vec![ok_resp.clone()]);
    assert!(matches!(
        exchange_http_over_stream(&mut s3, &bad_hdr, None, None),
        Err(EasyOfficeError::SecurityViolation(_))
    ));
    assert!(s3.written.is_empty());

    let mut s4 = ScriptedStream::new(vec![ok_resp.clone()]);
    assert!(matches!(
        exchange_http_over_stream(
            &mut s4,
            &sample_req(false),
            Some("EasyOffice/1\r\nX: y"),
            None
        ),
        Err(EasyOfficeError::SecurityViolation(_))
    ));
    assert!(s4.written.is_empty());

    // Oversized request body (> 512 KiB) must fail closed before writing or connecting.
    let mut huge = sample_req(false);
    huge.body_json = "x".repeat(MAX_LLM_REQUEST_BYTES + 1);
    let mut s5 = ScriptedStream::new(vec![ok_resp]);
    assert!(matches!(
        exchange_http_over_stream(&mut s5, &huge, None, None),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    assert!(s5.written.is_empty());
    assert!(matches!(
        send_local_http(&huge),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn read_timeout_is_clamped_to_remaining_total_limit_deadline() {
    // When idle_limit (60s) exceeds total_limit (5s), SO_RCVTIMEO must clamp to <= 5s.
    let mut s = ScriptedStream::new(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n".to_vec(),
        b"hello".to_vec(),
    ]);
    let cfg = StreamIoConfig {
        user_agent: None,
        idle_limit: Duration::from_secs(60),
        total_limit: Duration::from_secs(5),
        retry_on_timeout: false,
    };
    let out = exchange_http_over_stream_with_config(&mut s, &sample_req(true), cfg, None).unwrap();
    assert_eq!(out, "hello");
    let recorded = s.clamped_timeouts.borrow();
    assert!(!recorded.is_empty(), "clamp_read_timeout must be invoked");
    assert!(
        recorded.iter().all(|&d| d <= Duration::from_secs(5)),
        "read timeout exceeded total_limit: {recorded:?}"
    );

    // Deterministic unit checks on compute_read_timeout / should_update_read_timeout.
    let tls_cfg = StreamIoConfig {
        user_agent: None,
        idle_limit: Duration::from_secs(60),
        total_limit: Duration::from_secs(600),
        retry_on_timeout: false,
    };
    assert_eq!(
        compute_read_timeout(tls_cfg, Duration::from_secs(300)),
        Duration::from_secs(60)
    );
    assert_eq!(
        compute_read_timeout(tls_cfg, Duration::from_secs(12)),
        Duration::from_secs(12)
    );
    assert_eq!(
        compute_read_timeout(tls_cfg, Duration::from_micros(100)),
        MIN_SOCKET_READ_TIMEOUT
    );
    assert!(!should_update_read_timeout(
        Some(Duration::from_secs(60)),
        Duration::from_secs(60)
    ));
    assert!(should_update_read_timeout(
        Some(Duration::from_secs(60)),
        Duration::from_secs(58)
    ));
    let write_timeouts = s.clamped_write_timeouts.borrow();
    assert_eq!(write_timeouts.as_slice(), &[Duration::from_secs(5)]);
}

#[test]
fn zero_total_limit_writes_nothing_and_extreme_durations_do_not_panic() {
    let mut s_zero = ScriptedStream::new(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec()
    ]);
    let mut req = sample_req(true);
    req.headers = vec![("Authorization".to_string(), "Bearer top-secret".to_string())];
    let zero_cfg = StreamIoConfig {
        user_agent: None,
        idle_limit: Duration::from_secs(60),
        total_limit: Duration::ZERO,
        retry_on_timeout: false,
    };
    let err = exchange_http_over_stream_with_config(&mut s_zero, &req, zero_cfg, None).unwrap_err();
    assert!(err.to_string().contains("허용 시간"), "{err}");
    assert!(
        s_zero.written.is_empty(),
        "zero total_limit must fail before writing credentials onto the wire"
    );

    let mut s_max = ScriptedStream::new(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec()
    ]);
    let max_cfg = StreamIoConfig {
        user_agent: None,
        idle_limit: Duration::from_secs(60),
        total_limit: Duration::MAX,
        retry_on_timeout: false,
    };
    assert_eq!(
        exchange_http_over_stream_with_config(&mut s_max, &req, max_cfg, None).unwrap(),
        "ok"
    );
}

#[test]
fn wire_rejects_malformed_hosts_oversized_headers_and_non_loopback_local_http() {
    let ok_resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec();

    for bad_host in [
        "127.0.0.1/evil",
        "127.0.0.1@evil",
        "127.0.0.1:8080",
        "[::1",
        "[evil.com]",
        "evil.com?x=1",
    ] {
        let mut req = sample_req(false);
        req.host = bad_host.to_string();
        let mut s = ScriptedStream::new(vec![ok_resp.clone()]);
        assert!(
            matches!(
                exchange_http_over_stream(&mut s, &req, None, None),
                Err(EasyOfficeError::SecurityViolation(_))
            ),
            "{bad_host}"
        );
        assert!(s.written.is_empty(), "{bad_host}");
    }

    for good_host in [
        "::1",
        "[::1]",
        "2001:4860:4860::8888",
        "[2001:4860:4860::8888]",
    ] {
        let mut req = sample_req(false);
        req.host = good_host.to_string();
        let mut s = ScriptedStream::new(vec![ok_resp.clone()]);
        assert_eq!(
            exchange_http_over_stream(&mut s, &req, None, None).unwrap(),
            "ok",
            "{good_host}"
        );
    }

    // Oversized header (> 16 KiB) must fail closed before writing.
    let mut big_hdr = sample_req(false);
    big_hdr.headers = vec![(
        "Authorization".to_string(),
        format!("Bearer {}", "a".repeat(MAX_HTTP_HEADER_BYTES + 1)),
    )];
    let mut s_hdr = ScriptedStream::new(vec![ok_resp]);
    assert!(matches!(
        exchange_http_over_stream(&mut s_hdr, &big_hdr, None, None),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
    assert!(s_hdr.written.is_empty());

    // send_local_http* must refuse non-loopback IPs, port mismatches, and is_https=true before connecting.
    for (ip, port, is_https) in [
        (IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 11434, false),
        (IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)), 11434, false),
        (IpAddr::V4(Ipv4Addr::LOCALHOST), 11435, false),
        (IpAddr::V4(Ipv4Addr::LOCALHOST), 11434, true),
    ] {
        let mut req = sample_req(false);
        req.is_https = is_https;
        req.resolved_addrs = vec![SocketAddr::new(ip, port)];
        assert!(
            matches!(
                send_local_http(&req),
                Err(EasyOfficeError::SecurityViolation(_))
            ),
            "{ip}:{port} https={is_https}"
        );
    }
}
