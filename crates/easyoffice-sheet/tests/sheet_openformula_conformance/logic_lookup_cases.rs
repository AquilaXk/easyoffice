//! Focused OASIS OpenFormula 1.3 & ECMA-376 logical, information, lookup, reference,
//! coercion, and error-predicate conformance cases (`105` tests).

use super::{assert_bool, assert_err, assert_num, assert_text};
use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine, WorkbookEngine};

fn b(formula: &str, expected: bool) {
    let mut eng = SheetEngine::new("S");
    assert_bool(&mut eng, formula, expected);
}

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-12);
}

fn t(formula: &str, expected: &str) {
    let mut eng = SheetEngine::new("S");
    assert_text(&mut eng, formula, expected);
}

fn er(formula: &str, err: FormulaError) {
    let mut eng = SheetEngine::new("S");
    assert_err(&mut eng, formula, err);
}

#[test]
fn true_fn() {
    b("=TRUE()", true);
}
#[test]
fn false_fn() {
    b("=FALSE()", false);
}
#[test]
fn and_all_true() {
    b("=AND(TRUE,1,2>1)", true);
}
#[test]
fn and_with_zero_false() {
    b("=AND(TRUE,0,TRUE)", false);
}
#[test]
fn and_error_propagates() {
    er("=AND(FALSE,1/0)", FormulaError::DivByZero);
}
#[test]
fn or_any_true() {
    b("=OR(FALSE,0,5=5)", true);
}
#[test]
fn or_all_false() {
    b("=OR(FALSE,0,1>2)", false);
}
#[test]
fn not_true() {
    b("=NOT(TRUE)", false);
}
#[test]
fn not_zero() {
    b("=NOT(0)", true);
}
#[test]
fn xor_odd_trues() {
    b("=XOR(TRUE,FALSE,TRUE,TRUE)", true);
}
#[test]
fn xor_even_trues() {
    b("=XOR(TRUE,TRUE,FALSE)", false);
}

#[test]
fn if_true_skips_div0() {
    n("=IF(TRUE,42,1/0)", 42.0);
}
#[test]
fn if_false_skips_na() {
    n("=IF(FALSE,NA(),99)", 99.0);
}
#[test]
fn if_two_args_false_boolean() {
    b("=IF(FALSE,10)", false);
}
#[test]
fn ifs_second_branch() {
    n("=IFS(FALSE,1,TRUE,22,TRUE,33)", 22.0);
}
#[test]
fn ifs_no_match_na() {
    er("=IFS(FALSE,1,FALSE,2)", FormulaError::Na);
}
#[test]
fn switch_match_with_default() {
    t("=SWITCH(2,1,\"one\",2,\"two\",\"other\")", "two");
}
#[test]
fn switch_fallback_default() {
    t("=SWITCH(9,1,\"one\",2,\"two\",\"fallback\")", "fallback");
}
#[test]
fn switch_no_match_na() {
    er("=SWITCH(9,1,\"one\",2,\"two\")", FormulaError::Na);
}
#[test]
fn iferror_catches_div0() {
    n("=IFERROR(1/0,7)", 7.0);
}
#[test]
fn iferror_catches_na() {
    n("=IFERROR(NA(),8)", 8.0);
}
#[test]
fn iferror_passes_ok() {
    n("=IFERROR(12,99)", 12.0);
}
#[test]
fn ifna_catches_na() {
    n("=IFNA(NA(),5)", 5.0);
}
#[test]
fn ifna_does_not_catch_div0() {
    er("=IFNA(1/0,5)", FormulaError::DivByZero);
}

