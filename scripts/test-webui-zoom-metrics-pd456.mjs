import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

// PD-456: what `zoom-range.js` tells the page about the zoom of the canvas stage: the factor, a pointer distance in the px of
// the zoomed layout, and the box of an element in the screen px of the pointer. The engine is asked once with a 10px box at
// `zoom: 2`: an answer of 10 is an engine before the standardized `zoom` (the box comes back unzoomed), any other is one
// that follows it.

const SOURCE = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "../crates/easyoffice-app/ui/zoom-range.js"), "utf8");

// A page whose stage has `zoom` and whose engine answers `probeWidth` for the probe box; `stageContains` says which elements
// are in the stage.
function load({ probeWidth, zoom = "150%", stageContains = () => true, innerHeight = 700 }) {
  const properties = {};
  let probes = 0;
  const stage = { style: { zoom } };
  const host = {
    innerHeight,
    addEventListener() {},
    document: {
      createElement: () => ({ style: {}, getBoundingClientRect: () => { probes += 1; return { width: probeWidth }; }, remove() {} }),
      body: { appendChild() {} },
      documentElement: { style: { setProperty: (name, value) => { properties[name] = value; } } },
      querySelector: (selector) => (selector === ".canvas-stage" && zoom !== null ? stage : null),
    },
  };
  globalThis.__EASYOFFICE_HOST_ENV__ = host;
  try {
    vm.runInThisContext(SOURCE);
  } finally {
    delete globalThis.__EASYOFFICE_HOST_ENV__;
  }
  const element = (rect) => ({ getBoundingClientRect: () => rect, closest: (selector) => (selector === ".canvas-stage" && stageContains() ? stage : null) });
  return { zoom: host.__EASYOFFICE_ZOOM__, element, properties, probeCount: () => probes };
}

const RECT = { left: 100, top: 40, width: 200, height: 60, right: 300, bottom: 100 };

test("an engine that answers the probe unzoomed has its boxes multiplied by the zoom of the stage", () => {
  const { zoom, element } = load({ probeWidth: 10 });
  assert.equal(zoom.scale(), 1.5);
  assert.deepEqual(
    { ...zoom.screenRect(element(RECT)) },
    { left: 150, top: 60, width: 300, height: 90, x: 150, y: 60, right: 450, bottom: 150 }
  );
});

test("an engine that follows the standardized zoom has its boxes left as they are", () => {
  const { zoom, element } = load({ probeWidth: 20 });
  assert.equal(zoom.screenRect(element(RECT)), RECT, "the very box the engine gave");
});

test("an element outside the stage keeps its box, and so does a stage without zoom", () => {
  const outside = load({ probeWidth: 10, stageContains: () => false });
  assert.equal(outside.zoom.screenRect(outside.element(RECT)), RECT);
  const plain = load({ probeWidth: 10, zoom: "" });
  assert.equal(plain.zoom.scale(), 1);
  assert.equal(plain.zoom.screenRect(plain.element(RECT)), RECT);
  const none = load({ probeWidth: 10, zoom: null });
  assert.equal(none.zoom.scale(), 1);
});

test("a pointer distance is divided by the zoom, and the engine is asked once", () => {
  const { zoom, element, probeCount } = load({ probeWidth: 10, zoom: "200%" });
  assert.equal(zoom.toLayout(30), 15);
  zoom.screenRect(element(RECT));
  zoom.screenRect(element(RECT));
  assert.equal(probeCount(), 1);
  assert.equal(load({ probeWidth: 20, zoom: "75%" }).zoom.toLayout(30), 40);
});

test("the height of the window is a px custom property for the slide stage", () => {
  assert.equal(load({ probeWidth: 20, innerHeight: 700 }).properties["--window-height"], "700px");
});

test("popups, menus and slide selection route element boxes through screenRect and slide views avoid raw 100vh (PD-456)", () => {
  const uiDir = path.join(path.dirname(fileURLToPath(import.meta.url)), "../crates/easyoffice-app/ui");
  for (const file of [
    "sheet-filter-ui.js",
    "sheet-pick-list.js",
    "sheet-context-menu.js",
    "sheet-dv-widgets.js",
    "sheet-structure.js",
    "sheet-table-totals.js",
    "sheet-tab-menu.js",
    "sheet-tab-ui.js",
    "sheet-table-gallery.js",
    "sheet-slicer.js",
    "sheet-zoom-selection.js",
    "custom-select.js",
    "color-picker.js",
    "slide-select-objects.js",
  ]) {
    const src = fs.readFileSync(path.join(uiDir, file), "utf8");
    assert.match(src, /__EASYOFFICE_ZOOM__\?\.screenRect|zoomApi\.screenRect/, `${file} uses __EASYOFFICE_ZOOM__.screenRect`);
    const rawCalls = src
      .split("\n")
      .filter((line) => line.includes(".getBoundingClientRect") && !line.includes("screenRect") && !line.includes("frame?.getBoundingClientRect") && !line.trimStart().startsWith("//"));
    assert.deepEqual(rawCalls, [], `${file} has no unguarded raw getBoundingClientRect() calls`);
  }
  const styles = fs.readFileSync(path.join(uiDir, "styles.css"), "utf8");
  const content = fs.readFileSync(path.join(uiDir, "content.css"), "utf8");
  assert.match(styles, /\.slide-sorter\b[^\n]*var\(--window-height, 100vh\)/);
  assert.match(styles, /\.slide-thumb-list\s*\{[^}]*var\(--window-height, 100vh\)/s);
  assert.match(content, /\.slide-outline\b[^\n]*var\(--window-height, 100vh\)/);
});
