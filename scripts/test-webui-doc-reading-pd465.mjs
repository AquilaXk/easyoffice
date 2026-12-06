import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { studioItem } from "./test-support/modules.mjs";

// PD-465: 보기 > 보기 > 읽기 모드 of the document window: the editing tools are hidden, the text runs in columns that fit the window and
// is turned page by page, the document cannot be changed, Esc and 문서 편집 go back.

async function openDoc() {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-doc-reading-pd465" });
  await flushAsyncTurns(10);
  return h;
}

const $ = (document, id) => document.getElementById(id);
const app = (h) => $(h.document, "app");
const editor = (h) => $(h.document, "doc-editor");
const key = (h, k, over = {}) => h.sandbox.dispatchWindowKeydown({ key: k, target: h.document.body, ...over });
const open = (h) => h.userClick(studioItem(h.document, "view-reading"));
const act = (h, name) => h.userClick(h.document.querySelector(`[data-doc-reading-act="${name}"]`));
const rules = (h) => h.host.__EASYOFFICE_DOC_READING_RULES__;

test("the 보기 menu carries 읽기 모드 as a document command", async () => {
  const h = await openDoc();
  const item = studioItem(h.document, "view-reading");
  assert.equal(item.querySelector(".md-label").textContent, "읽기 모드");
  assert.equal(item.dataset.kinds, "DOC");
});

test("읽기 모드 hides the editing tools, makes the document read only and Esc goes back", async () => {
  const h = await openDoc();
  const bar = $(h.document, "doc-reading-bar");
  assert.equal(bar.hidden, true);
  assert.equal(app(h).dataset.docReading, undefined);
  editor(h).setAttribute("contenteditable", "true");
  open(h);
  await flushAsyncTurns(3);
  assert.equal(app(h).dataset.docReading, "columns");
  assert.equal(bar.hidden, false);
  assert.equal(editor(h).getAttribute("contenteditable"), "false");
  assert.equal(editor(h).getAttribute("aria-readonly"), "true");
  key(h, "Escape");
  assert.equal(app(h).dataset.docReading, undefined);
  assert.equal(bar.hidden, true);
  assert.equal(editor(h).getAttribute("contenteditable"), "true");
  assert.equal(editor(h).getAttribute("aria-readonly"), null);
});

test("a second 읽기 모드 while one is open changes nothing and the editor is left as it was", async () => {
  const h = await openDoc();
  editor(h).setAttribute("contenteditable", "true");
  open(h);
  open(h);
  key(h, "Escape");
  assert.equal(editor(h).getAttribute("contenteditable"), "true", "the saved state is not the read only one");
});

test("the 보기 menu of the view has 문서 편집, 열 너비, 페이지 색 and 레이아웃 with the official names", async () => {
  const h = await openDoc();
  const menu = $(h.document, "doc-reading-view-menu");
  assert.equal(menu.querySelector(".menu-title").textContent, "보기");
  const label = (name) => h.document.querySelector(`[data-doc-reading-act="${name}"] .md-label`).textContent;
  assert.equal(label("edit"), "문서 편집");
  assert.deepEqual(["width:narrow", "width:wide"].map(label), ["좁게", "넓게"]);
  assert.deepEqual(["color:none", "color:sepia", "color:inverse"].map(label), ["없음", "세피아", "반전"]);
  assert.deepEqual(["layout:columns", "layout:paper"].map(label), ["열 레이아웃", "용지 레이아웃"]);
  const groups = [...menu.querySelectorAll(":scope .md-sub > .md-label")].map((l) => l.textContent);
  assert.deepEqual(groups, ["열 너비", "페이지 색", "레이아웃"]);
});

test("문서 편집 leaves the view", async () => {
  const h = await openDoc();
  open(h);
  act(h, "edit");
  assert.equal(app(h).dataset.docReading, undefined);
});

