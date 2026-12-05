import test from "node:test";
import assert from "node:assert/strict";
import { flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";
import { createRunHarness, rangeOf, p } from "./test-support/doc-run-harness.mjs";

// 인용 삽입, 원본 관리, 인용 스타일, 참고 문헌 삽입·업데이트 and WordArt of the word processor window, with the payload they save (PD-457).

const saved = (h) => h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(h.editor);
const annotations = (h) => h.host.__EASYOFFICE_SAVE_DOC_META__.collectDocAnnotations(h.editor);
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
const feedback = (h) => byId(h, "status-command-feedback").textContent;
const fields = (h) => Array.from(h.editor.querySelectorAll('[data-eo-field-code^="CITATION"]'));

// A new source through 인용 삽입 > 새 원본 추가…: the form is filled and confirmed.
async function addSource(h, { type = "Book", authors, tag = "", values }) {
  await run(h, "insert-citation");
  await click(h, "btn-doc-cite-new");
  assert.equal(byId(h, "doc-source-dialog").open, true);
  byId(h, "doc-src-type").value = type;
  byId(h, "doc-src-type").dispatchEvent({ type: "change", target: byId(h, "doc-src-type"), bubbles: true });
  byId(h, "doc-src-authors").value = authors;
  byId(h, "doc-src-tag").value = tag;
  for (const [name, value] of Object.entries(values)) byId(h, "doc-src-f-" + name).value = value;
  await click(h, "btn-doc-src-ok");
}

test("the new commands are in the menus of the word processor window", async () => {
  const h = await createRunHarness([p("가")]);
  const labels = {
    "insert-citation": "인용 삽입…",
    "cite-manage": "원본 관리…",
    "cite-style-apa": "APA",
    "cite-style-mla": "MLA",
    "cite-style-chicago": "Chicago",
    "cite-style-ieee": "IEEE",
    "bibliography-insert": "참고 문헌 삽입",
    "bibliography-update": "참고 문헌 업데이트",
    "insert-wordart": "WordArt…",
  };
  for (const [cmd, label] of Object.entries(labels)) {
    assert.equal(studioItem(h.document, cmd)?.querySelector(".md-label")?.textContent, label, cmd);
  }
});

test("인용 삽입 with a new source puts the CITATION field in the text and the list in the document settings", async () => {
  const h = await createRunHarness([p("본문입니다")]);
  await caretAt(h, h.blocks[0].firstChild, 2);
  // A tab typed or pasted into a field is one space: the engine refuses control characters.
  await addSource(h, { authors: "Smith, John", values: { Title: "Deep\tWork", Year: "2020", Publisher: "Hanbit" } });
  assert.equal(byId(h, "doc-source-dialog").open, false);
  const [field] = fields(h);
  assert.equal(field.dataset.eoFieldCode, "CITATION Smi20 \\l 1042");
  assert.equal(field.textContent, "(Smith, 2020)");
  const list = annotations(h).bibliography;
  assert.equal(list.style, "APA");
  assert.deepEqual(list.sources[0], { tag: "Smi20", type: "Book", authors: [{ last: "Smith", first: "John", middle: "" }], fields: { Title: "Deep Work", Year: "2020", Publisher: "Hanbit" } });
  const runs = saved(h)[0].runs;
  assert.deepEqual(runs.find((r) => r.fieldCode)?.text, "(Smith, 2020)");
  assert.equal(runs.find((r) => r.fieldCode).fieldCode, "CITATION Smi20 \\l 1042");
});

test("the form keeps its dialog open with the reason when the source is not valid", async () => {
  const h = await createRunHarness([p("본문")]);
  await caretAt(h, h.blocks[0].firstChild, 1);
  await addSource(h, { authors: "", values: { Title: "" } });
  assert.equal(byId(h, "doc-source-dialog").open, true);
  assert.equal(byId(h, "doc-src-status").textContent, "저자나 제목을 입력하세요");
  byId(h, "doc-src-authors").value = "A";
  byId(h, "doc-src-tag").value = "a b";
  await click(h, "btn-doc-src-ok");
  assert.match(byId(h, "doc-src-status").textContent, /태그 이름은/);
  assert.equal(annotations(h).bibliography, undefined);
  assert.equal(fields(h).length, 0);
});

test("참고 문헌 삽입 lists the cited sources, and a style change writes citations and the block again", async () => {
  const h = await createRunHarness([p("가나다"), p("라마바")]);
  await caretAt(h, h.blocks[0].firstChild, 1);
  await addSource(h, { authors: "Smith, John", values: { Title: "Deep Work", Year: "2020", Publisher: "Hanbit" } });
  await caretAt(h, h.blocks[1].firstChild, 1);
  await addSource(h, { type: "JournalArticle", authors: "Doe, Jane", values: { Title: "On Sorting", JournalName: "Journal of Order", Year: "2019", Volume: "12", Issue: "3", Pages: "45-67" } });
  await caretAt(h, h.editor.lastChild.lastChild ?? h.editor.lastChild, 0);
  await run(h, "bibliography-insert");
  assert.equal(feedback(h), "참고 문헌 2항목");
  const nav = h.editor.querySelector('nav.eo-doc-toc[data-eo-toc-source="bibliography"]');
  assert.ok(nav, "the block names its source");
  assert.deepEqual(Array.from(nav.querySelectorAll("p"), (e) => e.textContent), [
    "Doe, J. (2019). On Sorting. Journal of Order, 12(3), 45-67.",
    "Smith, J. (2020). Deep Work. Hanbit.",
  ]);
  assert.equal(h.editor.querySelector("h1").textContent, "참고 문헌");
  assert.equal(nav.querySelector("i").textContent, "Journal of Order", "the journal is italic in APA");
  const entries = saved(h).filter((b) => b.toc === 1);
  assert.deepEqual(entries.map((b) => b.tocSource), [{ kind: "bibliography" }, { kind: "bibliography" }]);
  assert.equal(entries[1].runs.filter((r) => r.italic).map((r) => r.text).join(""), "Deep Work");

  await run(h, "cite-style-ieee");
  assert.deepEqual(fields(h).map((f) => f.textContent), ["[1]", "[2]"]);
  assert.equal(h.editor.querySelectorAll('nav[data-eo-toc-source="bibliography"]').length, 1, "the block is replaced, not added");
  assert.deepEqual(Array.from(h.editor.querySelectorAll("nav p"), (e) => e.textContent.slice(0, 4)), ["[1] ", "[2] "]);
  assert.equal(annotations(h).bibliography.style, "IEEE");
  await run(h, "cite-style-mla");
  assert.deepEqual(fields(h).map((f) => f.textContent), ["(Smith)", "(Doe)"]);
  assert.match(feedback(h), /인용 스타일: MLA/);
});

test("참고 문헌 삽입 with no citation says so and adds nothing", async () => {
  const h = await createRunHarness([p("본문")]);
  await caretAt(h, h.blocks[0].firstChild, 0);
  await run(h, "bibliography-insert");
  assert.equal(feedback(h), "인용한 원본이 없습니다");
  assert.equal(h.editor.querySelector("nav"), null);
  await run(h, "bibliography-update");
  assert.equal(feedback(h), "업데이트할 참고 문헌이 없습니다");
});

test("원본 관리 edits a source (its citations follow a new tag), and a deleted source leaves its citation with an error", async () => {
  const h = await createRunHarness([p("본문입니다")]);
  await caretAt(h, h.blocks[0].firstChild, 2);
  await addSource(h, { authors: "Smith, John", values: { Title: "Deep Work", Year: "2020" } });
  await run(h, "cite-manage");
  assert.equal(byId(h, "doc-sources-dialog").open, true);
  const items = byId(h, "doc-sources-list").children;
  assert.equal(items.length, 1);
  items[0].dispatchEvent({ type: "click", target: items[0], bubbles: true });
  await click(h, "btn-doc-sources-edit");
  assert.equal(byId(h, "doc-src-authors").value, "Smith, John");
  assert.equal(byId(h, "doc-src-f-Title").value, "Deep Work");
  byId(h, "doc-src-f-Year").value = "2021";
  byId(h, "doc-src-tag").value = "Smith21";
  await click(h, "btn-doc-src-ok");
  assert.equal(fields(h)[0].dataset.eoFieldCode, "CITATION Smith21 \\l 1042");
  assert.equal(fields(h)[0].textContent, "(Smith, 2021)");
  assert.deepEqual(annotations(h).bibliography.sources.map((s) => s.tag), ["Smith21"]);

  byId(h, "doc-sources-list").children[0].dispatchEvent({ type: "click", target: byId(h, "doc-sources-list").children[0], bubbles: true });
  await click(h, "btn-doc-sources-delete");
  assert.equal(annotations(h).bibliography, undefined);
  assert.equal(fields(h)[0].textContent, "오류! 원본을 찾을 수 없습니다.");
});

test("a citation field of a file reads as a field only with a safe tag", async () => {
  const h = await createRunHarness([p("가")]);
  const model = h.host.__EASYOFFICE_DOC_WORD_MODEL__;
  assert.equal(model.isFieldCode("CITATION Smi20 \\l 1042"), true);
  for (const bad of ["CITATION", "CITATION a<b \\l 1042", 'CITATION "x"', "CITATION " + "k".repeat(300)]) assert.equal(model.isFieldCode(bad), false, bad);
});

test("a flood of citations is written again in one pass over the fields and one lookup per field", async () => {
  const h = await createRunHarness([p("본문")]);
  const sources = Array.from({ length: 200 }, (_, i) => ({ tag: "S" + i, type: "Book", authors: [{ last: "Au" + i, first: "X", middle: "" }], fields: { Title: "T" + i, Year: "2020" } }));
  h.editor.dataset.eoWordMeta = h.host.__EASYOFFICE_SAVE_DOC_META__.packWordMeta({ bibliography: { style: "APA", sources } });
  const block = h.blocks[0];
  block.replaceChildren(
    ...Array.from({ length: 1500 }, (_, i) => {
      const span = h.document.createElement("span");
      span.dataset.eoFieldCode = `CITATION S${i % 200} \\l 1042`;
      span.textContent = "";
      return span;
    })
  );
  const format = h.host.__EASYOFFICE_DOC_CITE_FORMAT__;
  let calls = 0;
  const original = format.citation;
  format.citation = (...args) => ((calls += 1), original(...args));
  let scans = 0;
  const query = h.editor.querySelectorAll.bind(h.editor);
  h.editor.querySelectorAll = (...args) => ((scans += 1), query(...args));
  const result = h.host.__EASYOFFICE_DOC_CITE__.refresh(h.editor);
  assert.equal(result.citations, 1500);
  assert.equal(calls, 1500, "one formatting per field");
  assert.ok(scans <= 3, "scans of the document: " + scans);
  assert.equal(fields(h)[7].textContent, "(Au7, 2020)");
});

// ---- WordArt

test("WordArt puts a text box without outline whose run carries the style's effects, and the payload keeps them", async () => {
  const h = await createRunHarness([p("본문입니다")]);
  await caretAt(h, h.blocks[0].firstChild, 2);
  await run(h, "insert-wordart");
  assert.equal(byId(h, "doc-wa-gallery").open, true);
  const styles = h.host.__EASYOFFICE_SLIDE_WORDART__.STYLES;
  const buttons = byId(h, "doc-wa-grid").children;
  assert.equal(buttons.length, styles.length);
  // The first styles with an outline and a shadow.
  const index = styles.findIndex((s) => s.outline && s.shadow);
  buttons[index].dispatchEvent({ type: "click", target: buttons[index], bubbles: true });
  await flushAsyncTurns(8);
  assert.equal(byId(h, "doc-wa-gallery").open, false);
  const box = h.editor.querySelector(".eo-textbox");
  assert.ok(box, "the text box is in the text");
  assert.equal(box.dataset.eoTbBorder, undefined, "no outline");
  assert.equal(box.textContent, "여기에 텍스트 입력");
  assert.equal(feedback(h), "WordArt 삽입 완료");
  const style = styles[index];
  const textBox = saved(h)[0].textBoxes[0];
  const wordRun = textBox.paragraphs[0].runs[0];
  assert.equal(wordRun.sizeHalfPt, 80);
  assert.equal(wordRun.textFillColor, style.fill);
  assert.equal(wordRun.textOutlineColor, style.outline.color);
  assert.equal(wordRun.textShadow, true);
  assert.equal(textBox.border, false);
});
