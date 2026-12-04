import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem, switchModule } from "./test-support/modules.mjs";

// PD-445: 모든 서식 지우기, 대/소문자 바꾸기, 다시 설정, 선택 창, 애니메이션 복사, 사용자 지정 슬라이드 쇼, 구역 of the slide editor.

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd445" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  return h;
}

const $ = (document, id) => document.getElementById(id);
const run = (h, name) => h.host.__EASYOFFICE_SLIDE_RUN_ACT__(name);
const status = (h) => $(h.document, "status-command-feedback").textContent;
const act = (document, name) => {
  const item = document.querySelector(`#menu-bar [data-slide-act="${name}"]`);
  assert.ok(item, `missing menu item ${name}`);
  return item;
};
const undo = async (h) => {
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(6);
};
const add = (canvas, over = {}) => canvas.addElement({ kind: "textbox", x: 40, y: 40, w: 300, h: 60, text: "hello world. second sentence", fontSizePt: 18, ...over });
const addSlides = async (h, n) => {
  for (let i = 0; i < n; i += 1) {
    h.userClick($(h.document, "btn-add-slide"));
    await flushAsyncTurns(3);
  }
};
const thumbRows = (document) => [...document.querySelectorAll("#slide-thumb-list > *")];

test("the menus carry the new commands with the official names", async () => {
  const h = await openSlide();
  const label = (name) => act(h.document, name).querySelector(".md-label").textContent;
  assert.equal(label("format-clear"), "모든 서식 지우기");
  assert.equal(label("text-case:sentence"), "문장 대/소문자");
  assert.equal(label("text-case:title"), "각 단어의 첫 글자를 대문자로");
  assert.equal(label("slide-reset"), "다시 설정");
  assert.equal(label("select-pane"), "선택 창…");
  assert.equal(label("anim-copy"), "애니메이션 복사");
  assert.equal(label("custom-shows"), "사용자 지정 슬라이드 쇼…");
  assert.equal(label("section-add"), "구역 추가");
  assert.equal(label("section-collapse"), "모두 축소");
});

test("the word processor and the slide window use one case module", async () => {
  const h = await openSlide();
  const core = h.host.__EASYOFFICE_TEXT_CASE_CORE__;
  const doc = h.host.__EASYOFFICE_DOC_TEXT_CASE__;
  assert.equal(doc.convert, core.convert);
  assert.equal(doc.freshState, core.freshState);
  assert.equal(doc.nextInCycle, core.nextInCycle);
});

test("대/소문자 바꾸기 changes a whole object, keeps the runs' formats and is one undo step", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  add(canvas, { y: 140, text: "ABC DEF" });
  const [a, b] = canvas.getElements().map((e) => e.id);
  canvas.setSelectedIds([a, b]);
  assert.equal(run(h, "text-case:upper"), true);
  assert.deepEqual(canvas.getElements().map((e) => e.text), ["HELLO WORLD. SECOND SENTENCE", "ABC DEF"]);
  run(h, "text-case:sentence");
  assert.deepEqual(canvas.getElements().map((e) => e.text), ["Hello world. Second sentence", "Abc def"]);
  run(h, "text-case:title");
  assert.equal(canvas.getElements()[0].text, "Hello World. Second Sentence");
  run(h, "text-case:toggle");
  assert.equal(canvas.getElements()[0].text, "hELLO wORLD. sECOND sENTENCE");
  await undo(h);
  assert.equal(canvas.getElements()[0].text, "Hello World. Second Sentence", "one undo step");
  canvas.clearSelection();
  run(h, "text-case:lower");
  assert.match(status(h), /텍스트 상자나 도형을 먼저 선택하세요/);
});

test("대/소문자 바꾸기 on the selected text leaves the rest and the run formats", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { text: "abc def ghi" });
  const el = canvas.getElements()[0];
  canvas.selectElement(el.id);
  el._eoRunSelection = [4, 7];
  run(h, "text-case:upper");
  assert.equal(canvas.getElements()[0].text, "abc DEF ghi");
  assert.match(status(h), /대\/소문자 바꾸기: 대문자로/);
  delete canvas.getElements()[0]._eoRunSelection;
  // a rich text: the format of every run stays
  canvas.updateElement(el.id, { paragraphs: [{ level: 0, runs: [{ text: "ab", bold: true }, { text: "cd ef" }] }], text: "abcd ef" });
  run(h, "text-case:title");
  const runs = canvas.getElements()[0].paragraphs[0].runs;
  assert.deepEqual(runs.map((r) => [r.text, r.bold]), [["Ab", true], ["cd Ef", undefined]], "one word over two runs is one word");
});

