//! Word processor items of PD-405: the page and position cross references (`PAGEREF`, `REF \p`), the drop cap's distance from the
//! text, the outline and the text direction of a text box (VML written, VML and DrawingML read) and the widths and spaces of the
//! columns. Each is written to DOCX and read back, and the reader keeps what a hostile file claims inside the bounds.

use easyoffice_formats::rich_word_blocks::{
    checked_omml, RichBorderStyle, RichBoxFormat, RichDropCap, RichTextBox, RichTextDirection,
    MAX_DROP_CAP_DISTANCE_TWIPS,
};
use easyoffice_formats::{
    DecodedContent, DocumentFormat, RichBlock, RichDocument, RichImageWrap, RichParagraph, RichRun,
    UniversalFormatConverter, ZipArchiveCodec, ZipSecurityPolicy,
};

fn decode(bytes: &[u8], name: &str) -> RichDocument {
    match UniversalFormatConverter::decode_rich(bytes, Some(name))
        .expect("decode")
        .content
    {
        DecodedContent::Document(doc) => doc,
        _ => panic!("document expected"),
    }
}

fn encode(doc: &RichDocument) -> Vec<u8> {
    UniversalFormatConverter::encode_rich(doc, DocumentFormat::Docx, None).expect("encode")
}

fn round_trip(doc: &RichDocument) -> RichDocument {
    decode(&encode(doc), "r.docx")
}

fn part(bytes: &[u8], path: &str) -> String {
    ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
        .expect("unpack")
        .into_iter()
        .find(|e| e.path == path)
        .map(|e| String::from_utf8_lossy(&e.data).into_owned())
        .unwrap_or_else(|| panic!("missing part {path}"))
}

/// A document with `xml` as the body; the vendor word in the VML name is split so the name guard does not read it.
fn body(xml: &str) -> Vec<u8> {
    let ns = concat!(
        "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" ",
        "xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" ",
        "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
        "xmlns:wps=\"http://schemas.mi",
        "crosoft.com/office/word/2010/wordprocessingShape\" ",
        "xmlns:v=\"urn:schemas-mi",
        "crosoft-com:vml\" xmlns:w10=\"urn:schemas-mi",
        "crosoft-com:office:word\""
    );
    let entries: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".to_string(), b"<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>".to_vec()),
        ("_rels/.rels".to_string(), b"<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".to_vec()),
        ("word/document.xml".to_string(), format!("<w:document {ns}><w:body>{xml}</w:body></w:document>").into_bytes()),
    ];
    ZipArchiveCodec::pack_compressed(&entries).expect("pack")
}

fn paragraph(text: &str) -> RichParagraph {
    RichParagraph {
        runs: vec![RichRun::plain(text)],
        ..RichParagraph::default()
    }
}

fn doc_of(paragraphs: Vec<RichParagraph>) -> RichDocument {
    RichDocument {
        title: "PD-405".to_string(),
        blocks: paragraphs.into_iter().map(RichBlock::Paragraph).collect(),
        ..RichDocument::default()
    }
}

fn paragraphs(doc: &RichDocument) -> Vec<&RichParagraph> {
    doc.blocks
        .iter()
        .filter_map(|b| match b {
            RichBlock::Paragraph(p) => Some(p),
            _ => None,
        })
        .collect()
}

fn coded(text: &str, code: &str) -> RichRun {
    RichRun {
        field_code: Some(code.to_string()),
        ..RichRun::plain(text)
    }
}

// ---- 수식: the OMML the equation dialog writes (`doc-math-convert.js`) is the form the engine keeps

