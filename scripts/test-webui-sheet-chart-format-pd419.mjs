import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

const byId = (h, id) => h.document.getElementById(id);

function setCell(doc, coord, text) {
  const td = doc.querySelector(`#pane-sheet td[data-cell="${coord}"]`);
  assert.ok(td, `missing cell ${coord}`);
  td.focus();
  td.textContent = text;
  td.dispatchEvent({ type: "input", target: td });
  td.blur();
}

test("Sheet chart dialog applies axis titles, min/max, gridlines toggle, data labels, edit reload, undo/redo, and save payload", async () => {
  const saves = [];
  const h = await createWorkspaceHarness({
    search: "?module=SHEET&win=w-chart-fmt",
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (command === "convert_document_format") {
        saves.push(JSON.parse(args.payload));
        return JSON.stringify({ status: "OK", convertedBase64: "UEs=", targetFormat: "xlsx", specification: "XLSX" });
      }
      return null;
    },
  });
  await flushAsyncTurns(10);
  switchModule(h.document, "SHEET");
  await flushAsyncTurns(4);

  for (const [coord, text] of [
    ["A1", "분기"], ["B1", "실적"],
    ["A2", "1분기"], ["B2", "120"],
    ["A3", "2분기"], ["B3", "240"],
  ]) {
    setCell(h.document, coord, text);
    await flushAsyncTurns(2);
  }

  // Open chart insert dialog via sheet menu item.
  const chartMenu = h.document.querySelector('#menu-bar [data-studio-menu-cmd="insert-chart"]');
  assert.ok(chartMenu, "missing insert-chart menu item");
  h.userClick(chartMenu);
  await flushAsyncTurns(6);
  assert.equal(byId(h, "sheet-chart-dialog").open, true);

  byId(h, "sheet-chart-range").value = "A1:B3";
  byId(h, "sheet-chart-heading").value = "분기 실적";
  byId(h, "sheet-chart-x-title").value = "분기";
  byId(h, "sheet-chart-y-title").value = "금액";
  byId(h, "sheet-chart-y-min").value = "300";
  byId(h, "sheet-chart-y-max").value = "100";
  h.userClick(byId(h, "btn-sheet-chart-ok"));
  await flushAsyncTurns(5);
  assert.equal(byId(h, "sheet-chart-dialog").open, true, "inverted min/max must keep dialog open");
  assert.ok(byId(h, "sheet-chart-status").textContent.includes("작아야"));

  // Fix bounds, disable gridlines, enable value + category data labels.
  byId(h, "sheet-chart-y-min").value = "0";
  byId(h, "sheet-chart-y-max").value = "300";
  byId(h, "sheet-chart-gridlines").checked = false;
  byId(h, "sheet-chart-dlabels").checked = true;
  byId(h, "sheet-chart-dlabel-cat").checked = true;
  h.userClick(byId(h, "btn-sheet-chart-ok"));
  await flushAsyncTurns(10);
  assert.equal(byId(h, "sheet-chart-dialog").open, false);

  const charts = h.host.__EASYOFFICE_SHEET_LAYOUT__.chartsOf("Sheet1");
  assert.equal(charts.length, 1);
  assert.equal(charts[0].xAxisTitle, "분기");
  assert.equal(charts[0].yAxisTitle, "금액");
  assert.equal(charts[0].yMin, 0);
  assert.equal(charts[0].yMax, 300);
  assert.equal(charts[0].showGridlines, false);
  assert.equal(charts[0].showDataLabels, true);
  assert.equal(charts[0].showDataLabelCat, true);

  // Verify live rendered card SVG reflects axis titles, data labels, and hidden gridlines.
  const svg = h.document.querySelector(".sheet-chart-card svg.eo-chart-svg");
  assert.ok(svg, "expected live chart SVG");
  assert.equal(svg.querySelectorAll(".eo-chart-gridline").length, 0);
  assert.equal(svg.querySelector(".eo-chart-x-title")?.textContent, "분기");
  assert.equal(svg.querySelector(".eo-chart-y-title")?.textContent, "금액");
  const dlabels = svg.querySelectorAll(".eo-chart-data-label");
  assert.equal(dlabels.length, 2);
  assert.ok(dlabels[0].textContent.includes("120"));

  // Re-opening edit dialog reloads axis titles, bounds, gridline & data-label state.
  h.userClick(h.document.querySelector('.sheet-chart-btn[data-chart-act="edit"]'));
  await flushAsyncTurns(4);
  assert.equal(byId(h, "sheet-chart-x-title").value, "분기");
  assert.equal(byId(h, "sheet-chart-y-title").value, "금액");
  assert.equal(byId(h, "sheet-chart-y-min").value, "0");
  assert.equal(byId(h, "sheet-chart-y-max").value, "300");
  assert.equal(byId(h, "sheet-chart-gridlines").checked, false);
  assert.equal(byId(h, "sheet-chart-dlabels").checked, true);
  assert.equal(byId(h, "sheet-chart-dlabel-cat").checked, true);
  byId(h, "sheet-chart-dialog").close();

  // Save payload includes axis titles, bounds, gridline flag, and data labels.
  h.userClick(h.document.querySelector('.md-item[data-export-format="xlsx"]'));
  await flushAsyncTurns(10);
  const sheetSave = saves.find((s) => Array.isArray(s.sheets));
  assert.equal(sheetSave?.sheets?.[0]?.charts?.[0]?.xAxisTitle, "분기");
  assert.equal(sheetSave?.sheets?.[0]?.charts?.[0]?.showGridlines, false);
  assert.equal(sheetSave?.sheets?.[0]?.charts?.[0]?.showDataLabels, true);

  // Undo removes the chart in 1 step; redo brings back all format options.
  h.userClick(h.document.querySelector('.md-item[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(10);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.chartsOf("Sheet1").length, 0);

  h.userClick(h.document.querySelector('.md-item[data-studio-menu-cmd="studio-redo"]'));
  await flushAsyncTurns(10);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.chartsOf("Sheet1")[0]?.yAxisTitle, "금액");
});

