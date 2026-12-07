use super::{
    defaults, frame::*, generated, notes::*, styles::*, word, word_blocks, DocxWalker,
    DRAWING_ELEMENT, UNSUPPORTED_OBJECT_NOTE,
};
use crate::office_codecs::{checked_part, checked_zip_xml_entries};
use crate::rich_document::{toc_bookmark_number, RichLineSpacing, MAX_PARA_SPACING_TWIPS};
use crate::rich_notes::RichNoteKind;
use crate::rich_read_images::{DocxMedia, DocxRelationships};
use crate::rich_read_numbering::{read_numbering, Numbering};
use crate::rich_read_page_setup::{binding_of, fitting_setup};
use crate::xml_stream::{attr, Attrs, XmlEvent, XmlReader};
use crate::{
    EasyOfficeError, RichDocument, RichRun, XmlSanitizer, ZipArchiveCodec, ZipSecurityPolicy,
};

/// `w:spacing/@w:line` of single line spacing (240ths of a line).
const DOCX_SINGLE_LINE_240THS: i64 = 240;

/// The in-document link (`#_Toc12`) to a table-of-contents bookmark name.
pub(super) fn toc_bookmark_link(name: &str) -> Option<String> {
    toc_bookmark_number(name).map(|_| format!("#{name}"))
}

/// `w:spacing/@w:line` by `w:lineRule`: `auto` is a multiple in 240ths of a line, `atLeast` and
/// `exact` are twips. Values past the model's bounds are dropped (multiple) or clamped (twips).
pub(super) fn docx_line_spacing(rule: Option<&str>, line: i64) -> Option<RichLineSpacing> {
    match rule {
        None | Some("auto") => line
            .checked_mul(100)
            .and_then(|v| v.checked_add(DOCX_SINGLE_LINE_240THS / 2))
            .and_then(|v| RichLineSpacing::multiple(v / DOCX_SINGLE_LINE_240THS)),
        Some("atLeast") => RichLineSpacing::from_twips(RichLineSpacing::AtLeast, line),
        Some("exact") => RichLineSpacing::from_twips(RichLineSpacing::Exact, line),
        Some(_) => None,
    }
}

/// `w:spacing` (auto, exact, or atLeast line spacing) and `w:ind` of a paragraph.
pub(super) fn apply_para_layout(top: &mut ParaState, name: &str, attrs: &Attrs<'_>) {
    let number = |key: &str| attr(attrs, key).and_then(|v| v.trim().parse::<i64>().ok());
    match name {
        "w:spacing" => {
            if let Some(before) = number("w:before").filter(|v| *v >= 0) {
                top.space_before = u32::try_from(before)
                    .ok()
                    .map(|v| v.min(MAX_PARA_SPACING_TWIPS));
            }
            if let Some(after) = number("w:after").filter(|v| *v >= 0) {
                top.space_after = u32::try_from(after)
                    .ok()
                    .map(|v| v.min(MAX_PARA_SPACING_TWIPS));
            }
            top.line_spacing = number("w:line")
                .filter(|l| *l > 0)
                .and_then(|l| docx_line_spacing(attr(attrs, "w:lineRule").as_deref(), l));
        }
        "w:ind" => {
            top.left_indent = number("w:left")
                .or_else(|| number("w:start"))
                .and_then(|v| u32::try_from(v).ok());
            top.right_indent = number("w:right")
                .or_else(|| number("w:end"))
                .and_then(|v| u32::try_from(v).ok());
            top.first_line = number("w:firstLine")
                .or_else(|| number("w:hanging").map(|h| -h))
                .and_then(|v| i32::try_from(v).ok());
        }
        _ => {}
    }
}

/// Whether a run is a reason to keep its paragraph: text, a field, a note reference, a comment, a revision, or one end of a
/// bookmark (a paragraph dropped with the end of a bookmark would leave the start without its end).
pub(super) fn run_keeps_paragraph(r: &RichRun) -> bool {
    r.field.is_some()
        || r.field_code.is_some()
        || r.math.is_some()
        || r.form_control.is_some()
        || r.note_ref.is_some()
        || r.comment_id.is_some()
        || r.revision.is_some()
        || r.bookmark_start.is_some()
        || r.bookmark_end.is_some()
        || !r.text.trim().is_empty()
}

