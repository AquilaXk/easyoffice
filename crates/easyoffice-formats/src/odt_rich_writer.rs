//! Writer for ODF Text (`.odt`) rich documents.
//!
//! 참조 구현 (reference implementation): ODF 1.3 Part 3 §3 (OpenDocument format).
//! Content, automatic styles, embedded pictures, lists and master page styles
//! are generated and packed into a standard ODF ZIP container.

use crate::odt_notes_writer::OdtNotesContext;
use crate::rich_defaults::RichDefaults;
use crate::rich_document::frame_paragraph;
use crate::rich_image::check_document_images;
use crate::rich_image_writers::{
    odt_image_paragraph_with_style, MediaParts, ODT_PICTURE_NAMESPACES,
};
use crate::rich_list_writers::{level_of, odt_list_styles_xml, plan_lists, OdtListWriter};
use crate::rich_page_frame::{
    odt_master_pages, odt_pt, odt_styles_xml, split_horizontal_zones, OdtMasterInput,
};
use crate::rich_run_writers::{odt_font_face_decls, odt_text_style_xml, OdtTextKey};
use crate::rich_table_writers::{push_odt_table_with_style, OdtTableStyles};
use crate::rich_toc_writers::{is_toc_block, odt_toc_styles_xml, TocScope};
use crate::rich_writers::{
    odt_para_style_xml, push_odt_paragraph, push_odt_paragraph_with_master, OdtParaKey, StyleTable,
};
use crate::{
    EasyOfficeError, OdfCodec, RichBlock, RichColumns, RichDocument, XmlSanitizer, ZipArchiveCodec,
};

const ODT_MEDIA_DIR: &str = "Pictures";
const ODT_TABLE_CELL_P_STYLE: &str = concat!(
    "<style:style style:name=\"TableCellP\" style:family=\"paragraph\">",
    "<style:paragraph-properties fo:text-align=\"start\" fo:margin-bottom=\"0pt\" fo:line-height=\"100%\"/>",
    "</style:style>",
);

pub(crate) fn pack_odt_rich(doc: &RichDocument) -> Result<Vec<u8>, EasyOfficeError> {
    let entries = odt_rich_entries(doc)?;
    ZipArchiveCodec::pack_compressed(&entries)
}

