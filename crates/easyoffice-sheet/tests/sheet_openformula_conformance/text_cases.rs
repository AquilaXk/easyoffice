//! Focused OASIS OpenFormula 1.3 & ECMA-376 text, byte-width, regex, formatting, and locale
//! conformance cases (`125` tests).

use super::{assert_bool, assert_err, assert_num, assert_text};
use easyoffice_sheet::{FormulaError, SheetEngine};

fn t(formula: &str, expected: &str) {
    let mut eng = SheetEngine::new("S");
    assert_text(&mut eng, formula, expected);
}

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-12);
}

fn b(formula: &str, expected: bool) {
    let mut eng = SheetEngine::new("S");
    assert_bool(&mut eng, formula, expected);
}

fn er(formula: &str, err: FormulaError) {
    let mut eng = SheetEngine::new("S");
    assert_err(&mut eng, formula, err);
}

#[test]
fn len_ascii() {
    n("=LEN(\"hello\")", 5.0);
}
#[test]
fn len_multibyte_chars() {
    n("=LEN(\"가A나\")", 3.0);
}
#[test]
fn lenb_dbcs() {
    n("=LENB(\"가A나\")", 5.0);
}
#[test]
fn left_default_one() {
    t("=LEFT(\"office\")", "o");
}
#[test]
fn left_zero() {
    t("=LEFT(\"office\",0)", "");
}
#[test]
fn left_negative_value() {
    er("=LEFT(\"office\",-1)", FormulaError::Value);
}
#[test]
fn leftb_boundary_cut() {
    t("=LEFTB(\"A가나\",2)", "A");
}
#[test]
fn leftb_exact_cjk() {
    t("=LEFTB(\"A가나\",3)", "A가");
}
#[test]
fn right_default_one() {
    t("=RIGHT(\"office\")", "e");
}
#[test]
fn right_over_len() {
    t("=RIGHT(\"hi\",9)", "hi");
}
#[test]
fn right_negative_value() {
    er("=RIGHT(\"hi\",-2)", FormulaError::Value);
}
#[test]
fn rightb_exact_cjk() {
    t("=RIGHTB(\"A가B\",3)", "가B");
}
#[test]
fn mid_middle() {
    t("=MID(\"abcdef\",3,2)", "cd");
}
#[test]
fn mid_past_end_empty() {
    t("=MID(\"abc\",10,2)", "");
}
#[test]
fn mid_zero_start_value() {
    er("=MID(\"abc\",0,2)", FormulaError::Value);
}
#[test]
fn midb_skip_boundary() {
    t("=MIDB(\"A가B\",3,2)", "B");
}
#[test]
fn midb_exact_cjk() {
    t("=MIDB(\"A가B\",2,2)", "가");
}

#[test]
fn find_case_sensitive() {
    n("=FIND(\"B\",\"abAB\")", 4.0);
}
#[test]
fn find_not_found_value() {
    er("=FIND(\"z\",\"abc\")", FormulaError::Value);
}
#[test]
fn find_empty_needle_start() {
    n("=FIND(\"\",\"abc\",3)", 3.0);
}
#[test]
fn findb_dbcs_offset() {
    n("=FINDB(\"나\",\"가나A\",2)", 3.0);
}
#[test]
fn search_case_insensitive_wildcard() {
    n("=SEARCH(\"*b?d\",\"xxBxD\")", 1.0);
}
#[test]
fn search_escaped_tilde_wildcard() {
    n("=SEARCH(\"a~*b\",\"ca*bd\")", 2.0);
}
#[test]
fn search_not_found_value() {
    er("=SEARCH(\"xyz\",\"abc\")", FormulaError::Value);
}
#[test]
fn searchb_dbcs_wildcard() {
    n("=SEARCHB(\"b\",\"A가B\")", 4.0);
}
#[test]
fn replace_slice() {
    t("=REPLACE(\"abcdef\",3,2,\"XY\")", "abXYef");
}
#[test]
fn replace_zero_len_insert() {
    t("=REPLACE(\"abcd\",3,0,\"-\")", "ab-cd");
}
#[test]
fn replaceb_cjk() {
    t("=REPLACEB(\"A가B\",2,2,\"Z\")", "AZB");
}
#[test]
fn substitute_all() {
    t("=SUBSTITUTE(\"a-b-c\",\"-\",\":\")", "a:b:c");
}
#[test]
fn substitute_nth_instance() {
    t("=SUBSTITUTE(\"a-b-c-d\",\"-\",\":\",2)", "a-b:c-d");
}
#[test]
fn substitute_zero_instance_value() {
    er("=SUBSTITUTE(\"a-b\",\"-\",\":\",0)", FormulaError::Value);
}

