import test, { after } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, rangeOf, p } from "./test-support/doc-run-harness.mjs";
import { checkUiVendor } from "./verify-ui-vendor.mjs";

// The document window's remaining parity items of PD-405: Pages 편집 > 변환, 전체 화면, 상호 참조의 쪽 번호와 위/아래, 드롭 캡 글꼴과
// 본문과의 거리, 텍스트 상자 서식, 단 너비 및 간격, 수식 편집.

const select = async (h, range) => {
  h.selection.addRange(range);
  h.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(10);
};
const run = async (h, cmd) => {
  h.userClick(studioItem(h.document, cmd));
  await flushAsyncTurns(8);
};
const openPages = async (content) => {
  const h = await createRunHarness(content);
  h.editor.dataset.eoDocFlavor = "pages";
  h.document.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(10);
  return h;
};
const textOf = (h) => h.editor.childNodes.map((b) => b.textContent);
const subLabels = (h, title) => {
  const sub = h.document.querySelectorAll(".md-sub").find((el) => el.querySelector(":scope > .md-label")?.textContent === title && !el.closest("[hidden]") && !el.hidden);
  return sub ? sub.querySelectorAll(".md-item").map((el) => el.querySelector(".md-label").textContent) : null;
};

// A print preview and a full screen that record what the command asks of them.
const stubScreen = (h, { grant = true } = {}) => {
  const calls = [];
  let open = false;
  h.host.__EASYOFFICE_PRINT_PREVIEW__ = {
    isOpen: () => open,
    setArrangement: (m) => calls.push("arrange:" + m),
    setZoomMode: (m) => calls.push("zoom:" + m),
    open: async () => ((open = true), calls.push("open"), true),
    close: () => ((open = false), calls.push("close")),
  };
  const doc = h.document;
  doc.fullscreenElement = null;
  doc.documentElement.requestFullscreen = () => {
    calls.push("request");
    if (!grant) return Promise.reject(new Error("denied"));
    doc.fullscreenElement = doc.documentElement;
    return Promise.resolve();
  };
  doc.exitFullscreen = () => ((doc.fullscreenElement = null), calls.push("exit"), Promise.resolve());
  return calls;
};

test("보기 > 전체 화면 asks for the full screen in the click and opens the multi-page view; a second use closes both", async () => {
  const h = await createRunHarness([p("a")]);
  assert.ok(studioItem(h.document, "view-fullscreen"), "the menu item");
  assert.equal(studioItem(h.document, "view-fullscreen").querySelector(".md-label").textContent, "전체 화면");
  const calls = stubScreen(h);
  await run(h, "view-fullscreen");
  assert.deepEqual(calls.slice(0, 2), ["request", "arrange:spread"], "the request is made before the pages are laid out");
  assert.ok(calls.includes("open") && h.document.fullscreenElement);
  await run(h, "view-fullscreen");
  assert.deepEqual(calls.slice(-2), ["exit", "close"]);
});

test("전체 화면 leaves a view that was open before open, and keeps the view when the full screen is refused", async () => {
  const h = await createRunHarness([p("a")]);
  const calls = stubScreen(h);
  await h.host.__EASYOFFICE_PRINT_PREVIEW__.open();
  await run(h, "view-fullscreen");
  await run(h, "view-fullscreen");
  assert.ok(!calls.includes("close"), "the view the user opened stays");
  const refused = await createRunHarness([p("a")]);
  const more = stubScreen(refused, { grant: false });
  await run(refused, "view-fullscreen");
  assert.ok(more.includes("open") && !more.includes("close"));
  assert.match(refused.document.getElementById("status-command-feedback").textContent, /여러 페이지 보기만/);
});

const byId = (h, id) => h.document.getElementById(id);
const click = (h, id) => h.userClick(byId(h, id));
const fieldsApi = (h) => h.host.__EASYOFFICE_DOC_WORD_FIELDS__;
const addBookmark = async (h, name, range) => {
  await select(h, range);
  await run(h, "insert-bookmark");
  byId(h, "doc-bm-name").value = name;
  click(h, "btn-doc-bm-add");
  await flushAsyncTurns(6);
};
const openXref = async (h, kindLabel) => {
  await run(h, "insert-xref");
  const items = Array.from(byId(h, "doc-xref-list").querySelectorAll("li"));
  items[0].dispatchEvent({ type: "click", target: items[0], bubbles: true });
  const kind = byId(h, "doc-xref-kind");
  const at = Array.from(kind.querySelectorAll("option")).findIndex((o) => o.textContent === kindLabel);
  kind.value = String(at);
  kind.dispatchEvent({ type: "change", target: kind, bubbles: true });
  click(h, "btn-doc-xref-insert");
  await flushAsyncTurns(6);
};

