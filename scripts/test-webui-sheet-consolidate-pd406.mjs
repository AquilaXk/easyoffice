import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";
import { loadUiModule } from "./test-support/load-ui-module.mjs";

// 데이터 > 통합 (PD-406): the plan of the result (by position, by the first row, the left column or both), the reference
// text, the limits, and the dialog on a sheet whose engine answers the `SUBTOTAL` formulas of the result.

const ui = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));
const env = {};
for (const file of ["sheet-utils.js", "sheet-refs.js", "sheet-names.js", "sheet-consolidate.js"]) loadUiModule(ui(file), env);
const { __EASYOFFICE_SHEET_CONSOLIDATE__: con, __EASYOFFICE_SHEET_NAMES__: names, __EASYOFFICE_SHEET_REFS__: refs } = env;

// Sheets as `{ name: [[row 1], [row 2], ...] }` of texts; "" is an empty cell.
function world(sheets) {
  const at = (sheet, row, col) => sheets[sheet]?.[row - 1]?.[col - 1] ?? "";
  return { read: at, filled: (sheet, row, col) => at(sheet, row, col) !== "" };
}
const box = (sheet, r1, c1, r2, c2) => ({ sheet, r1, c1, r2, c2 });
const refsOf = (cell) => cell.refs.map((r) => r.sheet + "!" + refs.colName(r.col) + r.row + (r.endRow > r.row ? ":" + refs.colName(r.col) + r.endRow : ""));

test("by position the result is as large as the largest range and each cell takes the cells at its place", () => {
  const w = world({ A: [["1", "2"], ["3", "4"]], B: [["10", "20", "30"], ["40", "50", "60"], ["70", "80", "90"]] });
  const made = con.plan([box("A", 1, 1, 2, 2), box("B", 1, 1, 3, 3)], {}, w.read, w.filled);
  assert.deepEqual([made.rows, made.cols], [3, 3]);
  assert.deepEqual(refsOf(made.cells[0][0]), ["A!A1", "B!A1"]);
  assert.deepEqual(refsOf(made.cells[1][1]), ["A!B2", "B!B2"]);
  assert.deepEqual(refsOf(made.cells[2][2]), ["B!C3"], "only the larger range reaches this place");
  assert.deepEqual(refsOf(made.cells[0][2]), ["B!C1"]);
});

test("an empty cell does not feed a result cell, and a result cell with nothing to sum is empty", () => {
  const w = world({ A: [["1", ""], ["", ""]], B: [["", ""], ["", ""]] });
  const made = con.plan([box("A", 1, 1, 2, 2), box("B", 1, 1, 2, 2)], {}, w.read, w.filled);
  assert.deepEqual(refsOf(made.cells[0][0]), ["A!A1"]);
  assert.deepEqual(made.cells[1][1].refs, []);
  assert.equal(con.formulaFor(9, made.cells[1][1].refs, refs.colName), "");
});

test("by the left column the same label meets across the ranges, a label of one range adds a row, and case does not matter", () => {
  const w = world({
    A: [["사과", "1", "2"], ["배", "3", "4"]],
    B: [["BAE", "7", "8"], ["배", "10", "20"], ["귤", "5", "6"]],
  });
  const made = con.plan([box("A", 1, 1, 2, 3), box("B", 1, 1, 3, 3)], { useLeft: true }, w.read, w.filled);
  assert.deepEqual([made.rows, made.cols], [4, 3]);
  assert.deepEqual(made.cells.map((line) => line[0].label), ["사과", "배", "BAE", "귤"], "the order the ranges list them");
  assert.deepEqual(refsOf(made.cells[1][1]), ["A!B2", "B!B2"]);
  assert.deepEqual(refsOf(made.cells[3][2]), ["B!C3"]);
  const mixed = world({ A: [["Pear", "1"]], B: [["pear", "2"]] });
  const joined = con.plan([box("A", 1, 1, 1, 2), box("B", 1, 1, 1, 2)], { useLeft: true }, mixed.read, mixed.filled);
  assert.equal(joined.rows, 1);
  assert.equal(joined.cells[0][0].label, "Pear", "the first spelling stays");
  assert.deepEqual(refsOf(joined.cells[0][1]), ["A!B1", "B!B1"]);
});

