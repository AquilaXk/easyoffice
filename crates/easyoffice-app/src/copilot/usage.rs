//! 공급자별(OpenAI Chat/Responses·DeepSeek·OpenRouter·Anthropic·Google) 공식 응답 사용량 파서.

use easyoffice_formats::StrictJsonValue;
use std::fmt::Write as _;

use super::types::ProviderKind;

/// LLM 호출 단위 정규화 토큰 사용량.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub cache_write_tokens: u64,
    pub reasoning_tokens: u64,
}

impl TokenUsage {
    pub const fn is_empty(self) -> bool {
        self.input_tokens == 0
            && self.output_tokens == 0
            && self.cached_tokens == 0
            && self.cache_write_tokens == 0
            && self.reasoning_tokens == 0
    }

    /// 스트리밍 중간·종료 청크(`message_start` -> `message_delta` 등)에서 단조 증가 최신값을 병합한다.
    pub fn merge_latest(&mut self, next: Self) {
        self.input_tokens = self.input_tokens.max(next.input_tokens);
        self.output_tokens = self.output_tokens.max(next.output_tokens);
        self.cached_tokens = self.cached_tokens.max(next.cached_tokens);
        self.cache_write_tokens = self.cache_write_tokens.max(next.cache_write_tokens);
        self.reasoning_tokens = self.reasoning_tokens.max(next.reasoning_tokens);
    }
}

fn find_usage_object<'a>(
    entries: &'a [(String, StrictJsonValue)],
    target_key: &str,
) -> Option<&'a [(String, StrictJsonValue)]> {
    for (k, v) in entries {
        if k == target_key {
            return v.as_object();
        }
    }
    None
}

fn scan_openai_input_details(entries: &[(String, StrictJsonValue)]) -> (Option<u64>, Option<u64>) {
    let mut cached = None;
    let mut cache_write = None;
    for (k, v) in entries {
        match k.as_str() {
            "cached_tokens" => cached = v.as_u64(),
            "cache_write_tokens" => cache_write = v.as_u64(),
            _ => {}
        }
    }
    (cached, cache_write)
}

fn scan_openai_output_details(entries: &[(String, StrictJsonValue)]) -> Option<u64> {
    for (k, v) in entries {
        if k == "reasoning_tokens" {
            return v.as_u64();
        }
    }
    None
}

/// OpenAI Chat Completions / Responses 및 호환(DeepSeek·OpenRouter·xAI) usage 스키마를 단일 패스로 해석한다.
fn parse_openai_usage_obj(entries: &[(String, StrictJsonValue)]) -> TokenUsage {
    let mut prompt_in = None;
    let mut responses_in = None;
    let mut completion_out = None;
    let mut responses_out = None;

    let mut prompt_details_cached = None;
    let mut input_details_cached = None;
    let mut flat_cached = None;
    let mut deepseek_cached = None;

    let mut prompt_details_write = None;
    let mut input_details_write = None;
    let mut flat_creation_write = None;
    let mut flat_write = None;

    let mut completion_details_reason = None;
    let mut output_details_reason = None;
    let mut flat_reason = None;

    for (k, v) in entries {
        match k.as_str() {
            "prompt_tokens" => prompt_in = v.as_u64(),
            "input_tokens" => responses_in = v.as_u64(),
            "completion_tokens" => completion_out = v.as_u64(),
            "output_tokens" => responses_out = v.as_u64(),
            "cached_tokens" => flat_cached = v.as_u64(),
            "prompt_cache_hit_tokens" => deepseek_cached = v.as_u64(),
            "cache_creation_input_tokens" => flat_creation_write = v.as_u64(),
            "cache_write_tokens" => flat_write = v.as_u64(),
            "reasoning_tokens" => flat_reason = v.as_u64(),
            "prompt_tokens_details" => {
                if let Some(sub) = v.as_object() {
                    let (c, w) = scan_openai_input_details(sub);
                    prompt_details_cached = c;
                    prompt_details_write = w;
                }
            }
            "input_tokens_details" => {
                if let Some(sub) = v.as_object() {
                    let (c, w) = scan_openai_input_details(sub);
                    input_details_cached = c;
                    input_details_write = w;
                }
            }
            "completion_tokens_details" => {
                if let Some(sub) = v.as_object() {
                    completion_details_reason = scan_openai_output_details(sub);
                }
            }
            "output_tokens_details" => {
                if let Some(sub) = v.as_object() {
                    output_details_reason = scan_openai_output_details(sub);
                }
            }
            _ => {}
        }
    }

    TokenUsage {
        input_tokens: prompt_in.or(responses_in).unwrap_or(0),
        output_tokens: completion_out.or(responses_out).unwrap_or(0),
        cached_tokens: prompt_details_cached
            .or(input_details_cached)
            .or(flat_cached)
            .or(deepseek_cached)
            .unwrap_or(0),
        cache_write_tokens: prompt_details_write
            .or(input_details_write)
            .or(flat_creation_write)
            .or(flat_write)
            .unwrap_or(0),
        reasoning_tokens: completion_details_reason
            .or(output_details_reason)
            .or(flat_reason)
            .unwrap_or(0),
    }
}

