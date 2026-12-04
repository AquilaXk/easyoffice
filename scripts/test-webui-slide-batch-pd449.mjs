import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem, switchModule } from "./test-support/modules.mjs";

// PD-449: the layouts 비교·제목만·캡션 있는 콘텐츠·캡션 있는 그림, 다시 그룹, 텍스트 방향·텍스트 맞춤, 메모 삭제·이전·다음·표시 and
// 컬러/회색조 보기 of the slide editor.

const UI = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd449" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  return h;
}

const byText = (p, q) => p.localeCompare(q);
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

test("the menus carry the new commands with the official names", async () => {
  const h = await openSlide();
  const d = h.document;
  const layouts = [...d.querySelectorAll('#menu-bar [data-slide-act^="set-layout:"]')].map((b) => b.querySelector(".md-label").textContent);
  assert.deepEqual(layouts, ["제목 슬라이드", "제목 및 내용", "구역 머리글", "콘텐츠 2개", "비교", "제목만", "빈 화면", "캡션 있는 콘텐츠", "캡션 있는 그림"]);
  assert.equal(label(d, "regroup"), "다시 그룹");
  assert.deepEqual(["text-dir:horz", "text-dir:rotate90", "text-dir:rotate270", "text-dir:stacked"].map((a) => label(d, a)), ["가로", "모든 텍스트를 90° 회전", "모든 텍스트를 270° 회전", "스택형"]);
  assert.deepEqual(["text-anchor:top", "text-anchor:middle", "text-anchor:bottom"].map((a) => label(d, a)), ["위쪽", "중간", "아래쪽"]);
  assert.deepEqual(["comment-delete", "comment-prev", "comment-next", "comments-show"].map((a) => label(d, a)), ["삭제", "이전", "다음", "메모 표시"]);
  assert.deepEqual(["view-color:color", "view-color:grayscale", "view-color:bw"].map((a) => label(d, a)), ["컬러", "회색조", "흑백"]);
  const options = [...d.querySelectorAll("#slide-layout-select option, #slide-layout-dialog-select option")].map((o) => o.value);
  for (const key of ["comparison", "titleOnly", "contentWithCaption", "pictureWithCaption"]) assert.equal(options.filter((v) => v === key).length, 2, key);
});

test("each new layout is set on the active slide, checked in the menu and undone in one step", async () => {
  const h = await openSlide();
  const stage = $(h.document, "slide-stage-box");
  for (const key of ["comparison", "titleOnly", "contentWithCaption", "pictureWithCaption"]) {
    item(h.document, "set-layout:" + key).click();
    await flushAsyncTurns(6);
    assert.equal(stage.dataset.layout, key);
    assert.equal(item(h.document, "set-layout:" + key).getAttribute("aria-checked"), "true");
    assert.equal(item(h.document, "set-layout:titleAndContent").getAttribute("aria-checked"), "false");
    await undo(h);
    assert.equal(stage.dataset.layout, "titleSlide");
  }
});

test("the placeholder boxes of the new layouts are the standard ones and a layout name from a file is checked", async () => {
  const h = await openSlide();
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const boxes = h.host.__EASYOFFICE_SLIDE_RESET_RULES__;
  assert.deepEqual(Object.keys(boxes.LAYOUT_BOXES).sort((a, b) => a.localeCompare(b)), ["blank", "comparison", "contentWithCaption", "pictureWithCaption", "sectionHeader", "titleAndContent", "titleOnly", "titleSlide", "twoColumn"]);
  const right = boxes.placeholderRect("comparison", "body", 1, { w: 960, h: 540 });
  const left = boxes.placeholderRect("comparison", "body", 0, { w: 960, h: 540 });
  assert.ok(right.x > left.x + left.w - 1 && right.w > 0 && left.w > 0);
  for (const hostile of ["", "comparison ", "COMPARISON", "__proto__", "constructor", null, 7, {}]) assert.equal(codec.normalizeLayout(hostile), "titleAndContent", String(hostile));
});