#[test]
fn isblank_empty_cell() {
    b("=ISBLANK(Z9)", true);
}
#[test]
fn isblank_empty_string_false() {
    b("=ISBLANK(\"\")", false);
}
#[test]
fn isnumber_num_true() {
    b("=ISNUMBER(3.14)", true);
}
#[test]
fn isnumber_text_false() {
    b("=ISNUMBER(\"3.14\")", false);
}
#[test]
fn istext_string_true() {
    b("=ISTEXT(\"abc\")", true);
}
#[test]
fn istext_number_false() {
    b("=ISTEXT(123)", false);
}
#[test]
fn isnontext_number_true() {
    b("=ISNONTEXT(123)", true);
}
#[test]
fn isnontext_empty_cell_true() {
    b("=ISNONTEXT(Z9)", true);
}
#[test]
fn islogical_bool_true() {
    b("=ISLOGICAL(FALSE)", true);
}
#[test]
fn islogical_one_false() {
    b("=ISLOGICAL(1)", false);
}
#[test]
fn iseven_true() {
    b("=ISEVEN(8)", true);
}
#[test]
fn iseven_truncates_frac() {
    b("=ISEVEN(4.9)", true);
}
#[test]
fn isodd_true() {
    b("=ISODD(7)", true);
}
#[test]
fn isodd_negative() {
    b("=ISODD(-3)", true);
}
#[test]
fn isna_true() {
    b("=ISNA(NA())", true);
}
#[test]
fn isna_div0_false() {
    b("=ISNA(1/0)", false);
}
#[test]
fn iserr_div0_true() {
    b("=ISERR(1/0)", true);
}
#[test]
fn iserr_na_false() {
    b("=ISERR(NA())", false);
}
#[test]
fn iserror_na_true() {
    b("=ISERROR(NA())", true);
}
#[test]
fn iserror_value_true() {
    b("=ISERROR(#VALUE!)", true);
}
#[test]
fn n_of_number() {
    n("=N(42)", 42.0);
}
#[test]
fn n_of_true() {
    n("=N(TRUE)", 1.0);
}
#[test]
fn n_of_text() {
    n("=N(\"hello\")", 0.0);
}
#[test]
fn n_of_error_propagates() {
    er("=N(1/0)", FormulaError::DivByZero);
}
#[test]
fn na_fn() {
    er("=NA()", FormulaError::Na);
}
#[test]
fn type_number() {
    n("=TYPE(10)", 1.0);
}
#[test]
fn type_text() {
    n("=TYPE(\"x\")", 2.0);
}
#[test]
fn type_bool() {
    n("=TYPE(TRUE)", 4.0);
}
#[test]
fn type_error() {
    n("=TYPE(#REF!)", 16.0);
}
#[test]
fn type_array() {
    n("=TYPE({1,2})", 64.0);
}
#[test]
fn error_type_null_aliased_to_value() {
    n("=ERROR.TYPE(#NULL!)", 3.0);
}
#[test]
fn error_type_div0() {
    n("=ERROR.TYPE(#DIV/0!)", 2.0);
}
#[test]
fn error_type_value() {
    n("=ERROR.TYPE(#VALUE!)", 3.0);
}
#[test]
fn error_type_ref() {
    n("=ERROR.TYPE(#REF!)", 4.0);
}
#[test]
fn error_type_name() {
    n("=ERROR.TYPE(#NAME?)", 5.0);
}
#[test]
fn error_type_num() {
    n("=ERROR.TYPE(#NUM!)", 6.0);
}
#[test]
fn error_type_na() {
    n("=ERROR.TYPE(NA())", 7.0);
}
#[test]
fn error_type_non_error_na() {
    er("=ERROR.TYPE(10)", FormulaError::Na);
}

#[test]
fn isref_cell() {
    b("=ISREF(A1)", true);
}
#[test]
fn isref_range() {
    b("=ISREF(A1:C3)", true);
}
#[test]
fn isref_scalar_false() {
    b("=ISREF(123)", false);
}
#[test]
fn isref_indirect_good() {
    b("=ISREF(INDIRECT(\"B4\"))", true);
}
#[test]
fn isref_indirect_bad() {
    b("=ISREF(INDIRECT(\"!bad!\"))", false);
}
#[test]
fn isref_offset_good() {
    b("=ISREF(OFFSET(A1,2,2))", true);
}
#[test]
fn isref_offset_oob_false() {
    b("=ISREF(OFFSET(A1,-1,0))", false);
}
#[test]
fn isformula_literal_false() {
    b("=ISFORMULA(A1)", false);
}
#[test]
fn formulatest_non_formula_na() {
    er("=FORMULATEXT(A1)", FormulaError::Na);
}
#[test]
fn areas_single_range() {
    n("=AREAS(A1:C5)", 1.0);
}
#[test]
fn row_arg_a5() {
    n("=ROW(A5)", 5.0);
}
#[test]
fn column_arg_d1() {
    n("=COLUMN(D1)", 4.0);
}
#[test]
fn rows_rect() {
    n("=ROWS(B2:D6)", 5.0);
}
#[test]
fn columns_rect() {
    n("=COLUMNS(B2:D6)", 3.0);
}
#[test]
fn address_abs() {
    t("=ADDRESS(4,3,1)", "$C$4");
}
#[test]
fn address_rel_a1() {
    t("=ADDRESS(4,3,4)", "C4");
}
#[test]
fn address_r1c1() {
    t("=ADDRESS(4,3,1,FALSE)", "R4C3");
}
#[test]
fn address_with_sheet_spaces() {
    t("=ADDRESS(2,1,1,TRUE,\"Sales Q1\")", "'Sales Q1'!$A$2");
}
#[test]
fn sheets_standalone() {
    n("=SHEETS()", 1.0);
}
#[test]
fn sheet_standalone_na() {
    er("=SHEET()", FormulaError::Na);
}
#[test]
fn info_recalc_auto() {
    t("=INFO(\"recalc\")", "Automatic");
}
#[test]
fn info_unknown_value() {
    er("=INFO(\"bad_key\")", FormulaError::Value);
}
#[test]
fn cell_row_b4() {
    n("=CELL(\"row\",B4)", 4.0);
}
#[test]
fn cell_col_b4() {
    n("=CELL(\"col\",B4)", 2.0);
}
#[test]
fn cell_address_b4() {
    t("=CELL(\"address\",B4)", "$B$4");
}
#[test]
fn cell_bad_info_value() {
    er("=CELL(\"bad\",B4)", FormulaError::Value);
}

