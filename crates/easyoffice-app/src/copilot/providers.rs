//! OpenAI·Anthropic·Google Gemini 공식 REST API 명세 기반 인증 헤더·채팅 요청 직렬화·응답 해석 및 `/models` 탐색기.

use easyoffice_formats::{EasyOfficeError, StrictJsonValue};
use std::fmt::Write as _;

use super::cache::{
    assemble_ordered_turns_with_volatile, build_prompt_cache_key, is_official_anthropic_host,
    is_official_openai_host, is_openrouter_anthropic_cache, supports_openai_stream_usage,
    write_anthropic_system_and_messages, write_google_contents, write_openai_messages_with_cache,
};
use super::schema::{
    has_emitted_tools, synthesize_completion_from_tools, write_provider_tools_field,
    NativeToolInvocation,
};
use super::ssrf::EndpointTarget;
use super::types::{
    push_json_str, CopilotRunRequest, HistoryMessage, ProviderConfig, ProviderKind,
    ReasoningEffort, MAX_DISCOVERED_MODELS, MAX_LLM_REQUEST_BYTES, MAX_OUTPUT_TOKENS,
};
use super::usage::{extract_usage_from_root, TokenUsage};

pub const ANTHROPIC_API_VERSION: &str = "2023-06-01";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredModel {
    pub id: String,
    pub name: String,
    pub context_window: Option<u32>,
    pub supports_reasoning: bool,
}

pub fn validate_api_key_safe(api_key: &str) -> Result<&str, EasyOfficeError> {
    let trimmed = api_key.trim();
    if trimmed.bytes().any(|b| !(0x21..=0x7E).contains(&b)) {
        return Err(EasyOfficeError::SecurityViolation(
            "API 키에는 공백·제어 문자·비ASCII 문자를 포함할 수 없습니다.".to_string(),
        ));
    }
    Ok(trimmed)
}

pub fn build_provider_headers(
    provider: &ProviderConfig,
) -> Result<Vec<(String, String)>, EasyOfficeError> {
    let key = validate_api_key_safe(&provider.api_key)?;
    if provider.kind.requires_api_key() && key.is_empty() {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "{} 제공자 API 키를 입력하세요.",
            provider.kind.display_name()
        )));
    }
    let headers = match provider.kind {
        ProviderKind::Anthropic => vec![
            ("x-api-key".to_string(), key.to_string()),
            (
                "anthropic-version".to_string(),
                ANTHROPIC_API_VERSION.to_string(),
            ),
        ],
        ProviderKind::Google => vec![("x-goog-api-key".to_string(), key.to_string())],
        _ if !key.is_empty() => vec![("Authorization".to_string(), format!("Bearer {key}"))],
        _ => Vec::new(),
    };
    Ok(headers)
}

pub fn chat_endpoint_target(provider: &ProviderConfig, stream: bool) -> EndpointTarget<'_> {
    match (provider.kind, stream) {
        (ProviderKind::Anthropic, _) => EndpointTarget::AnthropicMessages,
        (ProviderKind::Google, true) => EndpointTarget::GoogleStream {
            model: provider.model.trim(),
        },
        (ProviderKind::Google, false) => EndpointTarget::GoogleGenerate {
            model: provider.model.trim(),
        },
        (ProviderKind::DeepSeek, _) => EndpointTarget::OpenAiChat { default_prefix: "" },
        _ => EndpointTarget::OpenAiChat {
            default_prefix: "/v1",
        },
    }
}

pub fn models_endpoint_target(provider: &ProviderConfig) -> EndpointTarget<'static> {
    let default_prefix = match provider.kind {
        ProviderKind::Google => "/v1beta",
        ProviderKind::DeepSeek => "",
        _ => "/v1",
    };
    EndpointTarget::ModelsList { default_prefix }
}

fn openai_token_limit_spec(
    kind: ProviderKind,
    base_cap: u32,
    effort: Option<ReasoningEffort>,
) -> (&'static str, u32) {
    let key = if kind == ProviderKind::OpenAi {
        "max_completion_tokens"
    } else {
        "max_tokens"
    };
    let shares_reasoning_budget = matches!(
        kind,
        ProviderKind::OpenAi | ProviderKind::OpenRouter | ProviderKind::Xai
    );
    let extra = effort
        .filter(|_| shares_reasoning_budget)
        .map_or(0, ReasoningEffort::budget_tokens);
    (key, base_cap + extra)
}

