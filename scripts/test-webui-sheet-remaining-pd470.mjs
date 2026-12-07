import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";

// Stage 4 remaining 7 spreadsheet features (PD-470):
// 1. 페이지 레이아웃 보기 (`view-page-layout` / `view-normal` / `view-page-break-preview`)
// 2. 페이지 배경 (`page-background` / `page-background-clear`)
// 3. 수식 삽입 (`insert-equation`, floating shape `mathOmml` + MathML + edit)
// 4. 테마 (`sheet-theme`, workbookTheme + defaultFont + chart recolor + 1-step undo)
// 5. 피벗 차트 (`insert-pivot-chart`, linked `pivotSource` + auto-sync on pivot update)
// 6. 예측 시트 (`forecast-sheet`, new sheet + FORECAST.ETS/CONFINT/STAT formulas + chart + undo)
// 7. 데이터 분석 (`data-analysis`, Analysis ToolPak IPC + new sheet / range output + chart + undo)

const TINY_PNG_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";
const SAMPLE_OMML =
  "<m:oMath><m:r><m:t>x</m:t></m:r><m:r><m:t>=</m:t></m:r><m:r><m:t>1</m:t></m:r></m:oMath>";

async function openSheet(answers = () => ({ status: "ok" })) {
  const requests = [];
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
          return answers(body);
        }
        if (body.sessionAction === "structure") {
          return { session: "s1", formulas: [], changed: [], circular: false, merges: [], hiddenRows: [], hiddenCols: [], widths: [], rules: {} };
        }
        return { session: "s1", changed: [], circular: false };
      }
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns(15);
  harness.requests = requests;
  return harness;
}

