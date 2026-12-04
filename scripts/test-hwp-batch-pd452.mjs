// 한글 창 메뉴 묶음 2 (PD-452): 파일 이름 넣기, 개요 적용/해제, 글자 겹치기, 글자 바꾸기(대문자/소문자·전각/반각·일어).
// 모델과 편집기 명령은 소스 그대로 불러오고, 엔진은 고정한 rhwp WebAssembly(vendor/rhwp-core, 로컬 패치 PD-447·PD-452 포함)를 쓴다.
// 저장은 HWP 5.0 OLE2와 HWPX(KS X 6101)로 하고 다시 열어 비교한다.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { stripTypeScriptTypes } from "node:module";
import { readText } from "./test-support/read-text.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

async function loadTs(rel) {
  const file = path.join(REPO, rel);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "eo-pd452-"));
  const out = path.join(dir, path.basename(rel).replace(/\.ts$/, ".mjs"));
  const resolved = readText(file).replace(/from\s+['"](\.\.?\/[^'"]+\.ts)['"]/g, (_, spec) => `from ${JSON.stringify(pathToFileURL(path.resolve(path.dirname(file), spec)).href)}`);
  fs.writeFileSync(out, stripTypeScriptTypes(resolved));
  return import(pathToFileURL(out).href);
}

async function loadEngine() {
  globalThis.measureTextWidth = (font, text) => text.length * 10;
  const mod = await import(pathToFileURL(path.join(REPO, "vendor/rhwp-core/rhwp.js")).href);
  mod.initSync({ module: fs.readFileSync(path.join(REPO, "vendor/rhwp-core/rhwp_bg.wasm")) });
  return mod;
}

const COMMAND = "apps/hwp-studio/src/command";
const formats = (doc) => [["hwp", doc.exportHwp()], ["hwpx", doc.exportHwpx()]];
const svgText = (svg) => (svg.match(/<text[^>]*>[^<]*<\/text>/g) ?? []).map((node) => node.replace(/<[^>]*>/g, "")).join("");
const blank = (engine, text) => {
  const doc = engine.HwpDocument.createEmpty();
  doc.createBlankDocument();
  doc.insertText(0, 0, 0, text);
  return doc;
};
const codeFields = (doc, type) => JSON.parse(doc.getFieldList()).filter((field) => field.fieldType === type);

/** A table after a first paragraph: `texts` are the cells in order. */
function tableDocument(engine, texts, columns) {
  const doc = engine.HwpDocument.createEmpty();
  doc.createBlankDocument();
  doc.insertText(0, 0, 0, "표 앞");
  doc.splitParagraph(0, 0, 3);
  const table = JSON.parse(doc.createTable(0, 1, 0, texts.length / columns, columns));
  texts.forEach((text, cell) => doc.insertTextInCell(0, table.paraIdx, table.controlIdx, cell, 0, 0, text));
  return { doc, para: table.paraIdx, control: table.controlIdx };
}

// ─── 파일 이름 넣기 ─────────────────────────────────────────────────────────────────────────