test("모든 서식 지우기 sends the character format back to the defaults and keeps the paragraph and the fill", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { bold: true, italic: true, underline: true, strike: true, spc: 300, fontSizePt: 40, color: "FF0000", font: "Georgia", fill: "FFFF00", align: "center" });
  canvas.selectElement(canvas.getElements()[0].id);
  assert.equal(run(h, "format-clear"), true);
  const el = canvas.getElements()[0];
  assert.deepEqual([el.bold, el.italic, el.underline, Boolean(el.strike), el.spc, el.fontSizePt, el.color, el.font], [false, false, false, false, undefined, 18, "1F2937", undefined]);
  assert.equal(el.fill, "FFFF00");
  assert.equal(el.align, "center");
  await undo(h);
  assert.equal(canvas.getElements()[0].bold, true);
  assert.equal(canvas.getElements()[0].fontSizePt, 40);
});

test("모든 서식 지우기 of a placeholder takes the size of the master and of one run only that run", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { role: "title", fontSizePt: 20, bold: true });
  canvas.selectElement(canvas.getElements()[0].id);
  run(h, "format-clear");
  assert.equal(canvas.getElements()[0].fontSizePt, 44);
  assert.equal(canvas.getElements()[0].bold, false);
  add(canvas, { y: 140, text: "앞뒤끝", bold: true });
  const second = canvas.getElements()[1];
  canvas.selectElement(second.id);
  second._eoRunSelection = [1, 2];
  run(h, "format-clear");
  const runs = canvas.getElements()[1].paragraphs[0].runs;
  assert.deepEqual(runs.map((r) => [r.text, r.bold]), [["앞", undefined], ["뒤", false], ["끝", undefined]]);
});

test("다시 설정 puts the placeholders back at the place of the layout and clears the area styles in one step", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  run(h, "slide-reset");
  assert.match(status(h), /다시 설정할 서식이 없습니다/);
  add(canvas, { role: "title", x: 10, y: 10, w: 100, h: 50, fontSizePt: 20, italic: true });
  add(canvas, { role: "body", x: 11, y: 300, w: 120, h: 50, y2: 1 });
  add(canvas, { y: 200, text: "other" });
  $(h.document, "slide-title-zone").style.fontWeight = "700";
  const stage = canvas.stageSize();
  assert.equal(run(h, "slide-reset"), true);
  const [title, body, other] = canvas.getElements();
  const rules = h.host.__EASYOFFICE_SLIDE_RESET_RULES__;
  const want = rules.placeholderRect(canvas.currentSlide().layout, "title", 0, stage);
  assert.deepEqual([title.x, title.y, title.w, title.h], [want.x, want.y, want.w, want.h]);
  assert.equal(title.fontSizePt, 44);
  assert.equal(title.italic, false);
  assert.equal(body.fontSizePt, 28);
  assert.equal(other.y, 200, "an object that is no placeholder stays");
  assert.equal(canvas.currentSlide().titleStyle.fontWeight, "");
  await undo(h);
  assert.equal(canvas.getElements()[0].x, 10);
  assert.equal(canvas.currentSlide().titleStyle.fontWeight, "700");
});

test("the placeholder boxes are the file engine's: 16:9 reference numbers scaled to the stage", async () => {
  const h = await openSlide();
  const { placeholderRect, LAYOUT_BOXES } = h.host.__EASYOFFICE_SLIDE_RESET_RULES__;
  const r = placeholderRect("titleAndContent", "title", 0, { w: 960, h: 540 });
  assert.deepEqual(r, { x: 66, y: 28.75, w: 828, h: 104.38 });
  assert.deepEqual(Object.keys(LAYOUT_BOXES).sort((a, b) => a.localeCompare(b)), ["blank", "comparison", "contentWithCaption", "pictureWithCaption", "sectionHeader", "titleAndContent", "titleOnly", "titleSlide", "twoColumn"]);
  const second = placeholderRect("twoColumn", "body", 1, { w: 960, h: 540 });
  assert.ok(second.x > 400);
});

