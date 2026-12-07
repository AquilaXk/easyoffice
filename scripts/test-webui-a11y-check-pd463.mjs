import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { createRunHarness, p } from "./test-support/doc-run-harness.mjs";

// 접근성 검사 (PD-463): the rules, the window, the jump to the object, 추가 정보, the quick fix and the check after an edit.

const byId = (h, id) => h.document.getElementById(id);
const menuItem = (h) => h.document.querySelector('.md-item[data-verify-act="a11y-check"]');
const rows = (h) => Array.from(h.document.querySelectorAll("#a11y-check-list .a11y-check-row"));
const rowTexts = (h) => rows(h).map((r) => r.textContent);
const core = (h) => h.host.__EASYOFFICE_A11Y_CORE__;

// The test DOM has no `append`: nodes the tests fill get one that adds the children one by one.
const appendAll = (node) => {
  node.append = (...kids) => kids.forEach((k) => node.appendChild(k));
  return node;
};
async function run(content) {
  const h = await createRunHarness(content);
  appendAll(h.editor);
  return h;
}

async function openCheck(h) {
  h.userClick(menuItem(h));
  await flushAsyncTurns(6);
}

function el(h, tag, attrs = {}, text = "") {
  const node = h.document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  if (text) node.textContent = text;
  return appendAll(node);
}

test("the menu item sits in 도구 next to 문서 검사 for the document, sheet and slide windows only", async () => {
  const h = await run([p("본문")]);
  const item = menuItem(h);
  assert.equal(item.querySelector(".md-label").textContent, "접근성 검사");
  assert.equal(item.dataset.kinds, "DOC SHEET SLIDE");
  const tools = Array.from(item.parentNode.children);
  assert.equal(tools[tools.indexOf(item) - 1].dataset.verifyAct, "doc-inspect");
});

test("contrast ratio follows WCAG 2.x and large or bold text asks for 3:1", async () => {
  const c = core(await run([p("본문")]));
  assert.equal(c.contrastRatio([0, 0, 0], [255, 255, 255]).toFixed(2), "21.00");
  assert.equal(c.contrastRatio([119, 119, 119], [255, 255, 255]).toFixed(2), "4.48");
  assert.equal(c.lowContrast("#777777", "#ffffff", 11, false), true, "4.48 is under 4.5");
  assert.equal(c.lowContrast("#777777", "#ffffff", 18, false), false, "large text needs 3");
  assert.equal(c.lowContrast("#777777", "#ffffff", 14, true), false, "14pt bold is large");
  assert.equal(c.lowContrast("red", "#ffffff", 11, false), false, "a color name is not judged");
  assert.deepEqual(c.parseColor("rgb(1, 2, 3)"), [1, 2, 3]);
  assert.equal(c.parseColor("rgba(1, 2, 3, 0.5)"), null);
  assert.equal(c.altProblem("  "), "missing");
  assert.equal(c.altProblem("photo.JPG"), "filename");
  assert.equal(c.altProblem("a cat on a sofa"), null);
  assert.equal(c.isDefaultSheetName("Sheet12"), true);
  assert.equal(c.isDefaultSheetName("시트 3"), true);
  assert.equal(c.isDefaultSheetName("10월 판매액 합계"), false);
  assert.deepEqual([...c.repeatedTitles(["A", "a ", "", "", "B"])], [["a", [0, 1]]]);
  assert.deepEqual(c.firstReadingInversion([{ y: 100, h: 20 }, { y: 10, h: 20 }]), [0, 1]);
  assert.equal(c.firstReadingInversion([{ y: 10, h: 20 }, { y: 100, h: 20 }]), null);
  assert.equal(c.firstReadingInversion([{ y: 10, h: 200 }, { y: 100, h: 20 }]), null, "overlapping boxes are not out of order");
});

