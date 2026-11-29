//! Number formatter verification against ECMA-376 Part 1 §18.8.30–31 test vectors.

use easyoffice_formats::builtin_code;
use easyoffice_sheet::{
    code_shows_date, format_cell_value, format_number_styled, format_number_with_code,
    format_text_value_with_code, EvaluatedCellValue, FormatColor, FormulaError, SheetEngine,
};

#[test]
fn ecma376_general_percent_scientific_time_and_literal_cases() {
    let numeric = [
        // General rules: 11-digit compact vs scientific cutoff
        (0.0, "General", "0"),
        (-0.0, "General", "0"),
        (42.0, "General", "42"),
        (1234.56, "General", "1234.56"),
        (1e12, "General", "1000000000000"),
        (1e-10, "General", "1E-10"),
        // Leading zeros, ? spaces, and optional # suppression
        (0.0, "0.00", "0.00"),
        (0.0, "#.##", "."),
        (0.0, "###", ""),
        (0.5, "0.##", "0.5"),
        (5.2, "00.00", "05.20"),
        (3.5, "???.??", "  3.5 "),
        // Percentages
        (0.256, "0.0%", "25.6%"),
        (-0.05, "0%;(0%)", "(5%)"),
        (1.25, "#,##0%", "125%"),
        // Scientific
        (1234.5, "0.00E+00", "1.23E+03"),
        (0.001234, "0.00E+00", "1.23E-03"),
        (-12345.0, "##0.0E+0", "-12.3E+3"),
        // Quoted and backslash literals
        (123.0, "$#,##0;-$#,##0;\"-\"", "$123"),
        (-123.0, "$#,##0;-$#,##0;\"-\"", "-$123"),
        (0.0, "$#,##0;-$#,##0;\"-\"", "-"),
        (42.0, "0 \"Millions\"", "42 Millions"),
        (7.0, "\\#0", "#7"),
        // Fractions
        (2.5, "# ?/?", "2 1/2"),
        (-0.75, "# ?/?", "- 3/4"),
        (5.0, "# ??/??", "5      "),
        // Dates and elapsed times (1900 date system: serial 1 = 1900-01-01, 45292 = 2024-01-01)
        (45292.0, "yyyy-mm-dd", "2024-01-01"),
        (45292.0, "d mmm yyyy", "1 Jan 2024"),
        (45292.75, "yyyy-mm-dd hh:mm", "2024-01-01 18:00"),
        (0.541_666_666_7, "h:mm AM/PM", "1:00 PM"),
        (1.5, "[h]:mm:ss", "36:00:00"),
        (0.0625, "[mm]:ss", "90:00"),
    ];
    for (val, code, expect) in numeric {
        let got = format_number_with_code(val, code).unwrap();
        assert_eq!(got, expect, "num={val} code={code:?}");
    }

    // Conditionals and text section handling via format_cell_value
    assert_eq!(
        format_cell_value("[>100]\"BIG\" 0;[<0]\"NEG\" 0;0", "150")
            .unwrap()
            .text,
        "BIG 150"
    );
    assert_eq!(
        format_cell_value("[>100]\"BIG\" 0;[<0]\"NEG\" 0;0", "-5")
            .unwrap()
            .text,
        "NEG 5"
    );
    assert_eq!(
        format_cell_value("[>100]\"BIG\" 0;[<0]\"NEG\" 0;0", "42")
            .unwrap()
            .text,
        "42"
    );
    assert_eq!(format_cell_value("@", "hello").unwrap().text, "hello");
    assert_eq!(
        format_cell_value("0;0;0;\"txt:\" @", "abc").unwrap().text,
        "txt: abc"
    );

    // Fail-closed oversized format strings & section counts
    let huge_code = "0".repeat(9000);
    assert!(format_number_with_code(1.0, &huge_code).is_err());
    assert!(format_cell_value(&huge_code, "1").is_none());
    let many_sections = "0;".repeat(20);
    assert!(format_number_with_code(1.0, &many_sections).is_err());
    assert!(format_cell_value(&many_sections, "1").is_none());
}