test("by the first row the columns meet by label and the rows by position; both options leave the corner out", () => {
  const w = world({
    A: [["", "1월", "2월"], ["a", "1", "2"], ["b", "3", "4"]],
    B: [["", "2월", "3월"], ["a", "10", "20"], ["b", "30", "40"]],
  });
  const top = con.plan([box("A", 1, 2, 3, 3), box("B", 1, 2, 3, 3)], { useTop: true }, w.read, w.filled);
  assert.deepEqual(top.cells[0].map((c) => c.label), ["1월", "2월", "3월"]);
  assert.deepEqual(refsOf(top.cells[1][1]), ["A!C2", "B!B2"]);
  assert.deepEqual([top.rows, top.cols], [3, 3]);
  const both = con.plan([box("A", 1, 1, 3, 3), box("B", 1, 1, 3, 3)], { useTop: true, useLeft: true }, w.read, w.filled);
  assert.equal(both.cells[0][0], null, "the corner");
  assert.deepEqual(both.cells[0].slice(1).map((c) => c.label), ["1월", "2월", "3월"]);
  assert.deepEqual(both.cells.slice(1).map((line) => line[0].label), ["a", "b"]);
  assert.deepEqual(refsOf(both.cells[2][2]), ["A!C3", "B!B3"]);
  assert.deepEqual(refsOf(both.cells[1][3]), ["B!C2"]);
});

test("a label that repeats in a range sums all of its rows, and an empty label is left out", () => {
  const w = world({ A: [["x", "1"], ["x", "2"], ["", "9"], ["y", "4"]] });
  const made = con.plan([box("A", 1, 1, 4, 2)], { useLeft: true }, w.read, w.filled);
  assert.deepEqual(made.cells.map((line) => line[0].label), ["x", "y"]);
  assert.deepEqual(refsOf(made.cells[0][1]), ["A!B1:B2"], "rows that follow each other in a column are one reference");
  const gaps = world({ A: [["x", "1"], ["x", "2"], ["x", "3"], ["y", "9"], ["x", "4"], ["x", ""], ["x", "6"]] });
  const spread = con.plan([box("A", 1, 1, 7, 2)], { useLeft: true }, gaps.read, gaps.filled);
  assert.deepEqual(refsOf(spread.cells[0][1]), ["A!B1:B3", "A!B5", "A!B7"], "an empty cell or another label cuts the run");
});

test("a label that repeats a thousand times is a few references, and references past the limit refuse the plan", () => {
  const long = Array.from({ length: 1000 }, (_, i) => ["x", String(i + 1)]);
  const w = world({ A: long });
  const made = con.plan([box("A", 1, 1, 1000, 2)], { useLeft: true }, w.read, w.filled);
  assert.deepEqual(refsOf(made.cells[0][1]), ["A!B1:B1000"]);
  // Every second row is empty: 250,000 runs in each of three result columns would feed 750,000 references.
  const sparse = world({ A: Array.from({ length: 500000 }, (_, i) => (i % 2 === 0 ? ["x", "1", "1", "2"] : ["x", "", "", ""])) });
  assert.equal(con.plan([box("A", 1, 1, 500000, 4)], { useLeft: true }, sparse.read, sparse.filled).error, "limit");
  assert.equal(con.plan([box("A", 1, 1, 1000000, 4), box("A", 1, 1, 1000000, 4), box("A", 1, 1, 1000000, 4), box("A", 1, 1, 1000000, 4), box("A", 1, 1, 1000000, 4)], {}, () => "", () => false).error, "limit", "more cells in the ranges than the plan reads");
});

test("the plan fails closed past the limits and without a reference", () => {
  const w = world({});
  assert.equal(con.plan([], {}, w.read, w.filled).error, "none");
  const many = Array.from({ length: con.MAX_REFERENCES + 1 }, () => box("A", 1, 1, 1, 1));
  assert.equal(con.plan(many, {}, w.read, w.filled).error, "limit");
  assert.equal(con.plan([box("A", 1, 1, 300, 300)], {}, w.read, w.filled).error, "limit", "more result cells than the limit");
  const wide = Array.from({ length: 60 }, () => box("A", 1, 1, 100, 100));
  assert.equal(con.plan(wide, {}, w.read, w.filled).error, "limit", "cells times references");
});

