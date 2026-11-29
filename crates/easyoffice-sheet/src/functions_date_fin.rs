//! Date, time, and cell-inspection functions, including `WORKDAY.INTL` and `NETWORKDAYS.INTL`
//! backed by a 7-bit `u8` weekend bitmask (clean-room implementation per OASIS OpenFormula 1.3 §6.10, §6.13).

use crate::date_locale_parse::{local_ymd_hms, parse_date_serial_locale, parse_time_serial_locale};
use crate::date_system::{from_1900, in_date_1904, to_1900};
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};

/// 9999-12-31 in the 1900 system (the 1904 system ends 1,462 days earlier: `max_serial`).
const MAX_SERIAL_1900: i64 = 2_958_465;
const SECONDS_PER_DAY: i64 = 86_400;
const MONTHS_PER_YEAR: i64 = 12;
const MONTH_BOUNDS: (f64, f64) = (-1_000_000.0, 1_000_000.0);
const DAY_BOUNDS: (f64, f64) = (-100_000_000.0, 100_000_000.0);
const TIME_BOUNDS: (f64, f64) = (-1_000_000_000.0, 1_000_000_000.0);

/// The last serial of the current date system (9999-12-31).
pub(crate) fn max_serial() -> i64 {
    from_1900(MAX_SERIAL_1900)
}

fn serial_bounds_from_zero() -> (f64, f64) {
    (0.0, max_serial() as f64)
}

fn serial_bounds_from_one() -> (f64, f64) {
    (1.0, max_serial() as f64)
}
/// Default Saturday (bit 5) + Sunday (bit 6) weekend bitmask (`0b110_0000`).
const DEFAULT_WEEKEND_MASK: u8 = (1 << 5) | (1 << 6);

fn check_date_arity(args: &[Expr], min: usize, max: usize) -> Result<(), FormulaError> {
    if !(min..=max).contains(&args.len()) {
        Err(FormulaError::Value)
    } else {
        Ok(())
    }
}

fn number(v: f64) -> Result<EvaluatedCellValue, FormulaError> {
    Ok(EvaluatedCellValue::Number(v))
}

/// 7-bit weekend bitmasks for OpenFormula / spreadsheet weekend codes `1..=7`
/// (`bit 0 = Monday .. bit 6 = Sunday`).
const WEEKEND_CODES_1_7: [u8; 7] = [
    (1 << 5) | (1 << 6), // 1: Saturday, Sunday
    (1 << 6) | (1 << 0), // 2: Sunday, Monday
    (1 << 0) | (1 << 1), // 3: Monday, Tuesday
    (1 << 1) | (1 << 2), // 4: Tuesday, Wednesday
    (1 << 2) | (1 << 3), // 5: Wednesday, Thursday
    (1 << 3) | (1 << 4), // 6: Thursday, Friday
    (1 << 4) | (1 << 5), // 7: Friday, Saturday
];

#[inline]
fn weekday_mon0(serial: i64) -> u32 {
    (to_1900(serial) - 2).rem_euclid(7) as u32
}

#[inline]
fn is_workday_with_mask(serial: i64, weekend_mask: u8) -> bool {
    ((weekend_mask >> weekday_mon0(serial)) & 1) == 0
}

#[inline]
fn step_next_workday(
    mut cur: i64,
    dir: i64,
    workdays_mask: u8,
    min_serial: i64,
    max_s: i64,
) -> Result<i64, FormulaError> {
    for _ in 0..7 {
        cur += dir;
        if !(min_serial..=max_s).contains(&cur) {
            return Err(FormulaError::Num);
        }
        if ((workdays_mask >> weekday_mon0(cur)) & 1) != 0 {
            return Ok(cur);
        }
    }
    Err(FormulaError::Num)
}