pub fn build_provider_ping_body(provider: &ProviderConfig) -> String {
    let model = provider.model.trim();
    match provider.kind {
        ProviderKind::Anthropic => {
            let mut out = String::with_capacity(model.len() + 96);
            out.push_str("{\"model\":");
            push_json_str(&mut out, model);
            out.push_str(
                ",\"max_tokens\":1,\"messages\":[{\"role\":\"user\",\"content\":\"ping\"}]}",
            );
            out
        }
        ProviderKind::Google => {
            "{\"contents\":[{\"role\":\"user\",\"parts\":[{\"text\":\"ping\"}]}],\"generationConfig\":{\"maxOutputTokens\":1}}"
                .to_string()
        }
        kind => {
            let (cap_key, _) = openai_token_limit_spec(kind, MAX_OUTPUT_TOKENS, None);
            let mut out = String::with_capacity(model.len() + 112);
            out.push_str("{\"model\":");
            push_json_str(&mut out, model);
            let _ = write!(
                out,
                ",\"messages\":[{{\"role\":\"user\",\"content\":\"ping\"}}],\"{cap_key}\":1}}"
            );
            out
        }
    }
}

fn is_gemini_gen3_or_newer(model: &str) -> bool {
    let bare = model.strip_prefix("models/").unwrap_or(model);
    let tail = bare.rsplit('/').next().unwrap_or(bare);
    tail.len() >= 8
        && tail[..7].eq_ignore_ascii_case("gemini-")
        && matches!(tail.as_bytes()[7], b'3' | b'4')
}

pub fn build_provider_chat_body(
    req: &CopilotRunRequest,
    system_prompt: &str,
    user_content: &str,
    stream: bool,
) -> Result<String, EasyOfficeError> {
    build_provider_chat_body_with_history(req, &req.history, system_prompt, user_content, stream)
}

pub fn build_provider_chat_body_with_history(
    req: &CopilotRunRequest,
    history: &[HistoryMessage],
    system_prompt: &str,
    user_content: &str,
    stream: bool,
) -> Result<String, EasyOfficeError> {
    build_provider_chat_body_with_parts(
        req,
        history,
        "",
        user_content,
        &req.loop_steps,
        stream,
        system_prompt,
    )
}

pub fn build_provider_chat_body_with_parts(
    req: &CopilotRunRequest,
    prior_history: &[HistoryMessage],
    context_block: &str,
    user_prompt: &str,
    loop_steps: &[HistoryMessage],
    stream: bool,
    system_prompt: &str,
) -> Result<String, EasyOfficeError> {
    build_provider_chat_body_with_all_parts(
        req,
        prior_history,
        context_block,
        "",
        user_prompt,
        loop_steps,
        stream,
        system_prompt,
    )
}

struct ChatEncodeArgs<'a> {
    req: &'a CopilotRunRequest,
    model: &'a str,
    prior_history: &'a [HistoryMessage],
    context_block: &'a str,
    volatile_state: &'a str,
    user_prompt: &'a str,
    loop_steps: &'a [HistoryMessage],
    stream: bool,
    system_prompt: &'a str,
    effort: Option<ReasoningEffort>,
    base_cap: u32,
    is_reasoning: bool,
}

fn preallocate_request_buf(args: &ChatEncodeArgs<'_>) -> String {
    String::with_capacity(
        args.system_prompt.len()
            + args.context_block.len()
            + args.volatile_state.len()
            + args.user_prompt.len()
            + 1024,
    )
}

fn serialize_anthropic_request(args: &ChatEncodeArgs<'_>) -> String {
    let turns = assemble_ordered_turns_with_volatile(
        args.req,
        args.prior_history,
        args.context_block,
        args.volatile_state,
        args.user_prompt,
        args.loop_steps,
        true,
    );
    let thinking_budget = if args.req.lightweight {
        0
    } else {
        args.effort
            .filter(|_| args.is_reasoning)
            .map_or(0, ReasoningEffort::budget_tokens)
    };
    let max_tokens = args.base_cap + thinking_budget;
    let official = is_official_anthropic_host(&args.req.provider.base_url);
    let allow_cache = !args.req.lightweight && args.req.command.is_none() && official;
    let cache_system = !has_emitted_tools(args.req);

    let mut out = preallocate_request_buf(args);
    out.push_str("{\"model\":");
    push_json_str(&mut out, args.model);
    let _ = write!(out, ",\"max_tokens\":{max_tokens}");
    write_anthropic_system_and_messages(
        &mut out,
        args.system_prompt,
        &turns,
        official,
        allow_cache,
        cache_system,
    );
    write_provider_tools_field(&mut out, args.req);
    if !args.req.lightweight {
        if thinking_budget > 0 {
            let _ = write!(
                out,
                ",\"thinking\":{{\"type\":\"enabled\",\"budget_tokens\":{thinking_budget}}}"
            );
        } else if !args.is_reasoning {
            out.push_str(",\"temperature\":0.2");
        }
    }
    if args.stream {
        out.push_str(",\"stream\":true");
    }
    out.push('}');
    out
}