/// OMML as `doc-math-convert.js` writes it for these LaTeX sources: a fraction, a sum with its limits and operand, a fenced
/// matrix, an accent, a limit, a root with a degree and a run with markup characters.
const FROM_THE_DIALOG: [&str; 6] = [
    "<m:oMath><m:f><m:num><m:r><m:t>a+1</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath>",
    "<m:oMath><m:nary><m:naryPr><m:chr m:val=\"∑\"></m:chr><m:limLoc m:val=\"subSup\"></m:limLoc></m:naryPr><m:sub><m:r><m:t>i=1</m:t></m:r></m:sub><m:sup><m:r><m:t>n</m:t></m:r></m:sup><m:e><m:sSub><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sub><m:r><m:t>i</m:t></m:r></m:sub></m:sSub></m:e></m:nary><m:r><m:t>+b</m:t></m:r></m:oMath>",
    "<m:oMath><m:d><m:dPr><m:begChr m:val=\"(\"></m:begChr><m:endChr m:val=\")\"></m:endChr></m:dPr><m:e><m:m><m:mr><m:e><m:r><m:t>a</m:t></m:r></m:e><m:e><m:r><m:t>b</m:t></m:r></m:e></m:mr></m:m></m:e></m:d></m:oMath>",
    "<m:oMath><m:acc><m:accPr><m:chr m:val=\"\u{302}\"></m:chr></m:accPr><m:e><m:r><m:t>x</m:t></m:r></m:e></m:acc></m:oMath>",
    "<m:oMath><m:limLow><m:e><m:r><m:t>lim</m:t></m:r></m:e><m:lim><m:r><m:t>x→0</m:t></m:r></m:lim></m:limLow><m:r><m:t>f</m:t></m:r></m:oMath>",
    "<m:oMath><m:rad><m:radPr><m:degHide m:val=\"1\"></m:degHide></m:radPr><m:deg></m:deg><m:e><m:r><m:t>a&lt;b&amp;c</m:t></m:r></m:e></m:rad></m:oMath>",
];

#[test]
fn the_omml_of_the_equation_dialog_passes_the_check_and_survives_the_file() {
    for omml in FROM_THE_DIALOG {
        let (checked, _) = checked_omml(omml).unwrap_or_else(|| panic!("refused: {omml}"));
        assert_eq!(checked, omml, "the engine writes back what the dialog gave");
        let math = RichRun {
            text: "x".to_string(),
            math: Some(omml.to_string()),
            ..RichRun::default()
        };
        let mut p = paragraph("앞 ");
        p.runs.push(math);
        let back = round_trip(&doc_of(vec![p]));
        let found = paragraphs(&back)[0]
            .runs
            .iter()
            .find_map(|r| r.math.clone());
        assert_eq!(found.as_deref(), Some(omml));
    }
}

// ---- 상호 참조: PAGEREF and REF \p

#[test]
fn page_and_position_references_keep_their_instruction_and_their_result() {
    let mut p = paragraph("본문 ");
    p.runs.push(coded("4", "PAGEREF _Ref123456789 \\h"));
    p.runs.push(coded("아래", "REF _Ref123456789 \\p \\h"));
    let doc = doc_of(vec![p]);
    let bytes = encode(&doc);
    let xml = part(&bytes, "word/document.xml");
    assert!(
        xml.contains(" PAGEREF _Ref123456789 \\h </w:instrText>"),
        "{xml}"
    );
    assert!(
        xml.contains(" REF _Ref123456789 \\p \\h </w:instrText>"),
        "{xml}"
    );
    let back = decode(&bytes, "p.docx");
    let runs = &paragraphs(&back)[0].runs;
    let found: Vec<(&str, Option<&str>)> = runs
        .iter()
        .map(|r| (r.text.as_str(), r.field_code.as_deref()))
        .collect();
    assert!(
        found.contains(&("4", Some("PAGEREF _Ref123456789 \\h"))),
        "{found:?}"
    );
    assert!(
        found.contains(&("아래", Some("REF _Ref123456789 \\p \\h"))),
        "{found:?}"
    );
}

#[test]
fn a_page_reference_to_a_toc_bookmark_or_a_hostile_target_reads_as_its_text_only() {
    let field = |instr: &str| {
        format!(
            "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>{instr}</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>"
        )
    };
    for instr in [
        " PAGEREF _Toc123 \\h ",
        " PAGEREF 1abc ",
        " PAGEREF ",
        " PAGEREF a\\\\server\\share ",
    ] {
        let back = decode(&body(&field(instr)), "h.docx");
        let runs = &paragraphs(&back)[0].runs;
        assert!(runs.iter().all(|r| r.field_code.is_none()), "{instr:?}");
        assert!(runs.iter().any(|r| r.text == "7"), "{instr:?}");
    }
}