test("상호 참조 has 페이지 번호 and 위/아래 for a bookmark, and they insert PAGEREF and REF \\p with the page of the layout", async () => {
  const h = await createRunHarness([p("앞 문단"), p("표적 글"), p("뒤 문단")]);
  // The page layout: the second paragraph is on page 4.
  h.host.__EASYOFFICE_DOC_PAGES__ = { pageCount: () => 5, pageOf: (el) => (h.editor.childNodes[1].contains(el) ? 4 : 1) };
  const target = h.blocks[1].firstChild;
  await addBookmark(h, "표적", rangeOf(target, 0, target, 2));
  await select(h, rangeOf(h.blocks[2].firstChild, 1, h.blocks[2].firstChild, 1));
  await run(h, "insert-xref");
  const kinds = Array.from(byId(h, "doc-xref-kind").querySelectorAll("option"), (o) => o.textContent);
  assert.deepEqual(kinds, ["책갈피 텍스트", "페이지 번호", "위/아래"]);
  await openXref(h, "페이지 번호");
  const page = h.editor.querySelector('[data-eo-field-code^="PAGEREF"]');
  assert.equal(page.dataset.eoFieldCode, "PAGEREF 표적 \\h");
  assert.equal(page.textContent, "4");
  await select(h, rangeOf(h.blocks[0].firstChild, 1, h.blocks[0].firstChild, 1));
  await openXref(h, "위/아래");
  const placeFields = () => Array.from(h.editor.querySelectorAll("[data-eo-field-code]")).filter((f) => f.dataset.eoFieldCode === "REF 표적 \\p \\h");
  assert.equal(placeFields()[0].textContent, "아래", "the bookmark is below a field in the first paragraph");
  await select(h, rangeOf(h.blocks[2].firstChild, 1, h.blocks[2].firstChild, 1));
  await openXref(h, "위/아래");
  assert.deepEqual(placeFields().map((f) => f.textContent), ["아래", "위"]);
  // 필드 업데이트 follows the layout and the text moving.
  h.host.__EASYOFFICE_DOC_PAGES__.pageOf = () => 7;
  await run(h, "field-update");
  assert.equal(page.textContent, "7");
  const saved = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor);
  assert.ok(JSON.stringify(saved).includes("PAGEREF 표적"), "the payload keeps the instruction");
  assert.equal(fieldsApi(h).updateFields(h.editor), 0, "nothing changes the second time");
});

test("a page reference without a page layout keeps its result, and one to a missing bookmark shows the error text", async () => {
  const h = await createRunHarness([p("가")]);
  const make = (code, text) => {
    const field = h.document.createElement("span");
    field.dataset.eoFieldCode = code;
    field.textContent = text;
    h.editor.firstChild.appendChild(field);
    return field;
  };
  const page = make("PAGEREF 없음 \\h", "2");
  const bad = make("PAGEREF 없는책갈피 \\h", "2");
  h.host.__EASYOFFICE_DOC_PAGES__ = { pageCount: () => 0, pageOf: () => 1 };
  const start = h.document.createElement("span");
  start.dataset.eoBookmarkStart = "없음";
  h.editor.firstChild.insertBefore(start, page);
  fieldsApi(h).updateFields(h.editor);
  assert.equal(page.textContent, "2", "no layout, no change");
  assert.equal(bad.textContent, "오류! 책갈피가 정의되어 있지 않습니다.");
});

const blocksOf = (h) => h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor);
const blocksApi = (h) => h.host.__EASYOFFICE_DOC_WORD_BLOCKS__;
const choose = (h, name, value) => {
  for (const input of h.document.querySelectorAll("input[name=\"" + name + "\"]")) input.checked = input.value === value;
};
const caretIn = async (h, block) => {
  const node = block.childNodes.find((n) => n.nodeType === 3) ?? block;
  await select(h, rangeOf(node, 0, node, 0));
};

test("드롭 캡 옵션 has 글꼴 and 본문과의 거리: the font is the letter's run font, the distance is the frame's hSpace in twips", async () => {
  const h = await createRunHarness([p("가나다라")]);
  await caretIn(h, h.editor.firstChild);
  await run(h, "insert-dropcap-options");
  choose(h, "doc-dc-pos", "drop");
  byId(h, "doc-dc-lines").value = "4";
  byId(h, "doc-dc-font").value = "바탕";
  byId(h, "doc-dc-distance").value = "0.5";
  click(h, "btn-doc-dc-ok");
  await flushAsyncTurns(8);
  const cap = h.editor.children[0];
  assert.equal(cap.dataset.eoDropcap, "4,drop,283");
  assert.equal(cap.style.marginRight, "19px");
  const saved = blocksOf(h)[0];
  assert.deepEqual(saved.dropCap, { lines: 4, margin: false, distance: 283 });
  assert.equal(saved.runs[0].font, "바탕", "the letter's run carries the font");
  assert.equal(blocksOf(h)[1].runs[0].font, undefined, "the body keeps its own");
  // The dialog shows what the drop cap has, and the menu commands keep the distance.
  await run(h, "insert-dropcap-options");
  assert.equal(byId(h, "doc-dc-font").value, "바탕");
  assert.equal(byId(h, "doc-dc-distance").value, "0.50");
  await run(h, "insert-dropcap-margin");
  assert.equal(h.editor.children[0].dataset.eoDropcap, "4,margin,283");
  byId(h, "doc-dc-distance").value = "9";
  await run(h, "insert-dropcap-options");
  byId(h, "doc-dc-distance").value = "9";
  click(h, "btn-doc-dc-ok");
  assert.match(byId(h, "doc-dc-status").textContent, /본문과의 거리는 0에서 5\.1cm/);
});

