import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";

// 시트 핵심 `일부` 보강 묶음(PD-476) 종합 WebUI 시험:
// 1. 추적 화살표: 다른 시트 참조(점선 + 시트 아이콘), 오류 셀 빨간 선, 편집 뒤 자동 갱신
// 2. 데이터 테이블 `{=TABLE(행,열)}` 표시·수식 표시·자동 재계산(`auto` vs `autoNoTable` + F9)
// 3. 시나리오 병합(같은 통합 문서·외부 XLSX/ODS 디코드 + 상한 거부) · 시나리오 피벗 테이블 보고서
// 4. 해 찾기 옵션 대화상자(`solver_pre/cvg/itr/tol/scl`) 및 보고서(응답·민감도·한계)
// 5. 콤보 차트 계열 전체(세로 막대·꺾은선·영역) 및 보조 축 SVG·대화상자·저장
// 6. 스타일 전용 서식 대화상자(활성 셀/실행 취소 비오염) · 셀 스타일 병합 · `#BLOCKED!` 오류 검사

async function openSheet({ whatIf = () => ({}), decode = () => ({ sheets: [], cellStyles: [] }) } = {}) {
  const requests = [];
  const decodeRequests = [];
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: true, openTabs: [] });
      }
      if (command === "evaluate_sheet") {
        const body = JSON.parse(args.payload);
        if (body.sessionAction === "whatIf") {
          requests.push(body);
          return whatIf(body);
        }
        if (body.sessionAction === "structure") {
          return { session: "s1", formulas: [], changed: [], circular: false, merges: [], hiddenRows: [], hiddenCols: [], widths: [], rules: {} };
        }
        const changed = [];
        for (const edit of body.changes || body.edits || body.cells || []) {
          if (String(edit.value || "").includes("WEBSERVICE")) {
            changed.push({ sheet: edit.sheet || "Sheet1", cell: edit.cell, value: "#BLOCKED!" });
          }
        }
        return { session: "s1", changed, circular: false };
      }
      if (command === "convert_document_format") {
        const body = JSON.parse(args.payload);
        if (body.action === "decode") {
          decodeRequests.push(body);
          return decode(body);
        }
        return { status: "ok", content: "" };
      }
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns();
  harness.requests = requests;
  harness.decodeRequests = decodeRequests;
  return harness;
}

const get = (h, id) => h.document.getElementById(id);
const cellAt = (h, ref) => h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const act = async (h, name) => {
  h.userClick(h.document.querySelector(`.md-item[data-sheet-act="${name}"]`));
  await flushAsyncTurns(18);
};
const press = async (h, id) => {
  h.userClick(get(h, id));
  await flushAsyncTurns(40);
};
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
async function type(h, ref, text) {
  const td = cellAt(h, ref);
  assert.ok(td, "cell " + ref);
  td.focus();
  for (const ch of text) {
    const active = h.document.activeElement;
    active.dispatchEvent({ type: "keydown", key: ch, target: active });
    active.dispatchEvent({ type: "beforeinput", inputType: "insertText", data: ch, target: active });
    active.textContent += ch;
    active.dispatchEvent({ type: "input", inputType: "insertText", data: ch, target: active });
  }
  td.dispatchEvent({ type: "keydown", key: "Tab", target: td });
  await flushAsyncTurns(18);
}

