import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, rangeOf, p } from "./test-support/doc-run-harness.mjs";

// 디자인 ▸ 페이지 배경 ▸ 페이지 색 and the 페이지 테두리 tab of 테두리 및 음영 (PD-446).

const byId = (h, id) => h.document.getElementById(id);
const run = async (h, cmd) => {
  h.userClick(studioItem(h.document, cmd));
  await flushAsyncTurns(8);
};
const click = (h, id) => h.userClick(byId(h, id));
const clickEach = (h, selector) => h.userClick(h.document.querySelector(selector));
const change = (h, id, value) => {
  const el = byId(h, id);
  el.value = String(value);
  el.dispatchEvent({ type: "change", target: el, bubbles: true });
};
const payload = (h) => h.host.__EASYOFFICE_SAVE_DOC_META__.collectDocAnnotations(h.editor);
const metaOf = (h) => h.host.__EASYOFFICE_SAVE_DOC_META__.readWordMeta(h.editor.dataset.eoWordMeta);
const line = (extra = {}) => ({ style: "single", eighths: 4, color: "", space: 24, ...extra });
const readBorder = (raw) => h0.host.__EASYOFFICE_SAVE_DOC_META__.readWordMeta(JSON.stringify({ pageBorder: raw })).pageBorder;

const h0 = await createRunHarness([p("본문")]);

test("페이지 색 picks a color, shows it, saves it and goes back with one undo step", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "layout-page-color");
  assert.equal(byId(h, "doc-page-color-dialog").open, true);
  change(h, "doc-pc-color", "#fff2cc");
  click(h, "btn-doc-pc-ok");
  await flushAsyncTurns(6);
  assert.equal(payload(h).pageColor, "FFF2CC");
  assert.equal(h.editor.style.getPropertyValue("--doc-page-color"), "#FFF2CC");
  await run(h, "layout-page-color");
  assert.equal(byId(h, "doc-pc-color").value, "#fff2cc", "the dialog shows what the document has");
  h.userClick(byId(h, "doc-page-color-dialog").querySelector("[data-dialog-close]"));
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(8);
  assert.equal(payload(h).pageColor, undefined);
  assert.equal(h.editor.style.getPropertyValue("--doc-page-color"), "");
});

test("페이지 색 with 색 없음 removes the color", async () => {
  const h = await createRunHarness([p("본문")]);
  h.editor.dataset.eoWordMeta = JSON.stringify({ pageColor: "A0B0C0" });
  await run(h, "layout-page-color");
  const none = Array.from(byId(h, "doc-pc-color-host").querySelectorAll("button")).find((b) => b.textContent === "색 없음");
  assert.ok(none, "the palette has 색 없음");
  h.userClick(none);
  click(h, "btn-doc-pc-ok");
  await flushAsyncTurns(6);
  assert.equal(payload(h).pageColor, undefined);
  assert.equal(h.editor.dataset.eoWordMeta, undefined);
});

test("a hostile page color is not kept", () => {
  for (const bad of ["red", "#FFF2CC", "FFF2CC;x", "<b>", "12345", 7, null, { a: 1 }]) {
    assert.equal(h0.host.__EASYOFFICE_SAVE_DOC_META__.readWordMeta(JSON.stringify({ pageColor: bad })).pageColor, undefined, String(bad));
  }
  assert.equal(h0.host.__EASYOFFICE_SAVE_DOC_META__.readWordMeta(JSON.stringify({ pageColor: "a0b0c0" })).pageColor, "A0B0C0");
});

test("a hostile page border is cleaned: width, distance, style, color, effect and sides", () => {
  assert.equal(readBorder({ top: line({ eighths: 1 }) }), undefined);
  assert.equal(readBorder({ top: line({ eighths: 97 }) }), undefined);
  assert.equal(readBorder({ top: line({ eighths: 4.5 }) }), undefined);
  assert.equal(readBorder({ top: line({ space: 32 }) }), undefined);
  assert.equal(readBorder({ top: line({ space: -1 }) }), undefined);
  assert.equal(readBorder({ top: line({ style: "wavy" }) }), undefined);
  assert.equal(readBorder({ top: line({ color: "javascript:1" }) }), undefined);
  assert.equal(readBorder({ top: "single", left: 5, right: null }), undefined);
  assert.equal(readBorder("box"), undefined);
  assert.equal(readBorder([]), undefined);
  const kept = readBorder({ top: line({ eighths: 97 }), left: line({ color: "ff0000" }), bottom: "x", effect: "glow", fromText: "yes", evil: { a: 1 } });
  assert.deepEqual(kept, { left: line({ color: "FF0000" }), fromText: false, effect: "none" }, "only the sides that hold are kept");
});

