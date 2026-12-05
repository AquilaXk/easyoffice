//! Table-of-contents blocks for the DOCX and ODT writers: the paragraph styles of the title and the
//! nine entry levels, and the container a run of consecutive TOC paragraphs sits in (DOCX
//! `w:sdt` with `docPartGallery` "Table of Contents", ODT `text:table-of-content`). The readers
//! recover the role from the style name alone, so a file from another word processor reads the same.

use crate::rich_document::{RichBlock, RichParagraph, RichToc, RichTocSource, MAX_TOC_LEVEL};

/// Indent added per entry level, in twips (about 0.4 cm).
const TOC_INDENT_TWIPS: u32 = 220;

const DOCX_TOC_OPEN: &str = "<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>";
const DOCX_TOC_CLOSE: &str = "</w:sdtContent></w:sdt>";
const ODT_TOC_CLOSE: &str = "</text:index-body></text:table-of-content>";
const DOCX_FIELD_END: &str = "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";

pub(crate) fn is_toc_block(block: &RichBlock) -> bool {
    matches!(block, RichBlock::Paragraph(p) if p.toc.is_some())
}

/// The `TOC \\o "1-N" \\h` field a word processor can update: it begins in the first entry paragraph and ends
/// in the last one, with the entries as its result.
fn docx_field_begin(shape: &TocShape) -> String {
    let levels = shape.levels;
    let no_pages = if shape.dots.is_none() { " \\n" } else { "" };
    let instruction = shape
        .source
        .instruction(shape.dots.is_none())
        .unwrap_or_else(|| format!(" TOC \\o \"1-{levels}\" \\h{no_pages} "));
    // The label and the kept switches are text of the file or of the page: the markup characters are escaped (a quote
    // is plain text here, as the reference writes it).
    let instruction = instruction
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\">{instruction}</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>"
    )
}

/// A paragraph inside the field of a block: an entry, or the letter line of an index.
fn entry_source(block: Option<&RichBlock>) -> Option<&RichTocSource> {
    match block {
        Some(RichBlock::Paragraph(p))
            if matches!(p.toc, Some(RichToc::Entry(_) | RichToc::Group)) =>
        {
            Some(p.block_source())
        }
        _ => None,
    }
}

fn is_entry(block: Option<&RichBlock>) -> bool {
    entry_source(block).is_some()
}

/// Whether `block` goes on the field that `blocks[index]` is in (two blocks of different sources are two fields).
fn continues_field(blocks: &[RichBlock], index: usize, other: Option<&RichBlock>) -> bool {
    entry_source(other).is_some() && entry_source(other) == entry_source(blocks.get(index))
}

/// Field markup to put before and after the runs of the paragraph at `index` (`(begin, end)`, both empty
/// unless it is the first or the last entry of a block), with optional shape caching.
pub(crate) fn docx_field_edges_cached(
    blocks: &[RichBlock],
    index: usize,
    cache: &mut Option<TocShape>,
) -> (String, &'static str) {
    if !is_entry(blocks.get(index)) {
        *cache = None;
        return (String::new(), "");
    }
    let first = index == 0 || !continues_field(blocks, index, blocks.get(index - 1));
    let last = !continues_field(blocks, index, blocks.get(index + 1));
    let begin = if first {
        let shape = cache.get_or_insert_with(|| shape_from(blocks, index));
        docx_field_begin(shape)
    } else {
        String::new()
    };
    if last {
        *cache = None;
        (begin, DOCX_FIELD_END)
    } else {
        (begin, "")
    }
}

/// Field markup to put before and after the runs of the paragraph at `index`.
#[expect(dead_code, reason = "stateless wrapper over docx_field_edges_cached")]
pub(crate) fn docx_field_edges(blocks: &[RichBlock], index: usize) -> (String, &'static str) {
    docx_field_edges_cached(blocks, index, &mut None)
}