test("PD-448 추적 화살표: 다른 시트 참조(점선+시트 아이콘), 오류 빨간 선(#BLOCKED! 포함), 편집 뒤 자동 갱신", async () => {
  const h = await openSheet();
  await clearDemo(h);
  const trace = h.host.__EASYOFFICE_SHEET_TRACE__;
  assert.equal(trace.isErrorValue("#BLOCKED!"), true);
  assert.equal(trace.isErrorValue("#CONNECT!"), true);
  assert.equal(trace.isErrorValue("#DIV/0!"), true);
  assert.equal(trace.isErrorValue("42"), false);

  const sheets = {
    Sheet1: {
      A1: { value: "10", formula: "" },
      B1: { value: "#DIV/0!", formula: "=A1/0" },
      C1: { value: "30", formula: "=Sheet2!A1+A1" },
      D1: { value: "#BLOCKED!", formula: "=C1" },
    },
    Sheet2: {
      A1: { value: "20", formula: "" },
    },
  };
  const refs = h.host.__EASYOFFICE_SHEET_REFS__;
  const baseArgs = { extent: { rows: 20, cols: 10 }, parseRef: refs.parseRef, refOf: refs.refOf, sheets };
  const precC1 = trace.trace({ ...baseArgs, map: sheets.Sheet1, sheetName: "Sheet1", at: { row: 1, col: 3 }, direction: "precedents", levels: 1 });
  assert.equal(precC1.arrows.length, 2);
  assert.equal(precC1.arrows.filter((a) => a.kind !== "external").length, 1);
  const extIn = precC1.arrows.find((a) => a.kind === "external");
  assert.ok(extIn);
  assert.deepEqual(extIn.refs, [{ sheet: "Sheet2", ref: "A1" }]);
  assert.equal(extIn.direction, "precedents");

  const depSheet2 = trace.trace({ ...baseArgs, map: sheets.Sheet2, sheetName: "Sheet2", at: { row: 1, col: 1 }, direction: "dependents", levels: 1 });
  const extOut = depSheet2.arrows.find((a) => a.kind === "external");
  assert.ok(extOut);
  assert.deepEqual(extOut.refs, [{ sheet: "Sheet1", ref: "C1" }]);
  assert.equal(extOut.direction, "dependents");

  const precErr = trace.trace({ ...baseArgs, map: sheets.Sheet1, sheetName: "Sheet1", at: { row: 1, col: 4 }, direction: "precedents", levels: 1 });
  assert.equal(precErr.arrows.length, 1);
  assert.equal(precErr.arrows[0].isError, true);

  // Live DOM: type a cross-sheet + local formula, trace precedents, then edit formula to change dependency and verify auto-refresh!
  await type(h, "A1", "10");
  await type(h, "B1", "20");
  await type(h, "C1", "=Sheet2!A1+A1");
  await select(h, "C1");
  await act(h, "trace-precedents");
  const svg = get(h, "sheet-trace-layer");
  assert.ok(svg, "trace overlay exists");
  assert.ok(svg.querySelectorAll(".sheet-trace-line").length >= 1, "local precedent line rendered");
  assert.ok(svg.querySelectorAll(".sheet-trace-external").length >= 1, "dashed cross-sheet line rendered");
  const icon = svg.querySelector(".sheet-trace-sheet-icon");
  assert.ok(icon, "miniature sheet icon rendered");
  assert.match(icon.getAttribute("data-external-refs") || "", /Sheet2!A1/);

  // Edit C1 to remove Sheet2!A1 and reference B1 instead -> trace must auto-refresh!
  await type(h, "C1", "=B1*2");
  await flushAsyncTurns(15);
  assert.equal(svg.querySelectorAll(".sheet-trace-external").length, 0, "external dashed line cleared after edit");
  assert.equal(svg.querySelectorAll(".sheet-trace-line").length, 1, "new local precedent arrow refreshed after edit");

  // Error check recognizes #BLOCKED! and #CONNECT! on formula cells
  await type(h, "E1", '=WEBSERVICE("https://example.com")');
  await select(h, "A1");
  await act(h, "error-check");
  assert.equal(get(h, "sheet-errcheck-dialog").open, true);
  assert.equal(get(h, "sheet-errcheck-kind").textContent, "#BLOCKED!");
  assert.ok(get(h, "sheet-errcheck-explain").textContent.length > 0);
  // Also verify red error trace arrow on E1 when tracing precedents of =E1
  await type(h, "F1", "=E1");
  await select(h, "F1");
  await act(h, "trace-precedents");
  assert.ok(svg.querySelectorAll(".sheet-trace-line.sheet-trace-error").length >= 1, "red error trace arrow rendered");
});