/// Compiles an OpenFormula `WORKDAY.INTL`/`NETWORKDAYS.INTL` weekend selector (`1..=7`,
/// `11..=17`, or 7-character `'0'`/`'1'` string for Monday..Sunday) into a 7-bit mask.
fn compile_weekend_mask(val: &EvaluatedCellValue) -> Result<u8, FormulaError> {
    match val {
        EvaluatedCellValue::Error(e) => Err(*e),
        EvaluatedCellValue::Empty => Err(FormulaError::Num),
        EvaluatedCellValue::Boolean(_) => Err(FormulaError::Value),
        EvaluatedCellValue::Number(n) => {
            if !n.is_finite() {
                return Err(FormulaError::Num);
            }
            let t = n.trunc();
            if (1.0..=7.0).contains(&t) {
                Ok(WEEKEND_CODES_1_7[(t as usize) - 1])
            } else if (11.0..=17.0).contains(&t) {
                let code = t as u32;
                Ok(1u8 << ((code + 2) % 7))
            } else {
                Err(FormulaError::Num)
            }
        }
        EvaluatedCellValue::Text(s) => {
            if s.bytes().all(|b| b == b'0' || b == b'1') {
                if s.len() != 7 {
                    return Err(FormulaError::Value);
                }
                let mut mask = 0u8;
                for (i, b) in s.bytes().enumerate() {
                    if b == b'1' {
                        mask |= 1u8 << i;
                    }
                }
                if mask == 0b0111_1111 {
                    return Err(FormulaError::Value);
                }
                Ok(mask)
            } else if let Some(n) = crate::coercion::parse_strict_number(s) {
                compile_weekend_mask(&EvaluatedCellValue::Number(n))
            } else {
                Err(FormulaError::Value)
            }
        }
    }
}

/// Shifts a year/month pair by `months`, returning the normalized `(year, month)`.
fn shift_year_month(year: i64, month: i64, months: i64) -> Result<(i64, i64), FormulaError> {
    let total_m = year
        .checked_mul(MONTHS_PER_YEAR)
        .and_then(|v| v.checked_add(month - 1))
        .and_then(|v| v.checked_add(months))
        .ok_or(FormulaError::Num)?;
    Ok((
        total_m.div_euclid(MONTHS_PER_YEAR),
        total_m.rem_euclid(MONTHS_PER_YEAR) + 1,
    ))
}

/// Difference between two serials for a DATEDIF unit, or `None` for an unknown unit.
fn datedif_diff(unit: &str, s1: i64, s2: i64) -> Option<i64> {
    let u = unit.trim();
    let (y1, m1, d1) = civil_from_serial(s1);
    let (y2, m2, d2) = civil_from_serial(s2);
    let diff = if u.eq_ignore_ascii_case("D") {
        s2 - s1
    } else if u.eq_ignore_ascii_case("M") {
        (y2 - y1) * 12 + (m2 - m1) - i64::from(d2 < d1)
    } else if u.eq_ignore_ascii_case("Y") {
        (y2 - y1) - i64::from((m2, d2) < (m1, d1))
    } else if u.eq_ignore_ascii_case("YM") {
        ((m2 - m1) - i64::from(d2 < d1)).rem_euclid(12)
    } else if u.eq_ignore_ascii_case("MD") {
        if d2 >= d1 {
            d2 - d1
        } else {
            let (py, pm) = if m2 == 1 { (y2 - 1, 12) } else { (y2, m2 - 1) };
            days_in_month(py, pm) - d1 + d2
        }
    } else if u.eq_ignore_ascii_case("YD") {
        let mut cand = serial_from_civil(y2, m1, d1);
        if cand > s2 {
            cand = serial_from_civil(y2 - 1, m1, d1);
        }
        s2 - cand
    } else {
        return None;
    };
    Some(diff)
}

fn date_today_now(is_today: bool, args: &[Expr]) -> Result<EvaluatedCellValue, FormulaError> {
    check_date_arity(args, 0, 0)?;
    let (y, m, d, h, min, s) = local_ymd_hms();
    let days = serial_from_civil(y, m, d) as f64;
    number(if is_today {
        days
    } else {
        days + ((h * 3600 + min * 60 + s) as f64) / SECONDS_PER_DAY as f64
    })
}