/// What a table-of-contents block needs to say about itself: the deepest entry level (at least 1) and, when
/// its entries show page numbers, whether their tab is filled with dots.
pub(crate) struct TocShape {
    levels: u8,
    dots: Option<bool>,
    source: RichTocSource,
}

/// The source of the generated block that starts at `index`.
fn source_at(blocks: &[RichBlock], index: usize) -> RichTocSource {
    match blocks.get(index) {
        Some(RichBlock::Paragraph(p)) => p.block_source().clone(),
        _ => RichTocSource::Headings,
    }
}

/// The shape of the block whose paragraphs run on from `index`.
pub(crate) fn shape_from(blocks: &[RichBlock], index: usize) -> TocShape {
    let source = source_at(blocks, index);
    let mut shape = TocShape {
        levels: 1,
        dots: None,
        source: source.clone(),
    };
    let same_block = |b: &&RichBlock| {
        is_toc_block(b) && matches!(b, RichBlock::Paragraph(p) if *p.block_source() == source)
    };
    for block in blocks[index..].iter().take_while(same_block) {
        if let RichBlock::Paragraph(p) = block {
            if let Some(RichToc::Entry(level)) = p.toc {
                shape.levels = shape.levels.max(level);
                if p.toc_page.is_some() && shape.dots.is_none() {
                    shape.dots = Some(p.toc_dots);
                }
            }
        }
    }
    shape
}

/// Position of the right tab stop that holds the page numbers: the text width of an A4 page with the
/// default 2 cm margins (twips for DOCX, centimetres for ODT).
const DOCX_TAB_POS_TWIPS: u32 = 9026;
const ODT_TAB_POS_CM: &str = "17cm";

/// `w:tabs` of an entry that shows a page number (it goes between the numbering and the spacing of `w:pPr`).
pub(crate) fn docx_toc_tabs(p: &RichParagraph) -> String {
    match (p.toc, p.toc_page) {
        (Some(RichToc::Entry(_)), Some(_)) => format!(
            "<w:tabs><w:tab w:val=\"right\" w:leader=\"{}\" w:pos=\"{DOCX_TAB_POS_TWIPS}\"/></w:tabs>",
            if p.toc_dots { "dot" } else { "none" }
        ),
        (
            Some(RichToc::Entry(_)),
            None,
        ) if matches!(
            p.block_source(),
            RichTocSource::Index {
                right_align: true,
                ..
            }
        ) =>
        {
            format!(
                "<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{DOCX_TAB_POS_TWIPS}\"/></w:tabs>"
            )
        }
        _ => String::new(),
    }
}

/// The right tab and the page number after an entry's runs: a `PAGEREF` field (result: the number) when the
/// entry links to a `_Toc` bookmark, else the bare number.
pub(crate) fn docx_toc_page(p: &RichParagraph) -> String {
    let Some(page) = p.toc_page.filter(|_| p.toc.is_some()) else {
        return String::new();
    };
    let result = format!("<w:r><w:t>{page}</w:t></w:r>");
    let target = p
        .runs
        .iter()
        .find_map(|r| r.link.as_deref()?.strip_prefix('#'))
        .and_then(crate::rich_document::toc_bookmark_number);
    let page_xml = match target {
        Some(num) => format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> PAGEREF _Toc{num} \\h </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>{result}{DOCX_FIELD_END}"
        ),
        None => result,
    };
    format!("<w:r><w:tab/></w:r>{page_xml}")
}

/// The tab and page number of an ODT entry.
pub(crate) fn odt_toc_page(p: &RichParagraph) -> String {
    match p.toc_page.filter(|_| p.toc.is_some()) {
        Some(page) => format!("<text:tab/>{page}"),
        None => String::new(),
    }
}

/// The style of an ODT TOC paragraph: an entry with a page number and a blank tab fill has the `Plain` variant.
pub(crate) fn odt_toc_paragraph_style(role: RichToc, p: &RichParagraph) -> String {
    let name = odt_toc_style_name(role);
    if matches!(role, RichToc::Entry(_)) && p.toc_page.is_some() && !p.toc_dots {
        format!("{name}_20_Plain")
    } else {
        name
    }
}

