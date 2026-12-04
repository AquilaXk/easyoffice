import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule, typeIntoDocParagraph, createMemoryStorage, studioItem, commandItem } from "./test-support/modules.mjs";
import { readText } from "./test-support/read-text.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";

const UI_DIR = new URL("../crates/easyoffice-app/ui/", import.meta.url);
const INDEX_HTML = readText(fileURLToPath(new URL("index.html", UI_DIR)));
const STYLES_CSS = readText(fileURLToPath(new URL("styles.css", UI_DIR)));
const AUTOSAVE_KEY = "easyoffice.workspace.autosave.v1";

// Shortcuts a web page cannot (or must not) take over from the browser: new window/tab,
// close tab, reload, devtools, history, address bar, downloads, print, caret browsing.
// Ctrl+O is intentionally absent: file open (PD-075) owns it and the page may preventDefault it.
// Plain F5 (reload) is absent as well: PD-080 binds it only in the slide module outside text fields,
// and that exception is pinned by SLIDE_SCOPED_BROWSER_KEYS below.
const BROWSER_RESERVED_SHORTCUTS = new Set([
  "Ctrl+N", "Ctrl+T", "Ctrl+W", "Ctrl+R", "Ctrl+L", "Ctrl+D", "Ctrl+H", "Ctrl+J", "Ctrl+P",
  "Ctrl+E", "Ctrl+Tab", "Ctrl+F4", "Ctrl+F5", "Ctrl+Shift+N", "Ctrl+Shift+T",
  "Ctrl+Shift+W", "Ctrl+Shift+R", "Ctrl+Shift+J", "Ctrl+Shift+C", "Ctrl+Shift+I",
  "Ctrl+Shift+B", "Ctrl+Shift+Delete", "F6", "F7", "F11", "F12", "Alt+F", "Alt+D",
  "Alt+E", "Alt+F4", "Alt+Home", "Alt+Left", "Alt+Right",
]);

const SLIDE_SCOPED_BROWSER_KEYS = new Set(["F5"]);

function createFakeClipboard(initial = "") {
  const clip = {
    text: initial,
    writes: [],
    async writeText(t) {
      clip.text = String(t);
      clip.writes.push(clip.text);
    },
    async readText() {
      return clip.text;
    },
  };
  return clip;
}

function createSelectionHolder() {
  return {
    rangeCount: 0,
    anchorNode: null,
    isCollapsed: true,
    _range: null,
    getRangeAt() {
      return this._range;
    },
    removeAllRanges() {
      this.rangeCount = 0;
      this.anchorNode = null;
      this.isCollapsed = true;
      this._range = null;
    },
    addRange(range) {
      this._range = range;
      this.rangeCount = 1;
    },
  };
}

function selectTextRange(selection, document, textNode, start, end) {
  const state = { start, end };
  const range = {
    commonAncestorContainer: textNode,
    startContainer: textNode,
    get startOffset() {
      return state.start;
    },
    endContainer: textNode,
    get endOffset() {
      return state.end;
    },
    get collapsed() {
      return state.start === state.end;
    },
    setStart(n, o) {
      if (n === textNode) state.start = o;
    },
    setEnd(n, o) {
      if (n === textNode) state.end = o;
    },
    toString: () => textNode.data.slice(state.start, state.end),
    cloneRange() {
      return range;
    },
    deleteContents() {
      textNode.data = textNode.data.slice(0, state.start) + textNode.data.slice(state.end);
      state.end = state.start;
    },
    setStartAfter() {},
    collapse() {},
    insertNode(node) {
      const parent = textNode.parentElement;
      const tail = document.createTextNode(textNode.data.slice(state.start));
      textNode.data = textNode.data.slice(0, state.start);
      const idx = parent.childNodes.indexOf(textNode);
      parent.childNodes.splice(idx + 1, 0, node, tail);
      node.parentElement = parent;
      tail.parentElement = parent;
    },
  };
  selection._range = range;
  selection.rangeCount = 1;
  selection.anchorNode = textNode;
  selection.isCollapsed = start === end;
  return range;
}

