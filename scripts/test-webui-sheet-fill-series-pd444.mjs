import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";

// The 계열 dialog's planner (PD-444): linear, growth, date and auto fill series, the step and stop values, the trend fit,
// hidden rows, and the bounds a hostile selection or option meets.

const ui = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));
const env = {};
for (const name of ["sheet-numfmt.js", "sheet-paste-core.js", "sheet-fill-core.js", "sheet-fill-series.js"]) loadUiModule(ui(name), env);
const series = env.__EASYOFFICE_SHEET_FILL_SERIES__;
const core = env.__EASYOFFICE_SHEET_FILL_CORE__;

const refOf = (r, c) => String.fromCodePoint(64 + c) + r;
const cellOf = (value, extra = {}) => ({ value: String(value), formula: "", ...extra });

// `cells` maps "A1" to a value or an entry; `range` is "A1:A5" style 1-based.
function plan(cells, range, opts = {}) {
  const [from, to] = range.split(":");
  const at = (ref) => ({ c: ref.charCodeAt(0) - 64, r: Number(ref.slice(1)) });
  const [a, b] = [at(from), at(to || from)];
  return series.planSeries({
    range: { r1: a.r, c1: a.c, r2: b.r, c2: b.c },
    axis: "cols",
    type: "linear",
    cellAt: (r, c) => {
      const cell = cells[refOf(r, c)];
      return cell === undefined ? undefined : typeof cell === "object" ? cell : cellOf(cell);
    },
    refOf,
    shiftFormula: (f, dr, dc) => f + "@" + dr + "," + dc,
    maxRow: 1048576,
    maxCol: 16384,
    ...opts,
  });
}

const values = (result) => result.edits.map((e) => e.value);
const refs = (result) => result.edits.map((e) => e.ref);

test("a linear series adds the step to the start cell and overwrites the cells it passes", () => {
  const down = plan({ A1: 1, A2: 9 }, "A1:A5", { step: 2 });
  assert.deepEqual(refs(down), ["A2", "A3", "A4", "A5"]);
  assert.deepEqual(values(down), ["3", "5", "7", "9"]);
  const right = plan({ A1: 10 }, "A1:E1", { axis: "rows", step: -3 });
  assert.deepEqual(refs(right), ["B1", "C1", "D1", "E1"]);
  assert.deepEqual(values(right), ["7", "4", "1", "-2"]);
  assert.deepEqual(values(plan({ A1: 0.1 }, "A1:A4", { step: 0.1 })), ["0.2", "0.3", "0.4"], "no float noise");
  assert.deepEqual(values(plan({ A1: 5 }, "A1:A3", { step: 0 })), ["5", "5"]);
  const two = plan({ A1: 1, B1: 100 }, "A1:B3", { step: 1 });
  assert.deepEqual(refs(two), ["A2", "A3", "B2", "B3"], "each column is a series of its own");
  assert.deepEqual(values(two), ["2", "3", "101", "102"]);
  assert.deepEqual(two.extent, { r1: 1, c1: 1, r2: 3, c2: 2 });
});

test("the cells after the start take its format, not its link", () => {
  const style = { numFmt: "yyyy-mm-dd", bold: true };
  const result = plan({ A1: cellOf(1, { style, link: "x" }) }, "A1:A3");
  assert.deepEqual(result.edits[0].style, env.__EASYOFFICE_SHEET_PASTE_CORE__.plainStyle(style));
  assert.equal(result.edits[0].link, null);
});

test("a growth series multiplies by the step", () => {
  assert.deepEqual(values(plan({ A1: 2 }, "A1:A5", { type: "growth", step: 3 })), ["6", "18", "54", "162"]);
  assert.deepEqual(values(plan({ A1: 8 }, "A1:A4", { type: "growth", step: 0.5 })), ["4", "2", "1"]);
  assert.deepEqual(values(plan({ A1: 2 }, "A1:A4", { type: "growth", step: -2 })), ["-4", "8", "-16"]);
});

test("the stop value ends the series and leaves the cells after it alone", () => {
  assert.deepEqual(values(plan({ A1: 1 }, "A1:A10", { step: 1, stop: 4 })), ["2", "3", "4"]);
  assert.deepEqual(values(plan({ A1: 10 }, "A1:A10", { step: -3, stop: 2 })), ["7", "4"]);
  assert.deepEqual(values(plan({ A1: 1 }, "A1:A10", { type: "growth", step: 2, stop: 20 })), ["2", "4", "8", "16"]);
  assert.deepEqual(values(plan({ A1: 100 }, "A1:A10", { type: "growth", step: -2, stop: 500 })), ["-200", "400"], "a swinging growth is judged by its size");
  assert.deepEqual(plan({ A1: 5 }, "A1:A10", { step: 1, stop: 2 }).edits, [], "a stop behind the start fills nothing");
});