#[test]
fn trim_collapse_spaces() {
    t("=TRIM(\"  one   two  \")", "one two");
}
#[test]
fn clean_strips_ctrl_chars() {
    t("=CLEAN(\"A\"&CHAR(7)&\"B\"&CHAR(31)&\"C\")", "ABC");
}
#[test]
fn upper_ascii() {
    t("=UPPER(\"EasyOffice\")", "EASYOFFICE");
}
#[test]
fn lower_ascii() {
    t("=LOWER(\"EasyOffice\")", "easyoffice");
}
#[test]
fn proper_title_words() {
    t(
        "=PROPER(\"first-second_third word\")",
        "First-Second_Third Word",
    );
}
#[test]
fn exact_match() {
    b("=EXACT(\"Test\",\"Test\")", true);
}
#[test]
fn exact_case_diff() {
    b("=EXACT(\"Test\",\"test\")", false);
}
#[test]
fn concat_ranges_and_literals() {
    t("=CONCAT(\"a\",{\"b\",\"c\"},1)", "abc1");
}
#[test]
fn concatenate_args() {
    t("=CONCATENATE(\"x\",42,\"y\")", "x42y");
}
#[test]
fn textjoin_ignore_empty_true() {
    t("=TEXTJOIN(\",\",TRUE,\"a\",\"\",\"b\",\"c\")", "a,b,c");
}
#[test]
fn textjoin_keep_empty_false() {
    t("=TEXTJOIN(\"-\",FALSE,\"a\",\"\",\"b\")", "a--b");
}
#[test]
fn rept_count() {
    t("=REPT(\"ab\",3)", "ababab");
}
#[test]
fn rept_zero_empty() {
    t("=REPT(\"ab\",0)", "");
}
#[test]
fn rept_negative_value() {
    er("=REPT(\"ab\",-1)", FormulaError::Value);
}

#[test]
fn char_65() {
    t("=CHAR(65)", "A");
}
#[test]
fn char_zero_value() {
    er("=CHAR(0)", FormulaError::Value);
}
#[test]
fn char_256_value() {
    er("=CHAR(256)", FormulaError::Value);
}
#[test]
fn code_first_byte() {
    n("=CODE(\"ABC\")", 65.0);
}
#[test]
fn code_empty_value() {
    er("=CODE(\"\")", FormulaError::Value);
}
#[test]
fn unichar_hangul() {
    t("=UNICHAR(44032)", "가");
}
#[test]
fn unichar_surrogate_value() {
    er("=UNICHAR(55296)", FormulaError::Value);
}
#[test]
fn unichar_oob_value() {
    er("=UNICHAR(1114112)", FormulaError::Value);
}
#[test]
fn unicode_hangul() {
    n("=UNICODE(\"가나다\")", 44032.0);
}
#[test]
fn unicode_empty_value() {
    er("=UNICODE(\"\")", FormulaError::Value);
}
#[test]
fn t_text_passthrough() {
    t("=T(\"hello\")", "hello");
}
#[test]
fn t_number_empty() {
    t("=T(123)", "");
}
#[test]
fn t_bool_empty() {
    t("=T(TRUE)", "");
}
#[test]
fn t_error_propagates() {
    er("=T(#DIV/0!)", FormulaError::DivByZero);
}

