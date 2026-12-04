import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { build, createSelection, p, rangeOf } from "./test-support/doc-run-harness.mjs";

// 참조 ▸ 각주 ▸ 다음 각주·이전 각주·다음 미주·이전 미주·메모 표시 and 참조 ▸ 목차 ▸ 텍스트 추가 (PD-446).

async function openDoc() {
  const selection = createSelection();
  const h = await createWorkspaceHarness({ selection, search: "?module=DOC&win=w-pd446-notes-" + Math.random().toString(36).slice(2) });
  await flushAsyncTurns(10);
  const { document, userClick } = h;
  const editor = document.getElementById("doc-editor");
  const api = document.defaultView.__EASYOFFICE_DOC_NOTES_API__;
  editor.replaceChildren();
  return { selection, document, editor, api, userClick, run: async (cmd) => { userClick(studioItem(document, cmd)); await flushAsyncTurns(8); } };
}

const feedback = (d) => d.document.getElementById("status-command-feedback").textContent;

// Three paragraphs; a footnote after the 2nd and 5th characters of the first two and an endnote in the third.
async function withNotes() {
  const d = await openDoc();
  const [p1, p2, p3] = [p("첫째 문단 본문"), p("둘째 문단 본문"), p("셋째 문단 본문")].map((spec) => build(d.document, d.editor, spec));
  d.selection.addRange(rangeOf(p2.firstChild, 5, p2.firstChild, 5));
  d.api.insertNote("footnote", "둘째 각주");
  d.selection.addRange(rangeOf(p1.firstChild, 5, p1.firstChild, 5));
  d.api.insertNote("footnote", "첫째 각주");
  d.selection.addRange(rangeOf(p3.firstChild, 2, p3.firstChild, 2));
  d.api.insertNote("endnote", "끝 미주");
  await flushAsyncTurns(6);
  const refs = (kind) => Array.from(d.editor.querySelectorAll(`sup.eo-note-ref[data-eo-note-kind="${kind}"]`));
  return { ...d, p1, p2, p3, foot: refs("footnote"), end: refs("endnote") };
}

const caretAfter = (d, ref) => {
  const range = d.selection.getRangeAt(0);
  const idx = Array.prototype.indexOf.call(ref.parentElement.childNodes, ref) + 1;
  return range.collapsed && range.startContainer === ref.parentElement && range.startOffset === idx;
};

test("다음 각주 and 이전 각주 move the caret just after the next or previous footnote reference", async () => {
  const d = await withNotes();
  assert.equal(d.foot.length, 2);
  d.selection.addRange(rangeOf(d.p1.firstChild, 0, d.p1.firstChild, 0));
  await d.run("note-next-footnote");
  assert.ok(caretAfter(d, d.foot[0]), "from the start to the first");
  assert.equal(feedback(d), "다음 각주");
  await d.run("note-next-footnote");
  assert.ok(caretAfter(d, d.foot[1]), "and on to the second");
  await d.run("note-next-footnote");
  assert.ok(caretAfter(d, d.foot[1]), "there is no third: the caret stays");
  assert.equal(feedback(d), "다음 각주가 없습니다");
  await d.run("note-prev-footnote");
  assert.ok(caretAfter(d, d.foot[0]), "just behind the second, the previous is the first");
  assert.equal(feedback(d), "이전 각주");
  await d.run("note-prev-footnote");
  assert.equal(feedback(d), "이전 각주가 없습니다");
  assert.ok(caretAfter(d, d.foot[0]));
});

test("다음 미주 and 이전 미주 go by the endnotes only", async () => {
  const d = await withNotes();
  d.selection.addRange(rangeOf(d.p1.firstChild, 0, d.p1.firstChild, 0));
  await d.run("note-next-endnote");
  assert.ok(caretAfter(d, d.end[0]));
  assert.equal(feedback(d), "다음 미주");
  await d.run("note-next-endnote");
  assert.equal(feedback(d), "다음 미주가 없습니다");
  d.selection.addRange(rangeOf(d.p3.lastChild, 1, d.p3.lastChild, 1));
  await d.run("note-prev-endnote");
  assert.ok(caretAfter(d, d.end[0]));
});

