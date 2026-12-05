import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem, switchModule } from "./test-support/modules.mjs";

// PD-455: the animation effects 도형·바퀴·분할·올라오기·펄스·색 윤곽선·흔들기 with their options, 삽입 > 동작 and 보기 > 노트 마스터.

const UI = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd455" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  return h;
}

const $ = (document, id) => document.getElementById(id);
const run = (h, name) => h.host.__EASYOFFICE_SLIDE_RUN_ACT__(name);
const status = (h) => $(h.document, "status-command-feedback").textContent;
const item = (document, name) => {
  const found = document.querySelector(`#menu-bar [data-slide-act="${name}"]`);
  assert.ok(found, `missing menu item ${name}`);
  return found;
};
const label = (document, name) => item(document, name).querySelector(".md-label").textContent;
const undo = async (h) => {
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(6);
};
const add = (canvas, over = {}) => canvas.addElement({ kind: "textbox", x: 40, y: 40, w: 300, h: 60, text: "글", fontSizePt: 18, ...over });
const addSlide = async (h) => {
  h.userClick($(h.document, "btn-add-slide"));
  await flushAsyncTurns(3);
};
const deckOf = (h) => h.host.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;

test("the menus carry the new commands", async () => {
  const h = await openSlide();
  const d = h.document;
  assert.deepEqual(["shape", "wheel", "split", "float"].map((e) => label(d, "anim:entrance:" + e)), ["도형", "바퀴", "분할", "올라오기"]);
  assert.deepEqual(["pulse", "lineColor", "teeter"].map((e) => label(d, "anim:emphasis:" + e)), ["펄스", "색 윤곽선", "흔들기"]);
  assert.deepEqual(["shape", "wheel", "split", "float"].map((e) => label(d, "anim:exit:" + e)), ["도형", "바퀴", "분할", "올라가기"]);
  assert.equal(label(d, "action-dialog"), "실행…");
  assert.equal(label(d, "notes-master"), "노트 마스터");
  const effects = [...d.querySelectorAll("#slide-anim-effect option")].map((o) => o.value);
  for (const key of ["entrance:shape", "exit:wheel", "emphasis:teeter", "entrance:float", "exit:float"]) assert.ok(effects.includes(key), key);
});

test("a new effect is added with its default option and the 효과 옵션 list follows the effect", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.selectElement(canvas.getElements()[0].id);
  for (const act of ["anim:entrance:shape", "anim:entrance:wheel", "anim:entrance:split", "anim:exit:split", "anim:emphasis:pulse"]) assert.equal(run(h, act), true);
  const anims = deckOf(h)[0].anims;
  assert.deepEqual(anims.map((a) => [a.class, a.effect, a.option]), [["entrance", "shape", 0], ["entrance", "wheel", 4], ["entrance", "split", 2], ["exit", "split", 3], ["emphasis", "pulse", 0]]);
  run(h, "anim-pane");
  await flushAsyncTurns(3);
  const options = () => [...$(h.document, "slide-anim-option").querySelectorAll("option")].map((o) => o.textContent);
  $(h.document, "slide-anim-list").children[1].click();
  assert.deepEqual(options(), ["1 스포크", "2 스포크", "3 스포크", "4 스포크", "8 스포크"]);
  $(h.document, "slide-anim-list").children[0].click();
  assert.deepEqual(options(), ["원", "상자", "마름모", "더하기"]);
  $(h.document, "slide-anim-list").children[2].click();
  assert.deepEqual(options(), ["세로 안쪽", "세로 바깥쪽", "가로 안쪽", "가로 바깥쪽"]);
  $(h.document, "slide-anim-list").children[4].click();
  assert.equal($(h.document, "slide-anim-option").disabled, true, "pulse has no option");
  $(h.document, "slide-anim-list").children[0].click();
  const select = $(h.document, "slide-anim-option");
  select.value = "3";
  select.dispatchEvent({ type: "change", target: select, bubbles: true });
  $(h.document, "btn-slide-anim-ok").click();
  assert.equal(deckOf(h)[0].anims[0].option, 3);
});