test("a file name code is a %pat field with the command $F, in the body, a table cell and a text box, and survives the HWP and HWPX save", async () => {
  const engine = await loadEngine();
  const doc = blank(engine, "앞뒤");
  const body = JSON.parse(doc.insertFileNameField(0, 0, 1, true, "보고서.hwp"));
  assert.deepEqual([body.ok, body.charOffset], [true, 1 + "보고서.hwp".length], "the caret comes back right after the name");
  assert.equal(doc.getTextRange(0, 0, 0, 40), "앞보고서.hwp뒤");
  assert.deepEqual(codeFields(doc, "path").map((f) => [f.command, f.value, f.editableInForm]), [["$F", "보고서.hwp", true]]);
  const plain = blank(engine, "본문");
  plain.insertFileNameField(0, 0, 0, false, "a.hwp");
  assert.equal(codeFields(plain, "path")[0].editableInForm, false, "not editable in form mode unless the check item is on");
  const cell = tableDocument(engine, ["가", "나"], 2);
  assert.equal(JSON.parse(cell.doc.insertFileNameFieldInCell(0, cell.para, cell.control, 1, 0, 0, false, false, "b.hwp")).ok, true);
  assert.equal(cell.doc.getTextInCell(0, cell.para, cell.control, 1, 0, 0, 40), "b.hwp나");
  const box = blank(engine, "본문");
  const shape = JSON.parse(box.createShapeControl(JSON.stringify({ sectionIdx: 0, paraIdx: 0, charOffset: 0, width: 8000, height: 3000, horzOffset: 0, vertOffset: 0, shapeType: "textbox", treatAsChar: true, textWrap: "Square" })));
  box.insertTextInCell(0, shape.paraIdx, shape.controlIdx, 0, 0, 0, "상자");
  assert.equal(JSON.parse(box.insertFileNameFieldInCell(0, shape.paraIdx, shape.controlIdx, 0, 0, 1, true, false, "c.hwp")).ok, true);
  assert.equal(box.getTextInCell(0, shape.paraIdx, shape.controlIdx, 0, 0, 0, 40), "상c.hwp자");
  for (const [name, bytes] of formats(doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.deepEqual(codeFields(reopened, "path").map((f) => [f.command, f.value, f.editableInForm]), [["$F", "보고서.hwp", true]], name);
    assert.equal(reopened.getTextRange(0, 0, 0, 40), "앞보고서.hwp뒤", name);
    reopened.free();
  }
  for (const [name, bytes] of formats(cell.doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.equal(reopened.getTextInCell(0, cell.para, cell.control, 1, 0, 0, 40), "b.hwp나", name);
    reopened.free();
  }
  for (const d of [doc, plain, cell.doc, box]) d.free();
});

test("the engine refuses a hostile file name code: long or control-character text, another command, inside a field", async () => {
  const engine = await loadEngine();
  const doc = blank(engine, "본문");
  assert.throws(() => doc.insertFileNameField(0, 0, 0, false, "x".repeat(257)), "more than 256 characters");
  assert.throws(() => doc.insertFileNameField(0, 0, 0, false, "a\u0000b"), "a control character");
  assert.throws(() => doc.insertFileNameField(0, 0, 0, false, "a\nb"));
  assert.throws(() => doc.insertFileNameField(0, 9, 0, false, "x"), "no such paragraph");
  assert.throws(() => doc.insertFileNameFieldInCell(0, 0, 0, 0, 0, 0, false, false, "x"), "no table there");
  assert.equal(codeFields(doc, "path").length, 0, "a refusal changes nothing");
  const first = JSON.parse(doc.insertFileNameField(0, 0, 0, false, "a.hwp"));
  assert.throws(() => doc.insertFileNameField(0, 0, 0, false, "b.hwp"), "where the first code starts");
  assert.throws(() => doc.insertFileNameField(0, 0, 2, false, "b.hwp"), "inside the first code");
  assert.equal(JSON.parse(doc.insertFileNameField(0, 0, first.charOffset, false, "b.hwp")).ok, true, "right after it is a place of its own");
  assert.deepEqual(codeFields(doc, "path").map((f) => f.value), ["a.hwp", "b.hwp"]);
  doc.free();
});

test("the refresh writes the file name into the $F codes only, together with the date codes, and the codes of another program stay", async () => {
  const engine = await loadEngine();
  const { refreshCodeFields, FILE_NAME_COMMAND, FILE_NAME_TEXT_MAX_CHARS } = await loadTs(`${COMMAND}/date-time-model.ts`);
  assert.equal(FILE_NAME_COMMAND, "$F");
  const calls = [];
  const fake = (list) => ({ getFieldList: () => JSON.stringify(list), setCodeFieldTexts: (pairs) => (calls.push(JSON.parse(pairs)), JSON.stringify({ ok: true, changed: JSON.parse(pairs).length })) });
  const list = [
    { fieldType: "path", cellField: false, command: "$F", value: "옛이름.hwp" },
    { fieldType: "path", cellField: false, command: "$F", value: "새이름.hwp" },
    { fieldType: "path", cellField: false, command: "$P", value: "made by another program" },
    { fieldType: "path", cellField: true, command: "$F", value: "cell field" },
    { fieldType: "date", cellField: false, command: "yyyy-MM-dd", value: "2020-01-01" },
  ];
  assert.equal(refreshCodeFields(fake(list), new Date(2026, 11, 4), "새이름.hwp"), 2);
  assert.deepEqual(calls, [[[0, "새이름.hwp"], [4, "2026-12-04"]]], "one call, the date and the name");
  calls.length = 0;
  assert.equal(refreshCodeFields(fake(list), new Date(2026, 11, 4), ""), 1, "no file name: only the date");
  assert.equal(refreshCodeFields(fake(list), new Date(2026, 11, 4), "x".repeat(FILE_NAME_TEXT_MAX_CHARS + 1)), 1, "a name the engine would refuse is not written");
  assert.equal(refreshCodeFields(fake(list), new Date(2026, 11, 4), "a\nb"), 1, "nor one with a control character");
  // the real engine: a code made with one name shows the other one after the refresh, in the HWP and HWPX save too
  const doc = blank(engine, "앞뒤");
  doc.insertFileNameField(0, 0, 1, false, "옛이름.hwp");
  assert.equal(refreshCodeFields(doc, new Date(), "새이름.hwp"), 1);
  assert.equal(doc.getTextRange(0, 0, 0, 40), "앞새이름.hwp뒤");
  for (const [name, bytes] of formats(doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.equal(refreshCodeFields(reopened, new Date(), "다른이름.hwp"), 1, name);
    assert.equal(reopened.getTextRange(0, 0, 0, 40), "앞다른이름.hwp뒤", name);
    reopened.free();
  }
  doc.free();
});

// ─── 개요 적용/해제 ─────────────────────────────────────────────────────────────────────────

test("개요 적용/해제 plans the first outline style and the plain style, and the engine shows and drops the number", async () => {
  const engine = await loadEngine();
  const { planOutlineToggle, isOutlineStyleName } = await loadTs(`${COMMAND}/outline-toggle-model.ts`);
  const doc = blank(engine, "제목");
  const styles = JSON.parse(doc.getStyleList());
  const on = planOutlineToggle(styles, false);
  assert.equal(on.on, true);
  assert.equal(styles.find((s) => s.id === on.styleId).name, "개요 1");
  const off = planOutlineToggle(styles, true);
  assert.deepEqual([off.on, styles.find((s) => s.id === off.styleId).name], [false, "바탕글"]);
  assert.match(planOutlineToggle([{ id: 0, name: "바탕글" }], false).error, /개요 1 스타일이 없어/);
  assert.equal(planOutlineToggle([{ id: 7, name: "본문" }], true).styleId, 0, "no 바탕글: style 0");
  assert.deepEqual(["개요 1", "개요1", "개요 7", "개요 10", "본문"].map(isOutlineStyleName), [true, true, true, false, false]);

  assert.equal(svgText(doc.renderPageSvg(0)), "제목");
  assert.equal(JSON.parse(doc.applyStyle(0, 0, on.styleId)).ok, true);
  assert.equal(svgText(doc.renderPageSvg(0)), "1.제목", "the number of the first level shows");
  assert.equal(JSON.parse(doc.getStyleAt(0, 0)).name, "개요 1");
  for (const [name, bytes] of formats(doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.equal(JSON.parse(reopened.getStyleAt(0, 0)).name, "개요 1", name);
    assert.equal(svgText(reopened.renderPageSvg(0)), "1.제목", `${name}: the reopened page shows the number`);
    reopened.free();
  }
  assert.equal(JSON.parse(doc.applyStyle(0, 0, off.styleId)).ok, true);
  assert.equal(svgText(doc.renderPageSvg(0)), "제목", "the number is gone");
  assert.equal(JSON.parse(doc.getStyleAt(0, 0)).name, "바탕글");
  doc.free();
});

// ─── 글자 겹치기 ────────────────────────────────────────────────────────────────────────────

test("the overlap dialog maps its choices to the engine's values and refuses what the official dialog does not take", async () => {
  const { overlapJson, cleanOverlapText, OVERLAP_MAX_CHARS, OVERLAP_SHAPES, OVERLAP_OTHER_SHAPES, OVERLAP_SIZE_PERCENTS } = await loadTs(`${COMMAND}/overlap-model.ts`);
  assert.equal(OVERLAP_MAX_CHARS, 9);
  assert.deepEqual(OVERLAP_SHAPES.map((s) => s.label), ["원 문자", "반전된 원 문자", "사각형 문자", "반전된 사각형 문자"]);
  assert.deepEqual(OVERLAP_SHAPES.map((s) => s.code), [1, 2, 3, 4]);
  assert.ok(OVERLAP_OTHER_SHAPES.every((s) => s.code >= 5 && s.code <= 13));
  const base = { text: "12", kind: "shape", shape: 2, overlapInside: false, sizePercent: 100 };
  assert.deepEqual(JSON.parse(overlapJson(base)), { text: "12", shape: 2, innerSize: 0, overlap: false });
  assert.deepEqual(JSON.parse(overlapJson({ ...base, sizePercent: 80, overlapInside: true })), { text: "12", shape: 2, innerSize: -2, overlap: true });
  assert.deepEqual(JSON.parse(overlapJson({ ...base, kind: "letters", sizePercent: 80 })), { text: "12", shape: 0, innerSize: 0, overlap: true }, "글자끼리 겹치기 has no shape and no size");
  assert.equal(cleanOverlapText(" 1 2\t3\n"), "123", "a blank is dropped");
  assert.deepEqual(JSON.parse(overlapJson({ ...base, text: "1 2" })).text, "12");
  assert.equal(JSON.parse(overlapJson({ ...base, text: "😀한1" })).text, "😀한1", "a character outside the BMP counts as one");
  assert.doesNotThrow(() => overlapJson({ ...base, text: "123456789" }));
  assert.throws(() => overlapJson({ ...base, text: "1234567890" }), /아홉 글자/);
  assert.throws(() => overlapJson({ ...base, text: "😀".repeat(10) }), /아홉 글자/);
  assert.throws(() => overlapJson({ ...base, text: "" }), /아홉 글자/);
  assert.throws(() => overlapJson({ ...base, text: " \t " }), /아홉 글자/);
  assert.throws(() => overlapJson({ ...base, text: "a\u0000b" }), /제어 문자/);
  assert.throws(() => overlapJson({ ...base, shape: 0 }), /모양/);
  assert.throws(() => overlapJson({ ...base, shape: 99 }), /모양/);
  assert.throws(() => overlapJson({ ...base, sizePercent: 150 }), /크기/);
  assert.ok(OVERLAP_SIZE_PERCENTS.every((p) => (p - 100) / 10 >= -8 && (p - 100) / 10 <= 2), "every size is inside the engine's -8..2 steps");
});

test("글자 겹치기 goes in the body and in a table cell, reads back, and survives the HWP and HWPX save; the engine refuses a bad value", async () => {
  const engine = await loadEngine();
  const { insertOverlapAtCaret } = await loadTs(`${COMMAND}/overlap-model.ts`);
  const doc = blank(engine, "앞뒤");
  const choice = { text: "12", kind: "shape", shape: 2, overlapInside: false, sizePercent: 90 };
  insertOverlapAtCaret(doc, { sectionIndex: 0, paragraphIndex: 0, charOffset: 1 }, choice);
  const overlaps = (d, para, parent) => {
    const found = [];
    for (let i = 0; i < 8; i++) {
      try {
        const value = JSON.parse(parent === undefined ? d.getComposeControl(0, para, i) : d.getComposeControlInCell?.(0, parent.para, parent.control, i) ?? "null");
        if (value?.kind === "overlap") found.push(value);
      } catch { /* the control is not one of them */ }
    }
    return found;
  };
  assert.deepEqual(overlaps(doc, 0), [{ kind: "overlap", text: "12", shape: 2, innerSize: -1, overlap: false }]);
  const table = tableDocument(engine, ["가", "나"], 2);
  insertOverlapAtCaret(table.doc, { sectionIndex: 0, paragraphIndex: 0, parentParaIndex: table.para, charOffset: 0, cellPath: [{ controlIndex: table.control, cellIndex: 1, cellParaIndex: 0 }] }, { ...choice, text: "7", shape: 3 });
  assert.equal(table.doc.renderPageSvg(0).length > 0, true);
  for (const [name, bytes] of formats(doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.deepEqual(overlaps(reopened, 0), [{ kind: "overlap", text: "12", shape: 2, innerSize: -1, overlap: false }], name);
    reopened.free();
  }
  for (const [name, bytes] of formats(table.doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.equal(reopened.getTextInCell(0, table.para, table.control, 0, 0, 0, 10), "가", `${name}: the other cell is as it was`);
    reopened.free();
  }
  assert.throws(() => doc.insertCharOverlap(0, 0, 0, JSON.stringify({ text: "1234567890", shape: 1, innerSize: 0, overlap: false })));
  assert.throws(() => doc.insertCharOverlap(0, 0, 0, JSON.stringify({ text: "1", shape: 14, innerSize: 0, overlap: false })));
  assert.throws(() => doc.insertCharOverlap(0, 0, 0, JSON.stringify({ text: "1", shape: 1, innerSize: 3, overlap: false })));
  assert.throws(() => doc.insertCharOverlap(0, 0, 0, "not json"));
  assert.throws(() => insertOverlapAtCaret(doc, { sectionIndex: 0, paragraphIndex: 0, parentParaIndex: 0, charOffset: 0, cellPath: [{}, {}] }, choice), /표 안의 표/);
  assert.deepEqual(overlaps(doc, 0).length, 1, "a refusal changes nothing");
  doc.free();
  table.doc.free();
});

// ─── 글자 바꾸기 ────────────────────────────────────────────────────────────────────────────

test("대문자/소문자 바꾸기: the six official ways, English letters only", async () => {
  const { convertCase, CASE_MODES } = await loadTs(`${COMMAND}/char-convert-model.ts`);
  assert.deepEqual(CASE_MODES.map(([, label]) => label), [
    "모두 대문자로", "모두 소문자로", "대소문자 서로 바꿈", "단어 첫 글자만 대문자로", "문장 첫 글자를 대문자로", "문장 첫 글자만 대문자로",
  ]);
  const text = "hello WORLD. this is ÄÖ and 한글 abc! next one?  third";
  assert.equal(convertCase(text, "upper"), "HELLO WORLD. THIS IS ÄÖ AND 한글 ABC! NEXT ONE?  THIRD", "ÄÖ and the hangul stay");
  assert.equal(convertCase(text, "lower"), "hello world. this is ÄÖ and 한글 abc! next one?  third");
  assert.equal(convertCase("aBc XyZ", "swap"), "AbC xYz");
  assert.equal(convertCase("hELLO wORLD it's", "word-first"), "Hello World It'S", "a word is a run of letters");
  assert.equal(convertCase(text, "sentence-first"), "Hello WORLD. This is ÄÖ and 한글 abc! Next one?  Third", "the first letter of each sentence, the rest as it is");
  assert.equal(convertCase(text, "sentence-first-only"), "Hello world. This is ÄÖ and 한글 abc! Next one?  Third", "the first letter of each sentence, the rest in lower case");
  assert.equal(convertCase('"quoted" start', "sentence-first"), '"Quoted" start', "an opening quote does not end the start of a sentence");
  assert.equal(convertCase("가 hello", "sentence-first"), "가 hello", "a sentence that starts with another script has no first English letter");
  assert.equal(convertCase("a.b c", "sentence-first"), "A.b c", "a full stop with no blank after it ends no sentence");
  assert.equal(convertCase("", "upper"), "");
});

test("전각/반각 바꾸기: the five targets both ways, one character for one character", async () => {
  const { convertWidth, WIDTH_TARGETS } = await loadTs(`${COMMAND}/char-convert-model.ts`);
  assert.deepEqual(WIDTH_TARGETS.map(([, label]) => label), ["숫자", "영문자", "기호", "(일어) 가타카나", "한글 자모"]);
  const only = (key) => ({ digits: false, letters: false, symbols: false, katakana: false, jamo: false, [key]: true });
  const all = { digits: true, letters: true, symbols: true, katakana: true, jamo: true };
  assert.equal(convertWidth("A1 b2!가", "full", only("digits")), "A１ b２!가");
  assert.equal(convertWidth("A1 b2!가", "full", only("letters")), "Ａ1 ｂ2!가");
  assert.equal(convertWidth("A1 b2!가", "full", only("symbols")), "A1　b2！가", "the blank is a symbol: it becomes the full-width blank");
  assert.equal(convertWidth("A１ ｂ２！가", "half", all), "A1 b2!가", "and back");
  assert.equal(convertWidth("ｱｲｳ｡ｰ", "full", only("katakana")), "アイウ。ー");
  assert.equal(convertWidth("アイウ。ー", "half", only("katakana")), "ｱｲｳ｡ｰ");
  assert.equal(convertWidth("ｶﾞ", "full", only("katakana")), "カ゛", "the voiced mark is the full-width mark");
  assert.equal(convertWidth("ガ", "half", only("katakana")), "ガ", "a voiced katakana has no one-character half-width form: it is left");
  assert.equal(convertWidth("ﾡﾢ", "full", only("jamo")), "ㄱㄲ");
  assert.equal(convertWidth("ㄱㄲ", "half", only("jamo")), "ﾡﾢ");
  assert.equal(convertWidth("가한자漢", "full", all), "가한자漢", "hangul and hanja have no other width and stay");
  assert.equal(convertWidth("A1", "full", { digits: false, letters: false, symbols: false, katakana: false, jamo: false }), "A1", "no target, no change");
  // every conversion keeps the number of characters, for every code point of the BMP range it handles
  for (let code = 0x20; code <= 0xffdc; code += 1) {
    if (code >= 0xd800 && code <= 0xdfff) continue;
    const c = String.fromCharCode(code);
    for (const way of ["half", "full"]) assert.equal([...convertWidth(c, way, all)].length, 1, `U+${code.toString(16)} ${way}`);
  }
});

test("일어 바꾸기: hiragana and katakana both ways, full-width only", async () => {
  const { convertKana, KANA_DIRECTIONS } = await loadTs(`${COMMAND}/char-convert-model.ts`);
  assert.deepEqual(KANA_DIRECTIONS.map(([, label]) => label), ["히라가나를 가타카나로", "가타카나를 히라가나로"]);
  assert.equal(convertKana("ひらがな ゔゝ abc 漢字 カタカナ", "to-katakana"), "ヒラガナ ヴヽ abc 漢字 カタカナ");
  assert.equal(convertKana("ヒラガナ ヴヽ abc 漢字 ひらがな", "to-hiragana"), "ひらがな ゔゝ abc 漢字 ひらがな");
  assert.equal(convertKana("ｶﾀｶﾅ ー", "to-hiragana"), "ｶﾀｶﾅ ー", "half-width katakana is left (the help page: change the width first)");
  const every = Array.from({ length: 0x3100 - 0x3000 }, (_, i) => String.fromCharCode(0x3000 + i)).join("");
  for (const way of ["to-katakana", "to-hiragana"]) assert.equal([...convertKana(every, way)].length, [...every].length);
});

test("the block of a conversion is bounded: paragraphs and characters, and the conversion never changes the length", async () => {
  const { convertSlices, convertCase, CONVERT_MAX_PARAGRAPHS, CONVERT_MAX_CHARS } = await loadTs(`${COMMAND}/char-convert-model.ts`);
  const slice = (text, paragraph = 0) => ({ paragraph, start: 0, text });
  const upper = (text) => convertCase(text, "upper");
  assert.deepEqual(convertSlices([slice("abc"), slice("ABC", 1), slice("가", 2)], upper).map(({ slice: s, text }) => [s.paragraph, text]), [[0, "ABC"]], "only a changed paragraph is listed");
  assert.throws(() => convertSlices(Array.from({ length: CONVERT_MAX_PARAGRAPHS + 1 }, (_, i) => slice("a", i)), upper), /문단까지/);
  assert.throws(() => convertSlices([slice("a".repeat(CONVERT_MAX_CHARS + 1))], upper), /자까지/);
  assert.equal(convertSlices(Array.from({ length: CONVERT_MAX_PARAGRAPHS }, (_, i) => slice("a", i)), upper).length, CONVERT_MAX_PARAGRAPHS);
  assert.throws(() => convertSlices([slice("abc")], () => "ab"), /글자 수/, "a conversion that changes the length is refused");
  assert.throws(() => convertSlices([slice("😀")], () => "xy"), /글자 수/, "an astral character counts once");
  assert.equal(convertSlices([slice("😀")], () => "x").length, 1, "and one for one is fine");
  // a large block converts quickly
  const started = performance.now();
  const big = convertSlices([slice("hello world. ".repeat(100_000))], (text) => convertCase(text, "sentence-first-only"));
  assert.equal(big.length, 1);
  assert.ok(performance.now() - started < 3000, `1.3 million characters took ${(performance.now() - started).toFixed(0)} ms`);
});

test("writing the converted text over a block with the engine's replaceText keeps the character shapes, in the HWP and HWPX save too", async () => {
  const engine = await loadEngine();
  const { convertCase } = await loadTs(`${COMMAND}/char-convert-model.ts`);
  const doc = blank(engine, "abcDEFghi 가나");
  assert.equal(JSON.parse(doc.applyCharFormat(0, 0, 3, 6, JSON.stringify({ bold: true }))).ok, true);
  const bold = (d) => Array.from({ length: 13 }, (_, i) => JSON.parse(d.getCharPropertiesAt(0, 0, i)).bold);
  const before = bold(doc);
  const slice = doc.getTextRange(0, 0, 0, 9);
  const upper = convertCase(slice, "upper");
  assert.equal(JSON.parse(doc.replaceText(0, 0, 0, [...slice].length, upper)).ok, true);
  assert.equal(doc.getTextRange(0, 0, 0, 20), "ABCDEFGHI 가나");
  assert.deepEqual(bold(doc), before, "the bold part is the same characters");
  for (const [name, bytes] of formats(doc)) {
    const reopened = new engine.HwpDocument(bytes);
    assert.equal(reopened.getTextRange(0, 0, 0, 20), "ABCDEFGHI 가나", name);
    assert.deepEqual(bold(reopened), before, name);
    reopened.free();
  }
  // many paragraphs, one replaceText each: the time of a big block
  const many = engine.HwpDocument.createEmpty();
  many.createBlankDocument();
  const count = 2000;
  many.pasteHtml(0, 0, 0, Array.from({ length: count }, (_, i) => `<p>item ${i} text</p>`).join(""));
  // in one batch, as the command does (`runInBatch`): the engine pages once at the end; one by one 1000 paragraphs took 23 s
  const started = performance.now();
  many.beginBatch();
  for (let p = 0; p < count; p++) many.replaceText(0, p, 0, 4, "ITEM");
  many.endBatch();
  const elapsed = performance.now() - started;
  assert.equal(many.getTextRange(0, 1999, 0, 20), "ITEM 1999 text");
  assert.ok(elapsed < 3000, `${count} paragraphs took ${elapsed.toFixed(0)} ms`);
  doc.free();
  many.free();
});

// ─── 메뉴·단축키 연결 ───────────────────────────────────────────────────────────────────────

test("the editor menu, the registry, the shortcut and the native bar carry the new commands in the official places", async () => {
  const html = readText(path.join(REPO, "apps/hwp-studio/index.html"));
  const at = (needle) => {
    const index = html.indexOf(needle);
    assert.ok(index >= 0, needle);
    return index;
  };
  // 입력 > 날짜/시간/파일 이름 > 파일 이름 넣기, then 글자 겹치기 right after that submenu
  assert.match(html, /날짜\/시간\/파일 이름[\s\S]*?data-cmd="insert:date-format"[\s\S]*?data-cmd="insert:file-name">[\s\S]*?파일 이름 넣기<\/span><\/div>\s*<\/div>\s*<\/div>\s*<div class="md-item" data-cmd="insert:char-overlap">[\s\S]*?글자 겹치기/);
  // 서식 > 개요 번호 모양, 개요 적용/해제 (Ctrl+Insert), before 한 수준 증가
  assert.ok(at('data-cmd="format:outline-shape"') < at('data-cmd="format:outline-toggle"') && at('data-cmd="format:outline-toggle"') < at('data-cmd="format:level-increase"'));
  assert.match(html, /data-cmd="format:outline-toggle">.*?개요 적용\/해제<\/span><span class="md-shortcut">Ctrl\+Insert/);
  // 편집 > 글자 바꾸기 > 대문자/소문자, 전각/반각, 일어 after the find group
  assert.match(html, /data-cmd="edit:goto">[\s\S]*?<span class="md-label">글자 바꾸기<\/span>[\s\S]*?data-cmd="edit:change-case"[\s\S]*?대문자\/소문자 바꾸기[\s\S]*?data-cmd="edit:change-width"[\s\S]*?전각\/반각 바꾸기[\s\S]*?data-cmd="edit:change-japanese"[\s\S]*?일어 바꾸기/);
  const main = readText(path.join(REPO, "apps/hwp-studio/src/main.ts"));
  assert.match(main, /registry\.registerAll\(\[fileNameCommand, overlapCommand, outlineToggleCommand, changeCaseCommand, changeWidthCommand, changeKanaCommand\]\)/);
  const { applyOfficialShortcuts } = await loadTs(`${COMMAND}/official-shortcuts.ts`);
  const shortcuts = [];
  applyOfficialShortcuts(shortcuts, { get: () => undefined, register: () => assert.fail("no registration") });
  assert.ok(shortcuts.some(([def, id]) => id === "format:outline-toggle" && def.key === "insert" && def.ctrl && !def.alt && !def.shift), "Ctrl+Insert runs 개요 적용/해제");
  const nativeJs = readText(path.join(REPO, "crates/easyoffice-app/ui/native-menu-hwp.js"));
  for (const id of ["format:outline-toggle", "insert:file-name", "insert:char-overlap", "edit:change-case", "edit:change-width", "edit:change-japanese"]) {
    assert.ok(nativeJs.includes(`"${id}": "${id}"`), `${id} runs the editor command of the same name`);
    assert.match(nativeJs, new RegExp(`EDITOR_ONLY_IDS[\\s\\S]*"${id}"`));
  }
  const layout = readText(path.join(REPO, "crates/easyoffice-desktop/src/native_menu/layout/hwp.rs"));
  assert.match(layout, /title: "글자 바꾸기"/);
  assert.match(layout, /"insert:file-name",\n\s*\],/);
  const items = readText(path.join(REPO, "crates/easyoffice-desktop/src/native_menu/items_hwp.rs"));
  for (const label of ["파일 이름 넣기", "글자 겹치기", "개요 적용/해제", "대문자/소문자 바꾸기", "전각/반각 바꾸기", "일어 바꾸기"]) assert.ok(items.includes(`"${label}"`), label);
  const overrides = readText(path.join(REPO, "scripts/hwp-studio-overrides.mjs"));
  for (const file of ["file-name", "overlap", "overlap-model", "outline-toggle", "outline-toggle-model", "char-convert", "char-convert-model"]) assert.ok(overrides.includes(`"src/command/${file}.ts"`), file);
});
