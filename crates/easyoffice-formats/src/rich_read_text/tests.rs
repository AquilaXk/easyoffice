use super::*;
use crate::{RichRun, RichScript};
use std::time::Instant;

fn paras(blocks: &[RichBlock]) -> Vec<&RichParagraph> {
    blocks
        .iter()
        .filter_map(|b| match b {
            RichBlock::Paragraph(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[test]
fn setext_headings_thematic_break_and_blockquotes_match_contract() {
    let md = "대제목\n===\n\n중제목\n---\n\n---\n\n>> 2단 인용\n> > > 3단 인용\n";
    let blocks = read_markdown(md).expect("markdown parse");
    assert_eq!(blocks.len(), 4);
    let ps = paras(&blocks);
    assert_eq!(ps[0].heading_level, 1);
    assert_eq!(ps[0].plain_text(), "대제목");
    assert_eq!(ps[1].heading_level, 2);
    assert_eq!(ps[1].plain_text(), "중제목");
    assert_eq!(ps[2].left_indent_twips, Some(1440));
    assert_eq!(ps[2].plain_text(), "2단 인용");
    assert_eq!(ps[3].left_indent_twips, Some(2160));
    assert_eq!(ps[3].plain_text(), "3단 인용");
}

#[test]
fn atx_headings_thematic_breaks_and_code_blocks_parse_per_commonmark() {
    let md = "\
### 3단계 제목 ###
***
___
- - -

```rust
let x = **not_bold** &copy;;
```

~~~
~~~ tilde fence content
~~~

    indented code line 1

    indented code line 2
";
    let blocks = read_markdown(md).expect("markdown parse");
    let ps = paras(&blocks);
    assert_eq!(ps.len(), 4);
    assert_eq!(ps[0].heading_level, 3);
    assert_eq!(ps[0].plain_text(), "3단계 제목");
    assert_eq!(ps[1].plain_text(), "let x = **not_bold** &copy;;");
    assert_eq!(ps[2].plain_text(), "~~~ tilde fence content");
    assert_eq!(
        ps[3].plain_text(),
        "indented code line 1\n\nindented code line 2"
    );
}

#[test]
fn nested_lists_task_items_and_ordered_lists_preserve_levels() {
    let md = "\
- [x] 완료 작업
  - [ ] 하위 작업 1
    - [X] 2단계 완료
1. 순서 항목
  2) 중첩 순서
- 돌아온 0단계
";
    let blocks = read_markdown(md).expect("list parse");
    let ps = paras(&blocks);
    assert_eq!(ps.len(), 6);
    assert_eq!(
        (ps[0].list, ps[0].task_checked, ps[0].list_level),
        (Some(RichListKind::Task), true, 0)
    );
    assert_eq!(
        (ps[1].list, ps[1].task_checked, ps[1].list_level),
        (Some(RichListKind::Task), false, 1)
    );
    assert_eq!(
        (ps[2].list, ps[2].task_checked, ps[2].list_level),
        (Some(RichListKind::Task), true, 2)
    );
    assert_eq!(
        (ps[3].list, ps[3].list_level),
        (Some(RichListKind::Ordered), 0)
    );
    assert_eq!(
        (ps[4].list, ps[4].list_level),
        (Some(RichListKind::Ordered), 1)
    );
    assert_eq!(
        (ps[5].list, ps[5].list_level),
        (Some(RichListKind::Bullet), 0)
    );
}

#[test]
fn gfm_pipe_table_alignments_links_and_escaping() {
    let md = "\
| 이름 | 설명 | 링크 |\r\n\
| :--- | :---: | ---: |\r\n\
| a\\|b | **강조** `|code|` | [이동](https://example.com) |\r\n\
\r\n\
col1 | col2\r\n\
--- | ---\r\n\
v1 | v2\r\n\
";
    let blocks = read_markdown(md).expect("tables parse");
    assert_eq!(blocks.len(), 2);
    let RichBlock::Table(t0) = &blocks[0] else {
        panic!("expected table 0");
    };
    assert_eq!(t0.rows[0], ["이름", "설명", "링크"]);
    assert_eq!(t0.rows[1], ["a|b", "강조 |code|", "이동"]);
    assert_eq!(t0.links.len(), 1);
    assert_eq!(t0.links[0].url, "https://example.com");

    let RichBlock::Table(t1) = &blocks[1] else {
        panic!("expected pipeless table 1");
    };
    assert_eq!(t1.rows, vec![vec!["col1", "col2"], vec!["v1", "v2"]]);
}

#[test]
fn inline_emphasis_rule_of_3_nesting_and_easyoffice_extensions() {
    let runs: Vec<RichRun> = parse_md_inline(
        "**굵게** *기울임* ***둘다*** ***기울먼저* 그다음굵게** _밑줄별_ foo_bar_baz ~~취소~~ H~2~O x^2^ ==형광== <u>밑줄</u> <foo>",
    );
    let full: String = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        full,
        "굵게 기울임 둘다 기울먼저 그다음굵게 밑줄별 foo_bar_baz 취소 H2O x2 형광 밑줄 <foo>"
    );
    assert!(runs.iter().any(|r| r.text == "굵게" && r.bold && !r.italic));
    assert!(runs.iter().any(|r| r.text == "둘다" && r.bold && r.italic));
    assert!(runs
        .iter()
        .any(|r| r.text == "기울먼저" && r.bold && r.italic));
    assert!(runs
        .iter()
        .any(|r| r.text == " 그다음굵게" && r.bold && !r.italic));
    assert!(runs.iter().any(|r| r.text == "밑줄별" && r.italic));
    assert!(runs.iter().any(|r| r.text == " foo_bar_baz " && !r.italic));
    assert!(runs.iter().any(|r| r.text == "취소" && r.strike));
    assert!(runs
        .iter()
        .any(|r| r.text == "2" && r.script == RichScript::Subscript));
    assert!(runs
        .iter()
        .any(|r| r.text == "2" && r.script == RichScript::Superscript));
    assert!(runs
        .iter()
        .any(|r| r.text == "형광" && r.highlight.as_deref() == Some("FFFF00")));
    assert!(runs.iter().any(|r| r.text == "밑줄" && r.underline));
}

#[test]
fn inline_autolinks_escapes_entities_breaks_and_unsafe_urls() {
    let runs = parse_md_inline(
        r#"&amp; &#x41; &#66; \*esc\* `<x>` <https://example.org/p> <user@example.org> [bad](javascript:alert(1)) a  
b\
c<br/>d"#,
    );
    let text: String = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(
        text,
        "& A B *esc* <x> https://example.org/p user@example.org [bad](javascript:alert(1)) a\nb\nc\nd"
    );
    assert!(runs
        .iter()
        .any(|r| r.text == "https://example.org/p"
            && r.link.as_deref() == Some("https://example.org/p")));
    assert!(runs
        .iter()
        .any(|r| r.text == "user@example.org"
            && r.link.as_deref() == Some("mailto:user@example.org")));
    assert!(runs.iter().all(|r| !r
        .link
        .as_deref()
        .is_some_and(|u| u.starts_with("javascript:"))));
}

#[test]
fn plain_text_normalizes_crlf_cr_and_nul() {
    let input = "첫 줄\r\n\r둘째\0줄\n";
    let blocks = read_plain_text(input).expect("plain text");
    let ps = paras(&blocks);
    assert_eq!(ps.len(), 2);
    assert_eq!(ps[0].plain_text(), "첫 줄");
    assert_eq!(ps[1].plain_text(), "둘째\u{FFFD}줄");
}

#[test]
fn hostile_deep_blockquotes_fail_closed_past_max_depth() {
    let ok_line = format!("{} ok", ">".repeat(MAX_QUOTE_DEPTH));
    let ok = read_markdown(&ok_line).expect("depth 32 should succeed");
    assert_eq!(ok.len(), 1);

    let bad_500 = format!("{} boom", ">".repeat(500));
    let err = read_markdown(&bad_500).unwrap_err();
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
}

#[test]
fn hostile_100k_column_pipe_table_fails_closed_fast() {
    let mut header = "|a".repeat(100_000);
    header.push('|');
    let mut sep = "|---".repeat(100_000);
    sep.push('|');
    let doc = format!("{header}\n{sep}\n");

    let start = Instant::now();
    let err = read_markdown(&doc).unwrap_err();
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));
    assert!(
        start.elapsed().as_millis() < 200,
        "100k table bomb took {:?}",
        start.elapsed()
    );
}