test("Chart SVG clamps bars/axes to plot bounds, separates left legend from Y-axis title, supports extended kinds, and sheet-layout drops invalid bounds safely", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-chart-clamp" });
  await flushAsyncTurns(6);
  const svgApi = h.host.__EASYOFFICE_SHEET_CHART_SVG__;
  const store = {
    Sheet1: {
      A1: { value: "항목" }, B1: { value: "S1" }, C1: { value: "S2" }, D1: { value: "S3" }, E1: { value: "S4" },
      A2: { value: "A" }, B2: { value: "60" }, C2: { value: "90" }, D2: { value: "55" }, E2: { value: "75" },
      A3: { value: "B" }, B3: { value: "80" }, C3: { value: "100" }, D3: { value: "70" }, E3: { value: "95" },
      A4: { value: "C" }, B4: { value: "120" }, C4: { value: "130" }, D4: { value: "65" }, E4: { value: "85" },
    },
  };

  // Column chart with yMin=50, yMax=100 and value 120 must stay inside the 260px viewport and not overlap left legend.
  const colSvg = svgApi.renderChartSvg({
    document: h.document, sheetName: "Sheet1", sheetDataStore: store, width: 420, height: 260,
    chart: { chartType: "column", title: "T", dataRange: "A1:B4", legend: "left", xAxisTitle: "분류", yAxisTitle: "매출", yMin: 50, yMax: 100, showGridlines: true, showDataLabels: true },
  });
  const colBars = Array.from(colSvg.querySelectorAll(".eo-chart-bar"));
  assert.equal(colBars.length, 3);
  for (const bar of colBars) {
    const y = Number(bar.getAttribute("y"));
    const height = Number(bar.getAttribute("height"));
    assert.ok(y >= 32 - 0.1 && y + height <= 260, `column bar out of plot box: y=${y}, h=${height}`);
  }
  const colAxisY = Number(colSvg.querySelector(".eo-chart-axis").getAttribute("y1"));
  assert.ok(colAxisY >= 32 && colAxisY <= 260, `column axis out of bounds: ${colAxisY}`);
  const yTitleX = Number(colSvg.querySelector(".eo-chart-y-title").getAttribute("x"));
  const legendX = Number(colSvg.querySelector(".eo-chart-legend text").getAttribute("x"));
  assert.ok(yTitleX > legendX + 40, `Y-axis title (${yTitleX}) overlaps left legend (${legendX})`);

  // Horizontal bar chart with yMin=50, yMax=100 must keep axis & bars inside [plotLeft, width].
  const barSvg = svgApi.renderChartSvg({
    document: h.document, sheetName: "Sheet1", sheetDataStore: store, width: 420, height: 260,
    chart: { chartType: "bar", title: "B", dataRange: "A1:B4", legend: "right", yMin: 50, yMax: 100, showDataLabels: true },
  });
  const hAxisX = Number(barSvg.querySelector(".eo-chart-axis").getAttribute("x1"));
  assert.ok(hAxisX >= 40 && hAxisX <= 420, `bar axis out of bounds: ${hAxisX}`);
  for (const bar of barSvg.querySelectorAll(".eo-chart-bar")) {
    const x = Number(bar.getAttribute("x"));
    const w = Number(bar.getAttribute("width"));
    assert.ok(x >= 40 && x + w <= 420, `horizontal bar out of bounds: x=${x}, w=${w}`);
  }

  // Extended chart kinds honor showGridlines, yMin/yMax, and data labels.
  const doughnutSvg = svgApi.renderChartSvg({
    document: h.document, sheetName: "Sheet1", sheetDataStore: store, width: 420, height: 260,
    chart: { chartType: "doughnut", title: "D", dataRange: "A1:B4", legend: "right", showDataLabels: true, showDataLabelPct: true },
  });
  assert.equal(doughnutSvg.querySelectorAll(".eo-chart-data-label").length, 3);
  assert.ok(doughnutSvg.querySelector(".eo-chart-data-label").textContent.includes("%"));

  for (const [chartType, range] of [["combo", "A1:C4"], ["radar", "A1:B4"], ["bubble", "A1:C4"], ["stock", "A1:E4"]]) {
    const s = svgApi.renderChartSvg({
      document: h.document, sheetName: "Sheet1", sheetDataStore: store, width: 420, height: 260,
      chart: { chartType, title: chartType, dataRange: range, legend: "right", yMin: 50, yMax: 100, showGridlines: false, showDataLabels: true },
    });
    assert.equal(s.querySelectorAll(".eo-chart-gridline").length, 0, `${chartType} must hide gridlines`);
    assert.ok(s.querySelectorAll(".eo-chart-data-label").length > 0, `${chartType} must render data labels`);
  }

  // Forgiving normalization in sheet-layout.js drops inverted bounds instead of throwing.
  const layoutApi = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  assert.doesNotThrow(() => {
    layoutApi.setCharts("Sheet1", [{
      id: "chart-bad", chartType: "column", title: "T", dataRange: "A1:B4", legend: "right",
      yMin: 200, yMax: 100, xAxisTitle: "축", anchor: { fromCol: 0, fromRow: 0, width: 300, height: 200 },
    }]);
  });
  const saved = layoutApi.chartsOf("Sheet1")[0];
  assert.equal(saved.xAxisTitle, "축");
  assert.equal(saved.yMin, undefined);
  assert.equal(saved.yMax, undefined);
});