test("the animations of a file keep only the effects, classes and options the editor has", () => {
  const env = {};
  loadUiModule(UI("slide-ext.js"), env);
  const ext = env.__EASYOFFICE_SLIDE_EXT__;
  const base = { target: "a", start: "onClick", durationMs: 500, delayMs: 0, direction: "bottom" };
  const keep = (over) => ext.normalize({ anims: [{ ...base, ...over }] }, new Set(["a"])).anims ?? [];
  assert.equal(keep({ class: "entrance", effect: "wheel", option: 8 })[0].option, 8);
  assert.equal(keep({ class: "entrance", effect: "wheel", option: 5 })[0].option, 4, "a wheel of 5 spokes is the default wheel");
  assert.equal(keep({ class: "exit", effect: "split", option: 99 })[0].option, 3);
  assert.equal(keep({ class: "entrance", effect: "shape", option: -1 })[0].option, 0);
  assert.equal(keep({ class: "entrance", effect: "fade", option: 3 })[0].option, 0, "an effect without option has none");
  for (const hostile of [{ class: "emphasis", effect: "shape" }, { class: "entrance", effect: "pulse" }, { class: "exit", effect: "teeter" }, { class: "entrance", effect: "__proto__" }, { class: "entrance", effect: "constructor" }, { class: "path", effect: "wheel" }]) {
    assert.deepEqual(keep(hostile), [], JSON.stringify(hostile));
  }
  for (const option of ["4", "4.5", null, {}, [4], NaN, Infinity]) assert.equal(keep({ class: "entrance", effect: "wheel", option })[0].option, 4, String(option));
});