/// `text:table-of-content` opening with the source an ODT editor rebuilds the block from: one entry
/// template per level (a link around the heading text).
fn odt_toc_open(shape: &TocShape) -> String {
    let levels = shape.levels;
    let page = match shape.dots {
        Some(dots) => format!(
            "<text:index-entry-tab-stop style:type=\"right\" style:leader-char=\"{}\"/><text:index-entry-page-number/>",
            if dots { "." } else { " " }
        ),
        None => String::new(),
    };
    let mut xml = format!(
        "<text:table-of-content text:name=\"Table of Contents1\"><text:table-of-content-source text:outline-level=\"{levels}\">"
    );
    for level in 1..=levels {
        xml.push_str(&format!(
            "<text:table-of-content-entry-template text:outline-level=\"{level}\" text:style-name=\"{}\"><text:index-entry-link-start/><text:index-entry-text/>{page}<text:index-entry-link-end/></text:table-of-content-entry-template>",
            odt_toc_style_name(RichToc::Entry(level))
        ));
    }
    xml.push_str("</text:table-of-content-source><text:index-body>");
    xml
}

/// The style id of a paragraph of a block: the `TOC` styles of the headings, `TableofFigures` for the captions and
/// the `Index` styles for an index.
pub(crate) fn docx_toc_style_id(role: RichToc, source: &RichTocSource) -> String {
    match (role, source) {
        (RichToc::Entry(_), RichTocSource::Captions { .. }) => "TableofFigures".to_string(),
        (RichToc::Entry(level), RichTocSource::Index { .. }) => format!("Index{level}"),
        (RichToc::Entry(_), RichTocSource::Bibliography { .. }) => "Bibliography".to_string(),
        (RichToc::Group, _) => "IndexHeading".to_string(),
        (RichToc::Title, _) => "TOCHeading".to_string(),
        (RichToc::Entry(level), RichTocSource::Headings) => format!("TOC{level}"),
    }
}

/// The names of the styles of a block in the reading direction (`style id`, `w:name`) that are not the `TOC` ones.
pub(crate) fn generated_role_from_name(name: &str, source: &RichTocSource) -> Option<RichToc> {
    let compact: String = name
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    match source {
        RichTocSource::Headings => None,
        RichTocSource::Captions { .. } => {
            (compact == "tableoffigures").then_some(RichToc::Entry(1))
        }
        RichTocSource::Bibliography { .. } => {
            (compact == "bibliography").then_some(RichToc::Entry(1))
        }
        RichTocSource::Index { .. } => {
            let rest = compact.strip_prefix("index")?;
            if rest == "heading" {
                return Some(RichToc::Group);
            }
            rest.parse::<u8>()
                .ok()
                .filter(|n| (1..=MAX_TOC_LEVEL).contains(n))
                .map(RichToc::Entry)
        }
    }
}

pub(crate) fn odt_toc_style_name(role: RichToc) -> String {
    match role {
        RichToc::Title | RichToc::Group => "Contents_20_Heading".to_string(),
        RichToc::Entry(level) => format!("Contents_20_{level}"),
    }
}

fn entry_levels() -> impl Iterator<Item = u8> {
    1..=MAX_TOC_LEVEL
}