test("다시 그룹 ties the objects of the last 그룹 해제 again, and not what moved on or is not selected", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  for (let i = 0; i < 3; i += 1) add(canvas, { x: 40 + i * 120, text: "개체" + i });
  const [a, b, c] = canvas.getElements().map((e) => e.id);
  run(h, "regroup");
  assert.match(status(h), /다시 그룹할 개체를 선택하세요/);
  canvas.setSelectedIds([a, b]);
  run(h, "group");
  assert.equal(canvas.currentSlide().groups.length, 1);
  run(h, "ungroup");
  assert.equal(canvas.currentSlide().groups?.length ?? 0, 0);
  canvas.setSelectedIds([c]);
  run(h, "regroup");
  assert.equal(canvas.currentSlide().groups?.length ?? 0, 0, "an object that was not in the group ties nothing");
  canvas.setSelectedIds([a]);
  run(h, "regroup");
  assert.equal(canvas.currentSlide().groups.length, 1);
  assert.deepEqual([...canvas.currentSlide().groups[0].members].sort(byText), [a, b].sort(byText));
  await undo(h);
  assert.equal(canvas.currentSlide().groups?.length ?? 0, 0, "one undo step");
  canvas.setSelectedIds([b]);
  run(h, "regroup");
  assert.equal(canvas.currentSlide().groups.length, 1);
  canvas.setSelectedIds([a, b]);
  run(h, "regroup");
  assert.equal(canvas.currentSlide().groups.length, 1, "a group that exists is not tied twice");
});

test("다시 그룹 does not tie members that went into another group in the meantime", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  for (let i = 0; i < 3; i += 1) add(canvas, { x: 40 + i * 120 });
  const [a, b, c] = canvas.getElements().map((e) => e.id);
  canvas.setSelectedIds([a, b]);
  run(h, "group");
  run(h, "ungroup");
  canvas.setSelectedIds([b, c]);
  run(h, "group");
  canvas.setSelectedIds([a]);
  run(h, "regroup");
  assert.equal(canvas.currentSlide().groups.length, 1);
  assert.deepEqual([...canvas.currentSlide().groups[0].members].sort(byText), [b, c].sort(byText));
});

test("텍스트 방향 and 텍스트 맞춤 set the selected text boxes and shapes in one undo step and are drawn", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  add(canvas, { y: 140, text: "둘" });
  canvas.addElement({ kind: "shape", shapeType: "rect", x: 40, y: 260, w: 200, h: 80, text: "도형" });
  const [a, b, s] = canvas.getElements().map((e) => e.id);
  canvas.clearSelection();
  run(h, "text-dir:rotate90");
  assert.match(status(h), /텍스트 상자나 도형을 먼저 선택하세요/);
  canvas.setSelectedIds([a, b, s]);
  assert.equal(run(h, "text-dir:rotate270"), true);
  assert.deepEqual(canvas.getElements().map((e) => e.textDir), ["rotate270", "rotate270", "rotate270"]);
  run(h, "text-anchor:bottom");
  assert.deepEqual(canvas.getElements().map((e) => e.textAnchor), ["bottom", "bottom", "bottom"]);
  const card = h.document.querySelector(`[data-element-id="${a}"]`);
  const text = card.querySelector(".slide-el-textbox");
  assert.equal(text.style.writingMode, "vertical-rl");
  assert.equal(text.style.alignContent, "end");
  assert.equal(text.style.transform, "rotate(180deg)");
  run(h, "text-dir:stacked");
  assert.equal(h.document.querySelector(`[data-element-id="${a}"] .slide-el-textbox`).style.textOrientation, "upright");
  run(h, "text-dir:horz");
  assert.deepEqual(canvas.getElements().map((e) => e.textDir), [undefined, undefined, undefined]);
  assert.equal(item(h.document, "text-dir:horz").getAttribute("aria-checked"), "true");
  assert.equal(item(h.document, "text-anchor:bottom").getAttribute("aria-checked"), "true");
  await undo(h);
  assert.equal(canvas.getElements()[0].textDir, "stacked", "one undo step per choice");
  await undo(h);
  assert.equal(canvas.getElements()[0].textDir, "rotate270");
});

