//! ODS `<calcext:sparkline-groups>` and named cell styles (`<office:styles>`) round-trip,
//! XLSX <-> ODS cross-format fidelity, external ODF XML compatibility, and Fail-Closed
//! boundary tests (`TODO.md`, `PD-404`, `PD-406`).

use std::sync::Arc;

use easyoffice_formats::{
    AxisBound, BorderEdge, BorderLine, CellBorders, CellStyle, EmptyCells, HAlign, NamedCellStyle,
    OdfCodec, OdsUnpacked, OoxmlCodec, SheetSparklines, SheetStyling, Sparkline, SparklineColors,
    SparklineGroup, SparklineKind, VAlign, ZipArchiveCodec, ZipSecurityPolicy, ALL_PARTS,
    MAX_CELL_STYLES, MAX_SPARKLINE_GROUPS_PER_SHEET, PART_FILL, PART_FONT,
};

fn zip_part(bytes: &[u8], name: &str) -> String {
    let entries =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default()).expect("unpack zip");
    let entry = entries
        .iter()
        .find(|e| e.path == name)
        .unwrap_or_else(|| panic!("missing part {name}"));
    String::from_utf8(entry.data.clone()).expect("utf8 xml")
}

fn replace_part(bytes: &[u8], name: &str, xml: &str) -> Vec<u8> {
    let mut found = false;
    let parts: Vec<(String, Vec<u8>)> =
        ZipArchiveCodec::unpack(bytes, &ZipSecurityPolicy::default())
            .expect("unpack zip")
            .into_iter()
            .map(|e| {
                let data = if e.path == name {
                    found = true;
                    xml.as_bytes().to_vec()
                } else {
                    e.data
                };
                (e.path, data)
            })
            .collect();
    assert!(found, "missing part {name}");
    ZipArchiveCodec::pack_compressed(&parts).expect("repack zip")
}

fn sample_sparkline_groups() -> Vec<SparklineGroup> {
    vec![
        SparklineGroup {
            kind: SparklineKind::Line,
            line_weight: 1.5,
            empty_cells: EmptyCells::Span,
            display_hidden: true,
            markers: true,
            high: true,
            low: true,
            first: true,
            last: true,
            negative: true,
            display_x_axis: true,
            right_to_left: true,
            min: AxisBound::Custom(-12.5),
            max: AxisBound::Group,
            date_axis: Some("'매출 2026'!$A$1:$E$1".to_string()),
            colors: SparklineColors {
                series: 0x11_22_33,
                negative: 0xAA_00_11,
                axis: 0x44_55_66,
                markers: 0x00_88_CC,
                first: 0x22_AA_33,
                last: 0xCC_66_00,
                high: 0x10_70_20,
                low: 0x99_11_22,
            },
            sparklines: vec![
                Sparkline {
                    data: "'매출 2026'!B2:F2".to_string(),
                    row: 1,
                    col: 6,
                },
                Sparkline {
                    data: "B3:F3".to_string(),
                    row: 2,
                    col: 6,
                },
            ],
        },
        SparklineGroup {
            kind: SparklineKind::Column,
            line_weight: 0.75,
            empty_cells: EmptyCells::Gap,
            min: AxisBound::Individual,
            max: AxisBound::Custom(100.0),
            sparklines: vec![Sparkline {
                data: "Summary!A2:A5".to_string(),
                row: 4,
                col: 1,
            }],
            ..SparklineGroup::default()
        },
        SparklineGroup {
            kind: SparklineKind::WinLoss,
            line_weight: 0.75,
            empty_cells: EmptyCells::Zero,
            negative: true,
            sparklines: vec![Sparkline {
                data: "Summary!B2:E2".to_string(),
                row: 5,
                col: 1,
            }],
            ..SparklineGroup::default()
        },
    ]
}

fn sample_named_styles() -> Vec<NamedCellStyle> {
    let mut emphasis_style = CellStyle {
        bold: true,
        italic: true,
        underline: true,
        strike: true,
        size_pt: Some(13.5),
        h_align: HAlign::Center,
        v_align: VAlign::Center,
        wrap: true,
        text_rotation: 45,
        fill: Some(0xFF_EB_9C),
        font_color: Some(0x9C_65_00),
        borders: CellBorders {
            top: BorderEdge::new(BorderLine::Thin, 0x33_44_55),
            bottom: BorderEdge::new(BorderLine::Double, 0x11_22_33),
            ..CellBorders::default()
        },
        ..CellStyle::default()
    };
    emphasis_style.unlocked = true;
    let emphasis = NamedCellStyle {
        name: "강조 <매출> & \"1\"".to_string(),
        builtin_id: None,
        parts: ALL_PARTS,
        style: emphasis_style,
        num_fmt_code: Some("#,##0.0".to_string()),
        font_name: Some("Malgun Gothic".to_string()),
    };
    let good = NamedCellStyle {
        name: "좋음".to_string(),
        builtin_id: Some(26),
        parts: PART_FILL | PART_FONT,
        style: CellStyle {
            fill: Some(0xC6_EF_CE),
            font_color: Some(0x00_61_00),
            ..CellStyle::default()
        },
        num_fmt_code: None,
        font_name: Some("Georgia".to_string()),
    };
    vec![emphasis, good]
}

