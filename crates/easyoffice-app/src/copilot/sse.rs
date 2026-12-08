//! Clean-room WHATWG HTML Standard §9.2.6 Server-Sent Events (EventSource) streaming parser.
//!
//! Decodes incremental byte chunks across arbitrary UTF-8 and CRLF boundaries with a Fail-Closed
//! per-event and per-line byte ceiling (`MAX_LLM_RESPONSE_BYTES`).

use super::types::MAX_LLM_RESPONSE_BYTES;

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// One dispatched SSE message event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseMessage {
    pub event: String,
    pub data: String,
}

/// Error returned when a single SSE line or buffered event exceeds the byte ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SseLimitExceeded;

/// Incremental WHATWG §9.2.6 EventSource decoder with strict memory bounds.
pub struct SseParser {
    max_event_bytes: usize,
    bom_checked: bool,
    bom_buf: [u8; 3],
    bom_len: usize,
    pending_cr: bool,
    line_buf: Vec<u8>,
    event_type: String,
    data_buf: String,
    has_data: bool,
    failed: bool,
}

impl Default for SseParser {
    fn default() -> Self {
        Self::new()
    }
}

impl SseParser {
    pub fn new() -> Self {
        Self::with_limit(MAX_LLM_RESPONSE_BYTES)
    }

    pub fn with_limit(max_event_bytes: usize) -> Self {
        Self {
            max_event_bytes,
            bom_checked: false,
            bom_buf: [0; 3],
            bom_len: 0,
            pending_cr: false,
            line_buf: Vec::new(),
            event_type: String::new(),
            data_buf: String::new(),
            has_data: false,
            failed: false,
        }
    }

    /// Consumes `chunk`, invoking `on_message` for each completed SSE message event.
    ///
    /// Stops early if `on_message` returns `false`.
    pub fn push<F>(&mut self, chunk: &[u8], mut on_message: F) -> Result<(), SseLimitExceeded>
    where
        F: FnMut(SseMessage) -> bool,
    {
        if self.failed {
            return Err(SseLimitExceeded);
        }
        let mut idx = 0usize;
        if !self.bom_checked {
            while idx < chunk.len() && !self.bom_checked {
                let byte = chunk[idx];
                if byte == UTF8_BOM[self.bom_len] {
                    self.bom_buf[self.bom_len] = byte;
                    self.bom_len += 1;
                    idx += 1;
                    if self.bom_len == UTF8_BOM.len() {
                        self.bom_len = 0;
                        self.bom_checked = true;
                    }
                } else {
                    self.bom_checked = true;
                    let prefix_len = self.bom_len;
                    self.bom_len = 0;
                    let prefix = self.bom_buf;
                    if !self.process_bytes(&prefix[..prefix_len], &mut on_message)? {
                        return Ok(());
                    }
                }
            }
            if !self.bom_checked {
                return Ok(());
            }
        }
        let _ = self.process_bytes(&chunk[idx..], &mut on_message)?;
        Ok(())
    }

    fn process_bytes<F>(&mut self, bytes: &[u8], on_message: &mut F) -> Result<bool, SseLimitExceeded>
    where
        F: FnMut(SseMessage) -> bool,
    {
        let mut pos = 0usize;
        while pos < bytes.len() {
            if self.pending_cr {
                self.pending_cr = false;
                if bytes[pos] == b'\n' {
                    pos += 1;
                    continue;
                }
            }
            let remaining = &bytes[pos..];
            let next_eol = remaining
                .iter()
                .position(|&b| b == b'\n' || b == b'\r');
            match next_eol {
                Some(rel) => {
                    self.append_line_bytes(&remaining[..rel])?;
                    let delim = remaining[rel];
                    pos += rel + 1;
                    if delim == b'\r' {
                        if pos < bytes.len() && bytes[pos] == b'\n' {
                            pos += 1;
                        } else if pos == bytes.len() {
                            self.pending_cr = true;
                        }
                    }
                    if let Some(msg) = self.finish_line()? {
                        if !on_message(msg) {
                            return Ok(false);
                        }
                    }
                }
                None => {
                    self.append_line_bytes(remaining)?;
                    break;
                }
            }
        }
        Ok(true)
    }

    fn append_line_bytes(&mut self, slice: &[u8]) -> Result<(), SseLimitExceeded> {
        if self.line_buf.len().saturating_add(slice.len()) > self.max_event_bytes {
            self.failed = true;
            self.line_buf.clear();
            return Err(SseLimitExceeded);
        }
        self.line_buf.extend_from_slice(slice);
        Ok(())
    }

