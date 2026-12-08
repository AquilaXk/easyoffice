//! Sheet chart axis formatting & data-label XLSX round-trip, PDF vector, and adversarial tests (`PD-419`).

use easyoffice_formats::{
    encode_sheet_pdf, inflate_zlib, ChartAnchor, ChartAxisBound, ChartFormatOptions, ChartKind,
    ChartLegendPos, ChartSeriesRef, EasyOfficeError, OdsUnpacked, OoxmlCodec, SheetChart,
    SheetStyling, ZipArchiveCodec, ZipSecurityPolicy,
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
                    combo_series: Vec::new(),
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
                    combo_series: Vec::new(),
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
            combo_series: Vec::new(),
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

fn assert_pdf_streams_have_no_nan_or_inf(pdf: &[u8], ctx: &str) {
    assert!(pdf.starts_with(b"%PDF-"), "{ctx}: invalid PDF header");
    let mut streams_checked = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = pdf[pos..].windows(6).position(|w| w == b"stream") {
        let mut start = pos + rel + 6;
        if pdf.get(start) == Some(&b'\r') {
            start += 1;
        }
        if pdf.get(start) == Some(&b'\n') {
            start += 1;
        } else {
            pos = start;
            continue;
        }
        let Some(end_rel) = pdf[start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let mut end = start + end_rel;
        while end > start && matches!(pdf[end - 1], b'\n' | b'\r') {
            end -= 1;
        }
        let raw_slice = &pdf[start..end];
        let decoded =
            inflate_zlib(raw_slice, 4 * 1024 * 1024).unwrap_or_else(|_| raw_slice.to_vec());
        let text = String::from_utf8_lossy(&decoded);
        streams_checked += 1;
        for tok in text.split(|c: char| {
            c.is_ascii_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '/')
        }) {
            let lower = tok.to_ascii_lowercase();
            assert!(
                !matches!(
                    lower.as_str(),
                    "nan"
                        | "-nan"
                        | "+nan"
                        | "inf"
                        | "-inf"
                        | "+inf"
                        | "infinity"
                        | "-infinity"
                        | "+infinity"
                ),
                "{ctx}: non-finite token `{tok}` found in PDF content stream:\n{text}"
            );
        }
        pos = start + end_rel + 9;
    }
    assert!(
        streams_checked > 0,
        "{ctx}: expected at least one PDF content stream to inspect"
    );
}

#[test]
fn overflowing_axis_bound_span_fails_closed_in_model_and_xlsx() {
    let overflow_pair = SheetChart {
        format: ChartFormatOptions {
            y_min: ChartAxisBound::new(-1e308),
            y_max: ChartAxisBound::new(1e308),
            ..ChartFormatOptions::default()
        },
        ..SheetChart::default()
    };
    assert!(
        !overflow_pair.format.within_bounds(),
        "y_max - y_min overflowing f64 must fail closed"
    );
    assert!(!overflow_pair.within_bounds());

    let max_overflow = SheetChart {
        format: ChartFormatOptions {
            y_min: ChartAxisBound::new(-f64::MAX),
            y_max: ChartAxisBound::new(f64::MAX),
            ..ChartFormatOptions::default()
        },
        ..SheetChart::default()
    };
    assert!(!max_overflow.format.within_bounds());

    // Valid large finite spans must still be accepted.
    let valid_large = ChartFormatOptions {
        y_min: ChartAxisBound::new(-5e307),
        y_max: ChartAxisBound::new(5e307),
        ..ChartFormatOptions::default()
    };
    assert!(valid_large.within_bounds());
    let valid_half = ChartFormatOptions {
        y_min: ChartAxisBound::new(-1e308),
        y_max: ChartAxisBound::new(0.0),
        ..ChartFormatOptions::default()
    };
    assert!(valid_half.within_bounds());

    // External XLSX with <c:max val="1e308"/><c:min val="-1e308"/> must fail closed on import.
    let sheets = sample_sheets();
    let baseline = SheetStyling {
        charts: vec![SheetChart {
            id: "c-ext".to_string(),
            kind: ChartKind::Column,
            title: "외부".to_string(),
            data_range: "A1:B4".to_string(),
            series: series_for(),
            format: ChartFormatOptions {
                y_min: ChartAxisBound::new(0.0),
                y_max: ChartAxisBound::new(300.0),
                ..ChartFormatOptions::default()
            },
            ..SheetChart::default()
        }],
        ..SheetStyling::default()
    };
    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&sheets, &[], &[baseline]).unwrap();
    let entries = ZipArchiveCodec::unpack(&xlsx, &ZipSecurityPolicy::default()).unwrap();
    let patched: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|e| {
            if e.path == "xl/charts/chart1.xml" {
                let xml = String::from_utf8(e.data)
                    .unwrap()
                    .replace("<c:max val=\"300\"/>", "<c:max val=\"1e308\"/>")
                    .replace("<c:min val=\"0\"/>", "<c:min val=\"-1e308\"/>");
                (e.path, xml.into_bytes())
            } else {
                (e.path, e.data)
            }
        })
        .collect();
    let hostile_xlsx = ZipArchiveCodec::pack(&patched).unwrap();
    let (_, unpacked) = OoxmlCodec::unpack_xlsx_with_styling(&hostile_xlsx).unwrap();
    assert!(
        unpacked[0].1.charts.is_empty(),
        "external XLSX chart with overflowing yMin/yMax span must fail closed"
    );

    // External XLSX with non-finite <c:min val="NaN"/> or <c:max val="1e999"/> must fail closed.
    for (label, min_val, max_val) in [
        ("nan_min", "NaN", "300"),
        ("inf_max", "0", "1e999"),
        ("garbage_min", "not-a-num", "300"),
    ] {
        let entries = ZipArchiveCodec::unpack(&xlsx, &ZipSecurityPolicy::default()).unwrap();
        let patched: Vec<(String, Vec<u8>)> = entries
            .into_iter()
            .map(|e| {
                if e.path == "xl/charts/chart1.xml" {
                    let xml = String::from_utf8(e.data)
                        .unwrap()
                        .replace(
                            "<c:max val=\"300\"/>",
                            &format!("<c:max val=\"{max_val}\"/>"),
                        )
                        .replace("<c:min val=\"0\"/>", &format!("<c:min val=\"{min_val}\"/>"));
                    (e.path, xml.into_bytes())
                } else {
                    (e.path, e.data)
                }
            })
            .collect();
        let bad_xlsx = ZipArchiveCodec::pack(&patched).unwrap();
        let (_, unpacked_bad) = OoxmlCodec::unpack_xlsx_with_styling(&bad_xlsx).unwrap();
        assert!(
            unpacked_bad[0].1.charts.is_empty(),
            "{label}: external XLSX chart with non-finite/invalid axis bound must fail closed"
        );
    }
}