#[test]
fn hostile_delimiter_and_backtick_and_bracket_bombs_fail_closed_or_run_linear() {
    // Unclosed delimiter bomb exceeding MAX_INLINE_DELIM_CHARS fails closed immediately.
    let over_delim = format!("a{}", "***".repeat(12_000));
    let err = try_parse_md_inline(&over_delim).unwrap_err();
    assert!(matches!(err, EasyOfficeError::ResourceBudgetExceeded(_)));

    // Large unclosed emphasis bomb just below cap completes cleanly in O(N) time.
    let star_bomb = format!("a {}", "*b ".repeat(5_000));
    let t0 = Instant::now();
    let runs = try_parse_md_inline(&star_bomb).expect("bounded linear emphasis");
    assert!(!runs.is_empty());
    assert!(
        t0.elapsed().as_millis() < 200,
        "star bomb was not linear: {:?}",
        t0.elapsed()
    );

    // Backtick code-span matching bomb completes in O(N) time.
    let bt_bomb = "` ".repeat(10_000);
    let t1 = Instant::now();
    let bt_runs = try_parse_md_inline(&bt_bomb).expect("linear backtick");
    assert!(!bt_runs.is_empty());
    assert!(
        t1.elapsed().as_millis() < 200,
        "backtick bomb was not linear: {:?}",
        t1.elapsed()
    );

    // Unclosed nested brackets & link scan bombs complete in O(N) time.
    let br_bomb = "[".repeat(10_000) + &"a]".repeat(10_000);
    let t2 = Instant::now();
    let br_runs = try_parse_md_inline(&br_bomb).expect("linear brackets");
    assert!(!br_runs.is_empty());
    assert!(
        t2.elapsed().as_millis() < 200,
        "bracket bomb was not linear: {:?}",
        t2.elapsed()
    );

    let paren_bomb = "[a]((".repeat(5_000);
    let t3 = Instant::now();
    let p_runs = try_parse_md_inline(&paren_bomb).expect("linear paren link scan");
    assert!(!p_runs.is_empty());
    assert!(
        t3.elapsed().as_millis() < 200,
        "paren bomb was not linear: {:?}",
        t3.elapsed()
    );
}

#[test]
fn hostile_excessive_lines_and_links_fail_closed() {
    let over_lines = "\n".repeat(MAX_MARKDOWN_LINES + 5);
    let line_err = read_markdown(&over_lines).unwrap_err();
    assert!(matches!(
        line_err,
        EasyOfficeError::ResourceBudgetExceeded(_)
    ));

    let over_links = "[x](https://a.example) ".repeat(MAX_LINKS_PER_DOC + 2);
    let link_err = read_markdown(&over_links).unwrap_err();
    assert!(matches!(
        link_err,
        EasyOfficeError::ResourceBudgetExceeded(_)
    ));
}