test("선택 창 lists the objects front first, hides, renames and reorders with one undo step each", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { text: "back" });
  add(canvas, { y: 140, text: "front" });
  run(h, "select-pane");
  const rows = () => [...$(h.document, "slide-select-list").children];
  assert.equal($(h.document, "slide-select-dialog").open, true);
  assert.deepEqual(rows().map((r) => r.querySelector(".slide-select-name").textContent), ["텍스트 상자 2", "텍스트 상자 1"]);
  // the eye
  h.userClick(rows()[0].querySelector(".slide-select-eye"));
  assert.equal(canvas.getElements()[1].hidden, true);
  assert.equal(h.document.querySelector('#slide-canvas-layer [data-element-id="el-2"]').style.display, "none");
  assert.equal(rows()[0].getAttribute("class").includes("is-hidden"), true);
  await undo(h);
  assert.equal(Boolean(canvas.getElements()[1].hidden), false);
  // the order
  canvas.setSelectedIds(["el-1"]);
  h.userClick($(h.document, "btn-slide-select-front"));
  assert.deepEqual(canvas.getElements().map((e) => e.id), ["el-2", "el-1"]);
  assert.equal(rows()[0].dataset.id, "el-1");
  await undo(h);
  assert.deepEqual(canvas.getElements().map((e) => e.id), ["el-1", "el-2"]);
  run(h, "select-pane");
  // the name
  rows()[1].dispatchEvent({ type: "dblclick", target: rows()[1].querySelector(".slide-select-name"), bubbles: true });
  const input = $(h.document, "slide-select-list").querySelector("input");
  assert.ok(input, "the name is typed in place");
  input.value = "제목 글상자";
  input.dispatchEvent({ type: "keydown", key: "Enter", bubbles: true });
  assert.equal(canvas.getElements()[0].name, "제목 글상자");
  assert.equal(rows()[1].querySelector(".slide-select-name").textContent, "제목 글상자");
  // a hostile name is cut and cleaned
  canvas.updateElement("el-1", { name: "\u0007" + "가".repeat(100) });
  assert.equal([...canvas.getElements()[0].name].length, 64);
  canvas.updateElement("el-1", { name: "   " });
  assert.equal(canvas.getElements()[0].name, undefined);
  // 모두 숨기기 is one step
  h.userClick($(h.document, "btn-slide-select-hide-all"));
  assert.deepEqual(canvas.getElements().map((e) => e.hidden), [true, true]);
  await undo(h);
  assert.deepEqual(canvas.getElements().map((e) => Boolean(e.hidden)), [false, false]);
});

test("a hidden object is not drawn in a show frame, a thumbnail layer or print, and the name and flag go to the wire", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.updateElement("el-1", { name: "표지 글", hidden: true });
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const layer = codec.renderStaticElementsLayer(h.document, canvas.currentSlide());
  assert.equal(layer.children[0].style.display, "none");
  const wire = codec.serializeDeckPayload([canvas.currentSlide()], h.document, null);
  assert.equal(wire.slides[0].elements[0].name, "표지 글");
  assert.equal(wire.slides[0].elements[0].hidden, true);
  const back = codec.hydrateDecodedDeck(JSON.parse(JSON.stringify(wire)), () => ({}));
  assert.equal(back[0].elements[0].name, "표지 글");
  assert.equal(back[0].elements[0].hidden, true);
});

