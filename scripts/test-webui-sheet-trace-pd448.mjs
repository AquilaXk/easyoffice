import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { makeFixtureFile, pickFile } from "./test-support/fixture-files.mjs";
import { switchModule } from "./test-support/modules.mjs";

// 참조되는 셀 추적, 참조하는 셀 추적, 연결선 제거 and 선택 영역 확대/축소 (PD-448).

async function open(model) {
  const h = await createWorkspaceHarness();
  switchModule(h.document, "SHEET");
  await flushAsyncTurns(6);
  if (model) {
    await pickFile(h.document, makeFixtureFile("추적.xlsx", model));
    await flushAsyncTurns(10);
  }
  return h;
}

const MODEL = {
  sheets: [
    {
      name: "Sheet1",
      cells: [
        { ref: "A1", raw: "1" },
        { ref: "A2", raw: "2" },
        { ref: "B1", raw: "=A1+A2" },
        { ref: "C1", raw: "=B1*2" },
        { ref: "D1", raw: "=SUM(A1:A2)+C1" },
        { ref: "E1", raw: "=Other!A1+A1" },
      ],
    },
  ],
};

const T = (h) => h.host.__EASYOFFICE_SHEET_TRACE__;
const cell = (h, ref) => h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const act = (h, name) => h.document.querySelector(`.md-item[data-sheet-act="${name}"]`);
const lines = (h) => h.document.querySelectorAll("#sheet-trace-layer .sheet-trace-line").length;

function mapOf(entries) {
  return Object.fromEntries(Object.entries(entries).map(([ref, v]) => [ref, v.startsWith("=") ? { value: "", formula: v } : { value: v, formula: "" }]));
}

const run = (h, map, at, direction, levels) =>
  T(h).trace({ map, sheetName: "Sheet1", at, direction, levels, extent: { rows: 20, cols: 8 }, parseRef: h.host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef });

test("the references of a formula are the boxes of this sheet; other sheets, names and strings give none", async () => {
  const h = await open();
  const boxes = (f) => T(h).boxesOf(f, "Sheet1", { rows: 20, cols: 8 });
  assert.deepEqual(boxes("=A1+$B$2"), [{ r1: 1, c1: 1, r2: 1, c2: 1 }, { r1: 2, c1: 2, r2: 2, c2: 2 }]);
  assert.deepEqual(boxes("=SUM(B3:A1)"), [{ r1: 1, c1: 1, r2: 3, c2: 2 }]);
  assert.deepEqual(boxes("=Sheet1!C3+sheet1!C4"), [{ r1: 3, c1: 3, r2: 3, c2: 3 }, { r1: 4, c1: 3, r2: 4, c2: 3 }]);
  assert.deepEqual(boxes("='Sheet1'!C3"), [{ r1: 3, c1: 3, r2: 3, c2: 3 }]);
  assert.deepEqual(boxes('=Other!A1+"A2"+total'), [], "another sheet, a string and a name");
  assert.deepEqual(boxes("=SUM(B:C)"), [{ r1: 1, c1: 2, r2: 20, c2: 3 }], "a column reference is cut to the used rows");
  assert.deepEqual(boxes("=SUM(2:3)"), [{ r1: 2, c1: 1, r2: 3, c2: 8 }], "a row reference is cut to the used columns");
});

test("precedents follow one step per level and dependents point at the formulas that read the cell", async () => {
  const h = await open();
  const map = mapOf({ A1: "1", A2: "2", B1: "=A1+A2", C1: "=B1*2", D1: "=SUM(A1:A2)+C1" });
  const first = run(h, map, { row: 1, col: 4 }, "precedents", 1).arrows;
  assert.deepEqual(first.map((a) => a.from), [{ r1: 1, c1: 1, r2: 2, c2: 1 }, { r1: 1, c1: 3, r2: 1, c2: 3 }]);
  assert.ok(first.every((a) => a.to.row === 1 && a.to.col === 4));
  const second = run(h, map, { row: 1, col: 4 }, "precedents", 2).arrows;
  assert.equal(second.length, 3, "C1 reads B1 as well");
  const third = run(h, map, { row: 1, col: 4 }, "precedents", 3).arrows;
  assert.equal(third.length, 5, "B1 reads A1 and A2");
  const deps = run(h, map, { row: 1, col: 1 }, "dependents", 1).arrows;
  assert.deepEqual(deps.map((a) => [a.to.row, a.to.col]), [[1, 2], [1, 4]], "A1 is read by B1 and by the sum in D1");
  assert.equal(run(h, map, { row: 1, col: 1 }, "dependents", 9).arrows.length, 4, "the chain goes on through C1 to D1");
  assert.deepEqual(run(h, map, { row: 5, col: 5 }, "precedents", 1).arrows, [], "a cell without a formula reads nothing");
});

