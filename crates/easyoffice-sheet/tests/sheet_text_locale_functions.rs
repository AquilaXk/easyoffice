//! Clean-room conformance tests for locale text and currency functions:
//! - `BAHTTEXT`: Thai Royal Institute numeral and Baht/Satang currency formatting rules.
//! - `EUROCONVERT`: EC Council Regulation No 2866/98 (+ 1478/2000 & 1086/2006) irrevocable rates
//!   and Article 4 triangulation rounding.
//! - `JIS`, `DBCS`, `ASC`: JIS X 0201 / JIS X 0208 width mapping and dakuten composition.
//! - `PHONETIC`: Ruby reading lookup, fallback semantics, axis rewrites, and row sorting.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::new_empty_model;
use easyoffice_formats::CellValueKind;
use easyoffice_sheet::{
    Axis, AxisBudget, AxisEdit, EditKind, EvaluatedCellValue, PackedCellCoordinate, RecalcSession,
    SheetEngine, SortKey, TypedCellChange, WorkbookEngine,
};

fn eval(formula: &str) -> String {
    let mut model = new_empty_model();
    model._set("A1", formula);
    model.evaluate();
    model._get_text("A1")
}

#[test]
fn bahttext_zero_negative_zero_and_thai_et_yi_numeral_rules() {
    assert_eq!(eval("=BAHTTEXT(0)"), "ศูนย์บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(-0)"), "ศูนย์บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(1)"), "หนึ่งบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(11)"), "สิบเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(20)"), "ยี่สิบบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(21)"), "ยี่สิบเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(22)"), "ยี่สิบสองบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(101)"), "หนึ่งร้อยเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(512.08)"), "ห้าร้อยสิบสองบาทแปดสตางค์");
    assert_eq!(eval("=BAHTTEXT(-340.50)"), "ลบสามร้อยสี่สิบบาทห้าสิบสตางค์");
}

#[test]
fn bahttext_millions_trillion_and_coerced_scalars() {
    assert_eq!(eval("=BAHTTEXT(1000011)"), "หนึ่งล้านสิบเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(20000000)"), "ยี่สิบล้านบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(1000000000000)"), "หนึ่งล้านล้านบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(704005012)"), "เจ็ดร้อยสี่ล้านห้าพันสิบสองบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(\"75\")"), "เจ็ดสิบห้าบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(TRUE)"), "หนึ่งบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(FALSE)"), "ศูนย์บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(B1)"), "ศูนย์บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(\"nonnum\")"), "#VALUE!");
    assert_eq!(eval("=BAHTTEXT(#REF!)"), "#REF!");
}

#[test]
fn bahttext_satang_rounding_carry_and_domain_ceiling() {
    assert_eq!(eval("=BAHTTEXT(0.57)"), "ห้าสิบเจ็ดสตางค์");
    assert_eq!(eval("=BAHTTEXT(0.844)"), "แปดสิบสี่สตางค์");
    assert_eq!(eval("=BAHTTEXT(4.29)"), "สี่บาทยี่สิบเก้าสตางค์");
    assert_eq!(eval("=BAHTTEXT(3.996)"), "สี่บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(1E+15)"), "#VALUE!");
    assert_eq!(eval("=BAHTTEXT(-1E+15)"), "#VALUE!");
    assert_eq!(eval("=BAHTTEXT(1, 2)"), "#VALUE!");
    assert_eq!(eval("=BAHTTEXT()"), "#VALUE!");
}

#[test]
fn bahttext_spills_over_array_argument() {
    let mut model = new_empty_model();
    model._set("A1", "=BAHTTEXT({0,1,21})");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "ศูนย์บาทถ้วน");
    assert_eq!(model._get_text("B1"), "หนึ่งบาทถ้วน");
    assert_eq!(model._get_text("C1"), "ยี่สิบเอ็ดบาทถ้วน");
}

#[test]
fn euroconvert_direct_rates_and_subunit_precision() {
    assert_eq!(eval("=EUROCONVERT(2.5,\"DEM\",\"EUR\")"), "1.28");
    assert_eq!(eval("=EUROCONVERT(2,\"EUR\",\"DEM\",TRUE)"), "3.91166");
    assert_eq!(eval("=EUROCONVERT(2,\"EUR\",\"DEM\")"), "3.91");
    assert_eq!(eval("=EUROCONVERT(200,\"EUR\",\"ITL\")"), "387254");
    assert_eq!(eval("=EUROCONVERT(10,\"EUR\",\"IEP\",TRUE)"), "7.87564");
    assert_eq!(eval("=EUROCONVERT(12,\"EUR\",\"BEF\")"), "484");
    assert_eq!(eval("=EUROCONVERT(12,\"EUR\",\"LUF\")"), "484");
    assert_eq!(eval("=EUROCONVERT(50,\"EUR\",\"ESP\")"), "8319");
    assert_eq!(eval("=EUROCONVERT(25,\"EUR\",\"PTE\")"), "5012");
    assert_eq!(eval("=EUROCONVERT(15,\"EUR\",\"GRD\")"), "5111");
    assert_eq!(eval("=EUROCONVERT(15,\"EUR\",\"GRD\",TRUE)"), "5111.25");
    assert_eq!(eval("=EUROCONVERT(10,\"EUR\",\"NLG\")"), "22.04");
    assert_eq!(eval("=EUROCONVERT(20,\"EUR\",\"ATS\")"), "275.21");
    assert_eq!(eval("=EUROCONVERT(30,\"EUR\",\"FIM\")"), "178.37");
    assert_eq!(eval("=EUROCONVERT(40,\"EUR\",\"SIT\")"), "9585.6");
    assert_eq!(eval("=EUROCONVERT(-2.5,\"DEM\",\"EUR\")"), "-1.28");
    assert_eq!(eval("=EUROCONVERT(-50,\"EUR\",\"ESP\")"), "-8319");
}