test("페이지 테두리 opens without a paragraph, and 상자 + 확인 sets the border on every side", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "layout-page-border");
  const dialog = byId(h, "doc-para-border-dialog");
  assert.equal(dialog.open, true);
  assert.equal(dialog.querySelector('[data-pb-pane="page"]').hidden, false, "it opens on the page border tab");
  assert.equal(dialog.querySelector('[data-pb-pane="border"]').hidden, true);
  assert.equal(dialog.querySelector('[data-pg-preset="none"]').getAttribute("aria-pressed"), "true");
  clickEach(h, '[data-pg-preset="box"]');
  clickEach(h, '[data-pg-style="double"]');
  change(h, "doc-pg-width", "12");
  change(h, "doc-pg-from", "text");
  byId(h, "doc-pg-space").value = "10";
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  const border = payload(h).pageBorder;
  const side = { style: "double", eighths: 12, space: 10 };
  assert.deepEqual(border, { fromText: true, effect: "none", top: side, right: side, bottom: side, left: side });
  assert.equal(dialog.open, false);
  assert.match(byId(h, "status-command-feedback").textContent, /페이지 테두리 적용 완료/);
  // The next opening shows it, and 없음 + 확인 takes it away in one undo step.
  await run(h, "layout-page-border");
  assert.equal(dialog.querySelector('[data-pg-preset="box"]').getAttribute("aria-pressed"), "true");
  assert.equal(byId(h, "doc-pg-space").value, "10");
  assert.equal(byId(h, "doc-pg-from").value, "text");
  clickEach(h, '[data-pg-preset="none"]');
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  assert.equal(payload(h).pageBorder, undefined);
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(8);
  assert.equal(payload(h).pageBorder.top.style, "double");
});

test("그림자 and 3차원 are one effect of the whole box; taking a side off makes it 사용자 지정", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "layout-page-border");
  clickEach(h, '[data-pg-preset="shadow"]');
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  assert.equal(payload(h).pageBorder.effect, "shadow");
  await run(h, "layout-page-border");
  const dialog = byId(h, "doc-para-border-dialog");
  assert.equal(dialog.querySelector('[data-pg-preset="shadow"]').getAttribute("aria-pressed"), "true");
  clickEach(h, '[data-pg-preset="threeD"]');
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  assert.equal(payload(h).pageBorder.effect, "threeD");
  await run(h, "layout-page-border");
  clickEach(h, '[data-pg-side="right"]');
  assert.equal(dialog.querySelector('[data-pg-preset="custom"]').getAttribute("aria-pressed"), "true");
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  const border = payload(h).pageBorder;
  assert.equal(border.effect, "none");
  assert.equal(border.right, undefined);
  assert.ok(border.top && border.bottom && border.left);
});

test("페이지 테두리 refuses a distance outside 0 to 31 pt and keeps the dialog open", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "layout-page-border");
  clickEach(h, '[data-pg-preset="box"]');
  byId(h, "doc-pg-space").value = "32";
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  assert.equal(byId(h, "doc-para-border-dialog").open, true);
  assert.equal(byId(h, "doc-pb-status").textContent, "간격은 0에서 31pt 사이여야 합니다");
  assert.equal(payload(h).pageBorder, undefined);
});

test("the paragraph tabs still need a paragraph and the 확인 of those tabs still sets the paragraph's border", async () => {
  const h = await createRunHarness([p("본문")]);
  await run(h, "format-borders");
  assert.equal(byId(h, "doc-para-border-dialog").open, false, "no caret, no paragraph tabs");
  assert.equal(byId(h, "status-command-feedback").textContent, "테두리를 넣을 문단 안에 커서를 놓으세요");
  const node = h.editor.firstChild.childNodes.find((n) => n.nodeType === 3) ?? h.editor.firstChild;
  h.selection.addRange(rangeOf(node, 0, node, 0));
  h.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(10);
  await run(h, "format-borders");
  const dialog = byId(h, "doc-para-border-dialog");
  assert.equal(dialog.open, true);
  assert.equal(dialog.querySelector('[data-pb-pane="border"]').hidden, false);
  clickEach(h, '[data-pb-preset="box"]');
  click(h, "btn-doc-pb-ok");
  await flushAsyncTurns(6);
  assert.equal(payload(h).pageBorder, undefined, "the page border is not touched");
});