fn sample_sheets() -> Vec<OdsUnpacked> {
    vec![
        (
            "매출 2026".to_string(),
            vec![
                (0, 0, "1".to_string()),
                (1, 1, "10".to_string()),
                (1, 2, "-5".to_string()),
                (1, 3, "20".to_string()),
            ],
        ),
        ("Summary".to_string(), vec![(1, 0, "42".to_string())]),
    ]
}

#[test]
fn ods_sparklines_round_trip_all_options_via_both_readers() {
    let sheets = sample_sheets();
    let s0 = SheetStyling {
        sparklines: SheetSparklines {
            groups: sample_sparkline_groups(),
            rejected: 0,
            kept_ext: Vec::new(),
        },
        ..SheetStyling::default()
    };
    let s1 = SheetStyling::default();
    let ods = OdfCodec::pack_ods_multi_styled(&sheets, &[s0.clone(), s1]).expect("pack ods");
    let content = zip_part(&ods, "content.xml");
    assert!(content.contains("<calcext:sparkline-groups>"));
    assert!(content.contains("calcext:type=\"stacked\""));
    assert!(content.contains("calcext:line-width=\"1.5pt\""));

    let (_, with_styling) = OdfCodec::unpack_ods_with_styling(&ods).expect("unpack with styling");
    let only_styling = OdfCodec::unpack_ods_styling(&ods).expect("unpack styling");
    assert_eq!(with_styling[0].1.sparklines, s0.sparklines);
    assert_eq!(only_styling[0].1.sparklines, s0.sparklines);
    assert!(with_styling[1].1.sparklines.is_empty());
}

#[test]
fn ods_named_cell_styles_round_trip_including_overrides_and_multisheet() {
    let sheets = sample_sheets();
    let named = sample_named_styles();
    let mut s0 = SheetStyling {
        cell_styles: Arc::new(named.clone()),
        num_fmts: Arc::new(vec!["#,##0.0".to_string()]),
        fonts: Arc::new(vec!["Malgun Gothic".to_string(), "Georgia".to_string()]),
        ..SheetStyling::default()
    };
    // Cell (0,0) carries style 1 verbatim (custom num_fmt id 164 = "#,##0.0").
    let mut c_full = named[0].style;
    c_full.cell_style = 1;
    c_full.num_fmt = 164;
    c_full.font = 1;
    s0.cells.insert((0, 0), c_full);

    // Cell (1,1) keeps cell_style=1 reference but explicitly clears bold, fill, font, num_fmt, borders, alignment, and lock.
    let c_override = CellStyle {
        cell_style: 1,
        bold: false,
        italic: false,
        underline: false,
        strike: false,
        size_pt: None,
        h_align: HAlign::General,
        v_align: VAlign::Bottom,
        wrap: false,
        text_rotation: 0,
        fill: None,
        font_color: None,
        borders: CellBorders::default(),
        unlocked: false,
        force_locked: false,
        formula_hidden: false,
        num_fmt: 0,
        font: 0,
    };
    s0.cells.insert((1, 1), c_override);

    // Sheet 2 uses workbook named style 2 (`좋음`).
    let mut s1 = SheetStyling {
        fonts: Arc::new(vec!["Georgia".to_string()]),
        ..SheetStyling::default()
    };
    let mut c_s1 = named[1].style;
    c_s1.cell_style = 2;
    c_s1.font = 1;
    s1.cells.insert((1, 0), c_s1);

    let ods = OdfCodec::pack_ods_multi_styled(&sheets, &[s0, s1]).expect("pack ods");
    let styles_xml = zip_part(&ods, "styles.xml");
    assert!(styles_xml.contains("style:name=\"eoCS1\""));
    assert!(styles_xml.contains("eo:builtin-id=\"26\""));
    assert!(styles_xml.contains("style:data-style-name=\"eoCSnf1\""));

    let (_, back) = OdfCodec::unpack_ods_with_styling(&ods).expect("unpack with styling");
    let back_only = OdfCodec::unpack_ods_styling(&ods).expect("unpack styling");
    for result in [&back, &back_only] {
        assert_eq!(*result[0].1.cell_styles, named);
        assert!(result[1].1.cell_styles.is_empty());

        let r_full = result[0].1.cells.get(&(0, 0)).expect("cell (0,0)");
        assert_eq!(r_full.cell_style, 1);
        assert!(r_full.bold && r_full.italic && r_full.underline && r_full.strike);
        assert_eq!(r_full.size_pt, Some(13.5));
        assert_eq!(r_full.fill, Some(0xFF_EB_9C));
        assert_eq!(r_full.font_color, Some(0x9C_65_00));
        assert_eq!(r_full.h_align, HAlign::Center);
        assert_eq!(r_full.v_align, VAlign::Center);
        assert!(r_full.wrap);
        assert_eq!(r_full.text_rotation, 45);
        assert!(r_full.unlocked);
        assert_eq!(
            easyoffice_formats::resolve_code(r_full.num_fmt, &result[0].1.num_fmts),
            Some("#,##0.0")
        );
        assert_eq!(
            easyoffice_formats::resolve_font_name(r_full.font, &result[0].1.fonts),
            Some("Malgun Gothic")
        );

        let r_over = result[0].1.cells.get(&(1, 1)).expect("cell (1,1)");
        assert_eq!(*r_over, c_override);

        let r_s1 = result[1].1.cells.get(&(1, 0)).expect("sheet 2 cell (1,0)");
        assert_eq!(r_s1.cell_style, 2);
        assert_eq!(r_s1.fill, Some(0xC6_EF_CE));
        assert_eq!(r_s1.font_color, Some(0x00_61_00));
        assert_eq!(
            easyoffice_formats::resolve_font_name(r_s1.font, &result[1].1.fonts),
            Some("Georgia")
        );
    }
}

