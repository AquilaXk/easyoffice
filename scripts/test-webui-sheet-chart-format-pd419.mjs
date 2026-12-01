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