#[test]
fn euroconvert_triangulation_and_bankers_precision_rounding() {
    assert_eq!(eval("=EUROCONVERT(200,\"DEM\",\"FRF\")"), "670.77");
    assert_eq!(
        eval("=EUROCONVERT(200,\"DEM\",\"FRF\",TRUE,3)"),
        "670.76850906"
    );
    assert_eq!(eval("=EUROCONVERT(100,\"ATS\",\"PTE\")"), "1457");
    assert_eq!(eval("=EUROCONVERT(5,\"FRF\",\"EUR\",TRUE,3)"), "0.762");
    assert_eq!(eval("=EUROCONVERT(5,\"FRF\",\"EUR\",FALSE,3)"), "0.76");
    assert_eq!(eval("=EUROCONVERT(3.14159,\"dem\",\"DEM\")"), "3.14159");

    // Argument 5 uses half-to-even integer rounding (`2.5 -> 2` rejected, `3.5 -> 4`, `4.5 -> 4`)
    assert_eq!(eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,2.5)"), "#VALUE!");
    assert_eq!(eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,3.5)"), "0.1524");
    assert_eq!(
        eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,\"3.9\")"),
        "0.1524"
    );
    assert_eq!(eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,4.5)"), "0.1524");
    assert_eq!(eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,5.5)"), "0.152449");
}

#[test]
fn euroconvert_validation_overflow_and_array_lifting() {
    for err_formula in [
        "=EUROCONVERT(1,\"USD\",\"EUR\")",
        "=EUROCONVERT(1,\"\",\"DEM\")",
        "=EUROCONVERT(1,1,\"DEM\")",
        "=EUROCONVERT(1,\"DEM\",TRUE)",
        "=EUROCONVERT(1,B1,\"DEM\")",
        "=EUROCONVERT(1,\"EUR\",\"DEM\",\"bad\")",
        "=EUROCONVERT(1,\"DEM\")",
        "=EUROCONVERT(1,\"DEM\",\"EUR\",TRUE,3,1)",
        "=EUROCONVERT(1,\"DEM\",\"DEM\",TRUE,2)",
        "=EUROCONVERT(1,\"EUR\",\"DEM\",TRUE,2)",
        "=EUROCONVERT(1,\"FRF\",\"DEM\",TRUE,0)",
        "=EUROCONVERT(1,\"FRF\",\"DEM\",TRUE,-4)",
    ] {
        assert_eq!(eval(err_formula), "#VALUE!", "{err_formula}");
    }
    assert_eq!(eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,32768)"), "#NUM!");
    assert_eq!(eval("=EUROCONVERT(1E+308,\"EUR\",\"ITL\",TRUE)"), "#NUM!");
    assert_eq!(eval("=EUROCONVERT(1E+308,\"EUR\",\"EUR\")"), "1E+308");
    assert_eq!(eval("=EUROCONVERT(\"bad\",\"DEM\",\"EUR\")"), "#VALUE!");
    assert_eq!(eval("=EUROCONVERT(#NAME?,\"DEM\",\"EUR\")"), "#NAME?");

    let mut model = new_empty_model();
    model._set("B1", "10");
    model._set("C1", "20");
    model._set("A1", "=EUROCONVERT(B1:C1,\"DEM\",\"EUR\")");
    model._set("A2", "=EUROCONVERT(B1:B1,\"DEM\",\"EUR\")");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "#VALUE!");
    assert_eq!(model._get_text("A2"), "5.11");
}

#[test]
fn jis_dbcs_and_asc_half_full_width_conversion() {
    assert_eq!(eval("=JIS(\"Office 2026\")"), "Ｏｆｆｉｃｅ　２０２６");
    assert_eq!(eval("=JIS(\"¢£¬¯¦¥₩\")"), "￠￡￢￣￤￥￦");
    assert_eq!(eval("=JIS(\"ｶﾀｶﾅ･ｰ｢｣｡､\")"), "カタカナ・ー「」。、");
    assert_eq!(eval("=JIS(\"ｶﾞｷﾞｸﾞｹﾞｺﾞ\")"), "ガギグゲゴ");
    assert_eq!(eval("=JIS(\"ﾊﾟﾋﾟﾌﾟﾍﾟﾎﾟｳﾞ\")"), "パピプペポヴ");
    assert_eq!(eval("=JIS(\"한국어\")"), "한국어");
    assert_eq!(eval("=DBCS(\"A1 ｶﾞ\")"), "Ａ１　ガ");
    assert_eq!(eval("=ASC(\"Ｏｆｆｉｃｅ　２０２６\")"), "Office 2026");
    assert_eq!(eval("=ASC(\"ガパヴ　￦\")"), "ｶﾞﾊﾟｳﾞ ₩");
    assert_eq!(eval("=JIS()"), "#VALUE!");
    assert_eq!(eval("=JIS(\"a\",\"b\")"), "#VALUE!");

    let mut model = new_empty_model();
    model._set("A1", "=JIS({\"x\",\"9\"})");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "ｘ");
    assert_eq!(model._get_text("B1"), "９");
}