impl SheetEngine {
    pub(crate) fn eval_date_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        match name {
            "DATE" => self.date_date(args, ctx, depth),
            "YEAR" | "MONTH" | "DAY" => self.date_ymd_part(name, args, ctx, depth),
            "TIME" => self.date_time(args, ctx, depth),
            "HOUR" | "MINUTE" | "SECOND" => self.date_time_part(name, args, ctx, depth),
            "DAYS" => self.date_days(args, ctx, depth),
            "DAYS360" => self.date_days360(args, ctx, depth),
            "EDATE" | "EOMONTH" => self.date_edate(name == "EOMONTH", args, ctx, depth),
            "TODAY" | "NOW" => date_today_now(name == "TODAY", args),
            "DATEVALUE" => self.date_datevalue(args, ctx, depth),
            "TIMEVALUE" => self.date_timevalue(args, ctx, depth),
            "WEEKDAY" => self.date_weekday(args, ctx, depth),
            "WEEKNUM" | "ISOWEEKNUM" => self.date_weeknum(name == "ISOWEEKNUM", args, ctx, depth),
            "YEARFRAC" => self.date_yearfrac(args, ctx, depth),
            "DATEDIF" => self.date_datedif(args, ctx, depth),
            "WORKDAY" | "WORKDAY.INTL" => {
                self.date_workday(name == "WORKDAY.INTL", args, ctx, depth)
            }
            "NETWORKDAYS" | "NETWORKDAYS.INTL" => {
                self.date_networkdays(name == "NETWORKDAYS.INTL", args, ctx, depth)
            }
            _ => Err(FormulaError::Name),
        }
    }

    /// Evaluates `arg` as a number and range-checks it into an `i64`.
    fn arg_i64(
        &self,
        arg: &Expr,
        bounds: (f64, f64),
        floor: bool,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<i64, FormulaError> {
        let v = self.eval_arg_num(arg, ctx, depth)?;
        checked_f64_to_i64(if floor { v.floor() } else { v }, bounds.0, bounds.1)
    }

    fn date_date(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 3, 3)?;
        let mut y = self.arg_i64(&args[0], (0.0, 9_999.999_999), false, ctx, depth)?;
        if (0..1900).contains(&y) {
            y += 1900;
        }
        let m = self.arg_i64(&args[1], MONTH_BOUNDS, false, ctx, depth)?;
        let d = self.arg_i64(&args[2], DAY_BOUNDS, false, ctx, depth)?;
        let (adj_y, adj_m) = shift_year_month(y, 1, m - 1)?;
        let serial = serial_from_civil(adj_y, adj_m, 1)
            .checked_add(d - 1)
            .ok_or(FormulaError::Num)?;
        if !(0..=max_serial()).contains(&serial) {
            return Err(FormulaError::Num);
        }
        number(serial as f64)
    }

    fn date_ymd_part(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 1, 1)?;
        let serial = self.arg_i64(&args[0], serial_bounds_from_zero(), true, ctx, depth)?;
        let (y, m, d) = if serial == 0 && !in_date_1904() {
            (1900, 1, 0)
        } else {
            civil_from_serial(serial)
        };
        number(match name {
            "YEAR" => y,
            "MONTH" => m,
            _ => d,
        } as f64)
    }

    fn date_time(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 3, 3)?;
        let h = self.arg_i64(&args[0], TIME_BOUNDS, false, ctx, depth)?;
        let m = self.arg_i64(&args[1], TIME_BOUNDS, false, ctx, depth)?;
        let s = self.arg_i64(&args[2], TIME_BOUNDS, false, ctx, depth)?;
        let total = h
            .checked_mul(3600)
            .and_then(|v| m.checked_mul(60).and_then(|m60| v.checked_add(m60)))
            .and_then(|v| v.checked_add(s))
            .ok_or(FormulaError::Num)?;
        if total < 0 {
            return Err(FormulaError::Num);
        }
        number(((total % SECONDS_PER_DAY) as f64) / SECONDS_PER_DAY as f64)
    }

    fn date_time_part(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 1, 1)?;
        let n = self.eval_arg_num(&args[0], ctx, depth)?;
        if !n.is_finite() || !(0.0..=1e15).contains(&n) {
            return Err(FormulaError::Num);
        }
        let secs = (n.fract() * SECONDS_PER_DAY as f64).round() as i64 % SECONDS_PER_DAY;
        number(match name {
            "HOUR" => secs / 3600,
            "MINUTE" => (secs % 3600) / 60,
            _ => secs % 60,
        } as f64)
    }

    fn date_days(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 2, 2)?;
        let end_d = self.arg_i64(&args[0], DAY_BOUNDS, false, ctx, depth)?;
        let start_d = self.arg_i64(&args[1], DAY_BOUNDS, false, ctx, depth)?;
        number((end_d - start_d) as f64)
    }

    fn date_days360(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 2, 3)?;
        let s1 = self.arg_i64(&args[0], serial_bounds_from_one(), true, ctx, depth)?;
        let s2 = self.arg_i64(&args[1], serial_bounds_from_one(), true, ctx, depth)?;
        let method = match args.get(2) {
            Some(arg) if !matches!(arg, Expr::Missing) => self
                .eval_arg_val(arg, ctx, depth)?
                .as_bool()
                .ok_or(FormulaError::Value)?,
            _ => false,
        };
        let (y1, m1, mut d1) = civil_from_serial(s1);
        let (y2, m2, mut d2) = civil_from_serial(s2);
        if method {
            d1 = d1.min(30);
            d2 = d2.min(30);
        } else {
            if m1 == 2 && d1 == days_in_month(y1, 2) {
                if m2 == 2 && d2 == days_in_month(y2, 2) {
                    d2 = 30;
                }
                d1 = 30;
            }
            if d2 == 31 && d1 >= 30 {
                d2 = 30;
            }
            if d1 == 31 {
                d1 = 30;
            }
        }
        number(((y2 - y1) * 360 + (m2 - m1) * 30 + (d2 - d1)) as f64)
    }

    fn date_edate(
        &self,
        end_of_month: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 2, 2)?;
        let start_s = self.arg_i64(&args[0], serial_bounds_from_one(), true, ctx, depth)?;
        let months = self.arg_i64(&args[1], MONTH_BOUNDS, false, ctx, depth)?;
        let (y, m, d) = civil_from_serial(start_s);
        let (ny, nm) = shift_year_month(y, m, months)?;
        let max_d = if ny == 1900 && nm == 2 {
            28
        } else {
            days_in_month(ny, nm)
        };
        let nd = if end_of_month { max_d } else { d.min(max_d) };
        let serial = serial_from_civil(ny, nm, nd);
        if !(1..=max_serial()).contains(&serial) {
            return Err(FormulaError::Num);
        }
        number(serial as f64)
    }

    fn date_datevalue(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 1, 1)?;
        let EvaluatedCellValue::Text(s) = self.eval_arg_val(&args[0], ctx, depth)? else {
            return Err(FormulaError::Value);
        };
        parse_date_serial_locale(&s)
            .map(EvaluatedCellValue::Number)
            .ok_or(FormulaError::Value)
    }

    fn date_timevalue(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 1, 1)?;
        let EvaluatedCellValue::Text(s) = self.eval_arg_val(&args[0], ctx, depth)? else {
            return Err(FormulaError::Value);
        };
        parse_time_serial_locale(&s)
            .map(EvaluatedCellValue::Number)
            .ok_or(FormulaError::Value)
    }

    fn date_weekday(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 1, 2)?;
        let serial = self.arg_i64(&args[0], serial_bounds_from_zero(), true, ctx, depth)?;
        let ret_type = match args.get(1) {
            Some(arg) => self.arg_i64(arg, (1.0, 17.0), false, ctx, depth)?,
            None => 1,
        };
        // Types 11 to 17 number the week from Monday to Sunday (11) through Sunday (17).
        let w = match ret_type {
            1 => (to_1900(serial) - 1).rem_euclid(7) + 1,
            2 => (to_1900(serial) - 2).rem_euclid(7) + 1,
            3 => (to_1900(serial) - 2).rem_euclid(7),
            11..=17 => (to_1900(serial) - (ret_type - 9)).rem_euclid(7) + 1,
            _ => return Err(FormulaError::Num),
        };
        number(w as f64)
    }

    fn date_weeknum(
        &self,
        is_iso: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 1, if is_iso { 1 } else { 2 })?;
        let serial = self.arg_i64(&args[0], serial_bounds_from_one(), true, ctx, depth)?;
        let ret_type = if is_iso {
            21
        } else if let Some(arg) = args.get(1) {
            self.arg_i64(arg, (1.0, 21.0), false, ctx, depth)?
        } else {
            1
        };
        if ret_type == 21 {
            let thu = serial + 3 - (to_1900(serial) - 2).rem_euclid(7);
            let (iso_y, _, _) = civil_from_serial(thu);
            let jan1 = serial_from_civil(iso_y, 1, 1);
            return number(((thu - jan1) / 7 + 1) as f64);
        }
        let week_start = match ret_type {
            1 | 17 => 0,
            2 | 11 => 1,
            12 => 2,
            13 => 3,
            14 => 4,
            15 => 5,
            16 => 6,
            _ => return Err(FormulaError::Num),
        };
        let (y, _, _) = civil_from_serial(serial);
        let jan1 = serial_from_civil(y, 1, 1);
        let jan1_off = ((to_1900(jan1) - 1).rem_euclid(7) - week_start).rem_euclid(7);
        number(((serial - jan1 + jan1_off) / 7 + 1) as f64)
    }

    fn date_yearfrac(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 2, 3)?;
        let s1 = self.arg_i64(&args[0], serial_bounds_from_one(), true, ctx, depth)?;
        let s2 = self.arg_i64(&args[1], serial_bounds_from_one(), true, ctx, depth)?;
        let basis = match args.get(2) {
            Some(arg) if !matches!(arg, Expr::Missing) => {
                self.arg_i64(arg, (0.0, 4.0), false, ctx, depth)?
            }
            _ => 0,
        };
        let (d1, d2) = if s1 <= s2 { (s1, s2) } else { (s2, s1) };
        number(compute_yearfrac(d1, d2, basis))
    }

    fn date_datedif(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 3, 3)?;
        let s1 = self.arg_i64(&args[0], serial_bounds_from_zero(), true, ctx, depth)?;
        let s2 = self.arg_i64(&args[1], serial_bounds_from_zero(), true, ctx, depth)?;
        if s1 > s2 {
            return Err(FormulaError::Num);
        }
        let EvaluatedCellValue::Text(unit) = self.eval_arg_val(&args[2], ctx, depth)? else {
            return Err(FormulaError::Value);
        };
        let diff = datedif_diff(&unit, s1, s2).ok_or(FormulaError::Num)?;
        number(diff as f64)
    }

    /// Collects the optional holiday list at `args[idx]` as sorted, unique floored serials.
    fn eval_holidays(
        &self,
        args: &[Expr],
        idx: usize,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Vec<i64>, FormulaError> {
        let Some(arg) = args.get(idx) else {
            return Ok(Vec::new());
        };
        if matches!(arg, Expr::Missing) {
            return Ok(Vec::new());
        }
        let mut holidays = Vec::new();
        let (min_s, max_s) = DAY_BOUNDS;
        for v in self.eval_range_vec(arg, ctx, depth)? {
            match v {
                EvaluatedCellValue::Error(e) => return Err(e),
                EvaluatedCellValue::Empty => {}
                other => {
                    let n = other.as_number().ok_or(FormulaError::Value)?;
                    let floored = n.floor();
                    if !floored.is_finite() || floored < min_s || floored > max_s {
                        return Err(FormulaError::Num);
                    }
                    holidays.push(floored as i64);
                }
            }
        }
        holidays.sort_unstable();
        holidays.dedup();
        Ok(holidays)
    }

    fn eval_weekend_mask_arg(
        &self,
        args: &[Expr],
        is_intl: bool,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<(u8, usize), FormulaError> {
        if !is_intl {
            return Ok((DEFAULT_WEEKEND_MASK, 2));
        }
        let mask = match args.get(2) {
            None | Some(Expr::Missing) => DEFAULT_WEEKEND_MASK,
            Some(arg) => {
                let v = self.eval_arg_val(arg, ctx, depth)?;
                compile_weekend_mask(&v)?
            }
        };
        Ok((mask, 3))
    }

    /// `WORKDAY` / `WORKDAY.INTL` using O(1) week-skipping via 7-bit `workdays_mask`
    /// plus a single monotonic sweep over sorted unique holidays.
    fn date_workday(
        &self,
        is_intl: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 2, if is_intl { 4 } else { 3 })?;
        let min_serial = serial_bounds_from_one().0 as i64;
        let max_s = max_serial();
        let start = self.arg_i64(&args[0], serial_bounds_from_one(), true, ctx, depth)?;
        let delta = self.arg_i64(&args[1], MONTH_BOUNDS, false, ctx, depth)?;
        let (weekend_mask, holiday_idx) = self.eval_weekend_mask_arg(args, is_intl, ctx, depth)?;
        let holidays = self.eval_holidays(args, holiday_idx, ctx, depth)?;
        if delta == 0 {
            return number(start as f64);
        }
        let workdays_mask = (!weekend_mask) & 0x7F;
        let per_week = workdays_mask.count_ones() as i64;
        if per_week == 0 {
            return Err(FormulaError::Value);
        }
        let dir = if delta > 0 { 1i64 } else { -1i64 };
        let abs_days = delta.abs();
        let whole_weeks = (abs_days - 1) / per_week;
        let week_shift = whole_weeks.checked_mul(7 * dir).ok_or(FormulaError::Num)?;
        let mut cur = start.checked_add(week_shift).ok_or(FormulaError::Num)?;
        if !(min_serial..=max_s).contains(&cur) {
            return Err(FormulaError::Num);
        }
        let rem_in_week = abs_days - whole_weeks * per_week;
        for _ in 0..rem_in_week {
            cur = step_next_workday(cur, dir, workdays_mask, min_serial, max_s)?;
        }
        if dir > 0 {
            let start_idx = holidays.partition_point(|&h| h <= start);
            for &h in &holidays[start_idx..] {
                if !is_workday_with_mask(h, weekend_mask) {
                    continue;
                }
                if h > cur {
                    break;
                }
                cur = step_next_workday(cur, 1, workdays_mask, min_serial, max_s)?;
            }
        } else {
            let end_idx = holidays.partition_point(|&h| h < start);
            for &h in holidays[..end_idx].iter().rev() {
                if !is_workday_with_mask(h, weekend_mask) {
                    continue;
                }
                if h < cur {
                    break;
                }
                cur = step_next_workday(cur, -1, workdays_mask, min_serial, max_s)?;
            }
        }
        number(cur as f64)
    }

    /// `NETWORKDAYS` / `NETWORKDAYS.INTL` in `O(1 + H log H)` using doubled-mask bitshift popcount.
    fn date_networkdays(
        &self,
        is_intl: bool,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        check_date_arity(args, 2, if is_intl { 4 } else { 3 })?;
        let s1 = self.arg_i64(&args[0], serial_bounds_from_one(), true, ctx, depth)?;
        let s2 = self.arg_i64(&args[1], serial_bounds_from_one(), true, ctx, depth)?;
        let (weekend_mask, holiday_idx) = self.eval_weekend_mask_arg(args, is_intl, ctx, depth)?;
        let holidays = self.eval_holidays(args, holiday_idx, ctx, depth)?;
        let (lo, hi, sign) = if s1 <= s2 {
            (s1, s2, 1i64)
        } else {
            (s2, s1, -1i64)
        };
        let workdays_mask = (!weekend_mask) & 0x7F;
        let span = (hi - lo + 1) as u64;
        let weeks = span / 7;
        let rem = (span % 7) as u32;
        let per_week = workdays_mask.count_ones() as u64;
        let start_dow = weekday_mon0(lo);
        let doubled = (workdays_mask as u16) | ((workdays_mask as u16) << 7);
        let rem_mask = if rem == 0 {
            0
        } else {
            (doubled >> start_dow) & ((1u16 << rem) - 1)
        };
        let mut cnt = (weeks * per_week + (rem_mask.count_ones() as u64)) as i64;
        let h_start = holidays.partition_point(|&h| h < lo);
        let h_end = holidays.partition_point(|&h| h <= hi);
        for &h in &holidays[h_start..h_end] {
            if is_workday_with_mask(h, weekend_mask) {
                cnt -= 1;
            }
        }
        number((cnt * sign) as f64)
    }

    pub(crate) fn eval_info_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        if args.len() != 1 {
            return Err(FormulaError::Value);
        }
        let val = self.eval_expr_ctx(&args[0], ctx, depth);
        match name {
            "ISBLANK" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Empty
            ))),
            "ISNUMBER" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Number(_)
            ))),
            "ISTEXT" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Text(_)
            ))),
            "ISNONTEXT" => Ok(EvaluatedCellValue::Boolean(!matches!(
                val,
                EvaluatedCellValue::Text(_)
            ))),
            "ISLOGICAL" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Boolean(_)
            ))),
            "ISERR" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Error(e) if e != FormulaError::Na
            ))),
            "ISERROR" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Error(_)
            ))),
            "ISNA" => Ok(EvaluatedCellValue::Boolean(matches!(
                val,
                EvaluatedCellValue::Error(FormulaError::Na)
            ))),
            "ISEVEN" | "ISODD" => {
                if let EvaluatedCellValue::Error(e) = val {
                    return Err(e);
                }
                if matches!(val, EvaluatedCellValue::Boolean(_)) {
                    return Err(FormulaError::Value);
                }
                let raw_n = val.as_number().ok_or(FormulaError::Value)?;
                let n = checked_f64_to_i64(raw_n.trunc().abs(), 0.0, 9e15)?;
                let is_even = n % 2 == 0;
                Ok(EvaluatedCellValue::Boolean(if name == "ISEVEN" {
                    is_even
                } else {
                    !is_even
                }))
            }
            "TYPE" => {
                let code = match val {
                    EvaluatedCellValue::Empty | EvaluatedCellValue::Number(_) => 1.0,
                    EvaluatedCellValue::Text(_) => 2.0,
                    EvaluatedCellValue::Boolean(_) => 4.0,
                    EvaluatedCellValue::Error(_) => 16.0,
                };
                Ok(EvaluatedCellValue::Number(code))
            }
            "ERROR.TYPE" => match val {
                EvaluatedCellValue::Error(e) => number(match e {
                    FormulaError::DivByZero => 2.0,
                    FormulaError::Value => 3.0,
                    FormulaError::Ref => 4.0,
                    FormulaError::Name => 5.0,
                    FormulaError::Num | FormulaError::Cycle => 6.0,
                    FormulaError::Na => 7.0,
                    FormulaError::Spill => 9.0,
                    FormulaError::Connect => 10.0,
                    FormulaError::Blocked => 11.0,
                    FormulaError::Calc => 14.0,
                }),
                _ => Err(FormulaError::Na),
            },
            _ => Err(FormulaError::Name),
        }
    }
}