test("document: pictures, tables and low contrast text are listed by class with the official rule names", async () => {
  const h = await run([p("본문")]);
  const { editor } = h;
  editor.append(
    el(h, "img", { alt: "" }),
    el(h, "img", { alt: "photo.png" }),
    el(h, "img", { alt: "소파 위의 고양이" }),
  );
  const plain = el(h, "table");
  const tr = el(h, "tr");
  tr.append(el(h, "td", {}, "a"), el(h, "td", {}, "b"));
  plain.append(tr);
  const headed = el(h, "table");
  const hr = el(h, "tr");
  hr.append(el(h, "th", {}, "이름"), el(h, "th", {}, "값"));
  headed.append(hr);
  const merged = el(h, "table", { "data-eo-header-rows": "1" });
  const mr = el(h, "tr");
  mr.append(el(h, "td", { colspan: "2" }, "병합"));
  merged.append(mr);
  const faint = el(h, "span", { style: "color:#aaaaaa" }, "흐린 글자");
  const strong = el(h, "span", { style: "color:#000000" }, "진한 글자");
  const onDark = el(h, "span", { style: "color:#333333; background-color:#222222" }, "어두운 바탕");
  editor.append(plain, headed, merged, faint, strong, onDark);

  await openCheck(h);
  const dialog = byId(h, "a11y-check-dialog");
  assert.equal(dialog.open, true);
  const texts = rowTexts(h);
  const names = core(h).RULES;
  assert.equal(texts.filter((t) => t.includes(names.altText.name)).length, 2, "an empty alt and a file name, not the described picture");
  assert.equal(texts.filter((t) => t.includes(names.tableHeader.name)).length, 1, "only the table without a header row");
  assert.equal(texts.filter((t) => t.includes(names.simpleTable.name)).length, 1, "the merged cell");
  assert.equal(texts.filter((t) => t.includes(names.contrast.name)).length, 2, "the faint text and the dark background");
  assert.match(texts.find((t) => t.includes("흐린 글자")), /대비 2\.3:1/);
  const badges = Array.from(h.document.querySelectorAll("#a11y-check-list .doc-inspect-badge")).map((b) => b.textContent);
  assert.deepEqual(badges, [...badges].sort((a, b) => ["오류", "경고", "팁"].indexOf(a) - ["오류", "경고", "팁"].indexOf(b)), "errors first, then warnings, then tips");
  assert.equal(byId(h, "a11y-check-summary").textContent, "검사 결과 6건 · 오류 3 · 경고 3 · 팁 0");
});

test("a finding shows 추가 정보 with the official reason and the way to fix it, and goes to the object", async () => {
  const h = await run([p("본문")]);
  const img = el(h, "img", { alt: "" });
  h.editor.append(img);
  await openCheck(h);
  h.userClick(rows(h)[0]);
  const detail = byId(h, "a11y-check-detail").textContent;
  assert.ok(detail.includes("이 오류를 해결해야 하는 이유"));
  assert.ok(detail.includes(core(h).RULES.altText.why));
  assert.ok(detail.includes("권장 작업"));
  assert.equal(h.selection.getRangeAt().startContainer, h.editor, "the picture is selected");
  assert.equal(byId(h, "btn-a11y-check-fix").hidden, false, "the document picture has an alternative text dialog");
  assert.equal(byId(h, "btn-a11y-check-fix").textContent, "대체 텍스트 추가");
});

test("the table header fix puts the caret in the table and presses 머리글 행 반복", async () => {
  const h = await run([p("본문")]);
  const table = el(h, "table");
  const tr = el(h, "tr");
  tr.append(el(h, "td", {}, "a"));
  table.append(tr);
  h.editor.append(table);
  await openCheck(h);
  h.userClick(rows(h)[0]);
  const fix = byId(h, "btn-a11y-check-fix");
  assert.equal(fix.hidden, false);
  assert.equal(fix.textContent, "머리글 행 반복");
  h.userClick(fix);
  await flushAsyncTurns(6);
  assert.equal(table.dataset.eoHeaderRows, "1");
});

test("an edit checks again after the debounce and a clean document says so", async () => {
  const h = await run([p("본문")]);
  const img = el(h, "img", { alt: "" });
  h.editor.append(img);
  await openCheck(h);
  assert.equal(rows(h).length, 1);
  img.setAttribute("alt", "설명이 있는 그림");
  h.host.__EASYOFFICE_A11Y_CHECK__.recheck();
  assert.equal(rows(h).length, 0);
  assert.equal(byId(h, "a11y-check-summary").textContent, "문제가 발견되지 않았습니다.");
});

test("document: a long text without any heading is a tip, a short one is not", async () => {
  const h = await run(Array.from({ length: 10 }, (_, i) => p("문단 " + i)));
  await openCheck(h);
  assert.deepEqual(rowTexts(h).map((t) => t.includes(core(h).RULES.headingStyle.name)), [true]);
  h.editor.append(el(h, "h1", {}, "제목"));
  h.host.__EASYOFFICE_A11Y_CHECK__.recheck();
  assert.equal(rows(h).length, 0);
});

test("a hostile document stops at the finding limit and says so", async () => {
  const h = await run([p("본문")]);
  const limit = core(h).LIMITS.findings;
  for (let i = 0; i < limit + 20; i += 1) h.editor.append(el(h, "img", { alt: "" }));
  await openCheck(h);
  assert.equal(rows(h).length, limit);
  assert.ok(byId(h, "a11y-check-summary").textContent.includes("(일부만 표시)"));
});