test("a cycle is followed once and a trace over the arrow limit is refused as a whole", async () => {
  const h = await open();
  const cycle = mapOf({ A1: "=B1", B1: "=A1" });
  assert.equal(run(h, cycle, { row: 1, col: 1 }, "precedents", 50).arrows.length, 2);
  const wide = mapOf({ A1: "=" + Array.from({ length: T(h).MAX_ARROWS + 1 }, (_, i) => "B" + (i + 1)).join("+") });
  assert.equal(run(h, wide, { row: 1, col: 1 }, "precedents", 1).refused, "arrows");
  const exact = mapOf({ A1: "=" + Array.from({ length: T(h).MAX_ARROWS }, (_, i) => "B" + (i + 1)).join("+") });
  assert.equal(run(h, exact, { row: 1, col: 1 }, "precedents", 1).arrows.length, T(h).MAX_ARROWS);
});

test("a sheet with more formulas than the scan allows is not scanned", async () => {
  const h = await open();
  const many = {};
  for (let i = 1; i <= T(h).MAX_SCANNED_FORMULAS + 1; i += 1) many["A" + i] = { value: "", formula: "=B1" };
  assert.equal(run(h, many, { row: 1, col: 2 }, "dependents", 1).refused, "scan");
  const full = {};
  for (let i = 1; i <= T(h).MAX_SCANNED_FORMULAS; i += 1) full["A" + i] = { value: "", formula: "=B1" };
  assert.equal(run(h, full, { row: 1, col: 3 }, "dependents", 1).arrows.length, 0);
});

test("a formula with more references than the scan allows refuses a dependents trace", async () => {
  const h = await open();
  const heavy = {};
  for (let i = 1; i <= 100; i += 1) heavy["A" + i] = { value: "", formula: "=" + Array.from({ length: 4001 }, (_, j) => "B" + (j + 1)).join("+") };
  assert.equal(run(h, heavy, { row: 1, col: 3 }, "dependents", 1).refused, "scan");
});

test("the menu items draw the arrows over the cells, each click adds a step, and 연결선 제거 clears them", async () => {
  const h = await open(MODEL);
  cell(h, "D1").focus();
  await flushAsyncTurns(2);
  assert.equal(h.document.getElementById("sheet-trace-layer").hidden, true);
  h.userClick(act(h, "trace-precedents"));
  await flushAsyncTurns(4);
  assert.equal(h.document.getElementById("sheet-trace-layer").hidden, false);
  assert.equal(lines(h), 2);
  assert.equal(h.document.querySelectorAll("#sheet-trace-layer .sheet-trace-range").length, 1, "the range A1:A2 is outlined");
  h.userClick(act(h, "trace-precedents"));
  await flushAsyncTurns(4);
  assert.equal(lines(h), 3, "the second click follows C1 to B1");
  h.userClick(act(h, "trace-clear"));
  await flushAsyncTurns(4);
  assert.equal(h.document.getElementById("sheet-trace-layer").hidden, true);
  assert.equal(lines(h), 0);
  cell(h, "A1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "trace-dependents"));
  await flushAsyncTurns(4);
  assert.equal(lines(h), 3, "A1 is read by B1, D1 and E1");
  cell(h, "A2").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "trace-precedents"));
  await flushAsyncTurns(4);
  assert.match(h.document.getElementById("status-command-feedback").textContent, /참조되는 셀이 없음/);
  assert.equal(lines(h), 3, "a trace that finds nothing leaves the arrows as they were");
});

test("the arrows are not saved: the model and the layout carry nothing of them", async () => {
  const h = await open(MODEL);
  cell(h, "D1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "trace-precedents"));
  await flushAsyncTurns(4);
  assert.ok(!JSON.stringify(h.host.__EASYOFFICE_SHEET_LAYOUT__.getAll()).includes("trace"));
});

test("the zoom that fits a selection is the smaller of the width and height fits, rounded down, within 10 and 400", async () => {
  const h = await open();
  const fit = h.host.__EASYOFFICE_SHEET_ZOOM_SELECTION_FIT__;
  const base = { headW: 40, headH: 24, viewW: 1000, viewH: 600, min: 10, max: 400 };
  assert.equal(fit({ ...base, selW: 460, selH: 576 }), 100, "1000 / 500 = 200 wide, 600 / 600 = 100 tall");
  assert.equal(fit({ ...base, selW: 1960, selH: 100 }), 50, "a wide selection is limited by its width");
  assert.equal(fit({ ...base, selW: 72, selH: 24 }), 400, "one cell is the most the window zooms");
  assert.equal(fit({ ...base, selW: 1e9, selH: 1e9 }), 10, "the whole sheet is the least");
  assert.equal(fit({ ...base, selW: 330, selH: 100 }), 270, "rounded down");
  assert.equal(fit({ ...base, selW: 100, selH: 100, viewW: 0 }), null, "a window without room gives no zoom");
});
