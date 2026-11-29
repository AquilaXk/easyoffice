//! PD-406: the sparklines of a worksheet (`x14:sparklineGroups`) survive an XLSX round trip, the worksheet extensions this reader does
//! not know are written back as they came, and a hostile extension list never costs the sheet its cells.

use easyoffice_formats::{
    AxisBound, EmptyCells, OoxmlCodec, SheetSparklines, SheetStyling, Sparkline, SparklineColors,
    SparklineGroup, SparklineKind, ZipArchiveCodec, ZipSecurityPolicy,
    MAX_SPARKLINE_GROUPS_PER_SHEET,
};

type Cells = Vec<(u32, u32, String)>;

fn cells() -> Cells {
    let mut out = Vec::new();
    for (i, v) in [3, 1, 4, 1, 5].iter().enumerate() {
        out.push((0, i as u32, v.to_string()));
    }
    out
}

fn model() -> SheetStyling {
    let group = SparklineGroup {
        kind: SparklineKind::Column,
        empty_cells: EmptyCells::Gap,
        markers: true,
        high: true,
        negative: true,
        min: AxisBound::Custom(0.0),
        max: AxisBound::Group,
        colors: SparklineColors {
            series: 0x112233,
            ..SparklineColors::default()
        },
        sparklines: vec![
            Sparkline {
                data: "Sheet1!A1:E1".to_string(),
                row: 0,
                col: 5,
            },
            Sparkline {
                data: "Sheet1!A1:A5".to_string(),
                row: 1,
                col: 5,
            },
        ],
        ..SparklineGroup::default()
    };
    SheetStyling {
        sparklines: SheetSparklines {
            groups: vec![
                group,
                SparklineGroup {
                    first: true,
                    sparklines: vec![Sparkline {
                        data: "A1:E1".to_string(),
                        row: 4,
                        col: 0,
                    }],
                    ..SparklineGroup::default()
                },
            ],
            ..SheetSparklines::default()
        },
        ..SheetStyling::default()
    }
}

fn pack(styling: &SheetStyling) -> Result<Vec<u8>, easyoffice_formats::EasyOfficeError> {
    OoxmlCodec::pack_xlsx_multi_styled(
        &[("Sheet1".to_string(), cells())],
        &[],
        std::slice::from_ref(styling),
    )
}