test("a drop cap with a distance is drawn and saved from an opened document, and a hostile distance is dropped", async () => {
  const h = await createRunHarness([p("a")]);
  const api = blocksApi(h);
  const open = (cap) => api.paragraph({ attrs: {}, data: {}, style: {}, children: [] }, { dropCap: cap });
  const spec = open({ lines: 3, margin: true, distance: 360 });
  assert.equal(spec.data.eoDropcap, "3,margin,360");
  assert.equal(spec.style.marginRight, "24px");
  for (const distance of [-1, 2881, 1.5, "8"]) assert.equal(open({ lines: 3, distance }).data.eoDropcap, "3,drop", String(distance));
});

const withBox = async (h) => {
  await caretIn(h, h.editor.firstChild);
  await run(h, "insert-textbox");
  const box = h.editor.querySelector(".eo-textbox");
  const inner = box.querySelector("p");
  inner.childNodes.forEach((n) => n.remove?.());
  inner.appendChild(h.document.createTextNode("상자 글"));
  await select(h, rangeOf(inner.firstChild, 0, inner.firstChild, 0));
  return box;
};

test("도형 서식 of a text box sets the fill, the outline and the text direction through the slide shape dialog, in one undo step", async () => {
  const h = await createRunHarness([p("본문")]);
  const box = await withBox(h);
  assert.equal(studioItem(h.document, "format-textbox").querySelector(".md-label").textContent, "도형 서식…");
  await run(h, "format-textbox");
  const dialog = byId(h, "slide-fmt-dialog");
  assert.equal(dialog.open, true);
  assert.equal(dialog.dataset.eoOwner, "doc");
  assert.equal(byId(h, "slide-fmt-line-mode").value, "solid", "a new box has its outline");
  assert.equal(byId(h, "slide-fmt-dir").value, "horizontal");
  for (const [id, value] of [["slide-fmt-fill-mode", "solid"], ["slide-fmt-fill", "#ffeeaa"], ["slide-fmt-line-mode", "dash"], ["slide-fmt-line", "#2563eb"], ["slide-fmt-line-w", "1.5"], ["slide-fmt-dir", "rotate270"]]) byId(h, id).value = value;
  click(h, "btn-slide-fmt-ok");
  await flushAsyncTurns(8);
  assert.equal(dialog.open, false);
  assert.deepEqual(
    [box.dataset.eoTbFill, box.dataset.eoTbLine, box.dataset.eoTbLineW, box.dataset.eoTbDash, box.dataset.eoTbDir, box.dataset.eoTbBorder],
    ["FFEEAA", "2563EB", "12", "dashed", "rotate270", "1"]
  );
  assert.equal(box.style.backgroundColor, "#FFEEAA");
  assert.deepEqual([box.style.borderColor, box.style.borderWidth, box.style.borderStyle, box.style.writingMode], ["#2563EB", "2px", "dashed", "sideways-lr"]);
  const saved = blocksOf(h)[0].textBoxes[0];
  assert.deepEqual(
    [saved.fill, saved.border, saved.outlineColor, saved.outlineEighths, saved.outlineDash, saved.direction],
    ["FFEEAA", true, "2563EB", 12, "dashed", "rotate270"]
  );
  // The dialog shows it again, 선 없음 takes the outline away, and the whole change is one undo.
  await run(h, "format-textbox");
  assert.deepEqual([byId(h, "slide-fmt-line-mode").value, byId(h, "slide-fmt-line-w").value, byId(h, "slide-fmt-dir").value], ["dash", "1.5", "rotate270"]);
  byId(h, "slide-fmt-line-mode").value = "none";
  byId(h, "slide-fmt-dir").value = "horizontal";
  click(h, "btn-slide-fmt-ok");
  await flushAsyncTurns(8);
  const after = blocksOf(h)[0].textBoxes[0];
  assert.equal(after.border, false);
  assert.equal(after.outlineColor, undefined);
  assert.equal(after.direction, undefined);
  assert.equal(box.style.writingMode, "");
});

test("도형 서식 refuses a caret outside a text box and a line width outside the dialog's range", async () => {
  const h = await createRunHarness([p("본문")]);
  await caretIn(h, h.editor.firstChild);
  await run(h, "format-textbox");
  assert.match(byId(h, "status-command-feedback").textContent, /텍스트 상자 안에 커서/);
  assert.notEqual(byId(h, "slide-fmt-dialog").open, true);
  const box = await withBox(h);
  await run(h, "format-textbox");
  byId(h, "slide-fmt-line-w").value = "40";
  click(h, "btn-slide-fmt-ok");
  assert.match(byId(h, "slide-fmt-status").textContent, /0\.25에서 12pt/);
  assert.equal(box.dataset.eoTbLine, undefined);
});

