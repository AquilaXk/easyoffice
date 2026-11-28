// 쪽 번호 매기기와 구역 나누기 (PD-403): the choices of the dialog, the engine calls and the HWP and HWPX save
// round trip with the vendored rhwp WebAssembly (setPageNumberPosition, getPageNumberPosition, splitSection).
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { stripTypeScriptTypes } from "node:module";
import { readText } from "./test-support/read-text.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const COMMAND_DIR = path.join(REPO, "apps/hwp-studio/src/command");

async function loadTs(file) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "eo-page-number-"));
  const out = path.join(dir, `${path.basename(file, ".ts")}.mjs`);
  fs.writeFileSync(out, stripTypeScriptTypes(readText(path.join(COMMAND_DIR, file))));
  return import(pathToFileURL(out).href);
}

async function loadEngine() {
  globalThis.measureTextWidth = (font, text) => text.length * 10;
  const mod = await import(pathToFileURL(path.join(REPO, "vendor/rhwp-core/rhwp.js")).href);
  mod.initSync({ module: fs.readFileSync(path.join(REPO, "vendor/rhwp-core/rhwp_bg.wasm")) });
  return mod;
}

function sampleDocument(engine) {
  const doc = engine.HwpDocument.createEmpty();
  doc.createBlankDocument();
  doc.insertText(0, 0, 0, "첫 문단입니다");
  doc.splitParagraph(0, 0, doc.getParagraphLength(0, 0));
  doc.insertText(0, 1, 0, "둘째 문단입니다");
  return doc;
}

const readBack = (doc, section = 0) => JSON.parse(doc.getPageNumberPosition(section));