test("one cell goes on past the selection up to the stop value", () => {
  const result = plan({ A1: 1 }, "A1", { step: 2, stop: 9 });
  assert.deepEqual(refs(result), ["A2", "A3", "A4", "A5"]);
  assert.deepEqual(values(result), ["3", "5", "7", "9"]);
  assert.deepEqual(result.extent, { r1: 1, c1: 1, r2: 5, c2: 1 });
  const row = plan({ B2: 1 }, "B2", { axis: "rows", type: "growth", step: 10, stop: 1000 });
  assert.deepEqual(refs(row), ["C2", "D2", "E2"]);
  assert.deepEqual(plan({ A1: 1 }, "A1", { step: 1 }).refused, "needStop");
  assert.deepEqual(plan({ A1: 1 }, "A1", { step: 0, stop: 5 }).refused, "step");
});

test("a series that never reaches its stop value is refused, not looped", () => {
  assert.equal(plan({ A1: 1 }, "A1", { step: 1, stop: 1e12 }).refused, "limit");
  assert.equal(plan({ A1: 1 }, "A1", { type: "growth", step: 1, stop: 5 }).refused, "limit");
  assert.deepEqual(plan({ A1: 1 }, "A1", { type: "growth", step: 0.5, stop: 5 }).edits, [], "a series that falls away from its stop is empty");
  assert.equal(plan({ A1: 45292 }, "A1", { type: "date", unit: "day", step: 1, stop: 1e12 }).refused, "limit");
  assert.equal(plan({ A1: 2958000 }, "A1", { type: "date", unit: "day", step: 1, stop: 1e12 }).refused, "overflow", "the calendar ends first");
  const exact = plan({ A1: 0 }, "A1", { step: 1, stop: 100000 });
  assert.equal(exact.edits.length, 100000, "the bound itself is allowed");
  assert.equal(plan({ A1: 0 }, "A1", { step: 1, stop: 100001 }).refused, "limit");
  assert.equal(plan({ A1: 1 }, "A1", { type: "growth", step: 10, stop: 1e300 }).edits.length, 300, "a fast growth ends by the stop");
  assert.equal(plan({ A1: 1 }, "A1:A5", { type: "growth", step: 1e200 }).refused, "overflow", "a value that overflows is refused whole");
});

test("one cell stops at the end of the sheet", () => {
  assert.equal(plan({ A5: 1 }, "A5", { step: 1, stop: 100, maxRow: 20 }).refused, "limit");
  assert.equal(plan({ A5: 1 }, "A5", { step: 1, stop: 15, maxRow: 20 }).edits.length, 14);
  assert.equal(plan({ J1: 1 }, "J1", { axis: "rows", step: 1, stop: 5, maxCol: 10 }).refused, "limit", "column J is the last of ten");
});

test("the trend fits a line or an exponential curve through the numbers that open the selection", () => {
  assert.deepEqual(values(plan({ A1: 1, A2: 3 }, "A1:A6", { trend: true })), ["5", "7", "9", "11"]);
  assert.deepEqual(values(plan({ A1: 1, A2: 2, A3: 4, A4: 5 }, "A1:A6", { trend: true })), ["6.5", "7.9"], "the least squares line");
  assert.deepEqual(values(plan({ A1: 2, A2: 4 }, "A1:A5", { type: "growth", trend: true })), ["8", "16", "32"]);
  assert.deepEqual(values(plan({ A1: 5 }, "A1:A3", { trend: true, step: 9 })), ["5", "5"], "the step of the dialog is not read");
  assert.deepEqual(values(plan({ A1: 1, A2: 3 }, "A1:A8", { trend: true, stop: 8 })), ["5", "7"], "the stop value ends a trend too");
  assert.deepEqual(plan({ A1: 1, A2: 2, A3: 3 }, "A1:A3", { trend: true }).edits, [], "nothing is left to fill");
  assert.equal(plan({ A1: 0, A2: 4 }, "A1:A4", { type: "growth", trend: true }).refused, "trend", "no logarithm of zero");
  assert.equal(plan({ A1: -1, A2: 4 }, "A1:A4", { type: "growth", trend: true }).refused, "trend");
});