/// Runs the events of one WordprocessingML part (the body or a header/footer) through `walker`.
pub(super) fn walk_part(
    xml: &str,
    walker: &mut DocxWalker,
    resolver: &Resolver<'_>,
    media: &DocxMedia<'_>,
) -> Result<(), EasyOfficeError> {
    let mut reader = XmlReader::new(xml);
    while let Some(event) = reader.next_event()? {
        match event {
            XmlEvent::Start { name, .. }
                if (name == DRAWING_ELEMENT || name == "w:pict") && !walker.frame_mode =>
            {
                let object = reader.collect_subtree(event)?;
                if word_blocks::has_text_box(&object) {
                    walker.on_text_box(&object, resolver)?;
                } else if name == DRAWING_ELEMENT {
                    if let Some((rel_id, w, h, alt)) =
                        crate::rich_doc_chart::drawing_chart_ref(&object)
                    {
                        walker.on_chart(&rel_id, w, h, alt, media)?;
                    } else {
                        walker.on_drawing(&object, media)?;
                    }
                } else {
                    walker.warn_once(UNSUPPORTED_OBJECT_NOTE.to_string());
                }
            }
            XmlEvent::Start { name, .. }
                if (name == "m:oMath" || name == "m:oMathPara") && !walker.frame_mode =>
            {
                let math = reader.collect_subtree(event)?;
                walker.on_math(&math)?;
            }
            XmlEvent::Start { name, .. } if name == "w:ffData" && !walker.frame_mode => {
                let evs = reader.collect_subtree(event)?;
                walker.on_form_data(&evs);
            }
            XmlEvent::Start { name, ref attrs } => {
                if walker.on_start(name, attrs)? {
                    reader.skip_subtree()?;
                }
            }
            XmlEvent::Text(text) => walker.on_text(&text)?,
            XmlEvent::End(name) => walker.on_end(name, resolver)?,
        }
    }
    Ok(())
}

