//! Sheet chart axis formatting & data-label XLSX round-trip, PDF vector, and adversarial tests (`PD-419`).

use easyoffice_formats::{
    encode_sheet_pdf, ChartAnchor, ChartAxisBound, ChartFormatOptions, ChartKind, ChartLegendPos,
    ChartSeriesRef, OdsUnpacked, OoxmlCodec, SheetChart, SheetStyling, ZipArchiveCodec,
    ZipSecurityPolicy,
};

fn sample_sheets() -> Vec<OdsUnpacked> {
    vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분기".to_string()),
            (0, 1, "실적".to_string()),
            (1, 0, "1분기".to_string()),
            (1, 1, "120".to_string()),
            (2, 0, "2분기".to_string()),
            (2, 1, "180".to_string()),
            (3, 0, "3분기".to_string()),
            (3, 1, "240".to_string()),
        ],
    )]
}

fn series_for() -> Vec<ChartSeriesRef> {
    vec![ChartSeriesRef {
        name: "실적".to_string(),
        name_ref: Some("매출!$B$1".to_string()),
        categories_ref: Some("매출!$A$2:$A$4".to_string()),
        values_ref: "매출!$B$2:$B$4".to_string(),
    }]
}

#[test]
fn chart_axis_titles_bounds_gridlines_and_data_labels_round_trip_through_xlsx() {
    let sheets = sample_sheets();
    let styling = SheetStyling {
        charts: vec![
            SheetChart {
                id: "c-col".to_string(),
                kind: ChartKind::Column,
                title: "분기 실적".to_string(),
                data_range: "A1:B4".to_string(),
                legend: ChartLegendPos::Bottom,
                series: series_for(),
                format: ChartFormatOptions {
                    x_axis_title: "분기".to_string(),
                    y_axis_title: "매출(억)".to_string(),
                    y_min: ChartAxisBound::new(50.0),
                    y_max: ChartAxisBound::new(300.0),
                    show_gridlines: false,
                    show_data_labels: true,
                    show_data_label_cat: true,
                    show_data_label_pct: false,
                },
                ..SheetChart::default()
            },
            SheetChart {
                id: "c-bar".to_string(),
                kind: ChartKind::Bar,
                title: "가로 막대".to_string(),
                data_range: "A1:B4".to_string(),
                legend: ChartLegendPos::Right,
                series: series_for(),
                format: ChartFormatOptions {
                    x_axis_title: "금액".to_string(),
                    y_axis_title: "항목".to_string(),
                    y_min: ChartAxisBound::new(0.0),
                    y_max: ChartAxisBound::new(400.0),
                    show_gridlines: true,
                    show_data_labels: true,
                    show_data_label_cat: false,
                    show_data_label_pct: false,
                },
                ..SheetChart::default()
            },
            SheetChart {
                id: "c-pie".to_string(),
                kind: ChartKind::Pie,
                title: "구성비".to_string(),
                data_range: "A1:B4".to_string(),
                legend: ChartLegendPos::Right,
                series: series_for(),
                format: ChartFormatOptions {
                    show_data_labels: false,
                    show_data_label_cat: true,
                    show_data_label_pct: true,
                    ..ChartFormatOptions::default()
                },
                ..SheetChart::default()
            },
        ],
        ..SheetStyling::default()
    };

    let xlsx =
        OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], std::slice::from_ref(&styling)).unwrap();
    let entries = ZipArchiveCodec::unpack(&xlsx, &ZipSecurityPolicy::default()).unwrap();
    let chart1 = std::str::from_utf8(
        &entries
            .iter()
            .find(|e| e.path == "xl/charts/chart1.xml")
            .unwrap()
            .data,
    )
    .unwrap();
    // Verify OOXML schema ordering: <c:dLbls> after </c:ser> and before <c:axId>, <c:max> before <c:min>.
    assert!(chart1.find("</c:ser>").unwrap() < chart1.find("<c:dLbls>").unwrap());
    assert!(chart1.find("</c:dLbls>").unwrap() < chart1.find("<c:axId").unwrap());
    assert!(
        chart1.find("<c:max val=\"300\"/>").unwrap() < chart1.find("<c:min val=\"50\"/>").unwrap()
    );
    assert!(!chart1.contains("<c:majorGridlines"));

    let (_, unpacked_stylings) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).unwrap();
    let back = &unpacked_stylings[0].1.charts;
    assert_eq!(back.len(), 3);

    assert_eq!(back[0].format.x_axis_title, "분기");
    assert_eq!(back[0].format.y_axis_title, "매출(억)");
    assert_eq!(back[0].format.y_min.map(ChartAxisBound::get), Some(50.0));
    assert_eq!(back[0].format.y_max.map(ChartAxisBound::get), Some(300.0));
    assert!(!back[0].format.show_gridlines);
    assert!(back[0].format.show_data_labels);
    assert!(back[0].format.show_data_label_cat);
    assert!(!back[0].format.show_data_label_pct);

    assert_eq!(back[1].kind, ChartKind::Bar);
    assert_eq!(back[1].format.x_axis_title, "금액");
    assert_eq!(back[1].format.y_axis_title, "항목");
    assert!(back[1].format.show_gridlines);
    assert!(back[1].format.show_data_labels);

    assert_eq!(back[2].kind, ChartKind::Pie);
    assert!(!back[2].format.show_data_labels);
    assert!(back[2].format.show_data_label_cat);
    assert!(back[2].format.show_data_label_pct);

    // Vector PDF renders cleanly with axis titles, bounds, gridlines off, and data labels.
    let pdf = encode_sheet_pdf("차트서식", &sheets, &[styling], &[]).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn invalid_chart_format_bounds_fail_closed() {
    assert!(ChartAxisBound::new(f64::NAN).is_none());
    assert!(ChartAxisBound::new(f64::INFINITY).is_none());
    assert!(ChartAxisBound::new(f64::NEG_INFINITY).is_none());

    let inverted = SheetChart {
        format: ChartFormatOptions {
            y_min: ChartAxisBound::new(100.0),
            y_max: ChartAxisBound::new(50.0),
            ..ChartFormatOptions::default()
        },
        anchor: ChartAnchor::default(),
        ..SheetChart::default()
    };
    assert!(!inverted.within_bounds());

    let equal = SheetChart {
        format: ChartFormatOptions {
            y_min: ChartAxisBound::new(10.0),
            y_max: ChartAxisBound::new(10.0),
            ..ChartFormatOptions::default()
        },
        ..SheetChart::default()
    };
    assert!(!equal.within_bounds());

    let oversize = SheetChart {
        format: ChartFormatOptions {
            x_axis_title: "가".repeat(200),
            ..ChartFormatOptions::default()
        },
        ..SheetChart::default()
    };
    assert!(!oversize.within_bounds());
}

