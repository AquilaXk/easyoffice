import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

// PD-465: 홈 > 편집 > 선택 of the slide editor: 모두 선택, 개체 선택 and 선택 창.

async function openSlide() {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-select-pd465" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  return h;
}

const byText = (x, y) => x.localeCompare(y);
const $ = (document, id) => document.getElementById(id);
const run = (h, name) => h.host.__EASYOFFICE_SLIDE_RUN_ACT__(name);
const status = (h) => $(h.document, "status-command-feedback").textContent;
const item = (document, name) => {
  const found = document.querySelector(`#menu-bar [data-slide-act="${name}"]`);
  assert.ok(found, `missing menu item ${name}`);
  return found;
};
const add = (canvas, over = {}) => canvas.addElement({ kind: "textbox", x: 40, y: 40, w: 300, h: 60, text: "글", fontSizePt: 18, ...over });

test("the 편집 menu carries 선택 with 모두 선택, 개체 선택 and 선택 창", async () => {
  const h = await openSlide();
  const d = h.document;
  const sub = item(d, "select-all").closest(".md-sub");
  assert.equal(sub.querySelector(":scope > .md-label").textContent, "선택");
  assert.equal(sub.closest('[data-menu="edit"]') !== null, true);
  assert.deepEqual(["select-all", "select-objects", "select-pane"].map((a) => [...d.querySelectorAll(`#menu-bar [data-slide-act="${a}"]`)].pop().querySelector(".md-label").textContent), ["모두 선택", "개체 선택", "선택 창…"]);
  assert.equal(sub.querySelectorAll('[data-slide-act="select-pane"]').length, 1, "the pane is linked from the submenu too");
});

test("모두 선택 selects every shown object and not a hidden one; an empty slide says so", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  canvas.clearSelection();
  assert.equal(run(h, "select-all"), true);
  assert.match(status(h), /선택할 개체가 없습니다/);
  add(canvas);
  add(canvas, { y: 120 });
  canvas.addElement({ kind: "shape", shapeType: "rect", x: 40, y: 220, w: 100, h: 60, text: "도형" });
  const [a, b, s] = canvas.getElements().map((e) => e.id);
  canvas.updateElement(b, { hidden: true });
  canvas.clearSelection();
  run(h, "select-all");
  assert.deepEqual(canvas.getSelectedIds().sort(byText), [a, s].sort(byText));
  assert.match(status(h), /개체 2개를 선택했습니다/);
});

test("Ctrl+A on the stage selects all objects; in a text field it is left alone", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  add(canvas, { y: 120 });
  canvas.clearSelection();
  const press = (target) => {
    return h.sandbox.dispatchWindowKeydown({ key: "a", ctrlKey: true, target });
  };
  const ev = press($(h.document, "slide-stage-box"));
  assert.equal(canvas.getSelectedIds().length, 2);
  assert.equal(ev.defaultPrevented, true);
  canvas.clearSelection();
  const input = h.document.createElement("input");
  h.document.body.appendChild(input);
  const inField = press(input);
  assert.equal(canvas.getSelectedIds().length, 0);
  assert.equal(inField.defaultPrevented, false);
});

test("개체 선택 is a switch: it checks the item, turns off by itself on Esc and by the item again", async () => {
  const h = await openSlide();
  const el = item(h.document, "select-objects");
  assert.equal(el.getAttribute("aria-checked"), "false");
  run(h, "select-objects");
  assert.equal(el.getAttribute("aria-checked"), "true");
  assert.equal($(h.document, "slide-stage-box").dataset.selectMode, "objects");
  run(h, "select-objects");
  assert.equal(el.getAttribute("aria-checked"), "false");
  assert.equal($(h.document, "slide-stage-box").dataset.selectMode, undefined);
  run(h, "select-objects");
  assert.equal(el.getAttribute("aria-checked"), "true");
  h.sandbox.dispatchWindowKeydown({ key: "Escape", target: $(h.document, "slide-stage-box") });
  assert.equal(el.getAttribute("aria-checked"), "false");
  assert.equal($(h.document, "slide-stage-box").dataset.selectMode, undefined);
});

test("the rubber band takes the objects it encloses whole", async () => {
  const h = await openSlide();
  const { enclosed } = h.host.__EASYOFFICE_SLIDE_SELECT_OBJECTS_RULES__;
  const items = [
    { id: "in", rect: { left: 10, top: 10, right: 50, bottom: 50 } },
    { id: "edge", rect: { left: 0, top: 0, right: 100, bottom: 100 } },
    { id: "half", rect: { left: 60, top: 60, right: 150, bottom: 90 } },
    { id: "out", rect: { left: 200, top: 200, right: 300, bottom: 300 } },
  ];
  assert.deepEqual(enclosed(items, { left: 0, top: 0, right: 100, bottom: 100 }), ["in", "edge"]);
  assert.deepEqual(enclosed(items, { left: 100, top: 100, right: 0, bottom: 0 }), ["in", "edge"], "a band drawn backwards is the same");
  assert.deepEqual(enclosed(items, { left: 5, top: 5, right: 5, bottom: 5 }), [], "a click is no band");
  assert.deepEqual(enclosed([], { left: 0, top: 0, right: 10, bottom: 10 }), []);
  assert.deepEqual(enclosed(items, { left: NaN, top: 0, right: 10, bottom: 10 }), []);
});

