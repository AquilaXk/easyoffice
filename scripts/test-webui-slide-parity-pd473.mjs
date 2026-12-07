import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";

// PD-473: extended p14:* 3D slide transitions and per-glyph envelope deformation in WordArt text warp.

const UI = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));

function load(...parts) {
  const env = {};
  for (const part of parts) loadUiModule(UI(part), env);
  return env;
}

const P14_TRANSITIONS = ["cube", "rotate", "flip", "gallery", "doors", "window", "vortex", "ripple", "honeycomb", "flash"];
const FOLLOW_PATH_PRESETS = new Set(["textArchUp", "textArchDown", "textCircle", "textButton"]);

test("envelopeGlyphs deforms glyphs to match top and bottom boundaries across all envelope presets and stays finite", () => {
  const env = load("slide-textwarp-data.js", "slide-textwarp.js");
  const warp = env.__EASYOFFICE_SLIDE_TEXTWARP__;
  assert.equal(warp.names().length, 40);

  for (const name of warp.names()) {
    const g = warp.envelopeGlyphs(name, 480, 180, {}, "ABCDEFGH\n가나다라", 32);
    if (FOLLOW_PATH_PRESETS.has(name)) {
      assert.equal(g, null, `${name} is a follow-path preset`);
      continue;
    }
    assert.ok(Array.isArray(g) && g.length === 12, `${name} should emit 12 glyphs, got ${g?.length}`);
    for (const item of g) {
      for (const k of ["a", "b", "c", "d", "e", "f", "height"]) {
        assert.ok(Number.isFinite(item[k]), `${name} ${k}=${item[k]}`);
      }
      assert.ok(Math.hypot(item.a, item.b) >= 0.11 && Math.hypot(item.a, item.b) <= 6.01, `${name} x-scale`);
      assert.ok(Math.hypot(item.c, item.d) >= 0.11 && Math.hypot(item.c, item.d) <= 6.01, `${name} y-scale`);
      const det = item.a * item.d - item.b * item.c;
      assert.ok(Math.abs(det) >= 0.01, `${name} non-singular matrix (det=${det})`);
    }
    for (const adjVal of [0, 50000, 100000]) {
      const edge = warp.envelopeGlyphs(name, 300, 120, { adj: adjVal, adj1: adjVal, adj2: adjVal }, "ABCDE", 24);
      for (const item of edge) {
        const det = item.a * item.d - item.b * item.c;
        assert.ok(Math.abs(det) >= 0.01, `${name} adj=${adjVal} non-singular (det=${det})`);
      }
    }
  }

  // Geometric verification of true glyph outline deformation:
  const fadeR = warp.envelopeGlyphs("textFadeRight", 400, 160, {}, "ABCDEFG", 32);
  assert.ok(fadeR[0].height > fadeR.at(-1).height + 20, `textFadeRight shrinks right: ${fadeR[0].height} vs ${fadeR.at(-1).height}`);
  assert.ok(fadeR[0].d > fadeR.at(-1).d, "vertical scale decreases left-to-right");

  const fadeL = warp.envelopeGlyphs("textFadeLeft", 400, 160, {}, "ABCDEFG", 32);
  assert.ok(fadeL.at(-1).height > fadeL[0].height + 20, `textFadeLeft grows right: ${fadeL[0].height} vs ${fadeL.at(-1).height}`);

  const inflate = warp.envelopeGlyphs("textInflate", 400, 160, {}, "ABCDEFG", 32);
  assert.ok(inflate[3].height > inflate[0].height + 15 && inflate[3].height > inflate.at(-1).height + 15, "textInflate bulges in middle");

  const deflate = warp.envelopeGlyphs("textDeflate", 400, 160, {}, "ABCDEFG", 32);
  assert.ok(deflate[3].height < deflate[0].height - 15 && deflate[3].height < deflate.at(-1).height - 15, "textDeflate pinches in middle");

  const tri = warp.envelopeGlyphs("textTriangle", 400, 160, {}, "ABCDEFG", 32);
  assert.ok(tri[3].topY < tri[0].topY - 20 && tri[3].height > tri[0].height + 20, "textTriangle peaks in middle");

  // Hostile/extreme bounds: >512 chars capped, tiny box finite, huge adj ignored.
  const huge = warp.envelopeGlyphs("textInflate", 400, 160, { adj: 1e12 }, "A".repeat(700), 24);
  assert.equal(huge.length, 512);
  const tiny = warp.envelopeGlyphs("textTriangle", 1, 1, {}, "ABC", 24);
  assert.ok(tiny.every((x) => Number.isFinite(x.a) && Number.isFinite(x.d)));
  assert.deepEqual(warp.envelopeGlyphs("textInflate", 400, 160, {}, "   ", 24), []);
});

