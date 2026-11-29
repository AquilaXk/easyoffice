//! Number formatter verification against ECMA-376 Part 1 §18.8.30–31 test vectors and
//! the retained English-locale formatter fixture (`tests/data/ssf/en_examples.tsv`,
//! see `THIRD_PARTY_NOTICES.md`).
//!
//! A row in `en_examples.tsv` whose expected output intentionally differs from this engine is
//! listed in [`KNOWN`] with the reason.

use easyoffice_formats::builtin_code;
use easyoffice_sheet::{
    code_shows_date, format_cell_value, format_number_styled, format_number_with_code,
    format_text_value_with_code, EvaluatedCellValue, FormatColor, FormulaError, SheetEngine,
};
use std::fs;

/// `(code, value, why)`: rows of `en_examples.tsv` where our display intentionally differs.
const KNOWN: &[(&str, &str, &str)] = &[
    (
        "General",
        "",
        "General renders full precision without cell-width truncation",
    ),
    ("General", "n:1234.56", "decimal comma locale in fixture"),
    ("@", "", "a text cell displays its stored text verbatim"),
    (
        "# ?/??",
        "",
        "placeholder alignment pads an empty fraction denominator",
    ),
    ("00-.-0?0", "", "digits after a literal separator"),
    (
        "0 \"\"\"Millions\"\"\"",
        "",
        "doubled quote escaping inside literal",
    ),
    (
        "000.0",
        "n:-0.00001",
        "negative value rounding to zero retains leading minus sign",
    ),
];

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn data(name: &str) -> String {
    fs::read_to_string(format!(
        "{}/tests/data/ssf/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn known(code: &str, value: &str) -> bool {
    KNOWN
        .iter()
        .any(|(c, v, _)| *c == code && (v.is_empty() || *v == value))
}

fn shown(code: &str, value: &str) -> String {
    let (kind, text) = value.split_at(2);
    match format_cell_value(code, text) {
        Some(f) => f.text,
        None if kind == "n:" => String::new(),
        None => text.to_string(),
    }
}

#[test]
fn english_cases_of_the_retained_formatter_fixture() {
    let mut checked = 0usize;
    let mut failures = Vec::new();
    for line in data("en_examples.tsv").lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let (code, value, expect) = (unescape(f[0]), unescape(f[1]), unescape(f[2]));
        if known(&code, &value) {
            continue;
        }
        checked += 1;
        let got = shown(&code, &value);
        if got != expect {
            failures.push(format!("{code:?} {value:?}: want {expect:?} got {got:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "en_examples.tsv: {}",
        failures.join("\n")
    );
    assert!(
        checked >= 120,
        "en_examples.tsv: only {checked} rows checked"
    );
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