test("the ten positions of the official page map to the engine's codes 1 to 10, each once", async () => {
  const { EVERY_PAGE_POSITIONS, ODD_EVEN_POSITIONS } = await loadTs("page-number-model.ts");
  const all = [...EVERY_PAGE_POSITIONS, ...ODD_EVEN_POSITIONS];
  assert.equal(all.length, 10);
  assert.deepEqual(all.map(([code]) => code).sort((a, b) => a - b), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  assert.deepEqual(EVERY_PAGE_POSITIONS.map(([, name]) => name), ["왼쪽 위", "가운데 위", "오른쪽 위", "왼쪽 아래", "가운데 아래", "오른쪽 아래"]);
  // The engine draws 7 and 9 at the top and 8 and 10 at the bottom (outer pages first), the official wording follows.
  assert.deepEqual(ODD_EVEN_POSITIONS.map(([code, name]) => `${code}:${name}`), ["7:바깥쪽 위", "9:안쪽 위", "8:바깥쪽 아래", "10:안쪽 아래"]);
});

test("the number formats are the engine's codes 0 to 16", async () => {
  const { NUMBER_FORMATS } = await loadTs("page-number-model.ts");
  assert.deepEqual(NUMBER_FORMATS.map(([code]) => code), Array.from({ length: 17 }, (_, i) => i));
  assert.equal(NUMBER_FORMATS[0][1], "1, 2, 3");
  assert.equal(new Set(NUMBER_FORMATS.map(([, sample]) => sample)).size, 17);
});

test("reading and writing go through the engine's calls and a refusal is an error", async () => {
  const { readPageNumber, writePageNumber, DEFAULT_POSITION } = await loadTs("page-number-model.ts");
  const calls = [];
  const wasm = {
    doc: {
      getPageNumberPosition: (section) => (calls.push(["get", section]), JSON.stringify({ ok: true, exists: false })),
      setPageNumberPosition: (...args) => (calls.push(["set", ...args]), JSON.stringify({ ok: true })),
    },
  };
  assert.deepEqual(readPageNumber(wasm, 2), { position: DEFAULT_POSITION, format: 0, dash: false });
  writePageNumber(wasm, 2, { position: 8, format: 3, dash: true });
  assert.deepEqual(calls, [["get", 2], ["set", 2, 8, 3, true]]);
  wasm.doc.getPageNumberPosition = () => JSON.stringify({ ok: true, exists: true, position: 9, format: 2, dash: true });
  assert.deepEqual(readPageNumber(wasm, 0), { position: 9, format: 2, dash: true });
  wasm.doc.setPageNumberPosition = () => JSON.stringify({ ok: false });
  assert.throws(() => writePageNumber(wasm, 0, { position: 1, format: 0, dash: false }), /쪽 번호 매기기/);
});

test("every position, format and dash survives the HWP and HWPX save and reopen", async () => {
  const engine = await loadEngine();
  for (const [position, format, dash] of [[1, 0, false], [6, 3, true], [7, 2, false], [8, 12, true], [9, 16, false], [10, 1, true]]) {
    const doc = sampleDocument(engine);
    const set = JSON.parse(doc.setPageNumberPosition(0, position, format, dash));
    assert.equal(set.ok, true);
    assert.deepEqual(readBack(doc), { ok: true, exists: true, position, format, dash });
    for (const [name, bytes] of [["hwp", doc.exportHwp()], ["hwpx", doc.exportHwpx()]]) {
      const reopened = new engine.HwpDocument(bytes);
      assert.deepEqual(readBack(reopened), { ok: true, exists: true, position, format, dash }, `${name} ${position}/${format}/${dash}`);
      reopened.free();
    }
    doc.free();
  }
});

test("a second call replaces the first one (one page number control per section) and the engine refuses a bad position, format or section", async () => {
  const engine = await loadEngine();
  const doc = sampleDocument(engine);
  doc.setPageNumberPosition(0, 2, 0, false);
  doc.setPageNumberPosition(0, 5, 1, true);
  assert.deepEqual(readBack(doc), { ok: true, exists: true, position: 5, format: 1, dash: true });
  assert.throws(() => doc.setPageNumberPosition(0, 11, 0, false));
  assert.throws(() => doc.setPageNumberPosition(0, 1, 17, false));
  assert.throws(() => doc.setPageNumberPosition(9, 1, 0, false));
  doc.free();
});

test("the page number text is on the page in the chosen shape", async () => {
  const engine = await loadEngine();
  const doc = sampleDocument(engine);
  const texts = (svg) => (svg.match(/<text[^>]*>[^<]*<\/text>/g) ?? []).map((node) => node.replace(/<[^>]*>/g, ""));
  doc.setPageNumberPosition(0, 5, 0, true);
  assert.deepEqual(texts(doc.renderPageSvg(0)).filter((t) => /^[-1]$/.test(t)), ["-", "1", "-"], "the number with the dashes");
  doc.setPageNumberPosition(0, 5, 2, true);
  assert.deepEqual(texts(doc.renderPageSvg(0)).filter((t) => /^[-I]$/.test(t)), ["-", "I", "-"], "in roman capitals");
  doc.setPageNumberPosition(0, 5, 0, false);
  assert.deepEqual(texts(doc.renderPageSvg(0)).filter((t) => /^[-1]$/.test(t)), ["1"], "without the dashes");
  doc.free();
});

test("구역 나누기 (splitSection) adds a section at the caret and the count survives the HWP and HWPX save", async () => {
  const engine = await loadEngine();
  const doc = sampleDocument(engine);
  assert.equal(doc.getSectionCount(), 1);
  const split = JSON.parse(doc.splitSection(0, 1, 0));
  assert.equal(split.ok, true);
  assert.equal(split.section, 1);
  assert.equal(doc.getSectionCount(), 2);
  for (const [name, bytes] of [["hwp", doc.exportHwp()], ["hwpx", doc.exportHwpx()]]) {
    const reopened = new engine.HwpDocument(bytes);
    assert.equal(reopened.getSectionCount(), 2, name);
    reopened.free();
  }
  doc.free();
});

test("the editor wires both commands into its menu, the registry and the native menu", () => {
  const html = readText(path.join(REPO, "apps/hwp-studio/index.html"));
  assert.match(html, /data-cmd="page:page-number"[\s\S]*?쪽 번호 매기기…/);
  assert.match(html, /data-cmd="page:section-break"[\s\S]*?구역 나누기/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /registry\.register\(pageNumberCommand\)/);
  assert.match(main, /registry\.register\(sectionBreakCommand\)/);
  const nativeJs = readText(path.join(REPO, "crates/easyoffice-app/ui/native-menu-hwp.js"));
  assert.match(nativeJs, /"page:page-number": "page:page-number"/);
  assert.match(nativeJs, /"page:section-break": "page:section-break"/);
  const section = readText(path.join(COMMAND_DIR, "section-break.ts"));
  assert.match(section, /id: SECTION_BREAK_COMMAND_ID/);
  assert.match(section, /splitSection\(pos\.sectionIndex, pos\.paragraphIndex, pos\.charOffset\)/);
});
