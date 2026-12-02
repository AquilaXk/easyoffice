import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);

test("PD-426: 서식 파일 갤러리, 도형·차트 재편집, 양식 컨트롤 토글·저장, 편지 병합 데이터 원본·미리 보기·일괄 병합", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-doc-pd426" });
  await flushAsyncTurns(10);

  // 1. Template gallery via native menu file:doc-template-new
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("file:doc-template-new"), true);
  const tplDlg = byId(h, "doc-template-dialog");
  assert.equal(tplDlg.open, true);
  h.userClick(tplDlg.querySelector('[data-template-id="minutes"]'));
  h.userClick(byId(h, "btn-doc-template-ok"));
  assert.equal(tplDlg.open, false);
  assert.match(byId(h, "doc-editor").textContent, /회의록/);

  // 2. Insert shape, then double-click to re-edit format and text in-place
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:shape"), true);
  await flushAsyncTurns(5);
  const shapeDlg = byId(h, "doc-shape-dialog");
  assert.equal(shapeDlg.open, true);
  byId(h, "doc-shape-type").value = "diamond";
  byId(h, "doc-shape-text").value = "초안 도형";
  byId(h, "doc-shape-stroke-w").value = "3";
  h.userClick(byId(h, "btn-doc-shape-ok"));
  await flushAsyncTurns(5);
  const shapeFig = byId(h, "doc-editor").querySelector("figure.eo-doc-shape");
  assert.ok(shapeFig);
  assert.equal(shapeFig.dataset.eoShape, "diamond");
  assert.equal(shapeFig.querySelector(".eo-doc-shape-text").textContent, "초안 도형");

  // Re-open shape dialog via dblclick on figure and edit
  shapeFig.dispatchEvent({ type: "dblclick", target: shapeFig, bubbles: true });
  assert.equal(shapeDlg.open, true);
  assert.equal(byId(h, "btn-doc-shape-delete").hidden, false);
  byId(h, "doc-shape-type").value = "rightArrow";
  byId(h, "doc-shape-text").value = "수정 도형";
  h.userClick(byId(h, "btn-doc-shape-ok"));
  assert.equal(shapeFig.dataset.eoShape, "rightArrow");
  assert.equal(shapeFig.querySelector(".eo-doc-shape-text").textContent, "수정 도형");

  // Save payload maps shape to RichTextBox
  const payloadWithShape = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(byId(h, "doc-editor"));
  assert.ok(payloadWithShape.some((b) => Array.isArray(b.textBoxes) && b.textBoxes.length === 1));

  // 3. Insert chart, then double-click to edit title/type/legend in-place
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:chart"), true);
  await flushAsyncTurns(5);
  const chartDlg = byId(h, "doc-chart-dialog");
  assert.equal(chartDlg.open, true);
  byId(h, "doc-chart-title-input").value = "1차 차트";
  h.userClick(byId(h, "btn-doc-chart-ok"));
  const chartFig = byId(h, "doc-editor").querySelector("figure.eo-doc-chart");
  assert.ok(chartFig);
  assert.equal(chartFig.querySelector(".eo-doc-chart-title").textContent, "1차 차트");

  chartFig.dispatchEvent({ type: "dblclick", target: chartFig, bubbles: true });
  assert.equal(chartDlg.open, true);
  assert.equal(byId(h, "btn-doc-chart-delete").hidden, false);
  byId(h, "doc-chart-type").value = "line";
  byId(h, "doc-chart-legend").value = "bottom";
  byId(h, "doc-chart-title-input").value = "2차 수정 차트";
  h.userClick(byId(h, "btn-doc-chart-ok"));
  assert.equal(chartFig.dataset.eoChart, "line");
  assert.equal(chartFig.dataset.eoChartLegend, "bottom");
  assert.equal(chartFig.querySelector(".eo-doc-chart-title").textContent, "2차 수정 차트");

  // 4. Form controls via native menu insert:doc-form-control (checkbox toggle + dropdown cycle + save payload)
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:doc-form-control"), true);
  const formDlg = byId(h, "doc-form-dialog");
  assert.equal(formDlg.open, true);
  byId(h, "doc-form-kind").value = "checkbox";
  byId(h, "doc-form-label").value = "승인 확인";
  byId(h, "doc-form-checked").checked = false;
  h.userClick(byId(h, "btn-doc-form-ok"));
  const cb = byId(h, "doc-editor").querySelector('.eo-form-ctrl[data-eo-form="checkbox"]');
  assert.ok(cb);
  assert.equal(cb.dataset.eoFormChecked, "false");
  h.userClick(cb);
  assert.equal(cb.dataset.eoFormChecked, "true");
  assert.match(cb.textContent, /☑ 승인 확인/);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:doc-form-control"), true);
  byId(h, "doc-form-kind").value = "dropdown";
  byId(h, "doc-form-options").value = "1안, 2안, 3안";
  h.userClick(byId(h, "btn-doc-form-ok"));
  const dd = byId(h, "doc-editor").querySelector('.eo-form-ctrl[data-eo-form="dropdown"]');
  assert.ok(dd);
  assert.equal(dd.dataset.eoFormSelected, "0");
  h.userClick(dd);
  assert.equal(dd.dataset.eoFormSelected, "1");
  assert.match(dd.textContent, /2안/);

  const blocks = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(byId(h, "doc-editor"));
  const fcRuns = blocks.flatMap((b) => b.runs || []).filter((r) => r.formControl);
  assert.equal(fcRuns.length, 2);
  assert.equal(fcRuns[0].formControl.kind, "checkbox");
  assert.equal(fcRuns[0].formControl.checked, true);
  assert.equal(fcRuns[1].formControl.kind, "dropdown");
  assert.equal(fcRuns[1].formControl.selected, 1);

  // 5. Mail merge data source CSV + record navigation + live preview + batch merge all records
  const editor = byId(h, "doc-editor");
  const p = h.document.createElement("p");
  p.textContent = "수신: {{성명}} ({{부서}})";
  editor.replaceChildren(p);

  const mmData = h.host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
  const parsed = mmData.parseDataSourceText("성명,부서\n김철수,기획팀\n이영희,개발팀\n", "list.csv");
  assert.equal(parsed.records.length, 2);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:mailmerge"), true);
  await flushAsyncTurns(5);
  const mmDlg = byId(h, "doc-mailmerge-dialog");
  assert.equal(mmDlg.open, true);
  // Simulate data load via file input change or direct helper exposed on workspace panels
  const fileInput = byId(h, "doc-mailmerge-file-input");
  Object.defineProperty(fileInput, "files", {
    configurable: true,
    value: [{ name: "list.csv", text: async () => "성명,부서\n김철수,기획팀\n이영희,개발팀\n" }],
  });
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(10);
  assert.equal(byId(h, "doc-mailmerge-nav").hidden, false);
  assert.equal(byId(h, "doc-mailmerge-rec-label").textContent, "1 / 2");

  // Toggle live preview and navigate to record 2
  h.userClick(byId(h, "btn-doc-mailmerge-preview"));
  assert.equal(byId(h, "doc-mailmerge-preview").hidden, false);
  assert.match(byId(h, "doc-mailmerge-preview").textContent, /김철수 \(기획팀\)/);
  h.userClick(byId(h, "btn-doc-mailmerge-next"));
  assert.equal(byId(h, "doc-mailmerge-rec-label").textContent, "2 / 2");
  assert.match(byId(h, "doc-mailmerge-preview").textContent, /이영희 \(개발팀\)/);

  // Batch merge all records separated by page break
  h.userClick(byId(h, "btn-doc-mailmerge-all"));
  await flushAsyncTurns(10);
  assert.equal(mmDlg.open, false);
  const ps = editor.querySelectorAll("p");
  assert.equal(ps.length, 2);
  assert.equal(ps[0].textContent, "수신: 김철수 (기획팀)");
  assert.equal(ps[1].textContent, "수신: 이영희 (개발팀)");
  assert.equal(ps[1].dataset.eoBreak, "page");
});
