//! Focused OASIS OpenFormula 1.3 date and time conformance cases (`75` tests).

use super::{assert_err, assert_num, assert_rel};
use easyoffice_sheet::{enter_date_system, EvaluatedCellValue, FormulaError, SheetEngine};

fn n(formula: &str, expected: f64) {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, formula, expected, 1e-9);
}

fn er(formula: &str, err: FormulaError) {
    let mut eng = SheetEngine::new("S");
    assert_err(&mut eng, formula, err);
}

#[test]
fn date_epoch_1900_jan1() {
    n("=DATE(1900,1,1)", 1.0);
}
#[test]
fn date_epoch_1900_feb29_legacy_bug() {
    n("=DATE(1900,2,29)", 60.0);
}
#[test]
fn date_epoch_1900_mar1() {
    n("=DATE(1900,3,1)", 61.0);
}
#[test]
fn date_year_below_1900_offsets() {
    n("=DATE(124,6,15)", 45458.0);
}
#[test]
fn date_month_rollover() {
    n("=DATE(2024,14,1)", 45689.0);
}
#[test]
fn date_day_underflow() {
    n("=DATE(2024,3,0)", 45351.0);
}
#[test]
fn date_negative_year_num() {
    er("=DATE(-1,1,1)", FormulaError::Num);
}
#[test]
fn date_year_over_9999_num() {
    er("=DATE(10000,1,1)", FormulaError::Num);
}

#[test]
fn year_extract() {
    n("=YEAR(DATE(2026,11,29))", 2026.0);
}
#[test]
fn month_extract() {
    n("=MONTH(DATE(2026,11,29))", 11.0);
}
#[test]
fn day_extract() {
    n("=DAY(DATE(2026,11,29))", 29.0);
}
#[test]
fn year_serial_60() {
    n("=YEAR(60)", 1900.0);
}
#[test]
fn month_serial_60() {
    n("=MONTH(60)", 2.0);
}
#[test]
fn day_serial_60() {
    n("=DAY(60)", 29.0);
}
#[test]
fn year_negative_num() {
    er("=YEAR(-1)", FormulaError::Num);
}

#[test]
fn time_noon() {
    n("=TIME(12,0,0)", 0.5);
}
#[test]
fn time_quarter_day() {
    n("=TIME(6,0,0)", 0.25);
}
#[test]
fn time_rollover_hour() {
    n("=HOUR(TIME(27,30,45))", 3.0);
}
#[test]
fn hour_extract() {
    n("=HOUR(TIME(23,59,58))", 23.0);
}
#[test]
fn minute_extract() {
    n("=MINUTE(TIME(14,45,30))", 45.0);
}
#[test]
fn second_extract() {
    n("=SECOND(TIME(14,45,30))", 30.0);
}
#[test]
fn time_negative_total_num() {
    er("=TIME(0,0,-1)", FormulaError::Num);
}
#[test]
fn hour_negative_num() {
    er("=HOUR(-0.1)", FormulaError::Num);
}

#[test]
fn datevalue_iso() {
    n("=DATEVALUE(\"2024-02-29\")", 45351.0);
}
#[test]
fn datevalue_korean() {
    n("=DATEVALUE(\"2024년 3월 15일\")", 45366.0);
}
#[test]
fn datevalue_garbage_value() {
    er("=DATEVALUE(\"not-a-date\")", FormulaError::Value);
}
#[test]
fn timevalue_pm() {
    n("=TIMEVALUE(\"2:30 PM\")", 14.5 / 24.0);
}
#[test]
fn timevalue_24h() {
    n("=TIMEVALUE(\"18:15:00\")", 18.25 / 24.0);
}
#[test]
fn timevalue_invalid_value() {
    er("=TIMEVALUE(\"25:99:00\")", FormulaError::Value);
}

#[test]
fn edate_add_months() {
    n("=EDATE(DATE(2024,1,31),1)", 45351.0);
}
#[test]
fn edate_sub_months() {
    n("=EDATE(DATE(2024,3,31),-1)", 45351.0);
}
#[test]
fn eomonth_leap_feb() {
    n("=EOMONTH(DATE(2024,1,10),1)", 45351.0);
}
#[test]
fn eomonth_nonleap_feb() {
    n("=EOMONTH(DATE(2023,1,10),1)", 44985.0);
}
#[test]
fn eomonth_zero_offset() {
    n("=DAY(EOMONTH(DATE(2024,4,3),0))", 30.0);
}
#[test]
fn edate_negative_result_num() {
    er("=EDATE(1,-2)", FormulaError::Num);
}

#[test]
fn days_diff() {
    n("=DAYS(DATE(2024,3,1),DATE(2024,2,28))", 2.0);
}
#[test]
fn days_nonleap() {
    n("=DAYS(DATE(2023,3,1),DATE(2023,2,28))", 1.0);
}
#[test]
fn days360_us_month_end() {
    n("=DAYS360(DATE(2023,1,31),DATE(2023,2,28),FALSE)", 28.0);
}
#[test]
fn days360_eu_month_end() {
    n("=DAYS360(DATE(2023,1,31),DATE(2023,2,28),TRUE)", 28.0);
}
#[test]
fn days360_full_year() {
    n("=DAYS360(DATE(2024,1,1),DATE(2025,1,1))", 360.0);
}

