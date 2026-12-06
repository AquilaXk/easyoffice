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

test("Quick Styles produces canonical slide-fx shadow schema, valid CSS drop-shadow, clears dash and per-run colors, and survives wire serialization", async () => {
  const h = await openSlideWindow();
  const c = canvas(h);
  const fx = h.document.defaultView.__EASYOFFICE_SLIDE_FX__;
  const codec = h.document.defaultView.__EASYOFFICE_SLIDE_CANVAS_CODEC__;

  const shape = c.addElement({
    kind: "shape", shapeType: "rect", x: 60, y: 80, w: 180, h: 90, text: "도형", dash: "dash",
  });
  const tb = c.addElement({
    kind: "textbox", x: 280, y: 80, w: 180, h: 90, text: "서식 글",
    paragraphs: [{ level: 0, runs: [{ text: "서식 글", color: "111111" }] }],
  });
  c.setSelectedIds([shape.id, tb.id]);

  assert.equal(runAct(h, "quick-styles"), true);
  selectOption(byId(h, "slide-qs-category"), "intense");
  const presetSel = byId(h, "slide-qs-preset");
  selectOption(presetSel, presetSel.children[1].value);
  byId(h, "btn-slide-qs-ok").click();

  // Canonical shadow schema: alphaPct / blurPt / distPt / angleDeg (no dxPt/dyPt/alpha).
  assert.deepEqual(shape.shadow, { color: "000000", alphaPct: 35, blurPt: 7, distPt: 4, angleDeg: 90 });
  assert.equal("dxPt" in shape.shadow, false);
  assert.equal("alpha" in shape.shadow, false);
  assert.equal(shape.dash, undefined, "dashed outline reset to solid");
  assert.equal(tb.paragraphs[0].runs[0].color, undefined, "per-run text color cleared to inherit preset contrast");

  // Rendered DOM filter must be valid CSS drop-shadow with no NaN.
  const card = h.document.querySelector(`#slide-canvas-layer [data-element-id="${shape.id}"]`);
  assert.ok(card, "shape card rendered");
  assert.doesNotMatch(card.style.filter, /NaN/, `filter must not contain NaN: ${card.style.filter}`);
  assert.match(card.style.filter, /drop-shadow\([^)]*rgba\(0, 0, 0, 0\.35\)\)/);

  // Wire serialization preserves shadow identically.
  const wire = fx.normalize(shape, shape.kind);
  assert.deepEqual(wire.shadow, shape.shadow);
  const payload = codec.serializeDeckPayload([c.currentSlide()], h.document);
  assert.deepEqual(payload.slides[0].elements.find((e) => e.id === shape.id).shadow, shape.shadow);
});

test("Theme Gallery defaults to EasyOffice on a fresh deck, preserves Ion dk1/lt1 readability and black shadows, and recolors gradient fillExt", async () => {
  const h = await openSlideWindow();
  const c = canvas(h);
  const qs = h.document.defaultView.__EASYOFFICE_SLIDE_QUICK_STYLES__;
  const themesApi = h.document.defaultView.__EASYOFFICE_SLIDE_THEMES__;

  // Fresh deck (no explicit colorScheme) selects EasyOffice by default in Theme Gallery.
  assert.equal(runAct(h, "theme-gallery"), true);
  assert.equal(byId(h, "slide-theme-preset").value, "easyoffice");
  byId(h, "slide-theme-dialog").querySelector("[data-dialog-close]").click();

  const shape = c.addElement({
    kind: "shape", shapeType: "rect", x: 40, y: 40, w: 200, h: 90,
    fill: "4F5BD5", stroke: "7A5AF8", color: "FFFFFF",
    fillExt: { kind: "gradient", from: "4F5BD5", to: "7A5AF8", angleDeg: 90 },
    shadow: { color: "000000", alphaPct: 35, blurPt: 7, distPt: 4, angleDeg: 90 },
  });

  const ion = themesApi.THEMES.find((t) => t.id === "ion");
  assert.equal(ion.colors[0], "000000", "OOXML dk1 remains dark so shadows and light-fill text stay readable");
  assert.equal(ion.colors[1], "FFFFFF", "OOXML lt1 remains light so dark-fill text stays readable");

  assert.equal(runAct(h, "theme-gallery"), true);
  selectOption(byId(h, "slide-theme-preset"), "ion");
  byId(h, "btn-slide-theme-ok").click();

  const updated = c.getElements().find((e) => e.id === shape.id);
  assert.equal(updated.shadow.color, "000000", "black drop shadow is not inverted to white");
  assert.equal(updated.fillExt.from, ion.colors[4], "gradient fillExt from-stop recolored");
  assert.equal(updated.fillExt.to, ion.colors[5], "gradient fillExt to-stop recolored");

  // Quick Style light preset on Ion theme keeps dark text on pale fill.
  const ionLight = qs.buildPresets(ion.colors).find((p) => p.family === "light" && p.id.endsWith(":4"));
  assert.equal(ionLight.color, "000000");
});

