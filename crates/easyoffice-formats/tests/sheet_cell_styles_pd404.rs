//! PD-404: the named cell styles of a workbook (`cellStyles`, `cellStyleXfs`, `xfId` of a cell format) survive an XLSX round trip with
//! the parts they carry, and a hostile `styles.xml` never gives a cell a style that is not in the list.

use std::sync::Arc;

use easyoffice_formats::{
    check_cell_styles, CellStyle, NamedCellStyle, OdsUnpacked, OoxmlCodec, SheetStyling,
    ZipArchiveCodec, ZipSecurityPolicy, ALL_PARTS, MAX_CELL_STYLES, PART_FILL, PART_FONT,
};

fn named(name: &str, parts: u8, style: CellStyle) -> NamedCellStyle {
    NamedCellStyle {
        name: name.to_string(),
        parts,
        style,
        ..NamedCellStyle::default()
    }
}

type Edit = Box<dyn Fn(String) -> String>;

fn workbook() -> (Vec<OdsUnpacked>, Vec<SheetStyling>) {
    let emphasis = NamedCellStyle {
        builtin_id: None,
        num_fmt_code: Some("#,##0.0".to_string()),
        font_name: Some("Georgia".to_string()),
        ..named(
            "강조 숫자",
            ALL_PARTS,
            CellStyle {
                bold: true,
                size_pt: Some(14.0),
                fill: Some(0xFFEB9C),
                font_color: Some(0x9C6500),
                ..CellStyle::default()
            },
        )
    };
    let good = NamedCellStyle {
        builtin_id: Some(26),
        ..named(
            "좋음",
            PART_FILL | PART_FONT,
            CellStyle {
                fill: Some(0xC6EFCE),
                font_color: Some(0x006100),
                ..CellStyle::default()
            },
        )
    };
    let mut styling = SheetStyling {
        cell_styles: Arc::new(vec![emphasis.clone(), good.clone()]),
        ..SheetStyling::default()
    };
    // A cell made from a style keeps its own full format; a cell with the style and nothing else is the style's format.
    styling.cells.insert(
        (0, 0),
        CellStyle {
            cell_style: 1,
            ..emphasis.style
        },
    );
    styling.cells.insert(
        (0, 1),
        CellStyle {
            cell_style: 2,
            fill: Some(0xC6EFCE),
            font_color: Some(0x006100),
            ..CellStyle::default()
        },
    );
    styling.cells.insert(
        (0, 2),
        CellStyle {
            bold: true,
            ..CellStyle::default()
        },
    );
    let cells = vec![
        (0, 0, "1".to_string()),
        (0, 1, "2".to_string()),
        (0, 2, "3".to_string()),
    ];
    (vec![("Sheet1".to_string(), cells)], vec![styling])
}

fn part(xlsx: &[u8], path: &str) -> String {
    let entries = ZipArchiveCodec::unpack(xlsx, &ZipSecurityPolicy::default()).unwrap();
    String::from_utf8(entries.into_iter().find(|e| e.path == path).unwrap().data).unwrap()
}

fn with_styles_xml(xlsx: &[u8], edit: impl Fn(String) -> String) -> Vec<u8> {
    let entries = ZipArchiveCodec::unpack(xlsx, &ZipSecurityPolicy::default()).unwrap();
    let out: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            if e.path == "xl/styles.xml" {
                (
                    e.path,
                    edit(String::from_utf8(e.data).unwrap()).into_bytes(),
                )
            } else {
                (e.path, e.data)
            }
        })
        .collect();
    ZipArchiveCodec::pack_compressed(&out).unwrap()
}