test("열 너비, 페이지 색 and 레이아웃 are kept for the view and checked in the menu", async () => {
  const h = await openDoc();
  open(h);
  assert.equal(app(h).dataset.docReadingWidth, "wide");
  assert.equal(app(h).dataset.docReadingColor, "none");
  act(h, "width:narrow");
  assert.equal(app(h).dataset.docReadingWidth, "narrow");
  assert.equal(h.document.querySelector('[data-doc-reading-act="width:narrow"]').getAttribute("aria-checked"), "true");
  assert.equal(h.document.querySelector('[data-doc-reading-act="width:wide"]').getAttribute("aria-checked"), "false");
  act(h, "color:sepia");
  assert.equal(app(h).dataset.docReadingColor, "sepia");
  act(h, "color:inverse");
  assert.equal(app(h).dataset.docReadingColor, "inverse");
  act(h, "layout:paper");
  assert.equal(app(h).dataset.docReading, "paper");
  assert.equal(h.document.querySelector('[data-doc-reading-act="width:narrow"]').getAttribute("aria-disabled"), "true", "grayed under the paper layout");
  assert.equal(h.document.querySelector('[data-doc-reading-act="color:sepia"]').getAttribute("aria-disabled"), "true");
  assert.equal(app(h).dataset.docReadingColor, "none", "the paper layout shows the paper as it is");
  act(h, "layout:columns");
  assert.equal(app(h).dataset.docReading, "columns");
  assert.equal(app(h).dataset.docReadingColor, "inverse", "the choice comes back with the columns");
  assert.equal(h.document.querySelector('[data-doc-reading-act="width:narrow"]').getAttribute("aria-disabled"), "false");
  key(h, "Escape");
  assert.equal(app(h).dataset.docReadingColor, undefined);
  assert.equal(app(h).dataset.docReadingWidth, undefined);
});

test("a name outside the lists changes nothing", async () => {
  const h = await openDoc();
  open(h);
  const before = { ...app(h).dataset };
  for (const hostile of ["width:", "width:huge", "color:__proto__", "layout:Paper", "layout:", "constructor", "color:red"]) {
    rules(h).run(hostile);
  }
  assert.deepEqual({ ...app(h).dataset }, before);
  key(h, "Escape");
});

test("the pages of the columns are whole turns of the window and the ends stop", async () => {
  const h = await openDoc();
  const { pageCount, pageIndex, turnTo } = rules(h);
  // 600 px of window, 40 px between columns: a turn is 640 px.
  assert.equal(pageCount({ scrollWidth: 600, clientWidth: 600, gap: 40 }), 1);
  assert.equal(pageCount({ scrollWidth: 1240, clientWidth: 600, gap: 40 }), 2);
  assert.equal(pageCount({ scrollWidth: 1241, clientWidth: 600, gap: 40 }), 3);
  assert.equal(pageCount({ scrollWidth: 0, clientWidth: 0, gap: 0 }), 1, "an empty box is one page");
  assert.equal(pageCount({ scrollWidth: Infinity, clientWidth: 600, gap: 40 }), 1);
  assert.equal(pageIndex({ scrollLeft: 0, clientWidth: 600, gap: 40 }), 0);
  assert.equal(pageIndex({ scrollLeft: 640, clientWidth: 600, gap: 40 }), 1);
  assert.equal(pageIndex({ scrollLeft: 700, clientWidth: 600, gap: 40 }), 1, "a turn that did not finish is the page it is nearest");
  assert.equal(turnTo({ index: 0, delta: -1, pages: 3 }), 0);
  assert.equal(turnTo({ index: 2, delta: 1, pages: 3 }), 2);
  assert.equal(turnTo({ index: 1, delta: 1, pages: 3 }), 2);
  assert.equal(turnTo({ index: 1, delta: -1, pages: 3 }), 0);
  assert.equal(turnTo({ index: 0, delta: 99, pages: 3 }), 2);
  assert.equal(turnTo({ index: 5, delta: 0, pages: 3 }), 2, "an index past the end comes back");
  assert.equal(turnTo({ index: NaN, delta: 1, pages: 3 }), 1, "an unknown place starts from the first page");
  assert.equal(turnTo({ index: 1, delta: NaN, pages: 3 }), 1, "an unknown turn stays");
});