#[test]
fn xlsx_ods_xlsx_cross_format_preserves_sparklines_and_named_styles() {
    let sheets = sample_sheets();
    let named = sample_named_styles();
    let mut s0 = SheetStyling {
        cell_styles: Arc::new(named.clone()),
        num_fmts: Arc::new(vec!["#,##0.0".to_string()]),
        fonts: Arc::new(vec!["Malgun Gothic".to_string()]),
        sparklines: SheetSparklines {
            groups: sample_sparkline_groups(),
            rejected: 0,
            kept_ext: Vec::new(),
        },
        ..SheetStyling::default()
    };
    let mut c0 = named[0].style;
    c0.cell_style = 1;
    c0.num_fmt = 164;
    c0.font = 1;
    s0.cells.insert((0, 0), c0);

    let xlsx1 = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[s0, SheetStyling::default()])
        .expect("pack xlsx");
    let (sh_x, st_x) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx1).expect("unpack xlsx");
    let st_x_only: Vec<SheetStyling> = st_x.into_iter().map(|(_, s)| s).collect();

    let ods = OdfCodec::pack_ods_multi_styled(&sh_x, &st_x_only).expect("xlsx -> ods");
    let (sh_o, st_o) = OdfCodec::unpack_ods_with_styling(&ods).expect("unpack ods");
    let st_o_only: Vec<SheetStyling> = st_o.into_iter().map(|(_, s)| s).collect();

    let xlsx2 = OoxmlCodec::pack_xlsx_multi_styled(&sh_o, &[], &st_o_only).expect("ods -> xlsx");
    let (_, st_final) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx2).expect("unpack final xlsx");

    assert_eq!(st_final[0].1.sparklines.groups, sample_sparkline_groups());
    assert_eq!(st_final[0].1.cell_styles.len(), 2);
    assert_eq!(st_final[0].1.cell_styles[0].name, named[0].name);
    assert_eq!(
        st_final[0].1.cell_styles[0].num_fmt_code.as_deref(),
        Some("#,##0.0")
    );
    assert_eq!(
        st_final[0].1.cell_styles[0].font_name.as_deref(),
        Some("Malgun Gothic")
    );
    assert_eq!(st_final[0].1.cell_styles[1].builtin_id, Some(26));
    assert_eq!(st_final[0].1.cell_styles[1].parts, PART_FILL | PART_FONT);
    assert_eq!(st_final[0].1.cells.get(&(0, 0)).unwrap().cell_style, 1);
}

