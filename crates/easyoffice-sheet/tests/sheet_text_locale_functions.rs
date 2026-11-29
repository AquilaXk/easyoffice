//! Clean-room locale function tests for `BAHTTEXT` (Thai Royal Institute currency wording),
//! `EUROCONVERT` (EC Council Regulation 2866/98 fixed irrevocable euro conversion rates and
//! triangulation rounding), `JIS`, and `PHONETIC` (PD-271).
#![allow(clippy::unwrap_used)]

mod dynamic_support;
use dynamic_support::new_empty_model;

fn eval(formula: &str) -> String {
    let mut model = new_empty_model();
    model._set("A1", formula);
    model.evaluate();
    model._get_text("A1")
}

#[test]
fn bahttext_formats_integer_satang_and_coerced_inputs() {
    assert_eq!(eval("=BAHTTEXT(0)"), "ศูนย์บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(1)"), "หนึ่งบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(21)"), "ยี่สิบเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(407.05)"), "สี่ร้อยเจ็ดบาทห้าสตางค์");
    assert_eq!(eval("=BAHTTEXT(-89.75)"), "ลบแปดสิบเก้าบาทเจ็ดสิบห้าสตางค์");
    assert_eq!(eval("=BAHTTEXT(0.642)"), "หกสิบสี่สตางค์");
    assert_eq!(eval("=BAHTTEXT(\"250\")"), "สองร้อยห้าสิบบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(TRUE)"), "หนึ่งบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(B1)"), "ศูนย์บาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(\"invalid\")"), "#VALUE!");
    assert_eq!(eval("=BAHTTEXT(#NAME?)"), "#NAME?");
}

#[test]
fn bahttext_large_myriad_powers_and_thai_et_yi_rules() {
    assert_eq!(eval("=BAHTTEXT(2560)"), "สองพันห้าร้อยหกสิบบาทถ้วน");
    assert_eq!(
        eval("=BAHTTEXT(9876543210)"),
        "เก้าพันแปดร้อยเจ็ดสิบหกล้านห้าแสนสี่หมื่นสามพันสองร้อยสิบบาทถ้วน"
    );
    assert_eq!(eval("=BAHTTEXT(1000011)"), "หนึ่งล้านสิบเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(20000000)"), "ยี่สิบล้านบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(31)"), "สามสิบเอ็ดบาทถ้วน");
    assert_eq!(eval("=BAHTTEXT(20)"), "ยี่สิบบาทถ้วน");
}

#[test]
fn bahttext_decimal_satang_rounding_carry_and_precision_bounds() {
    // Decimal-rounded cents avoid binary 0.57*100 truncation (`56.999...`).
    assert_eq!(eval("=BAHTTEXT(0.57)"), "ห้าสิบเจ็ดสตางค์");
    assert_eq!(eval("=BAHTTEXT(4.29)"), "สี่บาทยี่สิบเก้าสตางค์");
    // 1.999 rounds to 2.00 baht with no satang remainder.
    assert_eq!(eval("=BAHTTEXT(1.999)"), "สองบาทถ้วน");
    // Exceeding exact whole-digit representation fails closed with `#VALUE!`.
    assert_eq!(eval("=BAHTTEXT(1E+15)"), "#VALUE!");
    assert_eq!(eval("=BAHTTEXT(-1E+300)"), "#VALUE!");
}

#[test]
fn bahttext_works_per_element_of_an_array() {
    let mut model = new_empty_model();
    model._set("A1", "=BAHTTEXT({2,0;21,\"bad\"})");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "สองบาทถ้วน");
    assert_eq!(model._get_text("B1"), "ศูนย์บาทถ้วน");
    assert_eq!(model._get_text("A2"), "ยี่สิบเอ็ดบาทถ้วน");
    assert_eq!(model._get_text("B2"), "#VALUE!");
}