test("the arrow keys and the side buttons turn the pages of the columns", async () => {
  const h = await openDoc();
  const ed = editor(h);
  Object.defineProperty(ed, "scrollWidth", { configurable: true, get: () => 1900 });
  Object.defineProperty(ed, "clientWidth", { configurable: true, get: () => 600 });
  const turns = [];
  ed.scrollTo = (opts) => {
    turns.push(opts.left);
    ed.scrollLeft = opts.left;
  };
  ed.scrollLeft = 0;
  open(h);
  const gap = rules(h).gapPx();
  assert.ok(Number.isFinite(gap) && gap >= 0);
  const prev = $(h.document, "btn-doc-reading-prev");
  const next = $(h.document, "btn-doc-reading-next");
  assert.equal(prev.disabled, true);
  key(h, "ArrowRight");
  assert.equal(turns.at(-1), 600 + gap);
  assert.equal(prev.disabled, false);
  h.userClick(next);
  h.userClick(next);
  h.userClick(next);
  const last = turns.length;
  h.userClick(next);
  assert.equal(turns.length, last, "no turn past the last page");
  assert.equal(next.disabled, true);
  key(h, "ArrowLeft");
  assert.equal(turns.at(-1) < turns[last - 1], true);
  key(h, "Escape");
});

test("keys that would change the document do nothing while the view is open, and copy is left", async () => {
  const h = await openDoc();
  open(h);
  for (const [k, over] of [["b", { ctrlKey: true }], ["z", { ctrlKey: true }], ["x", { metaKey: true }], ["v", { ctrlKey: true }], ["Enter", { altKey: true }], ["s", { ctrlKey: true }]]) {
    const ev = key(h, k, over);
    assert.equal(ev.defaultPrevented, true, `${k} ${JSON.stringify(over)}`);
  }
  for (const [k, over] of [["c", { ctrlKey: true }], ["c", { metaKey: true }], ["a", { ctrlKey: true }]]) {
    assert.equal(key(h, k, over).defaultPrevented, false, `${k} ${JSON.stringify(over)}`);
  }
  key(h, "Escape");
});

test("the keys are the document's own again after the view", async () => {
  const h = await openDoc();
  open(h);
  key(h, "Escape");
  const before = key(h, "ArrowRight");
  assert.equal(before.defaultPrevented, false);
});

test("leaving DOC, opening a file, or restoring a workspace snapshot closes 읽기 모드 cleanly", async () => {
  const h = await openDoc();
  const bar = $(h.document, "doc-reading-bar");
  editor(h).setAttribute("contenteditable", "true");

  // 1) Module switch away from DOC closes reading mode and restores chrome/keys.
  open(h);
  assert.equal(app(h).dataset.docReading, "columns");
  await h.host.__EASYOFFICE_ACTIVATE_MODULE__("SHEET");
  await flushAsyncTurns(6);
  assert.equal(app(h).dataset.docReading, undefined);
  assert.equal(bar.hidden, true);
  assert.equal(editor(h).getAttribute("contenteditable"), "true");
  assert.equal(editor(h).getAttribute("aria-readonly"), null);
  assert.equal(key(h, "ArrowRight").defaultPrevented, false);

  // 2) Switching back to DOC, entering reading mode, and opening a file closes reading mode.
  await h.host.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(6);
  open(h);
  assert.equal(app(h).dataset.docReading, "columns");
  const opened = await h.host.__EASYOFFICE_WORKSPACE_API__.openDocumentFromBytes(
    "sample.txt",
    new TextEncoder().encode("열린 문서 본문"),
  );
  await flushAsyncTurns(6);
  assert.equal(opened.ok, true);
  assert.equal(app(h).dataset.docReading, undefined);
  assert.equal(bar.hidden, true);
  assert.equal(editor(h).getAttribute("contenteditable"), "true");

  // 3) Undo (restoreWorkspaceSnapshot) while in reading mode closes reading mode.
  open(h);
  assert.equal(app(h).dataset.docReading, "columns");
  h.userClick(studioItem(h.document, "studio-undo"));
  await flushAsyncTurns(6);
  assert.equal(app(h).dataset.docReading, undefined);
  assert.equal(bar.hidden, true);
});