const get = (h, id) => h.document.getElementById(id);
const act = async (h, name) => {
  h.userClick(h.document.querySelector(`.md-item[data-sheet-act="${name}"]`));
  await flushAsyncTurns(20);
};
const undo = async (h) => {
  h.userClick(h.document.querySelector('[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(25);
};
const redo = async (h) => {
  h.userClick(h.document.querySelector('[data-studio-menu-cmd="studio-redo"]'));
  await flushAsyncTurns(25);
};

test("페이지 레이아웃 보기: toggles per-sheet view mode, persists in viewState & save payload, and shows layout bar", async () => {
  const h = await openSheet();
  const win = h.document.defaultView;
  const pane = get(h, "pane-sheet");
  const bar = get(h, "sheet-page-layout-bar");
  assert.equal(bar.hidden, true);
  assert.equal(win.__EASYOFFICE_SHEET_VIEW_STATE__.viewMode("Sheet1"), "normal");

  await act(h, "view-page-layout");
  assert.equal(pane.dataset.pageLayout, "on");
  assert.equal(pane.dataset.pageBreakPreview, "");
  assert.equal(bar.hidden, false);
  assert.equal(win.__EASYOFFICE_SHEET_VIEW_STATE__.viewMode("Sheet1"), "pageLayout");
  assert.equal(
    h.document.querySelector('.md-item[data-sheet-act="view-page-layout"]').getAttribute("aria-checked"),
    "true"
  );

  // Verify save payload carries view.mode = "pageLayout"
  const payload = win.__EASYOFFICE_SAVE_PAYLOAD__.buildSheetsPayload(
    ["Sheet1"],
    { Sheet1: {} },
    {},
    {},
    win.__EASYOFFICE_SHEET_LAYOUT__.getAll()
  );
  assert.equal(payload[0].view?.mode, "pageLayout");

  // Switch to page break preview, then back to normal via bar button
  await act(h, "view-page-break-preview");
  assert.equal(pane.dataset.pageBreakPreview, "on");
  assert.equal(pane.dataset.pageLayout, "");
  assert.equal(bar.hidden, true);

  await act(h, "view-page-layout");
  assert.equal(bar.hidden, false);
  h.userClick(get(h, "btn-sheet-pl-normal"));
  await flushAsyncTurns(15);
  assert.equal(pane.dataset.pageLayout, "");
  assert.equal(bar.hidden, true);
  assert.equal(win.__EASYOFFICE_SHEET_VIEW_STATE__.viewMode("Sheet1"), "normal");

  // Fail-closed: unknown view mode in JSON drops to normal
  win.__EASYOFFICE_SHEET_VIEW_STATE__.set("Sheet1", { mode: "maliciousMode" });
  assert.equal(win.__EASYOFFICE_SHEET_VIEW_STATE__.viewMode("Sheet1"), "normal");
});

test("페이지 배경: sets PNG background, expands in save payload, enforces hostile/protection guards, and undoes/redoes", async () => {
  const h = await openSheet();
  const win = h.document.defaultView;
  const bgApi = win.__EASYOFFICE_SHEET_BG__;
  const layoutApi = win.__EASYOFFICE_SHEET_LAYOUT__;

  // Reject hostile non-image data fail-closed
  const bad = await bgApi.setBackground("Sheet1", { mime: "image/png", data: "bm90LWEtcG5n" });
  assert.equal(bad.ok, false);
  assert.equal(layoutApi.backgroundOf("Sheet1"), null);

  // Set valid 1x1 PNG background
  const ok = await bgApi.setBackground("Sheet1", { mime: "image/png", data: TINY_PNG_B64 });
  assert.equal(ok.ok, true);
  await flushAsyncTurns(15);
  assert.ok(layoutApi.backgroundOf("Sheet1"));
  assert.equal(get(h, "sheet-bg-layer").hidden, false);
  assert.equal(get(h, "pane-sheet").dataset.hasBg, "on");

  // Save payload expands background imageId -> { mime, data }
  const saved = win.__EASYOFFICE_SAVE_PAYLOAD__.buildSheetsPayload(
    ["Sheet1"],
    { Sheet1: {} },
    {},
    {},
    layoutApi.getAll()
  );
  assert.equal(saved[0].background?.mime, "image/png");
  assert.equal(saved[0].background?.data, TINY_PNG_B64);

  // Undo removes background, redo restores it
  await undo(h);
  assert.equal(layoutApi.backgroundOf("Sheet1"), null);
  assert.equal(get(h, "sheet-bg-layer").hidden, true);
  await redo(h);
  assert.ok(layoutApi.backgroundOf("Sheet1"));
  assert.equal(get(h, "sheet-bg-layer").hidden, false);

  // Clear action removes background
  await act(h, "page-background-clear");
  assert.equal(layoutApi.backgroundOf("Sheet1"), null);

  // Protected sheet blocks background mutation
  layoutApi.setProtect("Sheet1", { on: true, deny: ["objects"] });
  const blocked = await bgApi.setBackground("Sheet1", { mime: "image/png", data: TINY_PNG_B64 });
  assert.equal(blocked.ok, false);
});

test("수식 삽입: inserts OMML equation shape, renders MathML, rejects oversized/invalid OMML, edits & undoes", async () => {
  const h = await openSheet();
  const win = h.document.defaultView;
  const eqApi = win.__EASYOFFICE_SHEET_EQUATION__;
  const layoutApi = win.__EASYOFFICE_SHEET_LAYOUT__;

  // Reject malformed and oversized OMML fail-closed
  const bad1 = await eqApi.insertEquationOmml("<script>alert(1)</script>", "bad");
  assert.equal(bad1.ok, false);
  const bad2 = await eqApi.insertEquationOmml("<m:oMath>" + "a".repeat(33000) + "</m:oMath>", "huge");
  assert.equal(bad2.ok, false);
  assert.equal(layoutApi.shapesOf("Sheet1").length, 0);

  // Insert valid OMML equation
  const res = await eqApi.insertEquationOmml(SAMPLE_OMML, "x = 1");
  await flushAsyncTurns(15);
  assert.equal(res.ok, true);
  const shapes = layoutApi.shapesOf("Sheet1");
  assert.equal(shapes.length, 1);
  assert.equal(shapes[0].mathOmml, SAMPLE_OMML);
  const card = h.document.querySelector('#sheet-shape-layer .sheet-shape-card[data-shape-math="1"]');
  assert.ok(card, "equation card rendered with data-shape-math=1");

  // Update equation OMML
  const updatedOmml = "<m:oMath><m:r><m:t>y</m:t></m:r><m:r><m:t>=</m:t></m:r><m:r><m:t>2</m:t></m:r></m:oMath>";
  const changed = await eqApi.updateEquationOmml(shapes[0].id, updatedOmml, "y = 2");
  await flushAsyncTurns(15);
  assert.equal(changed, true);
  assert.equal(layoutApi.shapesOf("Sheet1")[0].mathOmml, updatedOmml);

  // Undo restores previous OMML, second undo removes shape
  await undo(h);
  assert.equal(layoutApi.shapesOf("Sheet1")[0].mathOmml, SAMPLE_OMML);
  await undo(h);
  assert.equal(layoutApi.shapesOf("Sheet1").length, 0);
});

test("테마: applies coordinated color+font theme, updates chart palette, and undoes in one step", async () => {
  const h = await openSheet();
  const win = h.document.defaultView;
  const tableStyle = win.__EASYOFFICE_SHEET_TABLE_STYLE__;
  const defaultFont = win.__EASYOFFICE_SHEET_DEFAULT_FONT__;
  const chartData = win.__EASYOFFICE_SHEET_CHART_DATA__;

  assert.equal(tableStyle.getTheme(), null);
  assert.equal(defaultFont.get(), null);
  assert.equal(chartData.seriesColor(0), "#4472c4");

  await act(h, "sheet-theme");
  const dlg = get(h, "sheet-theme-dialog");
  assert.equal(dlg.open, true);
  get(h, "sheet-theme-preset").value = "facet";
  get(h, "sheet-theme-preset").dispatchEvent({ type: "change", target: get(h, "sheet-theme-preset") });
  h.userClick(get(h, "btn-sheet-theme-ok"));
  await flushAsyncTurns(25);

  assert.equal(dlg.open, false);
  assert.equal(tableStyle.themeColors()[4], "90c226");
  assert.equal(defaultFont.get()?.name, "Noto Sans KR");
  assert.equal(chartData.seriesColor(0), "#90c226");

  // 1-step undo restores BOTH workbookTheme and defaultFont
  await undo(h);
  assert.equal(tableStyle.getTheme(), null);
  assert.equal(defaultFont.get(), null);
  assert.equal(chartData.seriesColor(0), "#4472c4");
});

test("피벗 차트: links chart via pivotSource, renders badge, auto-syncs on pivot resize, and undoes", async () => {
  const h = await openSheet();
  const win = h.document.defaultView;
  const layoutApi = win.__EASYOFFICE_SHEET_LAYOUT__;
  const pchartApi = win.__EASYOFFICE_SHEET_PIVOT_CHART__;

  layoutApi.setPivots("Sheet1", [
    {
      name: "PivotTable1",
      cacheId: 1,
      sourceSheet: "Sheet1",
      sourceRange: "A1:B4",
      hasHeader: true,
      location: "D1:E4",
      fieldNames: ["항목", "매출"],
      rowFields: [0],
      colFields: [],
      filterFields: [],
      valueFields: [{ col: 1, agg: "sum", label: "합계: 매출" }],
      filters: [],
      slicers: [],
    },
  ]);
  await flushAsyncTurns(10);

  await act(h, "insert-pivot-chart");
  assert.equal(get(h, "sheet-pivot-chart-dialog").open, true);
  h.userClick(get(h, "btn-sheet-pchart-ok"));
  await flushAsyncTurns(25);

  const charts = layoutApi.chartsOf("Sheet1");
  assert.equal(charts.length, 1);
  assert.equal(charts[0].pivotSource, "PivotTable1");
  assert.equal(charts[0].dataRange, "Sheet1!$D$1:$E$3");
  const badge = h.document.querySelector(".sheet-pivot-chart-badge");
  assert.ok(badge);
  assert.equal(badge.dataset.pivotSource, "PivotTable1");

  // Simulate pivot refresh expanding its range D1:E4 -> D1:E6
  const updatedPivot = { ...layoutApi.pivotsOf("Sheet1")[0], location: "D1:E6" };
  layoutApi.setPivots("Sheet1", [updatedPivot]);
  pchartApi.syncLinkedCharts();
  await flushAsyncTurns(10);
  assert.equal(layoutApi.chartsOf("Sheet1")[0].dataRange, "Sheet1!$D$1:$E$5");

  // Undo removes pivot chart cleanly
  await undo(h);
  assert.equal(layoutApi.chartsOf("Sheet1").length, 0);
});

test("예측 시트: creates new sheet with FORECAST.ETS/CONFINT/STAT formulas & chart, rejects bad bounds, and undoes", async () => {
  const h = await openSheet();
  const win = h.document.defaultView;
  const forecastApi = win.__EASYOFFICE_SHEET_FORECAST__;

  // Reject steps out of bounds fail-closed
  const bad = await forecastApi.createForecastSheet({
    timelineRange: "A1:A5",
    valuesRange: "B1:B5",
    steps: 9999,
    confidenceEnabled: true,
    confidencePct: 95,
  });
  assert.equal(bad.ok, false);

  // Seed historical time-series on Sheet1 directly via DOM cells
  const setCell = (ref, val) => {
    const td = h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
    td.textContent = val;
  };
  setCell("A1", "월");
  setCell("B1", "매출");
  for (let i = 1; i <= 5; i += 1) {
    setCell("A" + (i + 1), String(i));
    setCell("B" + (i + 1), String(i * 100));
  }
  await flushAsyncTurns(10);

  const res = await forecastApi.createForecastSheet({
    chartType: "line",
    timelineRange: "A1:A6",
    valuesRange: "B1:B6",
    steps: 3,
    confidenceEnabled: true,
    confidencePct: 95,
    seasonMode: "auto",
    missingMode: "1",
    aggregation: "1",
    includeStats: true,
  });
  await flushAsyncTurns(25);
  assert.equal(res.ok, true);
  assert.equal(res.sheetName, "예측 시트");

  // Verify generated sheet has FORECAST.ETS, FORECAST.ETS.CONFINT, FORECAST.ETS.STAT formulas & chart
  const saved = win.__EASYOFFICE_SAVE_PAYLOAD__.buildSheetsPayload(
    ["Sheet1", "예측 시트"],
    win.__EASYOFFICE_TEST_HOOKS__?.getSheetDataStore?.() || {},
    {},
    {},
    win.__EASYOFFICE_SHEET_LAYOUT__.getAll()
  );
  const fcLayout = win.__EASYOFFICE_SHEET_LAYOUT__.chartsOf("예측 시트");
  assert.equal(fcLayout.length, 1);
  assert.equal(fcLayout[0].chartType, "line");
  // Check live DOM cells on switched forecast sheet
  const c7 = h.document.querySelector('#pane-sheet td[data-cell="C7"]');
  assert.ok(c7);
  assert.match(c7.dataset.formula || "", /^=FORECAST\.ETS\(A7,/);
  const d7 = h.document.querySelector('#pane-sheet td[data-cell="D7"]');
  assert.match(d7.dataset.formula || "", /FORECAST\.ETS\.CONFINT/);
  const h2 = h.document.querySelector('#pane-sheet td[data-cell="H2"]');
  assert.match(h2.dataset.formula || "", /^=FORECAST\.ETS\.STAT\(/);
  assert.ok(saved.some((s) => s.name === "예측 시트"));

  // Undo removes forecast sheet
  await undo(h);
  const tabs = [...h.document.querySelectorAll(".sheet-tab-btn[data-sheet-tab]")].map((b) => b.dataset.sheetTab);
  assert.equal(tabs.includes("예측 시트"), false);
});

test("데이터 분석: dispatches dataAnalysis IPC, writes result sheet & optional chart, and undoes", async () => {
  const h = await openSheet((body) => {
    if (body.op === "dataAnalysis") {
      return {
        title: "기술 통계법",
        rows: [
          [{ h: "항목" }, { h: "매출" }],
          [{ t: "평균" }, { n: 30 }],
          [{ t: "표준 오차" }, { n: 7.071 }],
          [{ t: "개수" }, { n: 5 }],
        ],
        chartHint: {
          chartType: "column",
          title: "기술 통계 차트",
          r1: 0,
          c1: 0,
          r2: 3,
          c2: 1,
        },
      };
    }
    return { status: "ok" };
  });
  const win = h.document.defaultView;

  await act(h, "data-analysis");
  const dlg = get(h, "sheet-analysis-dialog");
  assert.equal(dlg.open, true);
  get(h, "sheet-analysis-tool").value = "descriptive";
  get(h, "sheet-analysis-tool").dispatchEvent({ type: "change", target: get(h, "sheet-analysis-tool") });
  get(h, "sheet-analysis-input1").value = "A1:A6";
  h.userClick(get(h, "btn-sheet-analysis-ok"));
  await flushAsyncTurns(40);

  assert.equal(dlg.open, false);
  const req = h.requests.find((r) => r.op === "dataAnalysis");
  assert.ok(req, "sent dataAnalysis whatIf IPC request");
  assert.equal(req.tool, "descriptive");
  assert.equal(req.inputRange, "A1:A6");
  assert.equal(req.byRows, false);
  assert.equal(req.confidencePct, 95);

  // Active sheet switched to newly created result sheet with written cells & chart
  const b2 = h.document.querySelector('#pane-sheet td[data-cell="B2"]');
  assert.equal(b2?.textContent, "30");
  assert.equal(win.__EASYOFFICE_SHEET_LAYOUT__.chartsOf("기술 통계법").length, 1);

  // Undo removes analysis result sheet
  await undo(h);
  const tabs = [...h.document.querySelectorAll(".sheet-tab-btn[data-sheet-tab]")].map((b) => b.dataset.sheetTab);
  assert.equal(tabs.includes("기술 통계법"), false);
});