test("텍스트 방향 and 텍스트 맞춤 take only the names of the lists", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.selectElement(canvas.getElements()[0].id);
  for (const hostile of ["text-dir:", "text-dir:vert", "text-dir:__proto__", "text-dir:Rotate90", "text-anchor:", "text-anchor:center", "text-anchor:constructor"]) {
    assert.equal(run(h, hostile), true, "handled and ignored: " + hostile);
  }
  assert.equal(canvas.getElements()[0].textDir, undefined);
  assert.equal(canvas.getElements()[0].textAnchor, undefined);
  const fx = h.host.__EASYOFFICE_SLIDE_FX__;
  for (const [dir, anchor] of [["vert", "ctr"], ["", ""], [7, {}], ["__proto__", "constructor"], ["toString", "hasOwnProperty"]]) {
    const out = fx.normalize({ textDir: dir, textAnchor: anchor }, "textbox");
    assert.equal(out.textDir, undefined, String(dir));
    assert.equal(out.textAnchor, undefined, String(anchor));
  }
  assert.deepEqual(fx.normalize({ textDir: "stacked", textAnchor: "middle" }, "textbox"), { textDir: "stacked", textAnchor: "middle" });
  assert.deepEqual(fx.normalize({ textDir: "stacked", textAnchor: "middle" }, "image"), {}, "a picture has no text");
});

test("메모: 새 메모 adds, 이전 and 다음 step through the deck, 삭제 removes, 메모 표시 lists the slide's comments", async () => {
  const h = await openSlide();
  const notes = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  await addSlide(h);
  await addSlide(h);
  const studio = h.host.__EASYOFFICE_SLIDE_STUDIO__ ?? null;
  const deck = h.host.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
  const activeSlideIndex = () => [...h.document.querySelectorAll("#slide-thumb-list .slide-thumb")].findIndex((b) => b.classList.contains("active"));
  assert.equal(deck.length, 3);
  assert.ok(notes);
  const api = h.host.__EASYOFFICE_SLIDE_COMMENTS__;
  assert.ok(api && studio === null);
  // Comments are added through the 새 메모 dialog of the word processor, as the user does.
  const newMemo = async (text, slideIdx) => {
    [...h.document.querySelectorAll("#slide-thumb-list .slide-thumb")][slideIdx].click();
    await flushAsyncTurns(4);
    h.userClick(studioItem(h.document, "review-comment"));
    await flushAsyncTurns(3);
    $(h.document, "doc-comment-input").value = text;
    $(h.document, "btn-doc-comment-ok").click();
    await flushAsyncTurns(4);
  };
  await newMemo("첫째 메모", 0);
  await newMemo("셋째 메모\n두 줄", 2);
  await newMemo("셋째 또 하나", 2);
  assert.deepEqual(deck.map((s) => (s.comments || []).map((c) => c.text)), [["첫째 메모"], [], ["셋째 메모\n두 줄", "셋째 또 하나"]]);
  assert.equal(deck[0].comments[0].author, "작성자");
  assert.match(deck[0].comments[0].date, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}$/);
  assert.equal(deck[0].notes ?? "", "", "a comment is not a speaker note");
  // 이전: from the last added comment back to the first, across the slide that has none.
  run(h, "comment-prev");
  assert.equal(activeSlideIndex(), 2);
  assert.match(status(h), /메모 2\/3/);
  run(h, "comment-prev");
  assert.equal(activeSlideIndex(), 0);
  assert.match(status(h), /메모 1\/3 작성자: 첫째 메모/);
  run(h, "comment-prev");
  assert.match(status(h), /이전 메모가 없습니다/);
  run(h, "comment-next");
  assert.equal(activeSlideIndex(), 2);
  run(h, "comment-next");
  assert.match(status(h), /메모 3\/3/);
  run(h, "comment-next");
  assert.match(status(h), /다음 메모가 없습니다/);
  // 메모 표시 opens the list of the active slide with the selected comment marked.
  run(h, "comments-show");
  assert.equal($(h.document, "slide-comments-dialog").open, true);
  assert.equal(item(h.document, "comments-show").getAttribute("aria-checked"), "true");
  const rows = [...h.document.querySelectorAll("#slide-comments-list li")];
  assert.equal(rows.length, 2);
  assert.deepEqual(rows.map((r) => r.getAttribute("aria-selected")), ["false", "true"]);
  rows[0].click();
  assert.equal(h.document.querySelector("#slide-comments-list li[aria-selected=true] .slide-comment-text").textContent, "셋째 메모\n두 줄");
  // 삭제 removes the selected comment in one undo step.
  $(h.document, "btn-slide-comment-delete").click();
  assert.deepEqual(deck[2].comments.map((c) => c.text), ["셋째 또 하나"]);
  assert.equal($(h.document, "slide-comments-list").children.length, 1);
  await undo(h);
  assert.equal(deck[2].comments.length, 2);
  run(h, "comments-show");
  assert.equal($(h.document, "slide-comments-dialog").open, false);
  run(h, "comment-delete");
  assert.match(status(h), /삭제할 메모를 먼저 선택하세요/);
});