/// Decodes `word/document.xml` (plus styles and numbering) of a DOCX package.
pub(crate) fn read_docx(bytes: &[u8]) -> Result<(RichDocument, Vec<String>), EasyOfficeError> {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())?;
    let parts = checked_zip_xml_entries(&entries)?;
    let doc_xml = checked_part(&parts, "word/document.xml").ok_or_else(|| {
        EasyOfficeError::CorruptedContainer(
            "DOCX 필수 엔트리 'word/document.xml'이 누락되었습니다.".to_string(),
        )
    })?;
    let (styles, style_notes) = match checked_part(&parts, "word/styles.xml") {
        Some(xml) => read_styles_with_notes(xml)?,
        None => Default::default(),
    };
    let numbering = match checked_part(&parts, "word/numbering.xml") {
        Some(xml) => read_numbering(xml)?,
        None => Numbering::default(),
    };
    let title = checked_part(&parts, "docProps/core.xml")
        .and_then(|xml| {
            crate::rtf_xml_helpers::extract_tag_bodies(xml, "dc:title")
                .into_iter()
                .next()
                .map(XmlSanitizer::unescape)
        })
        .unwrap_or_default();

    let resolver = Resolver {
        styles: &styles,
        numbering: &numbering,
    };
    let docx_rels = DocxRelationships::load(&entries)?;
    let media = docx_rels.media;
    let mut walker = DocxWalker {
        links: docx_rels.links,
        ..DocxWalker::default()
    };
    walk_part(doc_xml, &mut walker, &resolver, &media)?;
    let mut notes = Vec::new();
    read_docx_notes(
        checked_part(&parts, "word/footnotes.xml"),
        RichNoteKind::Footnote,
        &mut notes,
        &mut walker.text_budget,
    )?;
    read_docx_notes(
        checked_part(&parts, "word/endnotes.xml"),
        RichNoteKind::Endnote,
        &mut notes,
        &mut walker.text_budget,
    )?;
    let comments = read_docx_comments(
        checked_part(&parts, "word/comments.xml"),
        &mut walker.text_budget,
    )?;
    let settings = read_word_settings(checked_part(&parts, "word/settings.xml"))?;
    let protection = settings.protection.clone();
    let theme_xml = checked_part(&parts, "word/theme/theme1.xml");
    let theme = match theme_xml {
        Some(xml) => defaults::ThemeFonts::read(xml)?,
        None => defaults::ThemeFonts::default(),
    };
    let doc_theme = match theme_xml {
        Some(xml) => crate::rich_doc_design::read_docx_theme(xml)?,
        None => None,
    };
    let defaults = defaults::read_doc_defaults(
        checked_part(&parts, "word/styles.xml"),
        &theme,
        settings.default_tab_stop,
    )?;
    let (mut page_frame, frame_warnings) = read_page_frame_with_targets(
        &docx_rels.frame_targets,
        &parts,
        &resolver,
        &media,
        &walker.frame_refs,
        walker.title_pg,
        &settings,
    )?;
    let binding = binding_of(
        walker.first_gutter,
        settings.mirror_margins,
        settings.gutter_at_top,
        settings.book_fold,
    );
    (page_frame.margins, page_frame.paper) =
        fitting_setup(walker.first_margins, walker.first_paper, binding);
    if page_frame.margins.is_some() {
        page_frame.binding = binding;
    }
    page_frame.line_numbers = walker.line_numbers;
    let look = walker
        .page_look
        .finish_look(&mut page_frame, settings.display_background);
    let section_borders = walker.page_look.take_section_borders();
    let section_count = walker.section_raw_setups.len().max(section_borders.len());
    if section_count > 1 {
        let mut setups = Vec::with_capacity(section_count);
        for idx in 0..section_count {
            let (raw_m, raw_p, raw_g) = walker
                .section_raw_setups
                .get(idx)
                .copied()
                .unwrap_or((None, None, 0));
            let b = binding_of(
                raw_g,
                settings.mirror_margins,
                settings.gutter_at_top,
                settings.book_fold,
            );
            let (m, p) = fitting_setup(raw_m, raw_p, b);
            let border = section_borders.get(idx).cloned().flatten();
            setups.push(crate::RichSectionSetup {
                paper: p,
                margins: m,
                binding: m.map(|_| b),
                page_border: Some(border),
            });
        }
        let s0 = &setups[0];
        let differs = setups.iter().skip(1).any(|s| {
            s.paper != s0.paper
                || s.margins != s0.margins
                || s.binding != s0.binding
                || s.page_border != s0.page_border
        });
        if differs {
            page_frame.paper = s0.paper;
            page_frame.margins = s0.margins;
            page_frame.binding = s0.binding.unwrap_or_default();
            page_frame.page_border = s0.page_border.clone().flatten();
            page_frame.section_setups = setups;
        }
    }
    walker.apply_section_breaks();
    let properties = word::read_properties(checked_part(&parts, "docProps/core.xml"));
    let mut warnings = walker.warnings;
    warnings.extend(look);
    warnings.extend(word_blocks::style_warnings(style_notes, &styles));
    for note in frame_warnings {
        if !warnings.contains(&note) {
            warnings.push(note);
        }
    }
    generated::push_drop_warnings(walker.dropped_merges, &walker.generated, &mut warnings);
    let (bibliography, bibliography_warning) =
        crate::rich_bibliography::read_docx_bibliography(&parts);
    warnings.extend(bibliography_warning);
    Ok((
        RichDocument {
            title,
            blocks: walker.blocks,
            official_agency: None,
            page_frame,
            notes,
            comments,
            track_changes: settings.track_revisions,
            defaults: Some(defaults),
            properties,
            styles: word_blocks::custom_styles(&styles),
            bibliography,
            theme: doc_theme.map(Box::new),
            protection: protection.map(Box::new),
        },
        warnings,
    ))
}
