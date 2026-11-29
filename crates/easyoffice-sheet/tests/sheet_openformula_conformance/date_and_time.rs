use super::{assert_bool, assert_err, assert_num, eval};
use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine};

#[test]
fn calendar_serial_date_time_and_leap_boundaries() {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, "=DATE(1900,1,1)", 1.0, 0.0);
    // 1900-02-28 -> serial 59, legacy phantom 1900-02-29 -> 60, 1900-03-01 -> 61
    assert_num(&mut eng, "=DATE(1900,2,28)", 59.0, 0.0);
    assert_num(&mut eng, "=DATE(1900,3,1)", 61.0, 0.0);
    assert_num(&mut eng, "=YEAR(DATE(2024,2,29))", 2024.0, 0.0);
    assert_num(&mut eng, "=MONTH(DATE(2024,2,29))", 2.0, 0.0);
    assert_num(&mut eng, "=DAY(DATE(2024,2,29))", 29.0, 0.0);
    assert_num(&mut eng, "=DAYS(DATE(2024,3,1),DATE(2024,2,28))", 2.0, 0.0);
    assert_num(
        &mut eng,
        "=DATEVALUE(\"2024-03-01\")-DATE(2024,3,1)",
        0.0,
        0.0,
    );

    assert_num(
        &mut eng,
        "=TIME(12,30,45)",
        (12.0 * 3600.0 + 30.0 * 60.0 + 45.0) / 86400.0,
        1e-12,
    );
    assert_num(&mut eng, "=HOUR(TIME(15,45,30))", 15.0, 0.0);
    assert_num(&mut eng, "=MINUTE(TIME(15,45,30))", 45.0, 0.0);
    assert_num(&mut eng, "=SECOND(TIME(15,45,30))", 30.0, 0.0);
    assert_num(
        &mut eng,
        "=TIMEVALUE(\"15:45:30\")-TIME(15,45,30)",
        0.0,
        1e-12,
    );

    assert_num(&mut eng, "=EDATE(DATE(2024,1,31),1)", 45351.0, 0.0); // 2024-02-29
    assert_num(
        &mut eng,
        "=EOMONTH(DATE(2023,2,10),0)-DATE(2023,2,28)",
        0.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=DATEDIF(DATE(2020,1,15),DATE(2024,3,20),\"Y\")",
        4.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=DATEDIF(DATE(2020,1,15),DATE(2024,3,20),\"YM\")",
        2.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=DATEDIF(DATE(2020,1,15),DATE(2024,3,20),\"MD\")",
        5.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=DAYS360(DATE(2024,1,31),DATE(2024,2,29),FALSE)",
        29.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=YEARFRAC(DATE(2024,1,1),DATE(2025,1,1),1)",
        1.0,
        1e-12,
    );

    assert_bool(&mut eng, "=TODAY()>DATE(2020,1,1)", true);
    assert_bool(&mut eng, "=NOW()>=TODAY()", true);
}

#[test]
fn weekdays_week_numbers_and_workday_calendars() {
    let mut eng = SheetEngine::new("S");
    // 2024-01-01 was Monday
    assert_num(&mut eng, "=WEEKDAY(DATE(2024,1,1),1)", 2.0, 0.0);
    assert_num(&mut eng, "=WEEKDAY(DATE(2024,1,1),2)", 1.0, 0.0);
    assert_num(&mut eng, "=WEEKDAY(DATE(2024,1,1),3)", 0.0, 0.0);
    assert_num(&mut eng, "=WEEKDAY(DATE(2024,1,1),11)", 1.0, 0.0);
    assert_num(&mut eng, "=WEEKDAY(DATE(2024,1,1),17)", 2.0, 0.0);
    assert_num(&mut eng, "=WEEKNUM(DATE(2024,1,1),2)", 1.0, 0.0);
    // ISO 8601 week boundaries: 2021-01-01 is Friday of ISO week 53 (of 2020)
    assert_num(&mut eng, "=ISOWEEKNUM(DATE(2021,1,1))", 53.0, 0.0);
    assert_num(&mut eng, "=ISOWEEKNUM(DATE(2024,1,1))", 1.0, 0.0);

    // Mon..Fri + holiday skipped
    assert_num(
        &mut eng,
        "=WORKDAY(DATE(2024,1,1),5,DATE(2024,1,2))-DATE(2024,1,9)",
        0.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7),DATE(2024,1,1))",
        4.0,
        0.0,
    );
    // Custom Friday-Saturday weekend code = 7 ("0000110")
    assert_num(
        &mut eng,
        "=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),\"0000110\")",
        5.0,
        0.0,
    );
    assert_num(
        &mut eng,
        "=WORKDAY.INTL(DATE(2024,1,1),4,7)-DATE(2024,1,7)",
        0.0,
        0.0,
    );
    assert_err(
        &mut eng,
        "=WORKDAY.INTL(DATE(2024,1,1),1,\"1111111\")",
        FormulaError::Value,
    );
    match eval(&mut eng, "=DATE(-1,1,1)") {
        EvaluatedCellValue::Error(FormulaError::Num) => {}
        other => panic!("negative year: {other:?}"),
    }
}