#[test]
fn euroconvert_applies_ec_regulation_2866_98_rates() {
    // Fixed EC Reg 2866/98 conversion factors and per-currency display rounding decimals.
    assert_eq!(eval("=EUROCONVERT(2.5,\"DEM\",\"EUR\")"), "1.28");
    assert_eq!(eval("=EUROCONVERT(5,\"FRF\",\"EUR\",TRUE,3)"), "0.762");
    assert_eq!(eval("=EUROCONVERT(5,\"FRF\",\"EUR\",FALSE,3)"), "0.76");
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
fn euroconvert_triangulates_via_eur_with_intermediate_precision() {
    assert_eq!(eval("=EUROCONVERT(200,\"DEM\",\"FRF\")"), "670.77");
    assert_eq!(eval("=EUROCONVERT(200,\"DEM\",\"FRF\",FALSE,3)"), "670.77");
    assert_eq!(eval("=EUROCONVERT(10,\"FRF\",\"DEM\",FALSE,3)"), "2.98");
    assert_eq!(eval("=EUROCONVERT(100,\"ATS\",\"PTE\")"), "1457");
    // 200 DEM -> 102.258376... EUR -> truncated/rounded to 3 digits: 102.258 EUR -> * 6.55957
    assert_eq!(
        eval("=EUROCONVERT(200,\"DEM\",\"FRF\",TRUE,3)"),
        "670.76850906"
    );
}

#[test]
fn euroconvert_validates_currency_codes_types_and_arity() {
    assert_eq!(eval("=EUROCONVERT(3.14159,\"DEM\",\"DEM\")"), "3.14159");
    assert_eq!(
        eval("=EUROCONVERT(3.14159,\"EUR\",\"EUR\",FALSE,3)"),
        "3.14159"
    );
    assert_eq!(eval("=EUROCONVERT(1,\"DEM\",\"DEM\",TRUE,2)"), "#VALUE!");
    assert_eq!(eval("=EUROCONVERT(2.5,\"dem\",\"Eur\")"), "1.28");
    assert_eq!(eval("=EUROCONVERT(\"2.5\",\"DEM\",\"EUR\")"), "1.28");
    assert_eq!(eval("=EUROCONVERT(\"bad\",\"DEM\",\"EUR\")"), "#VALUE!");
    assert_eq!(eval("=EUROCONVERT(#NAME?,\"DEM\",\"EUR\")"), "#NAME?");
    assert_eq!(eval("=EUROCONVERT(1,#NAME?,\"EUR\")"), "#NAME?");
    for formula in [
        "=EUROCONVERT(1,\"USD\",\"EUR\")",
        "=EUROCONVERT(1,\"EUR\",\"GBP\")",
        "=EUROCONVERT(1,\"EURO\",\"DEM\")",
        "=EUROCONVERT(1,\"\",\"DEM\")",
        "=EUROCONVERT(1,1,\"DEM\")",
        "=EUROCONVERT(1,\"DEM\",TRUE)",
        "=EUROCONVERT(1,B1,\"DEM\")",
        "=EUROCONVERT(1,\"EUR\",\"DEM\",\"bad\")",
        "=EUROCONVERT(1,\"DEM\")",
        "=EUROCONVERT(1,\"DEM\",\"EUR\",TRUE,3,1)",
    ] {
        assert_eq!(eval(formula), "#VALUE!", "{formula}");
    }
    assert_eq!(eval("=EUROCONVERT(1,\"EUR\",\"DEM\",1)"), "1.95583");
    assert_eq!(eval("=EUROCONVERT(1,\"EUR\",\"DEM\",0)"), "1.96");
}

#[test]
fn euroconvert_reads_the_triangulation_precision_as_a_vba_integer() {
    for formula in [
        "=EUROCONVERT(1,\"FRF\",\"DEM\",TRUE,2)",
        "=EUROCONVERT(1,\"FRF\",\"DEM\",TRUE,0)",
        "=EUROCONVERT(1,\"FRF\",\"DEM\",TRUE,-3)",
        "=EUROCONVERT(1,\"FRF\",\"DEM\",TRUE,\"test\")",
        "=EUROCONVERT(1,\"EUR\",\"DEM\",TRUE,2)",
        "=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,2.5)",
    ] {
        assert_eq!(eval(formula), "#VALUE!", "{formula}");
    }
    let cases = [
        ("3.1", "0.152"),
        ("3.4", "0.152"),
        ("3.5", "0.1524"),
        ("3.9", "0.1524"),
        ("2.9", "0.152"),
        ("4.5", "0.1524"),
        ("5.5", "0.152449"),
        ("\"3.9\"", "0.1524"),
        ("\"4\"", "0.1524"),
        ("20", "0.15244901723741"),
        ("32767", "0.15244901723741"),
    ];
    for (precision, expected) in cases {
        assert_eq!(
            eval(&format!("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,{precision})")),
            expected,
            "{precision}"
        );
    }
    // values above the VBA Integer limit overflow
    assert_eq!(eval("=EUROCONVERT(1,\"FRF\",\"EUR\",TRUE,32768)"), "#NUM!");
}

#[test]
fn euroconvert_overflow_is_num_error() {
    assert_eq!(eval("=EUROCONVERT(1E+308,\"EUR\",\"ITL\",TRUE)"), "#NUM!");
    assert_eq!(eval("=EUROCONVERT(1E+308,\"EUR\",\"ITL\")"), "#NUM!");
    assert_eq!(eval("=EUROCONVERT(1E+308,\"EUR\",\"EUR\")"), "1E+308");
}

#[test]
fn euroconvert_takes_no_multi_cell_argument() {
    let mut model = new_empty_model();
    model._set("B1", "1.2");
    model._set("C1", "2.4");
    model._set("A1", "=EUROCONVERT(B1:C1,\"DEM\",\"EUR\")");
    model._set("A2", "=EUROCONVERT(B1:B1,\"DEM\",\"EUR\")");
    model._set("A3", "=EUROCONVERT(1,\"DEM\",\"EUR\",TRUE,B1:C1)");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "#VALUE!");
    assert_eq!(model._get_text("A2"), "0.61");
    assert_eq!(model._get_text("A3"), "#VALUE!");
}