/// Anthropic Messages API `usage` 객체를 단일 패스로 해석한다.
/// 공식 API는 캐시 외 입력(`input_tokens`), 캐시 쓰기(`cache_creation_input_tokens`), 캐시 적중(`cache_read_input_tokens`)을 분리 보고한다.
fn parse_anthropic_usage_obj(entries: &[(String, StrictJsonValue)]) -> TokenUsage {
    let mut base_in = 0u64;
    let mut cache_create = 0u64;
    let mut cache_read = 0u64;
    let mut output_tokens = 0u64;
    let mut reasoning_tokens = 0u64;

    for (k, v) in entries {
        match k.as_str() {
            "input_tokens" => base_in = v.as_u64().unwrap_or(0),
            "cache_creation_input_tokens" => cache_create = v.as_u64().unwrap_or(0),
            "cache_read_input_tokens" => cache_read = v.as_u64().unwrap_or(0),
            "output_tokens" => output_tokens = v.as_u64().unwrap_or(0),
            "reasoning_tokens" => reasoning_tokens = v.as_u64().unwrap_or(0),
            _ => {}
        }
    }

    TokenUsage {
        input_tokens: base_in
            .saturating_add(cache_create)
            .saturating_add(cache_read),
        output_tokens,
        cached_tokens: cache_read,
        cache_write_tokens: cache_create,
        reasoning_tokens,
    }
}

/// Google Gemini `usageMetadata` 객체를 단일 패스로 해석한다(`candidatesTokenCount + thoughtsTokenCount`).
fn parse_google_usage_obj(entries: &[(String, StrictJsonValue)]) -> TokenUsage {
    let mut prompt = 0u64;
    let mut candidates = 0u64;
    let mut thoughts = 0u64;
    let mut cached = 0u64;

    for (k, v) in entries {
        match k.as_str() {
            "promptTokenCount" => prompt = v.as_u64().unwrap_or(0),
            "candidatesTokenCount" => candidates = v.as_u64().unwrap_or(0),
            "thoughtsTokenCount" => thoughts = v.as_u64().unwrap_or(0),
            "cachedContentTokenCount" => cached = v.as_u64().unwrap_or(0),
            _ => {}
        }
    }

    TokenUsage {
        input_tokens: prompt,
        output_tokens: candidates.saturating_add(thoughts),
        cached_tokens: cached,
        cache_write_tokens: 0,
        reasoning_tokens: thoughts,
    }
}

/// JSON 응답 루트(일반 응답 또는 SSE 이벤트)에서 공급자별 사용량을 추출한다.
pub fn extract_usage_from_root(
    kind: ProviderKind,
    root: &[(String, StrictJsonValue)],
) -> Option<TokenUsage> {
    match kind {
        ProviderKind::Anthropic => {
            let mut top_usage = None;
            let mut msg_usage = None;
            for (k, v) in root {
                match k.as_str() {
                    "usage" => top_usage = v.as_object(),
                    "message" => {
                        if let Some(m) = v.as_object() {
                            msg_usage = find_usage_object(m, "usage");
                        }
                    }
                    _ => {}
                }
            }
            top_usage.or(msg_usage).map(parse_anthropic_usage_obj)
        }
        ProviderKind::Google => {
            find_usage_object(root, "usageMetadata").map(parse_google_usage_obj)
        }
        _ => find_usage_object(root, "usage").map(parse_openai_usage_obj),
    }
}

