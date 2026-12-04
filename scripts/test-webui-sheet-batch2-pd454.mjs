import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { makeFixtureFile, pickFile } from "./test-support/fixture-files.mjs";
import { switchModule } from "./test-support/modules.mjs";

// 수식 계산, 오류 검사, 조사식 창 and the 병합하고 가운데 맞춤 gallery (PD-454).

async function open(model) {
  const h = await createWorkspaceHarness();
  switchModule(h.document, "SHEET");
  await flushAsyncTurns(6);
  if (model) {
    await pickFile(h.document, makeFixtureFile("배치2.xlsx", model));
    await flushAsyncTurns(10);
  }
  return h;
}

const MODEL = {
  sheets: [
    {
      name: "Sheet1",
      cells: [
        { ref: "A1", raw: "2" },
        { ref: "A2", raw: "3" },
        { ref: "B1", raw: "=A1*A2" },
        { ref: "C1", raw: "=B1+1" },
        { ref: "D1", raw: "=IF(SUM(A1:A2)>4,C1*2,0)" },
        { ref: "E1", raw: "=1/0" },
        { ref: "E3", raw: "=A9/0" },
      ],
    },
  ],
};

const S = (h) => h.host.__EASYOFFICE_SHEET_FORMULA_STEPS__;
const cell = (h, ref) => h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const act = (h, name) => h.document.querySelector(`.md-item[data-sheet-act="${name}"]`);
const byId = (h, id) => h.document.getElementById(id);
const status = (h) => h.document.getElementById("status-command-feedback").textContent;

// A calculator for the model tests: the values of the cells below, and one + - * on two numbers.
const OPERATIONS = { "+": (a, b) => a + b, "-": (a, b) => a - b, "*": (a, b) => a * b };
function calc(text) {
  const m = /^(-?\d+(?:\.\d+)?)([-+*])(-?\d+(?:\.\d+)?)$/.exec(text);
  return m ? String(OPERATIONS[m[2]](Number(m[1]), Number(m[3]))) : null;
}

function fakeEvaluation(h, formula, cells, extra = {}) {
  const evaluate = async (text) => {
    if (cells[text] !== undefined && !String(cells[text]).startsWith("=")) return String(cells[text]);
    return calc(text) ?? (extra.answer ? extra.answer(text) : "0");
  };
  const cellFormula = (_sheet, ref) => (String(cells[ref] ?? "").startsWith("=") ? cells[ref].slice(1) : "");
  return S(h).createEvaluation({ formula, sheet: "Sheet1", ref: "Z1", evaluate, cellFormula });
}

async function run(ev) {
  const lines = [];
  for (let guard = 0; guard < 600; guard += 1) {
    const v = ev.view();
    lines.push(v.before + "[" + v.mark + "]" + v.after);
    if (v.finished) break;
    const answer = await ev.evaluateNext();
    if (!answer.ok) return { lines, answer };
  }
  return { lines, answer: { ok: true } };
}

test("a formula is calculated one part at a time, references first and operations by their precedence", async () => {
  const h = await open();
  const ev = fakeEvaluation(h, "A1+A2*3", { A1: 2, A2: 3 });
  assert.deepEqual(ev.start(), {});
  const { lines } = await run(ev);
  assert.deepEqual(lines, ["[A1]+A2*3", "2+[A2]*3", "2+[3*3]", "[2+9]", "11[]"]);
});

test("parentheses fall away, text answers are quoted and a sign binds tighter than the power", async () => {
  const h = await open();
  const ev = fakeEvaluation(h, '-2^2&("a")', {}, { answer: (t) => ({ "-2": "-2", "-2^2": "4", '4&"a"': "4a" })[t] ?? "0" });
  ev.start();
  const { lines } = await run(ev);
  assert.equal(lines[0], '[-2]^2&("a")', "the sign belongs to 2 before the power");
  assert.equal(lines.at(-1), '"4a"[]');
  assert.ok(lines.some((l) => l.includes('4&"a"')), "the parentheses around a value are dropped");
});

test("an empty reference stays as written for the call that reads it", async () => {
  const h = await open();
  const ev = fakeEvaluation(h, "A1&B1", { A1: "x", B1: "" });
  ev.start();
  const { lines } = await run(ev);
  assert.deepEqual(lines.slice(0, 3), ["[A1]&B1", '"x"&[B1]', '["x"&B1]'], "B1 is blank, so it is read as written by the &");
});