#[test]
fn pdf_chart_extreme_bounds_and_cell_values_emit_no_nan_or_inf() {
    let normal_sheets = sample_sheets();
    let extreme_pos_sheets = vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분기".to_string()),
            (0, 1, "실적".to_string()),
            (1, 0, "1분기".to_string()),
            (1, 1, "5e307".to_string()),
            (2, 0, "2분기".to_string()),
            (2, 1, "1e308".to_string()),
        ],
    )];
    let extreme_neg_sheets = vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분기".to_string()),
            (0, 1, "실적".to_string()),
            (1, 0, "1분기".to_string()),
            (1, 1, "-1e308".to_string()),
            (2, 0, "2분기".to_string()),
            (2, 1, "-5e307".to_string()),
        ],
    )];
    let extreme_both_sheets = vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분기".to_string()),
            (0, 1, "실적".to_string()),
            (1, 0, "1분기".to_string()),
            (1, 1, "-1e308".to_string()),
            (2, 0, "2분기".to_string()),
            (2, 1, "1e308".to_string()),
        ],
    )];
    let extreme_pie_sheets = vec![(
        "매출".to_string(),
        vec![
            (0, 0, "분기".to_string()),
            (0, 1, "실적".to_string()),
            (1, 0, "1분기".to_string()),
            (1, 1, "1e308".to_string()),
            (2, 0, "2분기".to_string()),
            (2, 1, "1e308".to_string()),
        ],
    )];

    // Double-bound overflow fails closed even if passed directly to encode_sheet_pdf.
    let overflow_styling = SheetStyling {
        charts: vec![SheetChart {
            id: "c-overflow-pdf".to_string(),
            kind: ChartKind::Column,
            title: "오버플로".to_string(),
            data_range: "A1:B3".to_string(),
            series: series_for(),
            format: ChartFormatOptions {
                y_min: ChartAxisBound::new(-1e308),
                y_max: ChartAxisBound::new(1e308),
                ..ChartFormatOptions::default()
            },
            ..SheetChart::default()
        }],
        ..SheetStyling::default()
    };
    assert!(
        matches!(
            encode_sheet_pdf("오버플로", &normal_sheets, &[overflow_styling], &[]),
            Err(EasyOfficeError::ResourceBudgetExceeded(_))
        ),
        "encode_sheet_pdf must fail closed on overflowing yMin/yMax pair"
    );

    let cases = [
        (
            "single_min_extreme_pos_cell",
            extreme_pos_sheets.as_slice(),
            Some(-1e308),
            None,
        ),
        (
            "single_max_extreme_neg_cell",
            extreme_neg_sheets.as_slice(),
            None,
            Some(1e308),
        ),
        (
            "no_bounds_extreme_both_cells",
            extreme_both_sheets.as_slice(),
            None,
            None,
        ),
        (
            "finite_neg_span_extreme_pos_cell",
            extreme_pos_sheets.as_slice(),
            Some(-1e308),
            Some(0.0),
        ),
    ];

    for (label, sheets, y_min, y_max) in cases {
        for kind in [
            ChartKind::Column,
            ChartKind::Bar,
            ChartKind::Line,
            ChartKind::Scatter,
        ] {
            let chart = SheetChart {
                id: format!("c-{label}-{kind:?}"),
                kind,
                title: "극단값".to_string(),
                data_range: "A1:B3".to_string(),
                legend: ChartLegendPos::Right,
                anchor: ChartAnchor {
                    from_col: 0,
                    from_row: 5,
                    width_px: 360,
                    height_px: 220,
                    ..ChartAnchor::default()
                },
                series: vec![ChartSeriesRef {
                    name: "실적".to_string(),
                    name_ref: Some("매출!$B$1".to_string()),
                    categories_ref: Some("매출!$A$2:$A$3".to_string()),
                    values_ref: "매출!$B$2:$B$3".to_string(),
                }],
                format: ChartFormatOptions {
                    x_axis_title: "가로".to_string(),
                    y_axis_title: "세로".to_string(),
                    y_min: y_min.and_then(ChartAxisBound::new),
                    y_max: y_max.and_then(ChartAxisBound::new),
                    show_gridlines: true,
                    show_data_labels: true,
                    show_data_label_cat: false,
                    show_data_label_pct: false,
                    combo_series: Vec::new(),
                },
                ..SheetChart::default()
            };
            let styling = SheetStyling {
                charts: vec![chart],
                ..SheetStyling::default()
            };
            let pdf = encode_sheet_pdf("극단값", sheets, &[styling], &[]).expect("pdf");
            assert_pdf_streams_have_no_nan_or_inf(&pdf, &format!("{label}/{kind:?}"));
        }
    }

    // Pie chart with sum overflowing f64::MAX must normalize by max_val, draw real 50%/50% wedges,
    // and emit zero NaN/inf.
    let pie_styling = SheetStyling {
        charts: vec![SheetChart {
            id: "c-pie-overflow".to_string(),
            kind: ChartKind::Pie,
            title: "원형극단".to_string(),
            data_range: "A1:B3".to_string(),
            anchor: ChartAnchor {
                from_col: 0,
                from_row: 5,
                width_px: 360,
                height_px: 220,
                ..ChartAnchor::default()
            },
            series: vec![ChartSeriesRef {
                name: "실적".to_string(),
                name_ref: Some("매출!$B$1".to_string()),
                categories_ref: Some("매출!$A$2:$A$3".to_string()),
                values_ref: "매출!$B$2:$B$3".to_string(),
            }],
            format: ChartFormatOptions {
                show_data_labels: true,
                show_data_label_pct: true,
                ..ChartFormatOptions::default()
            },
            ..SheetChart::default()
        }],
        ..SheetStyling::default()
    };
    let pie_pdf =
        encode_sheet_pdf("원형극단", &extreme_pie_sheets, &[pie_styling], &[]).expect("pie pdf");
    assert_pdf_streams_have_no_nan_or_inf(&pie_pdf, "pie_overflow_sum");
    // Verify the normalized pie rendered actual wedge strokes ("h B Q") and 50% labels, not blank circle fallback.
    let mut pie_streams = String::new();
    let mut pos = 0usize;
    while let Some(rel) = pie_pdf[pos..].windows(6).position(|w| w == b"stream") {
        let mut start = pos + rel + 6;
        if pie_pdf.get(start) == Some(&b'\r') {
            start += 1;
        }
        if pie_pdf.get(start) == Some(&b'\n') {
            start += 1;
        } else {
            pos = start;
            continue;
        }
        let Some(end_rel) = pie_pdf[start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let mut end = start + end_rel;
        while end > start && matches!(pie_pdf[end - 1], b'\n' | b'\r') {
            end -= 1;
        }
        let decoded = inflate_zlib(&pie_pdf[start..end], 4 * 1024 * 1024)
            .unwrap_or_else(|_| pie_pdf[start..end].to_vec());
        pie_streams.push_str(&String::from_utf8_lossy(&decoded));
        pos = start + end_rel + 9;
    }
    assert!(
        pie_streams.matches(" h B Q").count() >= 2,
        "pie chart with [1e308, 1e308] must draw two normalized wedges, not a blank fallback circle"
    );
    assert!(
        pie_streams.contains("50%"),
        "pie chart with [1e308, 1e308] must emit 50% data labels"
    );
}