#[test]
fn text_fixed_comma() {
    t("=TEXT(12345.678,\"#,##0.00\")", "12,345.68");
}
#[test]
fn text_zero_pad() {
    t("=TEXT(42,\"00000\")", "00042");
}
#[test]
fn text_percent() {
    t("=TEXT(0.255,\"0.0%\")", "25.5%");
}
#[test]
fn text_iso_date() {
    t("=TEXT(DATE(2024,2,29),\"yyyy-mm-dd\")", "2024-02-29");
}
#[test]
fn value_percent() {
    n("=VALUE(\"25%\")", 0.25);
}
#[test]
fn value_grouped() {
    n("=VALUE(\"1,234.5\")", 1234.5);
}
#[test]
fn value_garbage_value() {
    er("=VALUE(\"xyz\")", FormulaError::Value);
}
#[test]
fn numbervalue_eu_style() {
    n("=NUMBERVALUE(\"1.234,56\",\",\",\".\")", 1234.56);
}
#[test]
fn numbervalue_trailing_pct() {
    n("=NUMBERVALUE(\"50%%\")", 0.005);
}
#[test]
fn numbervalue_bad_delim_value() {
    er("=NUMBERVALUE(\"1,2\",\",\",\",\")", FormulaError::Value);
}
#[test]
fn fixed_grouped() {
    t("=FIXED(1234.567,2)", "1,234.57");
}
#[test]
fn fixed_no_commas() {
    t("=FIXED(1234.567,1,TRUE)", "1234.6");
}
#[test]
fn dollar_pos() {
    t("=DOLLAR(1234.5,2)", "$1,234.50");
}
#[test]
fn valuetotext_concise() {
    t("=VALUETOTEXT(\"hi\",0)", "hi");
}
#[test]
fn valuetotext_strict() {
    t("=VALUETOTEXT(\"hi\",1)", "\"hi\"");
}
#[test]
fn arraytotext_concise() {
    t("=ARRAYTOTEXT({1,\"a\";TRUE,2},0)", "1, a, TRUE, 2");
}
#[test]
fn arraytotext_strict() {
    t("=ARRAYTOTEXT({1,\"a\";TRUE,2},1)", "{1,\"a\";TRUE,2}");
}

#[test]
fn textbefore_first() {
    t("=TEXTBEFORE(\"a/b/c\",\"/\")", "a");
}
#[test]
fn textbefore_second() {
    t("=TEXTBEFORE(\"a/b/c\",\"/\",2)", "a/b");
}
#[test]
fn textbefore_negative_inst() {
    t("=TEXTBEFORE(\"a/b/c\",\"/\",-1)", "a/b");
}
#[test]
fn textbefore_case_insensitive() {
    t("=TEXTBEFORE(\"FooBAR\",\"bar\",1,1)", "Foo");
}
#[test]
fn textbefore_match_end() {
    t("=TEXTBEFORE(\"abc\",\"missing\",1,0,1)", "abc");
}
#[test]
fn textbefore_missing_na() {
    er("=TEXTBEFORE(\"abc\",\"missing\")", FormulaError::Na);
}
#[test]
fn textafter_first() {
    t("=TEXTAFTER(\"a/b/c\",\"/\")", "b/c");
}
#[test]
fn textafter_negative_inst() {
    t("=TEXTAFTER(\"a/b/c\",\"/\",-1)", "c");
}
#[test]
fn textafter_match_end_empty() {
    t("=TEXTAFTER(\"abc\",\"missing\",1,0,1)", "");
}
#[test]
fn textafter_zero_inst_value() {
    er("=TEXTAFTER(\"a/b\",\"/\",0)", FormulaError::Value);
}
#[test]
fn textsplit_cols_cell2() {
    t("=INDEX(TEXTSPLIT(\"x,y,z\",\",\"),1,2)", "y");
}
#[test]
fn textsplit_rows_cols() {
    t(
        "=INDEX(TEXTSPLIT(\"r1c1,r1c2;r2c1,r2c2\",\",\",\";\"),2,1)",
        "r2c1",
    );
}
#[test]
fn textsplit_ignore_empty() {
    t("=INDEX(TEXTSPLIT(\"a,,b\",\",\",,TRUE),1,2)", "b");
}
#[test]
fn textsplit_custom_pad() {
    t(
        "=INDEX(TEXTSPLIT(\"1,2;3\",\",\",\";\",FALSE,0,\"--\"),2,2)",
        "--",
    );
}
#[test]
fn textsplit_empty_delim_value() {
    er("=TEXTSPLIT(\"a\",\"\")", FormulaError::Value);
}