test("한 단계씩 실행 opens the formula of a cell and 나가기 gives its value back", async () => {
  const h = await open();
  const cells = { A1: 2, A2: 3, B1: "=A1*A2", C1: "=B1+1" };
  const ev = fakeEvaluation(h, "C1*10", cells);
  ev.start();
  assert.equal(ev.view().canStepIn, true);
  assert.deepEqual(ev.stepIn(), {});
  let v = ev.view();
  assert.equal(v.reference, "Sheet1!C1");
  assert.equal(v.nested, true);
  assert.equal(v.before + v.mark + v.after, "B1+1");
  assert.deepEqual(ev.stepIn(), {});
  assert.equal(ev.view().reference, "Sheet1!B1");
  assert.deepEqual(await ev.stepOut(), { ok: true });
  v = ev.view();
  assert.equal(v.reference, "Sheet1!C1");
  assert.equal(v.before + v.mark + v.after, "6+1", "B1 came to 2*3");
  assert.deepEqual(await ev.stepOut(), { ok: true });
  v = ev.view();
  assert.equal(v.nested, false);
  assert.equal(v.before + v.mark + v.after, "7*10");
});

test("a cell already open is not stepped into again, and the nesting is limited", async () => {
  const h = await open();
  const loop = { A1: "=B1", B1: "=A1" };
  const ev = fakeEvaluation(h, "A1", loop);
  ev.start();
  // Z1 reads A1, A1 reads B1, B1 reads A1 again: the second A1 cannot be entered.
  assert.deepEqual(ev.stepIn(), {});
  assert.deepEqual(ev.stepIn(), {});
  assert.equal(ev.view().canStepIn, false, "B1 reads A1, which is open");
  const chain = {};
  for (let i = 1; i < 30; i += 1) chain["A" + i] = "=A" + (i + 1);
  const deep = fakeEvaluation(h, "A1", chain);
  deep.start();
  let entered = 0;
  while (deep.view().canStepIn) {
    assert.deepEqual(deep.stepIn(), {});
    entered += 1;
  }
  assert.equal(entered + 1, S(h).MAX_FRAMES, "the root and the cells entered fill the frames");
});

test("hostile formulas are refused: too long, too deep, too many parts, and an intersection", async () => {
  const h = await open();
  const api = S(h);
  assert.equal(api.parse("1+".repeat(api.MAX_FORMULA_CHARS) + "1").error, "long");
  assert.equal(api.parse("(".repeat(api.MAX_DEPTH + 5) + "1" + ")".repeat(api.MAX_DEPTH + 5)).error, "deep");
  assert.equal(api.parse("-".repeat(api.MAX_DEPTH + 5) + "1").error, "deep");
  assert.equal(api.parse(Array.from({ length: api.MAX_NODES }, () => "1").join("+")).error, "long");
  assert.equal(api.parse("A1:B2 C3").error, "unsupported");
  assert.equal(api.parse("SUM(1,").error, "unsupported");
  assert.equal(api.parse("1+").error, "unsupported");
  assert.equal(api.parse("{1,2").error, "unsupported");
  assert.ok(api.parse("SUM(A1:A3,{1,2;3,4},Table1[Col],Sheet2!B2)+'My Sheet'!A1%").root, "ranges, arrays, tables and prefixed cells read");
});

test("an evaluation stops at the step limit and when the engine cannot answer", async () => {
  const h = await open();
  const api = S(h);
  const many = fakeEvaluation(h, Array.from({ length: api.MAX_STEPS + 40 }, () => "1").join("+"), {});
  many.start();
  const out = await run(many);
  assert.equal(out.answer.limit, true);
  assert.equal(many.view().steps, api.MAX_STEPS);
  const broken = api.createEvaluation({ formula: "A1+1", sheet: "Sheet1", ref: "Z1", evaluate: async () => null, cellFormula: () => "" });
  broken.start();
  assert.deepEqual(await broken.evaluateNext(), { failed: true });
  const thrown = api.createEvaluation({ formula: "A1+1", sheet: "Sheet1", ref: "Z1", evaluate: async () => { throw new Error("x"); }, cellFormula: () => "" });
  thrown.start();
  assert.deepEqual(await thrown.evaluateNext(), { failed: true });
});