#[test]
fn named_styles_are_written_with_their_parts_and_read_back() {
    let (sheets, stylings) = workbook();
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).unwrap();
    let styles = part(&bytes, "xl/styles.xml");
    assert!(
        styles.contains("<cellStyleXfs count=\"3\">"),
        "Normal and the two named styles"
    );
    assert!(styles.contains("<cellStyles count=\"3\">"));
    assert!(styles.contains("<cellStyle name=\"강조 숫자\" xfId=\"1\"/>"));
    assert!(styles.contains("<cellStyle name=\"좋음\" xfId=\"2\" builtinId=\"26\"/>"));
    // The second style carries font and fill only: the other groups are written as not applied.
    assert!(styles.contains("applyNumberFormat=\"0\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"0\" applyAlignment=\"0\" applyProtection=\"0\""));
    // The cell formats name their styles by `xfId`.
    let cell_xfs = &styles[styles.find("<cellXfs").unwrap()..styles.find("</cellXfs>").unwrap()];
    assert!(cell_xfs.contains("xfId=\"1\"") && cell_xfs.contains("xfId=\"2\""));

    let back = OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap();
    let back = &back[0].1;
    assert_eq!(back.cell_styles.len(), 2);
    assert_eq!(back.cell_styles[0].name, "강조 숫자");
    assert_eq!(back.cell_styles[0].parts, ALL_PARTS);
    assert_eq!(back.cell_styles[0].num_fmt_code.as_deref(), Some("#,##0.0"));
    assert_eq!(back.cell_styles[0].font_name.as_deref(), Some("Georgia"));
    assert_eq!(back.cell_styles[0].style.fill, Some(0xFFEB9C));
    assert_eq!(back.cell_styles[1].builtin_id, Some(26));
    assert_eq!(back.cell_styles[1].parts, PART_FILL | PART_FONT);
    assert_eq!(back.cells[&(0, 0)].cell_style, 1);
    assert_eq!(back.cells[&(0, 1)].cell_style, 2);
    assert_eq!(back.cells[&(0, 2)].cell_style, 0);
    assert!(back.cells[&(0, 0)].bold && back.cells[&(0, 1)].fill == Some(0xC6EFCE));
}

#[test]
fn a_workbook_without_named_styles_is_written_as_before() {
    let (sheets, mut stylings) = workbook();
    stylings[0].cell_styles = Arc::default();
    for style in stylings[0].cells.values_mut() {
        style.cell_style = 0;
    }
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).unwrap();
    let styles = part(&bytes, "xl/styles.xml");
    assert!(styles.contains("<cellStyleXfs count=\"1\">"));
    assert!(styles.contains("<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>"));
    let back = OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap();
    assert!(back[0].1.cell_styles.is_empty());
}

#[test]
fn a_name_with_markup_characters_is_escaped_in_the_file_and_read_back_whole() {
    let (sheets, mut stylings) = workbook();
    let mut list = (*stylings[0].cell_styles).clone();
    list[0].name = "<b> & \"q\" 'x'".to_string();
    stylings[0].cell_styles = Arc::new(list);
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).unwrap();
    let styles = part(&bytes, "xl/styles.xml");
    assert!(
        !styles.contains("name=\"<b>"),
        "the name is escaped in the file"
    );
    let back = OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap();
    assert_eq!(back[0].1.cell_styles[0].name, "<b> & \"q\" 'x'");
    assert_eq!(back[0].1.cells[&(0, 0)].cell_style, 1);
}

#[test]
fn a_style_on_the_first_format_is_the_standard_style_and_not_listed() {
    let (sheets, stylings) = workbook();
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).unwrap();
    // A localized file names its standard style something else; its `xfId` 0 stays the standard one.
    let edited = with_styles_xml(&bytes, |s| {
        s.replace("name=\"강조 숫자\" xfId=\"1\"", "name=\"기본\" xfId=\"0\"")
    });
    let back = OoxmlCodec::unpack_xlsx_styling(&edited).unwrap();
    assert!(back[0].1.cell_styles.iter().all(|s| s.name != "기본"));
    assert!(back[0]
        .1
        .cells
        .values()
        .all(|c| usize::from(c.cell_style) <= back[0].1.cell_styles.len()));
}