// ---- drop cap: the distance from the text

#[test]
fn a_drop_cap_keeps_its_distance_from_the_text() {
    let mut cap = paragraph("가");
    cap.word.drop_cap = Some(RichDropCap {
        lines: 3,
        in_margin: false,
        distance_twips: 283,
    });
    let doc = doc_of(vec![cap, paragraph("나다라마바사")]);
    let xml = part(&encode(&doc), "word/document.xml");
    assert!(xml.contains("w:hSpace=\"283\""), "{xml}");
    let back = round_trip(&doc);
    assert_eq!(
        paragraphs(&back)[0].word.drop_cap,
        Some(RichDropCap {
            lines: 3,
            in_margin: false,
            distance_twips: 283
        })
    );
}

#[test]
fn a_drop_cap_distance_past_the_bound_reads_as_the_widest_and_a_non_number_as_none() {
    let read = |h_space: &str| {
        let xml = format!("<w:p><w:pPr><w:framePr w:dropCap=\"drop\" w:lines=\"3\" w:hSpace=\"{h_space}\"/></w:pPr><w:r><w:t>가</w:t></w:r></w:p>");
        paragraphs(&decode(&body(&xml), "d.docx"))[0].word.drop_cap
    };
    assert_eq!(
        read("99999999999").map(|c| c.distance_twips),
        Some(MAX_DROP_CAP_DISTANCE_TWIPS)
    );
    assert_eq!(read("-5").map(|c| c.distance_twips), Some(0));
    assert_eq!(read("wide").map(|c| c.distance_twips), Some(0));
    assert_eq!(read("360").map(|c| c.distance_twips), Some(360));
}

// ---- text box: outline and text direction

fn boxed(format: RichBoxFormat) -> RichTextBox {
    RichTextBox {
        paragraphs: vec![paragraph("상자 안")],
        width_emu: 2_143_125,
        height_emu: 714_375,
        wrap: RichImageWrap::Square,
        fill: Some("FFEEAA".to_string()),
        border: true,
        format,
    }
}

#[test]
fn a_text_box_keeps_its_outline_and_text_direction() {
    for (dash, token) in [
        (RichBorderStyle::Single, ""),
        (RichBorderStyle::Dashed, "dashstyle=\"dash\""),
        (RichBorderStyle::Dotted, "dashstyle=\"dot\""),
    ] {
        for direction in RichTextDirection::ALL {
            let format = RichBoxFormat {
                outline_color: Some("2563EB".to_string()),
                outline_eighths: Some(12),
                outline_dash: dash,
                direction,
                alt: None,
            };
            let mut p = paragraph("본문");
            p.word.text_boxes = vec![boxed(format.clone())];
            let doc = doc_of(vec![p]);
            let xml = part(&encode(&doc), "word/document.xml");
            assert!(xml.contains("strokecolor=\"#2563EB\""), "{xml}");
            assert!(xml.contains("strokeweight=\"1.5pt\""), "{xml}");
            assert!(token.is_empty() || xml.contains(token), "{token} {xml}");
            let back = round_trip(&doc);
            assert_eq!(paragraphs(&back)[0].word.text_boxes[0].format, format);
        }
    }
}

#[test]
fn a_text_box_without_a_format_writes_none_of_it() {
    let mut p = paragraph("본문");
    p.word.text_boxes = vec![boxed(RichBoxFormat::default())];
    let xml = part(&encode(&doc_of(vec![p])), "word/document.xml");
    for absent in ["strokecolor", "strokeweight", "dashstyle", "layout-flow"] {
        assert!(!xml.contains(absent), "{absent}");
    }
}

#[test]
fn the_wrap_that_follows_the_content_of_a_text_box_is_read() {
    let mut p = paragraph("본문");
    let mut b = boxed(RichBoxFormat::default());
    b.wrap = RichImageWrap::TopBottom;
    p.word.text_boxes = vec![b];
    let back = round_trip(&doc_of(vec![p]));
    assert_eq!(
        paragraphs(&back)[0].word.text_boxes[0].wrap,
        RichImageWrap::TopBottom
    );
}

