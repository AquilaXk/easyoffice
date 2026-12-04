import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, rangeOf, p } from "./test-support/doc-run-harness.mjs";

// 그림 목차 삽입·표 업데이트, 항목 표시·색인 삽입·색인 업데이트, 텍스트 줄 바꿈, 현재 단락에서 사용 안 함 and the
// 변경 내용 수락·거부·이전·다음 of the word processor window, with the payload they save (PD-451).

const saved = (h) => h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor);
const select = async (h, range) => {
  h.selection.addRange(range);
  h.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(10);
};
const caretAt = (h, node, offset) => select(h, rangeOf(node, offset, node, offset));
const run = async (h, cmd) => {
  h.userClick(studioItem(h.document, cmd));
  await flushAsyncTurns(8);
};
const byId = (h, id) => h.document.getElementById(id);
const click = async (h, id) => {
  h.userClick(byId(h, id));
  await flushAsyncTurns(8);
};
const change = (h, id, value) => {
  const el = byId(h, id);
  el.value = String(value);
  el.dispatchEvent({ type: "change", target: el, bubbles: true });
};
const feedback = (h) => byId(h, "status-command-feedback").textContent;

// A caption paragraph made the way 캡션 삽입 makes it, under the paragraph `index`.
async function addCaption(h, index, text) {
  await caretAt(h, h.editor.childNodes[index].firstChild, 0);
  await run(h, "insert-caption");
  byId(h, "doc-cap-text").value = text;
  await click(h, "btn-doc-cap-ok");
}

test("the new commands are in the menus of the word processor window", async () => {
  const h = await createRunHarness([p("가")]);
  const labels = {
    "insert-figures": "그림 목차 삽입…",
    "update-figures": "표 업데이트",
    "index-mark": "항목 표시…",
    "index-insert": "색인 삽입…",
    "index-update": "색인 업데이트",
    "layout-text-wrap-break": "텍스트 줄 바꿈",
    "layout-linenumbers-suppress": "현재 단락에서 사용 안 함",
    "review-accept": "변경 내용 수락",
    "review-reject": "변경 내용 거부",
    "review-prev": "이전 변경 내용",
    "review-next": "다음 변경 내용",
  };
  for (const [cmd, label] of Object.entries(labels)) {
    assert.equal(studioItem(h.document, cmd)?.querySelector(".md-label")?.textContent, label, cmd);
  }
});

test("그림 목차 삽입 lists the captions of a label as a TOC \\c field block with links to them, and 표 업데이트 follows the captions", async () => {
  const h = await createRunHarness([p("첫 그림"), p("둘째 그림"), p("끝")]);
  await addCaption(h, 0, "그림 1. 처음");
  await addCaption(h, 2, "그림 2. 다음");
  await caretAt(h, h.editor.lastChild.firstChild, 0);
  await run(h, "insert-figures");
  assert.equal(byId(h, "doc-figures-dialog").open, true);
  assert.equal(byId(h, "doc-fig-label").value, "그림");
  await click(h, "btn-doc-fig-ok");
  const nav = h.editor.querySelector('nav.eo-doc-toc[data-eo-toc-source="captions:그림"]');
  assert.ok(nav, "the list is a block of the captions label");
  assert.deepEqual(Array.from(nav.querySelectorAll("p"), (e) => e.textContent), ["그림 1. 처음", "그림 2. 다음"]);
  const blocks = saved(h);
  const entries = blocks.filter((b) => b.toc === 1);
  assert.equal(entries.length, 2);
  assert.deepEqual(entries[0].tocSource, { kind: "captions", label: "그림" });
  const targets = entries.map((e) => e.runs[0].link);
  const captions = blocks.filter((b) => b.caption === true);
  assert.deepEqual(captions.map((c) => `#_Toc${c.bookmark}`), targets);
  assert.ok(captions.every((c) => c.bookmark >= 1000000));
  // The heading TOC is not this block.
  assert.equal(h.editor.querySelector("nav.eo-doc-toc:not([data-eo-toc-source])"), null);

  // A third caption joins the list at 표 업데이트; a second 그림 목차 replaces the first.
  await addCaption(h, 4, "그림 3. 마지막");
  await run(h, "update-figures");
  assert.equal(h.editor.querySelectorAll('nav[data-eo-toc-source^="captions:"]').length, 1);
  const again = h.editor.querySelector('nav[data-eo-toc-source^="captions:"]');
  assert.equal(again.querySelectorAll("p").length, 3);
  assert.match(feedback(h), /그림 목차 1개 업데이트 완료/);
});

