//! 모듈별 고밀도 문맥 직렬화 및 시트 구조 압축기.

use easyoffice_formats::EasyOfficeError;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::context::{BaseContext, DocContext, PdfContext, SelectionContext, SlideItem};
use super::delta::Tier2Included;
use super::prompt::{
    escape_context_text, push_line_with_limit, push_omitted, req_context_byte_budget,
    write_common_context_header, write_doc_selection_header, write_windowed,
};
use super::types::{
    CopilotModule, CopilotRunRequest, MAX_PROMPT_BASE_RECORDS, MAX_PROMPT_CONTEXT_BYTES,
    MAX_PROMPT_DOC_PARAGRAPHS, MAX_PROMPT_SLIDES,
};
use super::window::{select_window, Line};

#[path = "compact_sheet.rs"]
mod sheet;

pub(super) use sheet::{format_cell_display, parse_cell_coord, parse_range_bounds};
pub use sheet::{write_sheet_context, write_sheet_context_with_budget};

const DOC_LINE_AFFIX_BYTES: usize = "  [] \n".len();
const OMIT_NOTICE_RESERVE: usize = 96;

const fn decimal_digits(mut n: usize) -> usize {
    let mut digits = 1;
    while n >= 10 {
        n /= 10;
        digits += 1;
    }
    digits
}

fn selection_too_large() -> EasyOfficeError {
    EasyOfficeError::InvalidArgument("선택한 범위가 너무 커서 처리할 수 없습니다.".to_string())
}

/// `DOC`·`HWP` 일반 요청에서 프롬프트에 다 실리지 못한 문단(명시적 생략·상한 초과·희소 슬롯·예산 절단) 여부를 판별한다.
pub fn doc_has_unread_blocks(req: &CopilotRunRequest) -> bool {
    let Some(doc) = req.context.doc.as_ref() else {
        return false;
    };
    if doc.omitted_paragraphs > 0
        || doc.paragraphs.len() > MAX_PROMPT_DOC_PARAGRAPHS
        || doc.paragraphs.iter().any(Option::is_none)
    {
        return true;
    }
    let budget = req_context_byte_budget(req);
    let mut header = String::with_capacity(96);
    write_common_context_header(&mut header, req);
    if req.lightweight || req.command.is_some() {
        write_doc_selection_header(&mut header, &req.selection);
    }
    let mut used = header.len();
    for (idx, slot) in doc.paragraphs.iter().enumerate() {
        if let Some(p) = slot.as_ref().filter(|p| !p.trim().is_empty()) {
            let line_bytes =
                DOC_LINE_AFFIX_BYTES + decimal_digits(idx) + escape_context_text(p).len();
            if used + line_bytes > budget {
                return true;
            }
            used += line_bytes;
        }
    }
    false
}

/// 읽기 도구 스키마 노출 여부를 판정한다(경계 토글 캐시 무효화 방지용 상시 노출).
pub fn has_read_tools(req: &CopilotRunRequest) -> bool {
    !req.lightweight
        && req.command.is_none()
        && matches!(
            req.module,
            CopilotModule::Doc
                | CopilotModule::Hwp
                | CopilotModule::Sheet
                | CopilotModule::Pdf
                | CopilotModule::Base
                | CopilotModule::Slide
        )
}

fn selected_span_matches_loaded(
    doc: &DocContext,
    selection: &SelectionContext,
    included: &BTreeSet<usize>,
) -> bool {
    let sel_trimmed = doc.selected_text.trim();
    if sel_trimmed.is_empty() {
        return true;
    }
    let start = selection.paragraph_index.unwrap_or(0);
    let end = selection.paragraph_end.unwrap_or(start);
    if start <= end && end < doc.paragraphs.len() {
        let mut combined = String::new();
        let mut all_present = true;
        for idx in start..=end {
            match doc.paragraphs.get(idx) {
                Some(Some(para)) if included.contains(&idx) => {
                    if idx > start {
                        combined.push('\n');
                    }
                    combined.push_str(para);
                }
                _ => {
                    all_present = false;
                    break;
                }
            }
        }
        if all_present && (combined == doc.selected_text || combined.trim() == sel_trimmed) {
            return true;
        }
    }
    included.iter().any(|&idx| {
        matches!(
            doc.paragraphs.get(idx),
            Some(Some(para)) if para == &doc.selected_text || para.trim() == sel_trimmed
        )
    })
}

