use std::collections::BTreeMap;
use std::io::Write;

use easyoffice_formats::{
    encode_sheet_pdf, ChartAnchor, ChartKind, ChartLegendPos, EasyOfficeError, OdfCodec,
    OdsUnpacked, OoxmlCodec, RichImage, SheetChart, SheetFloatingImage, SheetFloatingShape,
    SheetObjectArrange, SheetObjectGroup, SheetObjectTransform, SheetShapeGradient, SheetShapeKind,
    SheetStyling, ZipArchiveCodec, ZipSecurityPolicy, MAX_OBJECT_ARRANGE_ENTRIES,
    MAX_OBJECT_GROUPS_PER_SHEET, MAX_OBJECT_GROUP_DEPTH,
};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn sample_png_1x1() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

fn shape_at(id: &str, kind: SheetShapeKind, left_px: u32, top_px: u32) -> SheetFloatingShape {
    SheetFloatingShape {
        id: id.to_string(),
        name: format!("도형 {id}"),
        kind,
        text: format!("텍스트 {id}"),
        fill_rgb: Some(0xD9E1F2),
        stroke_rgb: Some(0x4472C4),
        stroke_width_centipt: 150,
        text_rgb: 0x1F2937,
        font_size_pt: 11,
        anchor: ChartAnchor {
            from_col: left_px / 72,
            from_row: top_px / 22,
            to_col: (left_px + 144) / 72,
            to_row: (top_px + 66) / 22,
            left_px,
            top_px,
            width_px: 144,
            height_px: 66,
            ..Default::default()
        },
        ..SheetFloatingShape::default()
    }
}

fn chart_at(id: &str, left_px: u32, top_px: u32) -> SheetChart {
    SheetChart {
        id: id.to_string(),
        kind: ChartKind::Column,
        title: format!("차트 {id}"),
        data_range: "A1:B3".to_string(),
        legend: ChartLegendPos::Right,
        anchor: ChartAnchor {
            from_col: left_px / 72,
            from_row: top_px / 22,
            to_col: (left_px + 216) / 72,
            to_row: (top_px + 132) / 22,
            left_px,
            top_px,
            width_px: 216,
            height_px: 132,
            ..Default::default()
        },
        ..SheetChart::default()
    }
}

