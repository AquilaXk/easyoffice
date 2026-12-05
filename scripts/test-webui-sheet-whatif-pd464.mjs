import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";

// 데이터 > 가상 분석(데이터 테이블·시나리오 관리자), 해 찾기, 빠른 채우기 (PD-464): the dialogs on a sheet. The engine of the test answers the
// `whatIf` requests with canned values and keeps the requests, so the tests pin what the page sends and what it writes back.

async function openSheet(answers) {
  const requests = [];
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: true, openTabs: [] });
      if (command === "evaluate_sheet") {
        const body = JSON.parse(args.payload);
        if (body.sessionAction === "whatIf") {
          requests.push(body);
          return answers(body);
        }
        if (body.sessionAction === "structure") return { session: "s1", formulas: [], changed: [], circular: false, merges: [], hiddenRows: [], hiddenCols: [], widths: [], rules: {} };
        return { session: "s1", changed: [], circular: false };
      }
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns();
  harness.requests = requests;
  return harness;
}

const get = (h, id) => h.document.getElementById(id);
const cellAt = (h, ref) => h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const act = async (h, name) => {
  h.userClick(h.document.querySelector(`.md-item[data-sheet-act="${name}"]`));
  await flushAsyncTurns(15);
};
const press = async (h, id) => {
  h.userClick(get(h, id));
  await flushAsyncTurns(40);
};