#[test]
fn pdf_chart_renders_data_labels_and_clamps_bounds_for_all_chart_kinds() {
    let sheets = vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분류".to_string()),
            (0, 1, "값".to_string()),
            (1, 0, "1".to_string()),
            (1, 1, "-40".to_string()),
            (2, 0, "2".to_string()),
            (2, 1, "75".to_string()),
            (3, 0, "3".to_string()),
            (3, 1, "150".to_string()),
        ],
    )];
    let pie_sheets = vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분류".to_string()),
            (0, 1, "값".to_string()),
            (1, 0, "A".to_string()),
            (1, 1, "25".to_string()),
            (2, 0, "B".to_string()),
            (2, 1, "75".to_string()),
        ],
    )];
    let mk = |kind: ChartKind, pct: bool| SheetChart {
        id: format!("c-{kind:?}"),
        kind,
        title: "차트".to_string(),
        data_range: "A1:B4".to_string(),
        legend: ChartLegendPos::Right,
        anchor: ChartAnchor {
            from_col: 0,
            from_row: 5,
            width_px: 360,
            height_px: 220,
            ..ChartAnchor::default()
        },
        series: series_for(),
        format: ChartFormatOptions {
            x_axis_title: "가로".to_string(),
            y_axis_title: "세로".to_string(),
            y_min: ChartAxisBound::new(0.0),
            y_max: ChartAxisBound::new(100.0),
            show_gridlines: true,
            show_data_labels: true,
            show_data_label_cat: pct,
            show_data_label_pct: pct,
        },
        ..SheetChart::default()
    };

    for kind in [
        ChartKind::Column,
        ChartKind::Bar,
        ChartKind::Line,
        ChartKind::Scatter,
    ] {
        let mut s_no = SheetStyling {
            charts: vec![mk(kind, false)],
            ..SheetStyling::default()
        };
        s_no.charts[0].format.show_data_labels = false;
        let s_yes = SheetStyling {
            charts: vec![mk(kind, false)],
            ..SheetStyling::default()
        };
        let pdf_no = encode_sheet_pdf("차트", &sheets, &[s_no], &[]).expect("pdf without labels");
        let pdf_yes = encode_sheet_pdf("차트", &sheets, &[s_yes], &[]).expect("pdf with labels");
        assert!(
            pdf_yes.len() > pdf_no.len(),
            "{kind:?} PDF must emit data label drawing ops"
        );
    }

    let mut pie_no = SheetStyling {
        charts: vec![mk(ChartKind::Pie, false)],
        ..SheetStyling::default()
    };
    pie_no.charts[0].series[0].categories_ref = Some("매출!$A$2:$A$3".to_string());
    pie_no.charts[0].series[0].values_ref = "매출!$B$2:$B$3".to_string();
    pie_no.charts[0].format.show_data_labels = false;
    let mut pie_yes = pie_no.clone();
    pie_yes.charts[0].format.show_data_labels = true;
    pie_yes.charts[0].format.show_data_label_cat = true;
    pie_yes.charts[0].format.show_data_label_pct = true;
    let pdf_pie_no =
        encode_sheet_pdf("원형", &pie_sheets, &[pie_no], &[]).expect("pie pdf no labels");
    let pdf_pie_yes =
        encode_sheet_pdf("원형", &pie_sheets, &[pie_yes], &[]).expect("pie pdf with labels");
    assert!(
        pdf_pie_yes.len() > pdf_pie_no.len(),
        "Pie PDF must emit value+category+percent data labels"
    );
}