test("the comments of a slide are what the file engine takes: bounded, well formed and one line of author", () => {
  const env = {};
  loadUiModule(UI("slide-comments.js"), env);
  const { normalize, MAX_SLIDE_COMMENTS, MAX_TEXT_BYTES } = env.__EASYOFFICE_SLIDE_COMMENTS__;
  const ok = { author: "김", text: "내용", date: "2026-12-04T10:30:00" };
  assert.deepEqual(normalize([ok]), [ok]);
  assert.deepEqual(normalize([{ ...ok, date: "2026-12-04T10:30:00.123" }])[0].date, "2026-12-04T10:30:00.123");
  assert.equal(normalize([{ ...ok, date: "내일" }])[0].date, "");
  assert.equal(normalize([{ ...ok, date: "2026-12-04T10:30:00Z" }])[0].date, "");
  assert.deepEqual(normalize([{ ...ok, author: "" }, { ...ok, text: "   " }, { ...ok, text: "가".repeat(MAX_TEXT_BYTES / 3 + 1) }, null, 7, "x", {}]), []);
  assert.equal(normalize([{ ...ok, author: "김\n하나\u0000" }])[0].author, "김하나");
  assert.equal([...normalize([{ ...ok, author: "김".repeat(100) }])[0].author].length, 64);
  // A name whose cut at 64 ends in a space is trimmed again, so the engine takes it as it is.
  const cut = normalize([{ ...ok, author: "A".repeat(63) + " " + "B".repeat(6) }])[0].author;
  assert.equal(cut, "A".repeat(63));
  assert.equal(normalize([{ ...ok, author: cut }])[0].author, cut);
  assert.equal(normalize([{ ...ok, text: "a\u0007b\nc" }])[0].text, "ab\nc");
  assert.equal(normalize(Array.from({ length: MAX_SLIDE_COMMENTS + 20 }, () => ok)).length, MAX_SLIDE_COMMENTS);
  for (const hostile of [undefined, null, 7, "x", {}, { length: 3 }]) assert.deepEqual(normalize(hostile), []);
});

test("컬러/회색조 changes how the slide is shown and nothing in the deck", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas, { fill: "FF0000" });
  const before = JSON.stringify(canvas.getElements());
  const pane = $(h.document, "pane-slide");
  assert.equal(pane.dataset.colorView, "color");
  for (const mode of ["grayscale", "bw", "color"]) {
    item(h.document, "view-color:" + mode).click();
    assert.equal(pane.dataset.colorView, mode);
    for (const other of ["color", "grayscale", "bw"]) {
      assert.equal(item(h.document, "view-color:" + other).getAttribute("aria-checked"), String(other === mode), `${mode}/${other}`);
    }
  }
  run(h, "view-color:grayscale");
  assert.equal(run(h, "view-color:sepia"), true, "an unknown mode is handled and ignored");
  assert.equal(pane.dataset.colorView, "grayscale");
  assert.equal(run(h, "view-color:__proto__"), true);
  assert.equal(pane.dataset.colorView, "grayscale");
  assert.equal(JSON.stringify(canvas.getElements()), before, "the deck keeps its colors");
});