/// `w:style` elements of the TOC paragraph styles.
pub(crate) fn docx_toc_styles_xml() -> String {
    let mut xml = String::from(
        "<w:style w:type=\"paragraph\" w:styleId=\"TOCHeading\"><w:name w:val=\"TOC Heading\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"120\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val=\"32\"/><w:szCs w:val=\"32\"/></w:rPr></w:style>",
    );
    for level in entry_levels() {
        xml.push_str(&format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"TOC{level}\"><w:name w:val=\"toc {level}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"60\"/><w:ind w:left=\"{}\"/></w:pPr></w:style>",
            u32::from(level - 1) * TOC_INDENT_TWIPS
        ));
    }
    xml.push_str("<w:style w:type=\"paragraph\" w:styleId=\"TableofFigures\"><w:name w:val=\"table of figures\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:style>");
    // The entries of a bibliography hang: the first line at the margin, the rest indented.
    xml.push_str("<w:style w:type=\"paragraph\" w:styleId=\"Bibliography\"><w:name w:val=\"Bibliography\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"120\"/><w:ind w:left=\"480\" w:hanging=\"480\"/></w:pPr></w:style>");
    xml.push_str("<w:style w:type=\"paragraph\" w:styleId=\"IndexHeading\"><w:name w:val=\"index heading\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"120\" w:after=\"60\"/></w:pPr><w:rPr><w:b/><w:bCs/></w:rPr></w:style>");
    for level in entry_levels() {
        xml.push_str(&format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"Index{level}\"><w:name w:val=\"index {level}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"0\"/><w:ind w:left=\"{}\"/></w:pPr></w:style>",
            u32::from(level - 1) * TOC_INDENT_TWIPS
        ));
    }
    xml
}

/// Named `style:style` elements of the TOC paragraph styles (ODT automatic styles).
pub(crate) fn odt_toc_styles_xml() -> String {
    let mut xml = format!(
        "<style:style style:name=\"{}\" style:family=\"paragraph\"><style:text-properties fo:font-size=\"16pt\" fo:font-weight=\"bold\"/></style:style>",
        odt_toc_style_name(RichToc::Title)
    );
    for level in entry_levels() {
        let indent = u32::from(level - 1) * TOC_INDENT_TWIPS / 20;
        for (suffix, leader) in [
            ("", "style:leader-style=\"dotted\" style:leader-text=\".\""),
            ("_20_Plain", "style:leader-style=\"none\""),
        ] {
            xml.push_str(&format!(
                "<style:style style:name=\"{}{suffix}\" style:family=\"paragraph\"><style:paragraph-properties fo:margin-left=\"{indent}pt\"><style:tab-stops><style:tab-stop style:position=\"{ODT_TAB_POS_CM}\" style:type=\"right\" {leader}/></style:tab-stops></style:paragraph-properties></style:style>",
                odt_toc_style_name(RichToc::Entry(level))
            ));
        }
    }
    xml
}

/// Opens and closes the TOC container as consecutive TOC paragraphs start and stop.
pub(crate) struct TocScope {
    open: bool,
    open_xml: fn(&TocShape) -> String,
    close_xml: &'static str,
    /// The DOCX container is the "Table of Contents" part: the lists of captions and the index are fields of their own.
    headings_only: bool,
}

impl TocScope {
    pub(crate) fn docx() -> Self {
        Self::new(|_| DOCX_TOC_OPEN.to_string(), DOCX_TOC_CLOSE, true)
    }

    pub(crate) fn odt() -> Self {
        Self::new(odt_toc_open, ODT_TOC_CLOSE, false)
    }

    fn new(
        open_xml: fn(&TocShape) -> String,
        close_xml: &'static str,
        headings_only: bool,
    ) -> Self {
        Self {
            open: false,
            open_xml,
            close_xml,
            headings_only,
        }
    }

    /// Call before each block (`index` into `blocks`), and once after the last block with `index` past the end.
    pub(crate) fn enter(&mut self, out: &mut String, blocks: &[RichBlock], index: usize) {
        let in_toc = blocks.get(index).is_some_and(is_toc_block)
            && (!self.headings_only || source_at(blocks, index) == RichTocSource::Headings);
        if in_toc == self.open {
            return;
        }
        if in_toc {
            out.push_str(&(self.open_xml)(&shape_from(blocks, index)));
        } else {
            out.push_str(self.close_xml);
        }
        self.open = in_toc;
    }
}
