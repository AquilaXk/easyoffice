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

const VALID_PNG_A = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const VALID_PNG_B = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

function makeValidMp4Bytes(tagByte = 0x31) {
  // Minimal ISO BMFF header: 20-byte `ftyp` box (`isom` brand) + tag byte to distinguish clips.
  return new Uint8Array([
    0x00, 0x00, 0x00, 0x14, 0x66, 0x74, 0x79, 0x70,
    0x69, 0x73, 0x6f, 0x6d, 0x00, 0x00, 0x02, 0x00,
    0x69, 0x73, 0x6f, tagByte,
  ]);
}

function makeValidWavBytes(tagByte = 0x01) {
  // Minimal RIFF/WAVE header (16 bytes) + tag byte.
  return new Uint8Array([
    0x52, 0x49, 0x46, 0x46, 0x0c, 0x00, 0x00, 0x00,
    0x57, 0x41, 0x56, 0x45, 0x66, 0x6d, 0x74, tagByte,
  ]);
}

test("Slide Compare regression (blocking #1): remaps kept slide actionClick/actionHover by source index and imported slides by targetDeck index", async () => {
  const h = await openSlideWindow({
    tauriInvoke: async (cmd, args) => {
      if (cmd === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (cmd === "convert_document_format") {
        const req = JSON.parse(args.payload);
        if (req.fileName === "actions-merge.pptx") {
          return JSON.stringify({
            status: "OK", module: "SLIDE", format: "pptx",
            slides: [
              {
                title: "S0", bullets: [], elements: [
                  { id: "e0", kind: "shape", shapeType: "rect", x: 40, y: 40, w: 120, h: 60, text: "Go", actionClick: "slide:2", actionHover: "slide:1" },
                ],
              },
              {
                title: "S1-수정", bullets: ["바뀜"], elements: [
                  { id: "e1", kind: "shape", shapeType: "rect", x: 40, y: 40, w: 120, h: 60, text: "Target", actionClick: "slide:3", actionHover: "slide:9" },
                ],
              },
              {
                title: "S2-추가", bullets: [], elements: [
                  { id: "e2", kind: "shape", shapeType: "rect", x: 40, y: 40, w: 120, h: 60, text: "Back", actionClick: "slide:1", actionHover: "slide:2" },
                ],
              },
            ],
          });
        }
      }
      return null;
    },
  });
  const cmp = h.document.defaultView.__EASYOFFICE_SLIDE_COMPARE__;
  const c = canvas(h);

  // Seed 2 slides in current deck: S0 unchanged (with actionClick/actionHover), S1 will be modified.
  const s0 = c.currentSlide();
  const e0 = c.addElement({ id: "e0", kind: "shape", shapeType: "rect", x: 40, y: 40, w: 120, h: 60, text: "Go" });
  byId(h, "btn-add-slide").click();
  await flushAsyncTurns(4);
  e0.actionClick = "slide:2";
  e0.actionHover = "slide:1";
  s0.title = "S0";
  s0.lower = "";
  s0.notes = "";
  s0.layout = "titleAndContent";
  const s1 = c.currentSlide();
  s1.title = "S1-원본";
  s1.lower = "";
  s1.notes = "";
  s1.layout = "titleAndContent";

  assert.equal(runAct(h, "slide-compare"), true);
  const diff = await cmp.compareBytes("actions-merge.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.equal(diff.counts.unchanged, 1);
  assert.equal(diff.counts.modified, 1);
  assert.equal(diff.counts.added, 1);

  byId(h, "btn-slide-compare-merge").click();
  await flushAsyncTurns(4);

  const deck = h.document.defaultView.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
  assert.equal(deck.length, 3);
  assert.equal(deck[0].elements[0].actionClick, "slide:2", "kept slide actionClick preserved");
  assert.equal(deck[0].elements[0].actionHover, "slide:1", "kept slide actionHover preserved");
  assert.equal(deck[1].elements[0].actionClick, "slide:3", "imported modified slide actionClick points to added slide 3");
  assert.equal(deck[1].elements[0].actionHover, undefined, "out-of-range slide:9 removed on imported slide");
  assert.equal(deck[2].elements[0].actionClick, "slide:1", "added slide actionClick points to slide 1");
  assert.equal(deck[2].elements[0].actionHover, "slide:2", "added slide actionHover points to slide 2");

  // Pure helper: middle removal shifts kept links, deletes link to removed slide, and drops link to unselected added slide.
  const cur = [
    { uid: "u0", title: "A", lower: "", elements: [{ id: "k0", kind: "shape", actionClick: "slide:3", actionHover: "slide:2" }] },
    { uid: "u1", title: "B", lower: "", elements: [] },
    { uid: "u2", title: "C", lower: "", elements: [{ id: "k2", kind: "shape", actionClick: "slide:1", actionHover: "next" }] },
  ];
  const entries = [
    { kind: "unchanged", currentIndex: 0, targetIndex: 0, targetSlide: null },
    { kind: "removed", currentIndex: 1, targetIndex: -1, targetSlide: null },
    { kind: "unchanged", currentIndex: 2, targetIndex: 1, targetSlide: null },
    { kind: "added", currentIndex: -1, targetIndex: 2, targetSlide: { title: "Unselected", lower: "", elements: [] } },
    { kind: "added", currentIndex: -1, targetIndex: 3, targetSlide: { title: "Added", lower: "", elements: [{ id: "a3", kind: "shape", actionClick: "slide:3", actionHover: "slide:4" }] } },
  ];
  const merged = cmp.mergeSelectedEntries(cur, entries, new Set([1, 4]));
  assert.equal(merged.length, 3);
  assert.equal(merged[0].elements[0].actionClick, "slide:2", "slide:3 shifted to slide:2 after index 1 removed");
  assert.equal(merged[0].elements[0].actionHover, undefined, "link to removed slide:2 dropped");
  assert.equal(merged[1].elements[0].actionClick, "slide:1", "kept link to slide:1 unchanged");
  assert.equal(merged[1].elements[0].actionHover, "next", "non-numeric action preserved");
  assert.equal(merged[2].elements[0].actionClick, undefined, "imported link to unselected added targetIndex 2 dropped");
  assert.equal(merged[2].elements[0].actionHover, "slide:3", "imported self-link to targetIndex 3 remapped to new slide:3");
});

test("Slide Compare regression (blocking #2): compareBytes isolates clips/docImages/status bar, preserves existing media on cancel, and registers only selected assets on merge", async () => {
  const mp4A = makeValidMp4Bytes(0x41);
  const wavA = makeValidWavBytes(0x11);
  const mp4B = makeValidMp4Bytes(0x42);
  const wavB = makeValidWavBytes(0x22);
  let encB64 = null;

  const h = await openSlideWindow({
    tauriInvoke: async (cmd, args) => {
      if (cmd === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (cmd === "convert_document_format") {
        const req = JSON.parse(args.payload);
        if (req.fileName === "with-media.pptx") {
          return JSON.stringify({
            status: "OK", module: "SLIDE", format: "pptx",
            mediaDropped: 2,
            images: [
              { id: "img-1", mime: "image/png", dataBase64: VALID_PNG_A },
              { id: "img-2", mime: "image/png", dataBase64: VALID_PNG_B },
            ],
            media: [
              { id: "med-1", ext: "mp4", dataBase64: encB64(mp4B) },
              { id: "med-2", ext: "wav", dataBase64: encB64(wavB) },
            ],
            slides: [
              {
                title: "미디어 수정", bullets: [],
                transitionSound: { name: "종소리", mediaRef: "med-2" },
                elements: [{ id: "v1", kind: "image", x: 40, y: 40, w: 120, h: 90, imageRef: "img-1", mediaRef: "med-1", alt: "비디오" }],
              },
              {
                title: "미선택 추가 미디어", bullets: [],
                elements: [{ id: "v2", kind: "image", x: 40, y: 40, w: 120, h: 90, imageRef: "img-2", mediaRef: "med-1", alt: "추가비디오" }],
              },
            ],
          });
        }
      }
      return null;
    },
  });
  const win = h.document.defaultView;
  const utils = win.__EASYOFFICE_SHEET_UTILS__;
  const media = win.__EASYOFFICE_SLIDE_MEDIA__;
  const cmp = win.__EASYOFFICE_SLIDE_COMPARE__;
  const c = canvas(h);
  encB64 = (u8) => utils.bytesToBase64(u8);

  // Seed current deck with existing video clip, audio element clip, transition sound, and doc image.
  const origImgId = utils.registerDocImage(VALID_PNG_A, "png");
  const origVideoId = media.register(mp4A, "mp4");
  const origAudioId = media.register(makeValidWavBytes(0x33), "wav");
  const origSoundId = media.register(wavA, "wav");
  assert.ok(origImgId && origVideoId && origAudioId && origSoundId);
  const s0 = c.currentSlide();
  s0.title = "기존 미디어 슬라이드";
  s0.transitionSound = { name: "기존소리", mediaId: origSoundId };
  c.addElement({ kind: "image", x: 20, y: 20, w: 100, h: 80, imageId: origImgId, mime: "image/png", mediaId: origVideoId, alt: "기존" });
  c.addElement({ kind: "image", x: 140, y: 20, w: 96, h: 96, imageId: origImgId, mime: "image/png", mediaId: origAudioId, alt: "기존오디오" });
  const feedbackEl = byId(h, "status-command-feedback");
  feedbackEl.textContent = "이전 상태 유지";

  // Compare and then cancel: existing clips and status bar must remain completely intact!
  assert.equal(runAct(h, "slide-compare"), true);
  const diff = await cmp.compareBytes("with-media.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.ok(diff && diff.counts.modified === 1 && diff.counts.added === 1);
  assert.ok(media.clipOf(origVideoId), "existing video clip NOT destroyed by compareBytes");
  assert.ok(media.clipOf(origAudioId), "existing audio element clip NOT destroyed by compareBytes");
  assert.ok(media.clipOf(origSoundId), "existing transition sound clip NOT destroyed by compareBytes");
  assert.equal(feedbackEl.textContent, "이전 상태 유지", "compareBytes must not overwrite status bar with mediaDropped");
  assert.equal(utils.getDocImage("img2"), null, "compareBytes must not register target images into global docImages before merge");

  // Cancel dialog: still intact.
  byId(h, "slide-compare-dialog").querySelector("[data-dialog-close]").click();
  assert.ok(media.clipOf(origVideoId), "existing video clip intact after cancel");
  assert.ok(media.clipOf(origAudioId), "existing audio element clip intact after cancel");
  assert.ok(media.clipOf(origSoundId), "existing transition sound intact after cancel");

  // Re-open, compare again, uncheck slide 1 (index 1), and merge ONLY slide 0.
  assert.equal(runAct(h, "slide-compare"), true);
  await cmp.compareBytes("with-media.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  const cb1 = h.document.querySelector('#slide-compare-list input[data-slide-merge-idx="1"]');
  assert.ok(cb1, "added slide checkbox exists");
  cb1.checked = false;
  cb1.dispatchEvent({ type: "change", target: cb1 });

  byId(h, "btn-slide-compare-merge").click();
  await flushAsyncTurns(4);

  const deck = win.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
  assert.equal(deck.length, 1, "only modified slide 0 merged");
  assert.equal(deck[0].title, "미디어 수정");
  assert.ok(utils.getDocImage(deck[0].elements[0].imageId), "merged slide image registered in docImages");
  assert.ok(media.clipOf(deck[0].elements[0].mediaId), "merged slide video registered in global clips");
  assert.ok(media.clipOf(deck[0].transitionSound?.mediaId), "merged slide transition sound registered in global clips");
  // Existing clips remain alive so undo restores working media.
  assert.ok(media.clipOf(origVideoId), "original video clip still alive for undo");
  assert.ok(media.clipOf(origAudioId), "original audio element clip still alive for undo");
  assert.ok(media.clipOf(origSoundId), "original transition sound still alive for undo");
  // Unselected slide 1's PNG_B was NOT registered.
  let foundPngB = false;
  for (let i = 1; i <= 20; i += 1) {
    if (utils.getDocImage("img" + i)?.base64 === VALID_PNG_B) foundPngB = true;
  }
  assert.equal(foundPngB, false, "unselected slide image must not be registered into docImages");

  // Undo restores original slide with working media.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(c.currentSlide().title, "기존 미디어 슬라이드");
  assert.equal(c.currentSlide().transitionSound?.mediaId, origSoundId);
  assert.ok(media.clipOf(origSoundId));
});

test("Slide Compare regression (#3, #4, #5, #6): image content fingerprint, rich element attributes, src immutability/section/shows pruning, and invalid byteLength guard", async () => {
  let ipcCalls = 0;
  const h = await openSlideWindow({
    tauriInvoke: async (cmd, args) => {
      if (cmd === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (cmd === "convert_document_format") {
        ipcCalls += 1;
        const req = JSON.parse(args.payload);
        const png = req.fileName === "same-pic.pptx" ? VALID_PNG_A : VALID_PNG_B;
        return JSON.stringify({
          status: "OK", module: "SLIDE", format: "pptx",
          images: [{ id: "img-1", mime: "image/png", dataBase64: png }],
          slides: [
            {
              title: "그림 비교", bullets: [], layout: "titleSlide", transition: "none",
              background: { kind: "picture", imageRef: "img-1" },
              elements: [
                { id: "sh1", kind: "shape", shapeType: "rect", x: 40, y: 40, w: 120, h: 60, text: "채우기", fillExt: { kind: "picture", imageRef: "img-1" } },
                { id: "im1", kind: "image", x: 200, y: 40, w: 80, h: 80, imageRef: "img-1", alt: "사진" },
              ],
            },
          ],
        });
      }
      return null;
    },
  });
  const win = h.document.defaultView;
  const utils = win.__EASYOFFICE_SHEET_UTILS__;
  const cmp = win.__EASYOFFICE_SLIDE_COMPARE__;
  const c = canvas(h);

  // (#3) Identical picture bytes in background/fillExt/image must report unchanged (no false modified).
  const imgId = utils.registerDocImage(VALID_PNG_A, "png");
  const s0 = c.currentSlide();
  s0.title = "그림 비교";
  s0.lower = "";
  s0.notes = "";
  s0.layout = "titleSlide";
  s0.background = { kind: "picture", imageId: imgId, mime: "image/png" };
  c.addElement({ id: "sh1", kind: "shape", shapeType: "rect", x: 40, y: 40, w: 120, h: 60, text: "채우기", fillExt: { kind: "picture", imageId: imgId, mime: "image/png" } });
  c.addElement({ id: "im1", kind: "image", x: 200, y: 40, w: 80, h: 80, imageId: imgId, mime: "image/png", naturalWidthPx: 1, naturalHeightPx: 1, alt: "사진" });

  assert.equal(runAct(h, "slide-compare"), true);
  const sameDiff = await cmp.compareBytes("same-pic.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.equal(sameDiff.counts.unchanged, 1, `identical picture bytes across background/fillExt/image must be unchanged (got: ${sameDiff.entries[0]?.details})`);
  assert.equal(sameDiff.counts.modified, 0);

  const diffPic = await cmp.compareBytes("diff-pic.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.equal(diffPic.counts.modified, 1, "different picture bytes with same dimensions must be detected as modified");

  // (#4) Rich element/slide attributes detected by diffDecks.
  const base = {
    title: "T", lower: "", notes: "", layout: "titleAndContent", transition: "none",
    groups: [], anims: [],
    elements: [
      { id: "tb1", kind: "textbox", x: 20, y: 20, w: 200, h: 60, text: "글", fontSizePt: 18, bold: false, italic: false, align: "left" },
      { id: "im1", kind: "image", x: 20, y: 100, w: 100, h: 80, imageId: imgId, mime: "image/png", alt: "a" },
      { id: "t1", kind: "table", x: 140, y: 100, w: 200, h: 100, headerRow: true, rows: [["A", "B"], ["C", "D"]], merges: [] },
    ],
  };
  const expectMod = (label, mutate) => {
    const copy = structuredClone(base);
    mutate(copy);
    const d = cmp.diffDecks([base], [copy]);
    assert.equal(d.counts.modified, 1, `${label} change must be detected as modified`);
  };
  expectMod("fontSizePt", (s) => { s.elements[0].fontSizePt = 28; });
  expectMod("bold", (s) => { s.elements[0].bold = true; });
  expectMod("math", (s) => { s.elements[0].math = { omml: "<m:oMath>x+1</m:oMath>" }; });
  expectMod("wordArt", (s) => { s.elements[0].wordArt = { outline: { color: "2563EB", widthPt: 1.5 } }; });
  expectMod("crop", (s) => { s.elements[1].crop = { left: 10000, top: 0, right: 0, bottom: 0 }; });
  expectMod("table merges", (s) => { s.elements[2].merges = [{ row: 0, col: 0, rowSpan: 1, colSpan: 2 }]; });
  expectMod("groups", (s) => { s.groups = [{ id: "g1", members: ["tb1", "im1"] }]; });
  expectMod("anims", (s) => { s.anims = [{ target: "tb1", class: "entrance", effect: "fade", start: "onClick", durationMs: 500, delayMs: 0, direction: "bottom", option: 0 }]; });

  // (#5) Input src is not mutated, sole-slide removal with addition retains section marker, and shows prunes removed uids.
  const srcNoUid = [
    { title: "유일", lower: "", elements: [], section: { name: "도입" }, shows: [{ name: "전체", uids: ["stale"] }] },
  ];
  const replaceEntries = [
    { kind: "removed", currentIndex: 0, targetIndex: -1, targetSlide: null },
    { kind: "added", currentIndex: -1, targetIndex: 0, targetSlide: { title: "신규", lower: "", elements: [] } },
  ];
  const replaced = cmp.mergeSelectedEntries(srcNoUid, replaceEntries, new Set([0, 1]));
  assert.equal("uid" in srcNoUid[0], false, "mergeSelectedEntries must not mutate input src by assigning uid");
  assert.equal(replaced.length, 1);
  assert.equal(replaced[0].title, "신규");
  assert.equal(replaced[0].section?.name, "도입", "section marker preserved when sole existing slide is removed and added slide remains");

  const srcWithShows = [
    { uid: "u1", title: "1", lower: "", elements: [], shows: [{ name: "요약", uids: ["u1", "u2"] }, { name: "삭제대상", uids: ["u2"] }] },
    { uid: "u2", title: "2", lower: "", elements: [], shows: [{ name: "요약", uids: ["u1", "u2"] }, { name: "삭제대상", uids: ["u2"] }] },
  ];
  const pruneEntries = [
    { kind: "unchanged", currentIndex: 0, targetIndex: 0, targetSlide: null },
    { kind: "removed", currentIndex: 1, targetIndex: -1, targetSlide: null },
  ];
  const pruned = cmp.mergeSelectedEntries(srcWithShows, pruneEntries, new Set([1]));
  assert.equal(pruned.length, 1);
  assert.deepEqual(pruned[0].shows, [{ name: "요약", uids: ["u1"] }], "deleted uid u2 pruned from shows and empty show dropped");

  // (#6) Invalid byteLength inputs (NaN, negative, Infinity, forged non-buffer) fail closed without calling IPC.
  const callsBefore = ipcCalls;
  assert.equal(await cmp.compareBytes("nan.pptx", { byteLength: NaN }), null);
  assert.equal(await cmp.compareBytes("neg.pptx", { byteLength: -5 }), null);
  assert.equal(await cmp.compareBytes("inf.pptx", { byteLength: Infinity }), null);
  assert.equal(await cmp.compareBytes("forged.pptx", { byteLength: 16 }), null);
  assert.equal(ipcCalls, callsBefore, "invalid byteLength inputs must fail closed before IPC");
});

test("Slide Compare hardening: untrusted ID isolation, strict buffer conversion, JPEG/naturalWidth/bulletLevels/delimiter diffing, 10 MiB media budget, and merge edge cases", async () => {
  const VALID_JPG_1X1 = Buffer.from([
    0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08,
    0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00,
    0xff, 0xd9,
  ]).toString("base64");
  const bigMp4A = new Uint8Array(6 * 1024 * 1024);
  bigMp4A.set(makeValidMp4Bytes(0x51), 0);
  const bigMp4B = new Uint8Array(6 * 1024 * 1024);
  bigMp4B.set(makeValidMp4Bytes(0x52), 0);
  const bigMp4BBase64 = Buffer.from(bigMp4B).toString("base64");

  let ipcCalls = 0;
  let lastDecodedInputLen = 0;
  let origIds = { img: "", video: "", sound: "" };

  const h = await openSlideWindow({
    tauriInvoke: async (cmd, args) => {
      if (cmd === "get_workspace_bootstrap") {
        return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      }
      if (cmd === "convert_document_format") {
        ipcCalls += 1;
        const req = JSON.parse(args.payload);
        lastDecodedInputLen = Buffer.from(req.sourceBase64 || "", "base64").length;
        if (req.fileName === "hijack-ids.pptx") {
          return JSON.stringify({
            status: "OK", module: "SLIDE", format: "pptx",
            slides: [{
              title: "외부 파일", bullets: [],
              background: { kind: "picture", imageId: origIds.img, mime: "image/png" },
              transitionSound: { name: "탈취소리", mediaId: origIds.sound },
              elements: [
                { id: "im-hijack", kind: "image", x: 10, y: 10, w: 80, h: 60, imageId: origIds.img, mediaId: origIds.video, alt: "hijack" },
                { id: "tb-hijack", kind: "textbox", x: 10, y: 80, w: 120, h: 40, text: "x", math: { omml: "<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>", imageId: origIds.img } },
              ],
            }],
          });
        }
        if (req.fileName === "same-jpeg.pptx") {
          return JSON.stringify({
            status: "OK", module: "SLIDE", format: "pptx",
            images: [{ id: "img-1", mime: "image/jpeg", dataBase64: VALID_JPG_1X1 }],
            slides: [{
              title: "JPEG 비교", bullets: [], layout: "titleSlide", transition: "none",
              background: { kind: "picture", imageRef: "img-1" },
              elements: [{ id: "im1", kind: "image", x: 20, y: 20, w: 100, h: 80, imageRef: "img-1", alt: "jpeg" }],
            }],
          });
        }
        if (req.fileName === "over-10mb-media.pptx") {
          return JSON.stringify({
            status: "OK", module: "SLIDE", format: "pptx",
            images: [{ id: "img-1", mime: "image/png", dataBase64: VALID_PNG_A }],
            media: [{ id: "med-big", ext: "mp4", dataBase64: bigMp4BBase64 }],
            slides: [
              { title: "JPEG 비교", bullets: [], layout: "titleSlide", transition: "none", elements: [] },
              {
                title: "초과 비디오 슬라이드", bullets: [],
                elements: [{
                  id: "v-big", kind: "image", x: 40, y: 40, w: 200, h: 120,
                  imageRef: "img-1", mediaRef: "med-big", mediaOpts: { loop: true, autoPlay: true }, alt: "대용량",
                }],
              },
            ],
          });
        }
        return JSON.stringify({ status: "OK", module: "SLIDE", format: "pptx", slides: [{ title: "OK", bullets: [], elements: [] }] });
      }
      return null;
    },
  });

  const win = h.document.defaultView;
  const utils = win.__EASYOFFICE_SHEET_UTILS__;
  const media = win.__EASYOFFICE_SLIDE_MEDIA__;
  const cmp = win.__EASYOFFICE_SLIDE_COMPARE__;
  const c = canvas(h);

  // 1) Untrusted decode payloads cannot bind to current deck's internal docImages or slide-media IDs.
  origIds.img = utils.registerDocImage(VALID_PNG_A, "png");
  origIds.video = media.register(makeValidMp4Bytes(0x61), "mp4");
  origIds.sound = media.register(makeValidWavBytes(0x62), "wav");
  assert.equal(runAct(h, "slide-compare"), true);
  const hijackDiff = await cmp.compareBytes("hijack-ids.pptx", new Uint8Array([0x50, 0x4b, 0x03, 0x04]));
  assert.ok(hijackDiff, "hijack comparison decoded");
  const targetSlide = hijackDiff.entries[0]?.targetSlide;
  assert.equal(targetSlide.background, null, "untrusted raw imageId on background must be stripped");
  assert.equal(targetSlide.transitionSound, undefined, "untrusted raw mediaId on transitionSound must be stripped");
  assert.equal(targetSlide.elements.find((e) => e.id === "im-hijack"), undefined, "untrusted image element with raw imageId must be dropped");
  const mathEl = targetSlide.elements.find((e) => e.id === "tb-hijack");
  assert.equal(mathEl?.math?.imageId, undefined, "untrusted raw math.imageId must be stripped");

  // 2) Strict container validation: reject strings and plain { length } objects before IPC; accept DataView & Uint16Array faithfully.
  const callsBeforeBad = ipcCalls;
  assert.equal(await cmp.compareBytes("str.pptx", "hello"), null, "string input must fail closed");
  assert.equal(await cmp.compareBytes("obj.pptx", { length: 16 }), null, "plain { length } object must fail closed");
  assert.equal(ipcCalls, callsBeforeBad, "string and plain { length } must not invoke IPC");

  const payload4 = new Uint8Array([0x50, 0x4b, 0x03, 0x04]);
  const dvRes = await cmp.compareBytes("dv.pptx", new DataView(payload4.buffer));
  assert.ok(dvRes, "DataView input must succeed");
  assert.equal(lastDecodedInputLen, 4, "DataView byte length preserved");
  const u16Res = await cmp.compareBytes("u16.pptx", new Uint16Array(payload4.buffer));
  assert.ok(u16Res, "Uint16Array input must succeed without truncation");
  assert.equal(lastDecodedInputLen, 4, "Uint16Array underlying 4 bytes preserved");

  // 3) Identical JPEG registered with format "jpeg" AND image whose naturalWidthPx defaulted to box size (100x80 vs 1x1) must be unchanged.
  const jpegId = utils.registerDocImage(VALID_JPG_1X1, "jpeg");
  const s0 = c.currentSlide();
  s0.title = "JPEG 비교";
  s0.lower = "";
  s0.notes = "";
  s0.layout = "titleSlide";
  s0.background = { kind: "picture", imageId: jpegId, mime: "image/jpeg" };
  c.addElement({ id: "im1", kind: "image", x: 20, y: 20, w: 100, h: 80, imageId: jpegId, mime: "image/jpeg", alt: "jpeg" });
  const sameJpegDiff = await cmp.compareBytes("same-jpeg.pptx", payload4);
  assert.equal(sameJpegDiff.counts.unchanged, 1, `identical JPEG with format=jpeg & fallback naturalWidthPx must be unchanged (got: ${sameJpegDiff.entries[0]?.details})`);

  // bulletLevels [0, 0] vs undefined must be unchanged; element delimiter collision ("a:b"/"c" vs "a"/"b:c") must be modified.
  const blDiff = cmp.diffDecks(
    [{ title: "B", lower: "x\ny", bulletLevels: [0, 0], elements: [] }],
    [{ title: "B", lower: "x\ny", elements: [] }],
  );
  assert.equal(blDiff.counts.unchanged, 1, "all-zero bulletLevels equals absent bulletLevels");
  const delimDiff = cmp.diffDecks(
    [{ title: "D", lower: "", elements: [{ kind: "textbox", name: "a:b", text: "c", x: 0, y: 0, w: 100, h: 40 }] }],
    [{ title: "D", lower: "", elements: [{ kind: "textbox", name: "a", text: "b:c", x: 0, y: 0, w: 100, h: 40 }] }],
  );
  assert.equal(delimDiff.counts.modified, 1, "colon inside name/text must not collide in elementFingerprint");

  // 4) 10 MiB mixed-merge media budget: existing 6 MiB video + imported 6 MiB video drops imported mediaId/mediaKind/mediaOpts & reports warning.
  const bigOrigId = media.register(bigMp4A, "mp4");
  assert.ok(bigOrigId);
  s0.elements[0].mediaId = bigOrigId;
  s0.elements[0].mediaKind = "video";
  const overDiff = await cmp.compareBytes("over-10mb-media.pptx", payload4);
  assert.equal(overDiff.counts.added, 1);
  // Uncheck modified slide 0 so existing 6 MiB video stays in merged deck, keep added slide 1 (6 MiB).
  const cb0 = h.document.querySelector('#slide-compare-list input[data-slide-merge-idx="0"]');
  if (cb0) { cb0.checked = false; cb0.dispatchEvent({ type: "change", target: cb0 }); }
  byId(h, "btn-slide-compare-merge").click();
  await flushAsyncTurns(4);
  const mergedDeck = win.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
  assert.equal(mergedDeck.length, 2);
  assert.equal(mergedDeck[0].elements[0].mediaId, bigOrigId, "existing 6 MiB video preserved");
  assert.ok(media.clipOf(bigOrigId), "existing 6 MiB clip stays registered");
  const addedEl = mergedDeck[1].elements[0];
  assert.equal(addedEl.mediaId, undefined, "over-budget imported mediaId dropped");
  assert.equal(addedEl.mediaKind, undefined, "over-budget imported mediaKind dropped");
  assert.equal(addedEl.mediaOpts, undefined, "over-budget imported mediaOpts cleaned up");
  assert.match(byId(h, "status-command-feedback").textContent, /미디어.*1개/, "status bar reports excluded over-budget media count");
  // Undo restores original 1-slide deck with working 6 MiB video.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(win.__EASYOFFICE_OFFICE_PRINT__.slideDeckState.length, 1);
  assert.ok(media.clipOf(bigOrigId));

  // 5) applyMergeWithStats edge cases: duplicate removed indices, UID collision on modified slide, non-canonical slide:N action.
  const edgeCur = [
    { title: "S0", lower: "", elements: [{ id: "e0", kind: "shape", actionClick: "slide: 2", actionHover: "slide:+2" }] },
    { uid: "u-keep", title: "S1", lower: "", elements: [] },
    { uid: "u-del", title: "S2", lower: "", elements: [] },
  ];
  const edgeEntries = [
    { kind: "modified", currentIndex: 0, targetIndex: 0, targetSlide: { uid: "u-keep", title: "S0-mod", lower: "", elements: [] } },
    { kind: "removed", currentIndex: 2, targetIndex: -1, targetSlide: null },
    { kind: "removed", currentIndex: 2, targetIndex: -1, targetSlide: null },
  ];
  const edgeMerged = cmp.mergeSelectedEntries(edgeCur, edgeEntries, new Set([0, 1, 2]));
  assert.equal(edgeMerged.length, 2, "duplicate removed entry must not splice twice");
  assert.notEqual(edgeMerged[0].uid, edgeMerged[1].uid, "modified slide without prevUid must not collide with existing uid");
  const nonCanonMerged = cmp.mergeSelectedEntries(edgeCur, [], new Set());
  assert.equal(nonCanonMerged[0].elements[0].actionClick, undefined, "non-canonical 'slide: 2' dropped");
  assert.equal(nonCanonMerged[0].elements[0].actionHover, undefined, "non-canonical 'slide:+2' dropped");
});