test("the show's keyframes: a reveal is a run of steps, an exit plays it backwards, an option the editor does not have is the first", () => {
  const env = {};
  loadUiModule(UI("slide-show-effects.js"), env);
  const { keyframes, STEPS } = env.__EASYOFFICE_SLIDE_SHOW_EFFECTS__;
  const rect = { height: 200 };
  const entrance = (effect, option) => keyframes({ class: "entrance", effect, option }, "", rect);
  for (const [effect, option, needle] of [["shape", 0, "radial-gradient"], ["shape", 1, "polygon(evenodd"], ["shape", 2, "polygon(evenodd"], ["shape", 3, "polygon(evenodd"], ["wheel", 4, "repeating-conic-gradient"], ["split", 2, "to right"], ["split", 0, "to bottom"]]) {
    const frames = entrance(effect, option);
    assert.equal(frames.length, STEPS + 1, effect);
    assert.ok(JSON.stringify(frames[0]).includes(needle), `${effect} ${option}`);
    assert.deepEqual(frames.map((f) => f.offset), Array.from({ length: STEPS + 1 }, (_, i) => i / STEPS));
  }
  const first = keyframes({ class: "entrance", effect: "wheel", option: 8 }, "", rect)[0].maskImage;
  const last = keyframes({ class: "entrance", effect: "wheel", option: 8 }, "", rect).at(-1).maskImage;
  assert.match(first, /#000 0deg 0deg/, "nothing shows at the start");
  assert.match(last, /#000 0deg 45deg/, "a whole sector shows at the end");
  const out = keyframes({ class: "exit", effect: "split", option: 3 }, "", rect);
  const inn = keyframes({ class: "entrance", effect: "split", option: 3 }, "", rect);
  assert.equal(out[0].maskImage, inn.at(-1).maskImage);
  assert.equal(out.at(-1).maskImage, inn[0].maskImage);
  assert.deepEqual(keyframes({ class: "entrance", effect: "shape", option: 99 }, "", rect), entrance("shape", 0));
  assert.equal(keyframes({ class: "entrance", effect: "wheel", option: 0 }, "", rect).length, STEPS + 1, "a wheel without spokes is a four spoke wheel");
  assert.equal(keyframes({ class: "entrance", effect: "fade" }, "", rect), null);
  assert.equal(keyframes({ class: "entrance", effect: "__proto__" }, "", rect), null);
  const rise = keyframes({ class: "entrance", effect: "float" }, "scale(1)", rect);
  assert.match(rise[0].transform, /translateY\(50px\)/);
  assert.equal(rise[0].opacity, 0);
  assert.equal(keyframes({ class: "exit", effect: "float" }, "", rect)[0].opacity, 1);
  assert.equal(keyframes({ class: "emphasis", effect: "pulse" }, "", rect).length, 3);
  assert.equal(keyframes({ class: "emphasis", effect: "teeter" }, "", rect).length, 4);
  assert.match(keyframes({ class: "emphasis", effect: "lineColor" }, "", rect)[1].outline, /solid #ED7D31/);
});

test("동작: the dialog sets the click and the hover jump of the selected objects in one undo step", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  await addSlide(h);
  await addSlide(h);
  add(canvas);
  add(canvas, { y: 140 });
  const [a, b] = canvas.getElements().map((e) => e.id);
  canvas.clearSelection();
  run(h, "action-dialog");
  assert.match(status(h), /개체를 먼저 선택하세요/);
  canvas.setSelectedIds([a, b]);
  assert.equal(run(h, "action-dialog"), true);
  const dlg = $(h.document, "slide-action-dialog");
  assert.equal(dlg.open, true);
  assert.deepEqual([...dlg.querySelectorAll("[data-sa-tab]")].map((t) => t.textContent), ["마우스 클릭", "마우스 위로"]);
  assert.equal($(h.document, "slide-action-dialog-title").textContent, "실행 설정");
  assert.deepEqual([...$(h.document, "slide-action-target").querySelectorAll("option")].map((o) => o.textContent), ["다음 슬라이드", "이전 슬라이드", "첫째 슬라이드", "마지막 슬라이드", "슬라이드…"]);
  const set = (id, value) => {
    const el = $(h.document, id);
    el.value = value;
    el.dispatchEvent({ type: "change", target: el, bubbles: true });
  };
  set("slide-action-kind", "jump");
  set("slide-action-target", "last");
  dlg.querySelector('[data-sa-tab="hover"]').click();
  set("slide-action-kind", "jump");
  set("slide-action-target", "slide");
  set("slide-action-slide", "2");
  $(h.document, "btn-slide-action-ok").click();
  assert.deepEqual(canvas.getElements().map((e) => [e.actionClick, e.actionHover]), [["last", "slide:2"], ["last", "slide:2"]]);
  await undo(h);
  assert.deepEqual(canvas.getElements().map((e) => [e.actionClick, e.actionHover]), [[undefined, undefined], [undefined, undefined]], "one undo step");
});

test("동작: only the listed jumps are kept and the number of the slide is bounded", async () => {
  const h = await openSlide();
  const fx = h.host.__EASYOFFICE_SLIDE_FX__;
  for (const wire of ["next", "previous", "first", "last", "slide:1", "slide:2000"]) assert.equal(fx.normalize({ actionClick: wire }, "textbox").actionClick, wire);
  for (const hostile of ["", "Next", "next ", "slide", "slide:", "slide:0", "slide:-1", "slide:2001", "slide:99999", "slide:1.5", "slide:１", "program", "ppaction://program", "https://example.test/", "javascript:alert(1)", "file:///etc/passwd", 7, null, {}, ["next"], { toString: () => "next" }]) {
    assert.equal(fx.normalize({ actionClick: hostile, actionHover: hostile }, "textbox").actionClick, undefined, String(hostile));
    assert.equal(fx.normalize({ actionHover: hostile }, "shape").actionHover, undefined, String(hostile));
  }
  for (const kind of ["textbox", "shape", "image", "table", "chart"]) assert.equal(fx.normalize({ actionHover: "first" }, kind).actionHover, "first", kind);
  const actions = h.host.__EASYOFFICE_SLIDE_ACTIONS__;
  assert.deepEqual(["next", "previous", "first", "last", "slide:2"].map((w) => actions.jumpTarget(w, 1, 3)), [2, 0, 0, 2, 1]);
  assert.deepEqual([["next", 2], ["previous", 0], ["slide:4", 0], ["slide:0", 0], ["bogus", 0], [7, 0], [null, 0]].map(([w, from]) => actions.jumpTarget(w, from, from === 2 ? 3 : 3)), [-1, -1, -1, -1, -1, -1, -1]);
});

test("동작: in the show a click or the pointer coming over the object takes the show to the slide", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  await addSlide(h);
  await addSlide(h);
  h.userClick([...h.document.querySelectorAll("#slide-thumb-list .slide-thumb")][0]);
  await flushAsyncTurns(3);
  add(canvas, { actionClick: "last" });
  add(canvas, { y: 140, actionHover: "slide:2" });
  const [clicker, hoverer] = canvas.getElements().map((e) => e.id);
  assert.equal(canvas.getElements()[0].actionClick, "last");
  const counter = () => $(h.document, "slide-show-counter").textContent;
  const card = (id) => h.document.querySelector(`#slide-show-frame [data-element-id="${id}"]`);
  const fire = (el, type) => el.dispatchEvent({ type, target: el, bubbles: true, stopPropagation() {}, preventDefault() {} });
  h.userClick($(h.document, "btn-slide-show"));
  await flushAsyncTurns(3);
  assert.equal(counter(), "1 / 3");
  fire(card(hoverer), "mouseenter");
  assert.equal(counter(), "2 / 3", "the pointer coming over takes the show to slide 2");
  h.sandbox.dispatchWindowKeydown({ key: "Home" });
  assert.equal(counter(), "1 / 3");
  fire(card(clicker), "click");
  assert.equal(counter(), "3 / 3", "a click takes the show to the last slide");
  h.sandbox.dispatchWindowKeydown({ key: "Escape" });
});

test("노트 마스터 opens the 메모 및 유인물 tab of the 머리글 및 바닥글 dialog", async () => {
  const h = await openSlide();
  assert.equal(run(h, "notes-master"), true);
  const dlg = $(h.document, "slide-footer-dialog");
  assert.equal(dlg.open, true);
  assert.equal(h.document.querySelector('#slide-footer-dialog [data-sf-tab="handout"]').getAttribute("aria-selected"), "true");
  assert.equal($(h.document, "slide-footer-pane-handout").hidden, false);
  assert.equal($(h.document, "slide-footer-pane-slide").hidden, true);
});

// The jumps to a slide follow it (`slide:N` counts from 1): the deck has `count` slides, the first holds one object per jump in `wires`.
async function deckWithJumps(count, wires) {
  const h = await openSlide();
  for (let i = deckOf(h).length; i < count; i += 1) await addSlide(h);
  const thumb = (i) => h.document.querySelector(`#slide-thumb-list .slide-thumb[data-slide-idx="${i}"]`);
  h.userClick(thumb(0));
  await flushAsyncTurns(3);
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  for (const id of canvas.getElements().map((e) => e.id)) canvas.deleteElement(id);
  wires.forEach((wire, i) => add(canvas, { y: 40 + i * 70, actionClick: wire }));
  deckOf(h).forEach((s, i) => { s.title = `슬라이드 ${i + 1}`; });
  const onSlide = (op, idx) => {
    thumb(idx).dispatchEvent({ type: "contextmenu", bubbles: true, cancelable: true, target: thumb(idx), clientX: 10, clientY: 10, preventDefault() {} });
    h.document.querySelector(`#slide-context-menu [data-slide-action="${op}"]`).click();
  };
  const jumps = () => deckOf(h)[0].elements.map((e) => e.actionClick);
  return { h, onSlide, jumps, deck: deckOf(h) };
}

test("동작: a jump to a slide follows the slide when slides are moved, copied and deleted, and goes with a deleted slide", async () => {
  const { h, onSlide, jumps, deck } = await deckWithJumps(5, ["slide:2", "slide:3", "slide:5", "next"]);
  assert.deepEqual(jumps(), ["slide:2", "slide:3", "slide:5", "next"]);
  onSlide("up", 2); // slide 3 moves up before slide 2
  assert.deepEqual(jumps(), ["slide:3", "slide:2", "slide:5", "next"], "move up");
  onSlide("down", 1); // and back
  assert.deepEqual(jumps(), ["slide:2", "slide:3", "slide:5", "next"], "move down");
  onSlide("duplicate", 1); // a copy of slide 2 comes after it: slide 3 and 5 are one later
  assert.deepEqual(jumps(), ["slide:2", "slide:4", "slide:6", "next"], "copy");
  onSlide("delete", 1); // the middle slide 2 goes, the jump to it goes with it
  assert.deepEqual(jumps(), [undefined, "slide:3", "slide:5", "next"], "middle delete");
  assert.equal(deck.length, 5);
  assert.equal(deck[2].title, "슬라이드 3", "slide:3 names the old slide 3");
  assert.equal(deck[4].title, "슬라이드 5", "slide:5 still names the old slide 5");
  await undo(h);
  assert.deepEqual(jumps(), ["slide:2", "slide:4", "slide:6", "next"], "one undo step brings the jumps back with the slide");
});

test("동작: deleting the slides a jump names, one after the other, leaves a deck that can be saved", async () => {
  const { onSlide, jumps, deck } =await deckWithJumps(5, ["slide:5", "slide:4"]);
  onSlide("delete", 4);
  assert.deepEqual(jumps(), [undefined, "slide:4"]);
  onSlide("delete", 3);
  assert.deepEqual(jumps(), [undefined, undefined]);
  assert.ok(deck.every((s) => (s.elements || []).every((e) => e.actionClick === undefined || Number(e.actionClick.slice(6)) <= deck.length)), "no jump past the last slide, which the file check refuses");
  assert.equal(deck.length, 3);
});

test("동작: in a custom show a jump to a slide outside it keeps the place in the show", async () => {
  const { h, deck } = await deckWithJumps(4, ["slide:4"]);
  const lists = h.host.__EASYOFFICE_SLIDE_LISTS__;
  deck.forEach((s) => { s.uid = lists.newUid(); });
  deck[0].shows = [{ name: "둘만", uids: [deck[1].uid, deck[0].uid] }];
  const d = (id) => $(h.document, id);
  run(h, "custom-shows");
  h.userClick(d("slide-shows-list").children[0]);
  h.userClick(d("btn-slide-shows-play"));
  assert.equal(d("slide-show-counter").textContent, "1 / 2");
  h.sandbox.dispatchWindowKeydown({ key: "ArrowRight" });
  assert.equal(d("slide-show-counter").textContent, "2 / 2");
  const card = d("slide-show-frame").querySelector(`[data-element-id="${deck[0].elements[0].id}"]`);
  card.dispatchEvent({ type: "click", bubbles: true, target: card, stopPropagation() {} });
  assert.match(d("slide-show-title").textContent, /슬라이드 4/);
  assert.equal(d("slide-show-counter").textContent, "2 / 2", "the place in the show is not set back to the start by the jump");
  h.sandbox.dispatchWindowKeydown({ key: "Escape" });
});

test("동작: the remap finds each slide again by the slide itself, not by a number", async () => {
  const actions = (await openSlide()).host.__EASYOFFICE_SLIDE_ACTIONS__;
  const a = { elements: [{ id: "x", actionClick: "slide:3", actionHover: "slide:1" }] };
  const [b, c] = [{ elements: [] }, { elements: [] }];
  const before = [a, b, c];
  const deck = [c, a];
  actions.remapActions(before, deck);
  assert.equal(a.elements[0].actionClick, "slide:1", "slide 3 is first now");
  assert.equal(a.elements[0].actionHover, "slide:2", "slide 1 is `a`: it is slide 2 now");
  actions.remapActions([c, a], [a]);
  assert.equal(a.elements[0].actionClick, undefined, "a jump to a slide that is gone goes");
  assert.equal(a.elements[0].actionHover, "slide:1");
});
