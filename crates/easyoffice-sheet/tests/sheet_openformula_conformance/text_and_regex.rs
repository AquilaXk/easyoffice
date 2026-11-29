use super::{assert_bool, assert_err, assert_num, assert_rel, assert_text};
use easyoffice_sheet::{FormulaError, SheetEngine};

#[test]
fn string_transform_split_unicode_and_byte_width() {
    let mut eng = SheetEngine::new("S");
    assert_text(&mut eng, "=UPPER(\"abC\")", "ABC");
    assert_text(&mut eng, "=LOWER(\"abC\")", "abc");
    assert_text(&mut eng, "=PROPER(\"hello WORLD\")", "Hello World");
    assert_text(&mut eng, "=TRIM(\"  a   b  \")", "a b");
    assert_text(&mut eng, "=CLEAN(\"hi\"&CHAR(7)&\"!\")", "hi!");
    assert_num(&mut eng, "=CODE(\"A\")", 65.0, 0.0);
    assert_num(&mut eng, "=UNICODE(\"😀\")", 128512.0, 0.0);
    assert_text(&mut eng, "=UNICHAR(128512)", "😀");
    assert_text(&mut eng, "=CONCAT(\"a\",\"b\",\"c\")", "abc");
    assert_text(&mut eng, "=CONCATENATE(\"a\",\"b\")", "ab");
    assert_text(&mut eng, "=TEXTJOIN(\"-\",TRUE,\"a\",\"\",\"b\")", "a-b");
    assert_text(&mut eng, "=REPT(\"ab\",3)", "ababab");
    assert_text(&mut eng, "=SUBSTITUTE(\"a-b-a\",\"a\",\"x\",2)", "a-b-x");
    assert_text(&mut eng, "=REPLACE(\"abcdef\",3,2,\"XY\")", "abXYef");
    assert_num(&mut eng, "=FIND(\"cd\",\"abcdef\",1)", 3.0, 0.0);
    assert_num(&mut eng, "=SEARCH(\"CD\",\"abcdef\",1)", 3.0, 0.0);
    assert_bool(&mut eng, "=EXACT(\"Abc\",\"Abc\")", true);
    assert_text(&mut eng, "=LEFT(\"hello\",2)", "he");
    assert_text(&mut eng, "=RIGHT(\"hello\",2)", "lo");
    assert_text(&mut eng, "=MID(\"hello\",2,3)", "ell");
    assert_num(&mut eng, "=LEN(\"hello\")", 5.0, 0.0);

    // Byte-width DBCS functions (ASCII=1 byte, CJK/hiragana=2 bytes)
    assert_num(&mut eng, "=LENB(\"A가B\")", 4.0, 0.0);
    assert_text(&mut eng, "=LEFTB(\"A가B\",3)", "A가");
    assert_text(&mut eng, "=RIGHTB(\"A가B\",3)", "가B");
    assert_text(&mut eng, "=MIDB(\"A가B\",2,2)", "가");
    assert_text(&mut eng, "=REPLACEB(\"A가B\",2,2,\"C\")", "ACB");
    assert_num(&mut eng, "=FINDB(\"가\",\"A가B\")", 2.0, 0.0);
    assert_num(&mut eng, "=SEARCHB(\"B\",\"A가B\")", 4.0, 0.0);

    // Full-width / half-width / phonetic / URL
    assert_text(&mut eng, "=ASC(\"ＡＢＣ　１２\")", "ABC 12");
    assert_text(&mut eng, "=DBCS(\"ABC\")", "ＡＢＣ");
    assert_text(&mut eng, "=JIS(\"ABC\")", "ＡＢＣ");
    assert_text(&mut eng, "=ENCODEURL(\"a b&c=1\")", "a%20b%26c%3D1");
    eng.set_cell("A1", "漢字").unwrap();
    assert_text(&mut eng, "=PHONETIC(A1)", "漢字");

    // Numeric formatting / parsing functions
    assert_text(&mut eng, "=TEXT(1234.5,\"#,##0.00\")", "1,234.50");
    assert_text(&mut eng, "=FIXED(1234.567,1,TRUE)", "1234.6");
    assert_text(&mut eng, "=DOLLAR(12.5,2)", "$12.50");
    assert_num(&mut eng, "=VALUE(\"12.5\")", 12.5, 1e-12);
    assert_num(
        &mut eng,
        "=NUMBERVALUE(\"1 234,5\",\",\",\" \")",
        1234.5,
        1e-12,
    );
    assert_text(&mut eng, "=VALUETOTEXT(\"hi\",1)", "\"hi\"");
    assert_text(&mut eng, "=TEXTBEFORE(\"a/b/c\",\"/\",2)", "a/b");
    assert_text(&mut eng, "=TEXTAFTER(\"a/b/c\",\"/\",2)", "c");
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(TEXTSPLIT(\"x,y;z\",\",\",\";\"),1)",
        "{\"x\",\"y\";\"z\",#N/A}",
    );
}

#[test]
fn regex_thai_bahttext_and_ec_euroconvert_rules() {
    let mut eng = SheetEngine::new("S");
    assert_bool(&mut eng, "=REGEXTEST(\"order-42\",\"\\\\d+\")", false); // double backslash matches literal \d
    assert_bool(&mut eng, "=REGEXTEST(\"order-42\",\"[0-9]+\")", true);
    assert_text(
        &mut eng,
        "=REGEXEXTRACT(\"id: 12345\", \"[0-9]+\")",
        "12345",
    );
    assert_text(
        &mut eng,
        "=REGEXREPLACE(\"2024-11-30\",\"-\",\"/\")",
        "2024/11/30",
    );
    // Reverse occurrence replace (does not allocate all matches)
    assert_text(
        &mut eng,
        "=REGEXREPLACE(\"a1b2c3\",\"[0-9]\",\"X\",-1)",
        "a1b2cX",
    );

    // BAHTTEXT Thai Royal Institute rules (unit เอ็ด, two-tens ยี่สิบ, exact ถ้วน, satang สตางค์)
    assert_text(&mut eng, "=BAHTTEXT(0)", "ศูนย์บาทถ้วน");
    assert_text(&mut eng, "=BAHTTEXT(21)", "ยี่สิบเอ็ดบาทถ้วน");
    assert_text(&mut eng, "=BAHTTEXT(1.50)", "หนึ่งบาทห้าสิบสตางค์");
    assert_text(&mut eng, "=BAHTTEXT(-10)", "ลบสิบบาทถ้วน");

    // EC Council Regulation 2866/98 fixed DEM=1.95583, FRF=6.55957 triangulation
    assert_rel(
        &mut eng,
        "=EUROCONVERT(100,\"DEM\",\"EUR\")",
        100.0 / 1.95583,
        1e-2,
    );
    assert_rel(
        &mut eng,
        "=EUROCONVERT(100,\"DEM\",\"FRF\",TRUE,3)",
        ((100.0_f64 / 1.95583 * 1000.0).round() / 1000.0) * 6.55957,
        1e-9,
    );
    assert_err(
        &mut eng,
        "=EUROCONVERT(10,\"USD\",\"EUR\")",
        FormulaError::Value,
    );
}
