import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

test("PD-432: sheet real planner supports extended formatting (italic, underline, fill, color, numFmt), charts, and sorting", async () => {
  const { document, host } = await createWorkspaceHarness();
  switchModule(document, "SHEET");
  await flushAsyncTurns(10);

  const sc = host.__EASYOFFICE_SHEET_CONTROLLER__ || {
    snapshotDomSheetCells: () => ({}),
    getSelectionRange: () => ({ r1: 1, c1: 1, r2: 2, c2: 2 }),
  };
  const planner = host.__EASYOFFICE_COPILOT_REAL_SHEET__.createSheetPlanner({
    document,
    getActiveSheetName: () => "Sheet1",
    getSheetController: () => sc,
  });

  // Extended sheet.format support
  assert.equal(planner.supports({ op: "sheet.format", range: "A1:B2", bold: true, italic: true, fill: "#ffeb3b", color: "#112233", numFmt: "0.0%" }), 5);
  assert.equal(planner.supports({ op: "sheet.format", range: "A1:B2", fill: "not-a-color" }), 0, "invalid hex rejected Fail-Closed");
  assert.equal(planner.supports({ op: "sheet.format", range: "A1:B2", numFmt: "custom-weird" }), 0, "unsupported numFmt falls back cleanly");

  const fmtPlan = planner.plan({ op: "sheet.format", range: "A1:B2", italic: true, underline: true, fill: "#ffeb3b", color: "#112233", numFmt: "0%" });
  assert.ok(fmtPlan, "planFormat produced step sequence");
  const acts = fmtPlan.steps.map((s) => `${s.act}:${s.label}`);
  assert.ok(acts.some((a) => a.includes("기울임꼴")), "italic menu step present");
  assert.ok(acts.some((a) => a.includes("밑줄")), "underline menu step present");
  assert.ok(acts.some((a) => a.includes("채우기 색 선택")), "fill color step present");
  assert.ok(acts.some((a) => a.includes("글꼴 색 선택")), "font color step present");
  assert.ok(acts.some((a) => a.includes("표시 형식 (percent)")), "percent numFmt step present");

  // Plain integer "0" uses the 표시 형식 ▸ 숫자 submenu preset ("0"), while comma formats (#,##0 / #,##0.00)
  // drive #sheet-numfmt-dialog so the thousands separator and decimal precision match the requested code.
  assert.equal(planner.supports({ op: "sheet.format", range: "B2:B3", numFmt: "0" }), 1);
  const plainNumPlan = planner.plan({ op: "sheet.format", range: "B2:B3", numFmt: "0" });
  assert.ok(plainNumPlan.steps.some((s) => s.act === "click" && s.label === "표시 형식 (number)"));

  assert.equal(planner.supports({ op: "sheet.format", range: "B2:B3", numFmt: "#,##0" }), 1);
  assert.equal(planner.supports({ op: "sheet.format", range: "B2:B3", numFmt: "#,##0.00" }), 1);
  const commaPlan = planner.plan({ op: "sheet.format", range: "B2:B3", numFmt: "#,##0.00" });
  assert.ok(commaPlan, "comma numFmt plan produced");
  assert.ok(commaPlan.steps.some((s) => s.act === "click" && s.label === "셀 서식"));
  assert.ok(commaPlan.steps.some((s) => s.act === "setValue" && s.value === "#,##0.00"));
  assert.ok(commaPlan.steps.some((s) => s.act === "click" && s.label === "셀 서식 확인"));
  for (const step of commaPlan.steps) {
    if (typeof step.find === "function") {
      assert.ok(step.find(), `commaPlan step '${step.label}' must resolve a real DOM element`);
    }
  }

  // Chart creation support
  assert.equal(planner.supports({ op: "sheet.chart", range: "A1:B4", chartType: "column", title: "매출" }), 2);
  assert.equal(planner.supports({ op: "sheet.chart", range: "A1:B4", chartType: "invalid-kind" }), 0);
  const chartPlan = planner.plan({ op: "sheet.chart", range: "A1:B4", chartType: "line", title: "추이" });
  assert.ok(chartPlan, "planChart produced step sequence");
  assert.ok(chartPlan.steps.some((s) => s.act === "setValue" && s.value === "line"));
  assert.ok(chartPlan.steps.some((s) => s.act === "setValue" && s.value === "추이"));
  assert.ok(chartPlan.steps.some((s) => s.act === "click" && s.label === "차트 확인"));
  for (const step of chartPlan.steps) {
    if (step.label !== "차트 배치" && typeof step.find === "function") {
      assert.ok(step.find(), `chartPlan step '${step.label}' must resolve a real DOM element`);
    }
  }

  // Sort support
  assert.equal(planner.supports({ op: "sheet.sort_filter", action: "sort", range: "A1:C5", colOffset: 1, ascending: false }), 2);
  assert.equal(planner.supports({ op: "sheet.sort_filter", action: "filter", range: "A1:C5", query: "x" }), 0, "filter stays on internal path");
  const sortPlan = planner.plan({ op: "sheet.sort_filter", action: "sort", range: "A1:C5", colOffset: 2, ascending: false, hasHeader: true });
  assert.ok(sortPlan, "planSort produced step sequence");
  assert.ok(sortPlan.steps.some((s) => s.act === "setValue" && s.value === "3"));
  assert.ok(sortPlan.steps.some((s) => s.act === "setValue" && s.value === "desc"));
  assert.ok(sortPlan.steps.some((s) => s.act === "click" && s.label === "정렬 확인"));
  for (const step of sortPlan.steps) {
    if (step.label !== "정렬 기준 열" && step.label !== "정렬 순서" && typeof step.find === "function") {
      assert.ok(step.find(), `sortPlan step '${step.label}' must resolve a real DOM element`);
    }
  }
});