#[test]
fn parses_external_odf_sparklines_and_named_styles_without_eo_attrs() {
    let base = OdfCodec::pack_ods_multi_styled(
        &[("Sheet1".to_string(), vec![(0, 0, "10".to_string())])],
        &[SheetStyling::default()],
    )
    .expect("base ods");

    // External ODF styles.xml with named styles (no eo:* attrs, direct style:display-name).
    let ext_styles = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" office:version="1.3">
  <office:styles>
    <style:style style:name="Default" style:family="table-cell"/>
    <style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="table-cell">
      <style:table-cell-properties fo:background-color="#d9e1f2"/>
      <style:text-properties fo:font-weight="bold" fo:font-size="14pt" fo:color="#1f4e79"/>
    </style:style>
  </office:styles>
</office:document-styles>"##;

    // External content.xml:
    // - Cell A1 directly uses table:style-name="Heading_20_1"
    // - Cell B1 uses automatic style ce1 inheriting from Heading_20_1 with italic override
    // - ODF calcext sparklines with mm line-width and $Sheet1.$A$1:$E$1 syntax
    let ext_content = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" office:version="1.3">
  <office:automatic-styles>
    <style:style style:name="ce1" style:family="table-cell" style:parent-style-name="Heading_20_1">
      <style:text-properties fo:font-style="italic"/>
    </style:style>
  </office:automatic-styles>
  <office:body><office:spreadsheet>
    <table:table table:name="Sheet1">
      <table:table-row>
        <table:table-cell table:style-name="Heading_20_1" office:value-type="string"><text:p>Title</text:p></table:table-cell>
        <table:table-cell table:style-name="ce1" office:value-type="string"><text:p>Sub</text:p></table:table-cell>
      </table:table-row>
      <calcext:sparkline-groups>
        <calcext:sparkline-group calcext:id="g1" calcext:type="column" calcext:line-width="0.3528mm" calcext:display-empty-cells-as="gap" calcext:high="true" calcext:color-series="#224488">
          <calcext:sparklines>
            <calcext:sparkline calcext:cell-address="$Sheet1.$F$2" calcext:data-range="$Sheet1.$A$2:$E$2"/>
          </calcext:sparklines>
        </calcext:sparkline-group>
      </calcext:sparkline-groups>
    </table:table>
  </office:spreadsheet></office:body>
</office:document-content>"##;

    let patched = replace_part(
        &replace_part(&base, "styles.xml", ext_styles),
        "content.xml",
        ext_content,
    );
    let (_, back) = OdfCodec::unpack_ods_with_styling(&patched).expect("unpack external ods");
    let st = &back[0].1;

    assert_eq!(st.cell_styles.len(), 1);
    assert_eq!(st.cell_styles[0].name, "Heading 1");
    assert_eq!(st.cell_styles[0].parts, ALL_PARTS);
    assert_eq!(st.cell_styles[0].builtin_id, None);

    let a1 = st.cells.get(&(0, 0)).expect("A1 direct named style");
    assert_eq!(a1.cell_style, 1);
    assert!(a1.bold);
    assert_eq!(a1.fill, Some(0xD9_E1_F2));
    assert_eq!(a1.font_color, Some(0x1F_4E_79));
    assert_eq!(a1.size_pt, Some(14.0));

    let b1 = st.cells.get(&(0, 1)).expect("B1 inherited named style");
    assert_eq!(b1.cell_style, 1);
    assert!(b1.bold && b1.italic);
    assert_eq!(b1.fill, Some(0xD9_E1_F2));

    assert_eq!(st.sparklines.groups.len(), 1);
    let grp = &st.sparklines.groups[0];
    assert_eq!(grp.kind, SparklineKind::Column);
    assert!((grp.line_weight - 1.0).abs() < 0.01);
    assert_eq!(grp.empty_cells, EmptyCells::Gap);
    assert!(grp.high);
    assert_eq!(grp.colors.series, 0x22_44_88);
    assert_eq!(grp.sparklines.len(), 1);
    assert_eq!((grp.sparklines[0].row, grp.sparklines[0].col), (1, 5));
    assert_eq!(grp.sparklines[0].data, "Sheet1!$A$2:$E$2");
}

#[test]
fn direct_named_style_works_even_without_automatic_styles_block() {
    let base = OdfCodec::pack_ods_multi_styled(
        &[("Sheet1".to_string(), vec![(0, 0, "X".to_string())])],
        &[SheetStyling::default()],
    )
    .expect("base ods");
    let ext_styles = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.2">
  <office:styles>
    <style:style style:name="Accent" style:family="table-cell"><style:table-cell-properties fo:background-color="#ff0000"/></style:style>
  </office:styles>
</office:document-styles>"##;
    let ext_content = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" office:version="1.2">
  <office:body><office:spreadsheet><table:table table:name="Sheet1">
    <table:table-row><table:table-cell table:style-name="Accent" office:value-type="string"><text:p>X</text:p></table:table-cell></table:table-row>
  </table:table></office:spreadsheet></office:body>
</office:document-content>"#;
    let patched = replace_part(
        &replace_part(&base, "styles.xml", ext_styles),
        "content.xml",
        ext_content,
    );
    let (_, back) = OdfCodec::unpack_ods_with_styling(&patched).expect("unpack");
    assert_eq!(back[0].1.cell_styles.len(), 1);
    let a1 = back[0].1.cells.get(&(0, 0)).expect("A1");
    assert_eq!(a1.cell_style, 1);
    assert_eq!(a1.fill, Some(0xFF_00_00));
}