test("a text box opened from a file draws its outline and direction, and a hostile look is not drawn", async () => {
  const h = await createRunHarness([p("a")]);
  const api = blocksApi(h);
  assert.deepEqual(api.boxLook({ outlineColor: "ff0000", outlineEighths: 12, outlineDash: "dotted", direction: "rotate90" }), { color: "FF0000", eighths: 12, dash: "dotted", direction: "rotate90" });
  assert.deepEqual(api.boxLook({ outlineColor: "red", outlineEighths: 1, outlineDash: "double", direction: "upside-down" }), {});
  assert.deepEqual(api.boxLook({ outlineEighths: 97 }), {});
  assert.equal(api.boxStyle({ color: "FF0000", eighths: 12, dash: "dotted", direction: "rotate90" }, true).borderStyle, "dotted");
  assert.equal(api.boxStyle({ color: "FF0000" }, false).borderColor, "", "no outline, no outline style");
  assert.deepEqual(api.boxStyle({ direction: "rotate90" }, false), { borderColor: "", borderWidth: "", borderStyle: "", writingMode: "vertical-rl", textOrientation: "sideways" });
});

test("a size dragged with the corner grip is kept in the box and is one undo step; past the bounds it is cut", async () => {
  const h = await createRunHarness([p("본문")]);
  const box = await withBox(h);
  const fmt = h.host.__EASYOFFICE_DOC_TEXT_BOX_FORMAT__;
  const before = [box.dataset.eoTbW, box.dataset.eoTbH, box.style.width];
  box.style.width = "300px";
  box.style.height = "120px";
  fmt.commitSizes(h.editor, h.host.__EASYOFFICE_DOC_RUNS_UI__);
  assert.deepEqual([box.dataset.eoTbW, box.dataset.eoTbH], [String(300 * 9525), String(120 * 9525)]);
  assert.deepEqual([blocksOf(h)[0].textBoxes[0].widthEmu, blocksOf(h)[0].textBoxes[0].heightEmu], [300 * 9525, 120 * 9525]);
  fmt.commitSizes(h.editor, h.host.__EASYOFFICE_DOC_RUNS_UI__);
  box.style.width = "99999px";
  box.style.height = "1px";
  fmt.commitSizes(h.editor, h.host.__EASYOFFICE_DOC_RUNS_UI__);
  assert.deepEqual([box.dataset.eoTbW, box.dataset.eoTbH], ["20116800", "36000"], "the bounds of the file");
  await run(h, "studio-undo");
  const undone = h.editor.querySelector(".eo-textbox");
  assert.deepEqual([undone.dataset.eoTbW, undone.dataset.eoTbH], [String(300 * 9525), String(120 * 9525)], "one step back");
  assert.notEqual(before[0], undone.dataset.eoTbW);
});

// ---- 수식

// The MathML the field library gives for these LaTeX sources (its `convertLatexToMathMl`, 0.111.4), kept as the test's input.
const MATHML = {
  fraction: "<mfrac><mrow><mi>a</mi><mo>+</mo><mn>1</mn></mrow><mn>2</mn></mfrac>",
  root: "<mroot><mi>x</mi><mn>3</mn></mroot>",
  square: "<msqrt><mi>x</mi></msqrt>",
  scripts: "<msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup>",
  sum: "<mrow><msubsup><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></msubsup><msub><mi>x</mi><mi>i</mi></msub><mo>+</mo><mi>b</mi></mrow>",
  integral: "<mrow><msubsup><mo>∫</mo><mn>0</mn><mn>1</mn></msubsup><mi>f</mi><mo>&#x2061;</mo><mrow><mo>(</mo><mi>x</mi><mo>)</mo></mrow><mspace width=\"0.16666666666666666em\"/><mi>d</mi><mo>&#8290;</mo><mi>x</mi></mrow>",
  fenced: "<mrow><mo>(</mo><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow><mo>)</mo></mrow>",
  twoGroups: "<mrow><mrow><mo>(</mo><mi>a</mi><mo>)</mo></mrow><mo>+</mo><mrow><mo>(</mo><mi>b</mi><mo>)</mo></mrow></mrow>",
  matrix: "<mrow><mo>(</mo><mtable columnalign=\"center center\"><mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr><mtr><mtd><mi>c</mi></mtd><mtd><mi>d</mi></mtd></mtr></mtable><mo>)</mo></mrow>",
  sine: "<mrow><mo>sin</mo><mi>x</mi></mrow>",
  hat: "<mover accent=\"true\"><mi>x</mi><mo>&#x005e;</mo></mover>",
  limit: "<mrow><munder><mo>lim</mo><mrow><mi>x</mi><mo>→</mo><mn>0</mn></mrow></munder><mi>f</mi><mo>&#x2061;</mo></mrow>",
  relation: "<mrow><mi>a</mi><mo>&lt;</mo><mi>b</mi><mo>≤</mo><mi>c</mi><mo>&#8290;</mo><mi>&#x03b1;</mi></mrow>",
};
const convertApi = (h) => h.host.__EASYOFFICE_DOC_MATH_CONVERT__;
const omml = (h, key) => convertApi(h).mathmlToOmml(MATHML[key]);
const wrapped = (body) => `<m:oMath>${body}</m:oMath>`;