test("the long formula of a cell is parsed in bounded time", async () => {
  const h = await open();
  const text = Array.from({ length: S(h).MAX_NODES / 2 - 1 }, (_, i) => "A" + ((i % 99) + 1)).join("+");
  const t0 = performance.now();
  for (let i = 0; i < 20; i += 1) assert.ok(S(h).parse(text).root);
  const per = (performance.now() - t0) / 20;
  console.log(`parse of ${text.length} chars: ${per.toFixed(2)} ms`);
  assert.ok(per < 50);
});

test("오류 검사 lists the formula cells that come to an error by row and column, without the ignored", async () => {
  const h = await open();
  const api = h.host.__EASYOFFICE_SHEET_ERROR_CHECK__;
  const parseRef = h.host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
  const map = {
    C2: { value: "#DIV/0!", formula: "=1/0" },
    A1: { value: "#N/A", formula: "=NA()" },
    B1: { value: "#NAME?", formula: "=zz" },
    D4: { value: "#REF!", formula: "" },
    E5: { value: "5", formula: "=5" },
  };
  const found = api.scan(map, parseRef, new Set(["B1"]));
  assert.deepEqual(found.errors.map((e) => e.ref), ["A1", "C2"], "a constant error and a value are not listed; B1 is ignored");
  assert.equal(found.truncated, false);
  const many = {};
  for (let i = 1; i <= api.MAX_LISTED + 5; i += 1) many["A" + i] = { value: "#N/A", formula: "=NA()" };
  const cut = api.scan(many, parseRef, new Set());
  assert.equal(cut.errors.length, api.MAX_LISTED);
  assert.equal(cut.truncated, true);
  const huge = {};
  for (let i = 0; i <= api.MAX_SCANNED_CELLS; i += 1) huge["A" + i] = { value: "", formula: "" };
  assert.equal(api.scan(huge, parseRef, new Set()).refused, "scan");
  for (const kind of ["#DIV/0!", "#N/A", "#NAME?", "#NULL!", "#NUM!", "#REF!", "#VALUE!"]) assert.ok(api.EXPLAIN[kind], kind + " has an explanation");
});

test("one pass of 오류 검사 over the largest sheet it accepts stays fast", async () => {
  const h = await open();
  const api = h.host.__EASYOFFICE_SHEET_ERROR_CHECK__;
  const parseRef = h.host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
  const map = {};
  for (let i = 1; i <= api.MAX_SCANNED_CELLS; i += 1) map["A" + i] = { value: i % 1000 === 0 ? "#N/A" : String(i), formula: "=" + i };
  const t0 = performance.now();
  const found = api.scan(map, parseRef, new Set());
  const ms = performance.now() - t0;
  console.log(`error scan of ${api.MAX_SCANNED_CELLS} cells, ${found.errors.length} errors: ${ms.toFixed(1)} ms`);
  assert.equal(found.errors.length, 400);
  assert.ok(ms < 1500);
});

test("조사식 cells are counted before they are built", async () => {
  const h = await open();
  const watch = h.host.__EASYOFFICE_SHEET_WATCH__;
  const refOf = h.host.__EASYOFFICE_SHEET_GRID_UTILS__.refOf;
  assert.equal(watch.expand("S", { r1: 1, c1: 1, r2: 1048576, c2: 16384 }, new Set(), watch.MAX_WATCHES, refOf), null, "a whole sheet is refused at once");
  const known = new Set(["s!A1"]);
  assert.deepEqual(watch.expand("S", { r1: 1, c1: 1, r2: 1, c2: 3 }, known, 3, refOf).map((c) => c.ref), ["B1", "C1"], "a cell already watched is not added twice");
  assert.equal(watch.expand("S", { r1: 1, c1: 1, r2: 1, c2: 3 }, new Set(), 2, refOf), null);
});

