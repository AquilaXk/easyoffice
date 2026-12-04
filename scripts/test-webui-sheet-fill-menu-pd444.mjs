import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { makeFixtureFile, pickFile } from "./test-support/fixture-files.mjs";
import { switchModule, studioItem } from "./test-support/modules.mjs";

// 편집 > 채우기 of the sheet window (PD-444): 아래쪽, 오른쪽, 위쪽, 왼쪽 and the 계열 dialog, through the menu and Ctrl+D / Ctrl+R: what is
// written, one undo step, merged cells, hidden rows, formulas, and the refusals.

const SHEET = "채우기";
const cell = (d, ref) => d.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const text = (d, refs) => refs.map((ref) => cell(d, ref)?.textContent);
const feedback = (d) => d.getElementById("status-command-feedback").textContent;
const key = (el, k, extra = {}) => el.dispatchEvent({ type: "keydown", key: k, target: el, ...extra });

const MODEL = {
  sheets: [
    {
      name: SHEET,
      cells: [
        { ref: "A1", raw: "가", style: { bold: true } },
        { ref: "A4", raw: "나" },
        { ref: "B1", raw: "=D1*2" },
        { ref: "D1", raw: "5" },
        { ref: "D2", raw: "6" },
        { ref: "D3", raw: "7" },
        { ref: "D4", raw: "8" },
        { ref: "C4", raw: "끝" },
        { ref: "E1", raw: "x" },
        { ref: "H1", raw: "y" },
        { ref: "J1", raw: "1" },
        { ref: "L1", raw: "45296" },
        { ref: "N1", raw: "1" },
        { ref: "N2", raw: "3" },
        { ref: "P1", raw: "항목1" },
        { ref: "R1", raw: "2" },
        { ref: "R2", raw: "4" },
        { ref: "T1", raw: "abc" },
      ],
    },
  ],
};

async function open() {
  const h = await createWorkspaceHarness();
  switchModule(h.document, "SHEET");
  await flushAsyncTurns();
  await pickFile(h.document, makeFixtureFile("채우기.xlsx", MODEL));
  await flushAsyncTurns(12);
  return h;
}

// The selection a user makes: a click on `from`, then Shift and the arrows.
async function select(d, from, moves) {
  const start = cell(d, from);
  start.dispatchEvent({ type: "mousedown", target: start, button: 0, bubbles: true });
  start.dispatchEvent({ type: "mouseup", target: start, bubbles: true });
  for (const [k, n] of moves) for (let i = 0; i < n; i += 1) key(d.activeElement, k, { shiftKey: true });
  await flushAsyncTurns(2);
}

const item = (d, act) => d.querySelector(`.md-item[data-sheet-act="${act}"]`);
async function act(h, name) {
  h.userClick(item(h.document, name));
  await flushAsyncTurns(25);
}
async function undo(h) {
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(15);
}

test("the 채우기 menu lists 아래쪽, 오른쪽, 위쪽, 왼쪽 and 계열 with the shortcuts of the first two", async () => {
  const { document } = await open();
  const labels = ["fill-down", "fill-right", "fill-up", "fill-left", "fill-series"].map((name) => item(document, name).querySelector(".md-label").textContent);
  assert.deepEqual(labels, ["아래쪽", "오른쪽", "위쪽", "왼쪽", "계열…"]);
  assert.equal(item(document, "fill-down").querySelector(".md-shortcut").textContent, "Ctrl+D");
  assert.equal(item(document, "fill-right").querySelector(".md-shortcut").textContent, "Ctrl+R");
  assert.equal(item(document, "fill-down").closest(".md-sub").querySelector(":scope > .md-label").textContent, "채우기");
});

test("아래쪽 copies the first row over the rest, with its format and moved formula references, in one undo step", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "A1", [["ArrowDown", 3]]);
  await act(h, "fill-down");
  assert.deepEqual(text(document, ["A1", "A2", "A3", "A4"]), ["가", "가", "가", "가"], "the cell the selection ends on is overwritten too");
  assert.equal(cell(document, "A3").style.fontWeight, "600", "the format travels");
  await undo(h);
  assert.deepEqual(text(document, ["A1", "A2", "A3", "A4"]), ["가", "", "", "나"], "one undo step");
  await select(document, "B1", [["ArrowDown", 3]]);
  await act(h, "fill-down");
  assert.equal(cell(document, "B3").dataset.formula, "=D3*2");
  assert.equal(cell(document, "B4").textContent, "16", "recalculated: D4 is 8");
});