fn serialize_gemini_request(args: &ChatEncodeArgs<'_>) -> String {
    let turns = assemble_ordered_turns_with_volatile(
        args.req,
        args.prior_history,
        args.context_block,
        args.volatile_state,
        args.user_prompt,
        args.loop_steps,
        true,
    );
    let gen34 = is_gemini_gen3_or_newer(args.model);
    let budget = if args.req.lightweight {
        0
    } else {
        args.effort
            .filter(|_| args.is_reasoning || gen34)
            .map_or(0, ReasoningEffort::budget_tokens)
    };
    let max_output_tokens = args.base_cap + budget;

    let mut out = preallocate_request_buf(args);
    out.push_str("{\"systemInstruction\":{\"parts\":[{\"text\":");
    push_json_str(&mut out, args.system_prompt);
    out.push_str("}]}");
    write_google_contents(&mut out, &turns);
    write_provider_tools_field(&mut out, args.req);
    out.push_str(",\"generationConfig\":{");
    if !gen34 && !args.is_reasoning && budget == 0 {
        out.push_str("\"temperature\":0.2,");
    }
    let _ = write!(out, "\"maxOutputTokens\":{max_output_tokens}");
    if !args.req.lightweight {
        if gen34 {
            if let Some(level) = args.effort {
                out.push_str(",\"thinkingConfig\":{\"includeThoughts\":true,\"thinkingLevel\":");
                push_json_str(&mut out, level.as_str());
                out.push('}');
            }
        } else if budget > 0 {
            let _ = write!(
                out,
                ",\"thinkingConfig\":{{\"includeThoughts\":true,\"thinkingBudget\":{budget}}}"
            );
        }
    }
    out.push_str("}}");
    out
}

fn serialize_openai_request(args: &ChatEncodeArgs<'_>) -> String {
    let kind = args.req.provider.kind;
    let turns = assemble_ordered_turns_with_volatile(
        args.req,
        args.prior_history,
        args.context_block,
        args.volatile_state,
        args.user_prompt,
        args.loop_steps,
        false,
    );
    let mut out = preallocate_request_buf(args);
    out.push_str("{\"model\":");
    push_json_str(&mut out, args.model);
    write_openai_messages_with_cache(
        &mut out,
        args.system_prompt,
        &turns,
        is_openrouter_anthropic_cache(args.req),
        !has_emitted_tools(args.req),
    );
    let (cap_field, cap) = openai_token_limit_spec(kind, args.base_cap, args.effort);
    let _ = write!(out, ",\"{cap_field}\":{cap}");
    write_provider_tools_field(&mut out, args.req);

    if kind == ProviderKind::OpenAi && is_official_openai_host(&args.req.provider.base_url) {
        let key = build_prompt_cache_key(args.req);
        out.push_str(",\"prompt_cache_key\":");
        push_json_str(&mut out, &key);
    }

    if !args.req.lightweight && args.is_reasoning {
        if let Some(level) = args.effort {
            if kind == ProviderKind::DeepSeek {
                out.push_str(",\"thinking\":{\"type\":\"enabled\"},\"reasoning_effort\":");
                push_json_str(&mut out, level.as_str());
            } else if matches!(
                kind,
                ProviderKind::OpenAi | ProviderKind::OpenRouter | ProviderKind::Xai
            ) {
                out.push_str(",\"reasoning_effort\":");
                push_json_str(&mut out, level.as_str());
            }
        }
    } else if !args.is_reasoning {
        out.push_str(",\"temperature\":0.2");
    }

    if args.stream {
        out.push_str(",\"stream\":true");
        if supports_openai_stream_usage(args.req) {
            out.push_str(",\"stream_options\":{\"include_usage\":true}");
        }
    }
    out.push('}');
    out
}