test("애니메이션 복사 copies the animations to the next object once, or until Esc after a double click", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  for (let i = 0; i < 3; i += 1) add(canvas, { y: 40 + i * 100, text: "t" + i });
  canvas.selectElement("el-1");
  run(h, "anim-copy");
  assert.match(status(h), /복사할 애니메이션이 없습니다/);
  run(h, "anim:entrance:fly");
  run(h, "anim:emphasis:spin");
  assert.equal(canvas.currentSlide().anims.length, 2);
  const btn = $(h.document, "btn-slide-anim-painter");
  // once
  h.userClick(btn);
  assert.equal(btn.getAttribute("aria-pressed"), "true");
  canvas.selectElement("el-2");
  $(h.document, "slide-canvas-layer").dispatchEvent({ type: "click", bubbles: true });
  assert.equal(btn.getAttribute("aria-pressed"), "false");
  assert.deepEqual(canvas.currentSlide().anims.map((a) => a.target), ["el-1", "el-1", "el-2", "el-2"]);
  canvas.selectElement("el-3");
  $(h.document, "slide-canvas-layer").dispatchEvent({ type: "click", bubbles: true });
  assert.equal(canvas.currentSlide().anims.length, 4, "one object only after a single click");
  // lock
  canvas.selectElement("el-1");
  btn.dispatchEvent({ type: "click", detail: 1, bubbles: true });
  btn.dispatchEvent({ type: "click", detail: 2, bubbles: true });
  canvas.selectElement("el-2");
  $(h.document, "slide-canvas-layer").dispatchEvent({ type: "click", bubbles: true });
  canvas.selectElement("el-3");
  $(h.document, "slide-canvas-layer").dispatchEvent({ type: "click", bubbles: true });
  assert.equal(btn.getAttribute("aria-pressed"), "true", "locked");
  assert.deepEqual(canvas.currentSlide().anims.map((a) => a.target).sort((a, b) => a.localeCompare(b)), ["el-1", "el-1", "el-2", "el-2", "el-3", "el-3"]);
  assert.equal(h.sandbox.dispatchWindowKeydown({ key: "Escape" }).defaultPrevented, true);
  assert.equal(btn.getAttribute("aria-pressed"), "false");
});

test("the deck lists: ids, shows and sections survive moving and deleting slides and the wire", async () => {
  const h = await openSlide();
  const lists = h.host.__EASYOFFICE_SLIDE_LISTS__;
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const deck = ["a", "b", "c", "d"].map((t) => ({ title: t, lower: "", notes: "", elements: [], layout: "blank", transition: "none", aspect: "16:9", orientation: "landscape" }));
  lists.ensureUids(deck);
  lists.setShows(deck, [{ name: "짧게", uids: [deck[3].uid, deck[0].uid, deck[3].uid, "ghost"] }, { name: "없음", uids: ["ghost"] }]);
  deck[2].section = { name: "둘째", collapsed: true };
  const wire = codec.serializeDeckPayload(deck, h.document, null);
  assert.deepEqual(wire.customShows, [{ name: "짧게", slides: [3, 0, 3] }]);
  assert.deepEqual(wire.sections, [{ name: "기본 구역", first: 0 }, { name: "둘째", first: 2 }]);
  assert.equal(JSON.stringify(wire).includes("uid"), false, "ids are never saved");
  // slides move: the show follows the slides
  const moved = [deck[3], deck[1], deck[0], deck[2]];
  assert.deepEqual(lists.listsWire(moved).customShows, [{ name: "짧게", slides: [0, 2, 0] }]);
  // a slide is deleted: its places go from the show
  assert.deepEqual(lists.listsWire([deck[0], deck[1]]).customShows, [{ name: "짧게", slides: [0] }]);
  // read back: a place past the last slide is dropped
  const back = codec.hydrateDecodedDeck({ aspect: "16:9", customShows: [{ name: "A", slides: [1, 99, 0] }, { name: "B", slides: [50] }], sections: [{ name: "x", first: 1 }, { name: "far", first: 70 }], slides: [{ title: "1", bullets: [] }, { title: "2", bullets: [] }] }, () => ({}));
  assert.deepEqual(lists.listsWire(back).customShows, [{ name: "A", slides: [1, 0] }]);
  assert.deepEqual(lists.listsWire(back).sections, [{ name: "기본 구역", first: 0 }, { name: "x", first: 1 }]);
});

