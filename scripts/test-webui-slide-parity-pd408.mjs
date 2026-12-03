import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

// PD-408: the equation, WordArt (warp geometry and effects), animation motion paths and triggers, the outline view, the
// rehearsal and the handout and notes pages of the slide editor.

const UI = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));

function load(...parts) {
  const env = {};
  for (const part of parts) loadUiModule(UI(part), env);
  return env;
}

const FRACTION = "<m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath>";

test("the text warp table has the 40 presets of the specification and every one gives finite baselines for any box", () => {
  const env = load("slide-textwarp-data.js", "slide-textwarp.js");
  const warp = env.__EASYOFFICE_SLIDE_TEXTWARP__;
  assert.equal(warp.names().length, 40);
  for (const name of warp.names()) {
    for (const [w, h] of [[400, 200], [30, 500], [900, 20]]) {
      const lines = warp.baselines(name, w, h, {}, 3, 24);
      assert.equal(lines?.length, 3, name);
      const numbers = lines.join(" ").match(/-?\d+(?:\.\d+)?/g).map(Number);
      assert.ok(numbers.every((n) => Number.isFinite(n) && Math.abs(n) < 1e5), `${name} ${w}x${h}`);
    }
  }
});

test("the guide formulas are the specification's: pin, the ratio and angle operators, and an arch is a half ellipse", () => {
  const env = load("slide-textwarp-data.js", "slide-textwarp.js");
  const warp = env.__EASYOFFICE_SLIDE_TEXTWARP__;
  const e = { a: 10, b: 4, c: 3 };
  assert.equal(warp.formula("*/ a b c", e), (10 * 4) / 3);
  assert.equal(warp.formula("+- a b c", e), 11);
  assert.equal(warp.formula("+/ a b c", e), 14 / 3);
  assert.equal(warp.formula("?: 0 a b", e), 4);
  assert.equal(warp.formula("?: 1 a b", e), 10);
  assert.equal(warp.formula("pin 0 a 5", e), 5);
  assert.equal(warp.formula("pin 12 a 20", e), 12);
  assert.ok(Math.abs(warp.formula("sin 100 5400000", e) - 100) < 1e-9, "a quarter turn is 5400000");
  assert.ok(Math.abs(warp.formula("cos 100 10800000", e) + 100) < 1e-9);
  assert.equal(warp.formula("*/ a b 0", e), 0, "a division by zero is 0");
  const ev = warp.evaluate("textArchUp", 400, 200);
  const path = warp.flatten(ev.spec.paths[0], ev.env);
  assert.equal(path.d, "M0 100A200 100 0 0 1 400 100");
  assert.equal(path.pts[0][0], 0);
  assert.ok(Math.abs(path.pts.at(-1)[0] - 400) < 1e-6 && Math.abs(path.pts.at(-1)[1] - 100) < 1e-6);
  assert.ok(Math.min(...path.pts.map((p) => p[1])) < 1.5, "the arch rises to the top of the box");
});

test("a preset that is unknown, a box outside the bounds and an adjust value past the bound give no warp", () => {
  const env = load("slide-textwarp-data.js", "slide-textwarp.js");
  const warp = env.__EASYOFFICE_SLIDE_TEXTWARP__;
  assert.equal(warp.evaluate("textEvil", 100, 100), null);
  assert.equal(warp.evaluate("textArchUp", 0, 100), null);
  assert.equal(warp.evaluate("textArchUp", 1e9, 100), null);
  assert.equal(warp.evaluate("__proto__", 100, 100), null);
  const plain = warp.evaluate("textWave1", 400, 200).env.adj1;
  const hostile = warp.evaluate("textWave1", 400, 200, { adj1: 1e12 }).env.adj1;
  assert.equal(hostile, plain, "an adjust value past the bound is ignored");
});

