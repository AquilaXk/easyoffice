//! Document comparison IPC handler (`PD-418`), routed through `run_smart_assistant`
//! with `"action":"compare_documents"` so the 15-arm IPC dispatch table stays unchanged.

use easyoffice_formats::json_out::push_json_string;
use easyoffice_formats::{
    DecodedContent, EasyOfficeError, RichBlock, StrictJsonValue, UniversalFormatConverter,
};
use std::fmt::Write;

use crate::smart_tools::{DiffLineKind, LocalSmartAssistant};
use crate::EasyOfficeIpcRouter;

/// Maximum input paragraphs accepted per side before rejecting Fail-Closed.
const MAX_COMPARE_INPUT_PARAGRAPHS: usize = 8_192;
/// Maximum total UTF-8 bytes accepted per side before rejecting Fail-Closed.
const MAX_COMPARE_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Maximum decoded source file size when comparing against a file (matches `file-open.js`).
const MAX_COMPARE_FILE_BYTES: usize = 10 * 1_048_576;

fn parse_paragraph_array(
    entries: &[(String, StrictJsonValue)],
    key: &str,
) -> Result<Vec<String>, EasyOfficeError> {
    let val = StrictJsonValue::get_field(entries, key).ok_or_else(|| {
        EasyOfficeError::InvalidArgument(format!("문서 비교: '{key}'가 필요합니다."))
    })?;
    let arr = val.as_array().ok_or_else(|| {
        EasyOfficeError::InvalidArgument(format!("문서 비교: '{key}'는 문자열 배열이어야 합니다."))
    })?;
    if arr.len() > MAX_COMPARE_INPUT_PARAGRAPHS {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "문서 비교 '{key}' 문단 수({})가 허용 상한({MAX_COMPARE_INPUT_PARAGRAPHS})을 초과했습니다.",
            arr.len()
        )));
    }
    let mut out = Vec::with_capacity(arr.len());
    let mut total_bytes = 0usize;
    for item in arr {
        let s = item.as_str().ok_or_else(|| {
            EasyOfficeError::InvalidArgument(format!(
                "문서 비교: '{key}' 항목은 문자열이어야 합니다."
            ))
        })?;
        total_bytes = total_bytes.saturating_add(s.len());
        if total_bytes > MAX_COMPARE_TEXT_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "문서 비교 '{key}' 본문 크기가 허용 상한({MAX_COMPARE_TEXT_BYTES} bytes)을 초과했습니다."
            )));
        }
        out.push(s.to_string());
    }
    Ok(out)
}

fn decode_comparison_file_paragraphs(
    source_b64: &str,
    file_name: Option<&str>,
) -> Result<Vec<String>, EasyOfficeError> {
    let b64 = source_b64.trim();
    if b64.len() > MAX_COMPARE_FILE_BYTES / 3 * 4 + 8 {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: b64.len() / 4 * 3,
            max: MAX_COMPARE_FILE_BYTES,
        });
    }
    let raw = EasyOfficeIpcRouter::decode_base64(b64).ok_or_else(|| {
        EasyOfficeError::InvalidArgument(
            "비교 대상 파일의 Base64 데이터가 올바르지 않습니다.".to_string(),
        )
    })?;
    if raw.len() > MAX_COMPARE_FILE_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: raw.len(),
            max: MAX_COMPARE_FILE_BYTES,
        });
    }
    if raw.is_empty() {
        return Err(EasyOfficeError::EmptyPayload);
    }
    let decoded = UniversalFormatConverter::decode_rich(&raw, file_name)?;
    let DecodedContent::Document(rich) = decoded.content else {
        return Err(EasyOfficeError::InvalidArgument(
            "문서 비교는 워드·한글·텍스트 계열 문서만 지원합니다.".to_string(),
        ));
    };

    let mut paragraphs = Vec::new();
    let mut total_bytes = 0usize;
    let push_line = |buf: &mut Vec<String>,
                     bytes: &mut usize,
                     text: String|
     -> Result<(), EasyOfficeError> {
        if buf.len() >= MAX_COMPARE_INPUT_PARAGRAPHS {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "비교 대상 문서 문단 수가 허용 상한({MAX_COMPARE_INPUT_PARAGRAPHS})을 초과했습니다."
                )));
        }
        *bytes = bytes.saturating_add(text.len());
        if *bytes > MAX_COMPARE_TEXT_BYTES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "비교 대상 문서 본문이 허용 크기 상한을 초과했습니다.".to_string(),
            ));
        }
        buf.push(text);
        Ok(())
    };

    for block in rich.blocks {
        match block {
            RichBlock::Paragraph(p) => {
                let raw_line: String = p.runs.iter().map(|r| r.text.as_str()).collect();
                push_line(
                    &mut paragraphs,
                    &mut total_bytes,
                    raw_line.trim().to_string(),
                )?;
            }
            RichBlock::Table(tbl) => {
                for row in tbl.rows {
                    let joined = row.iter().map(|c| c.trim()).collect::<Vec<_>>().join("\t");
                    push_line(&mut paragraphs, &mut total_bytes, joined)?;
                }
            }
            RichBlock::Image(_) => {}
            RichBlock::Chart(chart) => {
                push_line(
                    &mut paragraphs,
                    &mut total_bytes,
                    chart.fallback_title().to_string(),
                )?;
            }
        }
    }
    Ok(paragraphs)
}

/// Runs paragraph-level LCS diff with explicit `>512` truncation reporting (`PD-418`).
pub(crate) fn handle_compare_documents(
    entries: &[(String, StrictJsonValue)],
) -> Result<String, EasyOfficeError> {
    let before = parse_paragraph_array(entries, "before")?;
    let after = if let Some(b64) = StrictJsonValue::get_str(entries, "afterSourceBase64") {
        let name = StrictJsonValue::get_str(entries, "afterFileName");
        decode_comparison_file_paragraphs(b64, name)?
    } else {
        parse_paragraph_array(entries, "after")?
    };

    let cap = LocalSmartAssistant::MAX_DIFF_PARAGRAPHS;
    let before_count = before.len();
    let after_count = after.len();
    let truncated = before_count > cap || after_count > cap;
    let warning = if truncated {
        format!(
            "문단이 {cap}개를 넘어 앞 {cap}개 문단만 비교했습니다(현재 문서 {before_count}개, 비교 문서 {after_count}개)."
        )
    } else {
        String::new()
    };

    let lines = LocalSmartAssistant::diff_documents_lcs(&before, &after);
    let (mut unchanged, mut added, mut removed) = (0usize, 0usize, 0usize);
    for line in &lines {
        match line.kind {
            DiffLineKind::Unchanged => unchanged += 1,
            DiffLineKind::Added => added += 1,
            DiffLineKind::Removed => removed += 1,
        }
    }

    let mut out = String::with_capacity(256 + lines.len() * 48);
    let _ = write!(
        out,
        "{{\"status\":\"OK\",\"truncated\":{truncated},\"maxParagraphs\":{cap},\"beforeCount\":{before_count},\"afterCount\":{after_count},\"warning\":"
    );
    push_json_string(&mut out, &warning);
    let _ = write!(
        out,
        ",\"summary\":{{\"unchanged\":{unchanged},\"added\":{added},\"removed\":{removed}}},\"lines\":["
    );
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let kind = match line.kind {
            DiffLineKind::Unchanged => "unchanged",
            DiffLineKind::Added => "added",
            DiffLineKind::Removed => "removed",
        };
        let _ = write!(out, "{{\"kind\":\"{kind}\",\"text\":");
        push_json_string(&mut out, &line.text);
        out.push('}');
    }
    out.push_str("]}");
    Ok(out)
}