#[test]
fn jis_widens_the_same_way_dbcs_does() {
    // DBCS and JIS are the same function under two names.
    assert_eq!(eval("=JIS(\"ABC 123\")"), "ＡＢＣ　１２３");
    assert_eq!(eval("=JIS(\"¢£¬¯¦¥₩\")"), "￠￡￢￣￤￥￦");
    assert_eq!(eval("=JIS(\"ｶﾀｶﾅ･ｰ｢｣｡､\")"), "カタカナ・ー「」。、");
    assert_eq!(eval("=JIS(\"ｶﾞｷﾞｸﾞｹﾞｺﾞ\")"), "ガギグゲゴ");
    assert_eq!(eval("=JIS(\"ﾊﾟﾋﾟﾌﾟﾍﾟﾎﾟｳﾞ\")"), "パピプペポヴ");
    assert_eq!(eval("=JIS(\"한글\")"), "한글");
    assert_eq!(eval("=JIS(\"abc\")"), eval("=DBCS(\"abc\")"));
    assert_eq!(eval("=JIS()"), "#VALUE!");
    assert_eq!(eval("=JIS(\"a\",\"b\")"), "#VALUE!");
    let mut model = new_empty_model();
    model._set("A1", "=JIS({\"a\",\"1\"})");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "ａ");
    assert_eq!(model._get_text("B1"), "１");
}

#[test]
fn phonetic_gives_the_text_of_the_first_cell() {
    // The engine holds no furigana (the XLSX reader drops `rPh` runs), so every cell is one
    // without: the reference app gives the cell's own text.
    let mut model = new_empty_model();
    model._set("B1", "東京都");
    model._set("B2", "大阪府");
    model._set("B3", "12.5");
    model._set("A1", "=PHONETIC(B1)");
    model._set("A2", "=PHONETIC(B1:B2)");
    model._set("A3", "=PHONETIC(B3)");
    model._set("A4", "=PHONETIC(\"かな\")");
    model._set("A5", "=PHONETIC(C9)");
    model._set("A6", "=PHONETIC(B1,B2)");
    model._set("A7", "=PHONETIC()");
    model._set("A8", "=PHONETIC(#N/A)");
    model.evaluate();
    assert_eq!(model._get_text("A1"), "東京都");
    // a range gives its upper left cell
    assert_eq!(model._get_text("A2"), "東京都");
    assert_eq!(model._get_text("A3"), "12.5");
    assert_eq!(model._get_text("A4"), "かな");
    assert_eq!(model._get_text("A5"), "");
    assert_eq!(model._get_text("A6"), "#VALUE!");
    assert_eq!(model._get_text("A7"), "#VALUE!");
    assert_eq!(model._get_text("A8"), "#N/A");
}