pub(crate) fn day_count_and_year_basis(d1: i64, d2: i64, basis: i64) -> (f64, f64) {
    let (y1, m1, mut day1) = civil_from_serial(d1);
    let (y2, m2, mut day2) = civil_from_serial(d2);
    match basis {
        0 => {
            if m1 == 2 && day1 == days_in_month(y1, 2) {
                if m2 == 2 && day2 == days_in_month(y2, 2) {
                    day2 = 30;
                }
                day1 = 30;
            }
            if day2 == 31 && day1 >= 30 {
                day2 = 30;
            }
            if day1 == 31 {
                day1 = 30;
            }
            (
                ((y2 - y1) * 360 + (m2 - m1) * 30 + (day2 - day1)) as f64,
                360.0,
            )
        }
        1 => {
            let denom = if (y2 - y1) > 1 || (y2 == y1 + 1 && (m2, day2) > (m1, day1)) {
                (y1..=y2)
                    .map(|y| {
                        if days_in_month(y, 2) == 29 {
                            366.0
                        } else {
                            365.0
                        }
                    })
                    .sum::<f64>()
                    / (y2 - y1 + 1) as f64
            } else {
                let feb29_y1 =
                    days_in_month(y1, 2) == 29 && (d1..=d2).contains(&serial_from_civil(y1, 2, 29));
                let feb29_y2 =
                    days_in_month(y2, 2) == 29 && (d1..=d2).contains(&serial_from_civil(y2, 2, 29));
                if feb29_y1 || feb29_y2 || (y1 == y2 && days_in_month(y1, 2) == 29) {
                    366.0
                } else {
                    365.0
                }
            };
            ((d2 - d1) as f64, denom)
        }
        2 => ((d2 - d1) as f64, 360.0),
        3 => ((d2 - d1) as f64, 365.0),
        _ => (
            ((y2 - y1) * 360 + (m2 - m1) * 30 + (day2.min(30) - day1.min(30))) as f64,
            360.0,
        ),
    }
}

