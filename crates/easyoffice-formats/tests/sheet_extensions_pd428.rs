use easyoffice_formats::{
    encode_sheet_pdf, AxisBound, EmptyCells, OdfCodec, SheetPage, SheetStyling, Sparkline,
    SparklineColors, SparklineGroup, SparklineKind,
};

#[test]
fn ods_manual_row_and_column_page_breaks_roundtrip() {
    let mut styling = SheetStyling {
        page: SheetPage {
            row_breaks: vec![2, 5],
            col_breaks: vec![1, 4],
            ..SheetPage::default()
        },
        ..SheetStyling::default()
    };
    styling.columns.insert(1, 120);
    let cells = vec![
        (0, 0, "Header".to_string()),
        (2, 0, "Page2".to_string()),
        (5, 4, "Page3".to_string()),
    ];
    let bytes = OdfCodec::pack_ods_multi_styled(&[("Sheet1".to_string(), cells)], &[styling])
        .expect("pack ODS with breaks");
    let (_, stylings) = OdfCodec::unpack_ods_with_styling(&bytes).expect("unpack ODS with breaks");
    assert_eq!(stylings.len(), 1);
    assert_eq!(stylings[0].1.page.row_breaks, vec![2, 5]);
    assert_eq!(stylings[0].1.page.col_breaks, vec![1, 4]);
    assert_eq!(stylings[0].1.columns.get(&1), Some(&120));
}

#[test]
fn pdf_renders_line_column_and_winloss_sparklines() {
    let mut styling = SheetStyling::default();
    styling.sparklines.groups.push(SparklineGroup {
        kind: SparklineKind::Line,
        line_weight: 1.0,
        empty_cells: EmptyCells::Zero,
        display_hidden: false,
        markers: true,
        high: true,
        low: true,
        first: false,
        last: false,
        negative: false,
        display_x_axis: true,
        right_to_left: false,
        min: AxisBound::Individual,
        max: AxisBound::Individual,
        date_axis: None,
        colors: SparklineColors::default(),
        sparklines: vec![Sparkline {
            data: "Sheet1!A1:D1".to_string(),
            row: 0,
            col: 4,
        }],
    });
    styling.sparklines.groups.push(SparklineGroup {
        kind: SparklineKind::Column,
        line_weight: 0.75,
        empty_cells: EmptyCells::Gap,
        display_hidden: false,
        markers: false,
        high: true,
        low: false,
        first: false,
        last: false,
        negative: true,
        display_x_axis: false,
        right_to_left: false,
        min: AxisBound::Group,
        max: AxisBound::Group,
        date_axis: None,
        colors: SparklineColors::default(),
        sparklines: vec![Sparkline {
            data: "Sheet1!A2:D2".to_string(),
            row: 1,
            col: 4,
        }],
    });
    styling.sparklines.groups.push(SparklineGroup {
        kind: SparklineKind::WinLoss,
        line_weight: 0.75,
        empty_cells: EmptyCells::Span,
        display_hidden: false,
        markers: false,
        high: false,
        low: false,
        first: false,
        last: false,
        negative: true,
        display_x_axis: false,
        right_to_left: false,
        min: AxisBound::Individual,
        max: AxisBound::Individual,
        date_axis: None,
        colors: SparklineColors::default(),
        sparklines: vec![Sparkline {
            data: "Sheet1!A2:D2".to_string(),
            row: 2,
            col: 4,
        }],
    });
    let cells = vec![
        (0, 0, "10".to_string()),
        (0, 1, "-5".to_string()),
        (0, 2, "25".to_string()),
        (0, 3, "15".to_string()),
        (1, 0, "3".to_string()),
        (1, 1, "-2".to_string()),
        (1, 2, "8".to_string()),
        (1, 3, "-4".to_string()),
    ];
    let pdf_without = encode_sheet_pdf(
        "SparkTest",
        &[("Sheet1".to_string(), cells.clone())],
        &[SheetStyling::default()],
        &[],
    )
    .expect("pdf baseline");
    let pdf_with = encode_sheet_pdf(
        "SparkTest",
        &[("Sheet1".to_string(), cells)],
        &[styling],
        &[],
    )
    .expect("pdf with sparklines");
    assert!(pdf_with.starts_with(b"%PDF-1."));
    assert!(
        pdf_with.len() > pdf_without.len(),
        "PDF with sparklines ({}) should include vector paths beyond baseline ({})",
        pdf_with.len(),
        pdf_without.len()
    );
}

#[test]
fn pdf_line_sparkline_paints_negative_marker_color() {
    let mut styling = SheetStyling::default();
    let colors = SparklineColors {
        series: 0x11_22_33,
        negative: 0xFE_01_02,
        ..SparklineColors::default()
    };
    styling.sparklines.groups.push(SparklineGroup {
        kind: SparklineKind::Line,
        line_weight: 0.75,
        empty_cells: EmptyCells::Zero,
        display_hidden: false,
        markers: false,
        high: false,
        low: false,
        first: false,
        last: false,
        negative: true,
        display_x_axis: false,
        right_to_left: false,
        min: AxisBound::Individual,
        max: AxisBound::Individual,
        date_axis: None,
        colors,
        sparklines: vec![Sparkline {
            data: "Sheet1!A1:D1".to_string(),
            row: 1,
            col: 4,
        }],
    });
    let cells = vec![
        (0, 0, "10".to_string()),
        (0, 1, "-5".to_string()),
        (0, 2, "25".to_string()),
        (0, 3, "15".to_string()),
    ];
    let pdf_no_neg = {
        let mut s = styling.clone();
        s.sparklines.groups[0].negative = false;
        encode_sheet_pdf(
            "NegTest",
            &[("Sheet1".to_string(), cells.clone())],
            &[s],
            &[],
        )
        .expect("pdf without negative markers")
    };
    let pdf_with_neg =
        encode_sheet_pdf("NegTest", &[("Sheet1".to_string(), cells)], &[styling], &[])
            .expect("pdf with negative markers");
    assert!(
        pdf_with_neg.len() > pdf_no_neg.len(),
        "line sparkline with negative=true ({}) must emit negative marker beyond negative=false ({})",
        pdf_with_neg.len(),
        pdf_no_neg.len()
    );
}
