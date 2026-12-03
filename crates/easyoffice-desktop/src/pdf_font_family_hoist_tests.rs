//! The local rhwp patch "font-family once per page" (PD-403, `patches/rhwp/`): a page SVG carries the list most of
//! its texts share on the root `<svg>` and the texts drop their copy. The patched page must draw and convert as the
//! page with the list on every visible text does: same PDF bytes.
//!
//! Limit (PD-434): the comparison page is rebuilt from the patched output by `expanded()`, a model of what an
//! unpatched rhwp writes. The test binary links only the patched rhwp, so no output of a pristine build is compared;
//! `scripts/test-rhwp-local-patches.mjs` pins the patch against the recorded base blob instead. The tests return early
//! where the rhwp checkout or its fonts are missing, like the other font tests.

use crate::pdf_export::{verify_exported_pdf, PdfAssembler};
use rhwp::DocumentCore;
use std::path::Path;
use std::sync::Arc;
use usvg::fontdb::Database;

const ATTR: &str = " font-family=\"";

fn fonts() -> Option<Arc<Database>> {
    crate::pdf_fonts::tests::bundled_only_db().map(Arc::new)
}

fn sample(name: &str) -> Option<Vec<u8>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/rhwp/rhwp-studio/public/samples");
    std::fs::read(dir.join(name)).ok()
}

/// The root list of `svg`, if the root tag has one.
fn root_list(svg: &str) -> Option<&str> {
    let root = &svg[..svg.find('>')?];
    let start = root.find(ATTR)? + ATTR.len();
    Some(&root[start..start + root[start..].find('"')?])
}

fn is_transparent_overlay(tag: &str) -> bool {
    tag.contains(" fill-opacity=\"0\"") && !tag.contains(" stroke=")
}

/// A model of the page an unpatched rhwp writes (derived from the patched page, not produced by a pristine build):
/// root `font-family` stripped, copied back onto every visible text that has no list of its own, while transparent
/// search-overlay `<text fill-opacity="0">` stays without `font-family`.
fn expanded(svg: &str) -> String {
    let Some(list) = root_list(svg) else {
        return svg.to_string();
    };
    let root_end = svg.find('>').expect("root tag ends");
    let root = &svg[..root_end];
    let attr_start = root.find(ATTR).expect("root font-family");
    let attr_end = attr_start + ATTR.len() + list.len() + 1;
    let mut out = String::with_capacity(svg.len() * 3);
    out.push_str(&svg[..attr_start]);
    out.push_str(&svg[attr_end..root_end]);
    let mut rest = &svg[root_end..];
    while let Some(at) = rest.find("<text ") {
        let tag_end = at + rest[at..].find('>').expect("a text tag ends");
        let tag = &rest[at..tag_end];
        out.push_str(&rest[..at + "<text".len()]);
        if !tag.contains(ATTR) && !is_transparent_overlay(tag) {
            out.push_str(ATTR);
            out.push_str(list);
            out.push('"');
        }
        out.push_str(&rest[at + "<text".len()..tag_end]);
        rest = &rest[tag_end..];
    }
    out.push_str(rest);
    out
}

fn pdf(fonts: &Arc<Database>, pages: &[String]) -> Vec<u8> {
    let mut assembler = PdfAssembler::new(fonts, true);
    assembler.add_pages(pages).expect("pages");
    let pdf = assembler.finish().expect("pdf");
    verify_exported_pdf(&pdf, pages.len(), true).expect("verified");
    pdf
}

#[test]
fn a_page_names_its_common_font_list_once_on_the_root_and_converts_like_the_modeled_expansion() {
    let Some(fonts) = fonts() else {
        return;
    };
    let mut hoisted_pages = 0usize;
    let mut transparent_hoisted_pages = 0usize;
    for (name, limit) in [
        ("biz_plan.hwp", u32::MAX),
        ("form-002.hwpx", 4),
        ("kps-ai.hwp", 12),
    ] {
        let Some(bytes) = sample(name) else {
            return;
        };
        let core = DocumentCore::from_bytes(&bytes).expect("parse");
        let pages: Vec<String> = (0..core.page_count().min(limit))
            .map(|page| core.render_page_svg_native(page).expect("svg"))
            .collect();
        let full: Vec<String> = pages.iter().map(|svg| expanded(svg)).collect();
        let mut doc_hoisted = 0usize;
        for (page, (short, long)) in pages.iter().zip(&full).enumerate() {
            // A page with a visible text that has no list of its own is left as rhwp writes it.
            if root_list(short).is_none() {
                assert_eq!(short, long, "{name} page {page}: nothing to expand");
                continue;
            }
            doc_hoisted += 1;
            hoisted_pages += 1;
            if has_transparent_text_without_font(short) {
                transparent_hoisted_pages += 1;
            }
            assert!(
                long.len() > short.len(),
                "{name} page {page}: the expanded page is longer"
            );
            assert!(
                page_texts(long) == page_texts(short)
                    && long.matches(ATTR).count() > short.matches(ATTR).count(),
                "{name} page {page}: the same texts, more lists"
            );
        }
        assert!(
            doc_hoisted > 0,
            "{name}: pages with transparent fill-opacity=\"0\" text overlays also hoist their common font-family"
        );
        assert_eq!(
            pdf(&fonts, &pages),
            pdf(&fonts, &full),
            "{name}: the same PDF"
        );
    }
    assert!(
        hoisted_pages > 0,
        "the patch writes the list on the root of some pages"
    );
    assert!(
        transparent_hoisted_pages > 0,
        "at least one hoisted page carries an unstyled fill-opacity=\"0\" search overlay"
    );
}

fn has_transparent_text_without_font(svg: &str) -> bool {
    let mut rest = svg;
    while let Some(at) = rest.find("<text ") {
        let Some(end) = rest[at..].find('>') else {
            break;
        };
        let tag = &rest[at..at + end];
        if !tag.contains(ATTR) && is_transparent_overlay(tag) {
            return true;
        }
        rest = &rest[at + end..];
    }
    false
}

fn page_texts(svg: &str) -> usize {
    svg.matches("<text ").count()
}

#[test]
fn the_expansion_used_here_puts_the_root_list_on_texts_without_one_and_keeps_the_others() {
    let svg = concat!(
        r#"<svg font-family="A, B">"#,
        r#"<text x="1">a</text>"#,
        r#"<text x="1" fill-opacity="0">-</text>"#,
        r#"<text font-family="C" x="2">b</text>"#,
        r#"</svg>"#,
    );
    assert_eq!(
        expanded(svg),
        concat!(
            r#"<svg>"#,
            r#"<text font-family="A, B" x="1">a</text>"#,
            r#"<text x="1" fill-opacity="0">-</text>"#,
            r#"<text font-family="C" x="2">b</text>"#,
            r#"</svg>"#,
        )
    );
    let no_root = r#"<svg><text x="1">a</text></svg>"#;
    assert_eq!(expanded(no_root), no_root);
}