function assertSvgHasNoNonFinite(svg, ctx) {
  const stack = [svg];
  let inspected = 0;
  let attrsChecked = 0;
  while (stack.length > 0) {
    const node = stack.pop();
    inspected += 1;
    const attrs = node.attributes || node._attrs || null;
    if (attrs) {
      const entries = typeof attrs.entries === "function"
        ? Array.from(attrs.entries())
        : Array.isArray(attrs)
          ? attrs.map((a) => [a.name, a.value])
          : Object.entries(attrs);
      for (const [k, v] of entries) {
        attrsChecked += 1;
        assert.ok(
          !/(?:^|[^a-z])(?:nan|infinity)(?:[^a-z]|$)/i.test(String(v)),
          `${ctx}: non-finite attribute ${k}="${v}" on <${node.tagName}>`
        );
      }
    }
    const text = String(node.textContent || "");
    if (text && (!node.children || node.children.length === 0)) {
      assert.ok(
        !/(?:^|[^a-z])(?:nan|infinity)(?:[^a-z]|$)/i.test(text),
        `${ctx}: non-finite text "${text}" on <${node.tagName}>`
      );
    }
    if (Array.isArray(node.children)) {
      for (const child of node.children) stack.push(child);
    }
  }
  assert.ok(inspected > 1, `${ctx}: expected SVG elements`);
  assert.ok(attrsChecked > 5, `${ctx}: expected SVG attributes to be inspected`);
}