test("WordArt keeps what is within its bounds: known presets, adjust values, limits of the outline, shadow, reflection and glow", () => {
  const env = load("slide-fx.js", "slide-textwarp-data.js", "slide-textwarp.js", "slide-wordart.js");
  const art = env.__EASYOFFICE_SLIDE_WORDART__;
  assert.equal(art.normalize(null), null);
  assert.equal(art.normalize({ warp: { preset: "textEvil" } }), null);
  assert.equal(art.normalize({ warp: { preset: "textPlain" } }), null, "no warp is no WordArt");
  const out = art.normalize({
    warp: { preset: "textArchUp", adj: { adj: 10800000, adj2: 9e12, other: 5 } }, outline: { color: "#c00000", widthPt: 99 },
    shadow: { color: "000000", alphaPct: 400, blurPt: 1e6 }, reflection: { alphaPct: 50, sizePct: 55, distPt: -4 }, glow: { color: "FFC000", radiusPt: 1e6 },
  });
  assert.deepEqual(out.warp, { preset: "textArchUp", adj: { adj: 10800000 } });
  assert.equal(out.outline.color, "C00000");
  assert.equal(out.outline.widthPt, 24);
  assert.equal(out.shadow.alphaPct, 100);
  assert.equal(out.shadow.blurPt, 100);
  assert.equal(out.reflection.distPt, 0);
  assert.equal(out.glow.radiusPt, 150);
  assert.equal(art.STYLES.length, 15);
  assert.equal(Object.keys(art.WARP_LABELS).length, 40);
});

test("a WordArt text effect goes through the element normalizer, and an equation only on a text box", () => {
  const env = load("slide-fx.js", "slide-textwarp-data.js", "slide-textwarp.js", "slide-wordart.js", "doc-math-convert.js", "slide-math.js");
  const fx = env.__EASYOFFICE_SLIDE_FX__;
  const raw = { wordArt: { outline: { color: "112233", widthPt: 2 } }, math: { omml: FRACTION, imageId: "img-9" } };
  assert.equal(fx.normalize(raw, "textbox").wordArt.outline.color, "112233");
  assert.equal(fx.normalize(raw, "textbox").math.omml, FRACTION);
  assert.equal(fx.normalize(raw, "textbox").math.imageId, "img-9");
  assert.equal(fx.normalize(raw, "shape").math, undefined);
  assert.equal(fx.normalize(raw, "image").wordArt, undefined);
  for (const bad of ["<x:evil/>", "", `<m:oMath>${"<m:e>".repeat(40)}${"</m:e>".repeat(40)}</m:oMath>`, FRACTION.repeat(2000)]) {
    assert.equal(fx.normalize({ math: { omml: bad } }, "textbox").math, undefined, bad.slice(0, 30));
  }
});

test("a motion path is kept in the canonical text the engine keeps, and a hostile one is not kept", () => {
  const env = load("slide-fx.js", "slide-ext.js");
  const ext = env.__EASYOFFICE_SLIDE_EXT__;
  assert.equal(ext.canonicalPath("M 0 0 L 0.25 -0.5 E"), "M 0 0 L 0.25 -0.5 E");
  assert.equal(ext.canonicalPath("M 0 0 C 0.1 0.1 0.2 0.2 0.3 0.3 Z"), "M 0 0 C 0.1 0.1 0.2 0.2 0.3 0.3 Z E");
  for (const bad of ["", "L 0 0 E", "M 0 E", "M 0 0 X 1 1 E", "M 0 0 L NaN 0 E", "M 0 0 L 99 0 E", "M 0 0 E M 1 1", "m 0 0 E", "M 0 0 L 1e5 0 E", "M 0 0 L 0x10 0 E"]) assert.equal(ext.canonicalPath(bad), null, bad);
  assert.equal(ext.canonicalPath(`M 0 0 ${"L 0.1 0.1 ".repeat(300)}E`), null);
  // The bound is 256 commands, the closing `E` not counted: the same as the engine's, with or without the `E`.
  for (const end of ["", "E"]) {
    const ok = ext.canonicalPath(`M 0 0 ${"L 0.1 0.1 ".repeat(255)}${end}`);
    assert.ok(ok?.endsWith(" E"), "256 commands");
    assert.equal(ext.canonicalPath(ok), ok, "the canonical text reads back as itself");
    assert.equal(ext.canonicalPath(`M 0 0 ${"L 0.1 0.1 ".repeat(256)}${end}`), null, "257 commands");
  }
  assert.equal(ext.canonicalPath("M 0 0 L 0.1 0.1 ".padEnd(9000, " ")), null);
  const anim = (extra) => ({ target: "a", class: "path", effect: "motionPath", ...extra });
  const out = ext.normalize({ anims: [anim({ path: "M 0 0 L 0.5 0 E" }), anim({}), anim({ path: "M 0 0 L 9e9 0 E" }), { target: "a", class: "entrance", effect: "fade", path: "M 0 0 E", trigger: "b" }] }, new Set(["a", "b"]));
  assert.equal(out.anims.length, 2, "a path effect without a good path is dropped");
  assert.equal(out.anims[0].path, "M 0 0 L 0.5 0 E");
  assert.equal(out.anims[1].path, undefined, "an effect that is not a path has none");
  assert.equal(out.anims[1].trigger, "b");
  const gone = ext.normalize({ anims: [{ target: "a", class: "entrance", effect: "fade", trigger: "nobody" }] }, new Set(["a"]));
  assert.equal(gone.anims, undefined, "an effect whose trigger shape is gone goes with it");
});