fn pack_ods_content_xml(content_xml: &str) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default();
        z.start_file("mimetype", opts).unwrap();
        z.write_all(b"application/vnd.oasis.opendocument.spreadsheet")
            .unwrap();
        z.start_file("content.xml", opts).unwrap();
        z.write_all(content_xml.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn sample_sheet() -> OdsUnpacked {
    (
        "Sheet1".to_string(),
        vec![
            (0, 0, "항목".to_string()),
            (0, 1, "값".to_string()),
            (1, 0, "A".to_string()),
            (1, 1, "10".to_string()),
            (2, 0, "B".to_string()),
            (2, 1, "20".to_string()),
        ],
    )
}

#[test]
fn xlsx_roundtrips_shape_gradient_rotation_hidden_mixed_zorder_and_groups() {
    let mut s1 = shape_at("s1", SheetShapeKind::RoundRect, 72, 22);
    s1.gradient = Some(SheetShapeGradient {
        from_rgb: 0x2563EB,
        to_rgb: 0x93C5FD,
        angle_deg: 90,
    });
    s1.rot_deg = 90;
    s1.flip_h = true;

    let mut s2 = shape_at("s2", SheetShapeKind::Diamond, 240, 44);
    s2.hidden = true;
    s2.rot_deg = 270;
    s2.flip_v = true;

    let s3 = shape_at("s3", SheetShapeKind::TextBox, 72, 132);

    let img = SheetFloatingImage {
        id: "pic-1".to_string(),
        name: "그림 1".to_string(),
        alt: "샘플".to_string(),
        image: RichImage::new(sample_png_1x1(), "샘플").expect("valid png"),
        anchor: ChartAnchor {
            from_col: 4,
            from_row: 1,
            to_col: 6,
            to_row: 5,
            left_px: 288,
            top_px: 22,
            width_px: 144,
            height_px: 88,
            ..Default::default()
        },
    };

    let chart = SheetChart {
        id: "chart-1".to_string(),
        kind: ChartKind::Column,
        title: "매출".to_string(),
        data_range: "A1:B3".to_string(),
        series: Vec::new(),
        switch_row_col: false,
        legend: ChartLegendPos::Right,
        anchor: ChartAnchor {
            from_col: 0,
            from_row: 5,
            to_col: 4,
            to_row: 14,
            left_px: 0,
            top_px: 110,
            width_px: 288,
            height_px: 198,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut transforms = BTreeMap::new();
    transforms.insert(
        "pic-1".to_string(),
        SheetObjectTransform {
            rot_deg: 180,
            flip_h: false,
            flip_v: true,
        },
    );

    let styling = SheetStyling {
        shapes: vec![s1, s2, s3],
        images: vec![img],
        charts: vec![chart],
        object_arrange: SheetObjectArrange {
            order: vec!["s3".to_string(), "chart-1".to_string(), "grp-1".to_string()],
            hidden_ids: vec!["s2".to_string(), "chart-1".to_string()],
            transforms,
            groups: vec![SheetObjectGroup {
                id: "grp-1".to_string(),
                members: vec!["s1".to_string(), "pic-1".to_string()],
            }],
        },
        ..Default::default()
    };

    let xlsx = OoxmlCodec::pack_xlsx_multi_styled(&[sample_sheet()], &[], &[styling])
        .expect("encode xlsx");
    let (_, styles) = OoxmlCodec::unpack_xlsx_with_styling(&xlsx).expect("decode xlsx");
    let st = &styles[0].1;

    assert_eq!(st.shapes.len(), 3);
    assert_eq!(st.images.len(), 1);
    assert_eq!(st.charts.len(), 1);

    let d1 = st
        .shapes
        .iter()
        .find(|s| s.name == "도형 s1")
        .expect("s1 decoded");
    assert_eq!(d1.kind, SheetShapeKind::RoundRect);
    assert_eq!(
        d1.gradient,
        Some(SheetShapeGradient {
            from_rgb: 0x2563EB,
            to_rgb: 0x93C5FD,
            angle_deg: 90,
        })
    );
    assert_eq!(d1.rot_deg, 90);
    assert!(d1.flip_h);
    assert!(!d1.flip_v);
    assert!(!d1.hidden);
    assert!(d1.group_id.is_some(), "s1 should belong to group");

    let d2 = st
        .shapes
        .iter()
        .find(|s| s.name == "도형 s2")
        .expect("s2 decoded");
    assert_eq!(d2.kind, SheetShapeKind::Diamond);
    assert!(d2.hidden);
    assert_eq!(d2.rot_deg, 270);
    assert!(d2.flip_v);

    // Group preserved via <xdr:grpSp>
    assert_eq!(st.object_arrange.groups.len(), 1);
    assert_eq!(st.object_arrange.groups[0].members.len(), 2);
    // Picture transform preserved
    let pic_tf = st.object_arrange.transform_of(&st.images[0].id);
    assert_eq!(
        pic_tf,
        SheetObjectTransform {
            rot_deg: 180,
            flip_h: false,
            flip_v: true,
        }
    );
    // Chart hidden state preserved
    assert!(st.object_arrange.is_hidden(&st.charts[0].id));
    // Mixed order has s3 before chart, and chart before group members
    let order = &st.object_arrange.order;
    let d3 = st.shapes.iter().find(|s| s.name == "도형 s3").unwrap();
    let p_s3 = order.iter().position(|id| id == &d3.id).unwrap();
    let p_chart = order.iter().position(|id| id == &st.charts[0].id).unwrap();
    let p_s1 = order.iter().position(|id| id == &d1.id).unwrap();
    assert!(p_s3 < p_chart, "order={order:?}");
    assert!(p_chart < p_s1, "order={order:?}");
}

#[test]
fn ods_roundtrips_custom_shapes_textbox_gradient_rotation_hidden_and_groups() {
    let mut s1 = shape_at("s1", SheetShapeKind::RightArrow, 72, 22);
    s1.gradient = Some(SheetShapeGradient {
        from_rgb: 0x10B981,
        to_rgb: 0x047857,
        angle_deg: 45,
    });
    s1.rot_deg = 90;
    s1.flip_h = true;

    let mut s2 = shape_at("s2", SheetShapeKind::Callout, 220, 44);
    s2.hidden = true;

    let s3 = shape_at("s3", SheetShapeKind::TextBox, 72, 132);

    let styling = SheetStyling {
        shapes: vec![s1, s2, s3],
        object_arrange: SheetObjectArrange {
            order: vec!["s3".to_string(), "grp-ods".to_string(), "s2".to_string()],
            hidden_ids: vec!["s2".to_string()],
            transforms: BTreeMap::new(),
            groups: vec![SheetObjectGroup {
                id: "grp-ods".to_string(),
                members: vec!["s1".to_string(), "s3".to_string()],
            }],
        },
        ..Default::default()
    };

    let ods = OdfCodec::pack_ods_multi_styled(&[sample_sheet()], &[styling]).expect("encode ods");
    let (_, styles) = OdfCodec::unpack_ods_with_styling(&ods).expect("decode ods");
    let st = &styles[0].1;

    assert_eq!(st.shapes.len(), 3, "decoded shapes: {:?}", st.shapes);
    let d1 = st
        .shapes
        .iter()
        .find(|s| s.kind == SheetShapeKind::RightArrow)
        .expect("rightArrow decoded");
    assert_eq!(d1.text, "텍스트 s1");
    assert_eq!(
        d1.gradient,
        Some(SheetShapeGradient {
            from_rgb: 0x10B981,
            to_rgb: 0x047857,
            angle_deg: 45,
        })
    );
    assert_eq!(d1.rot_deg, 90);
    assert!(d1.flip_h);
    assert!(d1.group_id.is_some());

    let d2 = st
        .shapes
        .iter()
        .find(|s| s.kind == SheetShapeKind::Callout)
        .expect("callout decoded");
    assert!(d2.hidden);
    assert!(st.object_arrange.is_hidden(&d2.id));

    let d3 = st
        .shapes
        .iter()
        .find(|s| s.kind == SheetShapeKind::TextBox)
        .expect("textBox decoded");
    assert_eq!(d3.text, "텍스트 s3");
    assert_eq!(st.object_arrange.groups.len(), 1);
    assert_eq!(st.object_arrange.groups[0].members.len(), 2);
}

#[test]
fn pdf_renders_rotated_gradient_shape_and_skips_hidden_objects() {
    let mut visible = shape_at("vis", SheetShapeKind::Rect, 72, 22);
    visible.gradient = Some(SheetShapeGradient {
        from_rgb: 0xFF0000,
        to_rgb: 0x0000FF,
        angle_deg: 45,
    });
    visible.rot_deg = 45;
    visible.flip_h = true;

    let mut hidden_shape = shape_at("hid", SheetShapeKind::Diamond, 200, 22);
    hidden_shape.hidden = true;

    let styling = SheetStyling {
        shapes: vec![visible, hidden_shape],
        object_arrange: SheetObjectArrange {
            hidden_ids: vec!["hid".to_string()],
            ..Default::default()
        },
        ..Default::default()
    };

    let pdf =
        encode_sheet_pdf("pdf-shapes", &[sample_sheet()], &[styling], &[]).expect("encode pdf");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("cm"), "expected CTM rotation op in PDF");
}

#[test]
fn fail_closed_validation_refuses_hostile_arrange_metadata() {
    let cyclic = SheetObjectArrange {
        groups: vec![
            SheetObjectGroup {
                id: "g1".to_string(),
                members: vec!["g2".to_string()],
            },
            SheetObjectGroup {
                id: "g2".to_string(),
                members: vec!["g1".to_string()],
            },
        ],
        ..Default::default()
    };
    assert!(cyclic.validate().is_err());

    let mut deep_groups = Vec::new();
    for i in 0..=(MAX_OBJECT_GROUP_DEPTH + 1) {
        let next = if i <= MAX_OBJECT_GROUP_DEPTH {
            vec![format!("g{}", i + 1)]
        } else {
            vec!["s1".to_string()]
        };
        deep_groups.push(SheetObjectGroup {
            id: format!("g{i}"),
            members: next,
        });
    }
    let too_deep = SheetObjectArrange {
        groups: deep_groups,
        ..Default::default()
    };
    assert!(too_deep.validate().is_err());

    let too_many_groups = SheetObjectArrange {
        groups: (0..=MAX_OBJECT_GROUPS_PER_SHEET)
            .map(|i| SheetObjectGroup {
                id: format!("g{i}"),
                members: vec!["s1".to_string()],
            })
            .collect(),
        ..Default::default()
    };
    assert!(too_many_groups.validate().is_err());

    let too_many_order = SheetObjectArrange {
        order: (0..=MAX_OBJECT_ARRANGE_ENTRIES)
            .map(|i| format!("o{i}"))
            .collect(),
        ..Default::default()
    };
    assert!(too_many_order.validate().is_err());

    let mut bad_tf = BTreeMap::new();
    bad_tf.insert(
        "s1".to_string(),
        SheetObjectTransform {
            rot_deg: 360,
            flip_h: false,
            flip_v: false,
        },
    );
    let bad_rot = SheetObjectArrange {
        transforms: bad_tf,
        ..Default::default()
    };
    assert!(bad_rot.validate().is_err());

    let dup_member = SheetObjectArrange {
        groups: vec![SheetObjectGroup {
            id: "g1".to_string(),
            members: vec!["s1".to_string(), "s1".to_string()],
        }],
        ..Default::default()
    };
    assert!(
        dup_member.validate().is_err(),
        "duplicate member inside a group must fail closed"
    );

    let shared_member = SheetObjectArrange {
        groups: vec![
            SheetObjectGroup {
                id: "g1".to_string(),
                members: vec!["s1".to_string(), "s2".to_string()],
            },
            SheetObjectGroup {
                id: "g2".to_string(),
                members: vec!["s1".to_string(), "s3".to_string()],
            },
        ],
        ..Default::default()
    };
    assert!(
        shared_member.validate().is_err(),
        "same object in two groups must fail closed"
    );
}

#[test]
fn ods_preserves_zorder_with_groups_deduplicates_group_names_and_validates_on_pack() {
    // 1. Z-order: standalone s1 is BEHIND group grp-front (s2, s3)
    let s1 = shape_at("s1", SheetShapeKind::Rect, 20, 20);
    let s2 = shape_at("s2", SheetShapeKind::Ellipse, 100, 20);
    let s3 = shape_at("s3", SheetShapeKind::Diamond, 180, 20);
    let styling = SheetStyling {
        shapes: vec![s1, s2, s3],
        object_arrange: SheetObjectArrange {
            order: vec!["s1".to_string(), "s2".to_string(), "s3".to_string()],
            groups: vec![SheetObjectGroup {
                id: "grp-front".to_string(),
                members: vec!["s2".to_string(), "s3".to_string()],
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let ods = OdfCodec::pack_ods_multi_styled(&[sample_sheet()], &[styling]).expect("pack ods");
    let (_, styles) = OdfCodec::unpack_ods_with_styling(&ods).expect("unpack ods");
    let st = &styles[0].1;
    let p_rect = st
        .shapes
        .iter()
        .position(|s| s.kind == SheetShapeKind::Rect)
        .unwrap();
    let p_ellipse = st
        .shapes
        .iter()
        .position(|s| s.kind == SheetShapeKind::Ellipse)
        .unwrap();
    let id_rect = &st.shapes[p_rect].id;
    let id_ellipse = &st.shapes[p_ellipse].id;
    let o_rect = st
        .object_arrange
        .order
        .iter()
        .position(|id| id == id_rect)
        .unwrap();
    let o_ellipse = st
        .object_arrange
        .order
        .iter()
        .position(|id| id == id_ellipse)
        .unwrap();
    assert!(
        o_rect < o_ellipse,
        "standalone back shape must stay behind group on ODS roundtrip: order={:?}",
        st.object_arrange.order
    );

    // 2. Hostile cyclic object_arrange must fail closed on ODS pack
    let bad_styling = SheetStyling {
        shapes: vec![shape_at("s1", SheetShapeKind::Rect, 10, 10)],
        object_arrange: SheetObjectArrange {
            groups: vec![
                SheetObjectGroup {
                    id: "g1".to_string(),
                    members: vec!["g2".to_string()],
                },
                SheetObjectGroup {
                    id: "g2".to_string(),
                    members: vec!["g1".to_string()],
                },
            ],
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(
        OdfCodec::pack_ods_multi_styled(&[sample_sheet()], &[bad_styling]).is_err(),
        "cyclic object_arrange must fail closed on ODS pack"
    );

    // 3. Duplicate nested <draw:g draw:name="Dup"> must be deduplicated without cycle
    let dup_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
         xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" office:version=\"1.3\">\
         <office:body><office:spreadsheet><table:table table:name=\"Sheet1\">\
         <table:shapes>\
           <draw:g draw:name=\"Dup\">\
             <draw:g draw:name=\"Dup\">\
               <draw:rect svg:x=\"1cm\" svg:y=\"1cm\" svg:width=\"2cm\" svg:height=\"1cm\"/>\
             </draw:g>\
             <draw:rect svg:x=\"4cm\" svg:y=\"1cm\" svg:width=\"2cm\" svg:height=\"1cm\"/>\
           </draw:g>\
         </table:shapes>\
         <table:table-row><table:table-cell office:value-type=\"string\"><text:p>A</text:p></table:table-cell></table:table-row>\
         </table:table></office:spreadsheet></office:body></office:document-content>";
    let (_, dup_styles) = OdfCodec::unpack_ods_with_styling(&pack_ods_content_xml(dup_xml))
        .expect("unpack dup group names");
    dup_styles[0]
        .1
        .object_arrange
        .validate()
        .expect("deduplicated ODS groups must be valid and acyclic");
}

#[test]
fn xlsx_group_handles_extreme_coords_duplicate_names_and_group_limit() {
    let base_styling = SheetStyling {
        shapes: vec![shape_at("s1", SheetShapeKind::Rect, 20, 20)],
        ..Default::default()
    };
    let base_xlsx = OoxmlCodec::pack_xlsx_multi_styled(&[sample_sheet()], &[], &[base_styling])
        .expect("pack base xlsx");

    // Replace xl/drawings/drawing1.xml with hostile extreme coords + nested duplicate group names
    let hostile_drawing = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
        xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
        <xdr:twoCellAnchor>\
          <xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
          <xdr:to><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
          <xdr:grpSp>\
            <xdr:nvGrpSpPr><xdr:cNvPr id=\"2\" name=\"Group 1\" hidden=\"1\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr>\
            <xdr:grpSpPr><a:xfrm><a:off x=\"9223372036854775807\" y=\"0\"/><a:ext cx=\"100000\" cy=\"100000\"/>\
            <a:chOff x=\"-1\" y=\"0\"/><a:chExt cx=\"100000\" cy=\"100000\"/></a:xfrm></xdr:grpSpPr>\
            <xdr:grpSp>\
              <xdr:nvGrpSpPr><xdr:cNvPr id=\"3\" name=\"Group 1\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr>\
              <xdr:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100000\" cy=\"100000\"/>\
              <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"100000\" cy=\"100000\"/></a:xfrm></xdr:grpSpPr>\
              <xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"4\" name=\"Inner\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
              <xdr:spPr><a:xfrm><a:off x=\"9223372036854775807\" y=\"1000\"/><a:ext cx=\"50000\" cy=\"50000\"/></a:xfrm>\
              <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp>\
            </xdr:grpSp>\
          </xdr:grpSp><xdr:clientData/>\
        </xdr:twoCellAnchor></xdr:wsDr>";

    let replace_drawing = |drawing_xml: &str| -> Vec<u8> {
        let entries = ZipArchiveCodec::unpack(&base_xlsx, &ZipSecurityPolicy::default()).unwrap();
        let parts: Vec<(String, Vec<u8>)> = entries
            .into_iter()
            .map(|e| {
                let bytes = if e.path == "xl/drawings/drawing1.xml" {
                    drawing_xml.as_bytes().to_vec()
                } else {
                    e.data
                };
                (e.path, bytes)
            })
            .collect();
        ZipArchiveCodec::pack_compressed(&parts).unwrap()
    };

    let patched = replace_drawing(hostile_drawing);
    let (_, styles) =
        OoxmlCodec::unpack_xlsx_with_styling(&patched).expect("must not panic on extreme coords");
    let st = &styles[0].1;
    st.object_arrange
        .validate()
        .expect("duplicate nested XLSX group names must be deduplicated without cycle");
    assert_eq!(st.shapes.len(), 1);
    assert!(
        st.shapes[0].hidden,
        "hidden attribute on parent <xdr:grpSp> must propagate to child shape"
    );

    // > MAX_OBJECT_GROUPS_PER_SHEET top-level <xdr:grpSp> must fail closed
    let mut too_many = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">",
    );
    for i in 0..=(MAX_OBJECT_GROUPS_PER_SHEET) {
        too_many.push_str(&format!(
            "<xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
             <xdr:to><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
             <xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{}\" name=\"G{i}\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr>\
             <xdr:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1\" cy=\"1\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"1\" cy=\"1\"/></a:xfrm></xdr:grpSpPr>\
             </xdr:grpSp><xdr:clientData/></xdr:twoCellAnchor>",
            i + 10
        ));
    }
    too_many.push_str("</xdr:wsDr>");
    let patched_many = replace_drawing(&too_many);
    assert!(
        OoxmlCodec::unpack_xlsx_with_styling(&patched_many).is_err(),
        "top-level groups over MAX_OBJECT_GROUPS_PER_SHEET must fail closed"
    );
}

#[test]
fn fail_closed_ods_reader_refuses_excessive_group_nesting() {
    let mut nested = String::new();
    for i in 0..12 {
        nested.push_str(&format!("<draw:g draw:name=\"G{i}\">"));
    }
    nested
        .push_str("<draw:rect svg:x=\"1cm\" svg:y=\"1cm\" svg:width=\"2cm\" svg:height=\"1cm\"/>");
    for _ in 0..12 {
        nested.push_str("</draw:g>");
    }
    let content_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
         xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" office:version=\"1.3\">\
         <office:body><office:spreadsheet><table:table table:name=\"Sheet1\">\
         <table:shapes>{nested}</table:shapes>\
         <table:table-row><table:table-cell office:value-type=\"string\"><text:p>A</text:p></table:table-cell></table:table-row>\
         </table:table></office:spreadsheet></office:body></office:document-content>"
    );
    let res = OdfCodec::unpack_ods_with_styling(&pack_ods_content_xml(&content_xml));
    assert!(res.is_err(), "nesting > 8 must fail closed");
}

#[test]
fn ods_large_sheet_with_one_shape_opens_without_event_budget_failure() {
    let mut rows = String::with_capacity(14_000 * 80);
    for r in 0..14_000 {
        rows.push_str(&format!(
            "<table:table-row><table:table-cell office:value-type=\"string\"><text:p>R{r}</text:p></table:table-cell></table:table-row>"
        ));
    }
    let content_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
         xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" office:version=\"1.3\">\
         <office:automatic-styles>\
           <draw:gradient draw:name=\"g1\" draw:style=\"linear\" draw:start-color=\"#2563EB\" draw:end-color=\"#93C5FD\" draw:angle=\"900\"/>\
           <style:style style:name=\"gr1\" style:family=\"graphic\">\
             <style:graphic-properties draw:fill=\"gradient\" draw:fill-gradient-name=\"g1\" draw:stroke=\"solid\" svg:stroke-color=\"#1D4ED8\" svg:stroke-width=\"1pt\"/>\
           </style:style>\
         </office:automatic-styles>\
         <office:body><office:spreadsheet><table:table table:name=\"Sheet1\">\
         <table:shapes>\
           <draw:custom-shape draw:style-name=\"gr1\" draw:name=\"LargeSheetShape\" svg:x=\"1cm\" svg:y=\"1cm\" svg:width=\"3cm\" svg:height=\"1.5cm\">\
             <text:p>정상 시트</text:p><draw:enhanced-geometry draw:type=\"rectangle\"/>\
           </draw:custom-shape>\
         </table:shapes>\
         {rows}\
         </table:table></office:spreadsheet></office:body></office:document-content>"
    );
    let (sheets, stylings) = OdfCodec::unpack_ods_with_styling(&pack_ods_content_xml(&content_xml))
        .expect("normal ODS with 14,000 cells + 1 shape must open");
    assert_eq!(sheets[0].1.len(), 14_000);
    assert_eq!(stylings[0].1.shapes.len(), 1);
    assert_eq!(stylings[0].1.shapes[0].name, "LargeSheetShape");
    assert!(stylings[0].1.shapes[0].gradient.is_some());
}

#[test]
fn fail_closed_ods_reader_refuses_many_empty_draw_groups() {
    let mut empties = String::new();
    for _ in 0..=(MAX_OBJECT_GROUPS_PER_SHEET + 4) {
        empties.push_str("<draw:g/>");
    }
    let content_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
         xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" office:version=\"1.3\">\
         <office:body><office:spreadsheet><table:table table:name=\"Sheet1\">\
         <table:shapes>{empties}</table:shapes>\
         <table:table-row><table:table-cell office:value-type=\"string\"><text:p>A</text:p></table:table-cell></table:table-row>\
         </table:table></office:spreadsheet></office:body></office:document-content>"
    );
    let res = OdfCodec::unpack_ods_with_styling(&pack_ods_content_xml(&content_xml));
    assert!(
        matches!(res, Err(EasyOfficeError::ResourceBudgetExceeded(_))),
        "excessive empty <draw:g/> must fail closed with ResourceBudgetExceeded, got: {res:?}"
    );
}

#[test]
fn xlsx_chart_long_name_duplicate_names_and_shape_id_collision_roundtrip() {
    let base_styling = SheetStyling {
        charts: vec![
            chart_at("c1", 20, 20),
            chart_at("c2", 20, 200),
            chart_at("c3", 300, 20),
            chart_at("c4", 300, 200),
        ],
        shapes: vec![shape_at("shape-1", SheetShapeKind::Rect, 10, 10)],
        ..Default::default()
    };
    let base_xlsx = OoxmlCodec::pack_xlsx_multi_styled(&[sample_sheet()], &[], &[base_styling])
        .expect("pack base xlsx");
    let long_name = "C".repeat(300);
    let entries = ZipArchiveCodec::unpack(&base_xlsx, &ZipSecurityPolicy::default()).unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = entries.into_iter().map(|e| (e.path, e.data)).collect();
    let drawing_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
         <xdr:twoCellAnchor>\
           <xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
           <xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>5</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
           <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"{long_name}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
           <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
           <xdr:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
           <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId1\"/>\
           </a:graphicData></xdr:graphic></xdr:graphicFrame><xdr:clientData/>\
         </xdr:twoCellAnchor>\
         <xdr:twoCellAnchor>\
           <xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
           <xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>11</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
           <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"3\" name=\"중복 차트\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
           <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
           <xdr:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
           <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId2\"/>\
           </a:graphicData></xdr:graphic></xdr:graphicFrame><xdr:clientData/>\
         </xdr:twoCellAnchor>\
         <xdr:twoCellAnchor>\
           <xdr:from><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
           <xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>5</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
           <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"4\" name=\"중복 차트\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
           <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
           <xdr:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
           <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId3\"/>\
           </a:graphicData></xdr:graphic></xdr:graphicFrame><xdr:clientData/>\
         </xdr:twoCellAnchor>\
         <xdr:twoCellAnchor>\
           <xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
           <xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>3</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
           <xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"5\" name=\"RealShape\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
           <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100000\" cy=\"100000\"/></a:xfrm>\
           <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/>\
         </xdr:twoCellAnchor>\
         <xdr:twoCellAnchor>\
           <xdr:from><xdr:col>4</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
           <xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>11</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
           <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"6\" name=\"shape-1\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
           <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
           <xdr:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
           <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId4\"/>\
           </a:graphicData></xdr:graphic></xdr:graphicFrame><xdr:clientData/>\
         </xdr:twoCellAnchor>\
         </xdr:wsDr>"
    );
    for (p, data) in &mut parts {
        if p == "xl/drawings/drawing1.xml" {
            *data = drawing_xml.as_bytes().to_vec();
        }
    }
    let patched = ZipArchiveCodec::pack_compressed(&parts).unwrap();
    let (sheets1, styles1) = OoxmlCodec::unpack_xlsx_with_styling(&patched)
        .expect("300-byte chart name, duplicate names, and shape-1 chart name must unpack");
    let st1 = &styles1[0].1;
    assert_eq!(st1.charts.len(), 4);
    assert_eq!(st1.shapes.len(), 1);
    st1.object_arrange
        .validate()
        .expect("arrange metadata valid");

    let mut seen_ids = std::collections::HashSet::new();
    for c in &st1.charts {
        assert!(
            c.id.len() <= easyoffice_formats::MAX_OBJECT_ID_BYTES,
            "chart id exceeds MAX_OBJECT_ID_BYTES: {}",
            c.id.len()
        );
        assert!(
            !c.id.starts_with("shape-") && !c.id.starts_with("pic-") && !c.id.starts_with("grp-"),
            "chart id must not collide with reserved prefixes: {}",
            c.id
        );
        assert!(
            seen_ids.insert(c.id.clone()),
            "duplicate chart id: {}",
            c.id
        );
    }
    assert!(
        seen_ids.insert(st1.shapes[0].id.clone()),
        "shape id collides with chart"
    );
    let shape_pos1 = st1
        .object_arrange
        .order
        .iter()
        .position(|id| id == &st1.shapes[0].id)
        .unwrap();
    let last_chart_pos1 = st1
        .object_arrange
        .order
        .iter()
        .position(|id| id == &st1.charts[3].id)
        .unwrap();
    assert!(
        shape_pos1 < last_chart_pos1,
        "shape must precede shape-1-named chart in Z-order: {:?}",
        st1.object_arrange.order
    );

    // Round-trip pack -> unpack preserves all 4 charts, 1 shape, and Z-order
    let rt_bytes = OoxmlCodec::pack_xlsx_multi_styled(&sheets1, &[], std::slice::from_ref(st1))
        .expect("repack normalized chart ids");
    let (_, styles2) =
        OoxmlCodec::unpack_xlsx_with_styling(&rt_bytes).expect("unpack round-tripped xlsx");
    let st2 = &styles2[0].1;
    assert_eq!(st2.charts.len(), 4);
    assert_eq!(st2.shapes.len(), 1);
    let shape_pos2 = st2
        .object_arrange
        .order
        .iter()
        .position(|id| id == &st2.shapes[0].id)
        .unwrap();
    let last_chart_pos2 = st2
        .object_arrange
        .order
        .iter()
        .position(|id| id == &st2.charts[3].id)
        .unwrap();
    assert!(
        shape_pos2 < last_chart_pos2,
        "Z-order between shape and chart must survive round-trip: {:?}",
        st2.object_arrange.order
    );
}

#[test]
fn multi_drawing_isolates_chart_group_ids_enforces_group_cap_and_blocks_proto_group() {
    let base_styling = SheetStyling {
        charts: vec![chart_at("c1", 20, 20)],
        shapes: vec![shape_at("s1", SheetShapeKind::Rect, 10, 10)],
        ..Default::default()
    };
    let base_xlsx = OoxmlCodec::pack_xlsx_multi_styled(&[sample_sheet()], &[], &[base_styling])
        .expect("pack base xlsx");
    let entries = ZipArchiveCodec::unpack(&base_xlsx, &ZipSecurityPolicy::default()).unwrap();
    let d1_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
        xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
        <xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
        <xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>5</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
        <xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"SharedGrp\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
        <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
        <xdr:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
        <c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId1\"/>\
        </a:graphicData></xdr:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>";
    let make_grp_drawing = |gname: &str, count: usize, with_shape: bool| -> String {
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
            <xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
            xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">");
        for i in 0..count {
            let n = if i == 0 {
                gname.to_string()
            } else {
                format!("G{i}")
            };
            let child = if with_shape {
                format!(
                    "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"{}\" name=\"Sh{i}\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
                    <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"50000\" cy=\"50000\"/></a:xfrm>\
                    <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp>",
                    i * 2 + 11
                )
            } else {
                String::new()
            };
            s.push_str(&format!(
                "<xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
                <xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
                <xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{}\" name=\"{n}\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr>\
                <xdr:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100000\" cy=\"100000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"100000\" cy=\"100000\"/></a:xfrm></xdr:grpSpPr>\
                {child}</xdr:grpSp><xdr:clientData/></xdr:twoCellAnchor>",
                i * 2 + 10,
            ));
        }
        s.push_str("</xdr:wsDr>");
        s
    };
    let build_two_drawings = |a_xml: &str, b_xml: &str| -> Vec<u8> {
        let mut parts: Vec<(String, Vec<u8>)> = entries
            .iter()
            .map(|e| {
                let data = match e.path.as_str() {
                    "xl/drawings/drawing1.xml" => a_xml.as_bytes().to_vec(),
                    "xl/worksheets/sheet1.xml" => String::from_utf8_lossy(&e.data)
                        .replace("r:id=\"rIdD1\"/>", "r:id=\"rIdD1\"/><drawing xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rIdD2\"/>")
                        .into_bytes(),
                    "xl/worksheets/_rels/sheet1.xml.rels" => String::from_utf8_lossy(&e.data)
                        .replace("</Relationships>", "<Relationship Id=\"rIdD2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing\" Target=\"../drawings/drawing2.xml\"/></Relationships>")
                        .into_bytes(),
                    _ => e.data.clone(),
                };
                (e.path.clone(), data)
            })
            .collect();
        parts.push((
            "xl/drawings/drawing2.xml".to_string(),
            b_xml.as_bytes().to_vec(),
        ));
        ZipArchiveCodec::pack_compressed(&parts).unwrap()
    };

    // 1. Chart "SharedGrp" in drawing1 vs <xdr:grpSp name="SharedGrp"> in drawing2 must not collide
    let d2_shared = make_grp_drawing("SharedGrp", 1, true);
    let (_, styles) = OoxmlCodec::unpack_xlsx_with_styling(&build_two_drawings(d1_xml, &d2_shared))
        .expect("multi-drawing unpack");
    let st = &styles[0].1;
    assert_eq!(st.charts.len(), 1);
    assert_eq!(st.object_arrange.groups.len(), 1);
    assert_ne!(
        st.charts[0].id, st.object_arrange.groups[0].id,
        "cross-drawing chart and group IDs must not collide"
    );

    // 2. Empty <xdr:grpSp/> split across 2 drawings (> MAX_OBJECT_GROUPS_PER_SHEET) must fail closed
    let half = MAX_OBJECT_GROUPS_PER_SHEET / 2 + 3;
    let d_empty = make_grp_drawing("A", half, false);
    let cap_res = OoxmlCodec::unpack_xlsx_with_styling(&build_two_drawings(&d_empty, &d_empty));
    assert!(
        matches!(cap_res, Err(EasyOfficeError::ResourceBudgetExceeded(_))),
        "got {cap_res:?}"
    );

    // 3. __proto__ group name in XLSX and ODS must not become group id "__proto__"
    let d2_proto = make_grp_drawing("__proto__", 1, true);
    let (_, pstyles) =
        OoxmlCodec::unpack_xlsx_with_styling(&build_two_drawings(d1_xml, &d2_proto)).unwrap();
    assert_ne!(pstyles[0].1.object_arrange.groups[0].id, "__proto__");

    let ods_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
        <office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
        xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
        xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" office:version=\"1.3\">\
        <office:body><office:spreadsheet><table:table table:name=\"Sheet1\"><table:shapes>\
        <draw:g draw:name=\"__proto__\"><draw:rect svg:x=\"1cm\" svg:y=\"1cm\" svg:width=\"2cm\" svg:height=\"1cm\"/></draw:g>\
        </table:shapes><table:table-row><table:table-cell office:value-type=\"string\"><text:p>A</text:p></table:table-cell></table:table-row>\
        </table:table></office:spreadsheet></office:body></office:document-content>";
    let (_, ods_st) = OdfCodec::unpack_ods_with_styling(&pack_ods_content_xml(ods_xml)).unwrap();
    assert_ne!(ods_st[0].1.object_arrange.groups[0].id, "__proto__");
}
