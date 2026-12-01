//! Shared ECMA-376 package parts: core properties, DrawingML theme, and table scaffolding.

use crate::rich_word_features::MAX_PROPERTY_BYTES;
use crate::xml_stream::{XmlEvent, XmlReader};
use crate::{CoreProperties, XmlSanitizer};

/// Content type of the OPC core-properties part.
pub(crate) const CORE_PROPERTIES_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-package.core-properties+xml";
/// Relationship type from the package root to the core-properties part.
pub(crate) const CORE_PROPERTIES_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
/// `[Content_Types].xml` override for `docProps/core.xml`.
pub(crate) const CORE_PROPERTIES_OVERRIDE_XML: &str = "<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>";
/// `_rels/.rels` relationship entry for `docProps/core.xml`.
pub(crate) const CORE_PROPERTIES_REL_XML: &str = "<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>";

/// Maximum XML events scanned in `docProps/core.xml` or ODF `meta.xml` before failing closed.
const MAX_META_XML_EVENTS: usize = 4_096;
/// Maximum `<meta:keyword>` entries joined from an ODF `meta.xml` file.
const MAX_ODF_KEYWORDS: usize = 64;

/// Text area width (twips) of an A4 page with 1-inch side margins.
const DOCX_TEXT_WIDTH_TWIPS: usize = 9026;

/// `docProps/core.xml` carrying the document title (ECMA-376 Part 2 §11).
pub(crate) fn core_properties_xml(title: &str) -> String {
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
            "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" ",
            "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" ",
            "xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
            "<dc:title>{}</dc:title><dc:creator>EasyOffice</dc:creator>",
            "</cp:coreProperties>"
        ),
        XmlSanitizer::escape(title)
    )
}

/// Shared ECMA-376 Part 2 §11 `docProps/core.xml` writer for DOCX, XLSX, and PPTX (`PD-417`).
pub(crate) fn properties_core_xml(props: &CoreProperties, fallback_title: &str) -> String {
    let properties = props.bounded();
    let title = if properties.title.is_empty() {
        fallback_title
    } else {
        properties.title.as_str()
    };
    let optional = |tag: &str, value: &str| {
        if value.is_empty() {
            String::new()
        } else {
            format!("<{tag}>{}</{tag}>", XmlSanitizer::escape(value))
        }
    };
    let title_xml = if title.is_empty() {
        String::new()
    } else {
        format!("<dc:title>{}</dc:title>", XmlSanitizer::escape(title))
    };
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
            "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" ",
            "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" ",
            "xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
            "{}{}{}{}{}",
            "</cp:coreProperties>"
        ),
        title_xml,
        optional("dc:subject", &properties.subject),
        optional("dc:creator", &properties.author),
        optional("cp:keywords", &properties.keywords),
        optional("dc:description", &properties.comments),
    )
}

/// `docProps/core.xml` of a document: the title (the property the user wrote, else the document's), the author (a file with
/// none has no creator element), the subject, the keywords and the comments.
pub(crate) fn document_properties_xml(doc: &crate::RichDocument) -> String {
    properties_core_xml(&doc.properties, &doc.display_title())
}

/// Appends `text` into `target` up to `max_bytes` total UTF-8 bytes without allocating past the cap.
fn push_bounded_utf8(target: &mut String, text: &str, max_bytes: usize) {
    let rem = max_bytes.saturating_sub(target.len());
    if rem == 0 {
        return;
    }
    if text.len() <= rem {
        target.push_str(text);
        return;
    }
    let mut end = rem;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    target.push_str(&text[..end]);
}

/// Shared OOXML `docProps/core.xml` reader (ECMA-376 Part 2 §11, Fail-Closed event cap & property bounds).
pub(crate) fn read_core_properties(core: Option<&str>, include_title: bool) -> CoreProperties {
    let Some(xml) = core else {
        return CoreProperties::default();
    };
    let mut reader = XmlReader::with_budget(xml, MAX_META_XML_EVENTS);
    let mut out = CoreProperties::default();
    let mut active: Option<u8> = None;
    let mut depth = 0usize;
    loop {
        let ev = match reader.next_event() {
            Ok(Some(ev)) => ev,
            Ok(None) => break,
            Err(_) => return CoreProperties::default(),
        };
        match ev {
            XmlEvent::Start { name, .. } => {
                depth += 1;
                if depth == 2 && active.is_none() {
                    active = match name {
                        "dc:title" if include_title && out.title.is_empty() => Some(0),
                        "dc:creator" if out.author.is_empty() => Some(1),
                        "dc:subject" if out.subject.is_empty() => Some(2),
                        "cp:keywords" if out.keywords.is_empty() => Some(3),
                        "dc:description" if out.comments.is_empty() => Some(4),
                        _ => None,
                    };
                }
            }
            XmlEvent::Text(text) => {
                if let Some(slot) = active {
                    let target = match slot {
                        0 => &mut out.title,
                        1 => &mut out.author,
                        2 => &mut out.subject,
                        3 => &mut out.keywords,
                        _ => &mut out.comments,
                    };
                    push_bounded_utf8(target, &text, MAX_PROPERTY_BYTES * 2);
                }
            }
            XmlEvent::End(_) => {
                if depth == 2 {
                    active = None;
                }
                depth = depth.saturating_sub(1);
            }
        }
    }
    out.bounded()
}