test("the deck lists refuse hostile input: too many shows, references and sections, long names", async () => {
  const h = await openSlide();
  const lists = h.host.__EASYOFFICE_SLIDE_LISTS__;
  const deck = [{ title: "a", elements: [] }, { title: "b", elements: [] }];
  lists.ensureUids(deck);
  const many = Array.from({ length: 200 }, (_, i) => ({ name: "쇼" + i, uids: [deck[0].uid] }));
  assert.equal(lists.normalizeShows(many, new Set([deck[0].uid])).length, lists.MAX_SHOWS);
  const refs = lists.normalizeShows([{ name: "x", uids: Array(5000).fill(deck[0].uid) }], new Set([deck[0].uid]));
  assert.equal(refs[0].uids.length, lists.MAX_SHOW_SLIDES);
  const names = lists.normalizeShows([{ name: "\u0000" + "가".repeat(500), uids: [deck[0].uid] }, { name: "<b>&\"", uids: [deck[0].uid] }], new Set([deck[0].uid]));
  assert.equal([...names[0].name].length, 64);
  assert.equal(names[1].name, "<b>&\"", "names are data; the writers escape them");
  const big = Array.from({ length: 300 }, (_, i) => ({ title: String(i), elements: [], section: { name: "s" + i } }));
  lists.normalizeSections(big);
  assert.equal(big.filter((s) => s.section).length, lists.MAX_SECTIONS);
});

test("사용자 지정 슬라이드 쇼 makes, edits, copies, removes and plays a show in its own order", async () => {
  const h = await openSlide();
  await addSlides(h, 2);
  const titles = ["첫째", "둘째", "셋째"];
  for (let i = 0; i < 3; i += 1) {
    h.userClick(h.document.querySelector(`.slide-thumb[data-slide-idx="${i}"]`));
    await flushAsyncTurns(3);
    const zone = $(h.document, "slide-title-zone");
    zone.focus();
    const h2 = zone.querySelector("h2");
    zone.dispatchEvent({ type: "beforeinput", target: h2 });
    h2.textContent = titles[i];
    zone.dispatchEvent({ type: "input", target: h2 });
  }
  run(h, "custom-shows");
  const d = (id) => $(h.document, id);
  assert.equal(d("slide-shows-dialog").open, true);
  h.userClick(d("btn-slide-shows-new"));
  assert.equal(d("slide-shows-edit-pane").hidden, false);
  d("slide-shows-name").value = "거꾸로";
  const source = () => [...d("slide-shows-source").children];
  for (const i of [2, 0, 1]) {
    h.userClick(source()[i]);
    h.userClick(d("btn-slide-shows-add"));
  }
  assert.deepEqual([...d("slide-shows-members").children].map((li) => li.textContent), ["1) 3. 셋째", "2) 1. 첫째", "3) 2. 둘째"]);
  h.userClick(d("slide-shows-members").children[2]);
  h.userClick(d("btn-slide-shows-up"));
  assert.deepEqual([...d("slide-shows-members").children].map((li) => li.textContent.slice(3)), ["3. 셋째", "2. 둘째", "1. 첫째"]);
  // an empty or doubled name stays in the editor
  d("slide-shows-name").value = "";
  h.userClick(d("btn-slide-shows-ok"));
  assert.equal(d("slide-shows-edit-pane").hidden, false);
  d("slide-shows-name").value = "거꾸로";
  h.userClick(d("btn-slide-shows-ok"));
  assert.equal(d("slide-shows-edit-pane").hidden, true);
  assert.deepEqual([...d("slide-shows-list").children].map((li) => li.textContent), ["거꾸로 (3)"]);
  h.userClick(d("btn-slide-shows-copy"));
  assert.deepEqual([...d("slide-shows-list").children].map((li) => li.textContent), ["거꾸로 (3)", "거꾸로 (2) (3)"]);
  await undo(h);
  // play
  h.userClick(d("slide-shows-list").children[0]);
  h.userClick(d("btn-slide-shows-play"));
  assert.equal($(h.document, "slide-show-overlay").hidden, false);
  assert.equal(d("slide-show-counter").textContent, "1 / 3");
  assert.match(d("slide-show-title").textContent, /셋째/);
  h.sandbox.dispatchWindowKeydown({ key: "ArrowRight" });
  assert.match(d("slide-show-title").textContent, /둘째/);
  assert.equal(d("slide-show-counter").textContent, "2 / 3");
  h.sandbox.dispatchWindowKeydown({ key: "ArrowLeft" });
  assert.match(d("slide-show-title").textContent, /셋째/);
  h.sandbox.dispatchWindowKeydown({ key: "End" });
  assert.match(d("slide-show-title").textContent, /첫째/);
  h.sandbox.dispatchWindowKeydown({ key: "ArrowRight" });
  assert.equal($(h.document, "slide-show-overlay").hidden, true, "the end of the show ends it");
  // a normal show is untouched
  h.userClick($(h.document, "btn-slide-show"));
  assert.equal(d("slide-show-counter").textContent, "1 / 3");
  assert.match(d("slide-show-title").textContent, /첫째/);
  h.sandbox.dispatchWindowKeydown({ key: "Escape" });
});