#[expect(
    clippy::too_many_arguments,
    reason = "provider payload builder passes prompt segments explicitly"
)]
pub fn build_provider_chat_body_with_all_parts(
    req: &CopilotRunRequest,
    prior_history: &[HistoryMessage],
    context_block: &str,
    volatile_state: &str,
    user_prompt: &str,
    loop_steps: &[HistoryMessage],
    stream: bool,
    system_prompt: &str,
) -> Result<String, EasyOfficeError> {
    let model = req.provider.model.trim();
    if model.is_empty() {
        return Err(EasyOfficeError::InvalidArgument(
            "모델 설정에서 사용할 모델을 먼저 선택하세요.".to_string(),
        ));
    }
    let args = ChatEncodeArgs {
        req,
        model,
        prior_history,
        context_block,
        volatile_state,
        user_prompt,
        loop_steps,
        stream,
        system_prompt,
        effort: req.effective_reasoning_effort(),
        base_cap: req.effective_output_base_cap(),
        is_reasoning: infer_reasoning_support(model),
    };
    let body = match req.provider.kind {
        ProviderKind::Anthropic => serialize_anthropic_request(&args),
        ProviderKind::Google => serialize_gemini_request(&args),
        _ => serialize_openai_request(&args),
    };
    if body.len() > MAX_LLM_REQUEST_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "모델 요청 본문 크기({} bytes)가 상한({MAX_LLM_REQUEST_BYTES} bytes)을 초과했습니다.",
            body.len()
        )));
    }
    Ok(body)
}

fn append_thinking_line(buf: &mut String, segment: &str) {
    if !segment.is_empty() {
        if !buf.is_empty() {
            buf.push('\n');
        }
        buf.push_str(segment);
    }
}

fn decode_anthropic_content(
    root: &[(String, StrictJsonValue)],
    text_out: &mut String,
    thinking_out: &mut String,
    tools_out: &mut Vec<NativeToolInvocation>,
) -> bool {
    let Some(blocks) =
        StrictJsonValue::get_field(root, "content").and_then(StrictJsonValue::as_array)
    else {
        return false;
    };
    let mut matched = false;
    for block in blocks.iter().filter_map(StrictJsonValue::as_object) {
        match StrictJsonValue::get_str(block, "type").unwrap_or("") {
            "thinking" => {
                if let Some(t) = StrictJsonValue::get_str(block, "thinking") {
                    append_thinking_line(thinking_out, t);
                }
            }
            "text" => {
                if let Some(t) = StrictJsonValue::get_str(block, "text") {
                    text_out.push_str(t);
                    matched = true;
                }
            }
            "tool_use" => {
                if let Some(name) = StrictJsonValue::get_str(block, "name") {
                    let arguments_json = StrictJsonValue::get_field(block, "input")
                        .map_or_else(|| "{}".to_string(), StrictJsonValue::to_json_string);
                    tools_out.push(NativeToolInvocation {
                        name: name.to_string(),
                        arguments_json,
                    });
                    matched = true;
                }
            }
            _ => {}
        }
    }
    matched
}

fn decode_gemini_candidates(
    root: &[(String, StrictJsonValue)],
    text_out: &mut String,
    thinking_out: &mut String,
    tools_out: &mut Vec<NativeToolInvocation>,
) -> bool {
    let Some(parts) = StrictJsonValue::get_field(root, "candidates")
        .and_then(StrictJsonValue::as_array)
        .and_then(|arr| arr.first())
        .and_then(StrictJsonValue::as_object)
        .and_then(|cand| StrictJsonValue::get_field(cand, "content"))
        .and_then(StrictJsonValue::as_object)
        .and_then(|content| StrictJsonValue::get_field(content, "parts"))
        .and_then(StrictJsonValue::as_array)
    else {
        return false;
    };
    let mut matched = false;
    for part in parts.iter().filter_map(StrictJsonValue::as_object) {
        if let Some(t) = StrictJsonValue::get_str(part, "text") {
            let is_thought = StrictJsonValue::get_field(part, "thought")
                .and_then(StrictJsonValue::as_bool)
                .unwrap_or(false);
            if is_thought {
                append_thinking_line(thinking_out, t);
            } else {
                text_out.push_str(t);
                matched = true;
            }
        }
        if let Some(fc) =
            StrictJsonValue::get_field(part, "functionCall").and_then(StrictJsonValue::as_object)
        {
            if let Some(name) = StrictJsonValue::get_str(fc, "name") {
                let arguments_json = StrictJsonValue::get_field(fc, "args")
                    .map_or_else(|| "{}".to_string(), StrictJsonValue::to_json_string);
                tools_out.push(NativeToolInvocation {
                    name: name.to_string(),
                    arguments_json,
                });
                matched = true;
            }
        }
    }
    matched
}