#[test]
fn a_hyperlink_and_named_styles_share_the_style_formats() {
    let (sheets, mut stylings) = workbook();
    stylings[0].links.insert(
        (0, 2),
        easyoffice_formats::CellLink::new("https://example.com/", "").unwrap(),
    );
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).unwrap();
    let styles = part(&bytes, "xl/styles.xml");
    assert!(
        styles.contains("<cellStyleXfs count=\"4\">"),
        "Normal, Hyperlink, two named"
    );
    assert!(styles.contains("<cellStyle name=\"Hyperlink\" xfId=\"1\" builtinId=\"8\"/>"));
    assert!(styles.contains("<cellStyle name=\"강조 숫자\" xfId=\"2\"/>"));
    assert!(styles.contains("<cellStyle name=\"좋음\" xfId=\"3\" builtinId=\"26\"/>"));
    let back = OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap();
    assert_eq!(back[0].1.cells[&(0, 0)].cell_style, 1);
    assert_eq!(
        back[0].1.cell_styles.len(),
        2,
        "the hyperlink style is the links' and is not listed"
    );
}

#[test]
fn a_list_that_is_not_well_formed_or_a_dangling_cell_refuses_the_save() {
    let (sheets, mut stylings) = workbook();
    stylings[0].cells.get_mut(&(0, 2)).unwrap().cell_style = 3;
    assert!(OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).is_err());
    let (sheets, mut stylings) = workbook();
    let mut list = (*stylings[0].cell_styles).clone();
    list[1].name = "강조 숫자".to_lowercase();
    list.push(named("Normal", ALL_PARTS, CellStyle::default()));
    stylings[0].cell_styles = Arc::new(list);
    assert!(OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).is_err());
    let many: Vec<_> = (0..=MAX_CELL_STYLES)
        .map(|i| named(&format!("s{i}"), ALL_PARTS, CellStyle::default()))
        .collect();
    assert!(check_cell_styles(&many).is_err());
}

#[test]
fn a_hostile_style_sheet_gives_no_cell_a_style_that_is_not_in_the_list() {
    let (sheets, stylings) = workbook();
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &stylings).unwrap();
    let hostile: [(&str, Edit); 4] = [
        (
            "a duplicate name",
            Box::new(|s| s.replace("name=\"좋음\"", "name=\"강조 숫자\"")),
        ),
        (
            "the standard style's name",
            Box::new(|s| s.replace("name=\"좋음\"", "name=\"Normal\" x=\"1\"")),
        ),
        (
            "a name with markup",
            Box::new(|s| s.replace("name=\"좋음\"", "name=\"&lt;script&gt;\"")),
        ),
        (
            "an xfId past the formats",
            Box::new(|s| {
                s.replace(
                    "xfId=\"2\" builtinId=\"26\"",
                    "xfId=\"4000000000\" builtinId=\"26\"",
                )
            }),
        ),
    ];
    for (why, edit) in hostile {
        let back = OoxmlCodec::unpack_xlsx_styling(&with_styles_xml(&bytes, edit)).unwrap();
        let sheet = &back[0].1;
        for (at, cell) in &sheet.cells {
            assert!(
                usize::from(cell.cell_style) <= sheet.cell_styles.len(),
                "{why}: {at:?}"
            );
        }
        assert!(sheet.cell_styles.len() <= 2, "{why}");
    }
    // Thousands of entries are read up to the limit and the rest are left out.
    let many: String = (0..5_000)
        .map(|i| format!("<cellStyle name=\"n{i}\" xfId=\"{i}\"/>"))
        .collect();
    let edited = with_styles_xml(&bytes, |s| {
        let start = s.find("<cellStyles").unwrap();
        let end = s.find("</cellStyles>").unwrap();
        format!(
            "{}<cellStyles count=\"5000\">{many}{}",
            &s[..start],
            &s[end..]
        )
    });
    let back = OoxmlCodec::unpack_xlsx_styling(&edited).unwrap();
    assert!(back[0].1.cell_styles.len() <= MAX_CELL_STYLES);
    assert!(back[0]
        .1
        .cells
        .values()
        .all(|c| usize::from(c.cell_style) <= back[0].1.cell_styles.len()));
}