test("open dialogs and external text inputs are not hijacked by 읽기 모드 capture keydown", async () => {
  const h = await openDoc();
  open(h);
  assert.equal(app(h).dataset.docReading, "columns");

  const dlg = $(h.document, "about-dialog");
  dlg.showModal();
  dlg.setAttribute("open", "");
  assert.equal(key(h, "Escape").defaultPrevented, false, "Escape passes to open dialog");
  assert.equal(key(h, "ArrowRight").defaultPrevented, false, "ArrowRight passes when dialog is open");
  assert.equal(key(h, "b", { ctrlKey: true }).defaultPrevented, false, "Ctrl+B passes when dialog is open");
  assert.equal(app(h).dataset.docReading, "columns", "reading mode stays open while dialog handles Escape");
  dlg.removeAttribute("open");
  dlg.close();

  for (const tag of ["input", "textarea", "select"]) {
    const field = h.document.createElement(tag);
    h.document.body.appendChild(field);
    field.focus();
    assert.equal(key(h, "ArrowRight", { target: field }).defaultPrevented, false, `${tag} ArrowRight`);
    assert.equal(key(h, " ", { target: field }).defaultPrevented, false, `${tag} Space`);
    assert.equal(key(h, "v", { ctrlKey: true, target: field }).defaultPrevented, false, `${tag} Ctrl+V`);
    assert.equal(key(h, "b", { ctrlKey: true, target: field }).defaultPrevented, false, `${tag} Ctrl+B does not mutate doc`);
    assert.equal(key(h, "z", { ctrlKey: true, target: field }).defaultPrevented, false, `${tag} Ctrl+Z does not undo doc`);
    assert.equal(key(h, "/", { ctrlKey: true, target: field }).defaultPrevented, false, `${tag} Ctrl+/ does not open palette`);
    assert.equal(key(h, "f", { ctrlKey: true, target: field }).defaultPrevented, false, `${tag} Ctrl+F does not open find`);
    assert.equal(key(h, "F3", { shiftKey: true, target: field }).defaultPrevented, false, `${tag} Shift+F3 does not mutate doc`);
    assert.equal(key(h, "Enter", { altKey: true, target: field }).defaultPrevented, false, `${tag} Alt+Enter`);
    assert.equal(key(h, "Escape", { target: field }).defaultPrevented, false, `${tag} Escape`);
    assert.equal($(h.document, "cmd-palette-modal").open, false, `${tag} palette stays closed`);
    assert.equal($(h.document, "find-dialog").open, false, `${tag} find stays closed`);
    assert.equal(app(h).dataset.docReading, "columns", `${tag} reading mode stays open`);
    field.blur();
    field.remove();
  }

  const editable = h.document.createElement("div");
  editable.setAttribute("contenteditable", "true");
  h.document.body.appendChild(editable);
  assert.equal(key(h, "ArrowRight", { target: editable }).defaultPrevented, false, "external contenteditable ArrowRight");
  assert.equal(key(h, "Escape", { target: editable }).defaultPrevented, false, "external contenteditable Escape");
  editable.remove();

  // Reading mode itself still responds on body/#doc-editor.
  key(h, "Escape");
  assert.equal(app(h).dataset.docReading, undefined);
});

test("macOS native menu blocks mutating document commands during 읽기 모드 and allows read-only/exit items", async () => {
  const h = await openDoc();
  const runNative = h.host.__EASYOFFICE_NATIVE_MENU__;
  const ed = editor(h);
  const beforeHtml = ed.innerHTML;
  open(h);
  assert.equal(app(h).dataset.docReading, "columns");

  for (const blocked of [
    "table:insert",
    "edit:paste",
    "edit:cut",
    "edit:undo",
    "edit:redo",
    "edit:replace",
    "format:bold",
    "format:italic",
    "insert:image",
    "page:columns",
    "file:save",
    "tool:palette",
  ]) {
    assert.equal(runNative(blocked), false, `${blocked} must be blocked in reading mode`);
  }
  await flushAsyncTurns(4);
  assert.equal(ed.innerHTML, beforeHtml, "document DOM is unchanged after blocked native menu calls");
  assert.equal(ed.querySelector("table"), null, "table:insert did not insert a table");

  // Read-only zoom and exit via view:doc-reading remain allowed.
  assert.equal(runNative("view:zoom-in"), true);
  assert.equal(runNative("view:zoom-100"), true);
  assert.equal(runNative("edit:copy"), true);
  assert.equal(runNative("view:doc-reading"), true, "view:doc-reading exits reading mode");
  await flushAsyncTurns(4);
  assert.equal(app(h).dataset.docReading, undefined);
  assert.equal(runNative("table:insert"), true, "mutating command works again after leaving reading mode");
});

