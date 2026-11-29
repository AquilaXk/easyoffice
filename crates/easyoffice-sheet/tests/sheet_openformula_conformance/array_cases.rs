//! Focused dynamic array, lambda combinator, array shaping, and `SUBTOTAL`/`AGGREGATE`
//! conformance cases (`75` tests).

use super::{assert_bool, assert_err, assert_num, assert_rel, assert_text};
use easyoffice_sheet::{FormulaError, SheetEngine};

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-11);
}

fn b(formula: &str, expected: bool) {
    let mut eng = SheetEngine::new("S");
    assert_bool(&mut eng, formula, expected);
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
fn sort_asc_first() {
    n("=INDEX(SORT({40;10;30;20}),1,1)", 10.0);
}
#[test]
fn sort_desc_first() {
    n("=INDEX(SORT({40;10;30;20},1,-1),1,1)", 40.0);
}
#[test]
fn sort_by_col_horiz() {
    n("=INDEX(SORT({30,10,20},1,1,TRUE),1,1)", 10.0);
}
#[test]
fn sort_bad_order_value() {
    er("=SORT({1;2},1,0)", FormulaError::Value);
}
#[test]
fn sortby_secondary_key() {
    t(
        "=INDEX(SORTBY({\"c\";\"a\";\"b\"},{2;1;1},1,{\"c\";\"a\";\"b\"},-1),2,1)",
        "a",
    );
}
#[test]
fn sortby_len_mismatch_value() {
    er("=SORTBY({1;2;3},{1;2})", FormulaError::Value);
}
#[test]
fn unique_rows_count() {
    n("=ROWS(UNIQUE({1;2;1;3;2}))", 3.0);
}
#[test]
fn unique_exactly_once() {
    n("=SUM(UNIQUE({1;2;1;3;2},FALSE,TRUE))", 3.0);
}
#[test]
fn unique_by_col() {
    n("=COLUMNS(UNIQUE({1,2,1,3},TRUE))", 3.0);
}
#[test]
fn filter_matching_sum() {
    n("=SUM(FILTER({10,20,30,40},{TRUE,FALSE,TRUE,FALSE}))", 40.0);
}
#[test]
fn filter_if_empty_fallback() {
    t("=FILTER({1,2},{FALSE,FALSE},\"empty\")", "empty");
}
#[test]
fn filter_no_match_calc() {
    er("=FILTER({1,2},{FALSE,FALSE})", FormulaError::Calc);
}
#[test]
fn filter_shape_mismatch_value() {
    er("=FILTER({1,2},{TRUE,FALSE,TRUE})", FormulaError::Value);
}

#[test]
fn sequence_sum_arithmetic() {
    n("=SUM(SEQUENCE(10,1,1,1))", 55.0);
}
#[test]
fn sequence_2d_elem() {
    n("=INDEX(SEQUENCE(3,4,5,-2),2,3)", 5.0 - 2.0 * 6.0);
}
#[test]
fn sequence_zero_calc() {
    er("=SEQUENCE(0,3)", FormulaError::Calc);
}
#[test]
fn sequence_negative_value() {
    er("=SEQUENCE(-1,3)", FormulaError::Value);
}
#[test]
fn randarray_shape_rows() {
    n("=ROWS(RANDARRAY(4,3,1,5,TRUE))", 4.0);
}
#[test]
fn randarray_shape_cols() {
    n("=COLUMNS(RANDARRAY(4,3,1,5,TRUE))", 3.0);
}
#[test]
fn randarray_integer_flag() {
    b(
        "=LET(a,RANDARRAY(5,2,10,20,TRUE),AND(MIN(a)>=10,MAX(a)<=20,SUM(MOD(a,1))=0))",
        true,
    );
}
#[test]
fn randarray_min_gt_max_value() {
    er("=RANDARRAY(2,2,10,5)", FormulaError::Value);
}
#[test]
fn transpose_matrix_elem() {
    n("=INDEX(TRANSPOSE({1,2,3;4,5,6}),3,2)", 6.0);
}

#[test]
fn take_positive_slice() {
    n("=SUM(TAKE({1,2,3;4,5,6;7,8,9},2,2))", 1.0 + 2.0 + 4.0 + 5.0);
}
#[test]
fn take_negative_slice() {
    n("=SUM(TAKE({1,2,3;4,5,6;7,8,9},-2,-1))", 6.0 + 9.0);
}
#[test]
fn take_zero_calc() {
    er("=TAKE({1,2},0)", FormulaError::Calc);
}
#[test]
fn drop_positive_slice() {
    n("=SUM(DROP({1,2,3;4,5,6;7,8,9},1,2))", 6.0 + 9.0);
}
#[test]
fn drop_negative_slice() {
    n("=SUM(DROP({1,2,3;4,5,6;7,8,9},-2,-2))", 1.0);
}
#[test]
fn drop_all_calc() {
    er("=DROP({1,2},0,5)", FormulaError::Calc);
}
#[test]
fn tocol_ignore_errors() {
    n("=SUM(TOCOL({1,#DIV/0!;2,3},2))", 6.0);
}
#[test]
fn tocol_by_col_elem2() {
    n("=INDEX(TOCOL({1,2;3,4},0,TRUE),2,1)", 3.0);
}
#[test]
fn torow_col_count() {
    n("=COLUMNS(TOROW({1,2;3,4}))", 4.0);
}
#[test]
fn hstack_width() {
    n("=COLUMNS(HSTACK({1;2},{3,4;5,6}))", 3.0);
}
#[test]
fn hstack_pad_na_text() {
    t("=IFNA(INDEX(HSTACK({1;2},{3}),2,2),\"pad\")", "pad");
}
#[test]
fn vstack_height() {
    n("=ROWS(VSTACK({1,2},{3,4;5,6}))", 3.0);
}
#[test]
fn chooserows_negative_pick() {
    n("=INDEX(CHOOSEROWS({10,20;30,40;50,60},-1,1),1,2)", 60.0);
}
#[test]
fn chooserows_zero_value() {
    er("=CHOOSEROWS({10;20},0)", FormulaError::Value);
}
#[test]
fn choosecols_reorder() {
    n("=INDEX(CHOOSECOLS({10,20,30},3,1),1,1)", 30.0);
}
#[test]
fn choosecols_oob_value() {
    er("=CHOOSECOLS({10,20},3)", FormulaError::Value);
}
#[test]
fn expand_pad_with() {
    t("=INDEX(EXPAND({1},2,3,\"X\"),2,3)", "X");
}
#[test]
fn expand_shrink_value() {
    er("=EXPAND({1,2,3},2,2)", FormulaError::Value);
}
#[test]
fn wraprows_pad_with() {
    t("=INDEX(WRAPROWS({1,2,3,4,5},3,\"-\"),2,3)", "-");
}
#[test]
fn wrapcols_shape_rows() {
    n("=ROWS(WRAPCOLS({1,2,3,4,5},2,0))", 2.0);
}
#[test]
fn wraprows_non_vector_value() {
    er("=WRAPROWS({1,2;3,4},2)", FormulaError::Value);
}

#[test]
fn let_sequential_rebind() {
    n("=LET(a,4,b,a*3,a,b+1,a)", 13.0);
}
#[test]
fn lambda_immediate_call() {
    n("=LAMBDA(x,y,x^2+y^2)(3,4)", 25.0);
}
#[test]
fn lambda_curried_call() {
    n("=LAMBDA(a,LAMBDA(b,a+b))(10)(15)", 25.0);
}
#[test]
fn lambda_arity_mismatch_value() {
    er("=LAMBDA(a,b,a+b)(10)", FormulaError::Value);
}
#[test]
fn lambda_uninvoked_calc() {
    er("=LAMBDA(x,x+1)", FormulaError::Calc);
}
#[test]
fn lambda_required_after_opt_value() {
    er("=LAMBDA([a],b,b)(1,2)", FormulaError::Value);
}
#[test]
fn isomitted_true_when_omitted() {
    b("=LAMBDA(a,[b],ISOMITTED(b))(1)", true);
}
#[test]
fn isomitted_false_when_passed() {
    b("=LAMBDA(a,[b],ISOMITTED(b))(1,2)", false);
}
#[test]
fn map_two_arrays() {
    n("=SUM(MAP({1,2,3},{10,20,30},LAMBDA(a,b,a*b)))", 140.0);
}
#[test]
fn map_broadcast_mismatch_cols() {
    n(
        "=SUM(MAP({1;2},{10,20},LAMBDA(a,b,a+b)))",
        1.0 + 10.0 + 1.0 + 20.0 + 2.0 + 10.0 + 2.0 + 20.0,
    );
}
#[test]
fn reduce_with_init() {
    n("=REDUCE(10,{1,2,3,4},LAMBDA(acc,v,acc+v))", 20.0);
}
#[test]
fn reduce_without_init() {
    n("=REDUCE(,{2,3,4},LAMBDA(acc,v,acc*v))", 24.0);
}
#[test]
fn reduce_no_init_empty_calc() {
    er(
        "=REDUCE(,FILTER({1},{FALSE}),LAMBDA(a,b,a+b))",
        FormulaError::Calc,
    );
}
#[test]
fn scan_running_sum() {
    n("=INDEX(SCAN(0,{1,2,3,4},LAMBDA(acc,v,acc+v)),1,4)", 10.0);
}
#[test]
fn byrow_eta_sum() {
    n("=INDEX(BYROW({1,2,3;4,5,6},SUM),2,1)", 15.0);
}
#[test]
fn bycol_lambda_max() {
    n("=INDEX(BYCOL({1,8;3,2},LAMBDA(c,MAX(c))),1,2)", 8.0);
}
#[test]
fn makearray_multiplication_table() {
    n("=INDEX(MAKEARRAY(4,5,LAMBDA(r,c,r*c)),3,4)", 12.0);
}
#[test]
fn makearray_zero_value() {
    er("=MAKEARRAY(0,2,LAMBDA(r,c,r+c))", FormulaError::Value);
}

#[test]
fn trimrange_variants_trim_leading_and_trailing_blanks() {
    let mut eng = SheetEngine::new("S");
    eng.set_cell("B2", "10").unwrap();
    eng.set_cell("C4", "20").unwrap();
    assert_num(&mut eng, "=ROWS(TRIMRANGE(A1:E6))", 3.0, 0.0);
    assert_num(&mut eng, "=COLUMNS(TRIMRANGE(A1:E6))", 2.0, 0.0);
    assert_num(&mut eng, "=ROWS(TRIMRANGE(A1:E6,1,0))", 5.0, 0.0);
    assert_num(&mut eng, "=COLUMNS(TRIMRANGE(A1:E6,0,2))", 3.0, 0.0);
}

#[test]
fn subtotal_all_eleven_function_codes_both_1_11_and_101_111() {
    let mut eng = SheetEngine::new("S");
    for (r_idx, v) in [2.0, 4.0, 6.0, 8.0].iter().enumerate() {
        eng.set_cell(&format!("A{}", r_idx + 1), &v.to_string())
            .unwrap();
    }
    let expected = [
        (1, 5.0),
        (2, 4.0),
        (3, 4.0),
        (4, 8.0),
        (5, 2.0),
        (6, 384.0),
        (7, (20.0 / 3.0_f64).sqrt()),
        (8, 5.0_f64.sqrt()),
        (9, 20.0),
        (10, 20.0 / 3.0),
        (11, 5.0),
    ];
    for (code, val) in expected {
        assert_rel(&mut eng, &format!("=SUBTOTAL({code},A1:A4)"), val, 1e-12);
        assert_rel(
            &mut eng,
            &format!("=SUBTOTAL({},A1:A4)", code + 100),
            val,
            1e-12,
        );
    }
    assert_err(&mut eng, "=SUBTOTAL(12,A1:A4)", FormulaError::Value);
}

#[test]
fn aggregate_option_error_skip_and_k_modes() {
    let mut eng = SheetEngine::new("S");
    eng.set_cell("A1", "10").unwrap();
    eng.set_cell("A2", "=1/0").unwrap();
    eng.set_cell("A3", "30").unwrap();
    eng.set_cell("A4", "20").unwrap();
    assert_err(&mut eng, "=AGGREGATE(9,4,A1:A4)", FormulaError::DivByZero);
    assert_num(&mut eng, "=AGGREGATE(9,6,A1:A4)", 60.0, 0.0);
    assert_num(&mut eng, "=AGGREGATE(14,6,A1:A4,1)", 30.0, 0.0);
    assert_num(&mut eng, "=AGGREGATE(15,6,A1:A4,2)", 20.0, 0.0);
    assert_rel(&mut eng, "=AGGREGATE(16,6,A1:A4,0.5)", 20.0, 1e-12);
    assert_rel(&mut eng, "=AGGREGATE(17,6,A1:A4,2)", 20.0, 1e-12);
    assert_rel(&mut eng, "=AGGREGATE(18,6,A1:A4,0.5)", 20.0, 1e-12);
    assert_rel(&mut eng, "=AGGREGATE(19,6,A1:A4,2)", 20.0, 1e-12);
    assert_err(&mut eng, "=AGGREGATE(20,6,A1:A4)", FormulaError::Value);
}
