//! OpenAI·Anthropic·Google Gemini 공식 스트리밍 명세 기반 SSE/JSON 배열 증분 파서 및 도구 호출 조립기.

use easyoffice_formats::{EasyOfficeError, StrictJsonValue};
use sse_core::{MessageEvent, SseDecoder, SseEvent};

use super::providers::extract_provider_completion_with_usage;
use super::schema::{synthesize_completion_from_tools, NativeToolInvocation};
use super::stream_reply::{extract_emit_reply_prefix, PlainJsonGuard};
use super::types::{ProviderKind, MAX_LLM_RESPONSE_BYTES, MAX_LLM_TOOL_CALLS};
use super::usage::TokenUsage;

#[derive(Debug, PartialEq, Eq)]
enum StreamAtom {
    Usage(TokenUsage),
    Text(String),
    Thinking(String),
    ToolStart { slot: usize, name: String },
    ToolArgs { slot: usize, fragment: String },
    FullToolCall { name: String, args_json: String },
    Error(String),
}

struct StreamFrame {
    atoms: Vec<StreamAtom>,
    has_error: bool,
}

impl StreamFrame {
    fn from_atoms(atoms: Vec<StreamAtom>) -> Self {
        let has_error = atoms.iter().any(|a| matches!(a, StreamAtom::Error(_)));
        Self { atoms, has_error }
    }
}

fn decode_frame(
    kind: ProviderKind,
    event_name: &str,
    root: &[(String, StrictJsonValue)],
) -> StreamFrame {
    let mut atoms = Vec::with_capacity(4);
    if let Some(err) = StrictJsonValue::get_field(root, "error") {
        let msg = err
            .as_object()
            .and_then(|o| StrictJsonValue::get_str(o, "message"))
            .or_else(|| err.as_str())
            .unwrap_or("모델 서버가 스트림 오류를 알렸습니다.");
        atoms.push(StreamAtom::Error(msg.to_string()));
        return StreamFrame::from_atoms(atoms);
    }
    if let Some(usage) = super::usage::extract_usage_from_root(kind, root) {
        atoms.push(StreamAtom::Usage(usage));
    }
    match kind {
        ProviderKind::Anthropic => parse_anthropic_atoms(root, event_name, &mut atoms),
        ProviderKind::Google => parse_gemini_atoms(root, &mut atoms),
        _ => parse_openai_atoms(root, &mut atoms),
    }
    StreamFrame::from_atoms(atoms)
}

fn parse_sse_frame(kind: ProviderKind, event: &MessageEvent) -> Option<StreamFrame> {
    if event.data.trim() == "[DONE]" {
        return Some(StreamFrame::from_atoms(Vec::new()));
    }
    let parsed = StrictJsonValue::parse(&event.data).ok()?;
    let root = parsed.as_object()?;
    Some(decode_frame(kind, event.event.as_ref(), root))
}

fn parse_openai_atoms(root: &[(String, StrictJsonValue)], atoms: &mut Vec<StreamAtom>) {
    let Some(first_choice) = StrictJsonValue::get_field(root, "choices")
        .and_then(StrictJsonValue::as_array)
        .and_then(|arr| arr.first())
        .and_then(StrictJsonValue::as_object)
    else {
        return;
    };
    let Some(payload) = StrictJsonValue::get_field(first_choice, "delta")
        .or_else(|| StrictJsonValue::get_field(first_choice, "message"))
        .and_then(StrictJsonValue::as_object)
    else {
        return;
    };
    if let Some(text) = StrictJsonValue::get_str(payload, "content").filter(|s| !s.is_empty()) {
        atoms.push(StreamAtom::Text(text.to_string()));
    }
    if let Some(thought) = StrictJsonValue::get_str(payload, "reasoning_content")
        .or_else(|| StrictJsonValue::get_str(payload, "reasoning"))
        .filter(|s| !s.is_empty())
    {
        atoms.push(StreamAtom::Thinking(thought.to_string()));
    }
    if let Some(calls) =
        StrictJsonValue::get_field(payload, "tool_calls").and_then(StrictJsonValue::as_array)
    {
        for entry in calls.iter().filter_map(StrictJsonValue::as_object) {
            let slot = StrictJsonValue::get_field(entry, "index")
                .and_then(StrictJsonValue::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0);
            if slot >= MAX_LLM_TOOL_CALLS {
                continue;
            }
            let Some(fn_obj) =
                StrictJsonValue::get_field(entry, "function").and_then(StrictJsonValue::as_object)
            else {
                continue;
            };
            if let Some(name) = StrictJsonValue::get_str(fn_obj, "name") {
                atoms.push(StreamAtom::ToolStart {
                    slot,
                    name: name.to_string(),
                });
            }
            if let Some(piece) =
                StrictJsonValue::get_str(fn_obj, "arguments").filter(|s| !s.is_empty())
            {
                atoms.push(StreamAtom::ToolArgs {
                    slot,
                    fragment: piece.to_string(),
                });
            }
        }
    }
}