#[test]
fn ods_write_fails_closed_on_hostile_sparklines_and_cell_styles() {
    let sheets = vec![("Sheet1".to_string(), vec![(0, 0, "1".to_string())])];

    // 1. Off-sheet sparkline cell
    let mut off = SheetStyling::default();
    off.sparklines.groups.push(SparklineGroup {
        sparklines: vec![Sparkline {
            data: "Sheet1!A1:B1".to_string(),
            row: 0,
            col: OdfCodec::MAX_COLS + 1,
        }],
        ..SparklineGroup::default()
    });
    assert!(OdfCodec::pack_ods_multi_styled(&sheets, &[off]).is_err());

    // 2. Non-bounded data ref (whole column)
    let mut whole_col = SheetStyling::default();
    whole_col.sparklines.groups.push(SparklineGroup {
        sparklines: vec![Sparkline {
            data: "Sheet1!A:A".to_string(),
            row: 0,
            col: 1,
        }],
        ..SparklineGroup::default()
    });
    assert!(OdfCodec::pack_ods_multi_styled(&sheets, &[whole_col]).is_err());

    // 3. NaN manual bound
    let mut nan_bound = SheetStyling::default();
    nan_bound.sparklines.groups.push(SparklineGroup {
        min: AxisBound::Custom(f64::NAN),
        sparklines: vec![Sparkline {
            data: "Sheet1!A1:B1".to_string(),
            row: 0,
            col: 1,
        }],
        ..SparklineGroup::default()
    });
    assert!(OdfCodec::pack_ods_multi_styled(&sheets, &[nan_bound]).is_err());

    // 4. Dangling cell_style ref
    let mut dangling = SheetStyling::default();
    dangling.cells.insert(
        (0, 0),
        CellStyle {
            cell_style: 1,
            ..CellStyle::default()
        },
    );
    assert!(OdfCodec::pack_ods_multi_styled(&sheets, &[dangling]).is_err());

    // 5. Duplicate named style (case-insensitive)
    let dup = SheetStyling {
        cell_styles: Arc::new(vec![
            NamedCellStyle {
                name: "Good".to_string(),
                parts: ALL_PARTS,
                ..NamedCellStyle::default()
            },
            NamedCellStyle {
                name: "good".to_string(),
                parts: ALL_PARTS,
                ..NamedCellStyle::default()
            },
        ]),
        ..SheetStyling::default()
    };
    assert!(OdfCodec::pack_ods_multi_styled(&sheets, &[dup]).is_err());
}