#[test]
fn regextest_digit_range() {
    b("=REGEXTEST(\"item-98\",\"[0-9]{2}\")", true);
}
#[test]
fn regextest_case_insensitive() {
    b("=REGEXTEST(\"Alpha\",\"^alpha$\",1)", true);
}
#[test]
fn regextest_bad_regex_value() {
    er("=REGEXTEST(\"a\",\"[\")", FormulaError::Value);
}
#[test]
fn regexextract_first_match() {
    t("=REGEXEXTRACT(\"v12-b34\",\"[0-9]+\")", "12");
}
#[test]
fn regexextract_all_matches_second() {
    t("=INDEX(REGEXEXTRACT(\"v12-b34\",\"[0-9]+\",1),1,2)", "34");
}
#[test]
fn regexextract_capture_groups() {
    t(
        "=INDEX(REGEXEXTRACT(\"2026-11\",\"([0-9]+)-([0-9]+)\",2),1,2)",
        "11",
    );
}
#[test]
fn regexextract_no_match_na() {
    er("=REGEXEXTRACT(\"abc\",\"[0-9]+\")", FormulaError::Na);
}
#[test]
fn regexreplace_all() {
    t("=REGEXREPLACE(\"a1b2c3\",\"[0-9]\",\"*\")", "a*b*c*");
}
#[test]
fn regexreplace_occurrence_2() {
    t("=REGEXREPLACE(\"a1b2c3\",\"[0-9]\",\"*\",2)", "a1b*c3");
}
#[test]
fn regexreplace_neg_occurrence() {
    t("=REGEXREPLACE(\"a1b2c3\",\"[0-9]\",\"*\",-2)", "a1b*c3");
}
#[test]
fn regexreplace_case_insensitive() {
    t("=REGEXREPLACE(\"Cat cat\",\"cat\",\"dog\",0,1)", "dog dog");
}

#[test]
fn asc_full_to_half() {
    t("=ASC(\"Ｈｅｌｌｏ　１２３\")", "Hello 123");
}
#[test]
fn dbcs_half_to_full() {
    t("=DBCS(\"Abc 9!\")", "Ａｂｃ　９！");
}
#[test]
fn jis_katakana_dakuten() {
    t("=JIS(\"ｶﾞｷﾞﾊﾟ\")", "ガギパ");
}
#[test]
fn bahttext_zero() {
    t("=BAHTTEXT(0)", "ศูนย์บาทถ้วน");
}
#[test]
fn bahttext_twenty_one() {
    t("=BAHTTEXT(21)", "ยี่สิบเอ็ดบาทถ้วน");
}
#[test]
fn bahttext_satang() {
    t("=BAHTTEXT(1.25)", "หนึ่งบาทยี่สิบห้าสตางค์");
}
#[test]
fn bahttext_overflow_value() {
    er("=BAHTTEXT(1E+15)", FormulaError::Value);
}
#[test]
fn euroconvert_dem_eur() {
    n("=EUROCONVERT(1.95583,\"DEM\",\"EUR\",TRUE)", 1.0);
}
#[test]
fn euroconvert_eur_frf() {
    n("=EUROCONVERT(10,\"EUR\",\"FRF\",TRUE)", 65.5957);
}
#[test]
fn euroconvert_bad_currency_value() {
    er("=EUROCONVERT(10,\"JPY\",\"EUR\")", FormulaError::Value);
}
#[test]
fn phonetic_empty_cell() {
    t("=PHONETIC(Z9)", "");
}
#[test]
fn phonetic_number_literal_value() {
    er("=PHONETIC(123)", FormulaError::Value);
}

#[test]
fn plus_coerces_numeric_string() {
    n("=\"12.5\"+2.5", 15.0);
}
#[test]
fn plus_rejects_bad_string() {
    er("=\"abc\"+1", FormulaError::Value);
}
#[test]
fn sum_ignores_inline_text_in_range() {
    n("=SUM(A1:A2)", 0.0);
}
#[test]
fn concat_operator() {
    t("=\"ab\"&\"cd\"", "abcd");
}
#[test]
fn case_insensitive_string_eq() {
    b("=\"Alpha\"=\"alpha\"", true);
}
#[test]
fn type_precedence_text_gt_num() {
    b("=\"a\">999999", true);
}
#[test]
fn type_precedence_bool_gt_text() {
    b("=FALSE>\"zzz\"", true);
}
#[test]
fn postfix_percent() {
    n("=25%", 0.25);
}
#[test]
fn unary_minus_double() {
    n("=--7", 7.0);
}
#[test]
fn div_by_zero() {
    er("=10/0", FormulaError::DivByZero);
}