#[test]
fn ecma376_comma_grouping_and_scaling() {
    let cases = [
        (1234567.89, "#,##0", "1,234,568"),
        (1234567.89, "#,##0.00", "1,234,567.89"),
        (-1234.5, "#,##0.00;(#,##0.00);\"-\"", "(1,234.50)"),
        (0.0, "#,##0.00;(#,##0.00);\"-\"", "-"),
        (1234567.0, "#,##0,", "1,235"),
        (1234567.0, "0,,", "1"),
        (1_500_000_000.0, "#,##0,,\" M\"", "1,500 M"),
        (42.5, "0000", "0043"),
    ];
    for (val, code, expect) in cases {
        assert_eq!(
            format_number_with_code(val, code).unwrap(),
            expect,
            "{val} with {code}"
        );
    }
}

#[test]
fn ecma376_scientific_exponent_alignment() {
    let cases = [
        (1234.56, "0.00E+00", "1.23E+03"),
        (0.0001234, "0.00E+00", "1.23E-04"),
        (1234.56, "##0.0E+0", "1.2E+3"),
        (12345.0, "##0.0E+0", "12.3E+3"),
        (123456.0, "##0.0E+0", "123.5E+3"),
        (999.96, "##0.0E+0", "1.0E+3"),
        (-0.0456, "##0.00E+00", "-45.60E-03"),
        (0.0, "0.00E+00", "0.00E+00"),
    ];
    for (val, code, expect) in cases {
        assert_eq!(
            format_number_with_code(val, code).unwrap(),
            expect,
            "{val} with {code}"
        );
    }
}

#[test]
fn ecma376_continued_fraction_rational_vectors() {
    let cases = [
        (3.14158, "# ??/??", "3  1/7 "),
        (3.14158, "# ???/???", "3  95/671"),
        (12.3, "# ?/?", "12 1/3"),
        (0.999_999_999, "# ?/?", "1    "),
        (0.25, "?/8", "2/8"),
        (1.375, "# ?/16", "1 6/16"),
        (-2.5, "# ?/?", "-2 1/2"),
        (5.0, "# ?/?", "5    "),
        (0.0, "0 ?/?", "0    "),
    ];
    for (val, code, expect) in cases {
        assert_eq!(
            format_number_with_code(val, code).unwrap(),
            expect,
            "{val} with {code}"
        );
    }
}

#[test]
fn ecma376_date_and_time_serial_vectors() {
    let cases = [
        (0.0, "yyyy-mm-dd", "1900-01-00"),
        (1.0, "yyyy-mm-dd", "1900-01-01"),
        (60.0, "yyyy-mm-dd", "1900-02-29"),
        (46000.0, "yyyy-mm-dd", "2025-12-09"),
        (46000.0, "d-mmm-yy", "9-Dec-25"),
        (46000.0, "d-mmm", "9-Dec"),
        (46000.0, "mmm-yy", "Dec-25"),
        (46000.5, "yyyy-mm-dd h:mm", "2025-12-09 12:00"),
        (0.25, "h:mm AM/PM", "6:00 AM"),
        (0.75, "h:mm:ss AM/PM", "6:00:00 PM"),
        (1.5, "[h]:mm:ss", "36:00:00"),
        (0.0215, "mmss.0", "3057.6"),
        (46000.5, "[$-412]AM/PM h\"시\" mm\"분\"", "오후 12시 00분"),
    ];
    for (val, code, expect) in cases {
        assert_eq!(
            format_number_with_code(val, code).unwrap(),
            expect,
            "{val} with {code}"
        );
    }
    assert!(format_number_with_code(-1.0, "yyyy-mm-dd").is_err());
    assert!(format_number_with_code(2_958_466.0, "yyyy-mm-dd").is_err());
}

#[test]
fn ecma376_sections_conditions_colors_literals_and_dbnum() {
    let pos = format_number_styled(150.0, "[Blue][>100]#,##0;[Red][<0]-#,##0;\"Mid\"").unwrap();
    assert_eq!(pos.text, "150");
    assert_eq!(pos.color, Some(FormatColor(0x0000FF)));

    let mid = format_number_styled(50.0, "[Blue][>100]#,##0;[Red][<0]-#,##0;\"Mid\"").unwrap();
    assert_eq!(mid.text, "Mid");

    let neg = format_number_styled(-42.0, "[Blue][>100]#,##0;[Red][<0]0;\"Mid\"").unwrap();
    assert_eq!(neg.text, "42");
    assert_eq!(neg.color, Some(FormatColor(0xFF0000)));

    assert_eq!(
        format_number_with_code(12.5, "0.0\" kg\"").unwrap(),
        "12.5 kg"
    );
    assert_eq!(format_number_with_code(9.5, "\\$-0.00").unwrap(), "$-9.50");
    assert_eq!(
        format_number_with_code(-9.5, "\\$#,##0.00;-\\$#,##0.00").unwrap(),
        "-$9.50"
    );
    assert_eq!(format_text_value_with_code("hi", "\"[\"@\"]\""), "[hi]");
    assert_eq!(
        format_number_with_code(123.0, "[DBNum1]0").unwrap(),
        "一百二十三"
    );
    assert_eq!(
        format_number_with_code(100000001.0, "[DBNum1]General").unwrap(),
        "一億零一"
    );

    assert!(code_shows_date("yyyy-mm-dd", 1.5));
    assert!(code_shows_date("[>100]yyyy-mm-dd;0", 150.0));
    assert!(!code_shows_date("[>100]yyyy-mm-dd;0", 50.0));
    assert!(!code_shows_date("\"yyyy\"0", 1.5));
    assert!(!code_shows_date("#,##0.00", 1.5));
}