test("the menu paths are valid and sample to points, a curve into sixteen steps", () => {
  const env = load("slide-fx.js", "slide-ext.js", "slide-anim-path.js");
  const paths = env.__EASYOFFICE_SLIDE_ANIM_PATH__;
  for (const [name, path] of Object.entries(paths.PRESETS)) {
    assert.equal(env.__EASYOFFICE_SLIDE_EXT__.canonicalPath(path), env.__EASYOFFICE_SLIDE_EXT__.canonicalPath(path), name);
    assert.ok(env.__EASYOFFICE_SLIDE_EXT__.canonicalPath(path), name);
  }
  assert.deepEqual(paths.sample(paths.PRESETS.down), [[0, 0], [0, 0.25]]);
  assert.equal(paths.sample(paths.PRESETS.circle).length, 1 + 4 * 16 + 1);
  const end = paths.sample(paths.PRESETS.circle).at(-1);
  assert.ok(Math.abs(end[0]) < 1e-3 && Math.abs(end[1]) < 1e-3, "the circle comes back to where it began");
  assert.deepEqual(paths.sample("garbage"), []);
});

test("rehearsal times become the wait of the slides, bounded to the show timer's range", () => {
  const env = load("slide-rehearse.js");
  const m = env.__EASYOFFICE_SLIDE_REHEARSE_MATH__;
  assert.equal(m.clock(0), "0:00:00");
  assert.equal(m.clock(83_000), "0:01:23");
  assert.equal(m.clock(3_725_900), "1:02:05");
  assert.equal(m.waitOf(4999.6), 5000);
  assert.equal(m.waitOf(0), 100, "a slide shown for no time still waits what the show's timer takes");
  assert.equal(m.waitOf(9e12), 86_400_000);
});

test("handout pages: slides per page, outline, a column of lines with three, the notes of the page, and the paper", () => {
  const env = load("slide-handout.js");
  const h = env.__EASYOFFICE_SLIDE_HANDOUT__;
  assert.deepEqual(h.LAYOUTS.map((l) => l.id), ["slides", "notes", "outline", "handout1", "handout2", "handout3", "handout4", "handout6", "handout9"]);
  assert.equal(h.layout(), "slides");
  assert.equal(h.setLayout("handout7"), false);
  assert.equal(h.layout(), "slides");
  assert.equal(h.setLayout("outline"), true);
  assert.equal(h.layout(), "outline");
  assert.equal(h.setLayout("slides"), true);
  assert.deepEqual(h.chunk([1, 2, 3, 4, 5], 2), [[1, 2], [3, 4], [5]]);
  assert.deepEqual(h.chunk([], 4), []);
  assert.ok(Math.abs(h.fit(100, 100, 16 / 9) - 100) < 1e-9, "a wide slide fills the width");
  assert.ok(Math.abs(h.fit(100, 20, 16 / 9) - (20 * 16) / 9) < 1e-9, "and is held by the height");
  assert.deepEqual(h.PAGE_MM, { width: 210, height: 297 });
  const outlineFromLower = h.slideOutlineLines({ title: "분기 실적", lower: "매출\n세부 항목", bulletLevels: [0, 2] });
  assert.equal(outlineFromLower.title, "분기 실적");
  assert.deepEqual(outlineFromLower.bullets, [{ text: "매출", level: 0 }, { text: "세부 항목", level: 2 }]);
  const outlineFromBody = h.slideOutlineLines({ title: "호환", body: "항목 1\n항목 2", bulletLevels: [0, 1] });
  assert.deepEqual(outlineFromBody.bullets, [{ text: "항목 1", level: 0 }, { text: "항목 2", level: 1 }]);
  const emptyLower = h.slideOutlineLines({ title: "빈 본문", lower: "", body: "무시됨" });
  assert.deepEqual(emptyLower.bullets, [], "explicit empty slide.lower takes precedence over legacy body");
});