fn decode_openai_choices(
    root: &[(String, StrictJsonValue)],
    text_out: &mut String,
    thinking_out: &mut String,
    tools_out: &mut Vec<NativeToolInvocation>,
) -> bool {
    let Some(choice) = StrictJsonValue::get_field(root, "choices")
        .and_then(StrictJsonValue::as_array)
        .and_then(|arr| arr.first())
        .and_then(StrictJsonValue::as_object)
    else {
        return false;
    };
    let mut matched = false;
    if let Some(msg) = StrictJsonValue::get_field(choice, "message")
        .or_else(|| StrictJsonValue::get_field(choice, "delta"))
        .and_then(StrictJsonValue::as_object)
    {
        if let Some(c) = StrictJsonValue::get_str(msg, "content").filter(|s| !s.is_empty()) {
            text_out.push_str(c);
            matched = true;
        }
        if let Some(r) = StrictJsonValue::get_str(msg, "reasoning")
            .or_else(|| StrictJsonValue::get_str(msg, "reasoning_content"))
            .filter(|s| !s.is_empty())
        {
            thinking_out.push_str(r);
        }
        if let Some(tcs) =
            StrictJsonValue::get_field(msg, "tool_calls").and_then(StrictJsonValue::as_array)
        {
            for fn_obj in tcs
                .iter()
                .filter_map(StrictJsonValue::as_object)
                .filter_map(|tc| StrictJsonValue::get_field(tc, "function"))
                .filter_map(StrictJsonValue::as_object)
            {
                if let Some(name) = StrictJsonValue::get_str(fn_obj, "name") {
                    let arguments_json = StrictJsonValue::get_str(fn_obj, "arguments")
                        .unwrap_or("{}")
                        .to_string();
                    tools_out.push(NativeToolInvocation {
                        name: name.to_string(),
                        arguments_json,
                    });
                    matched = true;
                }
            }
        }
        if matched {
            return true;
        }
    }
    if let Some(text) = StrictJsonValue::get_str(choice, "text") {
        text_out.push_str(text);
        return true;
    }
    false
}

fn extract_from_root_object(
    kind: ProviderKind,
    root: &[(String, StrictJsonValue)],
    raw_fallback: Option<&str>,
    text_out: &mut String,
    thinking_out: &mut String,
    tools_out: &mut Vec<NativeToolInvocation>,
) -> bool {
    if kind == ProviderKind::Anthropic
        && decode_anthropic_content(root, text_out, thinking_out, tools_out)
    {
        return true;
    }
    if decode_gemini_candidates(root, text_out, thinking_out, tools_out) {
        return true;
    }
    if decode_openai_choices(root, text_out, thinking_out, tools_out) {
        return true;
    }
    if let Some(raw) = raw_fallback {
        if StrictJsonValue::get_str(root, "reply").is_some() {
            text_out.push_str(raw);
            return true;
        }
    }
    false
}

pub fn extract_provider_completion(
    kind: ProviderKind,
    raw_json: &str,
) -> Result<(String, String), EasyOfficeError> {
    let (content, thinking, _) = extract_provider_completion_with_usage(kind, raw_json)?;
    Ok((content, thinking))
}