test("the formula is a SUBTOTAL over cells and runs of rows, sheet names quoted by the policy of the formulas", () => {
  const cell = (sheet, row, col, endRow = row) => ({ sheet, row, col, endRow });
  const list = [cell("Sheet1", 2, 3), cell("1분기 합계", 5, 28), cell("O'Neil", 1, 1, 9)];
  assert.equal(con.formulaFor(9, list, refs.colName), "=SUBTOTAL(9,Sheet1!C2,'1분기 합계'!AB5,'O''Neil'!A1:A9)");
  // A name that reads as a cell, a boolean or R1C1, or has an edge space, is quoted: the engine would take it for something else.
  for (const name of ["Q1", "TRUE", "false", "R1C1", " 앞뒤 ", "A1"]) {
    assert.equal(con.formulaFor(1, [cell(name, 1, 1)], refs.colName), "=SUBTOTAL(1,'" + name + "'!A1)", name);
  }
  assert.equal(con.referenceText(box("Q1", 1, 1, 1, 1), refs.colName), "'Q1'!$A$1");
});

test("a reference text is a range of this workbook: another sheet, this sheet, or a name; whole columns and unknown sheets are refused", () => {
  const ctx = { home: "A", sheets: ["A", "Sheet 2"], names, maxRows: 1048576, maxCols: 16384 };
  assert.deepEqual(con.parseReference("'Sheet 2'!$B$2:$D$5", ctx), { sheet: "Sheet 2", r1: 2, c1: 2, r2: 5, c2: 4 });
  assert.deepEqual(con.parseReference("=sheet 2!B2", { ...ctx, sheets: ["A", "sheet 2"] }), { sheet: "sheet 2", r1: 2, c1: 2, r2: 2, c2: 2 });
  assert.deepEqual(con.parseReference("C3:D4", ctx), { sheet: "A", r1: 3, c1: 3, r2: 4, c2: 4 });
  names.replaceAll([{ name: "분기", refersTo: "'Sheet 2'!$A$1:$B$2" }], true);
  assert.deepEqual(con.parseReference("분기", ctx), { sheet: "Sheet 2", r1: 1, c1: 1, r2: 2, c2: 2 });
  names.replaceAll([], true);
  assert.equal(con.parseReference("없는이름", ctx).error, "ref");
  assert.equal(con.parseReference("Nope!A1", ctx).error, "ref");
  assert.equal(con.parseReference("", ctx).error, "ref");
  assert.equal(con.parseReference("A:C", ctx).error, "limit", "whole columns");
  assert.equal(con.parseReference("2:5", ctx).error, "limit", "whole rows");
  assert.equal(con.parseReference("A1:Z99999", ctx).error, "limit", "more cells than a range may hold");
  assert.equal(con.referenceText({ sheet: "Sheet 2", r1: 2, c1: 2, r2: 5, c2: 4 }, refs.colName), "'Sheet 2'!$B$2:$D$5");
  assert.equal(con.referenceText({ sheet: "A", r1: 1, c1: 1, r2: 1, c2: 1 }, refs.colName), "A!$A$1");
});

test("the result meets a source on the same sheet only when the boxes cross", () => {
  const at = { row: 1, col: 5 };
  const sources = [box("A", 1, 1, 3, 3)];
  assert.equal(con.overlaps(sources, "A", at, 3, 3, names.fold), false);
  assert.equal(con.overlaps(sources, "A", { row: 3, col: 3 }, 2, 2, names.fold), true);
  assert.equal(con.overlaps(sources, "a", { row: 2, col: 2 }, 1, 1, names.fold), true, "sheet names fold");
  assert.equal(con.overlaps(sources, "B", { row: 1, col: 1 }, 3, 3, names.fold), false, "another sheet");
});

// ---- the dialog on a sheet ----------------------------------------------------------------------------------

const CODES = { 9: (n) => n.reduce((a, b) => a + b, 0), 1: (n) => n.reduce((a, b) => a + b, 0) / n.length };
// The engine of the test: a `=SUBTOTAL(code,Sheet!A1,...)` is judged over the cells of the request.
function subtotalOf(formula, cells) {
  const m = /^=SUBTOTAL\((\d+),(.*)\)$/.exec(formula);
  if (!m) return "";
  const numbers = [];
  for (const part of m[2].split(",")) {
    const at = part.lastIndexOf("!");
    const sheet = part.slice(0, at).replace(/^'|'$/g, "");
    const found = cells.find((c) => c.sheet === sheet && c.cell === part.slice(at + 1));
    const number = Number(found?.value);
    if (found && found.value !== "" && Number.isFinite(number)) numbers.push(number);
  }
  return String(CODES[m[1]](numbers));
}