#[test]
fn phonetic_uses_stored_reading_across_sheets_sort_axis_and_recalc_session() {
    use easyoffice_sheet::{
        Axis, AxisBudget, AxisEdit, CellValueKind, EditKind, EvaluatedCellValue,
        PackedCellCoordinate, RecalcSession, SortKey, TypedCellChange, WorkbookEngine,
    };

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
        .set_cell_typed_with_phonetic_coord(c2, "001", Some(CellValueKind::Text), Some("ゼロ"));
    wb.sheet_mut("S2")
        .unwrap()
        .set_cell_typed_with_phonetic_coord(b1, "北海道", None, Some("ホッカイドウ"));

    // Direct reference, multi-cell upper-left, cross-sheet, INDIRECT, OFFSET, formula cell fallback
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
        EvaluatedCellValue::Text("ゼロ".into())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(OFFSET(A1,1,1))"),
        EvaluatedCellValue::Text("おおさかふ".into())
    );
    wb.set_cell("S1", "D1", "=\"東京都\"").unwrap();
    assert_eq!(
        wb.evaluate_formula_on_sheet("S1", "=PHONETIC(D1)"),
        EvaluatedCellValue::Text("東京都".into())
    );

    // Axis row insertion shifts phonetic coordinates and triggers dependency recalculation.
    let mut sess = RecalcSession::new(wb).unwrap();
    let a1 = PackedCellCoordinate::parse_a1("A1").unwrap();
    let a2 = PackedCellCoordinate::parse_a1("A2").unwrap();
    let base_bytes = sess.footprint().raw_bytes;
    assert!(base_bytes >= "トウキョウト".len());
    sess.set_cell("S1", a1, "=PHONETIC(B1)").unwrap();
    let r1 = sess.recalculate();
    assert!(r1
        .changed
        .iter()
        .any(|c| c.coord == a1 && c.value == EvaluatedCellValue::Text("トウキョウト".into())));

    // Updating only the phonetic string (same base text!) invalidates A1 and updates raw_bytes.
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

    // Clearing phonetic falls back to cell text cleanly.
    sess.apply_typed(&[TypedCellChange {
        sheet: "S1".into(),
        coord: b1,
        raw: "東京都".into(),
        kind: None,
        phonetic: None,
    }])
    .unwrap();
    let r3 = sess.recalculate();
    assert!(r3
        .changed
        .iter()
        .any(|c| c.coord == a1 && c.value == EvaluatedCellValue::Text("東京都".into())));

    // Restoring furigana then inserting row 1 shifts B1 -> B2 while A1 (=PHONETIC(B1) -> =PHONETIC(B2)).
    sess.apply_typed(&[TypedCellChange {
        sheet: "S1".into(),
        coord: b1,
        raw: "東京都".into(),
        kind: None,
        phonetic: Some("トウキョウト".into()),
    }])
    .unwrap();
    sess.recalculate();
    let (_, after_insert) = sess
        .apply_axis_edit(
            "S1",
            AxisEdit {
                axis: Axis::Row,
                kind: EditKind::Insert,
                at: 0,
                count: 1,
                cols: None,
            },
            AxisBudget::default(),
        )
        .unwrap();
    assert!(after_insert.changed.iter().all(|c| c.coord != a2));
    assert_eq!(
        sess.workbook()
            .evaluate_formula_on_sheet("S1", "=PHONETIC(B2)"),
        EvaluatedCellValue::Text("トウキョウト".into())
    );

    // Sorting rows moves each cell's furigana alongside its row!
    let mut sort_sheet = easyoffice_sheet::SheetEngine::new("Sort");
    let r0 = PackedCellCoordinate::new(0, 0).unwrap();
    let r1 = PackedCellCoordinate::new(1, 0).unwrap();
    sort_sheet.set_cell_typed_with_phonetic_coord(r0, "山", None, Some("ヤマ"));
    sort_sheet.set_cell_typed_with_phonetic_coord(r1, "川", None, Some("カワ"));
    sort_sheet
        .set_cell("B1", "20")
        .and_then(|_| sort_sheet.set_cell("B2", "10"))
        .unwrap();
    sort_sheet
        .sort_rows(0, 1, &[SortKey::asc(1)], false)
        .unwrap();
    assert_eq!(sort_sheet.cell_phonetic_coord(r0), Some("カワ"));
    assert_eq!(sort_sheet.cell_phonetic_coord(r1), Some("ヤマ"));
}