test("Slide Compare detects table/chart/style/background diffs, cancels in-flight decode on close, resets on reopen, preserves deck metadata/actions, and avoids no-op undo", async () => {
  let resolveSlow = null;
  const h = await openSlideWindow({
    tauriInvoke: async (cmd, args) => {
      if (cmd === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (cmd === "convert_document_format") {
        const req = JSON.parse(args.payload);
        if (req.fileName === "slow.pptx") {
          return await new Promise((resolve) => { resolveSlow = resolve; });
        }
        if (req.fileName === "empty-deck.pptx") {
          return JSON.stringify({ status: "OK", module: "SLIDE", format: "pptx", slides: [] });
        }
        return JSON.stringify({
          status: "OK", module: "SLIDE", format: "pptx",
          slides: [
            {
              title: "S1", bullets: [], aspect: "4:3",
              elements: [
                { id: "t1", kind: "table", x: 40, y: 40, w: 360, h: 150, rows: [["항목", "999"]] },
                { id: "c1", kind: "chart", x: 420, y: 40, w: 300, h: 180, chartType: "column", title: "매출", categories: ["1분기"], series: [{ name: "실적", values: [250] }] },
              ],
            },
            { title: "추가 슬라이드", bullets: [], aspect: "4:3", elements: [] },
          ],
        });
      }
      return null;
    },
  });
  const cmp = h.document.defaultView.__EASYOFFICE_SLIDE_COMPARE__;
  const c = canvas(h);

  // 1) Rich diff detection: table cells, chart series, shape fill/size, background, hidden, footer, comments.
  const baseSlide = {
    title: "S1", lower: "", notes: "", layout: "titleAndContent", transition: "none",
    background: { kind: "solid", color: "FFFFFF" },
    elements: [
      { id: "t1", kind: "table", x: 40, y: 40, w: 360, h: 150, rows: [["항목", "100"]] },
      { id: "c1", kind: "chart", x: 420, y: 40, w: 300, h: 180, chartType: "column", title: "매출", categories: ["1분기"], series: [{ name: "실적", values: [100] }] },
      { id: "sh1", kind: "shape", shapeType: "rect", x: 40, y: 220, w: 120, h: 60, text: "A", fill: "4F5BD5", stroke: "4F5BD5" },
    ],
  };
  const tableDiff = cmp.diffDecks([baseSlide], [{ ...structuredClone(baseSlide), elements: [{ ...baseSlide.elements[0], rows: [["항목", "999"]] }, baseSlide.elements[1], baseSlide.elements[2]] }]);
  assert.equal(tableDiff.counts.modified, 1, "table cell change detected");
  const chartDiff = cmp.diffDecks([baseSlide], [{ ...structuredClone(baseSlide), elements: [baseSlide.elements[0], { ...baseSlide.elements[1], series: [{ name: "실적", values: [999] }] }, baseSlide.elements[2]] }]);
  assert.equal(chartDiff.counts.modified, 1, "chart value change detected");
  const styleDiff = cmp.diffDecks([baseSlide], [{ ...structuredClone(baseSlide), elements: [baseSlide.elements[0], baseSlide.elements[1], { ...baseSlide.elements[2], fill: "E65100" }] }]);
  assert.equal(styleDiff.counts.modified, 1, "shape fill change detected");
  const bgDiff = cmp.diffDecks([baseSlide], [{ ...structuredClone(baseSlide), background: { kind: "solid", color: "1B1F3B" } }]);
  assert.equal(bgDiff.counts.modified, 1, "background change detected");
  assert.match(bgDiff.entries[0].details, /배경/);

  // 2) Closing dialog cancels in-flight async decode.
  assert.equal(runAct(h, "slide-compare"), true);
  const pending = cmp.compareBytes("slow.pptx", new Uint8Array([1, 2, 3, 4]));
  await flushAsyncTurns(2);
  byId(h, "slide-compare-dialog").querySelector("[data-dialog-close]").click();
  assert.ok(typeof resolveSlow === "function", "slow decode was invoked");
  resolveSlow(JSON.stringify({ status: "OK", module: "SLIDE", format: "pptx", slides: [{ title: "늦은 응답", bullets: [], elements: [] }] }));
  const cancelledRes = await pending;
  assert.equal(cancelledRes, null, "in-flight decode ignored after dialog close");
  assert.equal(byId(h, "btn-slide-compare-merge").disabled, true);

  // 3) Re-opening Compare resets stale diff state and UI.
  assert.equal(runAct(h, "slide-compare"), true);
  const s0 = c.currentSlide();
  s0.title = "S1";
  s0.aspect = "16:9";
  s0.colorScheme = { name: "Office", colors: h.document.defaultView.__EASYOFFICE_SLIDE_THEMES__.THEMES[0].colors };
  const okDiff = await cmp.compareBytes("other.pptx", new Uint8Array([1, 2, 3, 4]));
  assert.ok(okDiff && okDiff.counts.added === 1);
  byId(h, "slide-compare-dialog").querySelector("[data-dialog-close]").click();
  assert.equal(runAct(h, "slide-compare"), true);
  assert.equal(byId(h, "slide-compare-filename").textContent, "선택 안 함");
  assert.equal(byId(h, "slide-compare-summary").textContent, "");
  assert.equal(byId(h, "slide-compare-list").children.length, 0);
  assert.equal(byId(h, "btn-slide-compare-merge").disabled, true);

  // 4) Merging preserves current deck's aspect & colorScheme across merged/added slides.
  await cmp.compareBytes("other.pptx", new Uint8Array([1, 2, 3, 4]));
  byId(h, "btn-slide-compare-merge").click();
  await flushAsyncTurns(4);
  assert.equal(c.currentSlide().aspect, "16:9", "deck aspect preserved after merging 4:3 target slide");
  assert.equal(c.currentSlide().colorScheme?.name, "Office", "deck colorScheme preserved after merge");

  // 5) Attempting to delete the sole remaining slide does not claim 삭제 1 or push a no-op undo.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(h.document.querySelectorAll("#slide-thumb-list .slide-thumb").length, 1);
  assert.equal(runAct(h, "slide-compare"), true);
  const emptyDiff = await cmp.compareBytes("empty-deck.pptx", new Uint8Array([1, 2, 3, 4]));
  assert.equal(emptyDiff.counts.removed, 1);
  byId(h, "btn-slide-compare-merge").click();
  await flushAsyncTurns(2);
  assert.doesNotMatch(byId(h, "status-command-feedback").textContent, /삭제 1/, "does not falsely report 삭제 1 when 1-slide guard blocks deletion");
});
