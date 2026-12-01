import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

test("슬라이드 ▸ 레이아웃 submenu switches only the active slide layout, syncs aria-checked, and supports undo", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-layout-pd422" });
  await flushAsyncTurns(10);
  const { document } = h;

  // Duplicate slide so we verify layout changes are per-slide
  document.getElementById("btn-slide-duplicate")?.click();
  await flushAsyncTurns(6);

  const thumbs = () => Array.from(document.querySelectorAll("#slide-thumb-list .slide-thumb"));
  assert.ok(thumbs().length >= 2, "must have at least 2 slides");

  // Switch to slide 0 and apply 'sectionHeader' via 슬라이드 ▸ 레이아웃 submenu
  thumbs()[0].click();
  await flushAsyncTurns(4);
  const secItem = document.querySelector('#menu-bar [data-slide-act="set-layout:sectionHeader"]');
  assert.ok(secItem, "missing sectionHeader layout submenu item");
  secItem.click();
  await flushAsyncTurns(6);

  const stage = document.getElementById("slide-stage-box");
  assert.equal(stage.dataset.layout, "sectionHeader");
  assert.equal(secItem.getAttribute("aria-checked"), "true");
  assert.equal(
    document.querySelector('#menu-bar [data-slide-act="set-layout:titleAndContent"]').getAttribute("aria-checked"),
    "false",
  );

  // Slide 1 keeps its own layout ('titleSlide') and updates aria-checked when selected
  thumbs()[1].click();
  await flushAsyncTurns(4);
  assert.equal(stage.dataset.layout, "titleSlide");
  assert.equal(secItem.getAttribute("aria-checked"), "false");
  assert.equal(
    document.querySelector('#menu-bar [data-slide-act="set-layout:titleSlide"]').getAttribute("aria-checked"),
    "true",
  );

  // Apply 'blank' on slide 1 then undo back to 'titleSlide'
  document.querySelector('#menu-bar [data-slide-act="set-layout:blank"]').click();
  await flushAsyncTurns(6);
  assert.equal(stage.dataset.layout, "blank");

  document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(8);
  assert.equal(stage.dataset.layout, "titleSlide");

  // Thumbnail context menu '레이아웃…' opens the layout dialog for the clicked slide
  const ctxBtn = document.querySelector('#slide-context-menu [data-slide-action="layout"]');
  assert.ok(ctxBtn, "missing thumbnail context menu layout action");
  thumbs()[0].dispatchEvent({ type: "contextmenu", clientX: 20, clientY: 20, target: thumbs()[0], preventDefault() {}, bubbles: true });
  await flushAsyncTurns(4);
  ctxBtn.click();
  await flushAsyncTurns(4);
  const dlg = document.getElementById("slide-layout-dialog");
  assert.equal(dlg.open, true);
  assert.equal(document.getElementById("slide-layout-dialog-select").value, "sectionHeader");
  document.getElementById("slide-layout-dialog-select").value = "twoColumn";
  document.getElementById("btn-slide-layout-ok").click();
  await flushAsyncTurns(6);
  assert.equal(stage.dataset.layout, "twoColumn");
});

test("ribbon-catalog MODULE_SPECS uses short module labels without verbose prose", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-ribbon-specs-pd422" });
  await flushAsyncTurns(6);
  const specs = h.host.__EASYOFFICE_RIBBON_CATALOG__.MODULE_SPECS;
  for (const [k, v] of Object.entries(specs)) {
    assert.ok(typeof v === "string" && v.length > 0 && v.length <= 12, `${k}: ${v}`);
    assert.ok(!v.includes("("), `${k} should not include parenthetical extension prose: ${v}`);
  }
});