test("macOS report_menu_state disables mutating items in 읽기 모드 and re-enables them on exit", async () => {
  const reports = [];
  const h = await createWorkspaceHarness({
    search: "?module=DOC&win=w-doc-reading-menu-state",
    platform: "MacIntel",
    shellCommands: {
      report_menu_state: (args) => { reports.push(args); return null; },
      report_window_state: () => null,
      take_pending_open: () => null,
      list_recent_documents: () => [],
    },
  });
  await flushAsyncTurns(20);
  const beforeDisabled = new Set(reports.at(-1).disabled);
  assert.equal(beforeDisabled.has("format:bold"), false);
  assert.equal(beforeDisabled.has("table:insert"), false);

  open(h);
  await flushAsyncTurns(6);
  const readingDisabled = new Set(reports.at(-1).disabled);
  for (const id of ["table:insert", "edit:paste", "format:bold", "file:save", "tool:palette"]) {
    assert.equal(readingDisabled.has(id), true, `${id} disabled in macOS menu during reading mode`);
  }
  for (const id of ["view:doc-reading", "edit:copy", "view:zoom-100", "file:open", "file:print", "app:about"]) {
    assert.equal(readingDisabled.has(id), false, `${id} stays enabled in macOS menu during reading mode`);
  }

  key(h, "Escape");
  await flushAsyncTurns(6);
  const afterDisabled = new Set(reports.at(-1).disabled);
  assert.equal(afterDisabled.has("format:bold"), false);
  assert.equal(afterDisabled.has("table:insert"), false);
});

test("읽기 모드 blocks /, Shift+F3, extra-modifier shortcuts, inline table clicks; allows native copy and coordinates with print preview", async () => {
  const h = await openDoc();
  const ed = editor(h);
  ed.innerHTML = "<p>hello world</p><table><tbody id=\"doc-table-body\"><tr><td>1</td><td>2</td></tr></tbody></table><button id=\"btn-doc-add-row\">+</button>";
  open(h);
  await flushAsyncTurns(4);

  // Bare / and Shift+F3 must not open command palette or mutate text case.
  const textNode = ed.querySelector("p").firstChild;
  const fakeRange = {
    commonAncestorContainer: textNode,
    startContainer: textNode,
    startOffset: 0,
    endContainer: textNode,
    endOffset: 5,
    collapsed: false,
    toString: () => "hello",
    cloneRange() { return this; },
  };
  h.host.getSelection = () => ({ rangeCount: 1, getRangeAt: () => fakeRange, removeAllRanges() {}, addRange() {} });

  assert.equal(key(h, "/").defaultPrevented, true, "bare / is blocked in reading mode");
  assert.equal($(h.document, "cmd-palette-modal").open, false);
  assert.equal(key(h, "F3", { shiftKey: true }).defaultPrevented, true, "Shift+F3 is blocked in reading mode");
  assert.equal(ed.querySelector("p").textContent, "hello world");

  // Extra modifiers on FREE_MODIFIED_KEYS (superscript, format-painter, comment) are blocked.
  assert.equal(key(h, "=", { ctrlKey: true, shiftKey: true }).defaultPrevented, true);
  assert.equal(key(h, "c", { ctrlKey: true, shiftKey: true }).defaultPrevented, true);
  assert.equal(key(h, "c", { ctrlKey: true, altKey: true }).defaultPrevented, true);

  // Inline table add-row button inside #doc-editor cannot mutate while in reading mode.
  h.userClick($(h.document, "btn-doc-add-row"));
  await flushAsyncTurns(2);
  assert.equal(h.document.querySelectorAll("#doc-table-body tr").length, 1);

  // Native menu edit:copy copies the live selection from read-only #doc-editor.
  let copied = null;
  h.host.navigator.clipboard = { writeText: async (t) => { copied = t; } };
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("edit:copy"), true);
  await flushAsyncTurns(6);
  assert.equal(copied, "hello");

  // Print preview and reading mode are mutually exclusive.
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("file:print-preview"), true);
  await flushAsyncTurns(6);
  assert.equal($(h.document, "print-preview-pane").hidden, false);
  assert.equal(app(h).dataset.docReading, undefined, "opening print preview closes reading mode");

  open(h);
  await flushAsyncTurns(4);
  assert.equal(app(h).dataset.docReading, "columns");
  assert.equal($(h.document, "print-preview-pane").hidden, true, "opening reading mode closes print preview");
});