test("from inside a note the next footnote is the one after that note's reference", async () => {
  const d = await withNotes();
  const body = d.editor.querySelector('section[data-eo-notes="footnote"] .eo-doc-note-item .eo-doc-note-body');
  d.selection.addRange(rangeOf(body.firstChild, 1, body.firstChild, 1));
  await d.run("note-next-footnote");
  assert.ok(caretAfter(d, d.foot[1]));
  d.selection.addRange(rangeOf(body.firstChild, 1, body.firstChild, 1));
  await d.run("note-prev-footnote");
  assert.equal(feedback(d), "이전 각주가 없습니다", "the first note has none before it");
});

test("a document with no note says so", async () => {
  const d = await openDoc();
  build(d.document, d.editor, p("본문뿐"));
  d.selection.removeAllRanges();
  await d.run("note-next-footnote");
  assert.equal(feedback(d), "다음 각주가 없습니다");
  await d.run("note-prev-endnote");
  assert.equal(feedback(d), "이전 미주가 없습니다");
  await d.run("note-show");
  assert.equal(feedback(d), "각주와 미주가 없습니다");
});

test("메모 표시 goes from the reference to the text of the note and back, and from elsewhere to the first note", async () => {
  const d = await withNotes();
  const bodyOf = (ref) => d.editor.querySelector(`section[data-eo-notes="${ref.dataset.eoNoteKind}"] .eo-doc-note-item[data-eo-note-id="${ref.dataset.eoNoteId}"] .eo-doc-note-body`);
  d.selection.addRange(rangeOf(d.p3.firstChild, 0, d.p3.firstChild, 0));
  await d.run("note-show");
  assert.ok(bodyOf(d.foot[0]).contains(d.selection.getRangeAt(0).startContainer), "elsewhere: the text of the first footnote");
  await d.run("note-show");
  assert.ok(caretAfter(d, d.foot[0]), "in the text: back to its reference");
  d.selection.addRange(rangeOf(d.foot[1].parentElement, Array.prototype.indexOf.call(d.foot[1].parentElement.childNodes, d.foot[1]), d.foot[1].parentElement, Array.prototype.indexOf.call(d.foot[1].parentElement.childNodes, d.foot[1])));
  await d.run("note-show");
  assert.ok(bodyOf(d.foot[1]).contains(d.selection.getRangeAt(0).startContainer), "at a reference: its own text");
});

test("the notes menu names the commands as the reference tab does", async () => {
  const d = await openDoc();
  const labels = (cmd) => studioItem(d.document, cmd)?.querySelector(".md-label")?.textContent;
  assert.deepEqual(
    ["note-next-footnote", "note-prev-footnote", "note-next-endnote", "note-prev-endnote", "note-show"].map(labels),
    ["다음 각주", "이전 각주", "다음 미주", "이전 미주", "메모 표시"],
  );
  assert.deepEqual(["toc-add-level-0", "toc-add-level-1", "toc-add-level-2", "toc-add-level-3"].map(labels), ["수준 적용 안 함", "수준 1", "수준 2", "수준 3"]);
});

test("텍스트 추가 makes the paragraph a heading of the level, 수준 적용 안 함 makes it a paragraph again, as one undo step", async () => {
  const d = await openDoc();
  const para = build(d.document, d.editor, p("목차에 넣을 제목"));
  d.selection.addRange(rangeOf(para.firstChild, 2, para.firstChild, 2));
  d.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(8);
  await d.run("toc-add-level-2");
  assert.equal(d.editor.firstChild.tagName, "H2");
  assert.equal(feedback(d), "목차 수준 2 적용 완료");
  await d.run("toc-add-level-2");
  assert.equal(feedback(d), "이미 목차 수준 2입니다");
  await d.run("toc-add-level-3");
  assert.equal(d.editor.firstChild.tagName, "H3");
  const toc = d.document.defaultView.__EASYOFFICE_DOC_TOC__;
  assert.deepEqual(toc.collectHeadings(d.editor, 3).headings.map((h) => [h.level, h.text]), [[3, "목차에 넣을 제목"]], "the table of contents lists it");
  await d.run("toc-add-level-0");
  assert.equal(d.editor.firstChild.tagName, "P");
  assert.equal(feedback(d), "목차에서 뺐습니다");
  await d.run("toc-add-level-0");
  assert.equal(feedback(d), "이미 목차 수준을 적용하지 않은 문단입니다");
  await d.run("studio-undo");
  assert.equal(d.editor.firstChild.tagName, "H3", "one step back");
});