test("위쪽 copies the last row up, 오른쪽 the first column and 왼쪽 the last column", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "C1", [["ArrowDown", 3]]);
  await act(h, "fill-up");
  assert.deepEqual(text(document, ["C1", "C2", "C3", "C4"]), ["끝", "끝", "끝", "끝"]);
  await select(document, "E1", [["ArrowRight", 3]]);
  await act(h, "fill-right");
  assert.deepEqual(text(document, ["E1", "F1", "G1", "H1"]), ["x", "x", "x", "x"]);
  await undo(h);
  assert.deepEqual(text(document, ["E1", "F1", "G1", "H1"]), ["x", "", "", "y"]);
  await select(document, "E1", [["ArrowRight", 3]]);
  await act(h, "fill-left");
  assert.deepEqual(text(document, ["E1", "F1", "G1", "H1"]), ["y", "y", "y", "y"]);
});

test("one selected cell takes the cell above, below, left or right of it", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "A5", []);
  await act(h, "fill-down");
  assert.equal(text(document, ["A5"])[0], "나", "the cell above");
  await select(document, "A3", []);
  await act(h, "fill-up");
  assert.equal(text(document, ["A3"])[0], "나", "the cell below");
  await select(document, "F1", []);
  await act(h, "fill-right");
  assert.equal(text(document, ["F1"])[0], "x", "the cell on the left");
  await select(document, "G1", []);
  await act(h, "fill-left");
  assert.equal(text(document, ["G1"])[0], "y", "the cell on the right");
  await select(document, "A1", []);
  await act(h, "fill-up");
  await select(document, "A1", []);
  await act(h, "fill-up");
  assert.equal(text(document, ["A1"])[0], "", "an empty cell below is copied too, as the spreadsheet program does");
});

test("Ctrl+D and Ctrl+R run the first two items, also by the Korean IME key", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "A1", [["ArrowDown", 2]]);
  key(document.activeElement, "ㅇ", { code: "KeyD", ctrlKey: true });
  await flushAsyncTurns(14);
  assert.deepEqual(text(document, ["A1", "A2", "A3"]), ["가", "가", "가"]);
  await select(document, "E1", [["ArrowRight", 2]]);
  key(document.activeElement, "ㄱ", { code: "KeyR", metaKey: true });
  await flushAsyncTurns(14);
  assert.deepEqual(text(document, ["E1", "F1", "G1"]), ["x", "x", "x"], "Cmd works as Ctrl");
});

test("rows a filter or the user hid are left as they are, and merged cells refuse the fill whole", async () => {
  const h = await open();
  const { document, host } = h;
  const layout = host.__EASYOFFICE_SHEET_LAYOUT__;
  layout.setHidden(SHEET, "row", 2, 3, true);
  await select(document, "A1", [["ArrowDown", 3]]);
  await act(h, "fill-down");
  assert.equal(text(document, ["A4"])[0], "가", "the visible row is filled");
  await select(document, "A1", [["ArrowDown", 3]]);
  await act(h, "row-unhide");
  assert.equal(layout.rowHidden(SHEET, 2), false);
  assert.deepEqual(text(document, ["A2", "A3"]), ["", ""], "nothing was written under the hidden rows");
  layout.addMerge(SHEET, 2, 1, 3, 1);
  await select(document, "A1", [["ArrowDown", 3]]);
  await act(h, "fill-down");
  assert.equal(feedback(document), "병합된 셀에는 채울 수 없습니다.");
  assert.equal(text(document, ["A2"])[0], "");
});

test("a fill over the step bound is refused and writes nothing", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "A1", []);
  const col = document.querySelector('#pane-sheet th[data-col="A"]');
  col.dispatchEvent({ type: "mousedown", target: col, button: 0, bubbles: true });
  await act(h, "fill-down");
  assert.equal(feedback(document), "채우기 범위 초과", "a whole column is a million rows");
  assert.deepEqual(text(document, ["A1", "A4"]), ["가", "나"]);
});

