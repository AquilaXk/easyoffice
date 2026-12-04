//! The on-screen gridlines of a sheet (PD-444): `sheetView@showGridLines` in XLSX and the `ShowGrid` view
//! setting of a table in the ODS `settings.xml`. A sheet shows its gridlines unless the file says otherwise,
//! and each sheet keeps its own choice.

use easyoffice_formats::{
    OdfCodec, OoxmlCodec, SheetStyling, ViewState, ZipArchiveCodec, ZipSecurityPolicy,
};

type Sheets = Vec<(String, Vec<(u32, u32, String)>)>;

fn sheets() -> Sheets {
    ["Shown", "Hidden"]
        .iter()
        .map(|name| (name.to_string(), vec![(0, 0, "1".to_string())]))
        .collect()
}

fn stylings() -> Vec<SheetStyling> {
    let hidden = SheetStyling {
        view: ViewState {
            grid_hidden: true,
            ..ViewState::default()
        },
        ..SheetStyling::default()
    };
    vec![SheetStyling::default(), hidden]
}

fn part(bytes: &[u8], path: &str) -> String {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    let entry = entries.iter().find(|e| e.path == path).unwrap();
    String::from_utf8(entry.data.clone()).unwrap()
}

fn with_part(bytes: &[u8], path: &str, xml: &str) -> Vec<u8> {
    let entries = ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).unwrap();
    let out: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            let data = if e.path == path {
                xml.as_bytes().to_vec()
            } else {
                e.data
            };
            (e.path, data)
        })
        .collect();
    ZipArchiveCodec::pack(&out).unwrap()
}

fn grid_hidden(styling: &[(String, SheetStyling)]) -> Vec<bool> {
    styling.iter().map(|(_, st)| st.view.grid_hidden).collect()
}

fn read_xlsx(bytes: &[u8]) -> Vec<bool> {
    grid_hidden(&OoxmlCodec::unpack_xlsx_with_styling(bytes).unwrap().1)
}

fn read_ods(bytes: &[u8]) -> Vec<bool> {
    grid_hidden(&OdfCodec::unpack_ods_with_styling(bytes).unwrap().1)
}

#[test]
fn a_hidden_gridline_is_written_to_its_own_sheet_view_and_read_back() {
    let bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets(), &[], &stylings()).unwrap();
    let shown = part(&bytes, "xl/worksheets/sheet1.xml");
    let hidden = part(&bytes, "xl/worksheets/sheet2.xml");
    assert!(!shown.contains("showGridLines"), "{shown}");
    assert!(
        hidden.contains("<sheetView showGridLines=\"0\" workbookViewId=\"0\""),
        "{hidden}"
    );
    assert_eq!(read_xlsx(&bytes), vec![false, true]);
}

#[test]
fn the_xlsx_spellings_of_false_hide_the_gridlines_and_anything_else_shows_them() {
    let base = OoxmlCodec::pack_xlsx_multi_styled(&sheets(), &[], &stylings()).unwrap();
    for (value, hidden) in [
        ("0", true),
        ("false", true),
        ("1", false),
        ("true", false),
        ("", false),
        ("no", false),
        ("-1", false),
    ] {
        let xml = format!(
            "<worksheet><sheetViews><sheetView showGridLines=\"{value}\" workbookViewId=\"0\"/></sheetViews><sheetData/></worksheet>"
        );
        let bytes = with_part(&base, "xl/worksheets/sheet1.xml", &xml);
        assert_eq!(read_xlsx(&bytes)[0], hidden, "showGridLines={value:?}");
    }
    // Only the first sheet view counts, as for the zoom and the selection.
    let xml = "<worksheet><sheetViews><sheetView workbookViewId=\"0\"/><sheetView showGridLines=\"0\" workbookViewId=\"1\"/></sheetViews><sheetData/></worksheet>";
    let bytes = with_part(&base, "xl/worksheets/sheet1.xml", xml);
    assert!(!read_xlsx(&bytes)[0]);
}

#[test]
fn a_hidden_gridline_is_written_to_the_view_settings_of_its_table_and_read_back() {
    let bytes = OdfCodec::pack_ods_multi_styled(&sheets(), &stylings()).unwrap();
    let settings = part(&bytes, "settings.xml");
    assert_eq!(
        settings.matches("config:name=\"ShowGrid\"").count(),
        1,
        "{settings}"
    );
    assert!(
        settings.contains("<config:config-item config:name=\"ShowGrid\" config:type=\"boolean\">false</config:config-item>"),
        "{settings}"
    );
    assert_eq!(read_ods(&bytes), vec![false, true]);
}

#[test]
fn an_ods_table_that_says_true_or_nothing_shows_its_gridlines() {
    let bytes = OdfCodec::pack_ods_multi_styled(&sheets(), &stylings()).unwrap();
    let settings = part(&bytes, "settings.xml");
    let shown = settings.replace(">false</config:config-item>", ">true</config:config-item>");
    assert_eq!(
        read_ods(&with_part(&bytes, "settings.xml", &shown)),
        vec![false, false]
    );
    // The boolean of the XML schema: `false` and `0` say no, spelled in this case only.
    for (text, hidden) in [(" 0 ", true), ("no", false), ("FALSE", false), ("", false)] {
        let odd = settings.replace(
            ">false</config:config-item>",
            &format!(">{text}</config:config-item>"),
        );
        let read = read_ods(&with_part(&bytes, "settings.xml", &odd));
        assert_eq!(read[1], hidden, "{text:?}");
    }
}
