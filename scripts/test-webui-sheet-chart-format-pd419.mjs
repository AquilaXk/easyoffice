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