test("a band drawn on the stage in 개체 선택 selects the objects and leaves the mode on", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  add(canvas, { y: 140 });
  const [a, b] = canvas.getElements().map((e) => e.id);
  const box = $(h.document, "slide-stage-box");
  const rects = new Map([[a, { left: 10, top: 10, right: 60, bottom: 40 }], [b, { left: 10, top: 100, right: 60, bottom: 140 }]]);
  for (const [id, r] of rects) {
    const card = h.document.querySelector(`[data-element-id="${id}"]`);
    card.getBoundingClientRect = () => ({ ...r, width: r.right - r.left, height: r.bottom - r.top, x: r.left, y: r.top });
  }
  box.getBoundingClientRect = () => ({ left: 0, top: 0, right: 400, bottom: 300, width: 400, height: 300, x: 0, y: 0 });
  run(h, "select-objects");
  const fire = (type, x, y, target = box) => target.dispatchEvent({ type, clientX: x, clientY: y, button: 0, target, preventDefault() {}, stopImmediatePropagation() {} });
  fire("mousedown", 0, 0);
  assert.ok(box.querySelector(".slide-marquee"), "the band is drawn");
  fire("mousemove", 80, 60, h.document);
  fire("mouseup", 80, 60, h.document);
  assert.equal(box.querySelector(".slide-marquee"), null);
  assert.deepEqual(canvas.getSelectedIds(), [a]);
  assert.equal(box.dataset.selectMode, "objects");
  fire("mousedown", 0, 0);
  fire("mousemove", 90, 160, h.document);
  fire("mouseup", 90, 160, h.document);
  assert.deepEqual(canvas.getSelectedIds().sort(byText), [a, b].sort(byText));
});

test("closeAll or Escape during an active rubber-band drag removes the marquee and detaches listeners", async () => {
  const h = await openSlide();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  add(canvas);
  const [a] = canvas.getElements().map((e) => e.id);
  const box = $(h.document, "slide-stage-box");
  const card = h.document.querySelector(`[data-element-id="${a}"]`);
  card.getBoundingClientRect = () => ({ left: 10, top: 10, right: 60, bottom: 40, width: 50, height: 30, x: 10, y: 10 });
  box.getBoundingClientRect = () => ({ left: 0, top: 0, right: 400, bottom: 300, width: 400, height: 300, x: 0, y: 0 });
  const fire = (type, x, y, target = box) => target.dispatchEvent({ type, clientX: x, clientY: y, button: 0, target, preventDefault() {}, stopImmediatePropagation() {} });

  // 1) Module leave (onLeaveModule -> closeAll) mid-drag cleans up marquee and document listeners.
  canvas.clearSelection();
  run(h, "select-objects");
  fire("mousedown", 0, 0);
  assert.equal(box.querySelectorAll(".slide-marquee").length, 1);
  canvas.onLeaveModule();
  assert.equal(box.querySelector(".slide-marquee"), null);
  assert.equal(box.dataset.selectMode, undefined);
  fire("mousemove", 80, 60, h.document);
  fire("mouseup", 80, 60, h.document);
  assert.equal(box.querySelector(".slide-marquee"), null);
  assert.deepEqual(canvas.getSelectedIds(), []);

  // 2) Escape mid-drag also cleans up marquee and listeners without selecting.
  run(h, "select-objects");
  fire("mousedown", 0, 0);
  assert.equal(box.querySelectorAll(".slide-marquee").length, 1);
  h.sandbox.dispatchWindowKeydown({ key: "Escape", target: box });
  assert.equal(box.querySelector(".slide-marquee"), null);
  assert.equal(box.dataset.selectMode, undefined);
  fire("mousemove", 80, 60, h.document);
  fire("mouseup", 80, 60, h.document);
  assert.deepEqual(canvas.getSelectedIds(), []);

  // 3) Slide re-render (adding/switching slide) or window blur mid-drag also cleans up marquee and listeners.
  run(h, "select-objects");
  fire("mousedown", 0, 0);
  assert.equal(box.querySelectorAll(".slide-marquee").length, 1);
  h.userClick($(h.document, "btn-add-slide"));
  await flushAsyncTurns(4);
  assert.equal(box.querySelector(".slide-marquee"), null);
  fire("mousemove", 80, 60, h.document);
  fire("mouseup", 80, 60, h.document);
  assert.deepEqual(canvas.getSelectedIds(), []);

  fire("mousedown", 0, 0);
  assert.equal(box.querySelectorAll(".slide-marquee").length, 1);
  h.sandbox.dispatchWindowEvent("blur");
  assert.equal(box.querySelector(".slide-marquee"), null);
  fire("mousemove", 80, 60, h.document);
  fire("mouseup", 80, 60, h.document);
  assert.deepEqual(canvas.getSelectedIds(), []);
});
