import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { createRunHarness, rangeOf, p } from "./test-support/doc-run-harness.mjs";

const openPages = async (content = [p("가나다라 Hello")]) => {
  const h = await createRunHarness(content);
  h.editor.dataset.eoDocFlavor = "pages";
  h.document.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(10);
  return h;
};

const changeVal = (el, val) => {
  el.value = String(val);
  el.dispatchEvent({ type: "change", target: el, bubbles: true });
};

const changeChecked = (el, checked) => {
  el.checked = checked;
  el.dispatchEvent({ type: "change", target: el, bubbles: true });
};

const selectWhole = async (h) => {
  const para = h.editor.querySelector("p");
  const r = rangeOf(para.firstChild, 0, para.lastChild, para.lastChild.textContent?.length ?? 0);
  h.selection.addRange(r);
  h.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(6);
};

test("Pages format sidebar 추가 tab wires ligatures, baseline shift, capitals, drop cap, outline and shadow", async () => {
  const h = await openPages([p("Hello world")]);
  const doc = h.document;
  const byId = (id) => doc.getElementById(id);

  h.userClick(byId("btn-pages-tab-more"));
  await flushAsyncTurns(4);
  assert.equal(byId("pages-pane-more").hidden, false);
  assert.equal(byId("pages-pane-style").hidden, true);

  await selectWhole(h);
  changeVal(byId("pages-insp-caps"), "all");
  changeVal(byId("pages-insp-ligatures"), "3");
  changeVal(byId("pages-insp-baseline"), "4.5");
  changeChecked(byId("pages-insp-outline"), true);
  changeChecked(byId("pages-insp-shadow"), true);
  await flushAsyncTurns(6);

  const runs = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor)[0].runs;
  assert.ok(runs.some((r) => (r.textFx & 4) !== 0), "allCaps set via 추가 tab");
  assert.ok(runs.some((r) => (r.openType & 15) === 3), "ligatures set via 추가 tab");
  assert.ok(runs.some((r) => r.positionHalfPt === 9), "baseline shift 4.5pt = 9 half-pt");
  assert.ok(runs.some((r) => r.textOutlineColor === "000000"), "outline set");
  assert.ok(runs.some((r) => r.textShadow === true), "shadow set");

  // Drop cap toggle on paragraph
  changeVal(byId("pages-insp-dropcap-lines"), "4");
  changeChecked(byId("pages-insp-dropcap"), true);
  await flushAsyncTurns(6);
  const cap = h.editor.querySelector("[data-eo-dropcap]");
  assert.ok(cap, "drop cap paragraph created");
  assert.match(cap.dataset.eoDropcap, /^4,drop/);

  changeChecked(byId("pages-insp-dropcap"), false);
  await flushAsyncTurns(6);
  assert.equal(h.editor.querySelector("[data-eo-dropcap]"), null, "drop cap removed");
});

test("Pages format sidebar text fill supports gradient & validated image fill and rejects hostile payloads", async () => {
  const h = await openPages([p("색상 테스트")]);
  const doc = h.document;
  const byId = (id) => doc.getElementById(id);
  const pagesUi = h.host.__EASYOFFICE_PAGES_UI__;

  await selectWhole(h);
  changeVal(byId("pages-insp-fill-mode"), "gradient");
  await flushAsyncTurns(4);
  assert.equal(byId("pages-insp-grad-row").hidden, false);
  const gradSpan = h.editor.querySelector(".eo-text-grad");
  assert.ok(gradSpan, "gradient class applied to run");
  assert.match(gradSpan.dataset.eoTgrad, /^1E5EFF,0EA5E9,90$/);

  // Hostile SVG/script image fill must be rejected Fail-Closed
  await selectWhole(h);
  assert.equal(pagesUi.applyTextFillMode("image", "data:image/svg+xml;base64,PHN2Zz4="), false);
  assert.equal(h.editor.querySelector(".eo-text-img"), null);

  // Valid PNG data URL succeeds
  const tinyPng = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII=";
  assert.equal(pagesUi.applyTextFillMode("image", tinyPng), true);
  assert.ok(h.editor.querySelector(".eo-text-img"), "valid PNG image fill applied");

  // Reset to solid removes gradient/image fill classes
  await selectWhole(h);
  changeVal(byId("pages-insp-fill-mode"), "solid");
  await flushAsyncTurns(4);
  assert.equal(h.editor.querySelector(".eo-text-img"), null);
  assert.equal(h.editor.querySelector(".eo-text-grad"), null);
});

test("Pages layout tab wires right indent, columns and tab stops; document sidebar edits page setup inline", async () => {
  const h = await openPages([p("레이아웃 문단")]);
  const doc = h.document;
  const byId = (id) => doc.getElementById(id);

  h.userClick(byId("btn-pages-tab-layout"));
  await flushAsyncTurns(4);
  await selectWhole(h);

  changeVal(byId("pages-insp-indent-right"), "1.5");
  changeVal(byId("pages-insp-cols"), "2");
  changeVal(byId("pages-insp-col-gap"), "15");
  changeVal(byId("pages-insp-tab-pos"), "25");
  h.userClick(byId("btn-pages-insp-tab-add"));
  await flushAsyncTurns(6);

  const para = h.editor.querySelector("p");
  assert.ok(parseFloat(para.style.paddingRight) > 40, "right indent written to paragraph");
  assert.equal(h.editor.style.columnCount, "2", "column count set from layout tab");
  assert.match(byId("pages-insp-tab-summary").textContent, /25\.0mm/, "tab stop added and summarized");

  // Switch to Document sidebar and mutate paper, orientation, margins, and header/footer checkboxes
  h.userClick(doc.querySelector('[data-pages-sidebar-toggle="document"]'));
  await flushAsyncTurns(4);
  changeVal(byId("pages-doc-paper"), "Letter");
  h.userClick(byId("btn-pages-doc-landscape"));
  changeVal(byId("pages-doc-margin-top"), "3.0");
  await flushAsyncTurns(6);

  const core = h.host.__EASYOFFICE_DOC_PAGE_SETUP_CORE__;
  const setup = core.parse(h.editor.dataset.eoPage);
  assert.ok(setup, "inline document sidebar wrote valid data-eo-page");
  assert.ok(setup.width > setup.height, "landscape orientation applied");
  assert.match(byId("pages-insp-margin-summary").textContent, /상단 3\.0/, "margin summary reflects live eoPage");

  // Hostile oversized margin rejected Fail-Closed
  changeVal(byId("pages-doc-margin-left"), "19.5");
  changeVal(byId("pages-doc-margin-right"), "19.5");
  await flushAsyncTurns(4);
  const afterHostile = core.parse(h.editor.dataset.eoPage);
  assert.equal(core.violation(afterHostile, "DOC", true), null, "invalid margins rejected Fail-Closed");

  // Header checkbox adds and removes header section
  changeChecked(byId("pages-doc-header-chk"), true);
  await flushAsyncTurns(6);
  assert.ok(h.editor.querySelector('section[data-eo-hf="header"]'), "header section created");
  changeChecked(byId("pages-doc-header-chk"), false);
  await flushAsyncTurns(6);
  assert.equal(h.editor.querySelector('section[data-eo-hf="header"]'), null, "header section removed");
});