// 2024-01-01 is serial 45292, a Monday.
test("a date series steps by days, weekdays, months or years", () => {
  const date = (unit, step, from, range = "A1:A4", extra = {}) => values(plan({ A1: from }, range, { type: "date", unit, step, ...extra })).map(Number);
  assert.deepEqual(date("day", 1, 45292), [45293, 45294, 45295]);
  assert.deepEqual(date("day", 7, 45292), [45299, 45306, 45313]);
  assert.deepEqual(date("day", -1, 45292), [45291, 45290, 45289]);
  // Friday 2024-01-05, then the weekdays after it; a Saturday counts from the Friday before.
  assert.deepEqual(date("weekday", 1, 45296), [45299, 45300, 45301]);
  assert.deepEqual(date("weekday", 1, 45297), [45299, 45300, 45301]);
  assert.deepEqual(date("weekday", 5, 45296), [45303, 45310, 45317]);
  assert.deepEqual(date("weekday", -1, 45299), [45296, 45295, 45294]);
  assert.deepEqual(date("weekday", -1, 45297), [45296, 45295, 45294], "a Saturday going back starts at the Friday");
  // 2024-01-31 and the months after it keep the end of the month; the day is clamped, not carried over.
  assert.deepEqual(date("month", 1, 45322), [45351, 45382, 45412]);
  assert.deepEqual(date("month", 12, 45351, "A1:A3"), [45716, 46081], "Feb 29 clamps to Feb 28 in a common year");
  assert.deepEqual(date("year", 1, 45351, "A1:A3"), [45716, 46081]);
  assert.deepEqual(date("year", 4, 45351, "A1:A3"), [46812, 48273], "and is back in the next leap year");
  assert.deepEqual(date("month", -1, 45292, "A1:A3"), [45261, 45231]);
  assert.deepEqual(date("day", 1, 45292.5, "A1:A3"), [45293.5, 45294.5], "the time of day stays");
});

test("a date series in the 1904 system and at the ends of the calendar", () => {
  const dates = (from, extra) => plan({ A1: from }, "A1:A3", { type: "date", unit: "day", step: 1, ...extra });
  assert.deepEqual(values(dates(0, { date1904: true })), ["1", "2"]);
  assert.equal(dates(2957003, { date1904: true }).refused, "overflow");
  assert.equal(dates(2958465).refused, "overflow", "after 9999-12-31");
  assert.equal(dates(0).refused, "overflow", "serial 0 of the 1900 system is no date");
  assert.deepEqual(values(plan({ A1: 2958463 }, "A1:A3", { type: "date", unit: "day", step: 1 })), ["2958464", "2958465"]);
  assert.equal(plan({ A1: 1 }, "A1:A3", { type: "date", unit: "day", step: -1 }).refused, "overflow", "before 1900-01-01");
  assert.deepEqual(values(plan({ A1: 1 }, "A1:A3", { type: "date", unit: "month", step: 1 })), ["32", "61"]);
  assert.deepEqual(values(plan({ A1: 59 }, "A1:A2", { type: "date", unit: "day", step: 1 })), ["61"], "the leap day 1900 never had is skipped");
});

test("the stop of a date series is a serial number or a written date", () => {
  const calendar = series.calendarOf(false);
  assert.equal(series.parseStopDate("45296", calendar), 45296);
  assert.equal(series.parseStopDate("2024-01-05", calendar), 45296);
  assert.equal(series.parseStopDate("2024/1/5", calendar), 45296);
  assert.equal(series.parseStopDate("2024.01.05", calendar), 45296);
  for (const bad of ["2024-02-30", "2024-13-01", "24-01-05", "1899-12-30", "x", "", "2024-01-05 10:00"]) assert.equal(series.parseStopDate(bad, calendar), null, bad);
  const ends = plan({ A1: 45292 }, "A1", { type: "date", unit: "day", step: 1, stop: 45296 });
  assert.deepEqual(values(ends).map(Number), [45293, 45294, 45295, 45296]);
  assert.equal(plan({ A1: 45292 }, "A1:A4", { type: "date", unit: "day", step: 1.5 }).refused, "step");
});