// ---- the 계열 dialog -------------------------------------------------------------------------------
const field = (d, id) => d.getElementById(id);
function choose(d, group, id, ids) {
  for (const other of ids) field(d, `sheet-series-${group}-${other}`).checked = other === id;
  const radio = field(d, `sheet-series-${group}-${id}`);
  radio.dispatchEvent({ type: "change", target: radio, bubbles: true });
}
const TYPES = ["linear", "growth", "date", "auto"];
const UNITS = ["day", "weekday", "month", "year"];
const status = (d) => field(d, "sheet-series-status").textContent;

async function setSeries(h, { type = "linear", unit = "day", step = "1", stop = "", trend = false, axis } = {}) {
  const { document } = h;
  choose(document, "type", type, TYPES);
  if (type === "date") choose(document, "unit", unit, UNITS);
  field(document, "sheet-series-step").value = step;
  field(document, "sheet-series-stop").value = stop;
  field(document, "sheet-series-trend").checked = trend;
  if (axis) for (const id of ["rows", "cols"]) field(document, `sheet-series-axis-${id}`).checked = id === axis;
}
const ok = async (h) => {
  h.userClick(field(h.document, "btn-sheet-series-ok"));
  await flushAsyncTurns(25);
};

test("계열… opens the dialog with the direction of the selection and the date units off until the date type is picked", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "J1", [["ArrowDown", 4]]);
  await act(h, "fill-series");
  assert.equal(field(document, "sheet-series-dialog").open, true);
  assert.equal(field(document, "sheet-series-dialog-title").textContent, "계열");
  assert.equal(field(document, "sheet-series-axis-cols").checked, true);
  assert.equal(field(document, "sheet-series-type-linear").checked, true);
  assert.equal(field(document, "sheet-series-unit-month").disabled, true);
  assert.equal(field(document, "sheet-series-trend").disabled, false);
  assert.equal(field(document, "sheet-series-step").value, "1");
  choose(document, "type", "date", TYPES);
  assert.equal(field(document, "sheet-series-unit-month").disabled, false);
  assert.equal(field(document, "sheet-series-trend").disabled, true);
  choose(document, "type", "auto", TYPES);
  assert.equal(field(document, "sheet-series-unit-month").disabled, true);
  assert.equal(field(document, "sheet-series-trend").disabled, true);
  field(document, "sheet-series-dialog").close();
  await select(document, "J1", [["ArrowRight", 2]]);
  await act(h, "fill-series");
  assert.equal(field(document, "sheet-series-axis-rows").checked, true, "one row of cells is a series along the row");
  assert.equal(field(document, "sheet-series-type-linear").checked, true, "the dialog starts again each time");
  field(document, "sheet-series-dialog").close();
});

test("a linear series with a step fills the selection and one undo takes it back", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "J1", [["ArrowDown", 4]]);
  await act(h, "fill-series");
  await setSeries(h, { step: "3" });
  await ok(h);
  assert.equal(field(document, "sheet-series-dialog").open, false);
  assert.deepEqual(text(document, ["J1", "J2", "J3", "J4", "J5", "J6"]), ["1", "4", "7", "10", "13", ""]);
  assert.equal(feedback(document).startsWith("계열 채우기"), true, feedback(document));
  await undo(h);
  assert.deepEqual(text(document, ["J1", "J2", "J5"]), ["1", "", ""]);
});

test("a growth series, a stop value and one cell going past the selection", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "J1", [["ArrowDown", 5]]);
  await act(h, "fill-series");
  await setSeries(h, { type: "growth", step: "2", stop: "20" });
  await ok(h);
  assert.deepEqual(text(document, ["J1", "J2", "J3", "J4", "J5", "J6"]), ["1", "2", "4", "8", "16", ""], "the stop value 20 ends the series, 32 is past it");
  await undo(h);
  await select(document, "J1", []);
  await act(h, "fill-series");
  await setSeries(h, { step: "2", stop: "9" });
  await ok(h);
  assert.deepEqual(text(document, ["J1", "J2", "J3", "J4", "J5", "J6"]), ["1", "3", "5", "7", "9", ""]);
  assert.equal(document.getElementById("active-cell-ref").textContent, "J1");
  assert.equal(document.querySelectorAll("#pane-sheet td.in-range").length > 0, true, "the filled cells are selected with the start");
});