test("그림 목차 삽입 keeps the dialog open when the label has no captions", async () => {
  const h = await createRunHarness([p("본문")]);
  await caretAt(h, h.blocks[0].firstChild, 0);
  await run(h, "insert-figures");
  await click(h, "btn-doc-fig-ok");
  assert.equal(byId(h, "doc-figures-dialog").open, true);
  assert.equal(byId(h, "doc-fig-status").textContent, "캡션 없음");
  assert.equal(h.editor.querySelector("nav"), null);
});

test("an opened table of figures and index keep their blocks apart and show their source", async () => {
  const h = await createRunHarness([p("가")]);
  const open = h.host.__EASYOFFICE_DOC_GEN_LIST__;
  const spec = (tag, children, style, attrs) => ({ t: "el", tag, attrs: attrs || {}, data: {}, style: style || {}, children });
  const block = (toc, tocSource, text) => ({ type: "paragraph", toc, tocSource, runs: [{ text }] });
  const figs = open.navSpec(block(1, { kind: "captions", label: "표" }, "x"), spec);
  const index = open.navSpec(block(1, { kind: "index", columns: 2, rightAlign: true }, "x"), spec);
  assert.equal(figs.attrs["data-eo-toc-source"], "captions:표");
  assert.equal(index.attrs["data-eo-toc-source"], "index:2:1");
  const entry = open.entrySpec(block(1, { kind: "index", columns: 2, rightAlign: true }, "사과\t3"), [{ t: "text", v: "사과\t3" }], spec);
  assert.equal(entry.tag, "p");
  assert.equal(entry.data.eoTabs, "9026:right:dot");
  assert.equal(entry.children[0].t, "text", "an index entry is not a link");
});

// ---- 색인

async function mark(h, node, from, to, main, sub = "") {
  await select(h, rangeOf(node, from, node, to));
  await run(h, "index-mark");
  assert.equal(byId(h, "doc-xe-dialog").open, true);
  byId(h, "doc-xe-main").value = main;
  byId(h, "doc-xe-sub").value = sub;
  await click(h, "btn-doc-xe-mark");
}

test("항목 표시 puts an XE field after the selection and the entry is saved as an empty run", async () => {
  const h = await createRunHarness([p("사과와 배")]);
  const text = h.blocks[0].firstChild;
  await select(h, rangeOf(text, 0, text, 2));
  await run(h, "index-mark");
  assert.equal(byId(h, "doc-xe-main").value, "사과", "the selection is the main entry");
  await click(h, "btn-doc-xe-mark");
  const field = h.editor.querySelector('[data-eo-field-code^="XE"]');
  assert.equal(field.dataset.eoFieldCode, 'XE "사과"');
  assert.equal(field.textContent, "");
  const runs = saved(h)[0].runs;
  assert.ok(runs.some((r) => r.fieldCode === 'XE "사과"' && r.text === ""), JSON.stringify(runs));
});

test("항목 표시 refuses an empty entry, a colon in a level and one the engine would refuse for its length", async () => {
  const h = await createRunHarness([p("가나다")]);
  await caretAt(h, h.blocks[0].firstChild, 1);
  await run(h, "index-mark");
  for (const [main, sub, message] of [["", "", /주 항목을 입력/], ["가:나", "", /콜론/], ["가", "나:다", /콜론/], ["가".repeat(81), "", /너무 깁니다/]]) {
    byId(h, "doc-xe-main").value = main;
    byId(h, "doc-xe-sub").value = sub;
    await click(h, "btn-doc-xe-mark");
    assert.match(byId(h, "doc-xe-status").textContent, message);
  }
  assert.equal(h.editor.querySelectorAll('[data-eo-field-code^="XE"]').length, 0);
});