test("PD-464 데이터 테이블: {=TABLE(행,열)} 표시, 수식 표시, auto 자동 재계산 vs autoNoTable 건너뜀·F9 강제 계산", async () => {
  let factor = 2;
  const h = await openSheet({
    whatIf: (body) => {
      if (body.op === "dataTable") {
        return { top: 1, left: 1, rows: 2, cols: 1, evaluations: 2, values: [String(5 * factor), String(7 * factor)] };
      }
      return {};
    },
  });
  await clearDemo(h);
  await type(h, "A1", "1");
  await type(h, "A2", "5");
  await type(h, "A3", "7");
  await select(h, "A1:B3");
  await act(h, "data-table");
  get(h, "sheet-datatable-col").value = "A1";
  await press(h, "btn-sheet-datatable-ok");
  assert.equal(cellAt(h, "B2").textContent, "10");
  assert.equal(cellAt(h, "B3").textContent, "14");

  // Formula bar shows {=TABLE(,A1)} with spill-ghost styling
  await select(h, "B2");
  const bar = get(h, "formula-input");
  assert.equal(bar.value, "{=TABLE(,A1)}");
  assert.equal(bar.classList.contains("spill-ghost"), true);

  // Committing unchanged {=TABLE(,A1)} in formula bar must NOT overwrite B2 with literal string
  bar.dispatchEvent({ type: "keydown", key: "Enter", target: bar });
  await flushAsyncTurns(20);
  assert.equal(cellAt(h, "B2").textContent, "10");

  // Show formulas (`수식 표시`) renders {=TABLE(,A1)} in B2 while keeping raw value 10
  await act(h, "view-formulas");
  assert.equal(cellAt(h, "B2").textContent, "{=TABLE(,A1)}");
  assert.equal(cellAt(h, "B2").dataset.raw, "10");
  await act(h, "view-formulas");
  assert.equal(cellAt(h, "B2").textContent, "10");

  // Auto mode: editing an unrelated input triggers automatic data table recalc
  factor = 3;
  const beforeCount = h.requests.filter((r) => r.op === "dataTable").length;
  await type(h, "C1", "99");
  await flushAsyncTurns(25);
  assert.ok(h.requests.filter((r) => r.op === "dataTable").length > beforeCount, "auto mode recalculated data table");
  assert.equal(cellAt(h, "B2").textContent, "15");
  assert.equal(cellAt(h, "B3").textContent, "21");

  // autoNoTable mode: switching to autoNoTable must NOT trigger data table recalc; normal edit skips auto recalc; F9 recalculates it once
  const beforeSwitchNoTable = h.requests.filter((r) => r.op === "dataTable").length;
  await act(h, "calc-auto-no-table");
  assert.equal(h.requests.filter((r) => r.op === "dataTable").length, beforeSwitchNoTable, "switching to autoNoTable must not recalculate data tables");
  factor = 4;
  const noTableCount = h.requests.filter((r) => r.op === "dataTable").length;
  await type(h, "C2", "88");
  await flushAsyncTurns(20);
  assert.equal(h.requests.filter((r) => r.op === "dataTable").length, noTableCount, "autoNoTable skipped auto recalc");
  assert.equal(cellAt(h, "B2").textContent, "15");

  await act(h, "calc-now");
  await flushAsyncTurns(25);
  assert.equal(h.requests.filter((r) => r.op === "dataTable").length - noTableCount, 1, "F9 recalculates data table exactly once");
  assert.equal(cellAt(h, "B2").textContent, "20");
  assert.equal(cellAt(h, "B3").textContent, "28");

  // Manual mode + F9: dependent formula must ALSO be recalculated once and without adding an empty undo step
  await type(h, "D1", "=SUM(B2:B3)");
  await act(h, "calc-manual");
  factor = 5;
  const calcCountBefore = h.requests.filter((r) => r.op === "dataTable").length;
  await act(h, "calc-now");
  await flushAsyncTurns(30);
  assert.equal(h.requests.filter((r) => r.op === "dataTable").length - calcCountBefore, 1, "manual mode F9 recalculated data table once");
  assert.equal(cellAt(h, "B2").textContent, "25");
  assert.equal(cellAt(h, "B3").textContent, "35");
  assert.equal(get(h, "status-sheet-calc")?.textContent?.includes("계산 필요") ?? false, false, "F9 forwarded force and did not leave manual pending");

  // Shift+F9 (`calc-sheet`) also recalculates data table exactly once without adding an empty undo step
  factor = 6;
  const sheetCalcBefore = h.requests.filter((r) => r.op === "dataTable").length;
  await act(h, "calc-sheet");
  await flushAsyncTurns(30);
  assert.equal(h.requests.filter((r) => r.op === "dataTable").length - sheetCalcBefore, 1, "Shift+F9 recalculated data table once");
  assert.equal(cellAt(h, "B2").textContent, "30");
  assert.equal(cellAt(h, "B3").textContent, "42");

  // F9 / Shift+F9 must NOT have pushed an empty undo entry (Undo should undo `calc-manual`, not a bogus data-table recalc step)
  const undoBtn = h.document.querySelector('.md-item[data-studio-menu-cmd="studio-undo"]');
  assert.ok(undoBtn, "undo menu item exists");
  h.userClick(undoBtn);
  await flushAsyncTurns(20);
  assert.equal(h.host.__EASYOFFICE_SHEET_CALC_OPTIONS__.mode(), "autoNoTable", "Undo reverted calc-manual directly without empty F9 data-table undo step");
});