pub fn extract_provider_completion_with_usage(
    kind: ProviderKind,
    raw_json: &str,
) -> Result<(String, String, Option<TokenUsage>), EasyOfficeError> {
    let parsed = StrictJsonValue::parse(raw_json).map_err(|_| {
        EasyOfficeError::InvalidArgument("모델 응답이 유효한 JSON이 아닙니다.".to_string())
    })?;
    let mut text_out = String::new();
    let mut thinking_out = String::new();
    let mut tools_out = Vec::new();
    let mut usage = TokenUsage::default();
    let mut has_usage = false;

    if let Some(arr) = parsed.as_array() {
        let mut any_matched = false;
        for obj in arr.iter().filter_map(StrictJsonValue::as_object) {
            if let Some(err) = StrictJsonValue::get_field(obj, "error") {
                let msg = err
                    .as_object()
                    .and_then(|o| StrictJsonValue::get_str(o, "message"))
                    .or_else(|| err.as_str())
                    .unwrap_or("모델 서버가 오류를 반환했습니다.");
                return Err(EasyOfficeError::InvalidArgument(msg.to_string()));
            }
            if let Some(u) = extract_usage_from_root(kind, obj) {
                usage.merge_latest(u);
                has_usage = true;
            }
            any_matched |= extract_from_root_object(
                kind,
                obj,
                None,
                &mut text_out,
                &mut thinking_out,
                &mut tools_out,
            );
        }
        if any_matched && (!text_out.is_empty() || !tools_out.is_empty()) {
            let content = synthesize_completion_from_tools(text_out, &tools_out);
            return Ok((content, thinking_out, has_usage.then_some(usage)));
        }
        return Err(EasyOfficeError::InvalidArgument(
            "모델 응답 배열에서 메시지 본문을 찾을 수 없습니다.".to_string(),
        ));
    }

    let root = parsed.as_object().ok_or_else(|| {
        EasyOfficeError::InvalidArgument(
            "모델 응답 루트는 JSON 객체 또는 배열이어야 합니다.".to_string(),
        )
    })?;
    if let Some(u) = extract_usage_from_root(kind, root) {
        usage.merge_latest(u);
        has_usage = true;
    }
    if extract_from_root_object(
        kind,
        root,
        Some(raw_json),
        &mut text_out,
        &mut thinking_out,
        &mut tools_out,
    ) && (!text_out.is_empty() || !tools_out.is_empty())
    {
        let content = synthesize_completion_from_tools(text_out, &tools_out);
        return Ok((content, thinking_out, has_usage.then_some(usage)));
    }
    Err(EasyOfficeError::InvalidArgument(
        "모델 응답에서 메시지 본문을 찾을 수 없습니다.".to_string(),
    ))
}

const NON_CHAT_PREFIXES: &[&str] = &[
    "tts-",
    "whisper",
    "dall-e",
    "babbage",
    "davinci-002",
    "imagen",
    "veo-",
];

const NON_CHAT_CONTAINS: &[&str] = &[
    "embedding",
    "-tts",
    "moderation",
    "rerank",
    "-transcribe",
    "-realtime-",
];

fn is_non_chat_model_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower == "aqa"
        || NON_CHAT_PREFIXES.iter().any(|p| lower.starts_with(p))
        || NON_CHAT_CONTAINS.iter().any(|s| lower.contains(s))
}

const REASONING_HEAD_PREFIXES: &[&str] = &["o1", "o3", "o4"];
const REASONING_CONTAINS: &[&str] = &[
    "reason",
    "thinking",
    "r1",
    "qwq",
    "/o1",
    "/o3",
    "/o4",
    "gpt-5",
    "gpt-6",
    "claude-3-7",
    "claude-sonnet-4",
    "claude-opus-4",
    "claude-haiku-4",
    "claude-4",
    "claude-5",
    "gemini-2.5",
    "gemini-3",
    "gemini-4",
    "magistral",
    "grok-3-mini",
    "grok-4",
    "qwen3",
];
const REASONING_PARAM_KEYS: &[&str] = &["reasoning", "reasoning_effort", "include_reasoning"];

pub fn infer_reasoning_support(id: &str) -> bool {
    let lower = id
        .strip_prefix("models/")
        .unwrap_or(id)
        .to_ascii_lowercase();
    if lower.contains("flash-lite") && lower.contains("gemini-2.5") {
        return false;
    }
    REASONING_HEAD_PREFIXES.iter().any(|p| lower.starts_with(p))
        || REASONING_CONTAINS.iter().any(|s| lower.contains(s))
}

fn has_explicit_reasoning_meta(obj: &[(String, StrictJsonValue)]) -> Option<bool> {
    if StrictJsonValue::get_field(obj, "effort").is_some() {
        return Some(true);
    }
    if let Some(thinking) = StrictJsonValue::get_field(obj, "thinking") {
        if let Some(flag) = thinking.as_bool() {
            return Some(flag);
        }
        if thinking.as_object().is_some() {
            return Some(true);
        }
    }
    if StrictJsonValue::get_field(obj, "supported_parameters")
        .and_then(StrictJsonValue::as_array)
        .is_some_and(|params| {
            params
                .iter()
                .filter_map(StrictJsonValue::as_str)
                .any(|key| REASONING_PARAM_KEYS.contains(&key))
        })
    {
        return Some(true);
    }
    None
}