test("색인 삽입 sorts the marked entries by Korean rules under their first consonant and saves one INDEX block", async () => {
  const h = await createRunHarness([p("바나나 사과 가지 apple 하위"), p("끝")]);
  const text = h.blocks[0].firstChild;
  const words = ["바나나", "사과", "가지", "apple", "하위"];
  let at = 0;
  const marks = [];
  for (const word of words) {
    const from = text.data.indexOf(word, at);
    marks.push([from, from + word.length, word]);
    at = from + word.length;
  }
  // Marking splits the text node, so each mark is made from the end of the paragraph backwards.
  for (const [from, to, word] of marks.reverse()) {
    await mark(h, h.blocks[0].firstChild, from, to, word, word === "하위" ? "아래" : "");
  }
  await caretAt(h, h.editor.lastChild.firstChild, 0);
  await run(h, "index-insert");
  assert.equal(byId(h, "doc-index-dialog").open, true);
  change(h, "doc-idx-cols", 2);
  byId(h, "doc-idx-right").checked = false;
  await click(h, "btn-doc-idx-ok");
  const nav = h.editor.querySelector('nav.eo-doc-toc[data-eo-toc-source^="index:"]');
  assert.equal(nav.dataset.eoTocSource, "index:2:0");
  const lines = Array.from(nav.querySelectorAll("p"), (e) => [e.dataset.eoToc, e.textContent]);
  assert.deepEqual(lines.map(([role, text]) => (role === "10" ? "#" + text : text)), ["#ㄱ", "가지", "#ㅂ", "바나나", "#ㅅ", "사과", "#ㅎ", "하위", "아래", "#A", "apple"]);
  const blocks = saved(h).filter((b) => b.tocSource);
  assert.ok(blocks.every((b) => b.tocSource.kind === "index" && b.tocSource.columns === 2 && b.tocSource.rightAlign === false));
  assert.equal(blocks.filter((b) => b.toc === 10).length, 5);
  assert.equal(blocks.find((b) => b.toc === 2).runs[0].text, "아래");
  // Marks come back in the payload as empty field runs.
  assert.equal(saved(h).flatMap((b) => b.runs ?? []).filter((r) => /^XE /.test(r.fieldCode ?? "")).length, 5);
});

test("색인 삽입 with no marks keeps the dialog open; 색인 업데이트 follows a new mark and an index outside the body marks nothing", async () => {
  const h = await createRunHarness([p("사과 배"), p("끝")]);
  await caretAt(h, h.editor.lastChild.firstChild, 0);
  await run(h, "index-insert");
  await click(h, "btn-doc-idx-ok");
  assert.equal(byId(h, "doc-index-dialog").open, true);
  assert.equal(byId(h, "doc-idx-status").textContent, "색인 항목 없음");
  byId(h, "btn-doc-idx-ok");
  h.userClick(h.document.querySelector("#doc-index-dialog [data-dialog-close]"));
  await run(h, "index-update");
  assert.equal(feedback(h), "색인 없음");
  await mark(h, h.blocks[0].firstChild, 0, 2, "사과");
  await caretAt(h, h.editor.lastChild.firstChild, 0);
  await run(h, "index-insert");
  await click(h, "btn-doc-idx-ok");
  assert.equal(h.editor.querySelectorAll('nav[data-eo-toc-source^="index:"] p[data-eo-toc="1"]').length, 1);
  const textNode = h.blocks[0].childNodes.find((n) => n.nodeType === 3 && n.data.includes("배"));
  await mark(h, textNode, textNode.data.indexOf("배"), textNode.data.length, "배");
  await run(h, "index-update");
  assert.deepEqual(Array.from(h.editor.querySelectorAll('nav[data-eo-toc-source^="index:"] p[data-eo-toc="1"]'), (e) => e.textContent), ["배", "사과"].sort(new Intl.Collator("ko").compare));
});

test("a flood of entry marks is refused and nothing is built", async () => {
  const h = await createRunHarness([p("가")]);
  for (let i = 0; i < 5001; i += 1) {
    const span = h.document.createElement("span");
    span.dataset.eoFieldCode = `XE "항목${i}"`;
    h.editor.firstChild.appendChild(span);
  }
  const result = h.host.__EASYOFFICE_DOC_INDEX__.collectMarks(h.editor);
  assert.equal(result.error, "색인 항목 수 초과");
  assert.equal(h.host.__EASYOFFICE_DOC_INDEX__.applyIndex(h.editor, { columns: 1, rightAlign: true }).error, "색인 항목 수 초과");
  assert.equal(h.editor.querySelector("nav"), null);
});