test("구역 adds, renames, folds, removes and leaves a deleted or copied slide right", async () => {
  const h = await openSlide();
  await addSlides(h, 3);
  const slideAt = (i) => h.userClick(h.document.querySelector(`.slide-thumb[data-slide-idx="${i}"]`));
  slideAt(2);
  await flushAsyncTurns(3);
  run(h, "section-add");
  let rows = thumbRows(h.document);
  assert.equal(rows.filter((r) => r.className.includes("slide-section-head")).length, 2, "the first section starts with the first slide");
  assert.deepEqual(rows.map((r) => (r.className.includes("slide-section-head") ? r.querySelector(".slide-section-name").textContent : "-")), ["기본 구역", "-", "-", "제목 없는 구역", "-", "-"]);
  // the name is typed in place at once
  const input = $(h.document, "slide-thumb-list").querySelector("input");
  assert.ok(input);
  input.value = "본론";
  input.dispatchEvent({ type: "keydown", key: "Enter", bubbles: true });
  rows = thumbRows(h.document);
  const heads = () => thumbRows(h.document).filter((r) => r.className.includes("slide-section-head"));
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-name").textContent), ["기본 구역", "본론"]);
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-count").textContent), ["(2)", "(2)"]);
  run(h, "section-add");
  assert.match(status(h), /이미 구역이 시작됩니다/);
  // fold
  h.userClick(heads()[1].querySelector(".slide-section-toggle"));
  assert.deepEqual(thumbRows(h.document).filter((r) => r.className.includes("slide-thumb")).map((r) => r.hidden), [false, false, true, true]);
  h.userClick(heads()[1].querySelector(".slide-section-toggle"));
  run(h, "section-collapse");
  assert.equal(thumbRows(h.document).filter((r) => r.className.includes("slide-thumb") && r.hidden).length, 4);
  run(h, "section-expand");
  assert.equal(thumbRows(h.document).filter((r) => r.className.includes("slide-thumb") && r.hidden).length, 0);
  // the section follows a copy and a delete correctly
  slideAt(2);
  await flushAsyncTurns(3);
  h.userClick($(h.document, "btn-slide-duplicate"));
  await flushAsyncTurns(3);
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-count").textContent), ["(2)", "(3)"], "a copy starts no section");
  slideAt(2);
  await flushAsyncTurns(3);
  h.userClick($(h.document, "btn-slide-delete"));
  await flushAsyncTurns(3);
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-name").textContent), ["기본 구역", "본론"], "the section goes on from the next slide");
  // rename by the menu command and remove
  slideAt(3);
  await flushAsyncTurns(3);
  run(h, "section-rename");
  const rename = $(h.document, "slide-thumb-list").querySelector("input");
  rename.value = "끝";
  rename.dispatchEvent({ type: "keydown", key: "Enter", bubbles: true });
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-name").textContent), ["기본 구역", "끝"]);
  await undo(h);
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-name").textContent), ["기본 구역", "본론"], "rename is one undo step");
  run(h, "section-remove");
  assert.deepEqual(heads().map((r) => r.querySelector(".slide-section-name").textContent), ["기본 구역"]);
  slideAt(0);
  await flushAsyncTurns(3);
  run(h, "section-remove");
  assert.equal(heads().length, 0, "the last section goes and the list has no header");
  assert.equal(thumbRows(h.document).length, 4);
});