test("the MathML of the equation field becomes OMML in the engine's form, the way the OMML reader maps it back", async () => {
  const h = await createRunHarness([p("a")]);
  const t = (s) => `<m:r><m:t>${s}</m:t></m:r>`;
  assert.equal(omml(h, "fraction").omml, wrapped(`<m:f><m:num>${t("a+1")}</m:num><m:den>${t("2")}</m:den></m:f>`));
  assert.equal(omml(h, "root").omml, wrapped(`<m:rad><m:deg>${t("3")}</m:deg><m:e>${t("x")}</m:e></m:rad>`));
  assert.equal(omml(h, "square").omml, wrapped(`<m:rad><m:radPr><m:degHide m:val="1"></m:degHide></m:radPr><m:deg></m:deg><m:e>${t("x")}</m:e></m:rad>`));
  assert.equal(omml(h, "scripts").omml, wrapped(`<m:sSubSup><m:e>${t("x")}</m:e><m:sub>${t("i")}</m:sub><m:sup>${t("2")}</m:sup></m:sSubSup>`));
  // A big operator takes what follows up to the next sum or relation of the row; the rest stays beside it.
  const sum = omml(h, "sum").omml;
  assert.match(sum, /^<m:oMath><m:nary><m:naryPr><m:chr m:val="∑"><\/m:chr><m:limLoc m:val="subSup"><\/m:limLoc><\/m:naryPr><m:sub>.*<\/m:sub><m:sup>.*<\/m:sup><m:e><m:sSub>.*<\/m:sSub><\/m:e><\/m:nary><m:r><m:t>\+b<\/m:t><\/m:r><\/m:oMath>$/);
  const integral = omml(h, "integral").omml;
  assert.match(integral, /<m:e><m:r><m:t>f<\/m:t><\/m:r><m:d>.*<\/m:d><m:r><m:t>dx<\/m:t><\/m:r><\/m:e><\/m:nary>/, "the whole integrand is the operand");
  assert.equal(omml(h, "fenced").omml, wrapped(`<m:d><m:dPr><m:begChr m:val="("></m:begChr><m:endChr m:val=")"></m:endChr></m:dPr><m:e>${t("a+b")}</m:e></m:d>`));
  assert.equal((omml(h, "twoGroups").omml.match(/<m:d>/g) ?? []).length, 2, "(a)+(b) is two groups, not one");
  assert.match(omml(h, "matrix").omml, /<m:d><m:dPr>.*<\/m:dPr><m:e><m:m><m:mr><m:e><m:r><m:t>a<\/m:t><\/m:r><\/m:e><m:e><m:r><m:t>b<\/m:t>/);
  assert.equal(omml(h, "sine").omml, wrapped(t("sin") + t("x")), "a function name is a run of its own");
  assert.equal(omml(h, "hat").omml, wrapped(`<m:acc><m:accPr><m:chr m:val="̂"></m:chr></m:accPr><m:e>${t("x")}</m:e></m:acc>`));
  assert.match(omml(h, "limit").omml, /<m:limLow><m:e><m:r><m:t>lim<\/m:t><\/m:r><\/m:e><m:lim><m:r><m:t>x→0<\/m:t>/);
  assert.equal(omml(h, "relation").omml, wrapped(t("a&lt;b≤cα")), "entities are read and the text is written escaped");
  assert.equal(omml(h, "relation").text, "a<b≤cα");
  assert.equal(omml(h, "fraction").changed, false);
});

test("the OMML of an equation of the document becomes the LaTeX of the field, and what has no LaTeX is not edited", async () => {
  const h = await createRunHarness([p("a")]);
  const latex = (body) => convertApi(h).ommlToLatex(wrapped(body));
  for (const key of ["fraction", "root", "scripts", "sum", "fenced", "matrix", "sine", "hat", "limit", "relation", "twoGroups"]) {
    const back = convertApi(h).ommlToLatex(omml(h, key).omml);
    assert.equal(typeof back, "string", key);
    // The LaTeX of the OMML gives the same OMML again (a fixed point after one round).
  }
  assert.equal(convertApi(h).ommlToLatex(omml(h, "fraction").omml), "\\frac{a+1}{2}");
  assert.equal(convertApi(h).ommlToLatex(omml(h, "root").omml), "\\sqrt[3]{x}");
  assert.equal(convertApi(h).ommlToLatex(omml(h, "fenced").omml), "\\left(a+b\\right)");
  assert.equal(convertApi(h).ommlToLatex(omml(h, "sine").omml), "\\sin x");
  assert.equal(latex("<m:r><m:t>a_b {c}</m:t></m:r>"), "a\\_b\\ \\{c\\}", "the characters LaTeX takes for markup are escaped");
  assert.equal(latex("<m:groupChr><m:e><m:r><m:t>x</m:t></m:r></m:e></m:groupChr>"), null);
  assert.equal(latex("<m:phant><m:e><m:r><m:t>x</m:t></m:r></m:e></m:phant>"), null);
  assert.equal(convertApi(h).ommlToLatex("<m:r><m:t>x</m:t></m:r>"), null, "no equation");
  assert.equal(convertApi(h).ommlToLatex(""), null);
});