pub fn write_doc_context(
    out: &mut String,
    doc: &DocContext,
    selection: &SelectionContext,
    command: bool,
) -> Result<(), EasyOfficeError> {
    let mut tier2 = Tier2Included::default();
    write_doc_context_with_budget(
        out,
        doc,
        selection,
        command,
        false,
        &mut tier2,
        MAX_PROMPT_CONTEXT_BYTES,
    )
}

pub fn write_doc_context_with_budget(
    out: &mut String,
    doc: &DocContext,
    selection: &SelectionContext,
    command: bool,
    separate_volatile: bool,
    tier2: &mut Tier2Included,
    budget: usize,
) -> Result<(), EasyOfficeError> {
    let mut included = BTreeSet::new();
    if command {
        let start = selection.paragraph_index.unwrap_or(0);
        let span = start..=selection.paragraph_end.unwrap_or(start);
        let lines: Vec<Line> = doc
            .paragraphs
            .iter()
            .enumerate()
            .filter_map(|(idx, slot)| {
                let text = slot.as_deref()?;
                if text.trim().is_empty() && !span.contains(&idx) {
                    return None;
                }
                Some(Line {
                    index: idx,
                    text: format!("  [{idx}] {}", escape_context_text(text)),
                })
            })
            .collect();
        let (tail, kept_ids) = write_windowed(out, &lines, &span, doc.paragraphs.len(), "문단")
            .ok_or_else(selection_too_large)?;
        included.extend(kept_ids);
        push_omitted(
            out,
            doc.paragraphs.len().saturating_sub(tail) + doc.omitted_paragraphs,
            "문단",
        );
    } else {
        let mut consumed = 0usize;
        let mut unseen_sparse = 0usize;
        for (idx, slot) in doc
            .paragraphs
            .iter()
            .enumerate()
            .take(MAX_PROMPT_DOC_PARAGRAPHS)
        {
            match slot {
                None => {
                    unseen_sparse += 1;
                    consumed = idx + 1;
                }
                Some(text) => {
                    if !text.trim().is_empty()
                        && !push_line_with_limit(
                            out,
                            &format!("  [{idx}] {}", escape_context_text(text)),
                            budget,
                        )
                    {
                        break;
                    }
                    included.insert(idx);
                    consumed = idx + 1;
                }
            }
        }
        push_omitted(
            out,
            doc.paragraphs.len().saturating_sub(consumed) + doc.omitted_paragraphs + unseen_sparse,
            "문단",
        );
    }
    let matches_loaded = selected_span_matches_loaded(doc, selection, &included);
    tier2.doc_selected_matches_loaded = matches_loaded;
    tier2.doc_paras.extend(included);
    if !separate_volatile && !doc.selected_text.trim().is_empty() && !matches_loaded {
        let _ = writeln!(
            out,
            "선택 텍스트: {}",
            escape_context_text(&doc.selected_text)
        );
    }
    Ok(())
}

pub fn write_base_context(out: &mut String, base: &BaseContext) {
    write_base_context_with_budget(out, base, MAX_PROMPT_CONTEXT_BYTES);
}

pub fn write_base_context_with_budget(out: &mut String, base: &BaseContext, budget: usize) {
    let tables: Vec<Cow<'_, str>> = base.tables.iter().map(|t| escape_context_text(t)).collect();
    if !push_line_with_limit(out, &format!("테이블 목록: {}", tables.join(", ")), budget) {
        push_omitted(out, tables.len(), "테이블");
    }
    let _ = writeln!(
        out,
        "현재 테이블: {} (레코드 {}건)",
        escape_context_text(&base.table),
        base.total_records
    );
    let fields: Vec<String> = base
        .fields
        .iter()
        .map(|f| {
            format!(
                "{}({})",
                escape_context_text(&f.name),
                escape_context_text(&f.kind)
            )
        })
        .collect();
    if !push_line_with_limit(out, &format!("필드: {}", fields.join(", ")), budget) {
        push_omitted(out, fields.len(), "필드");
    }
    let mut shown = 0usize;
    for (idx, row) in base
        .records
        .iter()
        .take(MAX_PROMPT_BASE_RECORDS)
        .enumerate()
    {
        let mut row_line = format!("  [{idx}] ");
        for (c_idx, val) in row.iter().enumerate() {
            if c_idx > 0 {
                row_line.push_str(" | ");
            }
            for ch in escape_context_text(val).chars() {
                row_line.push(match ch {
                    '|' => '/',
                    '\r' | '\n' => ' ',
                    _ => ch,
                });
            }
        }
        if !push_line_with_limit(out, &row_line, budget) {
            break;
        }
        shown += 1;
    }
    push_omitted(out, base.total_records.saturating_sub(shown), "건");
}