test("수식 계산 shows the formula of the selected cell and goes through it with the engine", async () => {
  const h = await open(MODEL);
  cell(h, "A1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "formula-eval"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "sheet-evalformula-dialog").open, false, "a cell without a formula opens nothing");
  assert.equal(status(h), "수식이 있는 셀을 선택");
  cell(h, "C1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "formula-eval"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "sheet-evalformula-dialog").open, true);
  assert.equal(byId(h, "sheet-evalformula-ref").textContent, "Sheet1!C1");
  const box = () => byId(h, "sheet-evalformula-box").textContent;
  assert.equal(box(), "B1+1");
  assert.equal(byId(h, "sheet-evalformula-box").querySelector("u").textContent, "B1");
  assert.equal(byId(h, "btn-sheet-evalformula-in").disabled, false, "B1 holds a formula");
  assert.equal(byId(h, "btn-sheet-evalformula-out").disabled, true);
  h.userClick(byId(h, "btn-sheet-evalformula-in"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "sheet-evalformula-ref").textContent, "Sheet1!B1");
  assert.equal(box(), "A1*A2");
  assert.equal(byId(h, "btn-sheet-evalformula-out").disabled, false);
  h.userClick(byId(h, "btn-sheet-evalformula-out"));
  await flushAsyncTurns(8);
  assert.equal(byId(h, "sheet-evalformula-ref").textContent, "Sheet1!C1");
  assert.equal(box(), "6+1", "B1 came to 2 times 3");
  h.userClick(byId(h, "btn-sheet-evalformula-step"));
  await flushAsyncTurns(8);
  assert.equal(box(), "7");
  assert.equal(byId(h, "btn-sheet-evalformula-step").textContent, "다시 시작");
  h.userClick(byId(h, "btn-sheet-evalformula-step"));
  await flushAsyncTurns(4);
  assert.equal(box(), "B1+1", "다시 시작 begins again");
});

test("수식 계산 does not leave its scratch cell in the sheet", async () => {
  const h = await open(MODEL);
  cell(h, "C1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "formula-eval"));
  await flushAsyncTurns(4);
  h.userClick(byId(h, "btn-sheet-evalformula-step"));
  await flushAsyncTurns(8);
  assert.equal(cell(h, "C1").dataset.formula, "=B1+1");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="XFD1000000"]'), null, "the cell the engine is asked about is not a cell of the sheet");
  const sent = JSON.stringify(h.host.__EASYOFFICE_SHEET_LAYOUT__.getAll?.() ?? {});
  assert.ok(!sent.includes("XFD1000000"), "and not of its layout");
});

test("오류 검사 goes through the cells with an error from the selected cell on", async () => {
  const h = await open(MODEL);
  cell(h, "A1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "error-check"));
  await flushAsyncTurns(6);
  const dialog = byId(h, "sheet-errcheck-dialog");
  assert.equal(dialog.open, true);
  assert.equal(byId(h, "sheet-errcheck-cell").textContent, "셀 E1");
  assert.equal(byId(h, "sheet-errcheck-kind").textContent, "#DIV/0!");
  assert.match(byId(h, "sheet-errcheck-explain").textContent, /0이나 빈 셀/);
  h.userClick(byId(h, "btn-sheet-errcheck-next"));
  assert.equal(byId(h, "sheet-errcheck-cell").textContent, "셀 E3");
  h.userClick(byId(h, "btn-sheet-errcheck-next"));
  assert.equal(byId(h, "sheet-errcheck-cell").textContent, "셀 E1", "after the last it goes round to the first");
  h.userClick(byId(h, "btn-sheet-errcheck-prev"));
  assert.equal(byId(h, "sheet-errcheck-cell").textContent, "셀 E3");
  h.userClick(byId(h, "btn-sheet-errcheck-ignore"));
  assert.equal(byId(h, "sheet-errcheck-cell").textContent, "셀 E1");
  h.userClick(byId(h, "btn-sheet-errcheck-ignore"));
  assert.equal(dialog.open, false, "the last ignored error ends the check");
  assert.equal(status(h), "오류 검사: 오류가 없음");
  h.userClick(act(h, "error-check"));
  await flushAsyncTurns(4);
  assert.equal(dialog.open, false, "an ignored error stays ignored");
});

test("오류 검사 hands the cell to the formula bar or to 수식 계산", async () => {
  const h = await open(MODEL);
  cell(h, "A1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "error-check"));
  await flushAsyncTurns(6);
  h.userClick(byId(h, "btn-sheet-errcheck-steps"));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "sheet-errcheck-dialog").open, false);
  assert.equal(byId(h, "sheet-evalformula-dialog").open, true);
  assert.equal(byId(h, "sheet-evalformula-ref").textContent, "Sheet1!E1");
});

test("조사식 창 lists the watched cells with value and formula and deletes the picked ones", async () => {
  const h = await open(MODEL);
  cell(h, "C1").focus();
  await flushAsyncTurns(2);
  h.userClick(act(h, "watch-window"));
  await flushAsyncTurns(4);
  const dialog = byId(h, "sheet-watch-dialog");
  assert.equal(dialog.open, true);
  assert.equal(byId(h, "sheet-watch-list").children.length, 0);
  h.userClick(byId(h, "btn-sheet-watch-add"));
  assert.equal(byId(h, "sheet-watch-add-ref").value, "Sheet1!C1");
  byId(h, "sheet-watch-add-ref").value = "Sheet1!A1:B1";
  h.userClick(byId(h, "btn-sheet-watch-add-ok"));
  const rows = () => [...byId(h, "sheet-watch-list").children].map((li) => [...li.children].map((s) => s.textContent));
  assert.deepEqual(rows().map((r) => r.slice(1)), [["Sheet1", "", "A1", "2", ""], ["Sheet1", "", "B1", "6", "=A1*A2"]]);
  byId(h, "sheet-watch-add-ref").value = "Sheet1!A1";
  h.userClick(byId(h, "btn-sheet-watch-add"));
  byId(h, "sheet-watch-add-ref").value = "Sheet1!A1:B1";
  h.userClick(byId(h, "btn-sheet-watch-add-ok"));
  assert.equal(rows().length, 2, "cells already watched are not added twice");
  byId(h, "sheet-watch-add-ref").value = "Nope!A1";
  h.userClick(byId(h, "btn-sheet-watch-add-ok"));
  assert.equal(byId(h, "sheet-watch-add-status").textContent, "시트를 찾을 수 없습니다");
  byId(h, "sheet-watch-add-ref").value = "A:A";
  h.userClick(byId(h, "btn-sheet-watch-add-ok"));
  assert.equal(byId(h, "sheet-watch-add-status").textContent, "조사식은 256개까지 둘 수 있습니다", "a whole column is refused");
  h.userClick(byId(h, "sheet-watch-list").children[0]);
  h.userClick(byId(h, "btn-sheet-watch-delete"));
  assert.deepEqual(rows().map((r) => r[3]), ["B1"]);
});

test("the 병합하고 가운데 맞춤 gallery: 전체 병합 merges each row, 병합하고 가운데 맞춤 merges and centers, and toggles back", async () => {
  const h = await open();
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  layout.replaceAll({});
  const keyOn = (el, key) => el.dispatchEvent({ type: "keydown", key, target: el, shiftKey: true });
  const select = (ref, rights, downs) => {
    cell(h, ref).focus();
    for (let i = 0; i < rights; i += 1) keyOn(h.document.activeElement, "ArrowRight");
    for (let i = 0; i < downs; i += 1) keyOn(h.document.activeElement, "ArrowDown");
  };
  const pick = async (name) => {
    h.userClick(act(h, name));
    await flushAsyncTurns(20);
  };
  select("A1", 2, 1);
  await pick("merge-across");
  assert.deepEqual(layout.toJson(layout.get("Sheet1")).merges, ["A1:C1", "A2:C2"]);
  assert.equal(status(h), "전체 병합");
  layout.replaceAll({});
  select("A5", 2, 1);
  await pick("merge-center");
  assert.deepEqual(layout.toJson(layout.get("Sheet1")).merges, ["A5:C6"]);
  assert.equal(status(h), "병합하고 가운데 맞춤");
  assert.equal(cell(h, "A5")._st?.textAlign, "center", "the merged cell is centered");
  await pick("merge-center");
  assert.deepEqual(layout.toJson(layout.get("Sheet1")).merges ?? [], [], "a merged range is split by the same command");
  select("A9", 0, 1);
  await pick("merge-across");
  assert.equal(status(h), "병합할 범위를 선택", "one column has nothing to merge across");
  layout.replaceAll({});
});
