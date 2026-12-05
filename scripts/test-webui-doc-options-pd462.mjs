import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, p } from "./test-support/doc-run-harness.mjs";

// 파일 ▸ 옵션 ▸ 표시 (PD-462): 항상 화면에 이러한 서식 표시 and 인쇄 옵션 ▸ 배경색 및 이미지 인쇄.

const byId = (h, id) => h.document.getElementById(id);
const run = async (h, cmd) => {
  h.userClick(studioItem(h.document, cmd));
  await flushAsyncTurns(8);
};
const check = (h, id, value) => {
  byId(h, id).checked = value;
};
const confirm = async (h) => {
  h.userClick(byId(h, "btn-doc-opt-ok"));
  await flushAsyncTurns(6);
};
const printedPage = (h) => {
  const page = h.document.createElement("div");
  h.host.__EASYOFFICE_DOC_PAGE_OVERLAYS__.renderPrintOverlays(h.document, h.editor, null, [page]);
  return page;
};

test("옵션 opens the 표시 tab with the sections of the official window, everything off but 단락 표시", async () => {
  const h = await createRunHarness([p("본문")]);
  h.editor.dataset.showParaMarks = "true";
  await run(h, "doc-options");
  const dialog = byId(h, "doc-options-dialog");
  assert.equal(dialog.open, true);
  assert.deepEqual(
    Array.from(dialog.querySelectorAll("legend")).map((l) => l.textContent),
    ["항상 화면에 이러한 서식 표시", "인쇄 옵션"],
  );
  assert.equal(dialog.querySelector(".dialog-tab").textContent, "표시");
  assert.equal(byId(h, "doc-opt-tab-marks").checked, false);
  assert.equal(byId(h, "doc-opt-para-marks").checked, true);
  assert.equal(byId(h, "doc-opt-ctrl-marks").checked, false);
  assert.equal(byId(h, "doc-opt-print-background").checked, false);
});

test("단락 표시 and 모든 서식 표시 press the toolbar's own switches", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "doc-options");
  const before = h.editor.dataset.showCtrlMarks === "true";
  check(h, "doc-opt-ctrl-marks", !before);
  await confirm(h);
  assert.equal(h.editor.dataset.showCtrlMarks === "true", !before);
  await run(h, "doc-options");
  assert.equal(byId(h, "doc-opt-ctrl-marks").checked, !before, "the dialog shows the document's state");
});

test("탭 문자 sets the attribute the style sheet reads and 취소 changes nothing", async () => {
  const h = await createRunHarness([p("본문")]);
  const root = h.document.documentElement;
  await run(h, "doc-options");
  check(h, "doc-opt-tab-marks", true);
  h.userClick(byId(h, "doc-options-dialog").querySelector(".dialog-footer [data-dialog-close]"));
  assert.notEqual(root.dataset.eoShowTabMarks, "true");
  await run(h, "doc-options");
  check(h, "doc-opt-tab-marks", true);
  await confirm(h);
  assert.equal(root.dataset.eoShowTabMarks, "true");
  await run(h, "doc-options");
  check(h, "doc-opt-tab-marks", false);
  await confirm(h);
  assert.equal(root.dataset.eoShowTabMarks, "false");
});

test("배경색 및 이미지 인쇄 is off by default: no page color on the printed pages and none in the PDF payload", async () => {
  const h = await createRunHarness([p("본문")]);
  h.editor.dataset.eoWordMeta = JSON.stringify({ pageColor: "FFF2CC" });
  assert.equal(printedPage(h).style.backgroundColor, "");
  assert.deepEqual(h.host.__EASYOFFICE_DOC_OPTIONS__.savePdfField(), {});
});

test("배경색 및 이미지 인쇄 puts the page color on the printed pages and printBackground in the PDF payload", async () => {
  const h = await createRunHarness([p("본문")]);
  h.editor.dataset.eoWordMeta = JSON.stringify({ pageColor: "FFF2CC" });
  await run(h, "doc-options");
  check(h, "doc-opt-print-background", true);
  await confirm(h);
  assert.equal(printedPage(h).style.backgroundColor, "#FFF2CC");
  assert.deepEqual(h.host.__EASYOFFICE_DOC_OPTIONS__.savePdfField(), { pdf: { printBackground: true } });
  delete h.editor.dataset.eoWordMeta;
  assert.equal(printedPage(h).style.backgroundColor, "", "a document without a page color prints none");
  await run(h, "doc-options");
  check(h, "doc-opt-print-background", false);
  await confirm(h);
  assert.deepEqual(h.host.__EASYOFFICE_DOC_OPTIONS__.savePdfField(), {});
});
