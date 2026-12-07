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

test("PD-470 보강: 분석 시트 이름 정제(: 제거)·범위 출력 보호·피벗 이름변경/삭제 연동·테마 효과·배경 화소 상한·역순 예측", async () => {
  const h = await openSheet((body) => {
    if (body.op === "dataAnalysis") {
      return {
        title: "분산 분석: 일원 배치법",
        rows: [
          [{ h: "요약" }, { h: "값" }],
          [{ t: "F 비" }, { n: 12.5 }],
        ],
        chartHint: { chartType: "line", title: "선 적합도", r1: 0, c1: 0, r2: 1, c2: 1 },
      };
    }
    return { status: "ok" };
  });
  const win = h.document.defaultView;
  const tabNames = win.__EASYOFFICE_SHEET_TAB_NAMES__;
  const layoutApi = win.__EASYOFFICE_SHEET_LAYOUT__;

  // 1. Data Analysis title with forbidden ':' is sanitized to a workbook-valid sheet name
  const anovaRes = await win.__EASYOFFICE_SHEET_ANALYSIS__.runAnalysis({
    tool: "anovaSingle",
    inputRange: "A1:C5",
    labels: true,
    alpha: 0.05,
    outputMode: "newSheet",
  });
  await flushAsyncTurns(20);
  assert.equal(anovaRes.ok, true);
  assert.equal(anovaRes.sheetName.includes(":"), false, "colon must be stripped from sheet name");
  assert.equal(tabNames.problemOf(anovaRes.sheetName), null, "generated sheet name must pass workbook rules");

  // Switch back to Sheet1 and verify range output with Sheet1!E1 + object protection guard
  h.userClick(h.document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet1"]'));
  await flushAsyncTurns(15);
  layoutApi.setProtect("Sheet1", { on: true, deny: ["objects"] });
  const rangeRes = await win.__EASYOFFICE_SHEET_ANALYSIS__.runAnalysis({
    tool: "anovaSingle",
    inputRange: "A1:C5",
    labels: true,
    alpha: 0.05,
    outputMode: "range",
    outputRange: "Sheet1!E1",
  });
  assert.equal(rangeRes.ok, false, "locked cells reject range output");
  layoutApi.setProtect("Sheet1", null);
  const rangeOk = await win.__EASYOFFICE_SHEET_ANALYSIS__.runAnalysis({
    tool: "anovaSingle",
    inputRange: "A1:C5",
    labels: true,
    alpha: 0.05,
    outputMode: "range",
    outputRange: "Sheet1!E1",
  });
  await flushAsyncTurns(20);
  assert.equal(rangeOk.ok, true);
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="F2"]')?.textContent, "12.5");

  // 2. Pivot Table rename & delete propagate to linked Pivot Chart in 1-step undo
  layoutApi.setCharts("Sheet1", []);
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
  const pcRes = await win.__EASYOFFICE_SHEET_PIVOT_CHART__.insertPivotChart({
    pivotName: "PivotTable1",
    chartType: "column",
    title: "매출",
    legend: "right",
  });
  assert.equal(pcRes.ok, true);
  win.__EASYOFFICE_SHEET_PIVOT_CHART__.onPivotRenamed("PivotTable1", "매출요약");
  assert.equal(layoutApi.chartsOf("Sheet1")[0].pivotSource, "매출요약");
  win.__EASYOFFICE_SHEET_PIVOT_CHART__.onPivotDeleted("매출요약");
  assert.equal(layoutApi.chartsOf("Sheet1")[0].pivotSource, undefined);

  // 3. Theme effect preset persists and applies strokeWidthPt to newly inserted shapes; custom theme preserved
  const themeApi = win.__EASYOFFICE_SHEET_THEME__;
  await themeApi.applyThemeSelection({ colorId: "office", fontId: "malgun", effectId: "intense" });
  assert.equal(themeApi.getEffect().strokeWidthPt, 2.25);
  const shapeRes = await win.__EASYOFFICE_SHEET_SHAPES__.insertShape({ kind: "rect", text: "효과" });
  assert.equal(shapeRes.ok, true);
  assert.equal(shapeRes.shape.strokeWidthPt, 2.25);
  const customColors = ["ffffff", "000000", "eeeeee", "112233", "123456", "234567", "345678", "456789", "56789a", "6789ab", "0563c1", "954f72"];
  win.__EASYOFFICE_SHEET_TABLE_STYLE__.setTheme(customColors);
  themeApi.open();
  assert.equal(get(h, "sheet-theme-colors").value, "custom");
  h.userClick(get(h, "btn-sheet-theme-ok"));
  await flushAsyncTurns(20);
  assert.equal(win.__EASYOFFICE_SHEET_TABLE_STYLE__.themeColors()[4], "123456", "custom theme color preserved");

  // 4. Background rejects >50M pixel bomb PNG header fail-closed
  const bombBytes = new Uint8Array([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
    0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0xc3, 0x50, // width = 50000
    0x00, 0x00, 0xc3, 0x50, // height = 50000 -> 2.5B pixels > 50M
    0x08, 0x06, 0x00, 0x00, 0x00,
  ]);
  const bombB64 = Buffer.from(bombBytes).toString("base64");
  const bombRes = await win.__EASYOFFICE_SHEET_BG__.setBackground("Sheet1", { mime: "image/png", data: bombB64 });
  assert.equal(bombRes.ok, false, "decompression bomb PNG rejected");

  // 5. Forecast rejects 2D range & invalid manual seasonality, sorts descending timeline ascending
  const fcApi = win.__EASYOFFICE_SHEET_FORECAST__;
  assert.equal((await fcApi.createForecastSheet({ timelineRange: "A1:B4", valuesRange: "B1:B4", steps: 2 })).ok, false);
  assert.equal(
    (await fcApi.createForecastSheet({ timelineRange: "A1:A4", valuesRange: "B1:B4", steps: 2, seasonMode: "manual", seasonLength: "-1" })).ok,
    false
  );
  const setCell = (ref, val) => {
    h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`).textContent = val;
  };
  setCell("A1", "월");
  setCell("B1", "매출");
  setCell("A2", "4");
  setCell("B2", "400");
  setCell("A3", "3");
  setCell("B3", "300");
  setCell("A4", "2");
  setCell("B4", "200");
  setCell("A5", "1");
  setCell("B5", "100");
  const descFc = await fcApi.createForecastSheet({ timelineRange: "A1:A5", valuesRange: "B1:B5", steps: 2 });
  await flushAsyncTurns(20);
  assert.equal(descFc.ok, true);
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="A2"]')?.textContent, "1");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="A6"]')?.textContent, "5");

  // 6. Page layout bar updates live when page setup orientation changes
  await act(h, "view-page-layout");
  layoutApi.setPage(descFc.sheetName, { paper: "A4", orientation: "landscape" });
  await flushAsyncTurns(10);
  assert.match(get(h, "sheet-page-layout-info").textContent, /가로/);
});

test("PD-470 리뷰 결함 회귀: 범위 출력 빈 구분행 Undo 복원·비유효 숫자 거부·이중클릭 잠금·32열 피벗 오류·사용자 글꼴 보존", async () => {
  const h = await openSheet((body) => {
    if (body.op === "dataAnalysis") {
      return {
        title: "분산 분석: 일원 배치법",
        rows: [
          [{ h: "요약" }, { h: "값" }],
          [],
          [{ t: "F 비" }, { n: 12.5 }],
        ],
      };
    }
    return { status: "ok" };
  });
  const win = h.document.defaultView;
  const layoutApi = win.__EASYOFFICE_SHEET_LAYOUT__;
  const analysisApi = win.__EASYOFFICE_SHEET_ANALYSIS__;

  // 1. Invalid numeric inputs are rejected fail-closed BEFORE any whatIf IPC request
  const invalidCases = [
    { tool: "anovaSingle", inputRange: "A1:B4", alpha: "abc" },
    { tool: "anovaSingle", inputRange: "A1:B4", alpha: "0.01x" },
    { tool: "anovaSingle", inputRange: "A1:B4", alpha: "NaN" },
    { tool: "anovaSingle", inputRange: "A1:B4", alpha: "Infinity" },
    { tool: "anovaSingle", inputRange: "A1:B4", alpha: "" },
    { tool: "descriptive", inputRange: "A1:A4", confidence: "   " },
    { tool: "movingAverage", inputRange: "A1:A4", interval: "2.5" },
    { tool: "movingAverage", inputRange: "A1:A4", interval: "abc" },
    { tool: "exponentialSmoothing", inputRange: "A1:A4", damping: "" },
    { tool: "tTestPaired", inputRange: "A1:A4", inputRange2: "B1:B4", alpha: "0.05", hypothesizedMeanDiff: "Infinity" },
  ];
  for (const spec of invalidCases) {
    const res = await analysisApi.runAnalysis(spec);
    assert.equal(res.ok, false, `must reject invalid numeric input: ${JSON.stringify(spec)}`);
  }
  assert.equal(h.requests.length, 0, "no IPC call should be dispatched for invalid numeric inputs");

  // 2. outputMode === "range" with existing cell on empty separator row (E2) restores E2 on Ctrl+Z undo
  const setCell = (ref, val) => {
    h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`).textContent = val;
  };
  setCell("E1", "기존제목");
  setCell("E2", "보존될기존셀");
  setCell("F2", "옆구분셀");
  setCell("E3", "");
  setCell("F3", "");
  await flushAsyncTurns(10);

  const rangeRes = await analysisApi.runAnalysis({
    tool: "anovaSingle",
    inputRange: "A1:B4",
    labels: true,
    alpha: "0.05",
    outputMode: "range",
    outputRange: "Sheet1!E1",
  });
  await flushAsyncTurns(20);
  assert.equal(rangeRes.ok, true);
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="E1"]')?.textContent, "요약");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="E2"]')?.textContent, "");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="F3"]')?.textContent, "12.5");

  await undo(h);
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="E1"]')?.textContent, "기존제목");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="E2"]')?.textContent, "보존될기존셀");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="F2"]')?.textContent, "옆구분셀");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="F3"]')?.textContent, "");

  // 3. Forecast sheet OK button rapid double-click creates only 1 forecast sheet
  setCell("A1", "월");
  setCell("B1", "매출");
  for (let i = 1; i <= 4; i += 1) {
    setCell("A" + (i + 1), String(i));
    setCell("B" + (i + 1), String(i * 100));
  }
  await flushAsyncTurns(10);
  await act(h, "forecast-sheet");
  get(h, "sheet-forecast-timeline").value = "A1:A5";
  get(h, "sheet-forecast-values").value = "B1:B5";
  get(h, "sheet-forecast-steps").value = "2";
  h.userClick(get(h, "btn-sheet-forecast-ok"));
  h.userClick(get(h, "btn-sheet-forecast-ok"));
  await flushAsyncTurns(40);
  const fcTabs = [...h.document.querySelectorAll(".sheet-tab-btn[data-sheet-tab]")]
    .map((b) => b.dataset.sheetTab)
    .filter((name) => name.startsWith("예측 시트"));
  assert.equal(fcTabs.length, 1, "rapid double-click must create only 1 forecast sheet");
  assert.equal(get(h, "btn-sheet-forecast-ok").disabled, false);

  // Switch back to Sheet1 for pivot chart & theme checks
  h.userClick(h.document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet1"]'));
  await flushAsyncTurns(15);

  // 4. Pivot chart OK button rapid double-click creates only 1 chart, and >32 cols shows status error cleanly
  layoutApi.setCharts("Sheet1", []);
  layoutApi.setPivots("Sheet1", [
    {
      name: "PivotNormal",
      cacheId: 1,
      sourceSheet: "Sheet1",
      sourceRange: "A1:B5",
      hasHeader: true,
      location: "D1:E5",
      fieldNames: ["월", "매출"],
      rowFields: [0],
      colFields: [],
      filterFields: [],
      valueFields: [{ col: 1, agg: "sum", label: "합계: 매출" }],
      filters: [],
      slicers: [],
    },
    {
      name: "PivotWide",
      cacheId: 2,
      sourceSheet: "Sheet1",
      sourceRange: "A1:B5",
      hasHeader: true,
      location: "A1:AH4",
      fieldNames: ["월", "매출"],
      rowFields: [0],
      colFields: [],
      filterFields: [],
      valueFields: [{ col: 1, agg: "sum", label: "합계: 매출" }],
      filters: [],
      slicers: [],
    },
  ]);
  await act(h, "insert-pivot-chart");
  get(h, "sheet-pchart-source").value = "PivotNormal";
  h.userClick(get(h, "btn-sheet-pchart-ok"));
  h.userClick(get(h, "btn-sheet-pchart-ok"));
  await flushAsyncTurns(40);
  assert.equal(layoutApi.chartsOf("Sheet1").length, 1, "rapid double-click must insert only 1 pivot chart");

  // Error thrown inside createChartModel is caught and surfaced in dialog status without unhandled rejection
  await act(h, "insert-pivot-chart");
  get(h, "sheet-pchart-source").value = "PivotWide";
  const typeSelect = get(h, "sheet-pchart-type");
  const badOpt = h.document.createElement("option");
  badOpt.value = "unsupported-kind";
  badOpt.textContent = "unsupported";
  typeSelect.appendChild(badOpt);
  typeSelect.value = "unsupported-kind";
  h.userClick(get(h, "btn-sheet-pchart-ok"));
  await flushAsyncTurns(30);
  assert.equal(get(h, "sheet-pivot-chart-dialog").open, true, "dialog remains open when createChartModel throws");
  assert.match(get(h, "sheet-pchart-status").textContent, /지원하지 않는 차트 종류/);
  assert.equal(get(h, "btn-sheet-pchart-ok").disabled, false);
  get(h, "sheet-pivot-chart-dialog").close();

  // 5. Custom workbook defaultFont outside the 6 presets is preserved when changing only theme colors
  const defaultFont = win.__EASYOFFICE_SHEET_DEFAULT_FONT__;
  const themeApi = win.__EASYOFFICE_SHEET_THEME__;
  defaultFont.set({ name: "Arial", size: 12 }, 80, h.document);
  themeApi.open();
  assert.equal(get(h, "sheet-theme-fonts").value, "custom");
  get(h, "sheet-theme-colors").value = "facet";
  get(h, "sheet-theme-colors").dispatchEvent({ type: "change", target: get(h, "sheet-theme-colors") });
  h.userClick(get(h, "btn-sheet-theme-ok"));
  await flushAsyncTurns(25);
  assert.equal(win.__EASYOFFICE_SHEET_TABLE_STYLE__.themeColors()[4], "90c226");
  assert.equal(defaultFont.get()?.name, "Arial");
  assert.equal(defaultFont.get()?.size, 12);
  assert.equal(defaultFont.get()?.colPx, 80);

  // 6. Custom font preserved even after switching to a preset then back to "custom" before OK
  themeApi.open();
  get(h, "sheet-theme-preset").value = "facet";
  get(h, "sheet-theme-preset").dispatchEvent({ type: "change", target: get(h, "sheet-theme-preset") });
  assert.equal(get(h, "sheet-theme-fonts").value, "noto");
  get(h, "sheet-theme-fonts").value = "custom";
  get(h, "sheet-theme-fonts").dispatchEvent({ type: "change", target: get(h, "sheet-theme-fonts") });
  h.userClick(get(h, "btn-sheet-theme-ok"));
  await flushAsyncTurns(25);
  assert.equal(defaultFont.get()?.name, "Arial");
  assert.equal(defaultFont.get()?.size, 12);
  assert.equal(defaultFont.get()?.colPx, 80);

  // 7. Preset font with engine-computed custom colPx (e.g. Calibri 11pt, 64px) keeps colPx when only colors change
  defaultFont.set({ name: "Calibri", size: 11 }, 64, h.document);
  themeApi.open();
  assert.equal(get(h, "sheet-theme-fonts").value, "calibri");
  get(h, "sheet-theme-colors").value = "ion";
  get(h, "sheet-theme-colors").dispatchEvent({ type: "change", target: get(h, "sheet-theme-colors") });
  h.userClick(get(h, "btn-sheet-theme-ok"));
  await flushAsyncTurns(25);
  assert.equal(defaultFont.get()?.name, "Calibri");
  assert.equal(defaultFont.get()?.size, 11);
  assert.equal(defaultFont.get()?.colPx, 64, "unchanged preset font must preserve workbook colPx");
});