fn is_safe_discovered_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 150
        && !id.contains("..")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/'))
}

fn build_discovered_model(
    obj: &[(String, StrictJsonValue)],
    id: &str,
    name_keys: [&str; 2],
    ctx_keys: [&str; 2],
) -> Option<DiscoveredModel> {
    if !is_safe_discovered_id(id) || is_non_chat_model_id(id) {
        return None;
    }
    let name = name_keys
        .into_iter()
        .find_map(|k| StrictJsonValue::get_str(obj, k))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(id)
        .trim()
        .to_string();
    let context_window = ctx_keys
        .into_iter()
        .find_map(|k| StrictJsonValue::get_field(obj, k))
        .and_then(StrictJsonValue::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    Some(DiscoveredModel {
        id: id.to_string(),
        name,
        context_window,
        supports_reasoning: has_explicit_reasoning_meta(obj)
            .unwrap_or_else(|| infer_reasoning_support(id)),
    })
}

fn parse_data_model_items(items: &[StrictJsonValue]) -> Vec<DiscoveredModel> {
    items
        .iter()
        .take(MAX_DISCOVERED_MODELS)
        .filter_map(StrictJsonValue::as_object)
        .filter_map(|obj| {
            let id = StrictJsonValue::get_str(obj, "id")?.trim();
            build_discovered_model(
                obj,
                id,
                ["display_name", "name"],
                ["context_window", "context_length"],
            )
        })
        .collect()
}

pub fn parse_discovered_models(
    kind: ProviderKind,
    raw_json: &str,
) -> Result<Vec<DiscoveredModel>, EasyOfficeError> {
    let parsed = StrictJsonValue::parse(raw_json).map_err(|_| {
        EasyOfficeError::InvalidArgument("모델 목록 응답이 유효한 JSON이 아닙니다.".to_string())
    })?;
    if let Some(arr) = parsed.as_array() {
        return Ok(parse_data_model_items(arr));
    }
    let root = parsed.as_object().ok_or_else(|| {
        EasyOfficeError::InvalidArgument(
            "모델 목록 루트는 JSON 객체 또는 배열이어야 합니다.".to_string(),
        )
    })?;
    if let Some(data_arr) =
        StrictJsonValue::get_field(root, "data").and_then(StrictJsonValue::as_array)
    {
        return Ok(parse_data_model_items(data_arr));
    }
    let Some(models_arr) =
        StrictJsonValue::get_field(root, "models").and_then(StrictJsonValue::as_array)
    else {
        return Ok(Vec::new());
    };
    Ok(models_arr
        .iter()
        .take(MAX_DISCOVERED_MODELS)
        .filter_map(StrictJsonValue::as_object)
        .filter(|obj| {
            kind != ProviderKind::Google
                || StrictJsonValue::get_field(obj, "supportedGenerationMethods")
                    .and_then(StrictJsonValue::as_array)
                    .is_none_or(|methods| {
                        methods
                            .iter()
                            .any(|m| m.as_str() == Some("generateContent"))
                    })
        })
        .filter_map(|obj| {
            let raw_name = StrictJsonValue::get_str(obj, "name")
                .or_else(|| StrictJsonValue::get_str(obj, "model"))?
                .trim();
            let clean_id = if kind == ProviderKind::Google {
                raw_name.strip_prefix("models/").unwrap_or(raw_name)
            } else {
                raw_name
            };
            build_discovered_model(
                obj,
                clean_id,
                ["displayName", "name"],
                ["inputTokenLimit", "context_window"],
            )
        })
        .collect())
}

pub fn serialize_models_response(
    kind: ProviderKind,
    models: &[DiscoveredModel],
    live: bool,
) -> String {
    let mut out = String::with_capacity(256 + models.len() * 96);
    out.push_str("{\"status\":\"ok\",\"provider\":");
    push_json_str(&mut out, kind.as_id());
    let _ = write!(out, ",\"live\":{live},\"models\":[");
    for (idx, m) in models.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        push_json_str(&mut out, &m.id);
        out.push_str(",\"name\":");
        push_json_str(&mut out, &m.name);
        if let Some(ctx) = m.context_window {
            let _ = write!(out, ",\"contextWindow\":{ctx}");
        }
        let _ = write!(out, ",\"supportsReasoning\":{}}}", m.supports_reasoning);
    }
    out.push_str("]}");
    out
}
