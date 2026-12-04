import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { createWebUiDom, createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { readText } from "./test-support/read-text.mjs";
import { createSelection } from "./test-support/doc-run-harness.mjs";
import { putCaretInFirstTable } from "./test-support/modules.mjs";

// Menu bar (PD-098, step 3a): rhwp-studio markup and behaviour. The menu row follows the window kind (PD-190):
// every ribbon command of a module is reachable from a menu item of its window, except the few that kind has
// no menu for; those stay in the command palette (Cmd+K), which lists every command of the active module.

const UI_DIR = new URL("../crates/easyoffice-app/ui/", import.meta.url);
const read = (name) => readText(fileURLToPath(new URL(name, UI_DIR)));
const MODULES = ["DOC", "HWP", "SHEET", "SLIDE", "PDF"];

async function openModule(mod) {
  const { sandbox } = await createWebUiDom();
  const cat = sandbox.__EASYOFFICE_RIBBON_CATALOG__;
  const offline = sandbox.__EASYOFFICE_CREATE_OFFLINE_RPC__({
    getActiveModule: () => mod,
    ribbonCategoryTools: cat.RIBBON_CATEGORY_TOOLS,
    ribbonStyleLabels: cat.RIBBON_STYLE_LABELS,
    contextualToolBadges: cat.CONTEXTUAL_TOOL_BADGES,
    moduleSpecs: cat.MODULE_SPECS,
    localRibbonState: cat.createDefaultRibbonState(),
  });
  const executed = [];
  const selection = createSelection();
  const harness = await createWorkspaceHarness({
    selection,
    search: `?module=${mod}&win=w-menu-${mod}`,
    testIpc: async (command, payload) => {
      if (command === "execute_ribbon_command") {
        try {
          executed.push(JSON.parse(payload).commandId);
        } catch {
          executed.push(String(payload));
        }
      }
      return offline[command](payload);
    },
  });
  await flushAsyncTurns(20);
  // The table menu's items work on the table the caret is in.
  if (mod === "DOC" || mod === "HWP") putCaretInFirstTable(harness.document, selection);
  return { ...harness, executed, catalog: harness.sandbox.__EASYOFFICE_RIBBON_CATALOG__ };
}

// The ribbon strip is gone (PD-098 step 3b): `*-view-ribbon` (collapse/expand) stays in the catalog
// and the IPC contract but has no menu item, so every other id must be reachable from a menu.
const RIBBON_COLLAPSE_SUFFIX = "-view-ribbon";
const MENU_COMMANDS_PER_MODULE = 27;

const catalogIdsOf = (catalog, mod) =>
  Object.values(catalog.RIBBON_CATEGORY_TOOLS[mod]).flatMap((tools) => tools.map((t) => t.id));
const idsOf = (catalog, mod) => catalogIdsOf(catalog, mod).filter((id) => !id.endsWith(RIBBON_COLLAPSE_SUFFIX));

// An item is shown when neither it nor its menu is hidden by the window kind (`menu-kinds.js`).
const shown = (el) => !el.closest("[hidden]");
const enabledMenuItems = (document) =>
  document.querySelectorAll(".md-item[data-studio-menu-cmd]").filter((el) => shown(el) && el.getAttribute("aria-disabled") !== "true");

// The ribbon commands (suffix after the module prefix) a window kind has no menu item for.
const PALETTE_ONLY = {
  DOC: ["data-autosum", "data-fn-browser", "data-validation"],
  HWP: [
    "insert-chart", "layout-orientation", "layout-margins",
    "data-autosum", "data-fn-browser", "data-sort", "data-validation",
    "review-track", "review-comment", "review-stats", "view-split",
  ],
  SHEET: ["layout-paper", "layout-orientation", "layout-columns", "layout-margins", "review-stats", "mod-chart"],
  SLIDE: ["layout-columns", "layout-margins", "data-autosum", "data-fn-browser", "data-sort", "data-validation", "review-track"],
  PDF: [
    "home-bold", "home-italic", "home-underline", "home-style",
    "insert-table", "insert-chart", "insert-shape", "insert-link",
    "layout-paper", "layout-orientation", "layout-columns", "layout-margins",
    "data-autosum", "data-fn-browser", "data-sort", "data-validation",
    "review-track",
  ],
};
const CLIENT_DIALOG_BY_COMMAND = {
  "document-insert-chart": "doc-chart-dialog",
  "document-insert-shape": "doc-shape-dialog",
  "document-insert-link": "doc-link-dialog",
  "document-data-fn-browser": "doc-fn-dialog",
  "document-review-comment": "doc-comment-dialog",
  "hwp-insert-chart": "doc-chart-dialog",
  "hwp-insert-shape": "doc-shape-dialog",
  "hwp-insert-link": "doc-link-dialog",
  "hwp-data-fn-browser": "doc-fn-dialog",
  "hwp-review-comment": "doc-comment-dialog",
  "sheet-insert-shape": "sheet-shape-dialog",
  "slide-insert-table": "slide-table-dialog",
  "slide-insert-chart": "slide-chart-dialog",
  "slide-insert-shape": "slide-shape-dialog",
  "slide-insert-link": "doc-link-dialog",
  "slide-review-comment": "doc-comment-dialog",
};
const suffixOf = (id) => id.replace(/^[a-z]+-/, "");
const menuIdsOf = (catalog, mod) => idsOf(catalog, mod).filter((id) => !PALETTE_ONLY[mod].includes(suffixOf(id)));

test("the catalog has 140 ribbon commands, five editing modules with 28 each", async () => {
  const { catalog } = await openModule("DOC");
  const all = catalog.allRibbonCommandIds();
  assert.equal(all.length, 140);
  assert.equal(new Set(all).size, 140);
  for (const mod of MODULES) {
    assert.equal(catalogIdsOf(catalog, mod).length, 28, mod);
    assert.equal(idsOf(catalog, mod).length, MENU_COMMANDS_PER_MODULE, mod);
  }
});

for (const mod of MODULES) {
  test(`${mod}: every ribbon command of the module has an enabled menu item`, async () => {
    const { document, catalog } = await openModule(mod);
    const reachable = new Set(enabledMenuItems(document).map((el) => catalog.resolveMenuCommand(el.dataset.studioMenuCmd, mod)).filter(Boolean));
    const missing = idsOf(catalog, mod).filter((id) => !reachable.has(id));
    assert.deepEqual(missing.map(suffixOf), PALETTE_ONLY[mod], `${mod}: ribbon commands without a menu item are the palette-only ones`);
  });

  test(`${mod}: clicking the menu items really executes each ribbon command`, async () => {
    const { document, catalog, executed } = await openModule(mod);
    const clicked = new Map();
    for (const item of enabledMenuItems(document)) {
      const id = catalog.resolveMenuCommand(item.dataset.studioMenuCmd, mod);
      if (id && !clicked.has(id)) clicked.set(id, item);
    }
    const openedDialogs = new Map();
    for (const [id, item] of clicked.entries()) {
      item.click();
      if (id === "doc-mod-mailmerge") {
        const firstVal = document.querySelector("#doc-mailmerge-rows .doc-mm-val");
        if (firstVal) firstVal.value = "확인";
        document.getElementById("btn-doc-mailmerge-apply").click();
        continue;
      }
      const expectedDlgId = CLIENT_DIALOG_BY_COMMAND[id];
      if (expectedDlgId) {
        const dlg = document.getElementById(expectedDlgId);
        openedDialogs.set(id, Boolean(dlg?.open));
        dlg?.close?.();
      }
    }
    // The highlight command asks for its phrase first; the dialog's 확인 runs it.
    if (mod === "PDF") {
      document.getElementById("pdf-highlight-text").value = "문구";
      document.getElementById("btn-pdf-highlight-apply").click();
    }
    // The table of contents asks for its levels first; the dialog's 확인 runs it (a document without headings keeps the dialog open).
    if (mod === "DOC") {
      const editor = document.getElementById("doc-editor");
      editor.insertBefore(Object.assign(document.createElement("h1"), { textContent: "개요" }), editor.firstChild);
      document.getElementById("btn-doc-toc-apply").click();
    }
    await flushAsyncTurns(4 * clicked.size);
    for (const [id, isOpen] of openedDialogs.entries()) {
      assert.equal(isOpen, true, `${id} opens its real modal dialog`);
    }
    // `view-theme` runs the theme toggle itself; interactive dialog commands apply via user confirmation.
    const expected = menuIdsOf(catalog, mod).filter((id) => !id.endsWith("-view-theme") && !Object.hasOwn(CLIENT_DIALOG_BY_COMMAND, id));
    const missing = expected.filter((id) => !executed.includes(id));
    assert.deepEqual(missing, [], `${mod}: menu items that did not run their ribbon command`);
  });
}

test("module-specific items are disabled outside their module and common items stay enabled", async () => {
  const { document } = await openModule("SHEET");
  const state = (cmd) => document.querySelector(`.md-item[data-studio-menu-cmd="${cmd}"]`).getAttribute("aria-disabled");
  assert.equal(state("sheet-mod-pivot"), "false");
  assert.equal(state("doc-mod-toc"), "true");
  assert.equal(state("pdf-mod-rotate"), "true");
  assert.equal(state("data-sort"), "false");
  assert.equal(state("review-stats"), "false");
});

test("no shown menu item is grayed out in the window it belongs to", async () => {
  for (const mod of [...MODULES, "BASE", "BOARD"]) {
    const { document } = await openModule(mod);
    const grayed = document
      .querySelectorAll(".md-item[data-studio-menu-cmd]")
      .filter((el) => shown(el) && el.getAttribute("aria-disabled") === "true")
      .map((el) => el.dataset.studioMenuCmd);
    assert.deepEqual(grayed, [], `${mod}: shown items that do not apply`);
  }
});

test("the menus follow rhwp-studio: ids, titles, dropdowns, sub-menus and separators", async () => {
  const titles = (doc) => doc.querySelectorAll(".menu-item").filter(shown).map((el) => el.querySelector(".menu-title").textContent);
  const hwp = await openModule("HWP");
  assert.deepEqual(titles(hwp.document), ["파일", "편집", "보기", "입력", "서식", "쪽", "표", "도구", "도움말"]);
  const { document } = await openModule("DOC");
  const bar = document.getElementById("menu-bar");
  assert.ok(bar, "#menu-bar");
  assert.deepEqual(titles(document), ["파일", "편집", "보기", "삽입", "서식", "레이아웃", "표", "도구", "도움말"]);
  for (const menu of document.querySelectorAll(".menu-item")) {
    assert.ok(menu.querySelector(".menu-dropdown"), `${menu.dataset.menu} has a dropdown`);
    assert.ok(menu.querySelector(".md-item"), `${menu.dataset.menu} has items`);
  }
  for (const sub of document.querySelectorAll(".md-sub")) {
    assert.ok(sub.querySelector(".md-sub-panel"), "every .md-sub owns a .md-sub-panel");
    assert.ok(sub.querySelector(".md-arrow"), "and an arrow");
  }
  assert.ok(document.querySelectorAll(".md-sep").length >= 10);
  for (const label of document.querySelectorAll(".md-shortcut")) assert.ok(label.textContent.trim().length > 0);
});

test("opening, hover switching and closing work like rhwp-studio's menu bar", async () => {
  const { document, sandbox, userClick } = await openModule("DOC");
  const titles = document.querySelectorAll(".menu-item > .menu-title");
  const [file, edit] = titles;
  userClick(file);
  assert.ok(file.parentElement.classList.contains("open"));
  edit.parentElement.dispatchEvent({ type: "mouseenter" });
  assert.ok(edit.parentElement.classList.contains("open"), "hover moves to the next menu while one is open");
  assert.ok(!file.parentElement.classList.contains("open"));
  sandbox.dispatchWindowKeydown({ key: "Escape" });
  assert.equal(document.querySelectorAll(".menu-item.open").length, 0, "Escape closes the menu");
  userClick(edit);
  userClick(edit);
  assert.equal(document.querySelectorAll(".menu-item.open").length, 0, "a second click on the title closes it");
});

test("a single key runs the open menu's item with that shortcut label", async () => {
  const { document, sandbox, userClick } = await openModule("DOC");
  const tool = document.querySelector('.menu-item[data-menu="tool"] > .menu-title');
  userClick(tool);
  const modal = document.getElementById("cmd-palette-modal");
  assert.equal(modal.open, false);
  const ev = sandbox.dispatchWindowKeydown({ key: "/" });
  await flushAsyncTurns();
  assert.equal(ev.defaultPrevented, true);
  assert.equal(modal.open, true, "the '/' item (command search) ran");
});

test("Ctrl+Alt+O opens the recent-documents dialog and the menu advertises it", async () => {
  const { document, sandbox } = await createWorkspaceHarness({
    search: "?module=DOC&win=w-ctrl-alt-o",
    shellCommands: {
      list_recent_documents: () => [{ id: "a1", name: "예산.xlsx", kind: "SHEET" }],
      open_document_window: () => null, open_file_in_new_window: () => null, take_pending_open: () => null,
      report_window_state: () => null, close_current_window: () => null, open_recent_document: () => null,
    },
  });
  await flushAsyncTurns(20);
  const item = document.getElementById("recent-dialog-open");
  assert.equal(item.querySelector(".md-shortcut").textContent, "Ctrl+Alt+O");
  const bound = sandbox.__EASYOFFICE_RIBBON_CATALOG__.WORKSPACE_SHORTCUT_BINDINGS.find((b) => b.keys === "Ctrl+Alt+O");
  assert.equal(bound.action, "recent-dialog");
  const ev = sandbox.dispatchWindowKeydown({ key: "o", ctrlKey: true, altKey: true });
  await flushAsyncTurns(6);
  assert.equal(ev.defaultPrevented, true);
  assert.ok(document.querySelector(".recent-documents-dialog"), "the dialog is open");
});

test("Ctrl+= / Ctrl+- / Ctrl+0 zoom and Ctrl+Shift+S is Save As, as in the reference app; the menu advertises them", async () => {
  const { document, sandbox } = await createWorkspaceHarness({ search: "?module=DOC&win=w-zoom-keys" });
  await flushAsyncTurns(10);
  const label = (cmd) => document.querySelector(`.md-item[data-studio-menu-cmd="${cmd}"] .md-shortcut`)?.textContent;
  assert.equal(label("zoom-in"), "Ctrl+=");
  assert.equal(label("zoom-out"), "Ctrl+-");
  assert.equal(document.querySelector("[data-save-as-generic] .md-shortcut").textContent, "Ctrl+Shift+S");
  const zoom = () => document.getElementById("status-zoom-label").textContent;
  const press = async (init) => {
    const ev = sandbox.dispatchWindowKeydown({ ctrlKey: true, ...init });
    await flushAsyncTurns(4);
    assert.equal(ev.defaultPrevented, true, JSON.stringify(init));
  };
  await press({ key: "=" });
  const zoomedIn = zoom();
  assert.notEqual(zoomedIn, "100%", "Ctrl+= zooms in");
  await press({ key: "0" });
  assert.equal(zoom(), "100%", "Ctrl+0 returns to 100%");
  await press({ key: "-" });
  assert.notEqual(zoom(), "100%", "Ctrl+- zooms out");
  await press({ key: "+", shiftKey: true });
  assert.equal(zoom(), "100%", "Ctrl+Shift++ zooms in like Ctrl+=");
  const bound = sandbox.__EASYOFFICE_RIBBON_CATALOG__.WORKSPACE_SHORTCUT_BINDINGS.find((b) => b.keys === "Ctrl+Shift+S");
  assert.deepEqual([bound.action, bound.forwardFromEditor], ["file-save-as", true]);
});

test("menu-bar.css keeps rhwp-studio's selectors and names its source", () => {
  const css = read("menu-bar.css");
  assert.match(css, /Adapted from rhwp-studio/);
  for (const sel of [".menu-item.open > .menu-title", ".menu-dropdown", ".md-item", ".md-shortcut", ".md-sep", ".md-sub-panel", ".md-arrow"]) {
    assert.ok(css.includes(sel), sel);
  }
});

test("menu-bar.css and toolbar.css name rhwp-studio as their source and are in the notices", () => {
  const notices = readText(new URL("../THIRD_PARTY_NOTICES.md", import.meta.url));
  for (const name of ["menu-bar.css", "toolbar.css"]) {
    assert.match(read(name), /Adapted from rhwp-studio/);
    assert.ok(read(name).includes("Edward Kim"));
    assert.ok(notices.includes(`ui/${name}`), `${name} is in the notices`);
  }
});

// A label must name what its command does. The app has no format painter and no object properties dialog, so no menu item or toolbar button may be called that; `home-style` is the
// ribbon's "스타일 적용", `layout-paper` uses "용지 설정" in DOC and "편집 용지" in HWP, and header/footer follow each module's official UI term.
test("menu and toolbar labels name what their command does", async () => {
  const { document } = await openModule("DOC");
  const labelsOf = (doc, cmd) =>
    doc.querySelectorAll(`.md-item[data-studio-menu-cmd="${cmd}"]`).filter(shown).map((el) => el.querySelector(".md-label").textContent.trim());
  const buttonsOf = (doc, cmd) => doc.querySelectorAll(`#icon-toolbar [data-studio-cmd="${cmd}"]`);
  assert.deepEqual(labelsOf(document, "home-style"), ["스타일 적용"]);
  assert.deepEqual(buttonsOf(document, "home-style").map((el) => [el.getAttribute("title"), el.getAttribute("aria-label")]), [["스타일 적용", "스타일 적용"]]);
  assert.deepEqual(labelsOf(document, "layout-paper"), ["페이지 설정", "페이지 설정"]);
  assert.deepEqual(labelsOf(document, "layout-orientation"), ["용지 방향"]);
  assert.deepEqual(labelsOf(document, "layout-margins"), ["여백"]);
  assert.equal(buttonsOf(document, "layout-paper").length, 0, "no toolbar button called object properties");
  // `para-shape` clicks the editor bar's justify button; `mod-header`, `mod-footer` and `mod-footnote` each do one thing, so one
  // button each; `insert-chart` has no picture or chart icon and stays a menu item.
  assert.deepEqual(labelsOf(document, "para-shape"), ["양쪽 맞춤"]);
  assert.deepEqual(buttonsOf(document, "para-shape").map((el) => el.getAttribute("title")), ["양쪽 맞춤"]);
  assert.deepEqual(["btn-align-left", "btn-align-center", "btn-align-right", "btn-align-justify"].map((id) => document.getElementById(id).getAttribute("title")), ["왼쪽 맞춤", "가운데 맞춤", "오른쪽 맞춤", "양쪽 맞춤"]);
  assert.deepEqual(labelsOf(document, "ctrl-marks"), ["모든 서식 표시"]);
  assert.deepEqual(labelsOf(document, "para-marks"), ["단락 표시"]);
  assert.deepEqual(labelsOf(document, "doc-grid"), ["눈금선"]);
  assert.deepEqual(labelsOf(document, "mod-header"), ["머리글"]);
  assert.deepEqual(labelsOf(document, "mod-footer"), ["바닥글"]);
  assert.deepEqual(buttonsOf(document, "mod-header").map((el) => [el.getAttribute("title"), el.querySelector(".tb-label").textContent.trim()]), [["머리글", "머리글"]]);
  assert.deepEqual(buttonsOf(document, "mod-footer").map((el) => [el.getAttribute("title"), el.querySelector(".tb-label").textContent.trim()]), [["바닥글", "바닥글"]]);
  assert.deepEqual(buttonsOf(document, "mod-footnote").map((el) => el.getAttribute("title")), ["각주 삽입"]);
  assert.equal(buttonsOf(document, "insert-chart").length, 0, "no picture button for the chart command");
  assert.deepEqual(labelsOf(document, "insert-chart"), ["차트"]);
  assert.deepEqual(labelsOf(document, "doc-mod-mailmerge"), ["편지 병합"]);
  assert.deepEqual(labelsOf(document, "palette"), ["명령 검색", "환경 설정 및 명령 검색"]);
  assert.deepEqual(labelsOf(document, "find"), ["찾기"]);
  assert.deepEqual(labelsOf(document, "replace"), ["바꾸기"]);
  assert.deepEqual(labelsOf(document, "print"), ["인쇄…"]);
  const docVisibleNames = [
    ...document.querySelectorAll(".md-item").filter(shown).map((el) => el.querySelector(".md-label")?.textContent || ""),
    ...document.querySelectorAll("#icon-toolbar [title]").map((el) => el.getAttribute("title")),
  ];
  for (const hwpOnlyTerm of ["편집 용지", "머리말", "꼬리말", "글자 모양", "문단 모양", "메일 머지 치환", "차트 개체"]) {
    assert.ok(!docVisibleNames.some((text) => text.includes(hwpOnlyTerm)), `DOC must not display ${hwpOnlyTerm}`);
  }
  const hwp = await openModule("HWP");
  assert.deepEqual(labelsOf(hwp.document, "layout-paper"), ["편집 용지", "편집 용지"]);
  assert.deepEqual(labelsOf(hwp.document, "mod-header"), ["머리말"]);
  assert.deepEqual(labelsOf(hwp.document, "mod-footer"), ["꼬리말"]);
  assert.deepEqual(buttonsOf(hwp.document, "mod-header").map((el) => [el.getAttribute("title"), el.querySelector(".tb-label").textContent.trim()]), [["머리말", "머리말"]]);
  assert.deepEqual(buttonsOf(hwp.document, "mod-footer").map((el) => [el.getAttribute("title"), el.querySelector(".tb-label").textContent.trim()]), [["꼬리말", "꼬리말"]]);
  assert.deepEqual(labelsOf(hwp.document, "para-shape"), ["양쪽 정렬"]);
  assert.deepEqual(buttonsOf(hwp.document, "para-shape").map((el) => el.getAttribute("title")), ["양쪽 정렬"]);
  assert.deepEqual(["btn-align-left", "btn-align-center", "btn-align-right", "btn-align-justify"].map((id) => hwp.document.getElementById(id).getAttribute("title")), ["왼쪽 정렬", "가운데 정렬", "오른쪽 정렬", "양쪽 정렬"]);
  const named = [
    ...document.querySelectorAll(".md-label").map((el) => el.textContent),
    ...document.querySelectorAll("#icon-toolbar [title]").map((el) => el.getAttribute("title")),
  ];
  for (const promised of ["모양 복사", "개체 속성", "그림 삽입", "(F)", "메일 머지 치환", "차트 개체"]) {
    assert.ok(!named.some((text) => text.includes(promised)), `${promised} is not a feature of the app`);
  }
});