pub(super) fn parse_pdf_page_prefix(line: &str) -> Option<usize> {
    let rest = line.trim_start().strip_prefix('[')?;
    let idx = rest.find("쪽]")?;
    rest[..idx].trim().parse::<usize>().ok().filter(|&p| p >= 1)
}

pub fn write_pdf_context(out: &mut String, pdf: &PdfContext) {
    let mut pages = BTreeSet::new();
    write_pdf_context_with_budget(out, pdf, false, &mut pages, MAX_PROMPT_CONTEXT_BYTES);
}

pub fn write_pdf_context_with_budget(
    out: &mut String,
    pdf: &PdfContext,
    separate_volatile: bool,
    emitted_pages: &mut BTreeSet<usize>,
    context_limit: usize,
) {
    if separate_volatile {
        let _ = writeln!(out, "전체 쪽 수: {}", pdf.page_count);
    } else {
        let _ = writeln!(
            out,
            "전체 쪽 수: {}, 현재 쪽: {}",
            pdf.page_count,
            pdf.active_page.unwrap_or(1)
        );
    }
    let raw_lines: Vec<&str> = pdf.text.lines().collect();
    if raw_lines.is_empty() {
        return;
    }
    let anchor = if separate_volatile {
        pdf.anchor_page.or(pdf.active_page).unwrap_or(1).max(1)
    } else {
        pdf.active_page.unwrap_or(1).max(1)
    };
    let (mut cur_page, mut saw_real) = (1usize, false);
    let mut lines = Vec::with_capacity(raw_lines.len());
    let mut line_pages = Vec::with_capacity(raw_lines.len());
    let (mut target_start, mut target_end) = (None, None);
    for (idx, raw) in raw_lines.iter().enumerate() {
        let banner = raw.starts_with("[앞 ") && raw.ends_with("쪽 생략]");
        if let Some(p) = parse_pdf_page_prefix(raw) {
            cur_page = p;
            saw_real = true;
        }
        let assigned = (!banner && (saw_real || !raw.trim().is_empty())).then_some(cur_page);
        if !banner && cur_page == anchor {
            target_start.get_or_insert(idx);
            target_end = Some(idx);
        }
        lines.push(Line {
            index: idx,
            text: escape_context_text(raw).into_owned(),
        });
        line_pages.push(assigned);
    }
    let start = target_start.unwrap_or(0);
    let end = target_end.unwrap_or(start);
    let budget = context_limit.saturating_sub(out.len() + OMIT_NOTICE_RESERVE);
    if let Some((before, selected, after)) = select_window(&lines, &(start..=end), budget) {
        let cut_front = lines
            .iter()
            .filter(|l| l.index < start)
            .count()
            .saturating_sub(before.len());
        if cut_front > 0 {
            let _ = writeln!(out, "[앞 {cut_front}줄 생략]");
        }
        for line in before.iter().chain(selected).chain(after) {
            out.push_str(&line.text);
            out.push('\n');
            if let Some(p) = line_pages.get(line.index).copied().flatten() {
                emitted_pages.insert(p);
            }
        }
        let cut_after = lines
            .iter()
            .filter(|l| l.index > end)
            .count()
            .saturating_sub(after.len());
        push_omitted(out, cut_after, "줄");
        return;
    }
    let limit = context_limit.saturating_sub(OMIT_NOTICE_RESERVE);
    if start > 0 {
        if start == 2
            && lines[0].text.ends_with("쪽 생략]")
            && lines[1].text.is_empty()
            && out.len() + lines[0].text.len() + 2 <= limit
        {
            out.push_str(&lines[0].text);
            out.push_str("\n\n");
        } else if out.len() + 32 <= limit {
            let _ = writeln!(out, "[앞 {start}줄 생략]");
        }
    }
    let (mut shown, mut clipped_first) = (0usize, false);
    for line in &lines[start..] {
        if out.len() + line.text.len() < limit {
            out.push_str(&line.text);
            out.push('\n');
            if let Some(p) = line_pages.get(line.index).copied().flatten() {
                emitted_pages.insert(p);
            }
            shown += 1;
        } else {
            if shown == 0 {
                let cut = super::cache::clamp_utf8_boundary(
                    &line.text,
                    limit.saturating_sub(out.len() + 1),
                );
                if cut > 0 {
                    out.push_str(&line.text[..cut]);
                    out.push('\n');
                    if let Some(p) = line_pages.get(line.index).copied().flatten() {
                        emitted_pages.insert(p);
                    }
                    clipped_first = true;
                }
            }
            break;
        }
    }
    let omitted = lines.len().saturating_sub(start + shown);
    push_omitted(
        out,
        if clipped_first {
            omitted.max(1)
        } else {
            omitted
        },
        "줄",
    );
}