test("PD-470 리뷰 추가 경계: 교차 시트 범위 출력 Undo·시트 끝 차트 힌트 안전 커밋·비문자 숫자 입력 거부", async () => {
  const h = await openSheet((body) => {
    if (body.op === "dataAnalysis") {
      return {
        title: "이동 평균",
        rows: [
          [{ h: "데이터" }, { h: "예측" }],
          [],
          [{ n: 10 }, { n: 10 }],
          [{ n: 20 }, { n: 15 }],
        ],
        chartHint: { chartType: "line", title: "이동 평균", r1: 0, c1: 0, r2: 3, c2: 1 },
      };
    }
    return { status: "ok" };
  });
  const win = h.document.defaultView;
  const analysisApi = win.__EASYOFFICE_SHEET_ANALYSIS__;

  // Non-string/non-number array input must be rejected fail-closed
  const arrRes = await analysisApi.runAnalysis({
    tool: "anovaSingle",
    inputRange: "A1:B4",
    alpha: [0.05],
  });
  assert.equal(arrRes.ok, false, "array numeric param must fail closed");
  assert.equal(h.requests.length, 0);

  // Cross-sheet outputMode: "range" (from Sheet1 to Sheet2!E1) restores blank separator row cell on Ctrl+Z
  h.userClick(get(h, "btn-add-sheet-tab"));
  await flushAsyncTurns(15);
  const sheet2Tab = [...h.document.querySelectorAll(".sheet-tab-btn[data-sheet-tab]")]
    .map((b) => b.dataset.sheetTab)
    .find((name) => name !== "Sheet1");
  assert.ok(sheet2Tab, "second sheet exists");
  h.userClick(h.document.querySelector(`.sheet-tab-btn[data-sheet-tab="${sheet2Tab}"]`));
  await flushAsyncTurns(15);
  h.document.querySelector('#pane-sheet td[data-cell="E2"]').textContent = "타시트구분행기존값";
  await flushAsyncTurns(10);

  // Switch back to Sheet1 before running analysis targeting Sheet2!E1
  h.userClick(h.document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet1"]'));
  await flushAsyncTurns(15);
  const crossRes = await analysisApi.runAnalysis({
    tool: "movingAverage",
    inputRange: "A1:A4",
    interval: "2",
    outputMode: "range",
    outputRange: `${sheet2Tab}!E1`,
  });
  await flushAsyncTurns(20);
  assert.equal(crossRes.ok, true, `crossRes=${JSON.stringify(crossRes)} sheet2Tab=${JSON.stringify(sheet2Tab)}`);
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="E2"]')?.textContent, "");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="F3"]')?.textContent, "10");

  await undo(h);
  // Undo switches back to Sheet1 and restores Sheet2!E2
  h.userClick(h.document.querySelector(`.sheet-tab-btn[data-sheet-tab="${sheet2Tab}"]`));
  await flushAsyncTurns(15);
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="E2"]')?.textContent, "타시트구분행기존값");
  assert.equal(h.document.querySelector('#pane-sheet td[data-cell="F3"]')?.textContent, "");

  // Near-MAX_ROWS outputMode: "range" with chartOutput=true must not throw mid-transaction or lose undo
  h.userClick(h.document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet1"]'));
  await flushAsyncTurns(15);
  const edgeRes = await analysisApi.runAnalysis({
    tool: "movingAverage",
    inputRange: "A1:A4",
    interval: "2",
    chartOutput: true,
    outputMode: "range",
    outputRange: "Sheet1!A1048575",
  });
  await flushAsyncTurns(20);
  assert.equal(edgeRes.ok, true, "near-MAX_ROWS range output with chartHint must succeed cleanly");
  await undo(h);
});