#[test]
fn ecma376_implied_builtins_and_text_function_parity() {
    let engine = SheetEngine::new("Builtins");
    let test_values = [0.0, 1.5, -42.25, 1234.567, 46000.75];
    for id in 1..=49u16 {
        let Some(code) = builtin_code(id) else {
            continue;
        };
        for &val in &test_values {
            let formula = format!("=TEXT({val},\"{}\")", code.replace('"', "\"\""));
            match (
                engine.evaluate_formula_str(&formula),
                format_number_with_code(val, code),
            ) {
                (EvaluatedCellValue::Text(got), Ok(want)) => {
                    assert_eq!(got, want, "id {id} ({code}) for {val}");
                }
                (EvaluatedCellValue::Error(_), Err(_)) => {}
                (got, want) => panic!("id {id} ({code}) {val}: TEXT={got:?}, fmt={want:?}"),
            }
        }
    }
}

#[test]
fn adversarial_malformed_format_codes_fail_closed() {
    assert_eq!(format_cell_value("", "123.45").unwrap().text, "");
    assert_eq!(format_number_with_code(123.45, "").unwrap(), "");
    assert!(!code_shows_date("", 1.5));
    for bad_code in [
        "0;0;0;0;0",
        "\"unterminated 0.00",
        &"0".repeat(300),
        "# ??????????????????????????/??????????????????????????",
        "[>abc]0.00",
        "0*[",
    ] {
        let cell = format_cell_value(bad_code, "123.45")
            .expect("non-empty numeric format falls back cleanly without crashing");
        assert!(!cell.text.is_empty(), "bad_code={bad_code:?}");
        let formatted = format_number_with_code(123.45, bad_code)
            .expect("malformed format falls back cleanly without error");
        assert!(!formatted.is_empty(), "bad_code={bad_code:?}");
        assert!(!code_shows_date(bad_code, 1.5), "bad_code={bad_code:?}");
    }
    assert!(format_number_with_code(f64::NAN, "0.00").is_err());
    assert!(format_number_with_code(f64::INFINITY, "#,##0").is_err());
    assert!(format_number_with_code(f64::NEG_INFINITY, "0%").is_err());

    // Oversized fraction magnitudes must fail closed with #NUM! rather than clamping or saturating u64.
    assert_eq!(
        format_number_with_code(1.0e25, "# ?/?"),
        Err(FormulaError::Num)
    );
    assert_eq!(
        format_number_with_code(1.0e25, "# ?/16"),
        Err(FormulaError::Num)
    );
    assert!(format_cell_value("# ?/?", "1e25").is_none());

    let engine = SheetEngine::new("FracOverflow");
    assert_eq!(
        engine.evaluate_formula_str("=TEXT(1E+25, \"# ?/?\")"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        engine.evaluate_formula_str("=TEXT(1E+25, \"# ?/16\")"),
        EvaluatedCellValue::Error(FormulaError::Num)
    );
    assert_eq!(
        engine.evaluate_formula_str("=TEXT(-5, \"[Red][<0]0;[Blue][>100]0;0\")"),
        EvaluatedCellValue::Text("-5".to_string())
    );
    assert_eq!(
        engine.evaluate_formula_str("=TEXT(-50, \"[>100]0;0.00\")"),
        EvaluatedCellValue::Text("50.00".to_string())
    );
}

#[test]
fn ecma376_zero_padding_integer() {
    assert_eq!(format_number_with_code(7.0, "0000").unwrap(), "0007");
}
#[test]
fn ecma376_hash_suppresses_leading_zero() {
    assert_eq!(format_number_with_code(0.45, "#.00").unwrap(), ".45");
}
#[test]
fn ecma376_question_mark_pads_trailing_zero() {
    assert_eq!(format_number_with_code(3.5, "0.??").unwrap(), "3.5 ");
}
#[test]
fn ecma376_thousands_trailing_comma_scales_1000() {
    assert_eq!(
        format_number_with_code(2_500_000.0, "#,##0,").unwrap(),
        "2,500"
    );
}
#[test]
fn ecma376_double_trailing_comma_scales_millions() {
    assert_eq!(
        format_number_with_code(7_500_000.0, "0.0,,\"M\"").unwrap(),
        "7.5M"
    );
}
#[test]
fn ecma376_percent_single_and_double() {
    assert_eq!(format_number_with_code(0.125, "0.0%").unwrap(), "12.5%");
}
#[test]
fn ecma376_scientific_lowercase_e() {
    assert_eq!(
        format_number_with_code(1234.0, "0.00e+00").unwrap(),
        "1.23E+03"
    );
}
#[test]
fn ecma376_scientific_negative_sign_omitted_positive() {
    assert_eq!(format_number_with_code(4200.0, "0.0E-0").unwrap(), "4.2E3");
}
#[test]
fn ecma376_fraction_quarter() {
    assert_eq!(format_number_with_code(2.25, "# ?/?").unwrap(), "2 1/4");
}
#[test]
fn ecma376_fraction_fixed_denom_16() {
    assert_eq!(format_number_with_code(0.5, "?/16").unwrap(), "8/16");
    assert_eq!(format_number_with_code(0.5, "??/16").unwrap(), " 8/16");
}
#[test]
fn ecma376_fraction_zero_suppressed_with_hash() {
    assert_eq!(format_number_with_code(5.0, "# ?/?").unwrap(), "5    ");
}
#[test]
fn ecma376_negative_second_section_drops_minus() {
    assert_eq!(
        format_number_with_code(-12.3, "0.0;(0.0)").unwrap(),
        "(12.3)"
    );
}
#[test]
fn ecma376_zero_third_section_literal() {
    assert_eq!(format_number_with_code(0.0, "0;0;\"-\"").unwrap(), "-");
}
#[test]
fn ecma376_text_fourth_section_substituted() {
    assert_eq!(
        format_cell_value("0;0;0;\"txt:\"@", "ab").unwrap().text,
        "txt:ab"
    );
}
#[test]
fn ecma376_conditional_lte_threshold() {
    assert_eq!(
        format_number_with_code(50.0, "[<=50]\"Low\";\"High\"").unwrap(),
        "Low"
    );
}
#[test]
fn ecma376_elapsed_hours_over_24() {
    assert_eq!(format_number_with_code(1.5, "[h]:mm").unwrap(), "36:00");
}
#[test]
fn ecma376_elapsed_minutes_over_60() {
    assert_eq!(format_number_with_code(0.125, "[m]:ss").unwrap(), "180:00");
}
#[test]
fn ecma376_elapsed_seconds() {
    assert_eq!(format_number_with_code(0.01, "[ss]").unwrap(), "864");
}
#[test]
fn ecma376_am_pm_noon_rollover() {
    assert_eq!(
        format_number_with_code(0.5, "h:mm AM/PM").unwrap(),
        "12:00 PM"
    );
}
#[test]
fn ecma376_am_pm_midnight_rollover() {
    assert_eq!(
        format_number_with_code(0.0, "h:mm AM/PM").unwrap(),
        "12:00 AM"
    );
}
#[test]
fn ecma376_date_mmmmm_single_letter_month() {
    assert_eq!(format_number_with_code(45351.0, "mmmmm").unwrap(), "F");
}
#[test]
fn ecma376_builtin_id_14_short_date() {
    assert_eq!(
        format_number_with_code(45351.0, builtin_code(14).unwrap()).unwrap(),
        "2024-02-29"
    );
}
#[test]
fn ecma376_escaped_backslash_literal() {
    assert_eq!(format_number_with_code(9.0, "0\\kg").unwrap(), "9kg");
    assert_eq!(format_number_with_code(9.0, "0\\h").unwrap(), "9h");
}
#[test]
fn ecma376_oversized_format_string_fails_closed() {
    let huge = "0".repeat(20_000);
    assert_eq!(
        format_number_with_code(1.0, &huge),
        Err(FormulaError::Value)
    );
}