#[test]
fn ods_read_caps_hostile_sparklines_and_named_styles_without_failing_sheet() {
    let base = OdfCodec::pack_ods_multi_styled(
        &[
            ("Sheet1".to_string(), vec![(0, 0, "1".to_string())]),
            ("Sheet2".to_string(), vec![(0, 0, "2".to_string())]),
        ],
        &[SheetStyling::default(), SheetStyling::default()],
    )
    .expect("base ods");

    // Sheet1: 4 hostile groups + 2 valid groups -> exact 4 rejected, 2 kept.
    let one_valid_s1 = r#"<calcext:sparkline-group calcext:id="ok" calcext:type="line"><calcext:sparklines><calcext:sparkline calcext:cell-address="Sheet1.B1" calcext:data-range="Sheet1.A1:Sheet1.A3"/></calcext:sparklines></calcext:sparkline-group>"#;
    let hostile_s1 = format!(
        concat!(
            "<calcext:sparkline-groups>",
            r#"<calcext:sparkline-group calcext:id="bad1" calcext:type="radar"><calcext:sparklines><calcext:sparkline calcext:cell-address="Sheet1.B2" calcext:data-range="Sheet1.A1:Sheet1.A3"/></calcext:sparklines></calcext:sparkline-group>"#,
            r#"<calcext:sparkline-group calcext:id="bad2" calcext:line-width="-5pt"><calcext:sparklines><calcext:sparkline calcext:cell-address="Sheet1.B3" calcext:data-range="Sheet1.A1:Sheet1.A3"/></calcext:sparklines></calcext:sparkline-group>"#,
            r#"<calcext:sparkline-group calcext:id="bad3" calcext:min-axis-type="custom" calcext:manual-min="NaN"><calcext:sparklines><calcext:sparkline calcext:cell-address="Sheet1.B4" calcext:data-range="Sheet1.A1:Sheet1.A3"/></calcext:sparklines></calcext:sparkline-group>"#,
            r#"<calcext:sparkline-group calcext:id="bad4"><calcext:sparklines><calcext:sparkline calcext:cell-address="Sheet1.B5" calcext:data-range="Sheet1.A:Sheet1.A"/></calcext:sparklines></calcext:sparkline-group>"#,
            "{}{}",
            "</calcext:sparkline-groups>"
        ),
        one_valid_s1, one_valid_s1
    );
    // Sheet2: over-budget valid groups -> capped at MAX_SPARKLINE_GROUPS_PER_SHEET.
    let one_valid_s2 = r#"<calcext:sparkline-group calcext:id="ok" calcext:type="line"><calcext:sparklines><calcext:sparkline calcext:cell-address="Sheet2.B1" calcext:data-range="Sheet2.A1:Sheet2.A3"/></calcext:sparklines></calcext:sparkline-group>"#;
    let over_cap_s2 = format!(
        "<calcext:sparkline-groups>{}</calcext:sparkline-groups>",
        one_valid_s2.repeat(MAX_SPARKLINE_GROUPS_PER_SHEET + 5)
    );
    let raw_content = zip_part(&base, "content.xml");
    let first_end = raw_content.find("</table:table>").expect("sheet1 end");
    let second_end = raw_content.rfind("</table:table>").expect("sheet2 end");
    assert_ne!(first_end, second_end);
    let content = format!(
        "{}{}{}{}{}",
        &raw_content[..first_end],
        hostile_s1,
        &raw_content[first_end..second_end],
        over_cap_s2,
        &raw_content[second_end..]
    );

    // Hostile styles.xml: reserved/duplicate/invalid-builtin/invalid-parts + over MAX_CELL_STYLES.
    let mut style_entries = String::from(concat!(
        r#"<style:style style:name="Default" style:family="table-cell"/>"#,
        r#"<style:style style:name="Normal" style:family="table-cell"/>"#,
        r#"<style:style style:name="bad_hlink" style:display-name="HL" style:family="table-cell" eo:builtin-id="8"/>"#,
        r#"<style:style style:name="bad_parts" style:display-name="BP" style:family="table-cell" eo:style-parts="255"/>"#,
        r#"<style:style style:name="dup1" style:display-name="Dup" style:family="table-cell"/>"#,
        r#"<style:style style:name="dup2" style:display-name="dup" style:family="table-cell"/>"#,
    ));
    for i in 0..(MAX_CELL_STYLES + 25) {
        style_entries.push_str(&format!(
            r#"<style:style style:name="s{i}" style:display-name="Style {i}" style:family="table-cell"/>"#
        ));
    }
    let hostile_styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:eo="urn:easyoffice:xmlns:sheet:1.0" office:version="1.2"><office:styles>{style_entries}</office:styles></office:document-styles>"#
    );

    let patched = replace_part(
        &replace_part(&base, "content.xml", &content),
        "styles.xml",
        &hostile_styles,
    );
    let (_, back) = OdfCodec::unpack_ods_with_styling(&patched).expect("hostile ods still opens");
    assert_eq!(back[0].1.sparklines.groups.len(), 2);
    // 3 malformed groups + 1 malformed sparkline item + 1 empty-after-rejection group (matches XLSX).
    assert_eq!(back[0].1.sparklines.rejected, 5);
    assert_eq!(
        back[1].1.sparklines.groups.len(),
        MAX_SPARKLINE_GROUPS_PER_SHEET
    );
    assert!(back[1].1.sparklines.rejected >= 1);
    assert_eq!(back[0].1.cell_styles.len(), MAX_CELL_STYLES);
    assert!(back[0]
        .1
        .cell_styles
        .iter()
        .all(|s| s.name != "Normal" && s.name != "HL" && s.name != "BP"));
}

#[test]
fn unused_named_styles_do_not_exhaust_font_or_numfmt_tables() {
    let base = OdfCodec::pack_ods_multi_styled(
        &[("Sheet1".to_string(), vec![(0, 0, "1234.5".to_string())])],
        &[SheetStyling::default()],
    )
    .expect("base ods");

    // 600 unused named styles (exceeds MAX_FONTS=512 and MAX_NUM_FMTS=512), each with its own
    // custom font and number format. Real cells in content.xml must still keep their own font/format.
    let mut style_entries = String::new();
    for i in 0..600 {
        style_entries.push_str(&format!(
            concat!(
                r#"<number:number-style style:name="nf{i}"><number:number number:decimal-places="2"/><number:text> U{i}</number:text></number:number-style>"#,
                r#"<style:style style:name="unused{i}" style:display-name="Unused {i}" style:family="table-cell" style:data-style-name="nf{i}"><style:text-properties fo:font-family="UnusedFont{i}"/></style:style>"#
            ),
            i = i
        ));
    }
    let ext_styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" office:version="1.3"><office:styles>{style_entries}</office:styles></office:document-styles>"#
    );
    let ext_content = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" office:version="1.3">
  <office:automatic-styles>
    <number:number-style style:name="Nreal"><number:number number:decimal-places="2" number:grouping="true"/></number:number-style>
    <style:style style:name="ce_real" style:family="table-cell" style:data-style-name="Nreal">
      <style:text-properties fo:font-family="'Malgun Gothic'"/>
    </style:style>
  </office:automatic-styles>
  <office:body><office:spreadsheet><table:table table:name="Sheet1">
    <table:table-row><table:table-cell table:style-name="ce_real" office:value-type="float" office:value="1234.5"><text:p>1234.5</text:p></table:table-cell></table:table-row>
  </table:table></office:spreadsheet></office:body>