test("a date series by weekday and by month", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "L1", [["ArrowDown", 3]]);
  await act(h, "fill-series");
  await setSeries(h, { type: "date", unit: "weekday", step: "1" });
  await ok(h);
  assert.deepEqual(text(document, ["L1", "L2", "L3", "L4"]), ["45296", "45299", "45300", "45301"], "Friday, then Monday to Wednesday");
  await select(document, "L1", [["ArrowDown", 2]]);
  await act(h, "fill-series");
  await setSeries(h, { type: "date", unit: "month", step: "1", stop: "2024-02-05" });
  await ok(h);
  assert.deepEqual(text(document, ["L2", "L3"]), ["45327", "45300"], "Feb 5 is the stop; Mar 5 is not written and L3 stays");
});

test("the trend fits the numbers that open the selection", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "N1", [["ArrowDown", 4]]);
  await act(h, "fill-series");
  await setSeries(h, { trend: true });
  await ok(h);
  assert.deepEqual(text(document, ["N1", "N2", "N3", "N4", "N5"]), ["1", "3", "5", "7", "9"]);
  await select(document, "R1", [["ArrowDown", 3]]);
  await act(h, "fill-series");
  await setSeries(h, { type: "growth", trend: true });
  await ok(h);
  assert.deepEqual(text(document, ["R1", "R2", "R3", "R4"]), ["2", "4", "8", "16"]);
});

test("the auto fill type continues the pattern the selection opens with", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "P1", [["ArrowDown", 3]]);
  await act(h, "fill-series");
  await setSeries(h, { type: "auto" });
  await ok(h);
  assert.deepEqual(text(document, ["P1", "P2", "P3", "P4"]), ["항목1", "항목2", "항목3", "항목4"]);
});

test("a series that cannot be made says why, keeps the dialog open and writes nothing", async () => {
  const h = await open();
  const { document } = h;
  await select(document, "T1", [["ArrowDown", 2]]);
  await act(h, "fill-series");
  await setSeries(h, {});
  await ok(h);
  assert.equal(field(document, "sheet-series-dialog").open, true);
  assert.equal(status(document), "시작 값이 숫자가 아닙니다");
  await setSeries(h, { step: "abc" });
  await ok(h);
  assert.equal(status(document), "단계 값은 숫자여야 합니다");
  await setSeries(h, { stop: "later" });
  await ok(h);
  assert.equal(status(document), "종료 값이 올바르지 않습니다");
  field(document, "sheet-series-dialog").close();
  await select(document, "J1", []);
  await act(h, "fill-series");
  await setSeries(h, { step: "1" });
  await ok(h);
  assert.equal(status(document), "셀이 하나뿐이면 종료 값이 필요합니다");
  await setSeries(h, { step: "1", stop: "1e12" });
  await ok(h);
  assert.equal(status(document), "채우기 범위 초과", "a stop value too far for the bound");
  await setSeries(h, { type: "growth", step: "1", stop: "5" });
  await ok(h);
  assert.equal(status(document), "채우기 범위 초과", "a ratio of 1 never gets to the stop value");
  assert.deepEqual(text(document, ["J1", "J2"]), ["1", ""]);
  field(document, "sheet-series-dialog").close();
});

test("a series over merged cells is refused with the message of the other fills", async () => {
  const h = await open();
  const { document, host } = h;
  host.__EASYOFFICE_SHEET_LAYOUT__.addMerge(SHEET, 3, 10, 4, 10);
  await select(document, "J1", [["ArrowDown", 4]]);
  await act(h, "fill-series");
  await setSeries(h, { step: "1" });
  await ok(h);
  assert.equal(feedback(document), "병합된 셀에는 채울 수 없습니다.");
  assert.deepEqual(text(document, ["J1", "J2"]), ["1", ""]);
});

test("more than one selected area is refused", async () => {
  const h = await open();
  const { document } = h;
  const range = h.host.__EASYOFFICE_SHEET_MULTI_RANGE__;
  assert.ok(range, "the multi range module is loaded");
  await select(document, "J1", [["ArrowDown", 1]]);
  const c = cell(document, "L1");
  c.dispatchEvent({ type: "mousedown", target: c, button: 0, ctrlKey: true, bubbles: true });
  c.dispatchEvent({ type: "mouseup", target: c, bubbles: true });
  await flushAsyncTurns(2);
  await act(h, "fill-series");
  assert.equal(feedback(document), "여러 영역에는 계열을 쓸 수 없습니다");
  assert.equal(field(document, "sheet-series-dialog").open, false);
});