function firstTextNode(el) {
  for (const child of el.childNodes) {
    if (child.nodeType === 3 && child.data.trim()) return child;
    if (child.nodeType === 1) {
      const nested = firstTextNode(child);
      if (nested) return nested;
    }
  }
  return null;
}

function normalizeShortcutLabel(catalog, raw) {
  const formatted = catalog.formatPlatformShortcut(String(raw).trim(), "Ctrl");
  if (formatted === "/" || formatted.includes(",")) return formatted;
  const parts = formatted.split("+");
  const key = parts.pop();
  const order = ["Ctrl", "Alt", "Shift"];
  parts.sort((a, b) => order.indexOf(a) - order.indexOf(b));
  return [...parts, key].join("+");
}

function collectIndexHtmlShortcutLabels() {
  const labels = [];
  for (const m of INDEX_HTML.matchAll(/<span class="md-shortcut">([^<]*)<\/span>/g)) {
    // `&gt;` and `&lt;` are the keys of 글꼴 크기 크게·작게 (Ctrl+Shift+> and Ctrl+Shift+<).
    labels.push({ where: "menu", raw: m[1].replaceAll("&gt;", ">").replaceAll("&lt;", "<") });
  }
  const looksLikeShortcut = /(Ctrl|Alt|Shift|Cmd|⌘|⌥|⇧|⌃|^F\d+$|^Insert$|^[A-Z/]$)/;
  for (const m of INDEX_HTML.matchAll(/title="[^"]*\(([^()"]*)\)"/g)) {
    for (const part of m[1].split(" / ")) {
      if (looksLikeShortcut.test(part.trim())) labels.push({ where: "tooltip", raw: part });
    }
  }
  return labels;
}

test("index.html menu and tooltip shortcut labels map 1:1 onto registered handlers and never advertise browser-reserved keys", async () => {
  const { sandbox } = await createWorkspaceHarness();
  const catalog = sandbox.__EASYOFFICE_RIBBON_CATALOG__;
  assert.ok(Array.isArray(catalog.WORKSPACE_SHORTCUT_BINDINGS), "shortcut registry must be exported");
  const bound = new Set(catalog.WORKSPACE_SHORTCUT_BINDINGS.map((b) => b.keys));
  for (const b of catalog.WORKSPACE_SHORTCUT_BINDINGS) {
    // Only the desktop shell (which owns its windows) binds new/close window; see PD-088.
    // Ctrl+H (바꾸기, PD-391) is the browser's history key too: the app is a desktop shell that owns its windows, and on macOS the
    // binding is the Control key itself (`macControl`).
    assert.ok(!BROWSER_RESERVED_SHORTCUTS.has(b.keys) || b.desktopOnly === true || b.macControl === true, "registry must not bind reserved key " + b.keys);
    if (SLIDE_SCOPED_BROWSER_KEYS.has(b.keys)) {
      assert.equal(b.module, "SLIDE", b.keys + " may only be taken over inside the slide module");
      assert.equal(b.bareKey, true, b.keys + " must never fire from a text field");
    }
  }
  const labels = collectIndexHtmlShortcutLabels();
  assert.ok(labels.length >= 10);
  for (const { where, raw } of labels) {
    const norm = normalizeShortcutLabel(catalog, raw);
    assert.ok(!norm.includes(","), `${where} label "${raw}" advertises an unsupported chord sequence`);
    const desktopOnly = catalog.WORKSPACE_SHORTCUT_BINDINGS.some((b) => b.keys === norm && (b.desktopOnly === true || b.macControl === true));
    assert.ok(!BROWSER_RESERVED_SHORTCUTS.has(norm) || desktopOnly, `${where} label "${raw}" is browser-reserved`);
    assert.ok(bound.has(norm), `${where} label "${raw}" (${norm}) has no registered handler`);
  }
});

test("command palette only displays shortcuts that the keydown handler really binds", async () => {
  const { document, sandbox, userClick } = await createWorkspaceHarness();
  const catalog = sandbox.__EASYOFFICE_RIBBON_CATALOG__;
  const bound = new Set(catalog.WORKSPACE_SHORTCUT_BINDINGS.map((b) => b.keys));
  userClick(document.getElementById("btn-command-palette"));
  const input = document.getElementById("cmd-search-input");
  for (const q of ["", "pdf", "시트", "검토", "성능"]) {
    input.value = q;
    input.dispatchEvent({ type: "input" });
    for (const sc of document.querySelectorAll("#cmd-palette-list .cp-item-shortcut")) {
      assert.ok(bound.has(normalizeShortcutLabel(catalog, sc.textContent)), `palette label ${sc.textContent} is unbound`);
    }
  }
});

test("Ctrl+/ opens the palette, '/' only fires outside text entry, and reserved browser keys are left untouched", async () => {
  const { document, sandbox } = await createWorkspaceHarness();
  const modal = document.getElementById("cmd-palette-modal");

  const ctrlSlash = sandbox.dispatchWindowKeydown({ key: "/", ctrlKey: true });
  assert.equal(ctrlSlash.defaultPrevented, true);
  assert.equal(modal.open, true);
  sandbox.dispatchWindowKeydown({ key: "Escape" });
  assert.equal(modal.open, false);

  const docEditor = document.getElementById("doc-editor");
  docEditor.focus();
  const slashTyping = sandbox.dispatchWindowKeydown({ key: "/" });
  assert.equal(slashTyping.defaultPrevented, false);
  assert.equal(modal.open, false);
  const mTyping = sandbox.dispatchWindowKeydown({ key: "m" });
  assert.equal(mTyping.defaultPrevented, false);
  docEditor.blur();

  const slashIdle = sandbox.dispatchWindowKeydown({ key: "/" });
  assert.equal(slashIdle.defaultPrevented, true);
  assert.equal(modal.open, true);
  sandbox.dispatchWindowKeydown({ key: "Escape" });

  for (const combo of [
    { key: "R", ctrlKey: true, shiftKey: true },
    { key: "n", ctrlKey: true },
    { key: "t", ctrlKey: true },
    { key: "w", ctrlKey: true },
    { key: "J", ctrlKey: true, shiftKey: true },
  ]) {
    const ev = sandbox.dispatchWindowKeydown(combo);
    assert.equal(ev.defaultPrevented, false, "must not hijack " + JSON.stringify(combo));
  }

  const themeEv = sandbox.dispatchWindowKeydown({ key: "d", ctrlKey: true, altKey: true });
  await flushAsyncTurns();
  assert.equal(themeEv.defaultPrevented, true);
  assert.equal(document.documentElement.dataset.themeEffective, "dark");
});

test("workspace edits autosave to localStorage and are restored on the next load", async () => {
  const storage = createMemoryStorage();
  const first = await createWorkspaceHarness({ localStorage: storage });
  typeIntoDocParagraph(first.document, "자동 저장 복원 검증 문단");
  switchModule(first.document, "SHEET");
  await flushAsyncTurns();
  const b2 = first.document.querySelector('#pane-sheet td[data-cell="B2"]');
  b2.focus();
  b2.textContent = "2000";
  b2.dispatchEvent({ type: "input", target: b2 });
  b2.dispatchEvent({ type: "keydown", key: "Enter", target: b2 });
  await flushAsyncTurns();
  b2.blur();
  await flushAsyncTurns();
  first.advanceTimers(5000);
  await flushAsyncTurns(10);

  const raw = storage.getItem(AUTOSAVE_KEY);
  assert.ok(raw, "autosave record must be written");
  const record = JSON.parse(raw);
  assert.equal(record.version, 1);
  assert.equal(record.dirty, true);
  assert.match(JSON.stringify(record.snapshot.docTabs), /자동 저장 복원 검증 문단/);

  const second = await createWorkspaceHarness({ localStorage: storage });
  await flushAsyncTurns(10);
  assert.match(second.document.getElementById("status-command-feedback").textContent, /복원/);
  assert.equal(second.document.getElementById("pane-sheet").hidden, false);
  assert.equal(
    second.document.querySelector('#pane-sheet td[data-cell="B2"]').textContent,
    "2000"
  );
  switchModule(second.document, "DOC");
  await flushAsyncTurns();
  assert.equal(
    second.document.getElementById("doc-editor").querySelector("p").textContent,
    "자동 저장 복원 검증 문단"
  );
});

test("unsafe or corrupted autosave records are ignored instead of being injected into the editor", async () => {
  const unsafe = {
    version: 1,
    dirty: true,
    snapshot: {
      activeModule: "DOC",
      docTabs: {
        DOC: { editorNodes: [{ t: "el", tag: "script", attrs: { src: "/x.js" }, data: {}, children: [] }], layoutStyle: {} },
        HWP: null,
      },
      sheets: {},
      sheetRowCounts: {},
      slides: [],
    },
  };
  for (const seed of [JSON.stringify(unsafe), "{not json"]) {
    const storage = createMemoryStorage({ [AUTOSAVE_KEY]: seed });
    const { document } = await createWorkspaceHarness({ localStorage: storage });
    await flushAsyncTurns(10);
    const editor = document.getElementById("doc-editor");
    assert.equal(editor.querySelectorAll("script").length, 0);
    assert.ok(editor.querySelector("p"), "default document must remain");
  }
});

test("beforeunload guard is registered only while the workspace is dirty", async () => {
  const storage = createMemoryStorage();
  const { document, sandbox, userClick, advanceTimers } = await createWorkspaceHarness({ localStorage: storage });
  assert.equal(sandbox.getWindowListenerCount("beforeunload"), 0);

  for (const mod of ["HWP", "SHEET", "SLIDE", "PDF", "CONV", "DOC"]) {
    switchModule(document, mod);
    await flushAsyncTurns();
    if (mod === "SHEET") {
      userClick(document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet2"]'));
      await flushAsyncTurns();
      userClick(document.querySelector('.sheet-tab-btn[data-sheet-tab="Sheet1"]'));
      await flushAsyncTurns();
    }
    if (mod === "SLIDE") {
      userClick(document.querySelector('.slide-thumb[data-slide-idx="1"]'));
      await flushAsyncTurns();
    }
  }
  advanceTimers(5000);
  await flushAsyncTurns(10);
  assert.equal(sandbox.getWindowListenerCount("beforeunload"), 0, "switching views must not mark dirty");

  typeIntoDocParagraph(document, "이탈 경고 확인용 수정");
  assert.equal(sandbox.getWindowListenerCount("beforeunload"), 1);
  advanceTimers(5000);
  await flushAsyncTurns(10);
  const ev = sandbox.dispatchWindowEvent("beforeunload");
  assert.equal(ev.defaultPrevented, true);
  assert.equal(ev.returnValue, "");

  sandbox.dispatchWindowKeydown({ key: "z", ctrlKey: true });
  await flushAsyncTurns();
  advanceTimers(5000);
  await flushAsyncTurns(10);
  assert.equal(sandbox.getWindowListenerCount("beforeunload"), 0, "undo back to baseline is clean");

  typeIntoDocParagraph(document, "저장 후에는 깨끗한 상태");
  advanceTimers(5000);
  await flushAsyncTurns(10);
  assert.equal(sandbox.getWindowListenerCount("beforeunload"), 1);
  userClick(studioItem(document, "studio-save"));
  await flushAsyncTurns(10);
  advanceTimers(5000);
  await flushAsyncTurns(10);
  assert.equal(sandbox.getWindowListenerCount("beforeunload"), 0, "explicit save clears dirty state");
});

test("document toolbars and menus are disabled outside DOC/HWP and the status bar drops other modules' text", async () => {
  const { document, userClick } = await createWorkspaceHarness();
  const styleBar = document.getElementById("doc-style-bar");
  const paraNumBtn = document.querySelector('#icon-toolbar [data-studio-cmd="para-numbering"]');
  const cutBtn = document.querySelector('#icon-toolbar [data-studio-cmd="clip-cut"]');
  const saveBtn = studioItem(document, "studio-save");
  const paraMenu = document.querySelector('.md-item[data-studio-menu-cmd="para-numbering"]');
  const ctrlMarks = document.getElementById("btn-toggle-ctrl-marks");
  const sheetAgg = document.getElementById("status-sheet-agg");
  const docStatus = document.querySelector(".statusbar-left-group");

  assert.equal(styleBar.hidden, false);
  assert.equal(paraNumBtn.disabled, false);
  assert.equal(cutBtn.disabled, false);
  assert.equal(sheetAgg.hidden, true);

  switchModule(document, "SHEET");
  await flushAsyncTurns();
  assert.equal(styleBar.hidden, true);
  assert.equal(paraNumBtn.disabled, true);
  assert.equal(cutBtn.disabled, false, "cut/paste act on the selected cell range in SHEET");
  assert.equal(ctrlMarks.disabled, true);
  assert.equal(saveBtn.disabled, false);
  assert.equal(paraMenu.getAttribute("aria-disabled"), "true");
  assert.equal(sheetAgg.hidden, false);
  assert.equal(docStatus.hidden, true);

  const fb = document.getElementById("status-command-feedback");
  const before = fb.textContent;
  userClick(paraMenu);
  await flushAsyncTurns();
  assert.equal(fb.textContent, before);

  switchModule(document, "SLIDE");
  await flushAsyncTurns();
  assert.equal(sheetAgg.hidden, true, "sheet aggregate must not leak into SLIDE");

  switchModule(document, "HWP");
  await flushAsyncTurns();
  assert.equal(styleBar.hidden, false);
  assert.equal(paraNumBtn.disabled, false);
  assert.equal(paraMenu.getAttribute("aria-disabled"), "false");
  assert.equal(docStatus.hidden, false);
});

test("a window has no tab strip or module switcher; the File menu opens windows instead of switching", async () => {
  const { document } = await createWorkspaceHarness();
  assert.equal(document.getElementById("tab-strip"), null);
  assert.equal(document.querySelector(".module-switcher"), null);
  assert.doesNotMatch(STYLES_CSS, /\.tab-strip|\.tab-pill|\.mod-btn/, "no tab or module-button styling remains");
  assert.match(STYLES_CSS, /\.eo-doc-style-bar\[hidden\]/);
  assert.equal(document.querySelectorAll('.md-item[data-studio-menu-cmd^="module:"]').length, 0);
  const labels = document.querySelectorAll('.menu-item[data-menu="file"] .md-label').map((l) => l.textContent.trim());
  assert.ok(labels.includes("새 문서") && labels.includes("열기…") && labels.includes("닫기"), labels.join("|"));
});

test("Edit menu cut/copy/paste act on the real selection and the system clipboard", async () => {
  const selection = createSelectionHolder();
  const clipboard = createFakeClipboard();
  const { document, sandbox, userClick } = await createWorkspaceHarness({ selection, clipboard, transformHtml: demoHtml });
  const docEditor = document.getElementById("doc-editor");
  const para = docEditor.querySelector("p");
  const textNode = firstTextNode(para);
  const original = textNode.data;
  const fb = document.getElementById("status-command-feedback");

  userClick(document.querySelector('.md-item[data-studio-menu-cmd="clip-cut"]'));
  await flushAsyncTurns();
  assert.equal(para.textContent, original, "cut without a selection must not erase the paragraph");
  assert.match(fb.textContent, /선택/);

  selectTextRange(selection, document, textNode, 2, 6);
  const picked = original.slice(2, 6);
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="clip-copy"]'));
  await flushAsyncTurns();
  assert.equal(clipboard.text, picked);
  assert.equal(para.textContent, original);

  userClick(document.querySelector('.md-item[data-studio-menu-cmd="clip-cut"]'));
  await flushAsyncTurns();
  assert.equal(clipboard.text, picked);
  assert.equal(para.textContent, original.slice(0, 2) + original.slice(6));

  clipboard.text = "[붙임]";
  selectTextRange(selection, document, textNode, 0, 0);
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="clip-paste"]'));
  await flushAsyncTurns();
  assert.equal(para.textContent, "[붙임]" + original.slice(0, 2) + original.slice(6));

  selection.removeAllRanges();
  sandbox.dispatchWindowKeydown({ key: "z", ctrlKey: true });
  await flushAsyncTurns();
  sandbox.dispatchWindowKeydown({ key: "z", ctrlKey: true });
  await flushAsyncTurns();
  assert.equal(docEditor.querySelector("p").textContent, original);
});

test("the symbol table opens a picker dialog, inserts at the caret and keeps the paragraph's inline runs, in DOC and in the Hangul fallback", async () => {
  for (const moduleName of ["DOC", "HWP"]) {
    const selection = createSelectionHolder();
    const { document, userClick } = await createWorkspaceHarness({ selection });
    switchModule(document, moduleName);
    await flushAsyncTurns();
    const editor = document.getElementById("doc-editor");
    editor.innerHTML = '<p>앞 <span class="eo-run" style="font-weight: 700">굵은글씨</span> 뒤</p>';
    const para = editor.querySelector("p");
    const run = editor.querySelector("span.eo-run");
    selectTextRange(selection, document, firstTextNode(run), 2, 2);

    userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
    await flushAsyncTurns();
    const symDlg = document.getElementById("symbol-picker-dialog");
    assert.equal(symDlg.open, true, moduleName + ": opens symbol picker dialog");
    const tabs = [...document.querySelectorAll("#symbol-picker-tabs [data-sym-cat]")].map((tab) => tab.textContent);
    if (moduleName === "DOC") assert.deepEqual(tabs, ["기호", "특수 문자"], "the Word symbol dialog has two tabs");
    else assert.ok(tabs.length >= 5, "has symbol categories");
    userClick(document.getElementById("btn-symbol-insert"));
    await flushAsyncTurns();
    assert.equal(symDlg.open, false);

    assert.equal(editor.querySelector("span.eo-run"), run, moduleName + ": the run element survives");
    assert.equal(run.getAttribute("style"), "font-weight: 700", moduleName + ": its formatting survives");
    assert.equal(run.textContent, "굵은※글씨", moduleName + ": the symbol lands at the caret");
    assert.equal(para.textContent, "앞 굵은※글씨 뒤", moduleName);
    assert.equal(editor.querySelector(".eo-hwp-field"), null, moduleName + ": the symbol table is not the field command");
    assert.equal(document.getElementById("status-command-feedback").textContent, moduleName === "HWP" ? "문자표 기호 삽입 완료 (※)" : "기호 삽입 완료 (※)");
  }
});

test("bootstrap IPC failure shows an error with retry and never claims macOS on Windows", async () => {
  let failBootstrap = true;
  const { document, sandbox, userClick } = await createWorkspaceHarness({
    platform: "Win32",
    testIpc: async (command) => {
      if (command === "get_workspace_bootstrap") {
        if (failBootstrap) throw new Error("서버 연결 거부");
        return {
          platform: "Windows",
          shortcutModifier: "Ctrl",
          recentFormatFilters: ["전체"],
          openTabs: [{ id: "tab-doc", title: "보고서.docx", module: "DOC", isPinned: true }],
        };
      }
      if (command === "get_ribbon_category_commands") {
        return { commands: [{ id: "document-home-bold", title: "굵게", shortcut: "Cmd+B" }] };
      }
      return { status: "ok" };
    },
  });
  await flushAsyncTurns();
  const banner = document.getElementById("bootstrap-error");
  assert.ok(banner, "bootstrap error banner must exist");
  assert.equal(banner.hidden, false);
  assert.match(document.getElementById("bootstrap-error-text").textContent, /서버 연결 거부/);
  assert.doesNotMatch(document.getElementById("shortcut-hint").textContent, /⌘/);
  assert.equal(sandbox.__EASYOFFICE_RIBBON_CATALOG__ !== undefined, true);

  failBootstrap = false;
  userClick(document.getElementById("btn-bootstrap-retry"));
  await flushAsyncTurns(10);
  assert.equal(banner.hidden, true);
  assert.equal(document.title, "보고서.docx — EasyOffice".replace("보고서.docx", document.defaultView.__EASYOFFICE_WINDOW_BRIDGE__.instance.getDocumentName("DOC")));
  assert.equal(document.defaultView.__EASYOFFICE_WINDOW_BRIDGE__.instance.getDocumentName("DOC"), "보고서.docx");
  assert.ok(commandItem(document, "document-home-bold"), "menu item for the catalog command is present after retry");
  assert.equal(document.getElementById("shortcut-hint").textContent, "Ctrl+/");
});

test("mod-symbol dialog cancels safely, inserts chosen glyphs in DOC, SHEET (formula/protection-safe + undo), and SLIDE", async () => {
  const { document, sandbox, userClick, host } = await createWorkspaceHarness();
  const pressEsc = (dlg) => document.dispatchEvent({ type: "keydown", key: "Escape", target: dlg, preventDefault() {}, stopPropagation() {} });
  const editor = document.getElementById("doc-editor");
  editor.innerHTML = '<p>앞 <span class="eo-run" style="font-weight: 700">끝런</span></p>';
  const run = editor.querySelector("span.eo-run");

  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  const symDlg = document.getElementById("symbol-picker-dialog");
  assert.equal(symDlg.open, true);
  pressEsc(symDlg);
  assert.equal(symDlg.open, false);
  assert.equal(run.textContent, "끝런", "canceling symbol dialog inserts nothing");

  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  userClick(document.getElementById("btn-symbol-insert"));
  await flushAsyncTurns();
  assert.equal(run.textContent, "끝런※", "appended inside the trailing .eo-run when there is no selection");

  switchModule(document, "SHEET");
  await flushAsyncTurns();
  const b2 = document.querySelector('#pane-sheet td[data-cell="B2"]');
  const f2 = document.querySelector('#pane-sheet td[data-cell="F2"]');
  const beforeB2 = b2.textContent;
  f2.focus();
  f2.textContent = "=SUM(B2:E2)";
  f2.dispatchEvent({ type: "input", target: f2 });
  f2.dispatchEvent({ type: "keydown", key: "Enter", target: f2 });
  await flushAsyncTurns(8);
  f2.focus();
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  userClick(document.getElementById("btn-symbol-insert"));
  await flushAsyncTurns(6);
  assert.equal(f2.dataset.formula, "=SUM(B2:E2)", "non-editing symbol insertion must not destroy formula cell");

  const b3 = document.querySelector('#pane-sheet td[data-cell="B3"]');
  b3.focus();
  b3.textContent = "항목";
  b3.dispatchEvent({ type: "input", target: b3 });
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  userClick(document.getElementById("btn-symbol-insert"));
  await flushAsyncTurns(6);
  assert.equal(b3.textContent, "항목※", "editing cell splices symbol cleanly");
  b3.dispatchEvent({ type: "keydown", key: "Enter", target: b3 });
  await flushAsyncTurns(6);

  b2.focus();
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  const arrowTab = document.querySelector('#symbol-picker-tabs [data-sym-cat="arrow"]');
  assert.ok(arrowTab);
  userClick(arrowTab);
  const arrowBtn = document.querySelector('#symbol-picker-grid [data-symbol-char="→"]');
  assert.ok(arrowBtn);
  userClick(arrowBtn);
  userClick(document.getElementById("btn-symbol-insert"));
  await flushAsyncTurns(6);
  assert.ok(b2.textContent.endsWith("→"), "chosen arrow glyph inserted cleanly into active sheet cell");
  sandbox.dispatchWindowKeydown({ key: "z", ctrlKey: true });
  await flushAsyncTurns(6);
  assert.equal(b2.textContent, beforeB2, "Ctrl+Z undoes sheet symbol insertion cleanly");

  host.__EASYOFFICE_SHEET_LAYOUT__.setProtect("Sheet1", { on: true, deny: host.__EASYOFFICE_SHEET_PROTECT__.FLAG_NAMES });
  b2.focus();
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  userClick(document.getElementById("btn-symbol-insert"));
  await flushAsyncTurns(6);
  assert.equal(b2.textContent, beforeB2, "protected sheet blocks symbol overwrite");

  switchModule(document, "SLIDE");
  await flushAsyncTurns();
  userClick(document.querySelector('.md-item[data-studio-menu-cmd="mod-symbol"]'));
  await flushAsyncTurns();
  const generalTab = document.querySelector('#symbol-picker-tabs [data-sym-cat="general"]');
  userClick(generalTab);
  userClick(document.querySelector('#symbol-picker-grid [data-symbol-char="※"]'));
  userClick(document.getElementById("btn-symbol-insert"));
  await flushAsyncTurns(6);
  const lower = document.getElementById("slide-lower-zone");
  assert.ok(lower.textContent.includes("※"), "mod-symbol appends chosen symbol into slide content");
});

test("start window (?module=START) blocks document editing and saving shortcuts while allowing palette and theme shortcuts", async () => {
  const { document, sandbox } = await createWorkspaceHarness({ search: "?module=START&win=main" });
  await flushAsyncTurns(10);
  const editor = document.getElementById("doc-editor");
  const beforeHtml = editor.innerHTML;
  const fb = document.getElementById("status-command-feedback");
  const beforeFb = fb.textContent;

  for (const combo of [
    { key: "s", ctrlKey: true },
    { key: "S", ctrlKey: true, shiftKey: true },
    { key: "b", ctrlKey: true },
    { key: "z", ctrlKey: true },
    { key: "y", ctrlKey: true },
    { key: "=", ctrlKey: true },
  ]) {
    const ev = sandbox.dispatchWindowKeydown(combo);
    await flushAsyncTurns(4);
    assert.equal(ev.defaultPrevented, false, "start window must not intercept " + JSON.stringify(combo));
  }
  assert.equal(editor.innerHTML, beforeHtml, "background DOC editor untouched");
  assert.equal(fb.textContent, beforeFb, "no save or format feedback in start window");

  const themeEv = sandbox.dispatchWindowKeydown({ key: "d", ctrlKey: true, altKey: true });
  await flushAsyncTurns(4);
  assert.equal(themeEv.defaultPrevented, true, "theme shortcut still works in start window");
});

test("session restore rejects unsafe inline schemes like javascript, vbscript, data, and file URLs", async () => {
  const badUrls = [
    "javascript:alert(1)",
    "vbscript:msgbox",
    "data:text/html,<script>alert(1)</script>",
    "file:///etc/passwd",
    "//evil.example/payload",
    "jav\u0000ascript:alert(1)",
  ];
  for (const badUrl of badUrls) {
    const maliciousRecord = {
      version: 1,
      dirty: true,
      snapshot: {
        activeModule: "DOC",
        docTabs: {
          DOC: {
            editorNodes: [
              {
                t: "el",
                tag: "a",
                attrs: { href: badUrl },
                data: {},
                children: [{ t: "text", text: "링크" }],
              },
            ],
            layoutStyle: {},
          },
          HWP: null,
        },
        sheets: {},
        sheetRowCounts: {},
        slides: [],
      },
    };
    const storage = createMemoryStorage({ [AUTOSAVE_KEY]: JSON.stringify(maliciousRecord) });
    const { document } = await createWorkspaceHarness({ localStorage: storage });
    await flushAsyncTurns(10);
    const editor = document.getElementById("doc-editor");
    assert.equal(editor.querySelectorAll('a[href^="javascript:"], a[href^="data:"], a[href^="file:"], a[href^="vbscript:"]').length, 0);
    assert.ok(editor.querySelector("p"), "default document remains when unsafe url is rejected");
  }
});

test("pure selection and cell clicks do not trigger unnecessary autosave serialization", async () => {
  const storage = createMemoryStorage();
  const { document, sandbox, userClick, advanceTimers } = await createWorkspaceHarness({ localStorage: storage });
  await flushAsyncTurns(10);
  assert.equal(storage.getItem(AUTOSAVE_KEY), null, "starts empty");

  switchModule(document, "SHEET");
  await flushAsyncTurns();
  const b2 = document.querySelector('#pane-sheet td[data-cell="B2"]');
  assert.ok(b2, "B2 cell materialized in sheet pane");
  userClick(b2);
  await flushAsyncTurns(5);
  advanceTimers(2000);
  await flushAsyncTurns(5);
  assert.equal(storage.getItem(AUTOSAVE_KEY), null, "plain cell click must not trigger autosave timer");
});