</office:document-content>"#;

    let patched = replace_part(
        &replace_part(&base, "styles.xml", &ext_styles),
        "content.xml",
        ext_content,
    );
    let (_, back) = OdfCodec::unpack_ods_with_styling(&patched).expect("unpack");
    let st = &back[0].1;
    assert_eq!(st.cell_styles.len(), 600);
    assert_eq!(st.fonts_rejected, 0);
    assert_eq!(st.num_fmts_rejected, 0);
    let a1 = st.cells.get(&(0, 0)).expect("A1");
    assert_eq!(
        easyoffice_formats::resolve_font_name(a1.font, &st.fonts),
        Some("Malgun Gothic")
    );
    assert_eq!(
        easyoffice_formats::resolve_code(a1.num_fmt, &st.num_fmts),
        Some("#,##0.00")
    );
}

#[test]
fn ods_handles_multilevel_inheritance_self_closing_auto_styles_office_data_styles_and_asian_fonts()
{
    let base = OdfCodec::pack_ods_multi_styled(
        &[("Sheet1".to_string(), vec![(0, 0, "1".to_string())])],
        &[SheetStyling::default()],
    )
    .expect("base ods");

    let ext_styles = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" office:version="1.3">
  <office:styles>
    <number:number-style style:name="N104"><number:number number:decimal-places="1" number:grouping="true"/></number:number-style>
    <style:style style:name="HeadingBase" style:display-name="Heading Base" style:family="table-cell">
      <style:table-cell-properties fo:background-color="#e8f0fe"/>
      <style:text-properties fo:font-weight="bold" style:font-family-asian="'맑은 고딕'"/>
    </style:style>
    <style:style style:name="HeadingSub" style:display-name="Heading Sub" style:family="table-cell" style:parent-style-name="HeadingBase">
      <style:text-properties fo:font-size="16pt"/>
    </style:style>
    <style:style style:name="CycleA" style:family="table-cell" style:parent-style-name="CycleB"><style:text-properties fo:color="#112233"/></style:style>
    <style:style style:name="CycleB" style:family="table-cell" style:parent-style-name="CycleA"><style:text-properties fo:font-style="italic"/></style:style>
  </office:styles>
</office:document-styles>"##;

    let ext_content = r##"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.3">
  <office:automatic-styles>
    <style:style style:name="ce_self" style:family="table-cell" style:parent-style-name="HeadingSub" style:data-style-name="N104"/>
    <style:style style:name="ce_chain" style:family="table-cell" style:parent-style-name="ce_self">
      <style:text-properties fo:font-style="italic"/>
    </style:style>
  </office:automatic-styles>
  <office:body><office:spreadsheet><table:table table:name="Sheet1">
    <table:table-row>
      <table:table-cell table:style-name="ce_self" office:value-type="float" office:value="12.3"><text:p>12.3</text:p></table:table-cell>
      <table:table-cell table:style-name="ce_chain" office:value-type="float" office:value="45.6"><text:p>45.6</text:p></table:table-cell>
      <table:table-cell table:style-name="CycleA" office:value-type="string"><text:p>loop</text:p></table:table-cell>
    </table:table-row>
  </table:table></office:spreadsheet></office:body>
</office:document-content>"##;

    let patched = replace_part(
        &replace_part(&base, "styles.xml", ext_styles),
        "content.xml",
        ext_content,
    );
    let (_, back) = OdfCodec::unpack_ods_with_styling(&patched).expect("unpack");
    let st = &back[0].1;

    let sub = st
        .cell_styles
        .iter()
        .find(|s| s.name == "Heading Sub")
        .expect("Heading Sub");
    assert!(sub.style.bold, "inherited bold from HeadingBase");
    assert_eq!(sub.style.fill, Some(0xE8_F0_FE));
    assert_eq!(sub.style.size_pt, Some(16.0));
    assert_eq!(sub.font_name.as_deref(), Some("맑은 고딕"));

    let a1 = st.cells.get(&(0, 0)).expect("A1 self-closing auto style");
    assert!(a1.bold && !a1.italic);
    assert_eq!(a1.fill, Some(0xE8_F0_FE));
    assert_eq!(a1.size_pt, Some(16.0));
    assert_eq!(
        easyoffice_formats::resolve_font_name(a1.font, &st.fonts),
        Some("맑은 고딕")
    );
    assert_eq!(
        easyoffice_formats::resolve_code(a1.num_fmt, &st.num_fmts),
        Some("#,##0.0")
    );

    let b1 = st.cells.get(&(0, 1)).expect("B1 chained auto style");
    assert!(b1.bold && b1.italic);
    assert_eq!(b1.fill, Some(0xE8_F0_FE));
    assert_eq!(
        easyoffice_formats::resolve_code(b1.num_fmt, &st.num_fmts),
        Some("#,##0.0")
    );

    let c1 = st.cells.get(&(0, 2)).expect("C1 cyclic named style");
    assert_eq!(c1.font_color, Some(0x11_22_33));
}