fn edit_sheet(xlsx: &[u8], edit: impl Fn(String) -> String) -> Vec<u8> {
    let entries = ZipArchiveCodec::unpack(xlsx, &ZipSecurityPolicy::default()).unwrap();
    let out: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            if e.path == "xl/worksheets/sheet1.xml" {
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

fn sheet_xml(xlsx: &[u8]) -> String {
    let entries = ZipArchiveCodec::unpack(xlsx, &ZipSecurityPolicy::default()).unwrap();
    String::from_utf8(
        entries
            .into_iter()
            .find(|e| e.path == "xl/worksheets/sheet1.xml")
            .unwrap()
            .data,
    )
    .unwrap()
}

#[test]
fn sparklines_are_written_in_the_extension_list_and_read_back() {
    let styling = model();
    let bytes = pack(&styling).unwrap();
    let xml = sheet_xml(&bytes);
    assert!(
        xml.contains("<ext uri=\"{05C60535-1F16-4fd2-B633-F4F36F0B64E0}\""),
        "{xml}"
    );
    assert!(xml.contains("<x14:sparklineGroups") && xml.contains("<xm:sqref>F2</xm:sqref>"));
    assert!(
        xml.find("</sheetData>").unwrap() < xml.find("<extLst>").unwrap(),
        "the list comes after the data"
    );
    let back = OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap();
    assert_eq!(back[0].1.sparklines, styling.sparklines);
    // The cells stay.
    assert_eq!(OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap().len(), 1);
}

#[test]
fn a_sheet_without_sparklines_has_no_sparkline_extension() {
    let bytes = pack(&SheetStyling::default()).unwrap();
    assert!(!sheet_xml(&bytes).contains("sparklineGroup"));
    assert!(OoxmlCodec::unpack_xlsx_styling(&bytes).unwrap()[0]
        .1
        .sparklines
        .is_empty());
}

#[test]
fn an_extension_of_another_program_comes_back_in_the_list_written_next_to_the_groups() {
    let unknown = "<ext uri=\"{DEADBEEF-0000-4000-8000-0000000000AA}\" xmlns:x15=\"urn:x15\"><x15:note kind=\"keep\"/></ext>";
    let source = edit_sheet(&pack(&model()).unwrap(), |xml| {
        xml.replace("</extLst>", &format!("{unknown}</extLst>"))
    });
    let styling = OoxmlCodec::unpack_xlsx_styling(&source)
        .unwrap()
        .remove(0)
        .1;
    assert_eq!(styling.sparklines.kept_ext, vec![unknown.to_string()]);
    assert_eq!(styling.sparklines.groups.len(), 2);
    let again = sheet_xml(&pack(&styling).unwrap());
    assert!(again.contains(unknown), "{again}");
    assert_eq!(again.matches("<extLst>").count(), 1, "one list");
}

#[test]
fn an_extension_list_that_is_only_unknown_extensions_is_kept_too() {
    let unknown =
        "<ext uri=\"{DEADBEEF-0000-4000-8000-0000000000AB}\" xmlns:a=\"urn:a\"><a:t/></ext>";
    let source = edit_sheet(&pack(&SheetStyling::default()).unwrap(), |xml| {
        xml.replace(
            "</worksheet>",
            &format!("<extLst>{unknown}</extLst></worksheet>"),
        )
    });
    let styling = OoxmlCodec::unpack_xlsx_styling(&source)
        .unwrap()
        .remove(0)
        .1;
    assert!(styling.sparklines.groups.is_empty());
    assert!(sheet_xml(&pack(&styling).unwrap()).contains(unknown));
}

#[test]
fn a_hostile_extension_list_loses_the_groups_it_breaks_and_not_the_sheet() {
    let group = "<x14:sparklineGroup><x14:sparklines><x14:sparkline><xm:f>Sheet1!A1:E1</xm:f><xm:sqref>F1</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup>";
    let hostile = format!(
        "<extLst><ext uri=\"{{05C60535-1F16-4fd2-B633-F4F36F0B64E0}}\" xmlns:x14=\"urn:x14\"><x14:sparklineGroups xmlns:xm=\"urn:xm\">{}<x14:sparklineGroup type=\"???\"/>{}</x14:sparklineGroups></ext></extLst>",
        group,
        group.repeat(MAX_SPARKLINE_GROUPS_PER_SHEET + 20)
    );
    let source = edit_sheet(&pack(&SheetStyling::default()).unwrap(), |xml| {
        xml.replace("</worksheet>", &format!("{hostile}</worksheet>"))
    });
    let read = OoxmlCodec::unpack_xlsx_styling(&source)
        .unwrap()
        .remove(0)
        .1;
    // The limit counts the elements a reader looks at: the broken one used a place.
    assert_eq!(
        read.sparklines.groups.len(),
        MAX_SPARKLINE_GROUPS_PER_SHEET - 1
    );
    assert!(read.sparklines.rejected >= 2);
    let sheets = OoxmlCodec::unpack_xlsx_multi(&source).unwrap();
    assert_eq!(sheets[0].1.len(), cells().len(), "the cells are all there");
}

#[test]
fn a_save_with_a_sparkline_off_the_sheet_or_a_reference_that_is_not_a_box_is_refused() {
    let mut off = model();
    off.sparklines.groups[0].sparklines[0].col = 16_384;
    assert!(pack(&off).is_err());
    let mut name = model();
    name.sparklines.groups[0].sparklines[0].data = "TotalRange".to_string();
    assert!(pack(&name).is_err());
    let mut whole = model();
    whole.sparklines.groups[0].sparklines[0].data = "Sheet1!A:A".to_string();
    assert!(pack(&whole).is_err());
}
