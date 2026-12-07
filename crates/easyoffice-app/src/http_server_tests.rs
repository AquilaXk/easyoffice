use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

#[test]
fn test_parse_ipc_http_body_unicode_escapes_and_host_origin_guards() {
    let json =
        r#"{"command":"evaluate_sheet","payload":"\uAC00\uB098\uB2E4\uD83D\uDE00\/A1=10\nB1=20"}"#;
    let (cmd, payload) = parse_ipc_http_body(json).unwrap();
    assert_eq!(cmd, "evaluate_sheet");
    assert_eq!(payload, "가나다😀/A1=10\nB1=20");

    let nested = r#"{"command":"evaluate_sheet","payload":{"sheet":"Sheet1","cells":[{"cell":"A1","value":42}],"expr":"A1"}}"#;
    let (nested_cmd, nested_payload) = parse_ipc_http_body(nested).unwrap();
    assert_eq!(nested_cmd, "evaluate_sheet");
    let dispatched = EasyOfficeIpcRouter::dispatch(&nested_cmd, &nested_payload).unwrap();
    assert!(dispatched.contains("\"value\":\"42\""));

    assert!(parse_ipc_http_body(r#"{"command":"scrub_pii","payload":"\ud83d"}"#).is_err());
    assert!(parse_ipc_http_body(r#"{"command":"evaluate_sheet","command":"dup"}"#).is_err());
    assert!(is_allowed_host("127.0.0.1:8787", 8787));
    assert!(is_allowed_host("[::1]:8787", 8787));
    assert!(is_allowed_host("[::1]", 8787));
    assert!(!is_allowed_host("evil.example.com", 8787));
    assert!(is_allowed_origin("http://localhost:8787/", 8787));
    assert!(is_allowed_origin("http://[::1]:8787/", 8787));
    assert!(!is_allowed_origin("http://evil.example.com", 8787));
}

#[test]
fn requests_without_host_header_are_forbidden() {
    let headers = RequestHeaders {
        host: None,
        origin: None,
        content_length: 0,
        ipc_marker: false,
        wants_close: false,
    };
    let get_msg = forbidden_header_message(&headers, "GET", "/", 8787);
    assert!(
        get_msg.is_some_and(|m| m.contains("허용되지 않은 Host 헤더")),
        "missing Host header must be rejected for GET: {get_msg:?}"
    );

    let post_headers = RequestHeaders {
        host: None,
        origin: Some("http://127.0.0.1:8787".to_string()),
        content_length: 0,
        ipc_marker: true,
        wants_close: false,
    };
    let post_msg = forbidden_header_message(&post_headers, "POST", "/api/ipc", 8787);
    assert!(
        post_msg.is_some_and(|m| m.contains("허용되지 않은 Host 헤더")),
        "missing Host header must be rejected for POST /api/ipc: {post_msg:?}"
    );

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let server_stop = Arc::clone(&stop);
    let handle = std::thread::spawn(move || serve_http_on_listener(listener, server_stop));

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();

    stop.store(true, Ordering::Release);
    handle.join().unwrap();

    assert!(resp.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{resp}");
    assert!(resp.contains("허용되지 않은 Host 헤더"), "{resp}");
}

fn read_one_http_response(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "unexpected EOF before HTTP headers");
        let before = raw.len();
        raw.extend_from_slice(&buf[..n]);
        if let Some(end) = header_end_after(&raw, before) {
            break end;
        }
    };
    let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let content_len = head
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().unwrap())
        })
        .unwrap_or(0);
    while raw.len() < header_end + content_len {
        let n = stream.read(&mut buf).unwrap();
        assert!(n > 0, "unexpected EOF before HTTP body");
        raw.extend_from_slice(&buf[..n]);
    }
    (head, raw[header_end..header_end + content_len].to_vec())
}

#[test]
fn static_get_reuses_http11_keep_alive_and_revalidates_host_per_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let server_stop = Arc::clone(&stop);
    let handle = std::thread::spawn(move || serve_http_on_listener(listener, server_stop));

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();

    // 1st static GET keeps the connection open.
    let req1 = format!("GET /tokens.css HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    stream.write_all(req1.as_bytes()).unwrap();
    let (head1, body1) = read_one_http_response(&mut stream);
    assert!(head1.starts_with("HTTP/1.1 200 OK\r\n"), "{head1}");
    assert!(head1.contains("Connection: keep-alive\r\n"), "{head1}");
    assert!(!body1.is_empty());

    // 2nd static GET succeeds on the same TCP socket.
    let req2 = format!("GET /styles.css HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    stream.write_all(req2.as_bytes()).unwrap();
    let (head2, body2) = read_one_http_response(&mut stream);
    assert!(head2.starts_with("HTTP/1.1 200 OK\r\n"), "{head2}");
    assert!(head2.contains("Connection: keep-alive\r\n"), "{head2}");
    assert!(!body2.is_empty());

    // 3rd request with bad Host on the reused socket is still rejected 403 and closes.
    let req3 = "GET / HTTP/1.1\r\nHost: evil.example.com\r\n\r\n";
    stream.write_all(req3.as_bytes()).unwrap();
    let mut rest = String::new();
    stream.read_to_string(&mut rest).unwrap();
    assert!(rest.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{rest}");
    assert!(rest.contains("Connection: close\r\n"), "{rest}");

    stop.store(true, Ordering::Release);
    handle.join().unwrap();
}

#[test]
fn connection_close_and_pipelined_or_post_requests_never_keep_alive() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let server_stop = Arc::clone(&stop);
    let handle = std::thread::spawn(move || serve_http_on_listener(listener, server_stop));

    // Pipelined bytes after a GET must force Connection: close.
    let mut pipe = TcpStream::connect(("127.0.0.1", port)).unwrap();
    pipe.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let pipelined = format!(
        "GET /tokens.css HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\nGET /styles.css HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    );
    pipe.write_all(pipelined.as_bytes()).unwrap();
    let mut pipe_resp = String::new();
    pipe.read_to_string(&mut pipe_resp).unwrap();
    assert!(pipe_resp.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(pipe_resp.contains("Connection: close\r\n"));

    // Explicit Connection: close is honored.
    let mut explicit = TcpStream::connect(("127.0.0.1", port)).unwrap();
    explicit
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let close_req =
        format!("GET /tokens.css HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    explicit.write_all(close_req.as_bytes()).unwrap();
    let mut close_resp = String::new();
    explicit.read_to_string(&mut close_resp).unwrap();
    assert!(close_resp.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(close_resp.contains("Connection: close\r\n"));

    // POST /api/ipc never keeps alive even without Connection: close.
    let body = r#"{"command":"evaluate_sheet","payload":{"sheet":"Sheet1","cells":[{"cell":"A1","value":42}],"expr":"A1"}}"#;
    let post_req = format!(
        "POST /api/ipc HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nX-EasyOffice-Ipc: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let mut post_stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    post_stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    post_stream.write_all(post_req.as_bytes()).unwrap();
    let mut post_resp = String::new();
    post_stream.read_to_string(&mut post_resp).unwrap();
    assert!(post_resp.starts_with("HTTP/1.1 200 OK\r\n"), "{post_resp}");
    assert!(post_resp.contains("Connection: close\r\n"), "{post_resp}");

    stop.store(true, Ordering::Release);
    handle.join().unwrap();
}