test("the WebUI document builds handout, notes, and outline pages with optional handout headers and footers", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-handout-pd408" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  const handout = h.host.__EASYOFFICE_SLIDE_HANDOUT__;
  const stages = [];
  const make = (document, name) => {
    const el = document.createElement("div");
    el.className = name;
    return el;
  };
  const items = Array.from({ length: 7 }, (_, i) => [{ title: "제목 " + (i + 1), lower: "항목 A\n하위 B", bulletLevels: [0, 1], notes: "메모 " + i }, i]);
  const base = { document: h.document, pageClass: "eo-print-page", paperClass: "eo-paper-0", items, ratio: 16 / 9, stageOf: (_s, i) => { stages.push(i); return make(h.document, "slide-stage"); } };
  handout.setHandoutHeaderFooter({ date: { kind: "fixed", text: "2026-12-03" }, header: "분기 보고서", footer: "대외비", pageNumber: true });
  handout.setLayout("handout6");
  let pages = handout.buildPages(base);
  assert.equal(pages.length, 2, "7 slides, 6 to a page");
  assert.equal(pages[0].querySelectorAll(".slide-stage").length, 6);
  assert.equal(pages[1].querySelectorAll(".slide-stage").length, 1);
  assert.equal(pages[0].querySelector(".eo-print-handout-header").textContent, "분기 보고서");
  assert.equal(pages[0].querySelector(".eo-print-handout-date").textContent, "2026-12-03");
  assert.equal(pages[0].querySelector(".eo-print-handout-footer").textContent, "대외비");
  assert.equal(pages[0].querySelector(".eo-print-handout-page").textContent, "1");
  assert.equal(pages[1].querySelector(".eo-print-handout-page").textContent, "2");
  handout.setLayout("handout3");
  pages = handout.buildPages(base);
  assert.equal(pages.length, 3);
  assert.equal(pages[0].querySelectorAll(".eo-print-handout-lines").length, 3, "a ruled column beside each of the 3 slides");
  handout.setLayout("notes");
  pages = handout.buildPages(base);
  assert.equal(pages.length, 7, "one page for each slide");
  assert.equal(pages[3].querySelector(".eo-print-handout-notes").textContent, "메모 3");
  assert.equal(pages[3].querySelector(".eo-print-handout-page").textContent, "4");
  handout.setLayout("outline");
  pages = handout.buildPages(base);
  assert.ok(pages.length >= 1, "outline emits at least one page");
  assert.equal(pages.reduce((sum, p) => sum + p.querySelectorAll(".eo-print-outline-slide").length, 0), 7);
  assert.equal(pages[0].querySelector(".eo-print-outline-title").textContent, "1제목 1");
  assert.equal(pages[0].querySelectorAll('.eo-print-outline-item[data-level="1"]').length >= 1, true);
  assert.equal(pages[0].querySelector(".eo-print-handout-header").textContent, "분기 보고서");

  // Long slide with 45 bullets splits across multiple outline pages without dropping bullets.
  const longLines = Array.from({ length: 45 }, (_, i) => `긴 항목 ${i + 1}`);
  const longPages = handout.buildPages({
    ...base,
    handoutFooter: { header: "긴 개요", pageNumber: true },
    items: [[{ title: "긴 슬라이드", lower: longLines.join("\n"), bulletLevels: longLines.map(() => 0) }, 0]],
  });
  assert.ok(longPages.length >= 2, `45 bullets must split across >= 2 outline pages, got ${longPages.length}`);
  const allRenderedBullets = longPages.flatMap((p) => [...p.querySelectorAll(".eo-print-outline-item")].map((li) => li.textContent));
  assert.deepEqual(allRenderedBullets, longLines, "every bullet survives pagination");
  assert.match(longPages[1].querySelector(".eo-print-outline-title").textContent, /\(계속\)$/);

  // Explicit `handoutFooter: null` overrides module-level handoutHf.
  const cleanPages = handout.buildPages({ ...base, handoutFooter: null, items: [items[0]] });
  assert.equal(cleanPages[0].querySelector(".eo-print-handout-header"), null);

  // `#slide-footer-dialog` keyboard tab nav (ArrowRight/ArrowLeft/Home/End), primary button toggle,
  // undo/redo, deck serialization, and deck-switch isolation.
  h.host.__EASYOFFICE_SLIDE_RUN_ACT__("header-footer");
  const slideTab = h.document.getElementById("slide-footer-tab-slide");
  const handoutTab = h.document.getElementById("slide-footer-tab-handout");
  const okBtn = h.document.getElementById("btn-slide-footer-ok");
  const allBtn = h.document.getElementById("btn-slide-footer-all");
  assert.equal(slideTab.tabIndex, 0);
  assert.equal(handoutTab.tabIndex, -1);
  assert.equal(okBtn.hidden, false);
  assert.equal(allBtn.classList.contains("dialog-btn-primary"), false);
  const press = (el, key) => el.dispatchEvent({ type: "keydown", key, target: el, preventDefault() {} });
  press(slideTab, "ArrowRight");
  assert.equal(handoutTab.getAttribute("aria-selected"), "true");
  assert.equal(handoutTab.tabIndex, 0);
  assert.equal(slideTab.tabIndex, -1);
  assert.equal(okBtn.hidden, true);
  assert.equal(allBtn.classList.contains("dialog-btn-primary"), true);
  press(handoutTab, "Home");
  assert.equal(slideTab.getAttribute("aria-selected"), "true");
  press(slideTab, "End");
  assert.equal(handoutTab.getAttribute("aria-selected"), "true");
  h.document.getElementById("slide-hf-date").checked = true;
  h.document.getElementById("slide-hf-date-kind").value = "fixed";
  h.document.getElementById("slide-hf-date-text").value = "2026-12-03";
  h.document.getElementById("slide-hf-header-on").checked = true;
  h.document.getElementById("slide-hf-header").value = "이사회 자료";
  h.document.getElementById("slide-hf-footer-on").checked = true;
  h.document.getElementById("slide-hf-footer").value = "내부용";
  h.document.getElementById("slide-hf-number").checked = true;
  allBtn.click();
  assert.equal(handout.handoutHeaderFooter().header, "이사회 자료");
  assert.equal(handout.handoutHeaderFooter().footer, "내부용");
  assert.equal(handout.handoutHeaderFooter().pageNumber, true);
  assert.deepEqual(handout.handoutHeaderFooter().date, { kind: "fixed", text: "2026-12-03" });

  // Deck serialization & rehydration round-trip `handoutFooter`.
  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const wire = codec.serializeDeckPayload([canvas.currentSlide()], h.document, null);
  assert.deepEqual(wire.handoutFooter, {
    date: { kind: "fixed", text: "2026-12-03" },
    header: "이사회 자료",
    footer: "내부용",
    pageNumber: true,
  });
  const rehydrated = codec.hydrateDecodedDeck(JSON.parse(JSON.stringify(wire)), () => ({}));
  assert.deepEqual(rehydrated[0].handoutFooter, wire.handoutFooter);
  const emptyDeck = codec.hydrateDecodedDeck({ aspect: "16:9", slides: [{ title: "새 덱", bullets: [], notes: "" }] }, () => ({}));
  assert.equal(emptyDeck[0].handoutFooter, undefined);

  // Undo reverts handout header/footer and Redo restores it.
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(handout.handoutHeaderFooter().header, "", "undo clears handout header");
  assert.equal(canvas.currentSlide().handoutFooter, undefined);
  h.document.querySelector('[data-studio-menu-cmd="studio-redo"]').click();
  await flushAsyncTurns(4);
  assert.equal(handout.handoutHeaderFooter().header, "이사회 자료", "redo restores handout header");

  handout.setHandoutHeaderFooter(null);
  handout.setLayout("slides");
});