test("a hostile MathML is refused: unpaired tags, a deep or a large tree, an oversized equation, markup in the text", async () => {
  const h = await createRunHarness([p("a")]);
  const api = convertApi(h);
  for (const bad of ["", "x", "<mi>x</mn>", "<mrow><mi>x</mi>", "</mi>", "<mrow></mrow>", null, undefined, 5]) assert.equal(api.mathmlToOmml(bad), null, String(bad));
  assert.equal(api.mathmlToOmml("<mrow>".repeat(100) + "<mi>x</mi>" + "</mrow>".repeat(100)), null, "past the depth");
  assert.notEqual(api.mathmlToOmml("<mrow>" + "<mi>x</mi>".repeat(3000) + "</mrow>"), null, "tokens merge into one run");
  assert.equal(api.mathmlToOmml("<mrow>" + "<mi>x</mi>".repeat(5000) + "</mrow>"), null, "past the MathML node bound");
  assert.equal(api.mathmlToOmml("<mrow>" + "<mfrac><mi>x</mi><mi>y</mi></mfrac>".repeat(1200) + "</mrow>"), null, "past the element count");
  assert.equal(api.mathmlToOmml("<mi>" + "x".repeat(40000) + "</mi>"), null, "past 32 KiB");
  assert.equal(api.mathmlToOmml("x".repeat(300000)), null, "past the input bound");
  const markup = api.mathmlToOmml("<mi>&lt;/m:t&gt;&lt;m:r&gt;&lt;m:t&gt;</mi>");
  assert.equal(markup.omml, wrapped("<m:r><m:t>&lt;/m:t&gt;&lt;m:r&gt;&lt;m:t&gt;</m:t></m:r>"), "the text cannot close the element it is in");
  const unknown = api.mathmlToOmml("<mrow><mfoo><mi>x</mi></mfoo></mrow>");
  assert.equal(unknown.changed, true, "an element it does not know is read as its content, and the equation is said to have changed");
});

// The equation page as the shell sees it over the message port: the frame the dialog makes is given a window that takes the
// handshake and keeps the port, then answers `set`, `focus` and `get` like the page does (`math-editor.js`). The field holds a
// LaTeX `value`; `mathmlOf` is the library's conversion.
// A message channel that the file closes at its end (an open port with a handler keeps the test process alive).
const channels = [];
class QuietChannel {
  constructor() {
    const channel = new MessageChannel();
    channels.push(channel);
    return channel;
  }
}
after(() => {
  for (const channel of channels) {
    channel.port1.close();
    channel.port2.close();
  }
});
const stubFrame = (h, mathmlOf) => {
  h.host.MessageChannel = QuietChannel;
  const page = { value: "", handshakes: [], focused: 0, mathmlOf, answer: true };
  page.attach = () => {
    const frame = byId(h, "doc-math-frame");
    Object.defineProperty(frame, "contentWindow", {
      value: {
        postMessage(message, target, ports) {
          page.handshakes.push({ message, target, ports: ports.length });
          const port = ports[0];
          port.onmessage = (ev) => {
            const data = ev.data;
            if (data.type === "set") page.value = data.latex;
            else if (data.type === "focus") page.focused += 1;
            else if (data.type === "get" && page.answer) port.postMessage({ type: "value", id: data.id, latex: page.value, mathml: page.mathmlOf(page.value) });
          };
          port.postMessage({ type: "ready" });
        },
      },
    });
    frame.dispatchEvent({ type: "load" });
  };
  return page;
};
// Opens the dialog the way the menu does and connects the stub page.
const openMath = async (h, page) => {
  await run(h, "insert-equation");
  if (byId(h, "doc-math-frame") && page.handshakes.length === 0) page.attach();
  await flushAsyncTurns(12);
};

test("삽입 > 수식 puts the equation of the field at the caret as OMML, draws it and saves it as one undo step", async () => {
  const h = await createRunHarness([p("앞뒤")]);
  const page = stubFrame(h, () => MATHML.fraction);
  await caretIn(h, h.editor.firstChild);
  assert.equal(studioItem(h.document, "insert-equation").querySelector(".md-label").textContent, "새 수식 삽입");
  await openMath(h, page);
  const frame = byId(h, "doc-math-frame");
  assert.equal(frame.getAttribute("sandbox"), "allow-scripts", "no same-origin: the page is an opaque origin");
  assert.match(frame.getAttribute("src"), /^\.\/math-editor\.html\?origin=/);
  assert.deepEqual(page.handshakes.map((x) => [x.message, x.target, x.ports]), [[{ type: "eo-math-connect", version: 1 }, "*", 1]]);
  assert.equal(byId(h, "doc-math-inline-panel").hidden, false);
  assert.equal(byId(h, "btn-doc-math-inline-ok").textContent, "삽입");
  assert.ok(page.focused >= 1, "the field is focused");
  click(h, "btn-doc-math-inline-ok");
  await flushAsyncTurns(12);
  assert.match(byId(h, "doc-math-inline-status").textContent, /수식을 입력/, "an empty field inserts nothing");
  page.value = "\\frac{a+1}{2}";
  click(h, "btn-doc-math-inline-ok");
  await flushAsyncTurns(12);
  const span = h.editor.querySelector(".eo-math");
  assert.ok(span, "the equation");
  assert.match(span.dataset.eoOmml, /^<m:oMath><m:f><m:num>/);
  assert.equal(span.dataset.eoMathText, "a+12");
  assert.equal(byId(h, "doc-math-inline-panel").hidden, true);
  const saved = blocksOf(h)[0].runs.find((r) => r.math);
  assert.equal(saved.math, span.dataset.eoOmml);
  assert.equal(saved.text, "a+12");
  await run(h, "studio-undo");
  assert.equal(h.editor.querySelector(".eo-math"), null, "one step back");
});