#[test]
fn datedif_y() {
    n("=DATEDIF(DATE(2020,3,15),DATE(2024,3,14),\"Y\")", 3.0);
}
#[test]
fn datedif_y_exact() {
    n("=DATEDIF(DATE(2020,3,15),DATE(2024,3,15),\"Y\")", 4.0);
}
#[test]
fn datedif_m() {
    n("=DATEDIF(DATE(2023,1,20),DATE(2024,3,10),\"M\")", 13.0);
}
#[test]
fn datedif_d() {
    n("=DATEDIF(DATE(2024,2,28),DATE(2024,3,1),\"D\")", 2.0);
}
#[test]
fn datedif_ym() {
    n("=DATEDIF(DATE(2020,10,20),DATE(2024,3,10),\"YM\")", 4.0);
}
#[test]
fn datedif_yd() {
    n("=DATEDIF(DATE(2024,1,15),DATE(2024,3,1),\"YD\")", 46.0);
}
#[test]
fn datedif_md() {
    n("=DATEDIF(DATE(2024,1,30),DATE(2024,3,5),\"MD\")", 4.0);
}
#[test]
fn datedif_start_gt_end_num() {
    er(
        "=DATEDIF(DATE(2025,1,1),DATE(2024,1,1),\"D\")",
        FormulaError::Num,
    );
}
#[test]
fn datedif_bad_unit_num() {
    er(
        "=DATEDIF(DATE(2024,1,1),DATE(2024,2,1),\"ZZ\")",
        FormulaError::Num,
    );
}

#[test]
fn yearfrac_all_five_daycount_bases() {
    let mut eng = SheetEngine::new("S");
    assert_rel(
        &mut eng,
        "=YEARFRAC(DATE(2023,1,1),DATE(2024,1,1),0)",
        1.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),1)",
        182.0 / 366.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),2)",
        182.0 / 360.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),3)",
        182.0 / 365.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),4)",
        0.5,
        1e-12,
    );
    assert_err(
        &mut eng,
        "=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),5)",
        FormulaError::Num,
    );
}

#[test]
fn weekday_type1_sun() {
    n("=WEEKDAY(DATE(2024,1,7),1)", 1.0);
}
#[test]
fn weekday_type2_mon() {
    n("=WEEKDAY(DATE(2024,1,1),2)", 1.0);
}
#[test]
fn weekday_type3_mon0() {
    n("=WEEKDAY(DATE(2024,1,1),3)", 0.0);
}
#[test]
fn weekday_type11_mon() {
    n("=WEEKDAY(DATE(2024,1,1),11)", 1.0);
}
#[test]
fn weekday_type17_sun() {
    n("=WEEKDAY(DATE(2024,1,7),17)", 1.0);
}
#[test]
fn weekday_bad_type_num() {
    er("=WEEKDAY(DATE(2024,1,1),9)", FormulaError::Num);
}

#[test]
fn weeknum_type1() {
    n("=WEEKNUM(DATE(2024,1,1),1)", 1.0);
}
#[test]
fn weeknum_type2() {
    n("=WEEKNUM(DATE(2024,1,8),2)", 2.0);
}
#[test]
fn weeknum_type21_iso() {
    n("=WEEKNUM(DATE(2021,1,1),21)", 53.0);
}
#[test]
fn isoweeknum_2021() {
    n("=ISOWEEKNUM(DATE(2021,1,1))", 53.0);
}
#[test]
fn isoweeknum_2024() {
    n("=ISOWEEKNUM(DATE(2024,1,1))", 1.0);
}

#[test]
fn workday_skip_weekend_and_holiday() {
    n("=WORKDAY(DATE(2024,1,5),1,DATE(2024,1,8))", 45300.0);
}
#[test]
fn workday_negative_step() {
    n("=WORKDAY(DATE(2024,1,8),-1)", 45296.0);
}
#[test]
fn workday_intl_numeric_weekend() {
    n("=WORKDAY.INTL(DATE(2024,1,4),2,7)", 45299.0);
}
#[test]
fn workday_intl_mask_string() {
    n("=WORKDAY.INTL(DATE(2024,1,1),1,\"1111110\")", 45298.0);
}
#[test]
fn workday_intl_all_weekend_value() {
    er(
        "=WORKDAY.INTL(DATE(2024,1,1),1,\"1111111\")",
        FormulaError::Value,
    );
}
#[test]
fn networkdays_basic() {
    n("=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7))", 5.0);
}
#[test]
fn networkdays_with_holiday() {
    n(
        "=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7),DATE(2024,1,3))",
        4.0,
    );
}
#[test]
fn networkdays_reversed_neg() {
    n("=NETWORKDAYS(DATE(2024,1,7),DATE(2024,1,1))", -5.0);
}
#[test]
fn networkdays_intl_mask() {
    n(
        "=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),\"0000001\")",
        6.0,
    );
}

#[test]
fn today_and_now_agree_on_integer_day_and_fraction() {
    let eng = SheetEngine::new("S");
    let t = match eng.evaluate_formula_str("=TODAY()") {
        EvaluatedCellValue::Number(v) => v,
        other => panic!("TODAY={other:?}"),
    };
    let nw = match eng.evaluate_formula_str("=NOW()") {
        EvaluatedCellValue::Number(v) => v,
        other => panic!("NOW={other:?}"),
    };
    assert!(t >= 45000.0 && (nw - t).abs() <= 1.0);
}

#[test]
fn date_system_1904_year_baseline_shifts_serial_zero() {
    let mut eng = SheetEngine::new("S");
    let _guard = enter_date_system(true);
    assert_num(&mut eng, "=YEAR(0)", 1904.0, 0.0);
    assert_num(&mut eng, "=DATE(1904,1,1)", 0.0, 0.0);
    assert_num(&mut eng, "=DATE(1904,1,2)", 1.0, 0.0);
}
