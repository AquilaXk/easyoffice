import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const clickMenu = (document, cmd) => {
  const item = document.querySelector(`[data-studio-menu-cmd="${cmd}"]`);
  assert.ok(item, `missing menu item ${cmd}`);
  item.click();
};

test("DOC hyphenation menu, options dialog, undo, save payload, and bounds work end-to-end", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-p15-hy" });
  await flushAsyncTurns(10);
  const { document } = h;
  const editor = document.getElementById("doc-editor");
  const metaApi = h.host.__EASYOFFICE_SAVE_DOC_META__;

  // Auto hyphenation menu command
  clickMenu(document, "layout-hyphen-auto");
  assert.equal(editor.dataset.eoHyphenation, "auto");
  let payload = metaApi.wordMetaPayload(editor.dataset.eoWordMeta);
  assert.equal(payload.hyphenation?.auto, true);
  assert.equal(payload.hyphenation?.caps, true);

  // Options dialog: disable caps, set zone to 10mm (~567 twips), limit to 2
  clickMenu(document, "layout-hyphen-options");
  const dlg = document.getElementById("doc-hyphenation-dialog");
  assert.equal(dlg.open, true);
  document.getElementById("doc-hy-auto").checked = true;
  document.getElementById("doc-hy-caps").checked = false;
  document.getElementById("doc-hy-zone").value = "10.0";
  document.getElementById("doc-hy-limit").value = "2";
  document.getElementById("btn-doc-hy-ok").click();
  assert.equal(dlg.open, false);

  payload = metaApi.wordMetaPayload(editor.dataset.eoWordMeta);
  assert.equal(payload.hyphenation?.auto, true);
  assert.equal(payload.hyphenation?.caps, false);
  assert.equal(payload.hyphenation?.limit, 2);
  assert.ok(Math.abs(payload.hyphenation.zoneTwips - 567) <= 2);
  assert.equal(editor.style.getPropertyValue("hyphenate-limit-lines"), "2");

  // Out-of-bounds dialog input stays open and sets status message
  clickMenu(document, "layout-hyphen-options");
  document.getElementById("doc-hy-zone").value = "999";
  document.getElementById("btn-doc-hy-ok").click();
  assert.equal(dlg.open, true);
  assert.ok(document.getElementById("doc-hy-status").textContent.includes("0.1~254mm"));
  dlg.close();

  // Undo reverts options back to auto-only
  clickMenu(document, "studio-undo");
  await flushAsyncTurns(8);
  payload = metaApi.wordMetaPayload(editor.dataset.eoWordMeta);
  assert.equal(payload.hyphenation?.caps, true);
  assert.equal(payload.hyphenation?.limit, undefined);
  assert.equal(editor.dataset.eoHyphenation, "auto");

  // Disable via menu command
  clickMenu(document, "layout-hyphen-none");
  assert.equal(editor.dataset.eoHyphenation, undefined);
  assert.equal(metaApi.wordMetaPayload(editor.dataset.eoWordMeta).hyphenation, undefined);

  // Open payload restores hyphenation
  const openedMeta = metaApi.wordMetaOfOpen(
    { title: "문서", hyphenation: { auto: true, caps: false, zoneTwips: 420, limit: 3 } },
    "a.docx",
  );
  assert.equal(metaApi.wordMetaPayload(openedMeta).hyphenation?.limit, 3);

  // Pages flavor hides DOC hyphenation menu
  editor.dataset.eoDocFlavor = "pages";
  h.document.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(4);
  const autoItem = document.querySelector('[data-studio-menu-cmd="layout-hyphen-auto"]');
  assert.ok(autoItem.closest("[hidden]"), "DOC hyphenation must be hidden in Pages mode");
});