test("a mark text with a quote or a long Korean entry never makes a field code the engine refuses", async () => {
  const h = await createRunHarness([p("가")]);
  const api = h.host.__EASYOFFICE_DOC_INDEX__;
  assert.equal(api.markCode('따옴표 "안"', "").code, "XE \"따옴표 '안'\"");
  assert.equal(api.markCode("가".repeat(80), "").code.length > 0, true);
  assert.equal(api.markCode("가".repeat(81), "").error, "항목이 너무 깁니다");
  const model = h.host.__EASYOFFICE_DOC_WORD_MODEL__;
  assert.equal(model.isFieldCode(`XE "${"가".repeat(80)}"`), true);
  assert.equal(model.isFieldCode(`XE "${"가".repeat(90)}"`), false, "over 256 bytes the page does not send it");
});

// ---- 줄 번호, 텍스트 줄 바꿈

test("현재 단락에서 사용 안 함 marks the paragraph and a second use gives the numbers back", async () => {
  const h = await createRunHarness([p("가나다"), p("라마바")]);
  await caretAt(h, h.blocks[0].firstChild, 1);
  await run(h, "layout-linenumbers-suppress");
  assert.equal(saved(h)[0].suppressLineNumbers, true);
  assert.equal(saved(h)[1].suppressLineNumbers, undefined);
  await run(h, "layout-linenumbers-suppress");
  assert.equal(saved(h)[0].suppressLineNumbers, undefined);
  assert.match(feedback(h), /다시 켰습니다/);
});

test("텍스트 줄 바꿈 puts a line break at the caret and one at the end of a paragraph keeps its line", async () => {
  const h = await createRunHarness([p("가나다")]);
  await caretAt(h, h.blocks[0].firstChild, 1);
  await run(h, "layout-text-wrap-break");
  assert.equal(h.editor.querySelectorAll("br").length, 1);
  assert.deepEqual(saved(h)[0].runs.map((r) => r.text).join(""), "가\n나다");
  const end = h.editor.firstChild.lastChild;
  await caretAt(h, end, end.data.length);
  await run(h, "layout-text-wrap-break");
  assert.equal(saved(h)[0].runs.map((r) => r.text).join(""), "가\n나다\n");
});

// ---- 변경 내용

function revisionParagraph(h) {
  const doc = h.document;
  const para = h.editor.firstChild;
  para.replaceChildren();
  const make = (tag, id, text) => {
    const el = doc.createElement(tag);
    el.className = tag === "del" ? "eo-rev-del" : "eo-rev-ins";
    Object.assign(el.dataset, { eoRevId: String(id), eoRevAuthor: "나", eoRevDate: "2026-12-05" });
    el.appendChild(doc.createTextNode(text));
    return el;
  };
  const texts = ["앞 ", " 중간 ", " 뒤"].map((t) => doc.createTextNode(t));
  const [one, two, three] = [make("ins", 1, "하나"), make("del", 2, "둘"), make("ins", 3, "셋")];
  for (const node of [texts[0], one, texts[1], two, texts[2], three]) para.appendChild(node);
  return { para, one, two, three, texts };
}

test("수락 and 거부 take the change at the caret, or the changes of the selection, and go on to the next one", async () => {
  const h = await createRunHarness([p("x")]);
  const { para, one, two, three, texts } = revisionParagraph(h);
  await caretAt(h, one.firstChild, 1);
  await run(h, "review-accept");
  assert.equal(para.querySelectorAll("ins[data-eo-rev-id='1']").length, 0, "accepted insertion becomes plain text");
  assert.ok(para.textContent.includes("하나"));
  assert.ok(para.querySelector("del[data-eo-rev-id='2']"), "the others stay");
  await caretAt(h, two.firstChild, 0);
  await run(h, "review-reject");
  assert.equal(para.querySelectorAll("del").length, 0, "a rejected deletion comes back as text");
  assert.ok(para.textContent.includes("둘"));
  // Nothing under the caret: nothing happens and the status line says so.
  await caretAt(h, texts[0], 0);
  await run(h, "review-accept");
  assert.match(feedback(h), /변경 내용을 선택하세요/);
  assert.ok(para.querySelector("ins[data-eo-rev-id='3']"));
  assert.equal(three.parentNode, para);
});