pub(super) fn slide_line(i: usize, s: &SlideItem) -> String {
    let mut line = format!("  [{i}] 제목={}", escape_context_text(&s.title));
    if !s.bullets.is_empty() {
        let bullets: Vec<Cow<'_, str>> = s.bullets.iter().map(|b| escape_context_text(b)).collect();
        let _ = write!(line, " | 항목={bullets:?}");
    }
    if !s.notes.trim().is_empty() {
        let _ = write!(line, " | 노트={}", escape_context_text(&s.notes));
    }
    if !s.layout.trim().is_empty() && s.layout.trim() != "titleAndContent" {
        let _ = write!(line, " | 레이아웃={}", escape_context_text(&s.layout));
    }
    if !s.elements.is_empty() {
        let els: Vec<String> = s
            .elements
            .iter()
            .map(|el| {
                format!(
                    "{}:{}({},{},{}x{}):{}",
                    escape_context_text(&el.id),
                    escape_context_text(&el.kind),
                    el.x,
                    el.y,
                    el.w,
                    el.h,
                    escape_context_text(&el.text)
                )
            })
            .collect();
        let _ = write!(line, " | 개체=[{}]", els.join(", "));
    }
    line
}

fn inactive_slide_line(i: usize, s: &SlideItem) -> String {
    let mut counts = String::new();
    if !s.bullets.is_empty() {
        let _ = write!(counts, "항목 {}개", s.bullets.len());
    }
    if !s.elements.is_empty() {
        if !counts.is_empty() {
            counts.push_str(", ");
        }
        let _ = write!(counts, "개체 {}개", s.elements.len());
    }
    if counts.is_empty() {
        format!("  [{i}] 제목={}", escape_context_text(&s.title))
    } else {
        format!("  [{i}] 제목={} ({counts})", escape_context_text(&s.title))
    }
}

pub fn write_slide_context(
    out: &mut String,
    slides: &[SlideItem],
    target: Option<usize>,
) -> Result<(), EasyOfficeError> {
    let mut expanded = BTreeSet::new();
    write_slide_context_with_budget(
        out,
        slides,
        0,
        None,
        false,
        target,
        &mut expanded,
        MAX_PROMPT_CONTEXT_BYTES,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "context writer passes selection state and budget explicitly"
)]
pub fn write_slide_context_with_budget(
    out: &mut String,
    slides: &[SlideItem],
    active_index: usize,
    anchor_index: Option<usize>,
    separate_volatile: bool,
    target: Option<usize>,
    expanded: &mut BTreeSet<usize>,
    budget: usize,
) -> Result<(), EasyOfficeError> {
    let Some(target) = target else {
        let pinned = if separate_volatile {
            anchor_index.unwrap_or(active_index)
        } else {
            active_index
        };
        let eff_active = if pinned < slides.len() { pinned } else { 0 };
        let multi = slides.len() > 1;
        let mut shown = 0usize;
        for (idx, slide) in slides.iter().enumerate().take(MAX_PROMPT_SLIDES) {
            let full = !multi || idx == eff_active;
            let line = if full {
                slide_line(idx, slide)
            } else {
                inactive_slide_line(idx, slide)
            };
            if !push_line_with_limit(out, &line, budget) {
                break;
            }
            if full {
                expanded.insert(idx);
            }
            shown += 1;
        }
        push_omitted(out, slides.len() - shown, "슬라이드");
        return Ok(());
    };
    let lines: Vec<Line> = slides
        .iter()
        .enumerate()
        .map(|(idx, slide)| Line {
            index: idx,
            text: slide_line(idx, slide),
        })
        .collect();
    let (tail, _) = write_windowed(out, &lines, &(target..=target), slides.len(), "슬라이드")
        .ok_or_else(selection_too_large)?;
    push_omitted(out, slides.len().saturating_sub(tail), "슬라이드");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_unread_distinguishes_empty_paragraphs_from_unloaded_slots() {
        let mut req = CopilotRunRequest::default_for_test(CopilotModule::Doc);
        req.context.doc = Some(DocContext {
            paragraphs: vec![Some("본문".into()), Some(String::new())],
            ..DocContext::default()
        });
        assert!(!doc_has_unread_blocks(&req));
        req.context.doc.as_mut().unwrap().paragraphs.push(None);
        assert!(doc_has_unread_blocks(&req));
    }
}