/// Shared OASIS ODF 1.3 §4.3.2 `meta.xml` writer for ODS, ODP, and ODT (`PD-417`).
pub(crate) fn odf_meta_xml(props: &CoreProperties, fallback_title: &str) -> String {
    let properties = props.bounded();
    let title = if properties.title.is_empty() {
        fallback_title
    } else {
        properties.title.as_str()
    };
    let mut body = String::with_capacity(256);
    if !title.is_empty() {
        body.push_str("<dc:title>");
        body.push_str(&XmlSanitizer::escape(title));
        body.push_str("</dc:title>");
    }
    if !properties.subject.is_empty() {
        body.push_str("<dc:subject>");
        body.push_str(&XmlSanitizer::escape(&properties.subject));
        body.push_str("</dc:subject>");
    }
    if !properties.author.is_empty() {
        body.push_str("<dc:creator>");
        body.push_str(&XmlSanitizer::escape(&properties.author));
        body.push_str("</dc:creator>");
    }
    if !properties.keywords.is_empty() {
        body.push_str("<meta:keyword>");
        body.push_str(&XmlSanitizer::escape(&properties.keywords));
        body.push_str("</meta:keyword>");
    }
    if !properties.comments.is_empty() {
        body.push_str("<dc:description>");
        body.push_str(&XmlSanitizer::escape(&properties.comments));
        body.push_str("</dc:description>");
    }
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
            "<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
            "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" ",
            "xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" office:version=\"1.2\">",
            "<office:meta>{}</office:meta></office:document-meta>"
        ),
        body
    )
}

/// Shared OASIS ODF 1.3 §4.3.2 `meta.xml` reader (Fail-Closed event cap & property bounds).
pub(crate) fn read_odf_meta_properties(meta: Option<&str>, include_title: bool) -> CoreProperties {
    let Some(xml) = meta else {
        return CoreProperties::default();
    };
    let mut reader = XmlReader::with_budget(xml, MAX_META_XML_EVENTS);
    let mut out = CoreProperties::default();
    let mut initial_creator = String::new();
    let mut keywords: Vec<String> = Vec::new();
    let mut current_kw = String::new();
    let mut in_meta = false;
    let mut active: Option<u8> = None;
    let mut depth = 0usize;
    loop {
        let ev = match reader.next_event() {
            Ok(Some(ev)) => ev,
            Ok(None) => break,
            Err(_) => return CoreProperties::default(),
        };
        match ev {
            XmlEvent::Start { name, .. } => {
                depth += 1;
                if depth == 2 && name == "office:meta" {
                    in_meta = true;
                } else if in_meta && depth == 3 && active.is_none() {
                    active = match name {
                        "dc:title" if include_title && out.title.is_empty() => Some(0),
                        "dc:creator" if out.author.is_empty() => Some(1),
                        "meta:initial-creator" if initial_creator.is_empty() => Some(5),
                        "dc:subject" if out.subject.is_empty() => Some(2),
                        "meta:keyword" if keywords.len() < MAX_ODF_KEYWORDS => {
                            current_kw.clear();
                            Some(3)
                        }
                        "dc:description" if out.comments.is_empty() => Some(4),
                        _ => None,
                    };
                }
            }
            XmlEvent::Text(text) => {
                if let Some(slot) = active {
                    let target = match slot {
                        0 => &mut out.title,
                        1 => &mut out.author,
                        2 => &mut out.subject,
                        3 => &mut current_kw,
                        4 => &mut out.comments,
                        _ => &mut initial_creator,
                    };
                    push_bounded_utf8(target, &text, MAX_PROPERTY_BYTES * 2);
                }
            }
            XmlEvent::End(name) => {
                if depth == 3 {
                    if active == Some(3) && !current_kw.trim().is_empty() {
                        keywords.push(current_kw.trim().to_string());
                        current_kw.clear();
                    }
                    active = None;
                } else if depth == 2 && name == "office:meta" {
                    in_meta = false;
                }
                depth = depth.saturating_sub(1);
            }
        }
    }
    if out.author.is_empty() && !initial_creator.is_empty() {
        out.author = initial_creator;
    }
    if !keywords.is_empty() {
        out.keywords = keywords.join(", ");
    }
    out.bounded()
}

/// Writes `w:tblPr` and `w:tblGrid`, which must precede the first `w:tr` (ECMA-376 §17.4.38).
pub(crate) fn push_docx_table_properties(out: &mut String, rows: &[Vec<String>]) {
    push_docx_table_properties_with_widths_for_page(out, rows, None, DOCX_TEXT_WIDTH_TWIPS);
}

