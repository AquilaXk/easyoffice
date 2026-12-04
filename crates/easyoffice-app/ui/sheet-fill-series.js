// Worksheet Fill > Series planner (PD-444): the 계열 dialog's linear, growth, date and auto fill series over the selected
// cells, with the step value, the stop value and the trend fit, within hard cell and step bounds.
//
// Reuse (구현 원칙 3단계): (1) the maintained open source spreadsheets looked at (see THIRD_PARTY_NOTICES.md) have the drag-handle
// fill only and no series dialog; the one engine that has the dialog is under a file-level copyleft licence, so none of its code
// is used. (2) The auto fill type calls `planFill` of sheet-fill-core.js. (3) The linear, growth
// and trend arithmetic is the textbook formula (start + step * k, start * step ^ k, least squares on the index or on the
// logarithm) written directly; the calendar arithmetic uses the public domain civil-date algorithms of Howard Hinnant
// (https://howardhinnant.github.io/date_algorithms.html) with the 1900 leap year bug of the date system kept.
(function (host) {
  "use strict";

  const core = host.__EASYOFFICE_SHEET_FILL_CORE__;
  const { MAX_FILL_STEPS, MAX_FILL_CELLS } = core;
  const NUMBER_RE = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/;
  const DIGITS = 15;
  const TYPES = ["linear", "growth", "date", "auto"];
  const UNITS = ["day", "weekday", "month", "year"];
  const MAX_SERIAL_1900 = 2958465; // 9999-12-31
  const MAX_SERIAL_1904 = 2957003;
  const WEEKDAYS_PER_WEEK = 5;
  const DAYS_PER_WEEK = 7;
  const MONTHS_PER_YEAR = 12;

  const parseNumber = (text) => {
    const t = String(text ?? "").trim();
    if (!NUMBER_RE.test(t)) return null;
    const n = Number(t);
    return Number.isFinite(n) ? n : null;
  };

  // ---- calendar (Hinnant's civil date algorithms; days count from 1970-01-01) ------------------------------------------
  function daysFromCivil(year, month, day) {
    const y = year - (month <= 2 ? 1 : 0);
    const era = Math.floor(y / 400);
    const yoe = y - era * 400;
    const doy = Math.floor((153 * (month + (month > 2 ? -3 : 9)) + 2) / 5) + day - 1;
    return era * 146097 + yoe * 365 + Math.floor(yoe / 4) - Math.floor(yoe / 100) + doy - 719468;
  }

  function civilFromDays(days) {
    const z = days + 719468;
    const era = Math.floor(z / 146097);
    const doe = z - era * 146097;
    const yoe = Math.floor((doe - Math.floor(doe / 1460) + Math.floor(doe / 36524) - Math.floor(doe / 146096)) / 365);
    const doy = doe - (365 * yoe + Math.floor(yoe / 4) - Math.floor(yoe / 100));
    const mp = Math.floor((5 * doy + 2) / 153);
    const month = mp < 10 ? mp + 3 : mp - 9;
    return { year: yoe + era * 400 + (month <= 2 ? 1 : 0), month, day: doy - Math.floor((153 * mp + 2) / 5) + 1 };
  }

  const isLeap = (y) => (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
  const monthLength = (y, m) => (m === 2 ? (isLeap(y) ? 29 : 28) : m === 4 || m === 6 || m === 9 || m === 11 ? 30 : 31);

  // The serial numbers of the 1900 date system count a leap day that did not happen (serial 60); the 1904 system has none.
  function calendarOf(date1904) {
    const epoch1904 = daysFromCivil(1904, 1, 1);
    const epoch1900 = daysFromCivil(1899, 12, 30);
    const epochEarly = daysFromCivil(1899, 12, 31);
    const march1900 = daysFromCivil(1900, 3, 1);
    return {
      max: date1904 ? MAX_SERIAL_1904 : MAX_SERIAL_1900,
      daysOf(serial) {
        if (date1904) return serial >= 0 && serial <= MAX_SERIAL_1904 ? serial + epoch1904 : null;
        if (serial >= 61 && serial <= MAX_SERIAL_1900) return serial + epoch1900;
        if (serial >= 1 && serial <= 59) return serial + epochEarly;
        return serial === 60 ? march1900 - 1 : null;
      },
      serialOf(days) {
        const serial = date1904 ? days - epoch1904 : days >= march1900 ? days - epoch1900 : days - epochEarly;
        return Number.isSafeInteger(serial) && serial >= (date1904 ? 0 : 1) && serial <= (date1904 ? MAX_SERIAL_1904 : MAX_SERIAL_1900) ? serial : null;
      },
    };
  }

  // The day `steps` weekdays (Monday to Friday) from `days`; a weekend start counts from the Friday before (forward) or
  // the Monday after (backward), so one weekday on from a Saturday is the Monday.
  function addWeekdays(days, steps) {
    const dow = (((days + 4) % DAYS_PER_WEEK) + DAYS_PER_WEEK) % DAYS_PER_WEEK; // 0 = Sunday
    let base = days;
    if (dow === 6) base += steps >= 0 ? -1 : 2;
    else if (dow === 0) base += steps >= 0 ? -2 : 1;
    const idx = (((base + 3) % DAYS_PER_WEEK) + DAYS_PER_WEEK) % DAYS_PER_WEEK; // 0 = Monday
    const moved = idx + steps;
    const weeks = Math.floor(moved / WEEKDAYS_PER_WEEK);
    return base - idx + weeks * DAYS_PER_WEEK + (moved - weeks * WEEKDAYS_PER_WEEK);
  }

  function addMonths(days, months) {
    const { year, month, day } = civilFromDays(days);
    const total = year * MONTHS_PER_YEAR + (month - 1) + months;
    const y = Math.floor(total / MONTHS_PER_YEAR);
    const m = total - y * MONTHS_PER_YEAR + 1;
    return daysFromCivil(y, m, Math.min(day, monthLength(y, m)));
  }

  // The serial `k` steps of `unit` on from `serial`, the time of day kept; null outside the dates the file can hold.
  function dateAt(calendar, serial, unit, step, k) {
    const whole = Math.floor(serial);
    const days = calendar.daysOf(whole);
    if (days === null) return null;
    const by = step * k;
    const moved =
      unit === "day" ? days + by : unit === "weekday" ? addWeekdays(days, by) : addMonths(days, unit === "year" ? by * MONTHS_PER_YEAR : by);
    const next = Number.isSafeInteger(moved) ? calendar.serialOf(moved) : null;
    return next === null ? null : next + (serial - whole);
  }

  // The text of a stop value for a date series: a serial number or `YYYY-MM-DD` (`/` and `.` too).
  function parseStopDate(text, calendar) {
    const plain = parseNumber(text);
    if (plain !== null) return plain;
    const m = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})$/.exec(String(text ?? "").trim());
    if (!m) return null;
    const [year, month, day] = [Number(m[1]), Number(m[2]), Number(m[3])];
    if (month < 1 || month > MONTHS_PER_YEAR || day < 1 || day > monthLength(year, month)) return null;
    return calendar.serialOf(daysFromCivil(year, month, day));
  }

  // ---- the value of the k-th step ---------------------------------------------------------------------------------------
  const clean = (v) => (Number.isFinite(v) ? Number(v.toPrecision(DIGITS)) : null);

  // Least squares line on the index (`growth` false) or on the logarithm (true) of `ys`, as a function of the index.
  function trendFit(ys, growth) {
    const n = ys.length;
    const logs = growth ? ys.map(Math.log) : ys;
    if (growth && logs.some((v) => !Number.isFinite(v))) return null;
    const center = (n - 1) / 2;
    let mean = 0;
    for (let i = 0; i < n; i += 1) mean += logs[i];
    mean /= n;
    let sxy = 0;
    let sxx = 0;
    for (let i = 0; i < n; i += 1) {
      sxy += (i - center) * (logs[i] - mean);
      sxx += (i - center) * (i - center);
    }
    const slope = sxx === 0 ? 0 : sxy / sxx;
    return (x) => (growth ? Math.exp(mean + slope * (x - center)) : mean + slope * (x - center));
  }

  // `valueAt(k)` for k = 1, 2, ... of one line; `null` when the value is no number or no date the sheet can hold.
  function sequenceOf(spec, start, ys) {
    const { type, unit, step, trend, calendar } = spec;
    if (trend) {
      const fit = trendFit(ys, type === "growth");
      return fit && ((k) => clean(fit(ys.length - 1 + k)));
    }    if (type === "date") return (k) => dateAt(calendar, start, unit, step, k);
    if (type === "growth") return (k) => clean(start * step ** k);
    return (k) => clean(start + step * k);
  }

  // The values of a line, `count` at most, up to the stop value (a value that passes it is left out); `{ error }` when a value
  // overflows. The series runs up or down by the first two values `before` and `valueAt(1)` or, for a trend, `valueAt(1)` and
  // `valueAt(2)`; a growth with a negative ratio swings across zero and is judged by its size.
  function valuesOf(valueAt, before, count, stop, swings) {
    const a = before === null ? valueAt(1) : before;
    const b = before === null ? valueAt(2) : valueAt(1);
    if (a === null || b === null) return { error: "overflow" };
    const passed = swings ? (v) => Math.abs(v) > Math.abs(stop) : b > a ? (v) => v > stop : b < a ? (v) => v < stop : () => false;
    const out = [];
    for (let k = 1; k <= count; k += 1) {
      const v = valueAt(k);
      if (v === null) return { error: "overflow" };
      if (stop !== null && passed(v)) break;
      out.push(v);
    }
    return { values: out };
  }

  const numberOf = (entry) => (entry && !entry.formula && entry.t !== "s" ? parseNumber(entry.value) : null);
  const filled = (entry) => Boolean(entry && (entry.value || entry.formula));

  // One line of the series: its cells in order (`at(i)`), `length` of them inside the selection.
  function planLine(spec, at, length) {
    const { type, trend, stop, step, cellAt } = spec;
    const entryAt = (i) => cellAt(at(i).row, at(i).col);
    const single = length === 1;
    const startEntry = entryAt(0);
    const start = numberOf(startEntry);
    if (start === null) return { error: "nonNumeric" };
    // A trend is fitted to the numbers that open the line; the cells after them are filled.
    const trended = trend && !single && (type === "linear" || type === "growth");
    const ys = [start];
    if (trended) {
      for (let v; ys.length < length && (v = numberOf(entryAt(ys.length))) !== null; ) ys.push(v);
      if (ys.length >= length) return { values: [], first: length };
    }
    const valueAt = sequenceOf({ ...spec, trend: trended }, start, ys);
    if (!valueAt) return { error: "trend" };
    if (single && stop === null) return { error: "needStop" };
    if (single && type !== "date" && step === 0) return { error: "step" };
    const count = single ? MAX_FILL_STEPS + 1 : length - ys.length;
    const swings = type === "growth" && step < 0 && !trended;
    const found = valuesOf(valueAt, trended ? null : start, count, stop, swings);
    if (found.error) return found;
    if (single && found.values.length > MAX_FILL_STEPS) return { error: "limit" };
    return { values: found.values, first: ys.length, from: startEntry };
  }

  function rectOf(range, vertical, line, from, to) {
    return vertical
      ? { r1: range.r1 + from, c1: range.c1 + line, r2: range.r1 + to, c2: range.c1 + line }
      : { r1: range.r1 + line, c1: range.c1 + from, r2: range.r1 + line, c2: range.c1 + to };
  }

  // The auto fill type: the leading cells of a line are the pattern the drag handle would continue.
  function planAutoLine(spec, line, length) {
    const { range, vertical, cellAt } = spec;
    let lead = 0;
    while (lead < length) {
      const at = vertical ? cellAt(range.r1 + lead, range.c1 + line) : cellAt(range.r1 + line, range.c1 + lead);
      if (!filled(at)) break;
      lead += 1;
    }
    if (lead === 0 || lead >= length) return { edits: [], lead };
    const plan = core.planFill({
      source: rectOf(range, vertical, line, 0, lead - 1),
      direction: vertical ? "down" : "right",
      count: length - lead,
      mode: "auto",
      cellAt,
      shiftFormula: spec.shiftFormula,
      refOf: spec.refOf,
      tableFor: spec.tableFor,
    });
    return { ...plan, lead };
  }

  function validate(o) {
    if (!TYPES.includes(o.type) || !["rows", "cols"].includes(o.axis) || !(o.type !== "date" || UNITS.includes(o.unit))) return "option";
    if (!Number.isFinite(o.step) || (o.stop !== null && !Number.isFinite(o.stop))) return "option";
    if (o.type === "date" && !Number.isInteger(o.step)) return "step";
    return null;
  }

  // Plans the series over `range` (1-based, inclusive). `axis` is `cols` (each column runs down) or `rows` (each row runs right).
  // `step` and `stop` are numbers (`stop` null for none); `trend` is the best fit of the linear and growth types. A line of one
  // cell goes on past the selection up to the stop value. Answers `{ edits, extent }`, `{ refused }` or `{ edits: [] }`.
  function planSeries(opts) {
    const o = { step: 1, stop: null, trend: false, date1904: false, ...opts };
    const bad = validate(o);
    if (bad) return { refused: bad };
    const { range, axis, rowHidden, refOf, cellAt, maxRow, maxCol } = o;
    const vertical = axis === "cols";
    const lines = vertical ? range.c2 - range.c1 + 1 : range.r2 - range.r1 + 1;
    const length = vertical ? range.r2 - range.r1 + 1 : range.c2 - range.c1 + 1;
    if (length > MAX_FILL_STEPS + 1 || lines * length > MAX_FILL_CELLS) return { refused: "limit" };
    const spec = { ...o, vertical, calendar: calendarOf(o.date1904) };
    const plainStyle = host.__EASYOFFICE_SHEET_PASTE_CORE__.plainStyle;
    const edits = [];
    let extent = { ...range };
    for (let line = 0; line < lines; line += 1) {
      const at = (i) => (vertical ? { row: range.r1 + i, col: range.c1 + line } : { row: range.r1 + line, col: range.c1 + i });
      if (o.type === "auto") {
        const auto = planAutoLine(spec, line, length);
        if (auto.refused) return { refused: auto.refused };
        // The edits come in the order of the cells after the pattern.
        auto.edits.forEach((edit, k) => {
          if (!(vertical && rowHidden?.(range.r1 + auto.lead + k))) edits.push(edit);
        });
        continue;
      }
      const plan = planLine(spec, at, length);
      if (plan.error) return { refused: plan.error };
      const last = plan.values.length;
      if (last > 0 && (vertical ? range.r1 + plan.first - 1 + last > maxRow : range.c1 + plan.first - 1 + last > maxCol)) return { refused: "limit" };
      for (let k = 0; k < last; k += 1) {
        const { row, col } = at(plan.first + k);
        if (vertical && rowHidden?.(row)) continue;
        edits.push({ ref: refOf(row, col), value: String(plan.values[k]), formula: "", style: plainStyle(plan.from?.style), link: null, ph: null });
        extent = { r1: Math.min(extent.r1, row), c1: Math.min(extent.c1, col), r2: Math.max(extent.r2, row), c2: Math.max(extent.c2, col) };
      }
    }
    if (edits.length > MAX_FILL_CELLS) return { refused: "limit" };
    return { edits, extent };
  }

  host.__EASYOFFICE_SHEET_FILL_SERIES__ = { TYPES, UNITS, parseNumber, parseStopDate, calendarOf, planSeries };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
