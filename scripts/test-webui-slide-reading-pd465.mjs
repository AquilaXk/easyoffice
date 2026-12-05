import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

// PD-465: 보기 > 프레젠테이션 보기 > 읽기용 보기 of the slide editor: the show plays inside the window (no full screen), the status bar
// carries 이전, the slide number, 다음 and 메뉴, Esc leaves.

async function openSlide(slides = 3) {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-reading-pd465" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  for (let i = 1; i < slides; i += 1) {
    h.userClick($(h.document, "btn-add-slide"));
    await flushAsyncTurns(3);
  }
  // The view starts at the slide on the stage: the first one.
  h.userClick(h.document.querySelector("#slide-thumb-list button"));
  await flushAsyncTurns(3);
  return h;
}

const $ = (document, id) => document.getElementById(id);
const run = (h, name) => h.host.__EASYOFFICE_SLIDE_RUN_ACT__(name);
const key = (h, k, over = {}) => h.sandbox.dispatchWindowKeydown({ key: k, target: h.document.body, ...over });
const overlay = (h) => $(h.document, "slide-show-overlay");
const counter = (h) => $(h.document, "status-reading-counter").textContent;
const spyFullscreen = (h) => {
  const calls = { n: 0 };
  h.document.documentElement.requestFullscreen = () => {
    calls.n += 1;
    return Promise.resolve();
  };
  return calls;
};

test("the 보기 menu carries 읽기용 보기 after 슬라이드 정렬", async () => {
  const h = await openSlide(1);
  const items = [...h.document.querySelectorAll('#menu-bar [data-menu="view"] [data-slide-act]')].map((i) => i.dataset.slideAct);
  const labels = [...h.document.querySelectorAll('#menu-bar [data-menu="view"] [data-slide-act="view-reading"] .md-label')].map((l) => l.textContent);
  assert.deepEqual(labels, ["읽기용 보기"]);
  assert.equal(items.indexOf("view-reading"), items.indexOf("view-sorter") + 1);
});

test("읽기용 보기 plays the deck inside the window without asking for the full screen", async () => {
  const h = await openSlide();
  const fullscreen = spyFullscreen(h);
  assert.equal($(h.document, "status-reading-view").hidden, true);
  assert.equal(run(h, "view-reading"), true);
  assert.equal(overlay(h).hidden, false);
  assert.equal(overlay(h).dataset.view, "reading");
  assert.equal(overlay(h).getAttribute("aria-label"), "읽기용 보기");
  assert.equal(fullscreen.n, 0, "no full screen");
  assert.equal($(h.document, "status-reading-view").hidden, false);
  assert.equal(counter(h), "1 / 3");
  assert.ok($(h.document, "slide-show-viewport").children.length > 0, "the slide is drawn by the show code");
  key(h, "Escape");
  assert.equal(overlay(h).hidden, true);
  assert.equal(overlay(h).dataset.view, undefined);
  assert.equal($(h.document, "status-reading-view").hidden, true);
  assert.equal(overlay(h).getAttribute("aria-label"), "슬라이드 쇼");
  run(h, "view-reading");
  key(h, "Escape");
  assert.equal(fullscreen.n, 0);
});

test("a slide show started the usual way still asks for the full screen and shows no reading controls", async () => {
  const h = await openSlide(2);
  const fullscreen = spyFullscreen(h);
  h.userClick($(h.document, "btn-slide-show"));
  await flushAsyncTurns(3);
  assert.equal(overlay(h).hidden, false);
  assert.equal(overlay(h).dataset.view, undefined);
  assert.equal(fullscreen.n, 1);
  assert.equal($(h.document, "status-reading-view").hidden, true);
  key(h, "Escape");
});

test("이전, 다음 and the arrow keys step through the slides and stop at both ends", async () => {
  const h = await openSlide();
  run(h, "view-reading");
  const prev = $(h.document, "btn-status-reading-prev");
  const next = $(h.document, "btn-status-reading-next");
  assert.equal(prev.disabled, true);
  assert.equal(next.disabled, false);
  h.userClick(next);
  assert.equal(counter(h), "2 / 3");
  assert.equal(prev.disabled, false);
  key(h, "ArrowRight");
  assert.equal(counter(h), "3 / 3");
  assert.equal(next.disabled, true);
  h.userClick(next);
  key(h, "ArrowRight");
  assert.equal(counter(h), "3 / 3", "the last slide is the end of the view, it does not close");
  assert.equal(overlay(h).hidden, false);
  h.userClick(prev);
  assert.equal(counter(h), "2 / 3");
  key(h, "ArrowLeft");
  key(h, "ArrowLeft");
  assert.equal(counter(h), "1 / 3");
  key(h, "Escape");
});

test("a click on the slide goes on to the next one", async () => {
  const h = await openSlide();
  run(h, "view-reading");
  h.userClick($(h.document, "slide-show-viewport"));
  assert.equal(counter(h), "2 / 3");
  key(h, "Escape");
});

test("메뉴 lists 다음, 이전 and 끝내기, and each one acts", async () => {
  const h = await openSlide();
  run(h, "view-reading");
  const menu = $(h.document, "status-reading-menu");
  assert.equal(menu.hidden, true);
  h.userClick($(h.document, "btn-status-reading-menu"));
  assert.equal(menu.hidden, false);
  assert.deepEqual([...menu.querySelectorAll("[data-reading-act]")].map((i) => i.querySelector(".md-label").textContent), ["다음", "이전", "끝내기"]);
  h.userClick(menu.querySelector('[data-reading-act="next"]'));
  assert.equal(counter(h), "2 / 3");
  assert.equal(menu.hidden, true, "a choice closes the menu");
  h.userClick($(h.document, "btn-status-reading-menu"));
  h.userClick(menu.querySelector('[data-reading-act="prev"]'));
  assert.equal(counter(h), "1 / 3");
  h.userClick($(h.document, "btn-status-reading-menu"));
  h.userClick(menu.querySelector('[data-reading-act="exit"]'));
  assert.equal(overlay(h).hidden, true);
  assert.equal($(h.document, "status-reading-view").hidden, true);
  assert.equal(menu.hidden, true);
});

test("the view does not move on by its own timing", async () => {
  const h = await openSlide();
  h.host.__EASYOFFICE_SLIDE_CANVAS__.currentSlide().advanceAfterMs = 1000;
  run(h, "view-reading");
  h.advanceTimers(5000);
  assert.equal(counter(h), "1 / 3");
  key(h, "Escape");
});

test("a second 읽기용 보기 while one runs changes nothing", async () => {
  const h = await openSlide();
  run(h, "view-reading");
  h.userClick($(h.document, "btn-status-reading-next"));
  run(h, "view-reading");
  assert.equal(counter(h), "2 / 3");
  key(h, "Escape");
});