pub(crate) fn odt_rich_entries(
    doc: &RichDocument,
) -> Result<Vec<(String, Vec<u8>)>, EasyOfficeError> {
    check_document_images(doc)?;
    let mut media = MediaParts::new();
    let mut para_styles: StyleTable<OdtParaKey> = StyleTable::new();
    let mut text_styles: StyleTable<OdtTextKey> = StyleTable::new();
    let mut table_styles = OdtTableStyles::new();
    let mut body = String::with_capacity(1024);
    let lists = plan_lists(&doc.blocks);
    let mut open_lists = OdtListWriter::default();
    let mut toc_scope = TocScope::odt();
    let mut frame_notes_ctx = OdtNotesContext::default();
    let mut notes_ctx = OdtNotesContext::new(doc);
    // Headers and footers go first so their styles enter the shared automatic style tables.
    let page = &doc.page_frame;
    let [header_xml, footer_xml, first_hdr_xml, first_ftr_xml, even_hdr_xml, even_ftr_xml] = [
        (&page.header, true),
        (&page.footer, true),
        (&page.first_header, page.first_page_different),
        (&page.first_footer, page.first_page_different),
        (&page.even_header, page.even_odd_different),
        (&page.even_footer, page.even_odd_different),
    ]
    .map(|(paragraphs, enabled)| {
        (enabled && !paragraphs.is_empty()).then(|| {
            let mut xml = String::new();
            if let Some(zones) = split_horizontal_zones(paragraphs) {
                let region_tags = [
                    ("style:region-left", zones[0]),
                    ("style:region-center", zones[1]),
                    ("style:region-right", zones[2]),
                ];
                for (tag, zone) in region_tags {
                    if let Some(p) = zone {
                        xml.push_str(&format!("<{tag}>"));
                        push_odt_paragraph(
                            &mut xml,
                            &frame_paragraph(p),
                            &mut para_styles,
                            &mut text_styles,
                            &mut frame_notes_ctx,
                        );
                        xml.push_str(&format!("</{tag}>"));
                    }
                }
            } else {
                for p in paragraphs {
                    push_odt_paragraph(
                        &mut xml,
                        &frame_paragraph(p),
                        &mut para_styles,
                        &mut text_styles,
                        &mut frame_notes_ctx,
                    );
                }
            }
            xml
        })
    });
    // The columns of a paragraph make a `text:section`; the blocks after a paragraph stay in its section.
    let mut section: Option<RichColumns> = None;
    let mut section_styles: Vec<RichColumns> = Vec::new();
    let multi_section_pages = page.has_distinct_section_setups();
    let mut cur_page_section = 0usize;
    let mut pending_section: Option<usize> = None;
    let mut extra_section_indices: Vec<usize> = Vec::new();
    let mut toc_master_styles: Vec<(String, String, usize)> = Vec::new();
    let mut table_master_styles: Vec<usize> = Vec::new();
    let mut next_master = |pending: &mut Option<usize>| -> Option<usize> {
        let sec_idx = pending.take()?;
        extra_section_indices.push(sec_idx);
        Some(extra_section_indices.len() + 1)
    };
    for (index, block) in doc.blocks.iter().enumerate() {
        toc_scope.enter(&mut body, &doc.blocks, index);
        if let RichBlock::Paragraph(p) = block {
            let wanted = p.columns.filter(|c| c.count > 1);
            if wanted != section && !is_toc_block(block) {
                open_lists.leave(&mut body);
                if section.is_some() {
                    body.push_str("</text:section>");
                }
                if let Some(cols) = wanted {
                    let number = match section_styles.iter().position(|c| *c == cols) {
                        Some(at) => at + 1,
                        None => {
                            section_styles.push(cols);
                            section_styles.len()
                        }
                    };
                    body.push_str(&format!(
                        "<text:section text:style-name=\"Sect{number}\" text:name=\"Section{index}\">"
                    ));
                }
                section = wanted;
            }
        }
        match (block, lists.block_run[index]) {
            (RichBlock::Paragraph(p), Some(run)) => {
                open_lists.enter(&mut body, &lists, run, level_of(p));
                push_odt_paragraph_with_master(
                    &mut body,
                    p,
                    next_master(&mut pending_section),
                    &mut toc_master_styles,
                    &mut para_styles,
                    &mut text_styles,
                    &mut notes_ctx,
                );
                if p.section_break.is_some() {
                    cur_page_section += 1;
                    if multi_section_pages {
                        pending_section = Some(cur_page_section);
                    }
                }
                continue;
            }
            _ => open_lists.leave(&mut body),
        }
        match block {
            RichBlock::Paragraph(p) => {
                push_odt_paragraph_with_master(
                    &mut body,
                    p,
                    next_master(&mut pending_section),
                    &mut toc_master_styles,
                    &mut para_styles,
                    &mut text_styles,
                    &mut notes_ctx,
                );
                if p.section_break.is_some() {
                    cur_page_section += 1;
                    if multi_section_pages {
                        pending_section = Some(cur_page_section);
                    }
                }
            }
            RichBlock::Table(table) => {
                let tbl_style = next_master(&mut pending_section).map(|n| {
                    table_master_styles.push(n);
                    format!("TblSec{n}")
                });
                push_odt_table_with_style(
                    &mut body,
                    table,
                    tbl_style.as_deref(),
                    &mut table_styles,
                    &mut para_styles,
                    &mut text_styles,
                    &mut media,
                );
            }
            RichBlock::Image(img) => {
                let picture = media.add(ODT_MEDIA_DIR, img);
                let img_style = next_master(&mut pending_section).map(|n| {
                    let key = OdtParaKey {
                        master_page: Some(n),
                        ..OdtParaKey::default()
                    };
                    format!("P{}", para_styles.intern(&key))
                });
                body.push_str(&odt_image_paragraph_with_style(
                    img,
                    picture.ordinal,
                    &picture.path,
                    img_style.as_deref(),
                ));
            }
            RichBlock::Chart(chart) => {
                let title_para = crate::RichParagraph {
                    runs: vec![crate::RichRun::plain(chart.fallback_title())],
                    ..crate::RichParagraph::default()
                };
                push_odt_paragraph_with_master(
                    &mut body,
                    &title_para,
                    next_master(&mut pending_section),
                    &mut toc_master_styles,
                    &mut para_styles,
                    &mut text_styles,
                    &mut notes_ctx,
                );
                push_odt_table_with_style(
                    &mut body,
                    &chart.fallback_table(),
                    None,
                    &mut table_styles,
                    &mut para_styles,
                    &mut text_styles,
                    &mut media,
                );
            }
        }
    }
    open_lists.leave(&mut body);
    toc_scope.enter(&mut body, &doc.blocks, doc.blocks.len());
    if section.is_some() {
        body.push_str("</text:section>");
    }

    let mut run_styles = String::new();
    for (idx, key) in para_styles.keys.iter().enumerate() {
        run_styles.push_str(&odt_para_style_xml(idx + 1, key));
    }
    for (idx, key) in text_styles.keys.iter().enumerate() {
        run_styles.push_str(&odt_text_style_xml(idx + 1, key));
    }
    let mut table_auto_styles = String::new();
    table_styles.write_automatic_styles(&mut table_auto_styles);
    let mut styles = String::from("<office:automatic-styles>");
    styles.push_str(ODT_TABLE_CELL_P_STYLE);
    if doc.blocks.iter().any(is_toc_block) {
        styles.push_str(&odt_toc_styles_xml());
    }
    for (derived, base, n) in &toc_master_styles {
        styles.push_str(&format!(
            "<style:style style:name=\"{derived}\" style:family=\"paragraph\" style:parent-style-name=\"{base}\" style:master-page-name=\"Section{n}\"/>"
        ));
    }
    for &n in &table_master_styles {
        styles.push_str(&format!(
            "<style:style style:name=\"TblSec{n}\" style:family=\"table\" style:master-page-name=\"Section{n}\"/>"
        ));
    }
    styles.push_str(&run_styles);
    for (number, cols) in section_styles.iter().enumerate() {
        styles.push_str(&format!(
            "<style:style style:name=\"Sect{}\" style:family=\"section\"><style:section-properties><style:columns fo:column-count=\"{}\" fo:column-gap=\"{}\"/></style:section-properties></style:style>",
            number + 1,
            cols.count.min(16),
            odt_pt(u32::from(cols.gap_twips))
        ));
    }
    styles.push_str(&table_auto_styles);
    styles.push_str(&odt_list_styles_xml(&lists));
    styles.push_str("</office:automatic-styles>");
    let defaults = RichDefaults::of(doc);
    let font_decls = odt_font_face_decls(&text_styles.keys, &defaults);
    let styles = format!("{font_decls}{styles}");

    let tracked_changes_xml = notes_ctx.tracked_changes_xml();
    let content = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content ",
            "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
            "xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" ",
            "xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" ",
            "xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" ",
            "xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" ",
            "xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" ",
            "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" {}",
            "office:version=\"1.2\" title=\"{}\">{}<office:body><office:text>{}{}</office:text></office:body></office:document-content>"
        ),
        ODT_PICTURE_NAMESPACES,
        XmlSanitizer::escape(&doc.display_title()),
        styles,
        tracked_changes_xml,
        body
    );
    XmlSanitizer::validate_safe_xml(&content)?;
    let mut listing = media.listing();
    listing.insert(0, ("styles.xml".to_string(), "text/xml"));
    let manifest = OdfCodec::build_manifest_with_media(OdfCodec::MIMETYPE_ODT, &listing);
    let extra_sections: Vec<_> = extra_section_indices
        .iter()
        .map(|&sec_idx| page.effective_section(sec_idx))
        .collect();
    let (s0_paper, s0_margins, s0_binding, s0_border) = page.effective_section(0);
    let (layout, master) = odt_master_pages(
        OdtMasterInput {
            header: header_xml.as_deref(),
            footer: footer_xml.as_deref(),
            first_header: first_hdr_xml.as_deref(),
            first_footer: first_ftr_xml.as_deref(),
            even_header: even_hdr_xml.as_deref(),
            even_footer: even_ftr_xml.as_deref(),
            first_page_different: page.first_page_different,
            even_odd_different: page.even_odd_different,
            margins: s0_margins.as_ref(),
            paper: s0_paper.as_ref(),
            binding: s0_binding,
            columns: None,
            page_color: page.page_color,
            page_border: s0_border,
        },
        &extra_sections,
    );
    let styles_xml = odt_styles_xml(
        &font_decls,
        &run_styles,
        &layout,
        &master,
        &defaults,
        page.hyphenation,
    );
    XmlSanitizer::validate_safe_xml(&styles_xml)?;
    let mut entries = vec![
        (
            "mimetype".to_string(),
            OdfCodec::MIMETYPE_ODT.as_bytes().to_vec(),
        ),
        ("META-INF/manifest.xml".to_string(), manifest.into_bytes()),
        ("content.xml".to_string(), content.into_bytes()),
        ("styles.xml".to_string(), styles_xml.into_bytes()),
    ];
    entries.extend(media.into_entries());
    Ok(entries)
}