test("the auto fill type continues the pattern the selection opens with", () => {
  assert.deepEqual(values(plan({ A1: 1, A2: 2 }, "A1:A6", { type: "auto" })), ["3", "4", "5", "6"]);
  assert.deepEqual(values(plan({ A1: "항목1" }, "A1:A3", { type: "auto" })), ["항목2", "항목3"]);
  assert.deepEqual(values(plan({ A1: "월" }, "A1:A3", { type: "auto" })), ["화", "수"]);
  const formula = plan({ A1: cellOf("", { formula: "=B1" }) }, "A1:A3", { type: "auto" });
  assert.deepEqual(formula.edits.map((e) => e.formula), ["=B1@1,0", "=B1@2,0"], "a formula's references move");
  assert.deepEqual(plan({}, "A1:A3", { type: "auto" }).edits, [], "an empty selection has no pattern");
  assert.deepEqual(plan({ A1: 1, A2: 2, A3: 3 }, "A1:A3", { type: "auto" }).edits, []);
  const rows = plan({ A1: 1, B1: 2 }, "A1:D1", { type: "auto", axis: "rows" });
  assert.deepEqual(refs(rows), ["C1", "D1"]);
});

test("rows a filter or the user hides are not written and keep their place in the series", () => {
  const hidden = (r) => r === 3 || r === 4;
  const linear = plan({ A1: 1 }, "A1:A6", { step: 1, rowHidden: hidden });
  assert.deepEqual(refs(linear), ["A2", "A5", "A6"]);
  assert.deepEqual(values(linear), ["2", "5", "6"]);
  const auto = plan({ A1: 1, A2: 2 }, "A1:A6", { type: "auto", rowHidden: hidden });
  assert.deepEqual(refs(auto), ["A5", "A6"]);
  assert.deepEqual(values(auto), ["5", "6"]);
  const side = plan({ A3: 1 }, "A3:D3", { axis: "rows", rowHidden: hidden });
  assert.equal(side.edits.length, 3, "a hidden row filled along its length is the one thing asked for");
});

test("a start that is no number, or a hostile option, is refused", () => {
  assert.equal(plan({ A1: "abc" }, "A1:A3").refused, "nonNumeric");
  assert.equal(plan({}, "A1:A3").refused, "nonNumeric");
  assert.equal(plan({ A1: cellOf("", { formula: "=1" }) }, "A1:A3").refused, "nonNumeric");
  assert.equal(plan({ A1: cellOf("3", { t: "s" }) }, "A1:A3").refused, "nonNumeric", "text that looks like a number");
  for (const bad of [{ type: "x" }, { axis: "diagonal" }, { step: NaN }, { step: Infinity }, { stop: NaN }, { stop: -Infinity }, { type: "date", unit: "century" }, { type: "date" }]) {
    assert.equal(plan({ A1: 1 }, "A1:A3", bad).refused, "option", JSON.stringify(bad));
  }
});

test("a selection over the cell or step bounds is refused before any cell is read", () => {
  let reads = 0;
  const counted = (r, c) => {
    reads += 1;
    return cellOf(1);
  };
  const tall = series.planSeries({ range: { r1: 1, c1: 1, r2: core.MAX_FILL_STEPS + 2, c2: 1 }, axis: "cols", type: "linear", cellAt: counted, refOf, maxRow: 1048576, maxCol: 16384 });
  assert.equal(tall.refused, "limit");
  assert.equal(reads, 0);
  const wide = series.planSeries({ range: { r1: 1, c1: 1, r2: core.MAX_FILL_STEPS, c2: 12 }, axis: "cols", type: "linear", cellAt: counted, refOf, maxRow: 1048576, maxCol: 16384 });
  assert.equal(wide.refused, "limit", "over the cell bound");
  const edge = series.planSeries({ range: { r1: 1, c1: 1, r2: core.MAX_FILL_STEPS + 1, c2: 1 }, axis: "cols", type: "linear", cellAt: () => cellOf(1), refOf, maxRow: 1048576, maxCol: 16384 });
  assert.equal(edge.edits.length, core.MAX_FILL_STEPS, "the step bound itself is allowed");
  assert.equal(series.TYPES.length, 4);
});

test("a hundred thousand cells are planned in well under a second", () => {
  const cells = { A1: 1 };
  const started = performance.now();
  const result = plan(cells, "A1:A100000", { step: 3 });
  const elapsed = performance.now() - started;
  assert.equal(result.edits.length, 99999);
  assert.equal(result.edits[99998].value, String(1 + 3 * 99999));
  assert.ok(elapsed < 1000, `${elapsed} ms`);
});