test("multi-page screen sheets and printed pages render watermarks and margin line numbers across restart modes", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-p15-overlays" });
  await flushAsyncTurns(10);
  const { document } = h;
  const editor = document.getElementById("doc-editor");
  const overlays = h.host.__EASYOFFICE_DOC_PAGE_OVERLAYS__;
  const metaApi = h.host.__EASYOFFICE_SAVE_DOC_META__;

  // Build synthetic 2-page layout plan with 4 paragraphs (2 on page 0, 2 on page 1; section break after p1)
  const makeP = (text, secBreak) => {
    const p = document.createElement("p");
    p.textContent = text;
    if (secBreak) p.dataset.eoSectionBreak = secBreak;
    return p;
  };
  const p0 = makeP("첫 줄");
  const p1 = makeP("둘째 문단", "nextPage");
  const p2 = makeP("둘째 쪽 첫 문단");
  const p3 = makeP("둘째 쪽 둘째 문단");

  const geo = { width: 794, height: 1123, pitch: 1139, gap: 16, contentTop: 96, contentHeight: 931, padLeft: 96, padRight: 96 };
  const plan = {
    geo,
    pageCount: 2,
    units: [
      { el: p0, top: 96, height: 40, lh: 20, lines: true, page: 0, endPage: 0 }, // 2 lines
      { el: p1, top: 144, height: 40, lh: 20, lines: true, page: 0, endPage: 0 }, // 2 lines
      { el: p2, top: 1139 + 96, height: 60, lh: 20, lines: true, page: 1, endPage: 1 }, // 3 lines
      { el: p3, top: 1139 + 164, height: 20, lh: 20, lines: true, page: 1, endPage: 1 }, // 1 line
    ],
  };

  // 1) newPage restart + countBy 1
  const byPageNewPage = overlays.computeLineNumbers(plan, { start: 1, countBy: 1, distance: 0, restart: "newPage" });
  assert.deepEqual(byPageNewPage[0].map((x) => x.text), ["1", "2", "3", "4"]);
  assert.deepEqual(byPageNewPage[1].map((x) => x.text), ["1", "2", "3", "4"]);

  // 2) continuous + countBy 2
  const byPageCont = overlays.computeLineNumbers(plan, { start: 1, countBy: 2, distance: 150, restart: "continuous" });
  assert.deepEqual(byPageCont[0].map((x) => x.text), ["2", "4"]);
  assert.deepEqual(byPageCont[1].map((x) => x.text), ["6", "8"]);

  // 3) newSection restart (resets after p1's section break, starting at 10)
  const byPageSec = overlays.computeLineNumbers(plan, { start: 10, countBy: 1, distance: 0, restart: "newSection" });
  assert.deepEqual(byPageSec[0].map((x) => x.text), ["10", "11", "12", "13"]);
  assert.deepEqual(byPageSec[1].map((x) => x.text), ["10", "11", "12", "13"]);

  // 4) Screen sheet overlay rendering on EVERY sheet
  editor.dataset.eoWordMeta = metaApi.packWordMeta({
    watermark: "대외비",
    lineNumbers: { start: 1, countBy: 1, distance: 300, restart: "continuous" },
    hyphenation: { auto: true, caps: true, limit: 2 },
  });
  editor.dataset.eoWatermarkText = "대외비";
  h.host.__EASYOFFICE_DOC_HYPHENATION__.sync(editor);

  const layer = document.createElement("footer");
  layer.className = "doc-page-layer";
  for (let k = 0; k < 2; k += 1) {
    const sheet = document.createElement("i");
    sheet.className = "doc-page-sheet";
    layer.appendChild(sheet);
  }
  overlays.renderSheetOverlays(editor, layer, plan);
  assert.equal(layer.querySelectorAll(".eo-page-watermark").length, 2);
  assert.equal(layer.children[0].querySelector(".eo-page-watermark").textContent, "대외비");
  assert.equal(layer.children[1].querySelector(".eo-page-watermark").textContent, "대외비");
  assert.deepEqual(
    Array.from(layer.children[0].querySelectorAll(".eo-line-num")).map((el) => el.textContent),
    ["1", "2", "3", "4"],
  );
  assert.deepEqual(
    Array.from(layer.children[1].querySelectorAll(".eo-line-num")).map((el) => el.textContent),
    ["5", "6", "7", "8"],
  );
  assert.equal(layer.children[0].querySelector(".eo-page-linenums").style.getPropertyValue("--pg-ln-gap"), "20px");

  // 5) Print page overlays render on EVERY printed page and propagate hyphenation
  const printPages = [document.createElement("div"), document.createElement("div")];
  overlays.renderPrintOverlays(document, editor, plan, printPages);
  assert.equal(printPages[0].querySelector(".eo-page-watermark").textContent, "대외비");
  assert.equal(printPages[0].querySelector(".eo-page-watermark .eo-page-watermark-text").textContent, "대외비");
  assert.equal(printPages[1].querySelector(".eo-page-watermark").textContent, "대외비");
  assert.equal(printPages[0].dataset.eoHyphenation, "auto");
  assert.equal(printPages[1].querySelectorAll(".eo-line-num").length, 4);

  // 6) Multi-page table allocates total row count across spanned pages (no double counting),
  //    and a non-text section break (<hr data-eo-section-break="nextPage">) still resets section numbering.
  const tbl = document.createElement("table");
  for (let r = 0; r < 10; r += 1) {
    const tr = document.createElement("tr");
    tr.appendChild(document.createElement("td"));
    tbl.appendChild(tr);
  }
  const hr = document.createElement("hr");
  hr.dataset.eoSectionBreak = "nextPage";
  const afterSec = document.createElement("p");
  const multiPlan = {
    geo: { pitch: 1143, contentTop: 100, contentHeight: 900 },
    pageCount: 3,
    units: [
      { el: tbl, top: 640, height: 700, lh: 20, page: 0, endPage: 1 },
      { el: hr, top: 1400, height: 4, lh: 20, page: 1, endPage: 1 },
      { el: afterSec, top: 2386, height: 40, lh: 20, page: 2, endPage: 2 },
    ],
  };
  const multiByPage = overlays.computeLineNumbers(multiPlan, { start: 1, countBy: 1, distance: 0, restart: "newSection" });
  const totalTableLines = multiByPage[0].length + multiByPage[1].length;
  assert.equal(totalTableLines, 10, `10-row multi-page table must produce 10 line numbers total, got ${totalTableLines}`);
  assert.deepEqual(multiByPage[2].map((x) => x.text), ["1", "2"], "section break on <hr> must reset line numbers to 1");
});