async function type(h, ref, text) {
  const td = cellAt(h, ref);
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

test("데이터 테이블 sends the selected box and the input cells, writes the answered values and says so when the engine refuses", async () => {
  const h = await openSheet((body) => (body.colInput === "Z9" ? Promise.reject(new Error("데이터 테이블: 입력 셀이 결과 칸 안에 있습니다.")) : { top: 1, left: 1, rows: 2, cols: 1, evaluations: 2, values: ["10", "14"] }));
  await clearDemo(h);
  await type(h, "A1", "1");
  await type(h, "A2", "5");
  await type(h, "A3", "7");
  await select(h, "A1:B3");
  await act(h, "data-table");
  assert.equal(get(h, "sheet-datatable-dialog").open, true);
  await press(h, "btn-sheet-datatable-ok");
  assert.equal(get(h, "sheet-datatable-status").textContent, "행 입력 셀이나 열 입력 셀을 입력하세요");
  get(h, "sheet-datatable-col").value = "Z9";
  await press(h, "btn-sheet-datatable-ok");
  assert.match(get(h, "sheet-datatable-status").textContent, /결과 칸 안에/);
  get(h, "sheet-datatable-col").value = "A1";
  await press(h, "btn-sheet-datatable-ok");
  assert.equal(get(h, "sheet-datatable-dialog").open, false, get(h, "sheet-datatable-status").textContent);
  const sent = h.requests.at(-1);
  assert.deepEqual([sent.op, sent.top, sent.left, sent.bottom, sent.right, sent.colInput], ["dataTable", 0, 0, 2, 1, "A1"]);
  assert.equal(cellAt(h, "B2").textContent, "10");
  assert.equal(cellAt(h, "B3").textContent, "14");
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const kept = layout.whatIfOf(Object.keys(layout.getAll())[0]);
  assert.deepEqual(kept.dataTables, [{ top: 0, left: 0, bottom: 2, right: 1, rowInput: "", colInput: "A1" }], "the table is kept with the sheet so a save writes it");
  const saved = layout.getAll();
  assert.equal(saved[Object.keys(saved)[0]].whatIf.dataTables.length, 1, "the layout JSON of a save carries it");
});

test("시나리오 관리자 adds a scenario with its values, shows it on the sheet, and summarizes into a new sheet", async () => {
  const h = await openSheet((body) => ({ current: ["10"], scenarios: [["100"]] }));
  await clearDemo(h);
  await type(h, "A1", "100");
  await type(h, "B1", "10");
  await select(h, "A1");
  await act(h, "scenario-manager");
  assert.equal(get(h, "sheet-scenario-dialog").open, true);
  await press(h, "btn-sheet-scenario-add");
  assert.equal(get(h, "sheet-scenario-edit-dialog").open, true);
  assert.equal(get(h, "sheet-scenario-changing").value, "A1", "the 변경 셀 is the selection");
  await press(h, "btn-sheet-scenario-edit-ok");
  assert.equal(get(h, "sheet-scenario-edit-status").textContent, "시나리오 이름을 입력하세요");
  get(h, "sheet-scenario-name").value = "높음";
  get(h, "sheet-scenario-changing").value = "A1";
  await press(h, "btn-sheet-scenario-edit-ok");
  assert.equal(get(h, "sheet-scenario-values-dialog").open, true);
  assert.equal(get(h, "sheet-scenario-value-0").value, "100", "the value starts as the current one");
  get(h, "sheet-scenario-value-0").value = "250";
  await press(h, "btn-sheet-scenario-values-ok");
  const items = get(h, "sheet-scenario-list").querySelectorAll("li");
  assert.equal(items.length, 1);
  assert.equal(items[0].textContent, "높음");
  items[0].click();
  assert.equal(get(h, "sheet-scenario-cells-note").textContent, "변경 셀: $A$1");
  await press(h, "btn-sheet-scenario-show");
  assert.equal(cellAt(h, "A1").textContent, "250", "표시 writes the scenario values");
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const kept = layout.whatIfOf(Object.keys(layout.getAll())[0]);
  assert.equal(kept.scenarios[0].name, "높음", "the scenario is kept with the sheet so a save writes it");
  assert.deepEqual(kept.scenarios[0].cells, [{ ref: "A1", value: "250" }]);

  await press(h, "btn-sheet-scenario-summary");
  get(h, "sheet-scenario-results").value = "B1";
  await press(h, "btn-sheet-scenario-summary-ok");
  const sent = h.requests.at(-1);
  assert.equal(sent.op, "scenarioSummary");
  assert.deepEqual(sent.results, ["B1"]);
  assert.deepEqual(sent.scenarios, [{ name: "높음", changes: [{ cell: "A1", value: "250" }] }]);
  assert.equal(cellAt(h, "B2").textContent, "시나리오 요약", "the report is on the new sheet");
  assert.equal(cellAt(h, "E3").textContent, "높음");
});

test("해 찾기 sends the model, keeps the answer with 해 보존, saves the settings as solver names and refuses a bad model", async () => {
  const h = await openSheet(() => ({ status: "optimal", values: [3, 1], cells: ["A1", "A2"], objective: 11, points: 6 }));
  await clearDemo(h);
  await select(h, "B1");
  await act(h, "solver");
  assert.equal(get(h, "sheet-solver-dialog").open, true);
  assert.equal(get(h, "sheet-solver-objective").value, "B1", "목표 설정 starts as the active cell");
  await press(h, "btn-sheet-solver-ok");
  assert.equal(get(h, "sheet-solver-status").textContent, "변수 셀이 올바르지 않습니다");
  get(h, "sheet-solver-vars").value = "A1:A2";
  get(h, "sheet-solver-c-lhs").value = "C1";
  get(h, "sheet-solver-c-rel").value = "<=";
  get(h, "sheet-solver-c-rhs").value = "4";
  await press(h, "btn-sheet-solver-c-add");
  get(h, "sheet-solver-method").value = "lp";
  await press(h, "btn-sheet-solver-ok");
  const sent = h.requests.at(-1);
  assert.deepEqual([sent.op, sent.objective, sent.goal, sent.variables, sent.method, sent.nonNegative], ["solve", "B1", "max", ["A1:A2"], "lp", true]);
  assert.deepEqual(sent.constraints, [{ lhs: "C1", rel: "<=", rhs: 4 }]);
  assert.ok(typeof sent.job === "string" && sent.job.length > 0, "a job name lets the engine cancel it");
  assert.equal(get(h, "sheet-solver-result-dialog").open, true);
  assert.equal(get(h, "sheet-solver-result-text").textContent, "해 찾기에서 해를 찾았습니다. 모든 제한 조건과 최적 상태가 만족되었습니다.");
  assert.equal(cellAt(h, "A1").textContent, "", "nothing is written before 확인");
  await press(h, "btn-sheet-solver-result-ok");
  assert.equal(cellAt(h, "A1").textContent, "3");
  assert.equal(cellAt(h, "A2").textContent, "1");
  const own = h.host.__EASYOFFICE_SHEET_NAMES__.getAll().filter((d) => d.name.startsWith("solver_"));
  const byName = Object.fromEntries(own.map((d) => [d.name, d.refersTo]));
  assert.match(byName.solver_opt, /\$B\$1$/);
  assert.equal(byName.solver_typ, "=1");
  assert.equal(byName.solver_eng, "=2", "단순 LP");
  assert.equal(byName.solver_num, "=1");
  assert.equal(byName.solver_rel1, "=1");
  assert.ok(own.every((d) => d.scope), "the names belong to the sheet");
});

test("해 찾기 cancel button names the running job, and a not-found answer writes nothing", async () => {
  let release;
  const h = await openSheet((body) => {
    if (body.op === "cancel") return { cancelled: true };
    return new Promise((resolve) => {
      release = () => resolve({ status: "infeasible", values: [], cells: [], objective: null, points: 3 });
    });
  });
  await clearDemo(h);
  await select(h, "B1");
  await act(h, "solver");
  get(h, "sheet-solver-vars").value = "A1";
  h.userClick(get(h, "btn-sheet-solver-ok"));
  await flushAsyncTurns(20);
  assert.equal(get(h, "btn-sheet-solver-stop").hidden, false, "중지 shows while the engine works");
  h.userClick(get(h, "btn-sheet-solver-stop"));
  await flushAsyncTurns(20);
  const cancel = h.requests.find((r) => r.op === "cancel");
  const solve = h.requests.find((r) => r.op === "solve");
  assert.equal(cancel.job, solve.job);
  release();
  await flushAsyncTurns(40);
  assert.equal(get(h, "sheet-solver-status").textContent, "해 찾기에서 실행 가능한 해를 찾을 수 없습니다.");
  assert.equal(get(h, "sheet-solver-result-dialog").open, false);
  assert.equal(get(h, "btn-sheet-solver-ok").disabled, false);
});

test("빠른 채우기 sends the examples and the empty rows with the neighbour columns, and fills what the engine answers", async () => {
  const h = await openSheet((body) => ({ values: body.rows.map((r) => (r[0] === "Lee Jisoo" ? "Jisoo" : null)) }));
  await clearDemo(h);
  await type(h, "A1", "Kim Minsu");
  await type(h, "A2", "Lee Jisoo");
  await type(h, "A3", "x");
  await type(h, "B1", "Minsu");
  await select(h, "B2");
  await act(h, "flash-fill");
  const sent = h.requests.at(-1);
  assert.equal(sent.op, "flashFill");
  assert.deepEqual(sent.examples, [{ inputs: ["Kim Minsu"], output: "Minsu" }]);
  assert.deepEqual(sent.rows, [["Lee Jisoo"], ["x"]]);
  assert.equal(cellAt(h, "B2").textContent, "Jisoo");
  assert.equal(cellAt(h, "B3").textContent, "", "a row the engine has no rule for stays empty");
  assert.equal(cellAt(h, "B1").textContent, "Minsu", "an example is never overwritten");
});

// The harness dialog does not tell its listeners that it closed; a browser's does.
function closeDialog(h, id) {
  const dialog = get(h, id);
  dialog.close();
  dialog.dispatchEvent({ type: "close", target: dialog });
}

// A solve whose answer the test releases by hand, to close the dialog or edit the sheet while the engine works.
async function openHeldSolver() {
  const holder = { release: null };
  const h = await openSheet((body) => {
    if (body.op === "cancel") return { cancelled: true };
    return new Promise((resolve) => {
      holder.release = () => resolve({ status: "optimal", values: [3], cells: ["A1"], objective: 3, points: 3 });
    });
  });
  h.holder = holder;
  await clearDemo(h);
  await select(h, "B1");
  await act(h, "solver");
  get(h, "sheet-solver-vars").value = "A1";
  h.userClick(get(h, "btn-sheet-solver-ok"));
  await flushAsyncTurns(20);
  return h;
}

test("해 찾기 closing the dialog while the engine works cancels the job and drops the answer", async () => {
  const h = await openHeldSolver();
  closeDialog(h, "sheet-solver-dialog");
  await flushAsyncTurns(20);
  const solve = h.requests.find((r) => r.op === "solve");
  const cancel = h.requests.find((r) => r.op === "cancel");
  assert.equal(cancel?.job, solve.job, "the close sent a cancel for the running job");
  h.holder.release();
  await flushAsyncTurns(40);
  assert.equal(get(h, "sheet-solver-result-dialog").open, false, "no result dialog for a closed solver");
  assert.equal(cellAt(h, "A1").textContent, "");
  assert.equal(h.host.__EASYOFFICE_SHEET_NAMES__.getAll().some((d) => d.name === "solver_opt"), false, "nothing is saved either");
});

test("해 찾기 drops the answer when the sheet changed while the engine worked", async () => {
  const h = await openHeldSolver();
  await type(h, "C5", "9");
  h.holder.release();
  await flushAsyncTurns(40);
  assert.equal(get(h, "sheet-solver-result-dialog").open, false);
  assert.equal(cellAt(h, "A1").textContent, "");
});

test("해 찾기 saves only the names it knows and leaves the solver names another program wrote", async () => {
  const h = await openSheet(() => ({ status: "optimal", values: [3], cells: ["A1"], objective: 3, points: 3 }));
  await clearDemo(h);
  const names = h.host.__EASYOFFICE_SHEET_NAMES__;
  await select(h, "B1");
  await act(h, "solver");
  get(h, "sheet-solver-vars").value = "A1";
  h.userClick(get(h, "btn-sheet-solver-ok"));
  await flushAsyncTurns(40);
  const own = names.getAll().find((d) => d.name === "solver_opt");
  assert.ok(own?.scope, "the solver saved its names with the sheet as scope");
  names.replaceAll([...names.getAll(), { name: "solver_cvg", scope: own.scope, refersTo: "=0.0001" }, { name: "solver_ver", scope: own.scope, refersTo: "=3" }], true);
  h.userClick(get(h, "btn-sheet-solver-result-ok"));
  await flushAsyncTurns(20);
  await act(h, "solver");
  h.userClick(get(h, "btn-sheet-solver-ok"));
  await flushAsyncTurns(40);
  const after = names.getAll().map((d) => d.name);
  assert.ok(after.includes("solver_cvg") && after.includes("solver_ver"), "unknown solver names stay: " + after.join(","));
  assert.ok(after.includes("solver_opt"));
});