test("slide: missing and repeated titles, picture alt, table header and merges, contrast and reading order", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-pd463-slide" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SLIDE");
  await flushAsyncTurns(6);
  const deck = h.host.__EASYOFFICE_OFFICE_PRINT__.slideDeckState;
  const base = { x: 0, y: 0, w: 100, h: 50 };
  deck.splice(0, deck.length,
    { title: "", elements: [
      { id: "a", kind: "image", ...base, alt: "" },
      { id: "b", kind: "table", ...base, headerRow: false, merges: [{ r: 0, c: 0, rs: 1, cs: 2 }], rows: [["x"]] },
      { id: "c", kind: "textbox", ...base, text: "흐린", color: "BBBBBB", fontSizePt: 12 },
    ] },
    { title: "같은 제목", elements: [
      { id: "d", kind: "textbox", ...base, y: 300, text: "아래", color: "000000" },
      { id: "e", kind: "textbox", ...base, y: 10, text: "위", color: "000000" },
    ] },
    { title: "같은 제목", elements: [{ id: "f", kind: "shape", ...base, text: "가", fill: "FFFF00", color: "FFFFFF" }] },
  );
  await openCheck(h);
  const names = core(h).RULES;
  const has = (rule, where) => rowTexts(h).some((t) => t.includes(names[rule].name) && t.includes(where));
  assert.ok(has("slideTitle", "슬라이드 1"));
  assert.ok(has("altText", "슬라이드 1"));
  assert.ok(has("tableHeader", "슬라이드 1 표 1"));
  assert.ok(has("simpleTable", "슬라이드 1 표 1"));
  assert.ok(has("contrast", "슬라이드 1 “흐린”"));
  assert.ok(has("readingOrder", "슬라이드 2"));
  assert.ok(has("uniqueTitle", "슬라이드 2") && has("uniqueTitle", "슬라이드 3"));
  assert.ok(has("contrast", "슬라이드 3"), "white text on yellow");
  assert.equal(rowTexts(h).filter((t) => t.includes(names.readingOrder.name)).length, 1);
});

test("sheet: default names, picture alt, tables without a header row, merged cells and cell colors", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-pd463-sheet" });
  await flushAsyncTurns(10);
  switchModule(h.document, "SHEET");
  await flushAsyncTurns(6);
  const opened = [];
  const store = {
    Sheet1: { A1: { value: "흐림", style: { fontColor: "CCCCCC" } }, A2: { value: "ok", style: { fontColor: "000000" } } },
    "10월 판매액 합계": {},
  };
  const layout = {
    imagesOf: (s) => (s === "Sheet1" ? [{ id: "pic-1", name: "그림 1", alt: "" }] : []),
    tablesOf: (s) => (s === "Sheet1" ? [{ name: "표1", range: "A1:B3", header: false }] : []),
    get: (s) => (s === "Sheet1" ? { merges: [{ r1: 2, c1: 1, r2: 2, c2: 3 }] } : null),
  };
  h.host.__EASYOFFICE_SHEET_LAYOUT__ = { ...h.host.__EASYOFFICE_SHEET_LAYOUT__, ...layout };
  const api = h.host.__EASYOFFICE_CREATE_SHEET_A11Y__(
    { sheetDataStore: store, getActiveSheetName: () => "Sheet1", snapshotDomSheetCells: null, switchSheet: async () => {}, selectRange: () => {} },
    { openImageDialog: (id) => opened.push(id) },
  );
  const collector = core(h).createCollector();
  api.collect(collector);
  const report = core(h).buildReport(collector);
  assert.deepEqual(report.items.map((i) => i.rule), ["altText", "tableHeader", "sheetName", "simpleTable", "contrast", "emptySheet"]);
  const alt = report.items.find((i) => i.rule === "altText");
  assert.equal(await api.fixOf(alt).run(), true);
  assert.deepEqual(opened, ["pic-1"]);
  assert.equal(api.fixOf(report.items.find((i) => i.rule === "contrast")), null);
});

test("cost: the document is read with one selector pass and the cell scan stops at its limit", async () => {
  const h = await run([p("본문")]);
  const selectors = [];
  const original = h.editor.querySelectorAll.bind(h.editor);
  h.editor.querySelectorAll = (selector) => {
    selectors.push(selector);
    return original(selector);
  };
  for (let i = 0; i < 300; i += 1) h.editor.append(el(h, "img", { alt: "x" + i }));
  const collector = core(h).createCollector();
  h.host.__EASYOFFICE_A11Y_DOC__.collect(collector, h.editor);
  assert.equal(selectors.length, 1, "one pass over the nodes, whatever the size");

  const { LIMITS } = core(h);
  const cells = {};
  for (let i = 0; i < LIMITS.cells + 50; i += 1) cells["A" + i] = { value: "x", style: { fontColor: "FFFFFF" } };
  const api = h.host.__EASYOFFICE_CREATE_SHEET_A11Y__(
    { sheetDataStore: { 표: cells }, getActiveSheetName: () => "표", snapshotDomSheetCells: null, switchSheet: async () => {}, selectRange: () => {} },
    { openImageDialog: () => true },
  );
  const sheet = core(h).createCollector(LIMITS.cells * 2);
  api.collect(sheet);
  assert.equal(sheet.findings.length, LIMITS.cells, "the cells past the limit are not read");
});