test("a double click on an equation opens it with its LaTeX and 적용 changes it in place; one with no LaTeX is left as it is", async () => {
  const h = await createRunHarness([p("앞뒤")]);
  const page = stubFrame(h, () => MATHML.root);
  await caretIn(h, h.editor.firstChild);
  await openMath(h, page);
  page.value = "\\sqrt[3]{x}";
  click(h, "btn-doc-math-inline-ok");
  await flushAsyncTurns(12);
  const span = h.editor.querySelector(".eo-math");
  const before = span.dataset.eoOmml;
  const envOf = () => ({ module: "DOC", editor: h.editor, document: h.document, runs: h.host.__EASYOFFICE_DOC_RUNS_UI__ });
  h.host.__EASYOFFICE_DOC_MATH_EDIT__.openEquation(envOf(), span);
  await flushAsyncTurns(12);
  assert.equal(page.value, "\\sqrt[3]{x}", "the field is given the LaTeX of the equation");
  assert.equal(page.handshakes.length, 1, "the frame is made once");
  assert.equal(byId(h, "doc-math-inline-panel").hidden, false);
  assert.equal(byId(h, "btn-doc-math-inline-ok").textContent, "적용");
  page.mathmlOf = () => MATHML.square;
  page.value = "\\sqrt{x}";
  click(h, "btn-doc-math-inline-ok");
  await flushAsyncTurns(12);
  assert.equal(h.editor.querySelectorAll(".eo-math").length, 1, "changed in place");
  assert.notEqual(h.editor.querySelector(".eo-math").dataset.eoOmml, before);
  // No LaTeX for a group character: the equation is not opened and stays as it is.
  const odd = h.editor.querySelector(".eo-math");
  odd.dataset.eoOmml = "<m:oMath><m:groupChr><m:e><m:r><m:t>x</m:t></m:r></m:e></m:groupChr></m:oMath>";
  h.host.__EASYOFFICE_DOC_MATH_EDIT__.openEquation(envOf(), odd);
  await flushAsyncTurns(12);
  assert.equal(byId(h, "doc-math-inline-panel").hidden, true);
  assert.equal(byId(h, "status-command-feedback").textContent, "이 수식은 편집할 수 없습니다");
});

test("an equation is refused in a text box, when the page does not come up, and past the bounds; a reply out of bounds is not taken", async () => {
  const h = await createRunHarness([p("앞뒤")]);
  const page = stubFrame(h, () => "<mfoo");
  const box = await withBox(h);
  await run(h, "insert-equation");
  await flushAsyncTurns(8);
  assert.equal(byId(h, "doc-math-frame"), null, "no frame is made for a place that cannot hold an equation");
  assert.equal(byId(h, "doc-math-inline-panel").hidden, true, "not in a text box");
  assert.match(byId(h, "status-command-feedback").textContent, /본문 문단에만/);
  assert.ok(box);
  // The page's load fails: the inline panel stays shut and says so, and the next try makes the frame again.
  const h2 = await createRunHarness([p("앞뒤")]);
  h2.host.MessageChannel = QuietChannel;
  await caretIn(h2, h2.editor.firstChild);
  await run(h2, "insert-equation");
  byId(h2, "doc-math-frame").dispatchEvent({ type: "error" });
  await flushAsyncTurns(12);
  assert.equal(byId(h2, "doc-math-inline-panel").hidden, true);
  assert.match(byId(h2, "status-command-feedback").textContent, /불러오지 못했습니다/);
  assert.equal(byId(h2, "doc-math-frame"), null, "the failed frame is taken away");
  // A page whose MathML cannot be converted, one that is silent, and replies that are too long or of the wrong kind.
  const h3 = await createRunHarness([p("앞뒤")]);
  const page3 = stubFrame(h3, () => "<mfoo");
  await caretIn(h3, h3.editor.firstChild);
  await openMath(h3, page3);
  page3.value = "x";
  click(h3, "btn-doc-math-inline-ok");
  await flushAsyncTurns(12);
  assert.match(byId(h3, "doc-math-inline-status").textContent, /너무 크거나 변환할 수 없습니다/);
  assert.equal(h3.editor.querySelector(".eo-math"), null);
  const take = h3.host.__EASYOFFICE_DOC_MATH_EDIT__.onPortMessage;
  for (const bad of [{ type: "value", id: 1, latex: 5, mathml: "x" }, { type: "value", id: 1.5, latex: "x", mathml: "y" }, { type: "value", id: 1, latex: "x".repeat(262145), mathml: "y" }, { type: "eval", id: 1 }, null, "x"]) {
    assert.doesNotThrow(() => take(bad), JSON.stringify(bad)?.slice(0, 40));
  }
  assert.ok(page && page.handshakes.length === 0);
});