#[test]
fn ods_sparklines_quote_special_sheet_names_and_reject_cross_sheet_or_bad_date_axis() {
    let sheets = vec![
        ("2026".to_string(), vec![(0, 0, "1".to_string())]),
        ("Q1.2:O'Neil".to_string(), vec![(0, 0, "2".to_string())]),
    ];
    let s0 = SheetStyling {
        sparklines: SheetSparklines {
            groups: vec![SparklineGroup {
                date_axis: Some("'2026'!$A$1:$C$1".to_string()),
                sparklines: vec![Sparkline {
                    data: "'Q1.2:O''Neil'!$A$1:$C$1".to_string(),
                    row: 1,
                    col: 2,
                }],
                ..SparklineGroup::default()
            }],
            ..SheetSparklines::default()
        },
        ..SheetStyling::default()
    };
    let ods = OdfCodec::pack_ods_multi_styled(&sheets, &[s0.clone(), SheetStyling::default()])
        .expect("pack special sheet names");
    let content = zip_part(&ods, "content.xml");
    assert!(content.contains("calcext:cell-address=\"&apos;2026&apos;.C2\""));
    assert!(content.contains(
        "&apos;Q1.2:O&apos;&apos;Neil&apos;.$A$1:&apos;Q1.2:O&apos;&apos;Neil&apos;.$C$1"
    ));
    let (_, back) = OdfCodec::unpack_ods_with_styling(&ods).expect("unpack special sheet names");
    assert_eq!(back[0].1.sparklines, s0.sparklines);

    // Hostile cross-sheet cell-address, invalid date-axis range, and >1024 separate container blocks.
    let hostile_containers = format!(
        concat!(
            r#"<calcext:sparkline-groups><calcext:sparkline-group calcext:id="x1" calcext:type="line"><calcext:sparklines><calcext:sparkline calcext:cell-address="'Q1.2:O''Neil'.B1" calcext:data-range="'2026'.A1:'2026'.C1"/></calcext:sparklines></calcext:sparkline-group>"#,
            r#"<calcext:sparkline-group calcext:id="x2" calcext:date-axis="true" eo:date-axis-range="BAD!!REF"><calcext:sparklines><calcext:sparkline calcext:cell-address="'2026'.B2" calcext:data-range="'2026'.A1:'2026'.C1"/></calcext:sparklines></calcext:sparkline-group></calcext:sparkline-groups>"#,
            "{}"
        ),
        r#"<calcext:sparkline-groups><calcext:sparkline-group calcext:id="ok"><calcext:sparklines><calcext:sparkline calcext:cell-address="'2026'.B3" calcext:data-range="'2026'.A1:'2026'.C1"/></calcext:sparklines></calcext:sparkline-group></calcext:sparkline-groups>"#
            .repeat(MAX_SPARKLINE_GROUPS_PER_SHEET + 10)
    );
    let end = content.find("</table:table>").expect("table end");
    let patched_xml = format!(
        "{}{}{}",
        &content[..end],
        hostile_containers,
        &content[end..]
    );
    let patched = replace_part(&ods, "content.xml", &patched_xml);
    let (_, hostile_back) = OdfCodec::unpack_ods_with_styling(&patched).expect("unpack hostile");
    assert_eq!(
        hostile_back[0].1.sparklines.groups.len(),
        MAX_SPARKLINE_GROUPS_PER_SHEET
    );
    // x1 had cross-sheet cell-address rejected + empty group rejected, x2 had bad date-axis rejected,
    // plus overflow container rejection.
    assert!(hostile_back[0].1.sparklines.rejected >= 4);
}
