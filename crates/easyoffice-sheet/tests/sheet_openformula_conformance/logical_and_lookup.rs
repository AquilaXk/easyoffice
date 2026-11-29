use super::{assert_bool, assert_err, assert_num, assert_text, eval};
use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine, WorkbookEngine};

#[test]
fn logical_error_predicates_and_short_circuit_forms() {
    let mut eng = SheetEngine::new("S");
    eng.set_cell("A1", "=1/0").unwrap();
    eng.set_cell("A2", "hello").unwrap();
    eng.set_cell("A3", "TRUE").unwrap();

    assert_bool(&mut eng, "=AND(TRUE,1>0,NOT(FALSE))", true);
    assert_bool(&mut eng, "=OR(FALSE,1=2,TRUE)", true);
    assert_bool(&mut eng, "=XOR(TRUE,FALSE,FALSE)", true);
    assert_bool(&mut eng, "=XOR(TRUE,TRUE)", false);
    assert_num(&mut eng, "=IF(1<2,10,1/0)", 10.0, 0.0);
    assert_num(&mut eng, "=IFS(1>2,1,2=2,22,TRUE,99)", 22.0, 0.0);
    assert_text(&mut eng, "=SWITCH(2,1,\"one\",2,\"two\",\"other\")", "two");
    assert_num(&mut eng, "=IFERROR(1/0,42)", 42.0, 0.0);
    assert_num(&mut eng, "=IFNA(NA(),99)", 99.0, 0.0);
    assert_err(&mut eng, "=IFNA(1/0,99)", FormulaError::DivByZero);

    assert_bool(&mut eng, "=ISBLANK(Z99)", true);
    assert_bool(&mut eng, "=ISERR(A1)", true);
    assert_bool(&mut eng, "=ISERR(NA())", false);
    assert_bool(&mut eng, "=ISERROR(NA())", true);
    assert_bool(&mut eng, "=ISNA(NA())", true);
    assert_bool(&mut eng, "=ISFORMULA(A1)", true);
    assert_bool(&mut eng, "=ISFORMULA(A2)", false);
    assert_bool(&mut eng, "=ISLOGICAL(A3)", true);
    assert_bool(&mut eng, "=ISNONTEXT(A3)", true);
    assert_bool(&mut eng, "=ISNUMBER(42)", true);
    assert_bool(&mut eng, "=ISTEXT(A2)", true);
    assert_bool(&mut eng, "=ISEVEN(4)", true);
    assert_bool(&mut eng, "=ISODD(7)", true);
    assert_bool(&mut eng, "=ISREF(A1)", true);
    assert_bool(&mut eng, "=ISREF(42)", false);

    assert_num(&mut eng, "=ERROR.TYPE(NA())", 7.0, 0.0);
    assert_num(&mut eng, "=TYPE(A2)", 2.0, 0.0);
    assert_num(&mut eng, "=N(TRUE)", 1.0, 0.0);
    assert_text(&mut eng, "=T(A2)", "hello");
    assert_text(&mut eng, "=T(42)", "");
    assert_text(&mut eng, "=FORMULATEXT(A1)", "=1/0");
}

#[test]
fn reference_lookup_and_sheet_info_semantics() {
    let mut eng = SheetEngine::new("S");
    for (r, k, v) in [(1, "apple", "10"), (2, "banana", "20"), (3, "cherry", "30")] {
        eng.set_cell(&format!("A{r}"), k).unwrap();
        eng.set_cell(&format!("B{r}"), v).unwrap();
    }
    eng.set_cell("C1", "=SUM(A1:B3)").unwrap();

    assert_text(&mut eng, "=ADDRESS(2,3,4,TRUE,\"Data\")", "Data!C2");
    assert_num(&mut eng, "=AREAS(A1:B2)", 1.0, 0.0);
    assert_num(&mut eng, "=COLUMN(C5)", 3.0, 0.0);
    assert_num(&mut eng, "=COLUMNS(A1:D3)", 4.0, 0.0);
    assert_num(&mut eng, "=ROW(C5)", 5.0, 0.0);
    assert_num(&mut eng, "=ROWS(A1:D3)", 3.0, 0.0);

    assert_num(&mut eng, "=CHOOSE(2,10,20,30)", 20.0, 0.0);
    assert_num(&mut eng, "=VLOOKUP(\"banana\",A1:B3,2,FALSE)", 20.0, 0.0);
    assert_text(&mut eng, "=HLOOKUP(\"apple\",A1:B3,3,FALSE)", "cherry");
    assert_num(&mut eng, "=LOOKUP(\"cherry\",A1:A3,B1:B3)", 30.0, 0.0);
    assert_num(&mut eng, "=INDEX(A1:B3,2,2)", 20.0, 0.0);
    assert_num(&mut eng, "=MATCH(\"banana\",A1:A3,0)", 2.0, 0.0);
    assert_num(&mut eng, "=XLOOKUP(\"banana\",A1:A3,B1:B3)", 20.0, 0.0);
    assert_text(
        &mut eng,
        "=XLOOKUP(\"missing\",A1:A3,B1:B3,\"fallback\")",
        "fallback",
    );
    assert_num(&mut eng, "=XMATCH(\"cherry\",A1:A3,0)", 3.0, 0.0);
    assert_num(&mut eng, "=INDIRECT(\"B\"&2)", 20.0, 0.0);
    assert_num(&mut eng, "=SUM(OFFSET(A1,1,1,2,1))", 50.0, 0.0);

    assert_text(
        &mut eng,
        "=HYPERLINK(\"https://example.org\",\"docs\")",
        "docs",
    );
    assert_num(&mut eng, "=SHEETS()", 1.0, 0.0);
    assert_err(&mut eng, "=SHEET()", FormulaError::Na);
    let mut wb = WorkbookEngine::new();
    wb.add_sheet("First");
    wb.add_sheet("Second");
    assert_eq!(
        wb.evaluate_formula_on_sheet("Second", "=SHEET()"),
        EvaluatedCellValue::Number(2.0)
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("First", "=SHEET(\"Second\")"),
        EvaluatedCellValue::Number(2.0)
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("First", "=SHEETS()"),
        EvaluatedCellValue::Number(2.0)
    );
    assert_text(&mut eng, "=CELL(\"type\",A1)", "l");
    assert_text(&mut eng, "=CELL(\"type\",B1)", "v");
    match eval(&mut eng, "=INFO(\"system\")") {
        EvaluatedCellValue::Text(t) => assert!(!t.is_empty()),
        other => panic!("INFO(\"system\"): {other:?}"),
    }
}