fn compute_yearfrac(d1: i64, d2: i64, basis: i64) -> f64 {
    if d1 == d2 {
        return 0.0;
    }
    let (days, year_basis) = day_count_and_year_basis(d1, d2, basis);
    days / year_basis
}

pub(crate) fn parse_iso_date_serial(s: &str) -> Option<f64> {
    crate::coercion::parse_iso_date_serial(s)
}

pub(crate) fn ymd_to_excel_serial(y: i64, m: i64, d: i64) -> Result<i64, FormulaError> {
    if !(1900..=9999).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=days_in_month(y, m)).contains(&d)
    {
        return Err(FormulaError::Value);
    }
    Ok(serial_from_civil(y, m, d))
}

#[inline]
fn checked_f64_to_i64(n: f64, min: f64, max: f64) -> Result<i64, FormulaError> {
    if !n.is_finite() || !(min..=max).contains(&n) {
        return Err(FormulaError::Num);
    }
    Ok(n.trunc() as i64)
}

pub(crate) fn serial_from_civil(y: i64, m: i64, d: i64) -> i64 {
    if y == 1900 && m == 2 && d == 29 {
        return from_1900(60);
    }
    let yr = y - if m <= 2 { 1 } else { 0 };
    let era = if yr >= 0 { yr } else { yr - 399 } / 400;
    let yoe = yr - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let raw = era * 146_097 + doe - 719_468 + 25_569;
    from_1900(if raw <= 60 { raw - 1 } else { raw })
}

