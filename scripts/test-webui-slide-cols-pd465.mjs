import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem, switchModule } from "./test-support/modules.mjs";

// PD-465: 홈 > 단락 > 열 추가 또는 제거 of the slide editor: 한 열, 두 열, 세 열 and 기타 열… (숫자, 간격).

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd465" });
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

test("the menu carries 열 추가 또는 제거 with its four items", async () => {
  const h = await openSlide();
  const d = h.document;
  assert.deepEqual(["text-cols:one", "text-cols:two", "text-cols:three", "text-cols:more"].map((a) => label(d, a)), ["한 열", "두 열", "세 열", "기타 열…"]);
  const sub = item(d, "text-cols:one").closest(".md-sub");
  assert.equal(sub.querySelector(":scope > .md-label").textContent, "열 추가 또는 제거");
});

test("두 열 and 세 열 set the selected text boxes and shapes in one undo step and are drawn as columns", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.addElement({ kind: "shape", shapeType: "rect", x: 40, y: 260, w: 200, h: 80, text: "도형" });
  const [a, s] = canvas.getElements().map((e) => e.id);
  canvas.clearSelection();
  run(h, "text-cols:two");
  assert.match(status(h), /텍스트 상자나 도형을 먼저 선택하세요/);
  canvas.setSelectedIds([a, s]);
  assert.equal(run(h, "text-cols:two"), true);
  assert.deepEqual(canvas.getElements().map((e) => e.textCols), [{ count: 2, spacingCpt: 3600 }, { count: 2, spacingCpt: 3600 }]);
  const text = h.document.querySelector(`[data-element-id="${a}"] .slide-el-textbox`);
  assert.equal(text.style.columnCount, "2");
  assert.equal(text.style.columnFill, "auto");
  assert.match(text.style.columnGap, /cqw$/);
  assert.equal(item(h.document, "text-cols:two").getAttribute("aria-checked"), "true");
  run(h, "text-cols:three");
  assert.equal(item(h.document, "text-cols:three").getAttribute("aria-checked"), "true");
  assert.equal(canvas.getElements()[0].textCols.count, 3);
  run(h, "text-cols:one");
  assert.deepEqual(canvas.getElements().map((e) => e.textCols), [undefined, undefined]);
  assert.equal(item(h.document, "text-cols:one").getAttribute("aria-checked"), "true");
  assert.equal(h.document.querySelector(`[data-element-id="${a}"] .slide-el-textbox`).style.columnCount, "");
  await undo(h);
  assert.equal(canvas.getElements()[0].textCols.count, 3, "one undo step per choice");
  await undo(h);
  assert.equal(canvas.getElements()[0].textCols.count, 2);
});

test("기타 열… takes the number and the gap in centimetres and keeps the dialog open on a bad value", async () => {
  const h = await openSlide();
  const d = h.document;
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.selectElement(canvas.getElements()[0].id);
  assert.equal(run(h, "text-cols:more"), true);
  assert.equal($(d, "slide-cols-dialog").open, true);
  assert.equal($(d, "slide-cols-number").value, "1");
  assert.equal($(d, "slide-cols-spacing").value, "1.27");
  for (const [n, gap] of [["17", "1"], ["0", "1"], ["2.5", "1"], ["abc", "1"], ["", "1"], ["2", "-1"], ["2", "7.5"], ["2", "x"], ["2", ""], ["2", "   "]]) {
    $(d, "slide-cols-number").value = n;
    $(d, "slide-cols-spacing").value = gap;
    h.userClick($(d, "btn-slide-cols-ok"));
    assert.equal($(d, "slide-cols-dialog").open, true, `${n}/${gap}`);
    assert.notEqual($(d, "slide-cols-status").textContent, "", `${n}/${gap}`);
    assert.equal(canvas.getElements()[0].textCols, undefined, `${n}/${gap}`);
  }
  $(d, "slide-cols-number").value = "4";
  $(d, "slide-cols-spacing").value = "2";
  h.userClick($(d, "btn-slide-cols-ok"));
  assert.equal($(d, "slide-cols-dialog").open, false);
  assert.deepEqual(canvas.getElements()[0].textCols, { count: 4, spacingCpt: 5669 });
  assert.equal(h.document.querySelector(`[data-element-id="${canvas.getElements()[0].id}"] .slide-el-textbox`).style.columnCount, "4");
});

test("기타 열… max spacing matches input[max=7.05] in validation message and dialog hydration", async () => {
  const h = await openSlide();
  const d = h.document;
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  const id = canvas.getElements()[0].id;
  canvas.selectElement(id);
  assert.equal($(d, "slide-cols-spacing").getAttribute("max"), "7.05");

  run(h, "text-cols:more");
  $(d, "slide-cols-number").value = "2";
  $(d, "slide-cols-spacing").value = "7.06";
  h.userClick($(d, "btn-slide-cols-ok"));
  assert.equal($(d, "slide-cols-dialog").open, true, "7.06cm exceeds max 7.05cm");
  assert.match($(d, "slide-cols-status").textContent, /0~7\.05cm/);

  $(d, "slide-cols-spacing").value = "7.05";
  h.userClick($(d, "btn-slide-cols-ok"));
  assert.equal($(d, "slide-cols-dialog").open, false, "7.05cm is accepted");
  assert.deepEqual(canvas.getElements()[0].textCols, { count: 2, spacingCpt: 19984 });

  // Hydrating a box at the exact engine cap (20000 cpt) stays within max="7.05" and confirms cleanly.
  canvas.updateElement(id, { textCols: { count: 2, spacingCpt: 20000 } });
  run(h, "text-cols:more");
  assert.equal($(d, "slide-cols-spacing").value, "7.05");
  $(d, "slide-cols-number").value = "3";
  h.userClick($(d, "btn-slide-cols-ok"));
  assert.equal($(d, "slide-cols-dialog").open, false);
  assert.equal(canvas.getElements()[0].textCols.count, 3);
});

test("the columns are what the file engine takes: bounded, whole and only for text", async () => {
  const h = await openSlide();
  const fx = h.host.__EASYOFFICE_SLIDE_FX__;
  for (const hostile of [null, 2, "2", [2], { count: 1 }, { count: 0 }, { count: 17 }, { count: 2.5 }, { count: -2 }, { count: "2" }, { count: 2, spacingCpt: 20001 }, { count: 2, spacingCpt: -1 }, { count: 2, spacingCpt: 1.5 }, { count: 2, spacingCpt: "5" }, { count: Infinity }, { count: NaN }, {}]) {
    assert.equal(fx.normalize({ textCols: hostile }, "textbox").textCols, undefined, JSON.stringify(hostile));
  }
  assert.deepEqual(fx.normalize({ textCols: { count: 16, spacingCpt: 20000 } }, "textbox").textCols, { count: 16, spacingCpt: 20000 });
  assert.deepEqual(fx.normalize({ textCols: { count: 3 } }, "shape").textCols, { count: 3, spacingCpt: 0 });
  assert.equal(fx.normalize({ textCols: { count: 3 } }, "image").textCols, undefined, "a picture has no text");
});

test("a menu name outside the list changes nothing", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  canvas.selectElement(canvas.getElements()[0].id);
  for (const hostile of ["text-cols:", "text-cols:four", "text-cols:__proto__", "text-cols:constructor", "text-cols:One", "text-cols:2"]) {
    assert.equal(run(h, hostile), true, "handled and ignored: " + hostile);
  }
  assert.equal(canvas.getElements()[0].textCols, undefined);
});