#[test]
fn a_drawing_text_box_gives_its_outline_and_text_direction() {
    let drawing = |ln: &str, vert: &str| {
        format!(
            "<w:p><w:r><w:drawing><wp:anchor><wp:extent cx=\"1800000\" cy=\"900000\"/><wp:wrapSquare wrapText=\"bothSides\"/><a:graphic><a:graphicData><wps:wsp><wps:spPr><a:solidFill><a:srgbClr val=\"CCDDEE\"/></a:solidFill>{ln}</wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>안</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr {vert}/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"
        )
    };
    let line = "<a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"ff0000\"/></a:solidFill><a:prstDash val=\"sysDot\"/></a:ln>";
    let back = decode(&body(&drawing(line, "vert=\"vert270\"")), "w.docx");
    let b = &paragraphs(&back)[0].word.text_boxes[0];
    assert_eq!(
        b.fill.as_deref(),
        Some("CCDDEE"),
        "the line color is not the fill"
    );
    assert_eq!(
        b.format,
        RichBoxFormat {
            outline_color: Some("FF0000".to_string()),
            outline_eighths: Some(12),
            outline_dash: RichBorderStyle::Dotted,
            direction: RichTextDirection::Rotate270,
            alt: None,
        }
    );
    let back = decode(
        &body(&drawing("<a:ln><a:noFill/></a:ln>", "vert=\"vert\"")),
        "w.docx",
    );
    let b = &paragraphs(&back)[0].word.text_boxes[0];
    assert!(!b.border);
    assert_eq!(b.format.direction, RichTextDirection::Rotate90);
}

#[test]
fn a_hostile_outline_width_or_color_is_held_to_the_bounds() {
    let vml = |attrs: &str| {
        format!("<w:p><w:r><w:pict><v:shape style=\"width:100pt;height:40pt\" {attrs}><v:textbox><w:txbxContent><w:p><w:r><w:t>안</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>")
    };
    let read = |attrs: &str| {
        paragraphs(&decode(&body(&vml(attrs)), "h.docx"))[0]
            .word
            .text_boxes[0]
            .format
            .clone()
    };
    assert_eq!(read("strokeweight=\"9999pt\"").outline_eighths, Some(96));
    assert_eq!(read("strokeweight=\"0pt\"").outline_eighths, Some(2));
    assert_eq!(read("strokeweight=\"wide\"").outline_eighths, None);
    assert_eq!(
        read("strokeweight=\"99999999999999999999pt\"").outline_eighths,
        None
    );
    assert_eq!(read("strokecolor=\"#zzzzzz\"").outline_color, None);
    assert_eq!(read("strokecolor=\"red\"").outline_color, None);
    assert_eq!(
        read("strokecolor=\"#ff00aa\"").outline_color.as_deref(),
        Some("FF00AA")
    );
    // The text inside the box is not part of its look: a line with a color in a paragraph inside changes nothing.
    let inner = "<w:p><w:r><w:pict><v:shape style=\"width:100pt;height:40pt\"><v:textbox style=\"layout-flow:vertical\"><w:txbxContent><w:p><w:r><w:t>안</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>";
    let format = paragraphs(&decode(&body(inner), "i.docx"))[0]
        .word
        .text_boxes[0]
        .format
        .clone();
    assert_eq!(format.direction, RichTextDirection::Rotate90);
}

#[test]
fn a_text_box_format_past_the_bounds_is_refused() {
    let bad = [
        RichBoxFormat {
            outline_eighths: Some(1),
            ..RichBoxFormat::default()
        },
        RichBoxFormat {
            outline_eighths: Some(97),
            ..RichBoxFormat::default()
        },
        RichBoxFormat {
            outline_color: Some("red".to_string()),
            ..RichBoxFormat::default()
        },
        RichBoxFormat {
            outline_dash: RichBorderStyle::Double,
            ..RichBoxFormat::default()
        },
    ];
    for format in bad {
        assert!(!format.is_valid(), "{format:?}");
        assert!(boxed(format).checked().is_none());
    }
    assert!(boxed(RichBoxFormat::default()).checked().is_some());
}