    fn finish_line(&mut self) -> Result<Option<SseMessage>, SseLimitExceeded> {
        if self.line_buf.is_empty() {
            if !self.has_data {
                self.event_type.clear();
                return Ok(None);
            }
            self.has_data = false;
            let event = if self.event_type.is_empty() {
                "message".to_string()
            } else {
                std::mem::take(&mut self.event_type)
            };
            let data = std::mem::take(&mut self.data_buf);
            return Ok(Some(SseMessage { event, data }));
        }

        let mut raw = std::mem::take(&mut self.line_buf);
        let result = {
            let line = String::from_utf8_lossy(&raw);
            self.apply_line(&line)
        };
        raw.clear();
        self.line_buf = raw;
        result?;
        Ok(None)
    }

    fn apply_line(&mut self, line: &str) -> Result<(), SseLimitExceeded> {
        if line.starts_with(':') {
            return Ok(());
        }
        let (field, value) = match line.split_once(':') {
            Some((name, raw)) => (name, raw.strip_prefix(' ').unwrap_or(raw)),
            None => (line, ""),
        };
        match field {
            "event" => {
                if value
                    .len()
                    .saturating_add(self.data_buf.len())
                    > self.max_event_bytes
                {
                    self.failed = true;
                    return Err(SseLimitExceeded);
                }
                self.event_type.clear();
                self.event_type.push_str(value);
            }
            "data" => {
                let extra = value.len().saturating_add(usize::from(self.has_data));
                let next_total = self
                    .data_buf
                    .len()
                    .saturating_add(extra)
                    .saturating_add(self.event_type.len());
                if next_total > self.max_event_bytes {
                    self.failed = true;
                    return Err(SseLimitExceeded);
                }
                if self.has_data {
                    self.data_buf.push('\n');
                }
                self.data_buf.push_str(value);
                self.has_data = true;
            }
            // `id`, `retry`, and unrecognized fields are ignored by the LLM stream consumer.
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(input: &[u8]) -> Result<Vec<SseMessage>, SseLimitExceeded> {
        let mut parser = SseParser::new();
        let mut out = Vec::new();
        parser.push(input, |msg| {
            out.push(msg);
            true
        })?;
        Ok(out)
    }

    #[test]
    fn parses_multiline_data_custom_event_and_single_leading_space() {
        let raw = b"event: delta\ndata:  kept-space\ndata: second\n\ndata:\n\n";
        let events = collect(raw).unwrap();
        assert_eq!(
            events,
            vec![
                SseMessage {
                    event: "delta".to_string(),
                    data: " kept-space\nsecond".to_string(),
                },
                SseMessage {
                    event: "message".to_string(),
                    data: String::new(),
                },
            ]
        );
    }

    #[test]
    fn handles_utf8_bom_comments_mixed_line_endings_and_bytewise_splits() {
        let raw = "\u{FEFF}: keepalive\r\nevent: ping\r\n\r\nid: 9\rretry: 1000\rdata: 하나\r\ndata: 둘\r\n\r\n";
        let whole = collect(raw.as_bytes()).unwrap();
        let mut bytewise = Vec::new();
        let mut parser = SseParser::new();
        for b in raw.as_bytes() {
            parser
                .push(std::slice::from_ref(b), |msg| {
                    bytewise.push(msg);
                    true
                })
                .unwrap();
        }
        let expected = vec![SseMessage {
            event: "message".to_string(),
            data: "하나\n둘".to_string(),
        }];
        assert_eq!(whole, expected);
        assert_eq!(bytewise, expected);
    }

    #[test]
    fn partial_bom_prefix_is_preserved_as_normal_data() {
        let mut parser = SseParser::new();
        let mut out = Vec::new();
        // Starts with 0xEF 0xBB then a non-BOM byte: must not drop those bytes.
        parser
            .push(b"\xEF", |m| {
                out.push(m);
                true
            })
            .unwrap();
        parser
            .push(b":ignored\ndata: ok\n\n", |m| {
                out.push(m);
                true
            })
            .unwrap();
        assert_eq!(
            out,
            vec![SseMessage {
                event: "message".to_string(),
                data: "ok".to_string(),
            }]
        );
    }

    #[test]
    fn enforces_fail_closed_limits_on_long_lines_and_blank_data_floods() {
        let mut parser = SseParser::with_limit(64);
        assert_eq!(
            parser.push(&vec![b'a'; 65], |_| true),
            Err(SseLimitExceeded)
        );
        // Once failed, subsequent pushes stay failed.
        assert_eq!(parser.push(b"data: ok\n\n", |_| true), Err(SseLimitExceeded));

        let mut blank_flood = SseParser::with_limit(32);
        let flood = "data\n".repeat(40);
        assert_eq!(
            blank_flood.push(flood.as_bytes(), |_| true),
            Err(SseLimitExceeded)
        );
    }
}