test("PD-432: embedded HWP real planner points at target paragraph and runs through bridge", async () => {
  const { document, host } = await createWorkspaceHarness();
  await flushAsyncTurns(6);

  const moved = [];
  const appliedOps = [];
  const fakeFrame = { getBoundingClientRect: () => ({ left: 100, top: 80, width: 600, height: 500, right: 700, bottom: 580 }) };
  const planner = host.__EASYOFFICE_COPILOT_REAL_TURN__.createEmbedHwpPlanner({
    hwpApi: {
      frame: () => fakeFrame,
      paragraphRect: async (index) => ({ left: 140, top: 120 + Number(index) * 24, width: 320, height: 20 }),
    },
    applyHwpOperations: async (ops) => {
      appliedOps.push(...ops);
      return { applied: true, locations: [] };
    },
  });

  const op = { op: "doc.replace_span", index: 2, search: "이전", replace: "이후" };
  assert.equal(planner.supports(op), 1);
  assert.equal(planner.supports({ op: "doc.replace_paragraphs", replacements: Array.from({ length: 13 }, (_, i) => ({ index: i, text: "x" })) }), 0, "over MAX_HWP_REAL_STEPS falls back");

  const runner = host.__EASYOFFICE_COPILOT_REAL__.createRealRunner({
    document,
    win: {
      ...host,
      setTimeout: (fn) => globalThis.setTimeout(fn, 0),
      clearTimeout: (id) => globalThis.clearTimeout(id),
    },
    createCursor: () => ({
      show() {}, hide() {}, destroy() {}, interrupt() {}, place() {}, press() {}, setCaret() {},
      setSelection() {},
      async moveTo(x, y) { moved.push({ x, y }); },
    }),
    createTypist: host.__EASYOFFICE_COPILOT_TYPING__.createTypist,
    captureSnapshot: () => ({}),
    restoreSnapshot: async () => {},
    planners: { HWP: planner },
  });

  const run = runner.run("HWP", [op]);
  const res = await run.done;
  assert.equal(res.completed, 1);
  assert.equal(res.rest.length, 0);
  assert.equal(appliedOps.length, 1);
  assert.equal(appliedOps[0].replace, "이후");
  assert.ok(moved.some((p) => p.x === 144 && p.y === 178), "cursor moved directly to embedded HWP paragraph rect");
});
