import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { loadUiModule } from "./test-support/load-ui-module.mjs";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { readText } from "./test-support/read-text.mjs";
import { itemTable } from "./test-support/rust-menu-table.mjs";
import { WORD_WEB_ONLY } from "./test-support/word-web-only.mjs";

// The native menu bar (PD-102, macOS only since PD-121): the Rust table and the page's list name the same ids and
// actions, the page runs them through the shortcut handlers, and the shell grants the page nothing for it. The page's
// own menu row is drawn on every OS, as in the reference app.

const REPO = new URL("../", import.meta.url);
const read = (rel) => readText(fileURLToPath(new URL(rel, REPO)));
const CHROME_JS = new URL("crates/easyoffice-app/ui/shell-chrome.js", REPO);
const HWP_MENU_JS = new URL("crates/easyoffice-app/ui/native-menu-hwp.js", REPO);
const DOC_MENU_JS = new URL("crates/easyoffice-app/ui/native-menu-doc.js", REPO);
const SHEET_MENU_JS = new URL("crates/easyoffice-app/ui/native-menu-sheet.js", REPO);

function rustItems() {
  const source = read("crates/easyoffice-desktop/src/native_menu/items.rs");
  const table = itemTable(source);
  const items = [...table.matchAll(/item\(\s*"([^"]+)",\s*"([^"]+)",\s*(None|Some\("([^"]+)"\)),\s*"([^"]+)",?\s*\)/g)];
  return items.map((m) => ({ id: m[1], label: m[2], accelerator: m[4] ?? null, action: m[5] }));
}

function chromeTable() {
  const env = { setTimeout, clearTimeout };
  loadUiModule(HWP_MENU_JS, env);
  loadUiModule(DOC_MENU_JS, env);
  loadUiModule(SHEET_MENU_JS, env);
  loadUiModule(CHROME_JS, env);
  return env.__EASYOFFICE_NATIVE_MENU_TABLE__;
}

test("the Rust menu table and the page's native menu list are the same ids with the same actions", () => {
  const rust = rustItems();
  assert.ok(rust.length >= 10, "the Rust table was parsed");
  const page = chromeTable().NATIVE_MENU_ACTIONS;
  const byName = (a, b) => a.localeCompare(b);
  assert.deepEqual(Object.keys(page).sort(byName), rust.map((r) => r.id).sort(byName));
  for (const { id, action } of rust) assert.equal(page[id], action, id);
});

test("a menu id runs the page action of the same name as its shortcut, with its argument", () => {
  const { runNativeMenuAction } = chromeTable();
  const calls = [];
  const actions = new Proxy({}, { get: (_t, name) => (arg) => calls.push([String(name), arg]) });
  for (const id of ["file:save", "file:new", "view:zoom-100", "edit:find"]) assert.equal(runNativeMenuAction(id, actions), true, id);
  assert.deepEqual(calls, [["studio-save", undefined], ["file-new", undefined], ["studio-cmd", "view-zoom"], ["find", undefined]]);
});

test("unknown ids, inherited property names and missing actions run nothing", () => {
  const { runNativeMenuAction } = chromeTable();
  const calls = [];
  const actions = { "studio-save": () => calls.push("save") };
  for (const id of ["", "file:unknown", "constructor", "__proto__", "toString", "file:save\u0000", "FILE:SAVE"]) {
    assert.equal(runNativeMenuAction(id, actions), false, JSON.stringify(id));
  }
  assert.equal(runNativeMenuAction("file:close", actions), false, "the page has no handler for it");
  assert.deepEqual(calls, []);
});

// The reference app's menu event ids (`menu.rs`: 표 Select Cells / Merge Cells / Split Cells, 보기 Zoom In / Zoom
// Out / Actual Size / Fit Page / Fit Width): inside the Hangul editor each native item is that editor command.
const EXPECTED_EDITOR_COMMANDS = {
  "file:page-setup": "page:setup",
  "view:zoom-in": "view:zoom-in",
  "view:zoom-out": "view:zoom-out",
  "view:zoom-100": "view:zoom-100",
  "view:zoom-fit-page": "view:zoom-fit-page",
  "view:zoom-fit-width": "view:zoom-fit-width",
  "view:zoom-dialog": "view:zoom-dialog",
  "view:toolbar-labels": "view:toolbar-labels",
  "view:form-mode": "view:form-mode",
  "view:ctrl-marks": "view:ctrl-mark",
  "view:para-marks": "view:para-mark",
  "view:doc-grid": "view:toggle-grid",
  "page:paper": "page:setup",
  "page:header": "page:header-create",
  "page:footer": "page:footer-create",
  "page:columns": "page:col-settings",
  "insert:shape": "insert:shape",
  "insert:image": "insert:image",
  "insert:footnote": "insert:footnote",
  "insert:endnote": "insert:endnote",
  "insert:symbol": "insert:symbols",
  "insert:link": "insert:hyperlink",
  "insert:field": "insert:field",
  "format:bold": "format:bold",
  "format:italic": "format:italic",
  "format:underline": "format:underline",
  "format:strike": "format:strikethrough",
  "format:superscript": "format:superscript",
  "format:subscript": "format:subscript",
  "format:style": "format:style-dialog",
  "format:justify": "format:align-justify",
  "format:para-numbering": "format:toggle-numbering",
  "format:para-bullet": "format:toggle-bullet",
  "format:indent-in": "format:level-increase",
  "format:indent-out": "format:level-decrease",
  "table:insert": "table:create",
  "table:cell-select": "table:cell-selection-enter",
  "table:merge": "table:cell-merge",
  "table:cell-split": "table:cell-split",
  "table:hwp-split": "table:split",
  "format:hwp-char-shape": "format:char-shape",
  "format:hwp-para-shape": "format:para-shape",
  "table:col-equal": "table:cell-width-equal",
  "table:border-bg": "table:border-each",
  "table:cell-props": "table:cell-props",
  "table:hwp-border": "table:border-each",
  "edit:undo": "edit:undo",
  "edit:redo": "edit:redo",
  "edit:cut": "edit:cut",
  "edit:copy": "edit:copy",
  "edit:find": "edit:find",
  "edit:replace": "edit:find-replace",
};

// The official 한글 menu pages (PD-396): the commands the native bar adds to those above, each the editor's own command.
const OFFICIAL_EDITOR_COMMANDS = {
  "edit:format-copy": "edit:format-copy",
  "edit:delete": "edit:delete",
  "edit:find-again": "edit:find-again",
  "edit:goto": "edit:goto",
  "view:border-transparent": "view:border-transparent",
  "view:clip": "view:toggle-clip",
  "view:grid-settings": "view:grid-settings",
  "view:toolbox-basic": "view:toolbox-basic",
  "view:toolbox-format": "view:toolbox-format",
  "insert:textbox": "insert:textbox",
  "insert:equation": "insert:equation",
  "insert:bookmark": "insert:bookmark",
  "page:break": "page:break",
  "page:column-break": "page:column-break",
  "page:page-border": "page:page-border",
  "page:new-number": "page:new-page-num",
  "page:page-number": "page:page-number",
  "page:section-break": "page:section-break",
  "page:section-settings": "page:section-settings",
  "table:insert-row-col": "table:insert-row-col",
  "table:delete-row-col": "table:delete-row-col",
  "table:block-formula": "table:block-formula",
  "table:sum": "table:block-sum",
  "table:block-avg": "table:block-avg",
  "table:block-product": "table:block-product",
  "tool:options": "tool:options",
  "tool:review-history": "edit:document-history",
};

test("the native menu ids that reach the Hangul editor map to the editor's command ids", () => {
  const { EMBED_EDITOR_COMMANDS, NATIVE_MENU_ACTIONS } = chromeTable();
  for (const [id, command] of Object.entries({ ...EXPECTED_EDITOR_COMMANDS, ...OFFICIAL_EDITOR_COMMANDS })) {
    assert.equal(EMBED_EDITOR_COMMANDS[id], command, id);
  }
  const rust = new Map(rustItems().map((r) => [r.id, r]));
  for (const id of Object.keys(EMBED_EDITOR_COMMANDS)) assert.ok(rust.has(id), `${id} is in the Rust table`);
  // Items that exist only for the editor have no page action of their own: they are the `hwp-editor` ones, and each
  // has its editor command.
  const editorOnly = Object.keys(NATIVE_MENU_ACTIONS).filter((id) => NATIVE_MENU_ACTIONS[id] === "hwp-editor");
  assert.ok(editorOnly.length >= 50, "the editor's commands are in the table");
  for (const id of editorOnly) assert.ok(Object.hasOwn(EMBED_EDITOR_COMMANDS, id), `${id} has an editor command`);
  assert.deepEqual(
    editorOnly.sort((a, b) => a.localeCompare(b)),
    rustItems().filter((r) => r.action === "hwp-editor").map((r) => r.id).sort((a, b) => a.localeCompare(b)),
  );
  // The official Ctrl+Alt+T is 새 탭: 셀 선택 has no key of its own.
  assert.equal(rust.get("table:cell-select").accelerator, null);
  assert.equal(rust.get("view:zoom-100").accelerator, "CmdOrCtrl+0");
  assert.deepEqual(["table:cell-select", "table:merge", "table:cell-split"].map((id) => rust.get(id).label), ["셀 선택", "셀 합치기", "셀 나누기"]);
});

test("outside the Hangul editor the editor-only items run nothing and the shared ones keep their page action", () => {
  const { runNativeMenuAction } = chromeTable();
  const calls = [];
  const actions = { "hwp-editor": (_arg, id) => calls.push(["editor", id]), "studio-cmd": (cmd) => calls.push(["page", cmd]) };
  for (const id of ["table:cell-select", "table:merge"]) assert.equal(runNativeMenuAction(id, actions), true, id);
  assert.deepEqual(calls, [["editor", "table:cell-select"], ["page", "table-merge"]]);
});

// The reference app's file menu ends in `Export PDF...` (CmdOrCtrl+E) and `Print...` (CmdOrCtrl+P). Both act on the
// Hangul editor's pages, so they run the actions the editor's own 파일 menu and its Ctrl+P already run and have no item
// in the page's menu row (like the editor-only cell items); the native items are grayed out outside the editor window.
test("the native file menu has PDF export and print with the reference keys, run through the page actions", async () => {
  const rust = new Map(rustItems().map((r) => [r.id, r]));
  assert.deepEqual(
    ["file:export-pdf", "file:print"].map((id) => [rust.get(id).label, rust.get(id).accelerator, rust.get(id).action]),
    [["PDF로 저장하기", null, "hwp-export-pdf"], ["인쇄…", "CmdOrCtrl+P", "print"]],
  );
  const { NATIVE_MENU_ACTIONS, EMBED_ONLY_ACTIONS } = chromeTable();
  assert.equal(NATIVE_MENU_ACTIONS["file:export-pdf"], "hwp-export-pdf");
  assert.equal(NATIVE_MENU_ACTIONS["file:print"], "print");
  assert.deepEqual([...EMBED_ONLY_ACTIONS], ["hwp-export-pdf", "hwp-save-as"]);
  const html = read("crates/easyoffice-app/ui/index.html");
  const menu = html.slice(html.indexOf('<div class="studio-menubar"'), html.indexOf('class="topbar-actions"'));
  assert.ok(!/export-pdf|PDF로 내보내기/.test(menu), "no page menu item for PDF export: the editor's own 파일 menu has it");
  assert.ok(/data-studio-menu-cmd="print"/.test(menu), "print is in the page menu for the document, sheet and slide modules");
  const { document } = await createWorkspaceHarness();
  await flushAsyncTurns(10);
  const run = document.defaultView.__EASYOFFICE_NATIVE_MENU__;
  const feedback = () => document.getElementById("status-command-feedback").textContent;
  assert.equal(run("file:export-pdf"), true, "the page has the handler");
  await flushAsyncTurns(4);
  assert.match(feedback(), /PDF로 내보내기는 데스크톱 앱의 한글 편집기에서만/, "outside the editor window it only says it is unavailable");
  // Print runs the print of the module in front (office-print.js, tested in test-webui-office-print.mjs).
  assert.equal(run("file:print"), true, "the page has the handler");
  await flushAsyncTurns(4);
});

// The page-side behaviour behind each kind of native action: the page element a native item clicks.
const PAGE_ITEM_SELECTORS = {
  "studio-cmd": (cmd) => `.md-item[data-studio-menu-cmd="${cmd}"]`,
  "verify-act": (act) => `.md-item[data-verify-act="${act}"]`,
  "base-act": (act) => `.md-item[data-base-act="${act}"]`,
  "slide-act": (act) => `.md-item[data-slide-act="${act}"]`,
  "window-new": (kind) => `[data-window-new="${kind.toUpperCase()}"]`,
  export: (fmt) => `.md-item[data-export-format="${fmt}"]`,
  "export-dialog": () => ".md-item[data-export-dialog]",
  theme: (mode) => `[data-theme-mode-choice="${mode}"]`,
  "update-check": () => "[data-update-check-toggle]",
};

test("every menu id is handled by the real page; the page-item ids reach an existing page item and the find, zoom and about items act", async () => {
  const { document } = await createWorkspaceHarness();
  await flushAsyncTurns(10);
  const run = document.defaultView.__EASYOFFICE_NATIVE_MENU__;
  assert.equal(typeof run, "function");
  for (const { id, action } of rustItems()) {
    const [name, argument] = action.split(":");
    const selector = PAGE_ITEM_SELECTORS[name];
    if (selector) assert.ok(document.querySelector(selector(argument)), `${id} has its page item`);
  }
  for (const id of ["edit:find", "edit:replace", "view:zoom-in", "view:zoom-out", "view:zoom-100", "app:about"]) assert.equal(run(id), true, id);
  await flushAsyncTurns(4);
  assert.equal(document.getElementById("find-dialog").open, true, "Find opens the find dialog in a document window");
  assert.equal(document.getElementById("find-replace-row").hidden, false, "the last find item was Replace");
  assert.equal(document.getElementById("status-zoom-label").textContent, "100%", "zoom in, zoom out, then the 100% command as Ctrl+0");
  assert.equal(document.getElementById("about-dialog").open, true, "About opens the dialog");
  assert.equal(run("nope"), false);
});

// How a page menu item is named in the native table: the generic kinds name themselves, the rest are
// the items that already had their own action (a shortcut handler or the About dialog).
const OWN_ACTIONS = {
  "data-file-open": "file-open",
  "data-window-close": "window-close",
  "data-about-open": "about",
  "data-recent-dialog-open": "recent-dialog",
  "data-save-as-generic": "file-save-as",
  "data-export-dialog": "export-dialog:open",
};
const OWN_STUDIO_COMMANDS = { "studio-save": "studio-save", find: "find", replace: "replace", print: "print" };
// Visible only in the Hangul editor window, where the whole menu row is hidden.
const NEVER_VISIBLE = ["data-hwp-save-as"];

function pageMenuItemActions() {
  const html = read("crates/easyoffice-app/ui/index.html");
  const menu = html.slice(html.indexOf('<div class="studio-menubar"'), html.indexOf('class="topbar-actions"'));
  const found = [];
  for (const m of menu.matchAll(/<(?:div|button)\b[^>]*>/g)) {
    const tag = m[0];
    // nosemgrep: detect-non-literal-regexp name은 시험이 넘기는 속성 이름 리터럴이다
    const attr = (name) => tag.match(new RegExp(`\\b${name}="([^"]*)"`))?.[1];
    if (attr("data-studio-menu-cmd")) found.push(attr("data-save-as-generic") ? OWN_ACTIONS["data-save-as-generic"] : OWN_STUDIO_COMMANDS[attr("data-studio-menu-cmd")] ?? `studio-cmd:${attr("data-studio-menu-cmd")}`);
    else if (attr("data-verify-act")) found.push(`verify-act:${attr("data-verify-act")}`);
    else if (attr("data-window-new")) found.push(`window-new:${attr("data-window-new").toLowerCase()}`);
    else if (attr("data-export-format")) found.push(`export:${attr("data-export-format")}`);
    else if (attr("data-theme-mode-choice")) found.push(`theme:${attr("data-theme-mode-choice")}`);
    else if (attr("data-hwp-web-cmd")) found.push("hwp-editor");
    else if (tag.includes("data-update-check-toggle")) found.push("update-check");
    else {
      const own = Object.keys(OWN_ACTIONS).find((name) => tag.includes(name));
      const hidden = NEVER_VISIBLE.find((name) => tag.includes(name));
      if (own) found.push(OWN_ACTIONS[own]);
      else assert.ok(hidden || !/data-(?:studio|window|file|hwp|theme|update|about|recent)/.test(tag), `unclassified page menu item ${tag}`);
    }
  }
  return found;
}

test("every item of the page's menu bar is in the native menu (nothing is lost on macOS)", () => {
  const native = new Set(rustItems().map((r) => r.action));
  // The edit items macOS draws as system items still keep their table entry (the page menu has them).
  const missing = pageMenuItemActions().filter((action) => !native.has(action) && !WORD_WEB_ONLY.has(action.replace(/^studio-cmd:/, "")));
  assert.deepEqual([...new Set(missing)], []);
  assert.ok(pageMenuItemActions().length >= 60, "the page menu was parsed");
});

test("the page menu row is drawn in every window of every OS, the desktop shell included (the reference app does the same)", async () => {
  for (const platform of ["Win32", "Linux x86_64", "MacIntel"]) {
    const shell = await createWorkspaceHarness({ platform, shellCommands: { get_workspace_bootstrap: () => null } });
    await flushAsyncTurns(10);
    assert.equal(shell.document.getElementById("app").dataset.nativeMenu, undefined, `${platform}: no flag hides the row`);
    assert.ok(shell.document.querySelector(".studio-menubar .menu-title"), platform);
  }
  const css = read("crates/easyoffice-app/ui/shell.css");
  assert.ok(!css.includes("data-native-menu") && !/\.studio-menubar \{ display: none/.test(css), "no rule hides the menu row");
  const hwp = read("crates/easyoffice-app/ui/workspace-session.js");
  assert.ok(!hwp.includes("nativeMenu"), "the page no longer marks the window as having a native menu");
});

test("Actual size (view:zoom-100 and the page menu's 100% item) resets any zoom to 100%, not the next step", async () => {
  const { document } = await createWorkspaceHarness();
  await flushAsyncTurns(10);
  const run = document.defaultView.__EASYOFFICE_NATIVE_MENU__;
  const label = () => document.getElementById("status-zoom-label").textContent;
  const stageZoom = () => document.querySelector(".canvas-stage").style.zoom;
  const pageItem = document.querySelector('[data-studio-menu-cmd="view-zoom"]');
  assert.ok(pageItem, "the page menu has the 100% item");
  for (const [name, reset] of [["native view:zoom-100", () => run("view:zoom-100")], ["page menu item", () => pageItem.click()]]) {
    for (const steps of [0, 1, 2, 3]) {
      for (let i = 0; i < steps; i += 1) run("view:zoom-in");
      reset();
      await flushAsyncTurns(6);
      assert.equal(label(), "100%", `${name} after ${steps} zoom-in`);
      assert.equal(stageZoom(), "100%", `${name} stage after ${steps} zoom-in`);
    }
    reset();
    await flushAsyncTurns(6);
    assert.equal(label(), "100%", `${name} twice in a row stays at 100%`);
  }
});

test("Find goes to the editor's own find command in the Hangul window, to the find dialog in the document and sheet, and to the palette elsewhere", () => {
  const app = read("crates/easyoffice-app/ui/app.js");
  assert.match(app, /activeModule === "HWP" && hwpHost\.isEmbedActive\(\)/);
  assert.match(app, /id: mode === "find" \? "edit:find" : "edit:find-replace"/);
  assert.match(app, /findReplace\.open\(mode\)[^\n]*togglePaletteModal/);
  const router = read("apps/hwp-studio/src/embed/rpc-router.ts");
  assert.match(router, /case 'automation\.execute'/, "the embed port already carries editor commands");
});

test("in the Hangul window the zoom and cell items are sent to the editor over the embed port, Actual Size (Cmd+0) included", () => {
  const app = read("crates/easyoffice-app/ui/app.js");
  assert.match(app, /Object\.hasOwn\(EMBED_EDITOR_COMMANDS, id\) && editorCommand\(id\)/);
  assert.match(app, /activeModule !== "HWP" \|\| !hwpHost\.isEmbedActive\(\)/);
  assert.match(app, /hwpHost\.call\("automation\.execute", \{ id: EMBED_EDITOR_COMMANDS\[menuId\], allowDialog: true \}\)/);
  assert.equal(chromeTable().EMBED_EDITOR_COMMANDS["view:zoom-100"], "view:zoom-100");
});

test("file items reach the same handlers as their shortcuts", async () => {
  const { document } = await createWorkspaceHarness();
  await flushAsyncTurns(10);
  for (const id of ["file:new", "file:open", "file:open-recent", "file:save", "file:save-as", "file:close"]) {
    assert.equal(document.defaultView.__EASYOFFICE_NATIVE_MENU__(id), true, id);
  }
  await flushAsyncTurns(6);
});

test("the shell installs the native menu on macOS only and grants the page no event permission", () => {
  const main = read("crates/easyoffice-desktop/src/main.rs");
  assert.match(main, /#\[cfg\(target_os = "macos"\)\]\s*\{\s*app\.manage\(menu_state::MenuStates::default\(\)\);\s*native_menu::install\(app\)\?;/);
  assert.ok(!/set_menu/.test(main), "Windows and Linux get no menu bar at all");
  const capability = JSON.parse(read("crates/easyoffice-desktop/capabilities/main-window.json"));
  assert.ok(capability.permissions.every((p) => !p.includes("event") && !p.startsWith("core:")), "no event or core permission is added for the menu");
  const menu = read("crates/easyoffice-desktop/src/native_menu.rs");
  assert.match(menu, /window\.eval\(&script\)/, "items are delivered by evaluating a fixed script in the focused window");
  assert.ok(!/emit_to|\.emit\(/.test(menu), "no event is emitted to the page");
});

// The macOS edit menu (reference app `menu.rs:34-46`): undo, redo, cut and copy are menu items with ⌘ keys that run
// in the page; paste stays a system item. A bound key never reaches the page, so a plain text field gets the browser's
// editing command, and the Hangul editor gets its own command.
test("undo, redo, cut and copy run the browser's editing command in a text field and the page's action elsewhere", async () => {
  const { document } = await createWorkspaceHarness();
  await flushAsyncTurns(10);
  const page = document.defaultView;
  const ran = [];
  document.execCommand = (name) => ran.push(name);
  const ids = ["edit:undo", "edit:redo", "edit:cut", "edit:copy"];
  const field = document.getElementById("cmd-search-input");
  field.focus();
  assert.equal(document.activeElement, field);
  for (const id of ids) assert.equal(page.__EASYOFFICE_NATIVE_MENU__(id), true, id);
  assert.deepEqual(ran, ["undo", "redo", "cut", "copy"]);
  field.blur();
  ran.length = 0;
  for (const id of ids) assert.equal(page.__EASYOFFICE_NATIVE_MENU__(id), true, id);
  assert.deepEqual(ran, [], "no text field has the focus: the page's own undo and clipboard actions run");
  assert.equal(chromeTable().TEXT_FIELD_EDIT_COMMANDS["edit:paste"], undefined, "paste is the system item");
});

test("macOS binds the reference keys to the four edit items and ⌘Q to the custom quit item", () => {
  const menu = read("crates/easyoffice-desktop/src/native_menu.rs");
  const keys = menu.slice(menu.indexOf("const MACOS_EDIT_KEYS"), menu.indexOf("];", menu.indexOf("const MACOS_EDIT_KEYS")));
  assert.deepEqual(
    [...keys.matchAll(/\("([a-z:]+)", "([^"]+)"\)/g)].map((m) => [m[1], m[2]]),
    [["edit:undo", "CmdOrCtrl+Z"], ["edit:redo", "CmdOrCtrl+Shift+Z"], ["edit:cut", "CmdOrCtrl+X"], ["edit:copy", "CmdOrCtrl+C"]],
  );
  assert.match(menu, /pub const QUIT_ID: &str = "app:quit";/);
  assert.match(menu, /const QUIT_ACCELERATOR: &str = "CmdOrCtrl\+Q";/);
  assert.match(menu, /"EasyOffice 끝내기"/);
  const build = read("crates/easyoffice-desktop/src/native_menu/build.rs");
  assert.ok(build.includes("QUIT_ID => builder.item(&quit_item(app)?)") && !build.includes(".quit()"), "no system quit item");
  const layout = read("crates/easyoffice-desktop/src/native_menu/layout.rs");
  assert.match(layout, /const APP: MenuSpec = menu\(\s*"EasyOffice",[^;]*QUIT_ID,\s*\],\s*\);/, "the application menu ends in the custom quit item");
  const chrome = read("crates/easyoffice-app/ui/shell-chrome.js");
  assert.ok(!chrome.includes("app:quit"), "the page cannot quit the app");
});

// The macOS menu names a shared command like the page does (a label must say what the command does).
test("the native labels of the shared style, paper and justify commands are the page's labels", () => {
  const html = read("crates/easyoffice-app/ui/index.html");
  const pageLabels = (cmd) =>
    // nosemgrep: detect-non-literal-regexp cmd는 아래 for 문이 넘기는 명령 이름 리터럴이다
    [...html.matchAll(new RegExp(`data-studio-menu-cmd="${cmd}"[^>]*><span class="md-label">([^<]+)</span>`, "g"))].map((m) => m[1]);
  for (const cmd of ["home-style", "layout-paper", "para-shape", "mod-header", "mod-footer"]) {
    const native = rustItems().filter((item) => item.action === `studio-cmd:${cmd}`).map((item) => item.label);
    assert.ok(native.length > 0, cmd);
    assert.deepEqual([...new Set(pageLabels(cmd))].sort((a, b) => a.localeCompare(b)), [...new Set(native)].sort((a, b) => a.localeCompare(b)), cmd);
  }
  // A name that the page's menu row does not have is only the editor's own command (PD-134, PD-396: 모양 복사, 개체 속성).
  assert.ok(rustItems().filter((item) => /모양 복사|개체 속성/.test(item.label)).every((item) => item.action === "hwp-editor"));
  // 글자 모양 and 문단 모양 are the Hangul editor's own dialogs (PD-134: a name must do what it says), so they run in the editor only.
  for (const label of ["글자 모양…", "문단 모양…"]) assert.ok(rustItems().some((item) => item.label === label && item.action === "hwp-editor"), label);
});