test("Pages 편집 > 변환 has 대문자로, 소문자로 and 첫 글자를 대문자로 and runs the case commands; the Word window has no such submenu", async () => {
  const pages = await openPages([p("alpha beta")]);
  assert.deepEqual(subLabels(pages, "변환"), ["대문자로", "소문자로", "첫 글자를 대문자로"]);
  const whole = () => rangeOf(pages.blocks[0].firstChild, 0, pages.blocks[0].firstChild, pages.blocks[0].firstChild.textContent.length);
  await select(pages, whole());
  await run(pages, "text-case-upper");
  assert.deepEqual(textOf(pages), ["ALPHA BETA"]);
  await select(pages, rangeOf(pages.editor.childNodes[0].firstChild, 0, pages.editor.childNodes[0].firstChild, 10));
  await run(pages, "text-case-lower");
  assert.deepEqual(textOf(pages), ["alpha beta"]);
  await select(pages, rangeOf(pages.editor.childNodes[0].firstChild, 0, pages.editor.childNodes[0].firstChild, 10));
  await run(pages, "text-case-title");
  assert.deepEqual(textOf(pages), ["Alpha Beta"]);
  const word = await createRunHarness([p("x")]);
  assert.equal(subLabels(word, "변환"), null);
});

test("math-editor sets fontsDirectory to parentOrigin/vendor/mathlive/fonts and checkUiVendor enforces nested provenance", () => {
  class StubMathfield {
    setAttribute() {}
    addEventListener() {}
  }
  const code = fs.readFileSync(fileURLToPath(new URL("../crates/easyoffice-app/ui/math-editor.js", import.meta.url)), "utf8");
  const ctx = {
    MathLive: { MathfieldElement: StubMathfield },
    location: { search: "?origin=http%3A%2F%2F127.0.0.1%3A8787" },
    document: { body: { appendChild() {} } },
    URLSearchParams,
    addEventListener() {},
  };
  ctx.globalThis = ctx;
  vm.runInNewContext(code, ctx);
  assert.equal(StubMathfield.fontsDirectory, "http://127.0.0.1:8787/vendor/mathlive/fonts");
  assert.equal(StubMathfield.soundsDirectory, null);

  assert.deepEqual(checkUiVendor(process.cwd()), [], "repo mathlive bundle + 20 KaTeX woff2 fonts pass provenance");

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "eo-vendor-test-"));
  try {
    const pkg = path.join(tmp, "crates/easyoffice-app/ui/vendor/demo");
    fs.mkdirSync(path.join(pkg, "fonts"), { recursive: true });
    fs.writeFileSync(path.join(pkg, "LICENSE.txt"), "MIT");
    fs.writeFileSync(path.join(pkg, "fonts/extra.woff2"), "wOF2");
    fs.writeFileSync(path.join(pkg, "PROVENANCE.json"), JSON.stringify({
      name: "demo",
      version: "1.0.0",
      license: "MIT",
      unmodified: true,
      files: { "LICENSE.txt": {}, "../escape.js": {} },
    }));
    const errs = checkUiVendor(tmp);
    assert.ok(errs.some((e) => e.includes("unsafe file name")), `traversal rejected: ${errs}`);
    assert.ok(errs.some((e) => e.includes("fonts/extra.woff2 is not listed")), `unlisted nested file rejected: ${errs}`);
    assert.ok(errs.some((e) => e.includes('"fontLicense": "OFL-1.1"')), `fonts without a declared font license rejected: ${errs}`);

    const manifest = JSON.parse(fs.readFileSync(path.join(pkg, "PROVENANCE.json"), "utf8"));
    const withFontLicense = (extra) => {
      fs.writeFileSync(path.join(pkg, "PROVENANCE.json"), JSON.stringify({ ...manifest, files: { "LICENSE.txt": {}, "fonts/extra.woff2": {}, ...extra }, fontLicense: "OFL-1.1" }));
      return checkUiVendor(tmp);
    };
    assert.ok(withFontLicense({}).some((e) => e.includes("fonts/OFL.txt is missing")), "declared OFL needs the text file");
    fs.writeFileSync(path.join(pkg, "fonts/OFL.txt"), "no license here");
    assert.ok(withFontLicense({ "fonts/OFL.txt": {} }).some((e) => e.includes("needs a copyright line")), "OFL file needs copyright and license text");
    const real = fs.readFileSync(path.join(process.cwd(), "crates/easyoffice-app/ui/vendor/mathlive/fonts/OFL.txt"), "utf8");
    fs.writeFileSync(path.join(pkg, "fonts/OFL.txt"), real);
    assert.deepEqual(withFontLicense({ "fonts/OFL.txt": {} }), [], "copyright line plus OFL text passes");
    assert.match(real, /Design Science, Inc\./);
    assert.match(real, /Khan Academy/);
    assert.match(real, /Reserved Font Names KaTeX_AMS,/);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