test("이전 and 다음 move the caret from change to change and stop at the ends", async () => {
  const h = await createRunHarness([p("x")]);
  const { one, two, three, texts } = revisionParagraph(h);
  const where = () => h.selection.getRangeAt().startContainer;
  await caretAt(h, texts[0], 0);
  await run(h, "review-next");
  assert.equal(where(), one.firstChild);
  await run(h, "review-next");
  assert.equal(where(), two.firstChild);
  await run(h, "review-next");
  assert.equal(where(), three.firstChild);
  await run(h, "review-next");
  assert.equal(feedback(h), "다음 변경 내용이 없습니다");
  await run(h, "review-prev");
  assert.equal(where(), two.firstChild);
  await run(h, "review-prev");
  await run(h, "review-prev");
  assert.equal(feedback(h), "이전 변경 내용이 없습니다");
});

test("이전 and 다음 from a caret that is an element offset do not skip the change at that offset", async () => {
  const h = await createRunHarness([p("x")]);
  const { para, one, two } = revisionParagraph(h);
  const index = (el) => Array.prototype.indexOf.call(para.childNodes, el);
  const where = () => h.selection.getRangeAt().startContainer;
  // The caret is (paragraph, i) and the child i is the insertion: it is the next change.
  await select(h, rangeOf(para, index(one), para, index(one)));
  await run(h, "review-next");
  assert.equal(where(), one.firstChild);
  // The caret is just after the deletion: it is the previous change.
  await select(h, rangeOf(para, index(two) + 1, para, index(two) + 1));
  await run(h, "review-prev");
  assert.equal(where(), two.firstChild);
  // The caret is just before the deletion: the insertion before it is the previous change.
  await select(h, rangeOf(para, index(two), para, index(two)));
  await run(h, "review-prev");
  assert.equal(where(), one.firstChild);
});

test("an entry mark with switches or an escaped quote is an entry and is saved as it is", async () => {
  const h = await createRunHarness([p("가")]);
  const gen = h.host.__EASYOFFICE_DOC_GEN_LIST__;
  assert.equal(gen.markText('XE "사과" \\b \\i'), "사과");
  assert.equal(gen.markText('XE "a\\"b" \\f "x" \\r "책갈피"'), 'a"b');
  assert.equal(gen.markText('XE "a" garbage'), null);
  assert.equal(gen.markText("INDEX"), null);
  for (const code of ['XE "사과" \\b \\i', 'XE "a\\"b" \\f "x"']) {
    const span = h.document.createElement("span");
    span.dataset.eoFieldCode = code;
    h.editor.firstChild.appendChild(span);
  }
  const marks = h.host.__EASYOFFICE_DOC_INDEX__.collectMarks(h.editor).marks;
  assert.deepEqual(marks.map((m) => m.main), ["사과", 'a"b']);
  const runs = saved(h)[0].runs.filter((r) => r.fieldCode);
  assert.deepEqual(runs.map((r) => r.fieldCode), ['XE "사과" \\b \\i', 'XE "a\\"b" \\f "x"']);
  assert.equal(h.host.__EASYOFFICE_DOC_INDEX__.markCode("a\\b", "").code, 'XE "a\\\\b"');
  assert.equal(gen.markText(h.host.__EASYOFFICE_DOC_INDEX__.markCode("a\\b", "").code), "a\\b");
});

test("the other switches of a block's field stay on its block through open, update and save", async () => {
  const h = await createRunHarness([p("그림"), p("끝")]);
  await addCaption(h, 0, "그림 1. 처음");
  const gen = h.host.__EASYOFFICE_DOC_GEN_LIST__;
  const spec = (tag, children, style, attrs) => ({ t: "el", tag, attrs: attrs || {}, data: {}, style: style || {}, children });
  const nav = gen.navSpec({ toc: 1, tocSource: { kind: "captions", label: "그림", switches: '\\h \\z \\p " "' }, runs: [] }, spec);
  assert.equal(nav.attrs["data-eo-toc-switches"], '\\h \\z \\p " "');
  // A list made from a file keeps them: the update makes it again with the same switches.
  await caretAt(h, h.editor.lastChild.firstChild, 0);
  await run(h, "insert-figures");
  await click(h, "btn-doc-fig-ok");
  const made = h.editor.querySelector('nav[data-eo-toc-source^="captions:"]');
  made.dataset.eoTocSwitches = '\\h \\z \\p " "';
  await run(h, "update-figures");
  const again = h.editor.querySelector('nav[data-eo-toc-source^="captions:"]');
  assert.equal(again.dataset.eoTocSwitches, '\\h \\z \\p " "');
  const entry = saved(h).find((b) => b.toc === 1);
  assert.deepEqual(entry.tocSource, { kind: "captions", label: "그림", switches: '\\h \\z \\p " "' });
});
