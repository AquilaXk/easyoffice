//! 콤보 차트 계열 전체 유형(세로 막대·꺾은선·영역) 및 보조 축 XLSX 왕복·Fail-Closed 시험(PD-476).

use easyoffice_formats::{
    ChartAnchor, ChartFormatOptions, ChartKind, ChartLegendPos, ChartSeriesRef, ComboSeriesKind,
    ComboSeriesSpec, OdsUnpacked, OoxmlCodec, SheetChart, SheetStyling, MAX_SERIES_PER_CHART,
};

fn sample_sheet() -> OdsUnpacked {
    (
        "Sheet1".to_string(),
        vec![
            (0, 0, "월".into()),
            (0, 1, "매출".into()),
            (0, 2, "비용".into()),
            (0, 3, "이익률".into()),
            (0, 4, "누적".into()),
            (1, 0, "1월".into()),
            (1, 1, "100".into()),
            (1, 2, "60".into()),
            (1, 3, "0.4".into()),
            (1, 4, "100".into()),
            (2, 0, "2월".into()),
            (2, 1, "150".into()),
            (2, 2, "90".into()),
            (2, 3, "0.4".into()),
            (2, 4, "250".into()),
            (3, 0, "3월".into()),
            (3, 1, "200".into()),
            (3, 2, "110".into()),
            (3, 3, "0.45".into()),
            (3, 4, "450".into()),
        ],
    )
}

fn series_ref(name: &str, col: char) -> ChartSeriesRef {
    ChartSeriesRef {
        name: name.to_string(),
        name_ref: Some(format!("Sheet1!${col}$1")),
        categories_ref: Some("Sheet1!$A$2:$A$4".to_string()),
        values_ref: format!("Sheet1!${col}$2:${col}$4"),
    }
}

#[test]
fn combo_chart_all_series_and_secondary_axis_roundtrip_xlsx() {
    let sheet = sample_sheet();
    let specs = vec![
        ComboSeriesSpec {
            kind: ComboSeriesKind::Column,
            secondary_axis: false,
        },
        ComboSeriesSpec {
            kind: ComboSeriesKind::Column,
            secondary_axis: false,
        },
        ComboSeriesSpec {
            kind: ComboSeriesKind::Line,
            secondary_axis: true,
        },
        ComboSeriesSpec {
            kind: ComboSeriesKind::Area,
            secondary_axis: false,
        },
    ];
    let chart = SheetChart {
        id: "chart-combo-1".to_string(),
        kind: ChartKind::Combo,
        title: "매출·비용·이익률·누적".to_string(),
        alt: "복합 차트".to_string(),
        data_range: "A1:E4".to_string(),
        switch_row_col: false,
        legend: ChartLegendPos::Bottom,
        anchor: ChartAnchor::default(),
        series: vec![
            series_ref("매출", 'B'),
            series_ref("비용", 'C'),
            series_ref("이익률", 'D'),
            series_ref("누적", 'E'),
        ],
        format: ChartFormatOptions {
            combo_series: specs.clone(),
            ..ChartFormatOptions::default()
        },
        pivot_source: None,
    };
    let mut styling = SheetStyling::default();
    styling.charts.push(chart);

    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&[sheet], &[], &[styling]).unwrap();
    let (_sheets, read_stylings) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).unwrap();
    assert_eq!(read_stylings.len(), 1);
    assert_eq!(read_stylings[0].1.charts.len(), 1);
    let parsed = &read_stylings[0].1.charts[0];
    assert_eq!(parsed.kind, ChartKind::Combo);
    assert_eq!(parsed.series.len(), 4);
    assert_eq!(parsed.series[0].name, "매출");
    assert_eq!(parsed.series[1].name, "비용");
    assert_eq!(parsed.series[2].name, "이익률");
    assert_eq!(parsed.series[3].name, "누적");
    assert_eq!(parsed.format.combo_series, specs);
}

#[test]
fn combo_chart_oversize_combo_series_fails_bounds() {
    let over = ChartFormatOptions {
        combo_series: vec![ComboSeriesSpec::default(); MAX_SERIES_PER_CHART + 1],
        ..ChartFormatOptions::default()
    };
    assert!(!over.within_bounds());
}

#[test]
fn combo_chart_single_secondary_group_and_order_tag_priority_roundtrip() {
    let sheet = sample_sheet();
    let specs = vec![
        ComboSeriesSpec {
            kind: ComboSeriesKind::Column,
            secondary_axis: true,
        },
        ComboSeriesSpec {
            kind: ComboSeriesKind::Column,
            secondary_axis: true,
        },
    ];
    let chart = SheetChart {
        id: "chart-combo-sec-only".to_string(),
        kind: ChartKind::Combo,
        title: "보조축 전용".to_string(),
        alt: String::new(),
        data_range: "A1:C4".to_string(),
        switch_row_col: false,
        legend: ChartLegendPos::Right,
        anchor: ChartAnchor::default(),
        series: vec![series_ref("매출", 'B'), series_ref("비용", 'C')],
        format: ChartFormatOptions {
            combo_series: specs.clone(),
            ..ChartFormatOptions::default()
        },
        pivot_source: None,
    };
    let mut styling = SheetStyling::default();
    styling.charts.push(chart);

    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&[sheet], &[], &[styling]).unwrap();
    let (_, read_stylings) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).unwrap();
    let parsed = &read_stylings[0].1.charts[0];
    assert_eq!(parsed.kind, ChartKind::Combo);
    assert_eq!(parsed.format.combo_series, specs);

    // Verify `<c:order>` takes precedence over preceding `<c:idx>` in third-party DrawingML combo charts.
    let entries = easyoffice_formats::ZipArchiveCodec::unpack(
        &xlsx,
        &easyoffice_formats::ZipSecurityPolicy::default(),
    )
    .unwrap();
    let repacked_entries: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .map(|entry| {
            if entry.path == "xl/charts/chart1.xml" {
                let xml = String::from_utf8(entry.data).unwrap();
                let swapped = xml
                    .replace(
                        "<c:idx val=\"0\"/><c:order val=\"0\"/>",
                        "<c:idx val=\"0\"/><c:order val=\"1\"/>",
                    )
                    .replace(
                        "<c:idx val=\"1\"/><c:order val=\"1\"/>",
                        "<c:idx val=\"1\"/><c:order val=\"0\"/>",
                    );
                assert_ne!(xml, swapped);
                (entry.path, swapped.into_bytes())
            } else {
                (entry.path, entry.data)
            }
        })
        .collect();
    let swapped_xlsx =
        easyoffice_formats::ZipArchiveCodec::pack_deflate(&repacked_entries).unwrap();
    let (_, swapped_stylings) = OoxmlCodec::unpack_xlsx_with_styling(&swapped_xlsx).unwrap();
    let swapped_chart = &swapped_stylings[0].1.charts[0];
    assert_eq!(swapped_chart.series[0].name, "비용");
    assert_eq!(swapped_chart.series[1].name, "매출");
}