test("the border box of a page: lines per side, distance from the page edge or from the text, and its effect", () => {
  const { showOn } = h0.host.__EASYOFFICE_DOC_PAGE_LOOK__;
  const doc = h0.document;
  const geo = { padTop: 113, padRight: 96, padBottom: 96, padLeft: 96 };
  const border = { top: line({ space: 6 }), left: line({ space: 6 }), bottom: line({ space: 6 }), right: line({ space: 6 }), fromText: false, effect: "shadow" };
  const fromPage = doc.createElement("div");
  showOn(doc, fromPage, border, geo);
  const box = fromPage.querySelector(".eo-page-border");
  assert.ok(box, "a box is added");
  assert.equal(box.dataset.eoEffect, "shadow");
  assert.equal(box.style.top, "8px", "6 pt from the page edge");
  assert.match(box.style.borderLeft, /solid/);
  const fromText = doc.createElement("div");
  showOn(doc, fromText, { ...border, fromText: true, effect: "none" }, geo);
  const inner = fromText.querySelector(".eo-page-border");
  assert.equal(inner.style.left, "87px", "the margin less the distance (8 px) less the line (1 px)");
  const noLayout = doc.createElement("div");
  showOn(doc, noLayout, { ...border, fromText: true }, undefined);
  assert.equal(noLayout.querySelector(".eo-page-border"), null, "a border from the text needs the page layout");
  const none = doc.createElement("div");
  showOn(doc, none, null, geo);
  assert.equal(none.children.length, 0);
});

test("배경색 및 이미지 인쇄 is off by default: the printed page has no page color, and the PDF export is not asked for it", async () => {
  const store = new Map();
  const storage = { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  const h = await createRunHarness([p("본문")], { localStorage: storage });
  h.editor.dataset.eoWordMeta = JSON.stringify({ pageColor: "FFF2CC" });
  const look = h.host.__EASYOFFICE_DOC_PAGE_LOOK__;
  const printed = () => {
    const page = h.document.createElement("div");
    h.host.__EASYOFFICE_DOC_PAGE_OVERLAYS__.renderPrintOverlays(h.document, h.editor, null, [page]);
    return page.style.backgroundColor;
  };
  assert.equal(look.printsBackground(), false);
  assert.equal(printed(), "");
  assert.deepEqual(look.pdfOptions(), {});
  // The switch in the print preview's tool bar turns it on, for the print and for the PDF.
  const group = byId(h, "pp-background-group");
  const button = byId(h, "btn-pp-background");
  assert.ok(group && button, "the print preview has the switch");
  assert.equal(button.textContent, "배경색 및 이미지 인쇄");
  h.userClick(button);
  await flushAsyncTurns(8);
  assert.equal(look.printsBackground(), true);
  assert.equal(store.get("easyoffice.doc-print-background"), "on");
  assert.match(printed(), /rgb\(255, 242, 204\)|#fff2cc/i);
  assert.deepEqual(look.pdfOptions(), { pdf: { printBackground: true } });
  h.userClick(button);
  await flushAsyncTurns(8);
  assert.equal(look.printsBackground(), false);
  assert.equal(printed(), "");
});

test("without a storage 배경색 및 이미지 인쇄 stays off and the switch does not throw", () => {
  const look = h0.host.__EASYOFFICE_DOC_PAGE_LOOK__;
  assert.equal(look.printsBackground(), false);
  assert.doesNotThrow(() => look.setPrintBackground(true));
});

test("the page color and border go through the settings of an opened file and back into the save payload", () => {
  const meta = h0.host.__EASYOFFICE_SAVE_DOC_META__;
  const packed = meta.wordMetaOfOpen({ pageColor: "E2EFDA", pageBorder: { top: { style: "dashed", eighths: 8, space: 12 }, fromText: true, effect: "shadow" } }, "a.docx");
  const out = meta.wordMetaPayload(packed);
  assert.equal(out.pageColor, "E2EFDA");
  assert.deepEqual(out.pageBorder, { fromText: true, effect: "shadow", top: { style: "dashed", eighths: 8, space: 12 } });
});