fn parse_anthropic_atoms(
    root: &[(String, StrictJsonValue)],
    event_name: &str,
    atoms: &mut Vec<StreamAtom>,
) {
    let ev_type = StrictJsonValue::get_str(root, "type").unwrap_or(event_name);
    let block_idx = StrictJsonValue::get_field(root, "index")
        .and_then(StrictJsonValue::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    match ev_type {
        "content_block_start" if block_idx < MAX_LLM_TOOL_CALLS => {
            let Some(block) = StrictJsonValue::get_field(root, "content_block")
                .and_then(StrictJsonValue::as_object)
            else {
                return;
            };
            if StrictJsonValue::get_str(block, "type") == Some("tool_use") {
                if let Some(name) = StrictJsonValue::get_str(block, "name") {
                    atoms.push(StreamAtom::ToolStart {
                        slot: block_idx,
                        name: name.to_string(),
                    });
                }
            }
        }
        "content_block_delta" => {
            let Some(delta) =
                StrictJsonValue::get_field(root, "delta").and_then(StrictJsonValue::as_object)
            else {
                return;
            };
            match StrictJsonValue::get_str(delta, "type").unwrap_or("") {
                "text_delta" => {
                    if let Some(t) =
                        StrictJsonValue::get_str(delta, "text").filter(|s| !s.is_empty())
                    {
                        atoms.push(StreamAtom::Text(t.to_string()));
                    }
                }
                "thinking_delta" => {
                    if let Some(t) =
                        StrictJsonValue::get_str(delta, "thinking").filter(|s| !s.is_empty())
                    {
                        atoms.push(StreamAtom::Thinking(t.to_string()));
                    }
                }
                "input_json_delta" if block_idx < MAX_LLM_TOOL_CALLS => {
                    if let Some(piece) =
                        StrictJsonValue::get_str(delta, "partial_json").filter(|s| !s.is_empty())
                    {
                        atoms.push(StreamAtom::ToolArgs {
                            slot: block_idx,
                            fragment: piece.to_string(),
                        });
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn parse_gemini_atoms(root: &[(String, StrictJsonValue)], atoms: &mut Vec<StreamAtom>) {
    let Some(parts) = StrictJsonValue::get_field(root, "candidates")
        .and_then(StrictJsonValue::as_array)
        .and_then(|c| c.first())
        .and_then(StrictJsonValue::as_object)
        .and_then(|cand| StrictJsonValue::get_field(cand, "content"))
        .and_then(StrictJsonValue::as_object)
        .and_then(|content| StrictJsonValue::get_field(content, "parts"))
        .and_then(StrictJsonValue::as_array)
    else {
        return;
    };
    let mut call_count = 0usize;
    for part in parts.iter().filter_map(StrictJsonValue::as_object) {
        if let Some(txt) = StrictJsonValue::get_str(part, "text") {
            let thought = StrictJsonValue::get_field(part, "thought")
                .and_then(StrictJsonValue::as_bool)
                .unwrap_or(false);
            atoms.push(if thought {
                StreamAtom::Thinking(txt.to_string())
            } else {
                StreamAtom::Text(txt.to_string())
            });
        }
        if let Some(fc) =
            StrictJsonValue::get_field(part, "functionCall").and_then(StrictJsonValue::as_object)
        {
            if call_count < MAX_LLM_TOOL_CALLS {
                if let Some(name) = StrictJsonValue::get_str(fc, "name") {
                    let args_json = StrictJsonValue::get_field(fc, "args")
                        .map_or_else(|| "{}".to_string(), StrictJsonValue::to_json_string);
                    atoms.push(StreamAtom::FullToolCall {
                        name: name.to_string(),
                        args_json,
                    });
                    call_count += 1;
                }
            }
        }
    }
}

fn read_sse_frames(
    kind: ProviderKind,
    decoder: &mut SseDecoder,
    mut chunk: &[u8],
) -> Result<Vec<StreamFrame>, String> {
    let mut frames = Vec::new();
    while let Some(event) = decoder.next(&mut chunk) {
        let SseEvent::Message(msg) =
            event.map_err(|_| "SSE 이벤트 하나가 허용 크기를 넘었습니다.".to_string())?
        else {
            continue;
        };
        let Some(frame) = parse_sse_frame(kind, &msg) else {
            continue;
        };
        let failed = frame.has_error;
        frames.push(frame);
        if failed {
            break;
        }
    }
    Ok(frames)
}

#[derive(Default)]
enum ArrayScanPhase {
    #[default]
    SeekOpeningBracket,
    BetweenElements,
    InsideObject {
        cursor: usize,
        depth: usize,
        in_string: bool,
        escaped: bool,
    },
}

/// RFC 8259 JSON 배열 스트림(`[obj1, obj2]`)을 청크 경계에 걸쳐 재스캔 없이 O(N) 단일 패스로 추출한다.
#[derive(Default)]
struct JsonArrayReader {
    buffer: Vec<u8>,
    read_head: usize,
    phase: ArrayScanPhase,
    #[cfg(test)]
    examined: usize,
}

impl JsonArrayReader {
    fn maybe_compact(&mut self) {
        if self.read_head >= 4096 {
            self.buffer.drain(..self.read_head);
            self.read_head = 0;
        }
    }

    fn advance_delimiters(&mut self) {
        let mut idx = self.read_head;
        let len = self.buffer.len();
        if matches!(self.phase, ArrayScanPhase::SeekOpeningBracket) {
            while idx < len && self.buffer[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx < len {
                if self.buffer[idx] == b'[' {
                    idx += 1;
                }
                self.phase = ArrayScanPhase::BetweenElements;
            }
        }
        if matches!(self.phase, ArrayScanPhase::BetweenElements) {
            while idx < len {
                let b = self.buffer[idx];
                if b.is_ascii_whitespace() || b == b',' || b == b']' {
                    idx += 1;
                } else {
                    break;
                }
            }
        }
        self.read_head = idx;
        if self.read_head == self.buffer.len() {
            self.buffer.clear();
            self.read_head = 0;
        }
    }

    fn scan_current_object(&mut self) -> Option<usize> {
        let slice = &self.buffer[self.read_head..];
        let ArrayScanPhase::InsideObject {
            ref mut cursor,
            ref mut depth,
            ref mut in_string,
            ref mut escaped,
        } = self.phase
        else {
            return None;
        };
        #[cfg(test)]
        {
            self.examined += slice.len().saturating_sub(*cursor);
        }
        for (idx, &byte) in slice.iter().enumerate().skip(*cursor) {
            if *in_string {
                if *escaped {
                    *escaped = false;
                } else if byte == b'\\' {
                    *escaped = true;
                } else if byte == b'"' {
                    *in_string = false;
                }
                continue;
            }
            match byte {
                b'"' => *in_string = true,
                b'{' => *depth += 1,
                b'}' => {
                    *depth = depth.saturating_sub(1);
                    if *depth == 0 {
                        self.phase = ArrayScanPhase::BetweenElements;
                        return Some(idx + 1);
                    }
                }
                _ => {}
            }
        }
        *cursor = slice.len();
        None
    }

    fn push(&mut self, kind: ProviderKind, chunk: &[u8]) -> Result<Vec<StreamFrame>, &'static str> {
        self.maybe_compact();
        let active_len = self.buffer.len().saturating_sub(self.read_head);
        if active_len.saturating_add(chunk.len()) > MAX_LLM_RESPONSE_BYTES {
            return Err("모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.");
        }
        self.buffer.extend_from_slice(chunk);
        let mut frames = Vec::new();
        loop {
            if !matches!(self.phase, ArrayScanPhase::InsideObject { .. }) {
                self.advance_delimiters();
                if self.read_head >= self.buffer.len() {
                    break;
                }
                if self.buffer[self.read_head] != b'{' {
                    break;
                }
                self.phase = ArrayScanPhase::InsideObject {
                    cursor: 0,
                    depth: 0,
                    in_string: false,
                    escaped: false,
                };
            }
            let Some(obj_len) = self.scan_current_object() else {
                break;
            };
            let obj_bytes = &self.buffer[self.read_head..self.read_head + obj_len];
            let frame_opt = std::str::from_utf8(obj_bytes)
                .ok()
                .and_then(|txt| StrictJsonValue::parse(txt).ok())
                .and_then(|val| val.as_object().map(|obj| decode_frame(kind, "", obj)));
            self.read_head += obj_len;
            if let Some(frame) = frame_opt {
                let failed = frame.has_error;
                frames.push(frame);
                if failed {
                    break;
                }
            }
        }
        Ok(frames)
    }
}

fn sniff_first_payload_byte(buf: &[u8]) -> Option<u8> {
    const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
    let rest = if buf.starts_with(UTF8_BOM) {
        &buf[UTF8_BOM.len()..]
    } else if UTF8_BOM.starts_with(buf) {
        return None;
    } else {
        buf
    };
    rest.iter().copied().find(|b| !b.is_ascii_whitespace())
}

enum Wire {
    Auto(Vec<u8>),
    Sse(SseDecoder),
    JsonArray(JsonArrayReader),
    PlainJson(usize),
}

pub struct StreamAssembler {
    kind: ProviderKind,
    wire: Wire,
    text: String,
    reasoning: String,
    tool_slots: Vec<(usize, String, String)>,
    emit_reply_sent: usize,
    plain_guard: PlainJsonGuard,
    usage: TokenUsage,
    has_usage: bool,
    tool_bytes: usize,
    events: u32,
    failure: Option<String>,
}

impl StreamAssembler {
    pub fn new(kind: ProviderKind) -> Self {
        Self {
            kind,
            wire: Wire::Auto(Vec::new()),
            text: String::new(),
            reasoning: String::new(),
            tool_slots: Vec::new(),
            emit_reply_sent: 0,
            plain_guard: PlainJsonGuard::Undecided,
            usage: TokenUsage::default(),
            has_usage: false,
            tool_bytes: 0,
            events: 0,
            failure: None,
        }
    }

    fn apply_tool_start(&mut self, slot: usize, name: String) -> bool {
        let is_emit = name == "emit_copilot_turn";
        if let Some(existing) = self.tool_slots.iter_mut().find(|(s, _, _)| *s == slot) {
            if existing.1.is_empty() {
                existing.1 = name;
            }
            return existing.1 == "emit_copilot_turn";
        }
        if self.tool_slots.len() < MAX_LLM_TOOL_CALLS * 2 {
            self.tool_slots.push((slot, name, String::new()));
            return is_emit;
        }
        false
    }

    fn apply_tool_args(&mut self, slot: usize, fragment: String) -> bool {
        self.tool_bytes = self.tool_bytes.saturating_add(fragment.len());
        if let Some(existing) = self.tool_slots.iter_mut().find(|(s, _, _)| *s == slot) {
            existing.2.push_str(&fragment);
            return existing.1 == "emit_copilot_turn";
        }
        if self.tool_slots.len() < MAX_LLM_TOOL_CALLS * 2 {
            self.tool_slots.push((slot, String::new(), fragment));
        }
        false
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Option<String> {
        let frames = match &mut self.wire {
            Wire::Auto(pre) => {
                pre.extend_from_slice(chunk);
                if pre.len() > MAX_LLM_RESPONSE_BYTES {
                    Err("모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.".to_string())
                } else if let Some(first) = sniff_first_payload_byte(pre) {
                    let initial = std::mem::take(pre);
                    match first {
                        b'[' => {
                            let mut reader = JsonArrayReader::default();
                            let res = reader.push(self.kind, &initial).map_err(str::to_string);
                            self.wire = Wire::JsonArray(reader);
                            res
                        }
                        b'{' => {
                            self.wire = Wire::PlainJson(initial.len());
                            Ok(Vec::new())
                        }
                        _ => {
                            let mut decoder = SseDecoder::new();
                            let res = read_sse_frames(self.kind, &mut decoder, &initial);
                            self.wire = Wire::Sse(decoder);
                            res
                        }
                    }
                } else {
                    Ok(Vec::new())
                }
            }
            Wire::Sse(decoder) => read_sse_frames(self.kind, decoder, chunk),
            Wire::JsonArray(reader) => reader.push(self.kind, chunk).map_err(str::to_string),
            Wire::PlainJson(seen) => {
                *seen = seen.saturating_add(chunk.len());
                if *seen > MAX_LLM_RESPONSE_BYTES {
                    Err("모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.".to_string())
                } else {
                    Ok(Vec::new())
                }
            }
        };
        let mut added = String::new();
        let mut touched_emit = false;
        match frames {
            Ok(frames) => {
                'outer: for frame in frames {
                    self.events += 1;
                    for atom in frame.atoms {
                        match atom {
                            StreamAtom::Usage(u) => {
                                self.usage.merge_latest(u);
                                self.has_usage = true;
                            }
                            StreamAtom::Error(err) => {
                                self.failure = Some(err);
                                break 'outer;
                            }
                            StreamAtom::Thinking(t) => self.reasoning.push_str(&t),
                            StreamAtom::Text(t) => {
                                self.text.push_str(&t);
                                self.plain_guard.advance(&self.text, &t, &mut added);
                            }
                            StreamAtom::ToolStart { slot, name } => {
                                touched_emit |= self.apply_tool_start(slot, name);
                            }
                            StreamAtom::ToolArgs { slot, fragment } => {
                                touched_emit |= self.apply_tool_args(slot, fragment);
                            }
                            StreamAtom::FullToolCall { name, args_json } => {
                                self.tool_bytes = self.tool_bytes.saturating_add(args_json.len());
                                if self.tool_slots.len() < MAX_LLM_TOOL_CALLS * 2 {
                                    touched_emit |= name == "emit_copilot_turn";
                                    self.tool_slots.push((usize::MAX, name, args_json));
                                }
                            }
                        }
                    }
                }
            }
            Err(message) => self.failure = Some(message),
        }
        if touched_emit && self.text.trim().is_empty() {
            if let Some((_, _, args)) = self
                .tool_slots
                .iter()
                .find(|(_, name, _)| name == "emit_copilot_turn")
            {
                let prefix = extract_emit_reply_prefix(args);
                if let Some(new_slice) = prefix.get(self.emit_reply_sent..) {
                    if !new_slice.is_empty() {
                        added.push_str(new_slice);
                        self.emit_reply_sent = prefix.len();
                    }
                }
            }
        }
        if self
            .text
            .len()
            .saturating_add(self.reasoning.len())
            .saturating_add(self.tool_bytes)
            > MAX_LLM_RESPONSE_BYTES
        {
            self.failure = Some("모델 응답 크기가 허용 상한(512 KiB)을 초과했습니다.".to_string());
        }
        (self.failure.is_none() && !added.is_empty()).then_some(added)
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn finish(self, raw_body: &str) -> Result<(String, String), EasyOfficeError> {
        let (content, reasoning, _) = self.finish_with_usage(raw_body)?;
        Ok((content, reasoning))
    }

    pub fn finish_with_usage(
        self,
        raw_body: &str,
    ) -> Result<(String, String, Option<TokenUsage>), EasyOfficeError> {
        if let Some(message) = self.failure {
            return Err(EasyOfficeError::InvalidArgument(message));
        }
        if self.events == 0 {
            return extract_provider_completion_with_usage(self.kind, raw_body);
        }
        let invocations: Vec<NativeToolInvocation> = self
            .tool_slots
            .into_iter()
            .filter(|(_, name, _)| !name.is_empty())
            .map(|(_, name, args)| NativeToolInvocation {
                name,
                arguments_json: if args.trim().is_empty() {
                    "{}".to_string()
                } else {
                    args
                },
            })
            .collect();
        if self.text.is_empty() && invocations.is_empty() {
            return Err(EasyOfficeError::InvalidArgument(
                "모델 응답에서 메시지 본문을 찾을 수 없습니다.".to_string(),
            ));
        }
        let content = synthesize_completion_from_tools(self.text, &invocations);
        Ok((
            content,
            self.reasoning,
            self.has_usage.then_some(self.usage),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(kind: ProviderKind, parts: &[&str]) -> (StreamAssembler, Vec<String>) {
        let mut asm = StreamAssembler::new(kind);
        let shown = parts
            .iter()
            .filter_map(|p| asm.feed(p.as_bytes()))
            .collect();
        (asm, shown)
    }

    #[test]
    fn openai_deltas_arrive_in_order_and_the_reasoning_stays_apart() {
        let (asm, shown) = feed_all(
            ProviderKind::OpenAi,
            &[
                "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"생각\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"안\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"녕\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ],
        );
        assert_eq!(shown, ["안녕"]);
        assert_eq!(
            asm.finish("raw").unwrap(),
            ("안녕".to_string(), "생각".to_string())
        );
    }

    #[test]
    fn an_event_split_across_reads_is_read_once_it_is_whole() {
        let (asm, shown) = feed_all(
            ProviderKind::OpenAi,
            &[
                "data: {\"choices\":[{\"delta\":{\"con",
                "tent\":\"반쪽\"}}]}\n",
                "\n",
            ],
        );
        assert_eq!(shown, ["반쪽"]);
        assert_eq!(asm.finish("").unwrap().0, "반쪽");
    }

    #[test]
    fn anthropic_text_and_thinking_deltas() {
        let (asm, shown) = feed_all(
            ProviderKind::Anthropic,
            &[
                "event: message_start\ndata: {\"type\":\"message_start\"}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"음\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"답\"}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            ],
        );
        assert_eq!(shown, ["답"]);
        assert_eq!(
            asm.finish("").unwrap(),
            ("답".to_string(), "음".to_string())
        );
    }

    #[test]
    fn google_parts_split_thoughts_from_text() {
        let (asm, shown) = feed_all(
            ProviderKind::Google,
            &[
                "[{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"고민\",\"thought\":true},{\"text\":\"답\"}]}}]}\n",
                ",{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"변\"}]}}]}\n]",
            ],
        );
        assert_eq!(shown, ["답", "변"]);
        assert_eq!(
            asm.finish("").unwrap(),
            ("답변".to_string(), "고민".to_string())
        );
    }

    #[test]
    fn google_compact_comma_array_without_newlines_is_parsed() {
        let (asm, shown) = feed_all(
            ProviderKind::Google,
            &[
                "[{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"첫째\"}]}}]},{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"둘째\"}]}}]}]",
            ],
        );
        assert_eq!(shown, ["첫째둘째"]);
        assert_eq!(asm.finish("").unwrap().0, "첫째둘째");
    }

    #[test]
    fn a_google_object_split_across_reads_waits_for_its_end() {
        let whole = "[{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"완성\"}]}}]}\n]";
        let bytes = whole.as_bytes();
        let cut = whole.find("완").unwrap() + 1;
        let mut asm = StreamAssembler::new(ProviderKind::Google);
        let mut shown = Vec::new();
        for part in [&bytes[..cut], &bytes[cut..]] {
            shown.extend(asm.feed(part));
        }
        assert_eq!(shown, ["완성"]);
    }

    fn google_part(text: &str) -> String {
        format!("{{\"candidates\":[{{\"content\":{{\"parts\":[{{\"text\":\"{text}\"}}]}}}}]}}")
    }

    #[test]
    fn a_google_array_split_at_a_separator_emits_each_object_once() {
        let (a, b, c) = (google_part("가"), google_part("나"), google_part("다"));
        let chunks = [format!("[{a}"), format!("\n,{b}"), format!("\n,{c}\n]")];
        let mut asm = StreamAssembler::new(ProviderKind::Google);
        let shown: Vec<String> = chunks
            .iter()
            .filter_map(|c| asm.feed(c.as_bytes()))
            .collect();
        assert_eq!(shown.concat(), "가나다", "{shown:?}");
        assert!(asm.failure().is_none());
        assert_eq!(asm.finish("").unwrap().0, "가나다");
    }

    #[test]
    fn a_google_array_cut_at_every_byte_gives_the_same_text_once() {
        let whole = format!(
            "[{}\n,{}\n,{}\n]",
            google_part("하나"),
            google_part("둘"),
            google_part("셋")
        );
        let mut asm = StreamAssembler::new(ProviderKind::Google);
        let mut shown = String::new();
        for byte in whole.as_bytes() {
            if let Some(text) = asm.feed(std::slice::from_ref(byte)) {
                shown.push_str(&text);
            }
        }
        assert_eq!(shown, "하나둘셋");
    }

    #[test]
    fn a_google_chunk_that_happens_to_end_in_a_bracket_is_not_cut() {
        let whole = format!("[{}\n]", google_part("끝"));
        let cut = whole.find("}]").unwrap() + 2;
        let (head, tail) = whole.as_bytes().split_at(cut);
        assert_eq!(head.last(), Some(&b']'));
        let mut asm = StreamAssembler::new(ProviderKind::Google);
        let mut shown = String::new();
        for part in [head, tail] {
            shown.extend(asm.feed(part));
        }
        assert_eq!(shown, "끝");
    }

    #[test]
    fn a_google_error_object_fails_the_stream() {
        let mut asm = StreamAssembler::new(ProviderKind::Google);
        assert!(asm
            .feed(b"[{\"error\":{\"message\":\"blocked\"}}\n]")
            .is_none());
        assert_eq!(asm.failure(), Some("blocked"));
    }

    #[test]
    fn a_server_that_ignores_stream_is_read_as_plain_json() {
        let (asm, shown) = feed_all(
            ProviderKind::OpenAi,
            &["{\"choices\":[{\"message\":{\"content\":\"한꺼번에\"}}]}"],
        );
        assert!(shown.is_empty());
        let raw = "{\"choices\":[{\"message\":{\"content\":\"한꺼번에\"}}]}";
        assert_eq!(asm.finish(raw).unwrap().0, "한꺼번에");
    }

    #[test]
    fn an_error_event_fails_the_stream_and_stops_reading() {
        let mut asm = StreamAssembler::new(ProviderKind::OpenAi);
        assert!(asm.feed(b"data: {\"error\":{\"message\":\"quota\"}}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n").is_none());
        assert_eq!(asm.failure(), Some("quota"));
        assert!(asm.finish("").is_err());
    }

    #[test]
    fn a_stream_with_no_text_is_an_error_not_an_empty_answer() {
        let (asm, _) = feed_all(
            ProviderKind::OpenAi,
            &["data: {\"choices\":[{\"delta\":{}}]}\n\ndata: [DONE]\n\n"],
        );
        assert!(asm.finish("").is_err());
    }

    #[test]
    fn a_stream_over_the_response_limit_is_refused() {
        let mut asm = StreamAssembler::new(ProviderKind::OpenAi);
        let line = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n",
            "가".repeat(60_000)
        );
        let mut refused = false;
        for _ in 0..8 {
            asm.feed(line.as_bytes());
            refused |= asm.failure().is_some();
        }
        assert!(refused, "540 KiB of text is over the 512 KiB limit");
    }

    #[test]
    fn one_event_over_the_event_limit_fails_the_stream() {
        let mut asm = StreamAssembler::new(ProviderKind::OpenAi);
        asm.feed(format!("data: {}\n\n", "a".repeat(600 * 1024)).as_bytes());
        assert!(asm.failure().is_some());
    }

    #[test]
    fn blank_data_lines_alone_cannot_grow_an_event_without_bound() {
        let mut asm = StreamAssembler::new(ProviderKind::OpenAi);
        asm.feed("data\n".repeat(600 * 1024).as_bytes());
        assert!(asm.failure().is_some());
    }

    #[test]
    fn feeding_one_byte_at_a_time_reads_the_same_text_as_feeding_it_whole() {
        let body = "\u{FEFF}: comment\nid: 7\nretry: 42\ndata: {\"choices\":[{\"delta\":{\"content\":\"안녕\"}}]}\r\n\r\ndata: [DONE]\n\n";
        let mut whole = StreamAssembler::new(ProviderKind::OpenAi);
        whole.feed(body.as_bytes());
        let mut bytewise = StreamAssembler::new(ProviderKind::OpenAi);
        for byte in body.as_bytes() {
            bytewise.feed(std::slice::from_ref(byte));
        }
        assert_eq!(whole.finish("").unwrap().0, "안녕");
        assert_eq!(bytewise.finish("").unwrap().0, "안녕");
    }
}

#[cfg(test)]
#[path = "stream_array_tests.rs"]
mod array_tests;
