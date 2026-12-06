import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

async function openSlideWindow(extra = {}) {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd467", ...extra });
  await flushAsyncTurns(10);
  return h;
}

const byId = (h, id) => h.document.getElementById(id);
const runAct = (h, act) => h.document.defaultView.__EASYOFFICE_SLIDE_RUN_ACT__(act);
const canvas = (h) => h.document.defaultView.__EASYOFFICE_SLIDE_CANVAS__;
const deckOf = (h) => h.document.defaultView.__EASYOFFICE_SLIDE_DECK__ || null;

function selectOption(el, value) {
  el.value = value;
  el.dispatchEvent({ type: "change", target: el });
}

test("Slide Quick Styles (빠른 스타일): requires selection, builds 42 theme-driven presets, applies to shapes & textboxes with 1-step undo", async () => {
  const h = await openSlideWindow();
  const c = canvas(h);
  const qs = h.document.defaultView.__EASYOFFICE_SLIDE_QUICK_STYLES__;
  assert.ok(qs && typeof qs.buildPresets === "function", "slide-quick-styles helper is registered");

  // Without selection, refuses cleanly without opening dialog.
  c.clearSelection();
  assert.equal(runAct(h, "quick-styles"), true);
  assert.equal(byId(h, "slide-quick-styles-dialog").open, false);
  assert.match(byId(h, "status-command-feedback").textContent, /선택/);

  // Add a shape and a textbox, select both.
  const shape = c.addElement({ kind: "shape", shapeKind: "rect", x: 60, y: 80, w: 180, h: 90, text: "도형" });
  const tb = c.addElement({ kind: "textbox", x: 280, y: 80, w: 180, h: 90, text: "상자" });
  const origFill = shape.fill;
  const origStroke = shape.stroke;
  c.setSelectedIds([shape.id, tb.id]);

  // Open Quick Styles dialog and check 42 presets (7 theme slots x 6 style families).
  assert.equal(runAct(h, "quick-styles"), true);
  const dlg = byId(h, "slide-quick-styles-dialog");
  assert.equal(dlg.open, true);
  const presets = qs.buildPresets(h.document.defaultView.__EASYOFFICE_SLIDE_COLORS_MATH__.SCHEMES[0].colors);
  assert.equal(presets.length, 42);

  // Filter to 강한 효과 (intense) and pick Accent 2 preset.
  selectOption(byId(h, "slide-qs-category"), "intense");
  const presetSel = byId(h, "slide-qs-preset");
  assert.equal(presetSel.children.length, 7);
  selectOption(presetSel, presetSel.children[2].value);
  assert.ok(byId(h, "slide-qs-preview").children.length >= 3, "preview swatches rendered");

  // Apply and verify both shape and textbox updated.
  byId(h, "btn-slide-qs-ok").click();
  assert.equal(dlg.open, false);
  assert.notEqual(shape.fill, origFill);
  assert.equal(shape.fillExt?.kind, "gradient");
  assert.ok(shape.shadow && shape.shadow.blurPt > 0, "intense style applies shadow");
  assert.equal(tb.fill, shape.fill);
  assert.equal(tb.color, "FFFFFF");

  // Undo reverts both elements in 1 step.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  const restoredShape = c.getElements().find((e) => e.id === shape.id);
  assert.equal(restoredShape.fill, origFill);
  assert.equal(restoredShape.stroke, origStroke);
  assert.equal(restoredShape.fillExt, undefined);
});

test("Slide Theme Gallery (테마 갤러리): applies coordinated colors, fonts, master defaults, and background with 1-step undo while preserving picture bg", async () => {
  const h = await openSlideWindow();
  const c = canvas(h);
  const themesApi = h.document.defaultView.__EASYOFFICE_SLIDE_THEMES__;
  assert.ok(themesApi && Array.isArray(themesApi.THEMES) && themesApi.THEMES.length >= 8, "theme gallery presets exist");

  // Create a shape using default EasyOffice Accent 1 (#4F5BD5) so recoloring is observable.
  const shape = c.addElement({ kind: "shape", shapeKind: "roundRect", x: 80, y: 120, w: 200, h: 80, fill: "4F5BD5", stroke: "7A5AF8", color: "FFFFFF" });
  const slide0 = c.currentSlide();
  assert.equal(slide0.colorScheme, undefined);

  // Open Theme Gallery dialog, select "이온" (dark theme).
  assert.equal(runAct(h, "theme-gallery"), true);
  const dlg = byId(h, "slide-theme-dialog");
  assert.equal(dlg.open, true);
  const sel = byId(h, "slide-theme-preset");
  const ion = themesApi.THEMES.find((t) => t.id === "ion");
  assert.ok(ion, "ion theme exists");
  selectOption(sel, ion.id);
  assert.ok(byId(h, "slide-theme-preview").children.length >= 6);
  assert.ok(byId(h, "slide-theme-meta").textContent.length > 0);

  byId(h, "btn-slide-theme-ok").click();
  assert.equal(dlg.open, false);

  // Verify coordinated theme bundle applied + object recolored from EasyOffice Accent 1 to Ion Accent 1.
  const after = c.currentSlide();
  assert.equal(after.colorScheme?.name, ion.name);
  assert.deepEqual(after.colorScheme?.colors, ion.colors);
  assert.equal(after.fontScheme?.majorEa, ion.fonts.majorEa);
  assert.equal(after.masterDefaults?.titleColor, ion.masterDefaults.titleColor);
  assert.equal(after.background?.kind, ion.background.kind);
  const updatedShape = c.getElements().find((e) => e.id === shape.id);
  assert.equal(updatedShape.fill, ion.colors[4], "accent 1 recolored to ion accent 1");
  assert.equal(updatedShape.stroke, ion.colors[5], "accent 2 recolored to ion accent 2");

  // Picture background is preserved when switching to another theme.
  after.background = { kind: "picture", imageId: "img-keep", mime: "image/png" };
  assert.equal(runAct(h, "theme-gallery"), true);
  selectOption(byId(h, "slide-theme-preset"), "facet");
  byId(h, "btn-slide-theme-ok").click();
  assert.equal(c.currentSlide().background?.kind, "picture", "custom picture background is not overwritten");

  // Undo reverts theme switch cleanly.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(c.currentSlide().colorScheme?.name, ion.name);
});