async function openSheet(log) {
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      if (command === "evaluate_sheet") {
        const body = JSON.parse(args.payload);
        log?.push(body);
        return { targetValues: (body.targets || []).map((t) => subtotalOf(body.cells.find((c) => c.sheet === t.sheet && c.cell === t.cell)?.value ?? "", body.cells)) };
      }
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns();
  return harness;
}

async function type(h, ref, text) {
  const td = h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
  assert.ok(td, "the cell " + ref + " is in the window");
  td.focus();
  for (const ch of text) {
    const active = h.document.activeElement;
    active.dispatchEvent({ type: "keydown", key: ch, target: active });
    active.dispatchEvent({ type: "beforeinput", inputType: "insertText", data: ch, target: active });
    active.textContent += ch;
    active.dispatchEvent({ type: "input", inputType: "insertText", data: ch, target: active });
  }
  td.dispatchEvent({ type: "keydown", key: "Tab", target: td });
  await flushAsyncTurns(15);
}
const get = (h, id) => h.document.getElementById(id);
const cellAt = (h, ref) => h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const act = async (h, name) => {
  h.userClick(h.document.querySelector(`.md-item[data-sheet-act="${name}"]`));
  await flushAsyncTurns(15);
};
async function fill(h, rows, top = 1, left = 0) {
  for (let r = 0; r < rows.length; r += 1) {
    for (let c = 0; c < rows[r].length; c += 1) if (rows[r][c] !== "") await type(h, String.fromCharCode(65 + left + c) + (top + r), rows[r][c]);
  }
}
const select = async (h, text) => {
  h.userClick(h.document.querySelector('.md-item[data-sheet-act="goto"]'));
  await flushAsyncTurns(6);
  get(h, "sheet-goto-ref").value = text;
  h.userClick(get(h, "btn-sheet-goto-ok"));
  await flushAsyncTurns(10);
};
async function clearDemo(h) {
  await select(h, "A1:H12");
  await act(h, "clear-all");
  await select(h, "A1");
}
// The demo workbook's one sheet.
const sheetName = (_harness) => "Sheet1";
async function addRef(h, text) {
  get(h, "sheet-consolidate-ref").value = text;
  h.userClick(get(h, "btn-sheet-consolidate-add"));
  await flushAsyncTurns(6);
}
const press = async (h) => {
  h.userClick(get(h, "btn-sheet-consolidate-ok"));
  await flushAsyncTurns(40);
};
const listOf = (h) => [...get(h, "sheet-consolidate-list").querySelectorAll("li")].map((li) => li.textContent);

test("통합 adds and removes references, asks for one, and refuses a range the result would cover", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await fill(h, [["1", "2"], ["3", "4"]], 1);
  await select(h, "F1");
  await act(h, "consolidate");
  assert.equal(get(h, "sheet-consolidate-dialog").open, true);
  assert.equal(get(h, "sheet-consolidate-ref").value, `${sheetName(h)}!$F$1`, "the selection is the first reference");
  assert.deepEqual([...get(h, "sheet-consolidate-fn").querySelectorAll("option")].map((o) => o.textContent).slice(0, 3), ["합계", "개수", "평균"]);
  get(h, "sheet-consolidate-ref").value = "";
  await press(h);
  assert.equal(get(h, "sheet-consolidate-status").textContent, "참조를 추가하세요");
  await addRef(h, "Nope!A1");
  assert.equal(get(h, "sheet-consolidate-status").textContent, "참조가 올바르지 않습니다");
  await addRef(h, "A1:B2");
  await addRef(h, "$A$1:$B$2");
  assert.equal(get(h, "sheet-consolidate-status").textContent, "이미 추가한 참조입니다");
  assert.deepEqual(listOf(h), [`${sheetName(h)}!$A$1:$B$2`]);
  h.userClick(get(h, "btn-sheet-consolidate-delete"));
  assert.equal(get(h, "sheet-consolidate-status").textContent, "삭제할 참조를 고르세요");
  get(h, "sheet-consolidate-list").querySelector("li").click();
  h.userClick(get(h, "btn-sheet-consolidate-delete"));
  assert.deepEqual(listOf(h), []);
  await addRef(h, "A1:B2");
  h.userClick(get(h, "sheet-consolidate-dialog").querySelector("[data-dialog-close].dialog-btn"));
  await flushAsyncTurns(6);
  assert.equal(get(h, "sheet-consolidate-dialog").open, false);
  await select(h, "B2");
  await act(h, "consolidate");
  assert.deepEqual(listOf(h), [`${sheetName(h)}!$A$1:$B$2`], "the list stays while the window lives");
  await press(h);
  assert.equal(get(h, "sheet-consolidate-status").textContent, "참조 영역이 결과 영역과 겹칩니다");
  assert.equal(cellAt(h, "B2").textContent, "4", "nothing was written");
});