#[test]
fn choose_second() {
    t("=CHOOSE(2,\"alpha\",\"beta\",\"gamma\")", "beta");
}
#[test]
fn choose_oob_value() {
    er("=CHOOSE(0,\"a\",\"b\")", FormulaError::Value);
}
#[test]
fn index_2d_cell() {
    n("=INDEX({10,20;30,40},2,1)", 30.0);
}
#[test]
fn index_row_zero_col_slice_sum() {
    n("=SUM(INDEX({1,2;3,4},0,2))", 6.0);
}
#[test]
fn index_oob_ref() {
    er("=INDEX({1,2;3,4},3,1)", FormulaError::Ref);
}
#[test]
fn match_exact() {
    n("=MATCH(30,{10,20,30,40},0)", 3.0);
}
#[test]
fn match_asc_approx() {
    n("=MATCH(25,{10,20,30,40},1)", 2.0);
}
#[test]
fn match_desc_approx() {
    n("=MATCH(25,{40,30,20,10},-1)", 2.0);
}
#[test]
fn match_wildcard() {
    n("=MATCH(\"b*\",{\"alpha\",\"bravo\",\"charlie\"},0)", 2.0);
}
#[test]
fn xmatch_reverse_exact() {
    n("=XMATCH(\"x\",{\"x\",\"y\",\"x\"},0,-1)", 3.0);
}
#[test]
fn xmatch_wildcard() {
    n("=XMATCH(\"ch*\",{\"alpha\",\"bravo\",\"charlie\"},2)", 3.0);
}
#[test]
fn lookup_vector_form() {
    n("=LOOKUP(25,{10,20,30},{100,200,300})", 200.0);
}

#[test]
fn vlookup_hlookup_xlookup_and_multisheet_info() {
    let mut wb = WorkbookEngine::new();
    wb.add_sheet("Data");
    wb.add_sheet("Summary");
    for (rn_idx, &(k, v)) in [("k1", "10"), ("k2", "20"), ("k3", "30")]
        .iter()
        .enumerate()
    {
        let rn = rn_idx + 1;
        wb.set_cell("Data", &format!("A{rn}"), k).unwrap();
        wb.set_cell("Data", &format!("B{rn}"), v).unwrap();
    }
    assert_eq!(
        wb.evaluate_formula_on_sheet("Summary", "=VLOOKUP(\"k2\",Data!A1:B3,2,FALSE)"),
        EvaluatedCellValue::Number(20.0)
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("Summary", "=HLOOKUP(\"k1\",Data!A1:B3,2,FALSE)"),
        EvaluatedCellValue::Text("k2".to_string())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("Summary", "=XLOOKUP(\"k4\",Data!A1:A3,Data!B1:B3,\"none\")"),
        EvaluatedCellValue::Text("none".to_string())
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("Summary", "=SHEET()"),
        EvaluatedCellValue::Number(2.0)
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("Summary", "=SHEET(Data!A1)"),
        EvaluatedCellValue::Number(1.0)
    );
    assert_eq!(
        wb.evaluate_formula_on_sheet("Summary", "=SHEETS()"),
        EvaluatedCellValue::Number(2.0)
    );
}