test("Slide Compare & Merge (비교·결합): diffs slides via engine decoder, filters changes, merges selected changes with 1-step undo, and fails closed on hostile input", async () => {
  const decodedSlides = [
    { title: "1번 슬라이드(수정됨)", bullets: ["변경된 내용"], notes: "새 메모", layout: "titleAndContent", transition: "fade", aspect: "16:9", elements: [] },
    { title: "추가된 슬라이드", bullets: ["신규 항목"], notes: "", layout: "titleAndContent", transition: "none", aspect: "16:9", elements: [] },
  ];
  const h = await openSlideWindow({
    tauriInvoke: async (cmd, args) => {
      if (cmd === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (cmd === "convert_document_format") {
        const req = JSON.parse(args.payload);
        if (req.fileName === "not-a-slide.docx") return JSON.stringify({ status: "OK", module: "DOC", format: "docx", blocks: [] });
        if (req.fileName === "corrupt.pptx") throw new Error("손상된 PPTX 파일입니다.");
        if (req.fileName === "too-many.pptx") {
          return JSON.stringify({
            status: "OK", module: "SLIDE", format: "pptx",
            slides: Array.from({ length: 513 }, (_, i) => ({ title: `S${i}`, bullets: [], elements: [] })),
          });
        }
        return JSON.stringify({ status: "OK", module: "SLIDE", format: "pptx", slides: decodedSlides });
      }
      return null;
    },
  });
  const cmp = h.document.defaultView.__EASYOFFICE_SLIDE_COMPARE__;
  assert.ok(cmp && typeof cmp.compareBytes === "function", "slide-compare API is registered");

  // Seed current deck with 2 slides: slide 0 will be modified, slide 1 will be removed (since target has different title/extra slide).
  const c = canvas(h);
  const s0 = c.currentSlide();
  s0.title = "1번 슬라이드";
  s0.lower = "기존 내용";

  assert.equal(runAct(h, "slide-compare"), true);
  assert.equal(byId(h, "slide-compare-dialog").open, true);

  // Fail-Closed edge cases:
  assert.equal(await cmp.compareBytes("empty.pptx", new Uint8Array(0)), null);
  assert.match(byId(h, "slide-compare-status").textContent, /빈 파일/);

  assert.equal(await cmp.compareBytes("huge.pptx", { byteLength: 10 * 1024 * 1024 + 1 }), null);
  assert.match(byId(h, "slide-compare-status").textContent, /10 MiB/);

  assert.equal(await cmp.compareBytes("not-a-slide.docx", new Uint8Array([1, 2, 3])), null);
  assert.match(byId(h, "slide-compare-status").textContent, /프레젠테이션/);

  assert.equal(await cmp.compareBytes("corrupt.pptx", new Uint8Array([1, 2, 3])), null);
  assert.match(byId(h, "slide-compare-status").textContent, /손상된/);

  assert.equal(await cmp.compareBytes("too-many.pptx", new Uint8Array([1, 2, 3])), null);
  assert.match(byId(h, "slide-compare-status").textContent, /512/);

  // Real comparison against decodedSlides:
  const diff = await cmp.compareBytes("revised.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.ok(diff, "comparison succeeded");
  assert.equal(diff.counts.modified, 1);
  assert.equal(diff.counts.added, 1);
  assert.equal(byId(h, "btn-slide-compare-merge").disabled, false);

  // Merge checked changes (both modified slide 0 and added slide 1).
  byId(h, "btn-slide-compare-merge").click();
  await flushAsyncTurns(4);
  assert.equal(byId(h, "slide-compare-dialog").open, false);

  // Verify merged deck now has 2 slides with updated slide 0 and added slide 1.
  const thumbs = h.document.querySelectorAll("#slide-thumb-list .slide-thumb");
  assert.equal(thumbs.length, 2);
  assert.equal(c.currentSlide().title, "1번 슬라이드(수정됨)");

  // Undo reverts merge cleanly back to 1 slide with original title.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(h.document.querySelectorAll("#slide-thumb-list .slide-thumb").length, 1);
  assert.equal(c.currentSlide().title, "1번 슬라이드");

  // Pure helper guard: merging all-removed never produces an empty 0-slide deck.
  const onlyRemoved = cmp.diffDecks([{ title: "유일한 슬라이드", lower: "", elements: [] }], []);
  assert.equal(onlyRemoved.counts.removed, 1);
  const safeMerged = cmp.mergeSelectedEntries([{ title: "유일한 슬라이드", lower: "", elements: [] }], onlyRemoved.entries, new Set([0]));
  assert.ok(safeMerged.length >= 1, "merged deck always keeps at least 1 slide");
});