test("통합 by position writes values from the engine in one undo step", async () => {
  const log = [];
  const h = await openSheet(log);
  await clearDemo(h);
  await fill(h, [["1", "2"], ["3", "4"]], 1);
  await fill(h, [["10", "20"], ["30", "40"]], 1, 3);
  await select(h, "G1");
  await act(h, "consolidate");
  get(h, "sheet-consolidate-top").checked = false;
  await addRef(h, "A1:B2");
  await addRef(h, "D1:E2");
  await press(h);
  assert.equal(get(h, "sheet-consolidate-dialog").open, false, get(h, "sheet-consolidate-status").textContent);
  assert.deepEqual(["G1", "H1", "G2", "H2"].map((ref) => cellAt(h, ref).textContent), ["11", "22", "33", "44"]);
  const sent = log.flatMap((body) => body.cells.filter((c) => /SUBTOTAL/.test(c.value)));
  assert.ok(sent.some((c) => c.value === `=SUBTOTAL(9,${sheetName(h)}!A1,${sheetName(h)}!D1)`), "the engine got the SUBTOTAL of the cells at one place");
  await select(h, "G1");
  assert.equal(h.document.getElementById("formula-input").value, "11", "the formula bar shows the value: the result is not a formula");
  h.userClick(h.document.querySelector('[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(30);
  assert.deepEqual(["G1", "H1", "G2", "H2"].map((ref) => cellAt(h, ref).textContent), ["", "", "", ""], "one undo step");
});

test("통합 sums a range of another sheet with one of this sheet", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await fill(h, [["1", "2"], ["3", "4"]], 1);
  await act(h, "tab-insert");
  await clearDemo(h);
  await fill(h, [["10", "20"], ["30", "40"]], 1);
  await select(h, "D1");
  await act(h, "consolidate");
  await addRef(h, "Sheet1!A1:B2");
  await addRef(h, "A1:B2");
  assert.deepEqual(listOf(h), ["Sheet1!$A$1:$B$2", "Sheet2!$A$1:$B$2"]);
  await press(h);
  assert.equal(get(h, "sheet-consolidate-dialog").open, false, get(h, "sheet-consolidate-status").textContent);
  assert.deepEqual(["D1", "E1", "D2", "E2"].map((ref) => cellAt(h, ref).textContent), ["11", "22", "33", "44"]);
});

test("통합 by the left column and first row writes the labels in the first-seen order", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await fill(h, [["", "1월", "2월"], ["사과", "1", "2"], ["배", "3", "4"]], 1);
  await fill(h, [["", "2월", "3월"], ["배", "10", "20"], ["귤", "5", "6"]], 1, 4);
  await select(h, "A8");
  await act(h, "consolidate");
  get(h, "sheet-consolidate-top").checked = true;
  get(h, "sheet-consolidate-left").checked = true;
  await addRef(h, "A1:C3");
  await addRef(h, "E1:G3");
  await press(h);
  assert.equal(get(h, "sheet-consolidate-dialog").open, false, get(h, "sheet-consolidate-status").textContent);
  const row = (r) => ["A", "B", "C", "D"].map((c) => cellAt(h, c + r).textContent);
  assert.deepEqual(row(8), ["", "1월", "2월", "3월"]);
  assert.deepEqual(row(9), ["사과", "1", "2", ""]);
  assert.deepEqual(row(10), ["배", "3", "14", "20"]);
  assert.deepEqual(row(11), ["귤", "", "5", "6"]);
});