test("PD-464 시나리오 병합(같은 통합 문서·외부 파일·Fail-Closed) 및 시나리오 피벗 테이블 보고서", async () => {
  const h = await openSheet({
    whatIf: (body) => {
      if (body.op === "scenarioSummary") {
        return {
          current: ["100"],
          scenarios: body.scenarios.map((s) => [String(Number(s.changes[0]?.value || 0) * 2)]),
        };
      }
      return {};
    },
    decode: (body) => {
      if (String(body.fileName || "").includes("corrupt")) {
        return { status: "ERROR", error: "손상된 통합 문서" };
      }
      if (String(body.fileName || "").includes("empty-reply")) {
        return {};
      }
      if (String(body.fileName || "").includes("zero-sheets")) {
        return { status: "OK", module: "SHEET", sheets: [] };
      }
      return {
        status: "OK",
        module: "SHEET",
        sheets: [
          {
            name: "외부시트",
            whatIf: {
              scenarios: [
                { name: "외부안", user: "qa", comment: "외부", locked: false, hidden: false, cells: [{ ref: "A1", value: "90" }] },
                { name: "기준", user: "qa", comment: "긴".repeat(300), locked: false, hidden: false, cells: [{ ref: "A1", value: "95" }] },
              ],
            },
          },
        ],
      };
    },
  });
  await clearDemo(h);
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  // Seed Sheet1 with "기준", insert Sheet2 with "기준" (name collision!) and "낙관"
  layout.setWhatIf("Sheet1", {
    scenarios: [{ name: "기준", user: "", comment: "", locked: false, hidden: false, cells: [{ ref: "A1", value: "50" }] }],
    dataTables: [],
  });
  await act(h, "tab-insert");
  const inserted = h.document.querySelector(".sheet-tab-btn.active")?.dataset?.sheetTab || "Sheet2";
  layout.setWhatIf(inserted, {
    scenarios: [
      { name: "기준", user: "", comment: "", locked: false, hidden: false, cells: [{ ref: "A1", value: "60" }] },
      { name: "낙관", user: "", comment: "", locked: false, hidden: false, cells: [{ ref: "A1", value: "80" }] },
    ],
    dataTables: [],
  });
  // Switch back to Sheet1 and merge from the inserted sheet
  h.userClick(h.document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet1"]'));
  await flushAsyncTurns(15);
  await act(h, "scenario-manager");
  await press(h, "btn-sheet-scenario-merge");
  assert.equal(get(h, "sheet-scenario-merge-dialog").open, true);
  const mergeSel = get(h, "sheet-scenario-merge-sheet");
  assert.deepEqual([...mergeSel.querySelectorAll("option")].map((o) => o.value), [inserted]);
  mergeSel.value = inserted;
  await press(h, "btn-sheet-scenario-merge-ok");
  const merged = layout.whatIfOf("Sheet1").scenarios;
  assert.equal(merged.length, 3);
  assert.deepEqual(merged.map((s) => s.name), ["기준", `기준 (${inserted})`, "낙관"]);

  // External file merge via file input (first reject wrong ext Fail-Closed, then decode .ods)
  await press(h, "btn-sheet-scenario-merge");
  assert.deepEqual([...mergeSel.querySelectorAll("option")].map((o) => o.value), [inserted]);
  const fileInput = get(h, "sheet-scenario-merge-file");
  fileInput.files = [{ name: "bad.txt", size: 4, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4]).buffer }];
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(15);
  assert.match(get(h, "sheet-scenario-merge-status").textContent, /XLSX 또는 ODS/);

  fileInput.files = [{ name: "corrupt.ods", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(15);
  assert.match(get(h, "sheet-scenario-merge-status").textContent, /손상된 통합 문서/);

  fileInput.files = [{ name: "empty-reply.ods", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(15);
  assert.match(get(h, "sheet-scenario-merge-status").textContent, /읽지 못했습니다/);

  fileInput.files = [{ name: "ext.ods", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(20);
  assert.equal(h.decodeRequests.length, 3);
  assert.deepEqual([...mergeSel.querySelectorAll("option")].map((o) => o.value), ["외부시트"], "external file replaces existing <option> list");
  assert.equal(mergeSel.parentElement?.querySelector?.(".custom-select-value")?.textContent, "외부시트 (2개)");
  assert.equal(mergeSel.value, "외부시트");

  // External file with 0 sheets -> clears <option> list and custom-select trigger label, then current workbook restores
  fileInput.files = [{ name: "zero-sheets.ods", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(20);
  assert.deepEqual([...mergeSel.querySelectorAll("option")].map((o) => o.value), [], "0-sheet external file clears <option> list");
  assert.equal(mergeSel.parentElement?.querySelector?.(".custom-select-value")?.textContent, "", "0-sheet external file clears custom-select label");
  assert.equal(mergeSel.value, "");

  // Switch back to current workbook -> <option> list must replace back, then reload external file
  await press(h, "btn-sheet-scenario-merge-current");
  assert.deepEqual([...mergeSel.querySelectorAll("option")].map((o) => o.value), [inserted], "switching back to current workbook replaces <option> list");
  assert.equal(mergeSel.parentElement?.querySelector?.(".custom-select-value")?.textContent, `${inserted} (2개)`);
  fileInput.files = [{ name: "ext.ods", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(20);
  assert.deepEqual([...mergeSel.querySelectorAll("option")].map((o) => o.value), ["외부시트"]);
  await press(h, "btn-sheet-scenario-merge-ok");
  assert.equal(layout.whatIfOf("Sheet1").scenarios.length, 5);
  const clamped = layout.whatIfOf("Sheet1").scenarios[4];
  assert.ok([...clamped.comment].length <= 255, "external comment clamped to 255 chars");
  assert.ok([...clamped.name].length <= 255, "unique scenario name clamped to 255 chars");

  // Generate Scenario Pivot Table Report
  await press(h, "btn-sheet-scenario-summary");
  assert.equal(get(h, "sheet-scenario-summary-dialog").open, true);
  get(h, "sheet-scenario-type-summary").checked = false;
  get(h, "sheet-scenario-type-pivot").checked = true;
  get(h, "sheet-scenario-results").value = "B1";
  await press(h, "btn-sheet-scenario-summary-ok");
  const activeTab = h.document.querySelector(".sheet-tab-btn.active")?.dataset?.sheetTab;
  assert.equal(activeTab, "시나리오 피벗 테이블");
  assert.equal(cellAt(h, "A1").textContent, "변경 셀");
  assert.equal(cellAt(h, "A4").textContent, "시나리오");
  assert.equal(cellAt(h, "B4").textContent, "$B$1");
  assert.equal(cellAt(h, "A5").textContent, "기준");
  assert.equal(cellAt(h, "B5").textContent, "100");
  assert.equal(cellAt(h, "A10").textContent, "총합계");
  assert.equal(cellAt(h, "B10").dataset.formula, "=SUM(B5:B9)");
});

test("PD-464 해 찾기 옵션 대화상자(solver_pre/cvg/itr/tol/scl)와 응답·민감도·한계 보고서 생성", async () => {
  const h = await openSheet({
    whatIf: (body) => {
      if (body.op === "solve") {
        return {
          status: "optimal",
          points: 6,
          objective: 11,
          cells: ["A1", "A2"],
          values: [3, 1],
          report: {
            objectiveCell: "B1",
            initialObjective: 0,
            finalObjective: 11,
            variables: [
              { cell: "A1", initial: 0, final: 3, integer: false, objCoef: 3, reducedCost: 0, lowerLimit: 0, lowerObj: 2, upperLimit: 3, upperObj: 11 },
              { cell: "A2", initial: 0, final: 1, integer: false, objCoef: 2, reducedCost: 0, lowerLimit: 0, lowerObj: 9, upperLimit: 1, upperObj: 11 },
            ],
            constraints: [
              { cell: "C1", value: 4, rel: "<=", rhs: 4, binding: true, slack: 0, shadowPrice: 2 },
            ],
          },
        };
      }
      return {};
    },
  });
  await clearDemo(h);
  await act(h, "solver");
  get(h, "sheet-solver-objective").value = "B1";
  get(h, "sheet-solver-vars").value = "A1:A2";
  get(h, "sheet-solver-method").value = "lp";

  // Open Options dialog, reject bad precision Fail-Closed, then save valid options
  await press(h, "btn-sheet-solver-options");
  assert.equal(get(h, "sheet-solver-options-dialog").open, true);
  get(h, "sheet-solver-opt-precision").value = "0";
  await press(h, "btn-sheet-solver-options-ok");
  assert.equal(get(h, "sheet-solver-options-dialog").open, true);
  assert.match(get(h, "sheet-solver-options-status").textContent, /정밀도/);

  get(h, "sheet-solver-opt-precision").value = "0.00001";
  get(h, "sheet-solver-opt-convergence").value = "0.0005";
  get(h, "sheet-solver-opt-iterations").value = "250";
  get(h, "sheet-solver-opt-int-tol").value = "2";
  get(h, "sheet-solver-opt-autoscale").checked = true;
  await press(h, "btn-sheet-solver-options-ok");
  assert.equal(get(h, "sheet-solver-options-dialog").open, false);

  await press(h, "btn-sheet-solver-ok");
  const solveReq = h.requests.find((r) => r.op === "solve");
  assert.ok(solveReq);
  assert.equal(solveReq.includeReport, true);
  assert.deepEqual(solveReq.options, {
    precision: 0.00001,
    convergence: 0.0005,
    maxIterations: 250,
    integerTolerance: 0.02,
    autoScaling: true,
  });

  // Verify defined names saved solver_pre/cvg/itr/tol/scl
  const defs = new Map(h.host.__EASYOFFICE_SHEET_NAMES__.getAll().map((d) => [d.name, d.refersTo]));
  assert.equal(defs.get("solver_pre"), "=0.00001");
  assert.equal(defs.get("solver_itr"), "=250");
  assert.equal(defs.get("solver_scl"), "=1");

  // Select all 3 reports in result dialog and accept
  assert.equal(get(h, "sheet-solver-result-dialog").open, true);
  get(h, "sheet-solver-rep-answer").checked = true;
  get(h, "sheet-solver-rep-sensitivity").checked = true;
  get(h, "sheet-solver-rep-limits").checked = true;
  await press(h, "btn-sheet-solver-result-ok");

  const tabs = [...h.document.querySelectorAll(".sheet-tab-btn[data-sheet-tab]")].map((el) => el.dataset.sheetTab);
  assert.ok(tabs.includes("응답 보고서 1"), "answer report sheet created: " + tabs);
  assert.ok(tabs.includes("민감도 보고서 1"), "sensitivity report sheet created: " + tabs);
  assert.ok(tabs.includes("한계 보고서 1"), "limits report sheet created: " + tabs);

  // Non-finite solver values serialized as JSON null must NOT overwrite cells with literal "null"
  const hNull = await openSheet({
    whatIf: (body) => (body.op === "solve" ? { status: "limit", points: 2, objective: null, cells: ["A1", "A2"], values: [null, 2.5] } : {}),
  });
  await clearDemo(hNull);
  await type(hNull, "A1", "42");
  await type(hNull, "A2", "7");
  await act(hNull, "solver");
  get(hNull, "sheet-solver-objective").value = "B1";
  get(hNull, "sheet-solver-vars").value = "A1:A2";
  await press(hNull, "btn-sheet-solver-ok");
  assert.equal(get(hNull, "sheet-solver-result-dialog").open, true);
  await press(hNull, "btn-sheet-solver-result-ok");
  assert.equal(cellAt(hNull, "A1").textContent, "42", "null solver value must not overwrite A1 with literal 'null'");
  assert.equal(cellAt(hNull, "A2").textContent, "2.5", "finite solver value must still be written to A2");
});

test("PD-402/404 콤보 차트: 계열 전체 유형(세로 막대·영역·꺾은선) 및 보조 축 대화상자·SVG·재열기", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await type(h, "A1", "월");
  await type(h, "B1", "매출");
  await type(h, "C1", "누적");
  await type(h, "D1", "이익률");
  await type(h, "A2", "1월");
  await type(h, "B2", "100");
  await type(h, "C2", "100");
  await type(h, "D2", "0.4");
  await type(h, "A3", "2월");
  await type(h, "B3", "150");
  await type(h, "C3", "250");
  await type(h, "D3", "0.5");

  await select(h, "A1:D3");
  h.host.__EASYOFFICE_SHEET_CHART_UI__.openChartDialog();
  await flushAsyncTurns(10);
  const typeSel = get(h, "sheet-chart-type");
  typeSel.value = "combo";
  typeSel.dispatchEvent({ type: "change", target: typeSel });
  await flushAsyncTurns(10);
  assert.equal(get(h, "sheet-chart-combo-wrap").hidden, false);
  const comboSelects = [...get(h, "sheet-chart-combo-list").querySelectorAll("select[data-combo-kind]")];
  assert.equal(comboSelects.length, 3);
  for (const sel of comboSelects) {
    assert.equal(sel.classList.contains("native-select-hidden"), true, "combo kind select must be enhanced with custom-select");
    assert.equal(sel.parentElement?.classList?.contains("custom-select"), true, "combo kind select wrapped in .custom-select");
    assert.ok(sel.parentElement?.querySelector?.(".custom-select-trigger"), "combo kind custom-select trigger exists");
  }
  assert.equal(comboSelects[0].parentElement.querySelector(".custom-select-value")?.textContent, "세로 막대형");
  assert.equal(comboSelects[1].parentElement.querySelector(".custom-select-value")?.textContent, "꺾은선형");

  // Opening a combo custom-select and triggering re-render must close the detached custom-select cleanly
  const firstComboRoot = comboSelects[0].parentElement;
  h.host.__EASYOFFICE_CUSTOM_SELECT__.openCustomSelect(comboSelects[0]);
  assert.equal(firstComboRoot.classList.contains("open"), true, "combo custom-select opened");
  get(h, "sheet-chart-range").dispatchEvent({ type: "change", target: get(h, "sheet-chart-range") });
  await flushAsyncTurns(5);
  assert.equal(firstComboRoot.classList.contains("open"), false, "re-rendering combo rows must close previously open custom-select");

  // Series 0: column primary, Series 1: area primary, Series 2: line secondary
  get(h, "sheet-chart-combo-kind-0").value = "column";
  get(h, "sheet-chart-combo-kind-1").value = "area";
  get(h, "sheet-chart-combo-kind-2").value = "line";
  get(h, "sheet-chart-combo-sec-2").checked = true;
  await press(h, "btn-sheet-chart-ok");

  const charts = h.host.__EASYOFFICE_SHEET_LAYOUT__.chartsOf("Sheet1");
  assert.equal(charts.length, 1);
  assert.deepEqual(charts[0].comboSeries, [
    { kind: "column", secondaryAxis: false },
    { kind: "area", secondaryAxis: false },
    { kind: "line", secondaryAxis: true },
  ]);
  const layer = get(h, "sheet-chart-layer");
  assert.ok(layer.querySelector(".eo-chart-bar"), "column bars rendered");
  assert.ok(layer.querySelector(".eo-chart-area"), "area path rendered");
  assert.ok(layer.querySelector(".eo-chart-line"), "line path rendered");
  assert.ok(layer.querySelector(".eo-chart-axis-secondary"), "secondary Y axis rendered");
  assert.ok(layer.querySelector(".eo-chart-tick-secondary"), "secondary Y ticks rendered");

  // Reopen edit dialog -> comboSeries restored
  h.host.__EASYOFFICE_SHEET_CHART_UI__.openChartDialog(charts[0].id);
  await flushAsyncTurns(10);
  assert.equal(get(h, "sheet-chart-combo-kind-1").value, "area");
  assert.equal(get(h, "sheet-chart-combo-sec-2").checked, true);
});

test("PD-404 스타일 전용 서식 대화상자(활성 셀·실행 취소 비오염) 및 셀 스타일 병합(덮어쓰기·Fail-Closed)", async () => {
  const h = await openSheet({
    decode: (body) => {
      if (String(body.fileName || "").includes("corrupt")) {
        return { status: "ERROR", error: "암호화된 파일" };
      }
      return {
        status: "OK",
        module: "SHEET",
        cellStyles: [
          { name: "외부강조", parts: 63, style: { fill: "d9e1f2", fontColor: "1f4e78", bold: true } },
          { name: "커스텀1", parts: 63, style: { fill: "fce4d6" } },
        ],
      };
    },
  });
  await clearDemo(h);
  await type(h, "A1", "1234");
  await select(h, "A1");
  const beforeStyle = cellAt(h, "A1")._st ? { ...cellAt(h, "A1")._st } : null;

  // Open Cell Styles -> New Style -> Format… -> set number format & cancel style dialog -> A1 must NEVER be touched!
  await act(h, "cell-styles");
  await press(h, "btn-sheet-cellstyle-new");
  get(h, "sheet-newcellstyle-name").value = "전용스타일";
  await press(h, "btn-sheet-newcellstyle-format");
  assert.equal(get(h, "sheet-numfmt-dialog").open, true);
  assert.equal(get(h, "sheet-align-merge").disabled, true, "merge cells disabled in style mode");
  get(h, "sheet-numfmt-code").value = "#,##0";
  await press(h, "btn-sheet-numfmt-apply");
  assert.equal(get(h, "sheet-numfmt-dialog").open, false);
  // Active cell A1 must remain completely untouched before 스타일 dialog is confirmed!
  assert.deepEqual(cellAt(h, "A1")._st ? { ...cellAt(h, "A1")._st } : null, beforeStyle);

  // Now confirm 새 셀 스타일 -> style is defined with numFmt "#,##0" and applied to A1
  await press(h, "btn-sheet-newcellstyle-ok");
  const styleList = h.host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__;
  const created = styleList.get("전용스타일");
  assert.ok(created, "custom style created");
  assert.equal(styleList.fromWire(created.style).numFmt, "#,##0");

  // Pre-seed "커스텀1" to verify overwrite=false keeps existing and overwrite=true replaces it
  styleList.define({ name: "커스텀1", parts: 63, style: { fill: "00ff00" } });
  await act(h, "cell-styles");
  await press(h, "btn-sheet-cellstyle-merge");
  assert.equal(get(h, "sheet-cellstyle-merge-dialog").open, true);

  // Reject wrong extension Fail-Closed
  const mergeFile = get(h, "sheet-cellstyle-merge-file");
  mergeFile.files = [{ name: "bad.csv", size: 4, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4]).buffer }];
  mergeFile.dispatchEvent({ type: "change", target: mergeFile });
  await flushAsyncTurns(15);
  assert.match(get(h, "sheet-cellstyle-merge-status").textContent, /XLSX 또는 ODS/);

  // Corrupt/encrypted file fails closed with error message
  mergeFile.files = [{ name: "corrupt.xlsx", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  mergeFile.dispatchEvent({ type: "change", target: mergeFile });
  await flushAsyncTurns(15);
  assert.match(get(h, "sheet-cellstyle-merge-status").textContent, /암호화된 파일/);

  // Decode valid .xlsx with overwrite=false -> adds 외부강조, keeps 커스텀1 fill "00ff00"
  mergeFile.files = [{ name: "styles.xlsx", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  mergeFile.dispatchEvent({ type: "change", target: mergeFile });
  await flushAsyncTurns(20);
  await press(h, "btn-sheet-cellstyle-merge-ok");
  assert.ok(styleList.get("외부강조"), "merged external style");
  assert.equal(styleList.fromWire(styleList.get("커스텀1").style).fill, "00ff00", "overwrite=false preserved existing style");

  // Decode again with overwrite=true -> overwrites 커스텀1 fill to "fce4d6"
  await press(h, "btn-sheet-cellstyle-merge");
  mergeFile.files = [{ name: "styles.xlsx", size: 8, arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]).buffer }];
  mergeFile.dispatchEvent({ type: "change", target: mergeFile });
  await flushAsyncTurns(20);
  get(h, "sheet-cellstyle-merge-overwrite").checked = true;
  await press(h, "btn-sheet-cellstyle-merge-ok");
  assert.equal(styleList.fromWire(styleList.get("커스텀1").style).fill, "fce4d6", "overwrite=true updated existing style");
});