#[test]
fn phonetic_extracts_ruby_falls_back_to_cell_and_tracks_edits() {
    let mut wb = WorkbookEngine::new();
    wb.add_sheet("S1");
    wb.add_sheet("S2");
    let b1 = PackedCellCoordinate::parse_a1("B1").unwrap();
    let b2 = PackedCellCoordinate::parse_a1("B2").unwrap();
    let c2 = PackedCellCoordinate::parse_a1("C2").unwrap();

    wb.sheet_mut("S1")
        .unwrap()
        .set_cell_typed_with_phonetic_coord(b1, "東京都", None, Some("トウキョウト"));
    wb.sheet_mut("S1")
        .unwrap()
        .set_cell_typed_with_phonetic_coord(b2, "大阪府", None, Some("おおさかふ"));
    wb.sheet_mut("S1")
        .unwrap()
        .set_cell_typed_with_phonetic_coord(c2, "007", Some(CellValueKind::Text), Some("ゼロナナ"));
    wb.sheet_mut("S2")
        .unwrap()
        .set_cell_typed_with_phonetic_coord(b1, "北海道", None, Some("ホッカイドウ"));
    wb.set_cell("S1", "D1", "12.5").unwrap();
    wb.set_cell("S1", "D2", "=\"漢字\"").unwrap();

    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(B1)"),
        EvaluatedCellValue::Text("トウキョウト".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(B1:C2)"),
        EvaluatedCellValue::Text("トウキョウト".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(S2!B1)"),
        EvaluatedCellValue::Text("ホッカイドウ".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(INDIRECT(\"C2\"))"),
        EvaluatedCellValue::Text("ゼロナナ".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(OFFSET(A1,1,1))"),
        EvaluatedCellValue::Text("おおさかふ".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(D1)"),
        EvaluatedCellValue::Text("12.5".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(D2)"),
        EvaluatedCellValue::Text("漢字".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(\"かな\")"),
        EvaluatedCellValue::Text("かな".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(Z9)"),
        EvaluatedCellValue::Text(String::new())
    );

    let mut sess = RecalcSession::new(wb).unwrap();
    let a1 = PackedCellCoordinate::parse_a1("A1").unwrap();
    assert!(sess.footprint().raw_bytes >= "トウキョウト".len());
    sess.set_cell("S1", a1, "=PHONETIC(B1)").unwrap();
    let r1 = sess.recalculate();
    assert!(r1
        .changed
        .iter()
        .any(|c| c.coord == a1 && c.value == EvaluatedCellValue::Text("トウキョウト".into())));

    // Updating only ruby preserves base text and still recalculates A1
    sess.apply_typed(&[TypedCellChange {
        sheet: "S1".into(),
        coord: b1,
        raw: "東京都".into(),
        kind: None,
        phonetic: Some("とうきょうと".into()),
    }])
    .unwrap();
    let r2 = sess.recalculate();
    assert!(r2
        .changed
        .iter()
        .any(|c| c.coord == a1 && c.value == EvaluatedCellValue::Text("とうきょうと".into())));

    // Row insertion shifts B1 -> B2 and rewrites =PHONETIC(B1) -> =PHONETIC(B2)
    sess.apply_axis_edit(
        "S1",
        AxisEdit {
            axis: Axis::Row,
            kind: EditKind::Insert,
            at: 0,
            count: 1,
            cross: None,
        },
        AxisBudget::default(),
    )
    .unwrap();
    assert_eq!(
        sess.workbook()
            .evaluate_formula_on_sheet("S1", "=PHONETIC(B2)"),
        EvaluatedCellValue::Text("とうきょうと".into())
    );

    let mut sort_sheet = SheetEngine::new("Sort");
    let r0 = PackedCellCoordinate::new(0, 0).unwrap();
    let r1_coord = PackedCellCoordinate::new(1, 0).unwrap();
    sort_sheet.set_cell_typed_with_phonetic_coord(r0, "山", None, Some("ヤマ"));
    sort_sheet.set_cell_typed_with_phonetic_coord(r1_coord, "川", None, Some("カワ"));
    sort_sheet
        .sort_rows(
            0,
            1,
            &[SortKey {
                col: 0,
                ascending: false,
            }],
            false,
        )
        .unwrap();
    assert_eq!(sort_sheet.cell_phonetic_coord(r0), Some("カワ"));
    assert_eq!(sort_sheet.cell_phonetic_coord(r1_coord), Some("ヤマ"));
}