test("build() emits envelope glyph groups with gradient fills for multi-boundary presets and path mode for follow-path presets", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd473-warp" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);

  const warp = h.host.__EASYOFFICE_SLIDE_TEXTWARP__;
  const svgEnv = warp.build(h.document, {
    preset: "textInflate", adj: {}, w: 400, h: 160, text: "HELLO", fontPt: 36,
    fill: { kind: "gradient", from: "2563EB", to: "7C3AED", angleDeg: 90 },
  });
  assert.equal(svgEnv.getAttribute("data-warp-mode"), "envelope");
  assert.equal(svgEnv.querySelectorAll(".slide-warp-glyph").length, 5);
  assert.equal(svgEnv.querySelectorAll("textPath").length, 5);
  assert.ok(svgEnv.querySelector("linearGradient"), "gradient def added for warped text");
  assert.match(svgEnv.querySelector(".slide-warp-glyph").getAttribute("transform"), /^matrix\(/);

  const svgPath = warp.build(h.document, {
    preset: "textArchUp", adj: {}, w: 400, h: 160, text: "ARCH", fontPt: 36,
  });
  assert.equal(svgPath.getAttribute("data-warp-mode"), "path");
  assert.equal(svgPath.querySelectorAll("textPath").length, 1);
});

test("all 10 extended p14:* slide transitions work in dialog, codec, and undo/redo", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-slide-pd473-trans" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);

  const codec = h.host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  for (const name of P14_TRANSITIONS) {
    assert.equal(codec.normalizeTransition(name), name, `normalizeTransition(${name})`);
  }
  assert.equal(codec.normalizeTransition("notATransition"), "none");

  const effectSel = h.document.getElementById("slide-trans-effect");
  const ribbonSel = h.document.getElementById("slide-transition-select");
  const dirSel = h.document.getElementById("slide-trans-dir");
  const axisSel = h.document.getElementById("slide-trans-axis");
  const optionValues = [...effectSel.children].map((o) => o.value);
  const ribbonValues = [...ribbonSel.children].map((o) => o.value);
  assert.deepEqual(ribbonValues, optionValues, "ribbon #slide-transition-select matches dialog #slide-trans-effect");
  for (const name of P14_TRANSITIONS) {
    assert.ok(optionValues.includes(name), `option ${name} present in #slide-trans-effect`);
  }

  // CSS 3D transition keyframes must not use invalid `perspective(...) none` syntax.
  const stylesCss = readFileSync(UI("styles.css"), "utf8");
  assert.doesNotMatch(stylesCss, /perspective\([^)]*\)\s+none\b/, "styles.css has no invalid perspective() none transform");

  // Open transition dialog and verify direction/axis/none/lr-only control states.
  h.host.__EASYOFFICE_SLIDE_RUN_ACT__("transition-dialog");
  const setEffect = (val) => {
    effectSel.value = val;
    effectSel.dispatchEvent({ type: "change", target: effectSel });
  };

  setEffect("cube");
  assert.equal(dirSel.hidden, false);
  assert.equal(dirSel.disabled, false);
  assert.equal(axisSel.hidden, true);
  assert.equal(dirSel.querySelector('option[value="top"]').disabled, false);

  dirSel.value = "top";
  setEffect("flip");
  assert.equal(dirSel.querySelector('option[value="top"]').disabled, true);
  assert.equal(dirSel.querySelector('option[value="bottom"]').disabled, true);
  assert.equal(dirSel.value, "left", "flip clamps unsupported vertical direction to left");

  setEffect("doors");
  assert.equal(axisSel.hidden, false);
  assert.equal(axisSel.disabled, false);
  assert.equal(dirSel.hidden, true);

  setEffect("honeycomb");
  assert.equal(dirSel.disabled, true);

  // Apply cube transition with direction bottom and verify ribbon select + undo/redo.
  setEffect("cube");
  dirSel.value = "bottom";
  h.document.getElementById("btn-slide-trans-ok").click();
  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  assert.equal(canvas.currentSlide().transition, "cube");
  assert.equal(canvas.currentSlide().transitionDir, "bottom");
  assert.equal(ribbonSel.value, "cube", "ribbon select reflects applied p14 transition");

  // Undo restores previous transition ("none"), redo restores "cube".
  h.document.querySelector('[data-studio-menu-cmd="studio-undo"]').click();
  await flushAsyncTurns(4);
  assert.equal(canvas.currentSlide().transition, "none");
  h.document.querySelector('[data-studio-menu-cmd="studio-redo"]').click();
  await flushAsyncTurns(4);
  assert.equal(canvas.currentSlide().transition, "cube");
});