/// `CopilotRunResponse` JSON 말미에 정규화 `"usage":{...}` 필드를 덧붙인다.
pub fn write_usage_json_field(out: &mut String, usage: TokenUsage) {
    let _ = write!(
        out,
        ",\"usage\":{{\"inputTokens\":{},\"outputTokens\":{},\"cachedTokens\":{},\"cacheWriteTokens\":{},\"reasoningTokens\":{}}}",
        usage.input_tokens,
        usage.output_tokens,
        usage.cached_tokens,
        usage.cache_write_tokens,
        usage.reasoning_tokens
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_root(json: &str) -> Vec<(String, StrictJsonValue)> {
        match StrictJsonValue::parse(json).expect("valid json") {
            StrictJsonValue::Object(obj) => obj,
            _ => panic!("expected object"),
        }
    }

    #[test]
    fn extracts_openai_responses_deepseek_and_anthropic_stream_usage() {
        let oa = parse_root(
            r#"{"usage":{"prompt_tokens":1200,"completion_tokens":85,"prompt_tokens_details":{"cached_tokens":960},"completion_tokens_details":{"reasoning_tokens":32}}}"#,
        );
        assert_eq!(
            extract_usage_from_root(ProviderKind::OpenAi, &oa),
            Some(TokenUsage {
                input_tokens: 1200,
                output_tokens: 85,
                cached_tokens: 960,
                cache_write_tokens: 0,
                reasoning_tokens: 32,
            })
        );

        let resp_api = parse_root(
            r#"{"usage":{"input_tokens":500,"output_tokens":40,"input_tokens_details":{"cached_tokens":320},"output_tokens_details":{"reasoning_tokens":10}}}"#,
        );
        assert_eq!(
            extract_usage_from_root(ProviderKind::OpenAi, &resp_api),
            Some(TokenUsage {
                input_tokens: 500,
                output_tokens: 40,
                cached_tokens: 320,
                cache_write_tokens: 0,
                reasoning_tokens: 10,
            })
        );

        let deepseek = parse_root(
            r#"{"usage":{"prompt_tokens":200,"completion_tokens":20,"prompt_cache_hit_tokens":128}}"#,
        );
        assert_eq!(
            extract_usage_from_root(ProviderKind::DeepSeek, &deepseek)
                .unwrap()
                .cached_tokens,
            128
        );

        let ant_start = parse_root(
            r#"{"type":"message_start","message":{"usage":{"input_tokens":12,"cache_creation_input_tokens":200,"cache_read_input_tokens":1500,"output_tokens":1}}}"#,
        );
        let ant_delta = parse_root(r#"{"type":"message_delta","usage":{"output_tokens":64}}"#);
        let mut ant = TokenUsage::default();
        if let Some(u) = extract_usage_from_root(ProviderKind::Anthropic, &ant_start) {
            ant.merge_latest(u);
        }
        if let Some(u) = extract_usage_from_root(ProviderKind::Anthropic, &ant_delta) {
            ant.merge_latest(u);
        }
        assert_eq!(
            ant,
            TokenUsage {
                input_tokens: 1712,
                output_tokens: 64,
                cached_tokens: 1500,
                cache_write_tokens: 200,
                reasoning_tokens: 0,
            }
        );

        let gg = parse_root(
            r#"{"usageMetadata":{"promptTokenCount":900,"candidatesTokenCount":45,"cachedContentTokenCount":600,"thoughtsTokenCount":120}}"#,
        );
        assert_eq!(
            extract_usage_from_root(ProviderKind::Google, &gg),
            Some(TokenUsage {
                input_tokens: 900,
                output_tokens: 165,
                cached_tokens: 600,
                cache_write_tokens: 0,
                reasoning_tokens: 120,
            })
        );
    }

    #[test]
    fn saturating_overflow_and_null_or_wrong_type_fields_stay_safe() {
        let null_oa = parse_root(r#"{"choices":[],"usage":null}"#);
        assert_eq!(
            extract_usage_from_root(ProviderKind::OpenAi, &null_oa),
            None
        );

        let malformed = parse_root(
            r#"{"usage":{"prompt_tokens":"bad","completion_tokens":-5,"cached_tokens":null}}"#,
        );
        let parsed = extract_usage_from_root(ProviderKind::OpenAi, &malformed).unwrap();
        assert!(parsed.is_empty());

        let max_u = u64::MAX - 5;
        let overflow_anth = parse_root(&format!(
            r#"{{"usage":{{"input_tokens":{max_u},"cache_creation_input_tokens":100,"cache_read_input_tokens":200,"output_tokens":1}}}}"#
        ));
        let u = extract_usage_from_root(ProviderKind::Anthropic, &overflow_anth).unwrap();
        assert_eq!(u.input_tokens, u64::MAX);
    }
}