test("Chart format rejects overflowing f64 axis span fail-closed and guards SVG scale against NaN/Infinity", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-chart-overflow" });
  await flushAsyncTurns(6);
  const fmtApi = h.host.__EASYOFFICE_SHEET_CHART_FORMAT__;
  const svgApi = h.host.__EASYOFFICE_SHEET_CHART_SVG__;
  const layoutApi = h.host.__EASYOFFICE_SHEET_LAYOUT__;

  // 1. copyFormat strict mode throws on overflowing yMax - yMin; forgiving mode drops both bounds.
  assert.throws(
    () => fmtApi.copyFormat({ yMin: -1e308, yMax: 1e308 }, {}, { strict: true }),
    /범위|너무/
  );
  const forgiving = fmtApi.copyFormat({ yMin: -1e308, yMax: 1e308, xAxisTitle: "축" }, {}, { strict: false });
  assert.equal(forgiving.yMin, undefined);
  assert.equal(forgiving.yMax, undefined);
  assert.equal(forgiving.xAxisTitle, "축");

  layoutApi.setCharts("Sheet1", [{
    id: "chart-overflow", chartType: "column", title: "O", dataRange: "A1:B3", legend: "right",
    yMin: -1e308, yMax: 1e308, anchor: { fromCol: 0, fromRow: 0, width: 300, height: 200 },
  }]);
  assert.equal(layoutApi.chartsOf("Sheet1")[0].yMin, undefined);
  assert.equal(layoutApi.chartsOf("Sheet1")[0].yMax, undefined);

  // 2. readDialog rejects overflowing yMax - yMin.
  const dialogVals = {
    "sheet-chart-x-title": "",
    "sheet-chart-y-title": "",
    "sheet-chart-y-min": "-1e308",
    "sheet-chart-y-max": "1e308",
  };
  const fakeKit = {
    val: (id) => dialogVals[id] ?? "",
    checked: () => false,
  };
  const readRes = fmtApi.readDialog(fakeKit);
  assert.ok(readRes.error, "readDialog must reject overflowing yMin/yMax span");

  // 3. resolveScale always produces finite min, max, finite positive span, and finite ticks.
  for (const [label, rawMin, rawMax, chart] of [
    ["direct_overflow", 0, 100, { yMin: -1e308, yMax: 1e308 }],
    ["single_min_extreme_pos", 5e307, 1e308, { yMin: -1e308 }],
    ["single_max_extreme_neg", -1e308, -5e307, { yMax: 1e308 }],
    ["extreme_both_no_bounds", -1e308, 1e308, {}],
    ["subnormal_bounds", 0, 10, { yMin: 0, yMax: 1e-323 }],
  ]) {
    const sc = fmtApi.resolveScale(svgApi.buildNiceScale, rawMin, rawMax, true, 5, chart);
    assert.ok(Number.isFinite(sc.min), `${label}: min must be finite`);
    assert.ok(Number.isFinite(sc.max), `${label}: max must be finite`);
    assert.ok(Number.isFinite(sc.max - sc.min) && sc.max > sc.min, `${label}: span must be finite > 0`);
    assert.ok(Array.isArray(sc.ticks) && sc.ticks.length > 0, `${label}: non-empty ticks`);
    for (const t of sc.ticks) {
      assert.ok(Number.isFinite(t), `${label}: tick ${t} must be finite`);
    }
  }

  // 4. SVG rendering emits zero NaN/Infinity across every chart kind and extreme cell/bound combo.
  const extremeStores = {
    pos: {
      Sheet1: {
        A1: { value: "항목" }, B1: { value: "S1" }, C1: { value: "S2" }, D1: { value: "S3" }, E1: { value: "S4" },
        A2: { value: "1" }, B2: { value: "1e308" }, C2: { value: "1e308" }, D2: { value: "5e307" }, E2: { value: "8e307" },
        A3: { value: "2" }, B3: { value: "5e307" }, C3: { value: "8e307" }, D3: { value: "2e307" }, E3: { value: "6e307" },
        A4: { value: "3" }, B4: { value: "9e307" }, C4: { value: "9e307" }, D4: { value: "4e307" }, E4: { value: "7e307" },
      },
    },
    both: {
      Sheet1: {
        A1: { value: "항목" }, B1: { value: "S1" }, C1: { value: "S2" }, D1: { value: "S3" }, E1: { value: "S4" },
        A2: { value: "-1e308" }, B2: { value: "-1e308" }, C2: { value: "5e307" }, D2: { value: "-1e308" }, E2: { value: "0" },
        A3: { value: "0" }, B3: { value: "0" }, C3: { value: "1e308" }, D3: { value: "-5e307" }, E3: { value: "5e307" },
        A4: { value: "1e308" }, B4: { value: "1e308" }, C4: { value: "8e307" }, D4: { value: "0" }, E4: { value: "1e308" },
      },
    },
    pct: {
      Sheet1: {
        A1: { value: "항목" }, B1: { value: "비율" },
        A2: { value: "A" }, B2: { value: "1e307", style: { numFmt: "0%" } },
        A3: { value: "B" }, B3: { value: "5e306", style: { numFmt: "0%" } },
      },
    },
  };

  const chartKinds = [
    ["column", "A1:B4"],
    ["bar", "A1:B4"],
    ["line", "A1:B4"],
    ["scatter", "A1:B4"],
    ["pie", "A1:B4"],
    ["doughnut", "A1:B4"],
    ["combo", "A1:C4"],
    ["radar", "A1:B4"],
    ["bubble", "A1:C4"],
    ["stock", "A1:E4"],
  ];

  const formatCases = [
    ["overflow_pair", extremeStores.pos, { yMin: -1e308, yMax: 1e308 }],
    ["single_min_extreme_pos", extremeStores.pos, { yMin: -1e308 }],
    ["single_max_extreme_neg", extremeStores.both, { yMax: 1e308 }],
    ["no_bounds_extreme_both", extremeStores.both, {}],
    ["finite_neg_span_extreme_pos", extremeStores.pos, { yMin: -1e308, yMax: 0 }],
  ];

  for (const [caseName, store, bounds] of formatCases) {
    for (const [chartType, range] of chartKinds) {
      const svg = svgApi.renderChartSvg({
        document: h.document,
        sheetName: "Sheet1",
        sheetDataStore: store,
        width: 420,
        height: 260,
        chart: {
          chartType,
          title: caseName,
          dataRange: range,
          legend: "right",
          showGridlines: true,
          showDataLabels: true,
          showDataLabelPct: true,
          ...bounds,
        },
      });
      assertSvgHasNoNonFinite(svg, `${caseName}/${chartType}`);
    }
  }

  // Percent-formatted extreme value must not emit "Infinity%" in tick or data label.
  const pctSvg = svgApi.renderChartSvg({
    document: h.document,
    sheetName: "Sheet1",
    sheetDataStore: extremeStores.pct,
    width: 420,
    height: 260,
    chart: { chartType: "column", title: "P", dataRange: "A1:B3", legend: "right", showDataLabels: true },
  });
  assertSvgHasNoNonFinite(pctSvg, "extreme_percent");

  // Subnormal positive doughnut slices must not overflow TAU / total to Infinity/NaN.
  const subnormalDoughnutSvg = svgApi.renderChartSvg({
    document: h.document,
    sheetName: "Sheet1",
    sheetDataStore: {
      Sheet1: {
        A1: { value: "항목" }, B1: { value: "값" },
        A2: { value: "A" }, B2: { value: "1e-323" },
        A3: { value: "B" }, B3: { value: "1e-323" },
      },
    },
    width: 420,
    height: 260,
    chart: { chartType: "doughnut", title: "Sub", dataRange: "A1:B3", legend: "right", showDataLabels: true, showDataLabelPct: true },
  });
  assertSvgHasNoNonFinite(subnormalDoughnutSvg, "subnormal_doughnut");

  // 5. Real WebKit badInput (e.g. typing 1e309 into <input type="number">) must fail closed.
  const badInputKit = {
    $: (id) => (id === "sheet-chart-y-min" ? { value: "", validity: { badInput: true } } : { value: "", validity: { badInput: false } }),
    val: () => "",
    checked: () => false,
  };
  assert.ok(fmtApi.readDialog(badInputKit).error, "readDialog must reject validity.badInput on numeric bound inputs");
  assert.throws(
    () => fmtApi.copyFormat({ yMin: [10], yMax: 20 }, {}, { strict: true }),
    /유한한 숫자/,
    "copyFormat must reject non-scalar bound types"
  );

  // 6. Small positive custom bounds (1e-13..5e-13) keep distinct ticks and stay strictly inside SVG viewport.
  const smallScale = fmtApi.resolveScale(svgApi.buildNiceScale, 1e-13, 5e-13, false, 5, { yMin: 1e-13, yMax: 5e-13 });
  assert.ok(smallScale.ticks.length >= 2 && smallScale.ticks[0] > 0 && Math.abs(smallScale.ticks[smallScale.ticks.length - 1] - 5e-13) < 5e-22);
  for (let i = 1; i < smallScale.ticks.length; i += 1) {
    assert.ok(smallScale.ticks[i] > smallScale.ticks[i - 1], `smallScale ticks must strictly increase: ${smallScale.ticks}`);
  }
  const smallStore = {
    Sheet1: {
      A1: { value: "X" }, B1: { value: "Y" },
      A2: { value: "A" }, B2: { value: "2e-13" },
      A3: { value: "B" }, B3: { value: "4e-13" },
    },
  };
  const smallColSvg = svgApi.renderChartSvg({
    document: h.document, sheetName: "Sheet1", sheetDataStore: smallStore, width: 420, height: 260,
    chart: { chartType: "column", title: "Small", dataRange: "A1:B3", legend: "right", yMin: 1e-13, yMax: 5e-13, showGridlines: true },
  });
  for (const line of smallColSvg.querySelectorAll(".eo-chart-gridline")) {
    const y1 = Number(line.getAttribute("y1"));
    assert.ok(y1 >= 30 && y1 <= 245, `small-bound gridline escaped SVG viewport: y1=${y1}`);
  }

  // 7. Single-bound scales honor large bounds (1e20 / -1e20) and do not corrupt fractional ranges.
  const largeMinSc = fmtApi.resolveScale(svgApi.buildNiceScale, 0, 100, true, 5, { yMin: 1e20 });
  assert.equal(largeMinSc.min, 1e20);
  assert.ok(largeMinSc.max > 1e20);
  const largeNegMaxSc = fmtApi.resolveScale(svgApi.buildNiceScale, 0, 100, true, 5, { yMax: -1e20 });
  assert.equal(largeNegMaxSc.max, -1e20);
  assert.ok(largeNegMaxSc.min < -1e20);
  const fracMaxSc = fmtApi.resolveScale(svgApi.buildNiceScale, 0.1, 0.5, true, 5, { yMax: 0.6 });
  assert.equal(fracMaxSc.min, 0);
  assert.equal(fracMaxSc.max, 0.6);

  // 8. Large offset narrow spread (1e12..1e12+10) must produce strictly increasing ticks.
  const narrowLarge = svgApi.buildNiceScale(1e12, 1e12 + 10, false, 5);
  assert.ok(narrowLarge.ticks.length >= 2);
  for (let i = 1; i < narrowLarge.ticks.length; i += 1) {
    assert.ok(narrowLarge.ticks[i] > narrowLarge.ticks[i - 1], `narrowLarge ticks collapsed: ${narrowLarge.ticks}`);
  }

  // 9. Pie and doughnut charts with [1e308, 1e308] normalize by maxVal and render 2 valid slices (50% each).
  const extremePieStore = {
    Sheet1: {
      A1: { value: "X" }, B1: { value: "Y" },
      A2: { value: "A" }, B2: { value: "1e308" },
      A3: { value: "B" }, B3: { value: "1e308" },
    },
  };
  for (const kind of ["pie", "doughnut"]) {
    const s = svgApi.renderChartSvg({
      document: h.document, sheetName: "Sheet1", sheetDataStore: extremePieStore, width: 420, height: 260,
      chart: { chartType: kind, title: kind, dataRange: "A1:B3", legend: "right", showDataLabels: true, showDataLabelPct: true },
    });
    assertSvgHasNoNonFinite(s, `extreme_${kind}_normalized`);
    assert.equal(s.querySelectorAll(".eo-chart-slice").length, 2, `${kind} [1e308, 1e308] must render 2 normalized slices`);
    assert.equal(s.querySelector(".eo-chart-empty"), null, `${kind} [1e308, 1e308] must not fall back to empty`);
  }
});