pub(crate) fn civil_from_serial(serial: i64) -> (i64, i64, i64) {
    let serial = to_1900(serial);
    if serial == 60 {
        return (1900, 2, 29);
    }
    let adj = if serial < 60 { serial + 1 } else { serial };
    let z = adj - 25_569 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

pub(crate) fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if y == 1900 || (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workday_intl_and_networkdays_intl_weekend_bitmask() {
        let mut s = SheetEngine::new("DateIntlTest");
        s.set_cell("A1", "=DATE(2026,1,5)").unwrap(); // Monday
        s.set_cell("A2", "=DATE(2026,1,16)").unwrap(); // Friday (next week)
        s.set_cell("H1", "=DATE(2026,1,7)").unwrap();
        assert_eq!(
            s.evaluate_formula_str("=NETWORKDAYS.INTL(A1, A2, 1)"),
            EvaluatedCellValue::Number(10.0)
        );
        assert_eq!(
            s.evaluate_formula_str("=NETWORKDAYS.INTL(A1, A2, 11)"),
            EvaluatedCellValue::Number(11.0)
        );
        assert_eq!(
            s.evaluate_formula_str("=NETWORKDAYS.INTL(A1, A2, \"0000111\", H1)"),
            EvaluatedCellValue::Number(7.0)
        );
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY.INTL(A1, 5, 1)"),
            s.evaluate_formula_str("=DATE(2026,1,12)")
        );
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY.INTL(A1, 5, \"0000111\")"),
            s.evaluate_formula_str("=DATE(2026,1,13)")
        );
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY.INTL(A1, 5, \"1111111\")"),
            EvaluatedCellValue::Error(FormulaError::Value)
        );
        // Reverse direction, duplicate holidays, weekend holidays, and full 8100-year span.
        s.set_cell("H2", "=DATE(2026,1,10)").unwrap(); // Saturday
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY.INTL(DATE(2026,1,6), -1, 1, A1)"),
            s.evaluate_formula_str("=DATE(2026,1,2)")
        );
        assert_eq!(
            s.evaluate_formula_str("=NETWORKDAYS.INTL(A2, A1, 1, H1:H2)"),
            EvaluatedCellValue::Number(-9.0)
        );
        assert_eq!(
            s.evaluate_formula_str("=NETWORKDAYS(1, 2958465)"),
            EvaluatedCellValue::Number(2_113_190.0)
        );
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY.INTL(A1, 1, 8)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY.INTL(A1, 1, \"010\")"),
            EvaluatedCellValue::Error(FormulaError::Value)
        );
        assert_eq!(
            s.evaluate_formula_str("=WORKDAY(DATE(1900,1,2), -2)"),
            EvaluatedCellValue::Error(FormulaError::Num)
        );
    }
}