/// Writes `w:tblPr` (with fixed table layout when explicit column widths are provided) and
/// `w:tblGrid` distributed over `page_text_width_twips`.
pub(crate) fn push_docx_table_properties_with_widths_for_page(
    out: &mut String,
    rows: &[Vec<String>],
    col_widths_twips: Option<&[u32]>,
    page_text_width_twips: usize,
) {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let custom = col_widths_twips.filter(|w| w.len() == cols);
    out.push_str("<w:tblPr>");
    if let Some(widths) = custom {
        let sum: u64 = widths.iter().map(|&w| u64::from(w)).sum();
        out.push_str(&format!("<w:tblW w:w=\"{sum}\" w:type=\"dxa\"/>"));
    } else {
        out.push_str("<w:tblW w:w=\"0\" w:type=\"auto\"/>");
    }
    out.push_str(concat!(
        "<w:tblBorders>",
        "<w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>",
        "<w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>",
        "<w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>",
        "<w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>",
        "<w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>",
        "<w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>",
        "</w:tblBorders>",
    ));
    if custom.is_some() {
        out.push_str("<w:tblLayout w:type=\"fixed\"/>");
    }
    out.push_str(concat!(
        "<w:tblLook w:val=\"04A0\" w:firstRow=\"1\" w:lastRow=\"0\" ",
        "w:firstColumn=\"1\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr>"
    ));
    out.push_str("<w:tblGrid>");
    if let Some(widths) = custom {
        for &w in widths {
            out.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
        }
    } else {
        let width = (page_text_width_twips.max(1) / cols).max(1);
        for _ in 0..cols {
            out.push_str(&format!("<w:gridCol w:w=\"{width}\"/>"));
        }
    }
    out.push_str("</w:tblGrid>");
}

/// `p:clrMap` mapping the theme's color slots (required on slide and notes masters).
pub(crate) const PML_CLR_MAP: &str = concat!(
    "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" ",
    "accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>"
);

/// Empty group-shape header every `p:spTree` must start with.
pub(crate) const PML_SP_TREE_HEADER: &str = concat!(
    "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
    "<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>",
    "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>"
);

fn solid_fill_style(scheme: &str) -> String {
    format!("<a:solidFill><a:schemeClr val=\"{scheme}\"/></a:solidFill>")
}

/// Minimal complete DrawingML theme (`a:theme`) with color, font, and format schemes.
pub(crate) fn drawingml_theme_xml(name: &str) -> String {
    let mut xml = String::with_capacity(4096);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>");
    xml.push_str(&format!(
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"{}\"><a:themeElements>",
        XmlSanitizer::escape(name)
    ));
    xml.push_str(concat!(
        "<a:clrScheme name=\"EasyOffice\">",
        "<a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1>",
        "<a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1>",
        "<a:dk2><a:srgbClr val=\"1C1F2E\"/></a:dk2>",
        "<a:lt2><a:srgbClr val=\"EEF0F6\"/></a:lt2>",
        "<a:accent1><a:srgbClr val=\"4F5BD5\"/></a:accent1>",
        "<a:accent2><a:srgbClr val=\"7A5AF8\"/></a:accent2>",
        "<a:accent3><a:srgbClr val=\"2E9E6B\"/></a:accent3>",
        "<a:accent4><a:srgbClr val=\"D98E04\"/></a:accent4>",
        "<a:accent5><a:srgbClr val=\"C2410C\"/></a:accent5>",
        "<a:accent6><a:srgbClr val=\"0E7490\"/></a:accent6>",
        "<a:hlink><a:srgbClr val=\"2563EB\"/></a:hlink>",
        "<a:folHlink><a:srgbClr val=\"7C3AED\"/></a:folHlink>",
        "</a:clrScheme>",
        "<a:fontScheme name=\"EasyOffice\">",
        "<a:majorFont><a:latin typeface=\"맑은 고딕\"/><a:ea typeface=\"맑은 고딕\"/><a:cs typeface=\"\"/>",
        "<a:font script=\"Hang\" typeface=\"맑은 고딕\"/></a:majorFont>",
        "<a:minorFont><a:latin typeface=\"맑은 고딕\"/><a:ea typeface=\"맑은 고딕\"/><a:cs typeface=\"\"/>",
        "<a:font script=\"Hang\" typeface=\"맑은 고딕\"/></a:minorFont>",
        "</a:fontScheme>",
        "<a:fmtScheme name=\"EasyOffice\"><a:fillStyleLst>"
    ));
    let fill = solid_fill_style("phClr");
    for _ in 0..3 {
        xml.push_str(&fill);
    }
    xml.push_str("</a:fillStyleLst><a:lnStyleLst>");
    for w in [6350, 12700, 19050] {
        xml.push_str(&format!(
            "<a:ln w=\"{w}\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\">{fill}<a:prstDash val=\"solid\"/><a:miter lim=\"800000\"/></a:ln>"
        ));
    }
    xml.push_str("</a:lnStyleLst><a:effectStyleLst>");
    for _ in 0..3 {
        xml.push_str("<a:effectStyle><a:effectLst/></a:effectStyle>");
    }
    xml.push_str("</a:effectStyleLst><a:bgFillStyleLst>");
    for _ in 0..3 {
        xml.push_str(&fill);
    }
    xml.push_str("</a:bgFillStyleLst></a:fmtScheme></a:themeElements>");
    xml.push_str("<a:objectDefaults/><a:extraClrSchemeLst/></a:theme>");
    xml
}
