import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL, fileURLToPath } from "node:url";
import { stripTypeScriptTypes } from "node:module";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { createRunHarness, rangeOf } from "./test-support/doc-run-harness.mjs";
import { readText } from "./test-support/read-text.mjs";

const REPO = fileURLToPath(new URL("../", import.meta.url));
const byId = (h, id) => h.document.getElementById(id);

async function loadTsWithAliases(rel, aliases = {}) {
  const src = readText(path.join(REPO, rel));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "eo-rev-"));
  const file = path.join(dir, path.basename(rel).replace(/\.ts$/, ".mjs"));
  let resolved = src.replace(/from\s+['"](\.\.?\/[^'"]+\.ts)['"]/g, (_, spec) => {
    const abs = path.resolve(path.dirname(path.join(REPO, rel)), spec);
    return `from ${JSON.stringify(pathToFileURL(abs).href)}`;
  });
  for (const [spec, target] of Object.entries(aliases)) {
    resolved = resolved.replaceAll(`'${spec}'`, JSON.stringify(target)).replaceAll(`"${spec}"`, JSON.stringify(target));
  }
  fs.writeFileSync(file, stripTypeScriptTypes(resolved));
  return import(pathToFileURL(file).href);
}

test("Review #1: file-open preserves sheet shapes and sparklines, and setSheet keeps sparklines when omitted", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-rev-1" });
  await flushAsyncTurns(5);

  const fileOpen = h.host.__EASYOFFICE_FILE_OPEN_UTILS__;
  const shape = {
    id: "sh-1",
    kind: "rect",
    name: "도형 1",
    text: "안녕",
    fill: "#D9E1F2",
    stroke: "#4472C4",
    strokeWidthPt: 1.25,
    textColor: "#1F2937",
    fontSizePt: 11,
    anchor: { fromCol: 1, fromColOff: 0, fromRow: 1, fromRowOff: 0, toCol: 3, toColOff: 0, toRow: 4, toRowOff: 0 },
  };
  const sparklines = {
    groups: [{ kind: "line", items: [["Sheet1!A1:C1", "D1"]] }],
  };
  const { layoutBySheet } = fileOpen.buildSheetStore([
    { name: "Sheet1", cells: [{ ref: "A1", raw: "10" }], shapes: [shape], sparklines },
  ]);
  assert.equal(layoutBySheet.Sheet1?.shapes?.length, 1, "buildSheetStore must preserve shapes");
  assert.equal(layoutBySheet.Sheet1?.sparklines?.groups?.length, 1, "buildSheetStore must preserve sparklines");

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  layout.replaceAll(layoutBySheet);
  assert.equal(layout.sparklinesOf("Sheet1")?.groups?.length, 1);
  // Structure edit response omitting sparklines must not wipe existing sparklines
  layout.setSheet("Sheet1", { merges: [] });
  assert.equal(layout.sparklinesOf("Sheet1")?.groups?.length, 1, "setSheet must preserve sparklines when omitted");
});

test("Review #2 & #4: DOCX form controls render non-empty text and w14 text effects survive file-open", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-rev-2" });
  await flushAsyncTurns(5);
  const fileOpen = h.host.__EASYOFFICE_FILE_OPEN_UTILS__;
  const utils = h.host.__EASYOFFICE_SHEET_UTILS__;
  const save = h.host.__EASYOFFICE_SAVE_PAYLOAD__;

  const nodes = fileOpen.buildEditorNodes([
    {
      type: "paragraph",
      runs: [
        { text: "동의", formControl: { kind: "checkbox", name: "Agree", checked: true, label: "동의" } },
        { text: "B안", formControl: { kind: "dropdown", name: "Pick", options: ["A안", "B안"], selected: 1 } },
        { text: "홍길동", formControl: { kind: "text", name: "Name", value: "홍길동", defaultText: "이름" } },
      ],
    },
    {
      type: "paragraph",
      runs: [
        {
          text: "효과텍스트",
          textFillColor: "1E88E5",
          textOutlineColor: "111827",
          textOutlineWidthQpt: 8,
          textShadow: true,
          textGlowColor: "FFC107",
          textReflection: true,
        },
      ],
    },
  ]);

  const editor = byId(h, "doc-editor");
  utils.restoreDomChildren(editor, nodes, h.document);

  const ctrls = editor.querySelectorAll(".eo-form-ctrl");
  assert.equal(ctrls.length, 3);
  assert.equal(ctrls[0].textContent, "☑ 동의", "checkbox control must render visible mark and label");
  assert.equal(ctrls[1].textContent, "B안", "dropdown control must render selected option");
  assert.equal(ctrls[2].textContent, "홍길동", "FORMTEXT control must render its value");

  const savedBlocks = save.collectDocBlocks(editor);
  const fcRuns = savedBlocks[0].runs.filter((r) => r.formControl);
  assert.equal(fcRuns[2].formControl.value, "홍길동", "FORMTEXT value must survive open -> re-save");

  const fxRun = savedBlocks[1].runs.find((r) => r.text === "효과텍스트");
  assert.ok(fxRun, "w14 run must exist");
  assert.equal(fxRun.textFillColor, "1E88E5");
  assert.equal(fxRun.textOutlineColor, "111827");
  assert.equal(fxRun.textOutlineWidthQpt, 8);
  assert.equal(fxRun.textShadow, true);
  assert.equal(fxRun.textGlowColor, "FFC107");
  assert.equal(fxRun.textReflection, true);
});

test("Review #3: per-section columns write valid eoCols/eoColLook formats that survive collectDocBlocks", async () => {
  const h = await createRunHarness([]);
  const editor = h.editor;
  const p1 = h.document.createElement("p");
  p1.textContent = "첫 구역 문단";
  p1.dataset.eoSectionBreak = "nextPage";
  const p2 = h.document.createElement("p");
  p2.textContent = "둘째 구역 문단";
  editor.replaceChildren(p1, p2);

  const range = rangeOf(p2.firstChild, 0, p2.firstChild, 2);
  h.selection.removeAllRanges();
  h.selection.addRange(range);

  const colsApi = h.host.__EASYOFFICE_DOC_WORD_COLUMNS__;
  const runs = { currentRange: () => range, withUndo: (fn) => fn() };
  assert.equal(
    colsApi.setColumns({ document: h.document, editor, runs }, { count: 2, gap: 720, sep: true, narrow: "first", applyTo: "section" }),
    true,
  );
  assert.equal(p2.dataset.eoCols, "2,0,720");
  assert.equal(p2.dataset.eoColLook, "1,first");

  const blocks = h.host.__EASYOFFICE_SAVE_PAYLOAD__.collectDocBlocks(editor);
  assert.equal(blocks[0].columns, undefined);
  assert.deepEqual(blocks[1].columns, { count: 2, equal: false, gapTwips: 720 });
  assert.deepEqual(blocks[1].columnLook, { separator: true, narrow: "first" });
});

test("Review #5: serializeDomNode preserves scaleX display/origin, w14 effects, floating offsets, and Pages text fill", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-rev-5" });
  await flushAsyncTurns(5);
  const utils = h.host.__EASYOFFICE_SHEET_UTILS__;
  const doc = h.document;
  const hostEl = doc.createElement("div");

  const span = doc.createElement("span");
  span.className = "eo-run";
  span.style.display = "inline-block";
  span.style.transform = "scaleX(1.5)";
  span.style.transformOrigin = "left center";
  span.style.webkitTextFillColor = "#1E88E5";
  span.style.webkitTextStroke = "1pt #111827";
  span.style.textShadow = "1px 1px 2px rgba(0,0,0,0.4)";
  span.style.backgroundImage = "linear-gradient(90deg, #2563EB, #7C3AED)";
  span.textContent = "효과";

  const img = doc.createElement("img");
  img.style.marginLeft = "40px";
  img.style.clipPath = "inset(10% 0% 10% 0%)";
  hostEl.appendChild(span);
  hostEl.appendChild(img);

  const snap = utils.serializeDomChildren(hostEl);
  const restored = doc.createElement("div");
  utils.restoreDomChildren(restored, snap, doc);

  const rSpan = restored.children[0];
  assert.equal(rSpan.style.display, "inline-block");
  assert.equal(rSpan.style.transform, "scaleX(1.5)");
  assert.equal(rSpan.style.transformOrigin, "left center");
  assert.equal(rSpan.style.webkitTextFillColor, "#1E88E5");
  assert.equal(rSpan.style.webkitTextStroke, "1pt #111827");
  assert.equal(rSpan.style.textShadow, "1px 1px 2px rgba(0,0,0,0.4)");
  assert.equal(rSpan.style.backgroundImage, "linear-gradient(90deg, #2563EB, #7C3AED)");

  const rImg = restored.children[1];
  assert.equal(rImg.style.marginLeft, "40px");
  assert.equal(rImg.style.clipPath, "inset(10% 0% 10% 0%)");
});

test("Review #6: Pages gradient fill applies only to selected run, not unselected sibling runs", async () => {
  const h = await createRunHarness([]);
  const editor = h.editor;
  editor.dataset.eoDocFlavor = "pages";
  h.document.defaultView.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
  await flushAsyncTurns(10);

  const p = h.document.createElement("p");
  const s1 = h.document.createElement("span");
  s1.className = "eo-run";
  s1.dataset.eoColor = "FF0000";
  s1.style.color = "#FF0000";
  s1.textContent = "첫번째";
  const s2 = h.document.createElement("span");
  s2.className = "eo-run";
  s2.textContent = "두번째";
  p.appendChild(s1);
  p.appendChild(s2);
  editor.replaceChildren(p);

  const range = rangeOf(s2.firstChild, 0, s2.firstChild, 3);
  h.selection.removeAllRanges();
  h.selection.addRange(range);
  h.document.dispatchEvent({ type: "selectionchange" });
  await flushAsyncTurns(4);

  byId(h, "pages-insp-grad-start").value = "#2563EB";
  byId(h, "pages-insp-grad-end").value = "#DB2777";
  const fillMode = byId(h, "pages-insp-fill-mode");
  fillMode.value = "gradient";
  fillMode.dispatchEvent({ type: "change", target: fillMode, bubbles: true });

  const spans = Array.from(p.querySelectorAll(".eo-run"));
  const firstRun = spans.find((el) => el.textContent.includes("첫번째"));
  const secondRun = spans.find((el) => el.textContent.includes("두번째"));
  assert.ok(secondRun?.classList.contains("eo-text-grad"), "selected run must get gradient class");
  assert.ok(!firstRun?.classList.contains("eo-text-grad"), "unselected sibling run must NOT get gradient class");
});

test("Review #8: copilot-real-sheet opens format menu & submenu for non-toolbar numFmt and sets mark:false on planSort", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-rev-8" });
  await flushAsyncTurns(5);
  const planner = h.host.__EASYOFFICE_COPILOT_REAL_SHEET__.createSheetPlanner({
    document: h.document,
    getActiveSheetName: () => "Sheet1",
    getSheetController: () => ({
      snapshotDomSheetCells: () => ({}),
      getActiveRef: () => "A1",
      getRange: () => ({ r1: 1, c1: 1, r2: 1, c2: 1 }),
    }),
  });

  const fmtPlan = planner.plan({ op: "sheet.format", range: "A1", numFmt: "0" });
  assert.ok(fmtPlan && fmtPlan.steps.length >= 3, "non-toolbar numFmt must open format menu + submenu before clicking item");
  assert.ok(
    fmtPlan.steps.some((s) => s.label === "서식 메뉴"),
    "planFormat(number) must include opening 서식 메뉴 step",
  );
  assert.ok(
    fmtPlan.steps.some((s) => s.label === "표시 형식 메뉴"),
    "planFormat(number) must include opening 표시 형식 submenu step",
  );
  const commaPlan = planner.plan({ op: "sheet.format", range: "A1", numFmt: "#,##0" });
  assert.ok(commaPlan && commaPlan.steps.some((s) => s.label === "셀 서식"), "comma numFmt opens 셀 서식 dialog");
  assert.ok(commaPlan.steps.some((s) => s.act === "setValue" && s.value === "#,##0"), "comma numFmt sets exact #,##0 code");

  const sortPlan = planner.plan({ op: "sheet.sort_filter", range: "A1:B3", colOffset: 0, ascending: true });
  assert.ok(sortPlan);
  const dialogSteps = sortPlan.steps.filter((s) => s.label !== "A1:B3 선택");
  assert.ok(dialogSteps.length >= 5);
  assert.ok(
    dialogSteps.every((s) => s.mark === false),
    "planSort menu/modal dialog steps must set mark: false",
  );
});

test("Review #9: slide-size ensure-fit records undo BEFORE scaling elements", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-rev-9" });
  await flushAsyncTurns(10);

  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const added = canvas.addElement({ kind: "textbox", text: "크기 시험", x: 100, y: 100, w: 300, h: 120 });
  const orig = { x: added.x, y: added.y, w: added.w, h: added.h };

  assert.equal(h.host.__EASYOFFICE_SLIDE_RUN_ACT__("slide-size"), true);
  byId(h, "slide-size-kind").value = "4:3";
  byId(h, "slide-size-kind").dispatchEvent({ type: "change", target: byId(h, "slide-size-kind"), bubbles: true });
  byId(h, "slide-size-fit-ensure").checked = true;
  h.userClick(byId(h, "btn-slide-size-ok"));
  await flushAsyncTurns(5);

  const scaled = canvas.getElements().find((e) => e.id === added.id);
  assert.notEqual(scaled.x, orig.x, "ensure-fit must scale element coordinates");

  // Undo must restore original element geometry, not keep scaled coordinates
  const undoItem = h.document.querySelector('[data-studio-menu-cmd="studio-undo"]');
  assert.ok(undoItem, "studio-undo menu item exists");
  h.userClick(undoItem);
  await flushAsyncTurns(10);
  const undone = canvas.getElements().find((e) => e.id === added.id);
  assert.equal(undone.x, orig.x, "undo after ensure-fit must restore original element x");
  assert.equal(undone.w, orig.w, "undo after ensure-fit must restore original element w");
});

test("Review #10: symbol dialog applies selected font to inserted symbol in DOC", async () => {
  const h = await createRunHarness([]);
  const editor = h.editor;
  const p = h.document.createElement("p");
  p.textContent = "앞";
  editor.replaceChildren(p);

  const range = rangeOf(p.firstChild, 1, p.firstChild, 1);
  h.selection.removeAllRanges();
  h.selection.addRange(range);
  h.document.dispatchEvent({ type: "selectionchange" });

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:symbol"), true);
  const fontSel = byId(h, "symbol-font-select");
  fontSel.value = "Georgia";
  fontSel.dispatchEvent({ type: "change", target: fontSel, bubbles: true });
  h.userClick(byId(h, "btn-symbol-insert"));
  await flushAsyncTurns(5);

  const styled = editor.querySelector('.eo-run[data-eo-font="Georgia"]');
  assert.ok(styled, "inserted symbol must carry selected font data-eo-font='Georgia'");
  assert.ok(styled.textContent.includes("※"));
});

test("Review #11: sparkline axis options rejects blank custom bound and normalizes dateAxis", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-rev-11" });
  await flushAsyncTurns(5);

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  layout.setSparklines("Sheet1", { groups: [{ kind: "line", items: [["Sheet1!A1:C1", "D1"]] }] });
  const d1 = h.document.querySelector('#pane-sheet td[data-cell="D1"]');
  d1.focus();
  h.userClick(d1);
  await flushAsyncTurns(5);

  const optsBtn = h.document.querySelector('#sheet-spark-bar [data-spark-act="axis-opts"]');
  assert.ok(optsBtn);
  h.userClick(optsBtn);
  assert.equal(byId(h, "sheet-spark-opts-dialog").open, true);

  // Blank custom min must be rejected, NOT coerced via Number("") === 0
  byId(h, "sheet-spark-min-mode").value = "custom";
  byId(h, "sheet-spark-min-val").value = "";
  h.userClick(byId(h, "btn-sheet-spark-opts-ok"));
  assert.equal(byId(h, "sheet-spark-opts-dialog").open, true, "blank custom bound must stay open with validation error");
  assert.match(byId(h, "sheet-spark-opts-status").textContent, /숫자/);

  // Valid custom min + sheet-less dateAxis must normalize dateAxis to include sheet name
  byId(h, "sheet-spark-min-val").value = "5";
  byId(h, "sheet-spark-date-range").value = "a1:c1";
  h.userClick(byId(h, "btn-sheet-spark-opts-ok"));
  await flushAsyncTurns(15);
  assert.equal(byId(h, "sheet-spark-opts-dialog").open, false);
  const saved = layout.sparklinesOf("Sheet1").groups[0];
  assert.deepEqual(saved.min, ["custom", 5]);
  assert.equal(saved.dateAxis, "Sheet1!A1:C1", "dateAxis must be normalized with sheet qualifier for engine save");
});

test("Review #13: removing subtotals clears old subtotal page breaks across the full original region", async () => {
  const h = await createWorkspaceHarness({
    search: "?module=SHEET&win=w-rev-13",
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: true, openTabs: [] });
      if (command === "evaluate_sheet") {
        const req = JSON.parse(args.payload);
        if (req.sessionAction === "structure") {
          return { session: "s1", formulas: [], changed: [], circular: false, merges: [], hiddenRows: [], hiddenCols: [], widths: [], rules: {}, page: { rowBreaks: [4, 6] } };
        }
        return { session: "s1", changed: [], circular: false };
      }
      return { status: "ok" };
    },
  });
  await flushAsyncTurns(10);

  // Seed a list with existing subtotal rows in rows 1..6 and page breaks at rows 4 and 6
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const seed = [
    ["A1", "부서"], ["B1", "매출"],
    ["A2", "영업"], ["B2", "100"],
    ["A3", "영업 요약"], ["B3", "=SUBTOTAL(9,B2:B2)"],
    ["A4", "개발"], ["B4", "200"],
    ["A5", "개발 요약"], ["B5", "=SUBTOTAL(9,B4:B4)"],
    ["A6", "총합계"], ["B6", "=SUBTOTAL(9,B2:B4)"],
  ];
  for (const [ref, raw] of seed) {
    const td = h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
    assert.ok(td);
    if (raw.startsWith("=")) td.dataset.formula = raw;
    else td.textContent = raw;
  }
  layout.setPage("Sheet1", { rowBreaks: [4, 6] });
  const a1 = h.document.querySelector('#pane-sheet td[data-cell="A1"]');
  a1.focus();
  h.userClick(a1);
  await flushAsyncTurns(5);

  const openBtn = h.document.querySelector('#menu-bar [data-sheet-act="subtotal"]');
  h.userClick(openBtn);
  await flushAsyncTurns(5);
  assert.equal(byId(h, "sheet-subtotal-dialog").open, true);
  h.userClick(byId(h, "btn-sheet-subtotal-remove"));
  await flushAsyncTurns(30);

  const breaksAfter = layout.pageOf("Sheet1")?.rowBreaks || [];
  assert.deepEqual(breaksAfter, [], "old subtotal page breaks inside removed rows must be cleared");
});

test("Review #14: HWP clearCommand respects documentGeneration and global-shortcuts runs chords while editing", async () => {
  const { createSavePassword } = await loadTsWithAliases("apps/hwp-studio/src/embed/save-password.ts");
  const wasm = { fileName: "a.hwp", documentGeneration: 1, requiresPasswordForSave: false };
  const sp = createSavePassword(
    async () => "pw-1",
    () => {},
    () => {},
    () => wasm.requiresPasswordForSave,
    () => wasm.documentGeneration,
  );
  await sp.command.execute({ wasm, documentState: { markDirty() {} } });
  assert.equal(sp.clearCommand.canExecute({ hasDocument: true }), true);
  // New unencrypted document increments generation; clearCommand must become disabled immediately
  wasm.documentGeneration = 2;
  assert.equal(sp.clearCommand.canExecute({ hasDocument: true }), false, "stale password from prior generation must not enable clearCommand");

  // Test global-shortcuts chord firing when target is the editor IME textarea
  const stubDir = fs.mkdtempSync(path.join(os.tmpdir(), "eo-rev-stubs-"));
  const shortcutMapStub = path.join(stubDir, "shortcut-map.mjs");
  const guardStub = path.join(stubDir, "guard.mjs");
  fs.writeFileSync(shortcutMapStub, "export const defaultShortcuts = []; export const matchShortcut = () => null;\n");
  fs.writeFileSync(
    guardStub,
    "export const isTextEditingTarget = (t) => t?.tagName === 'TEXTAREA' || t?.tagName === 'INPUT'; export const handleDocumentSelectAllShortcut = () => false;\n",
  );
  const { setupGlobalShortcuts } = await loadTsWithAliases("apps/hwp-studio/src/embed/global-shortcuts.ts", {
    "@/command/shortcut-map": pathToFileURL(shortcutMapStub).href,
    "@/command/document-shortcut-guard": pathToFileURL(guardStub).href,
  });

  const listeners = { capture: [], bubble: [] };
  const prevDoc = globalThis.document;
  globalThis.document = {
    querySelector: () => null,
    addEventListener(type, fn, capture) {
      if (type === "keydown") (capture ? listeners.capture : listeners.bubble).push(fn);
    },
  };
  const dispatched = [];
  try {
    setupGlobalShortcuts({
      dispatcher: { dispatch: (id) => dispatched.push(id), dispatchWithResult: () => ({ ok: false }) },
      getInputHandler: () => ({ isActive: () => true }),
      getCanvasView: () => null,
    });
    const fire = (ev) => {
      let stopped = false;
      const e = { ...ev, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, stopPropagation() { stopped = true; } };
      for (const fn of listeners.capture) { fn(e); if (stopped) return e; }
      for (const fn of listeners.bubble) { fn(e); if (stopped) return e; }
      return e;
    };
    const editorTextarea = { tagName: "TEXTAREA", getAttribute: (k) => (k === "aria-label" ? "문서 편집 입력" : null) };
    // Ctrl+M must NOT stopPropagation so upstream Ctrl+M chords keep working, then P triggers page:page-number
    const e1 = fire({ target: editorTextarea, key: "m", code: "KeyM", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false });
    assert.equal(e1.defaultPrevented, false, "Ctrl+M prefix must pass through to upstream chordMapM");
    const e2 = fire({ target: editorTextarea, key: "p", code: "KeyP", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false });
    assert.equal(e2.defaultPrevented, true);
    assert.deepEqual(dispatched, ["page:page-number"]);

    // Unrelated dialog <input> must NOT fire chord
    const dialogInput = { tagName: "INPUT", getAttribute: () => null };
    fire({ target: dialogInput, key: "n", code: "KeyN", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false });
    fire({ target: dialogInput, key: "p", code: "KeyP", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false });
    assert.deepEqual(dispatched, ["page:page-number"], "chord must not hijack dialog input fields");
  } finally {
    globalThis.document = prevDoc;
  }
});

test("Review #17: applying a DOC template clears prior open password", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-rev-17" });
  await flushAsyncTurns(5);
  const pwd = h.host.__EASYOFFICE_OFFICE_PASSWORD__;
  pwd.setForModule("DOC", "old-secret");
  assert.equal(pwd.getForModule("DOC"), "old-secret");
  h.host.__EASYOFFICE_DOC_TEMPLATES__.applyTemplate(h.document, "blank", {});
  assert.equal(pwd.getForModule("DOC"), "", "new blank template must clear previous document password");
});

test("Review #18: Windows CI fallback cache save checks win-rust-cache miss as well as fallback miss", () => {
  const ci = readText(path.join(REPO, ".github/workflows/ci.yml"));
  const saveBlock = ci.slice(ci.indexOf("Save Windows Rust fallback cache on failure"));
  assert.match(saveBlock, /steps\.win-rust-cache\.outputs\.cache-hit\s*!=\s*'true'/);
  assert.match(saveBlock, /steps\.win-rust-fallback\.outputs\.cache-hit\s*!=\s*'true'/);
});

test("Audit #3a: slide applyMasterDefaults records undo snapshot for standalone changes and does not double-push on layout-only changes", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SLIDE&win=w-audit-3a" });
  await flushAsyncTurns(10);

  const canvas = h.host.__EASYOFFICE_SLIDE_CANVAS__;
  const slide0 = () => canvas.currentSlide();
  assert.equal(slide0().masterDefaults, undefined, "initial slide has no masterDefaults");
  const initialLayout = slide0().layout;

  // Standalone masterDefaults change (layout unchanged) must push undo snapshot and revert cleanly
  canvas.dialogs.openLayoutDialog();
  byId(h, "slide-master-title-sz").value = "36";
  byId(h, "slide-master-title-color").value = "#2563eb";
  h.userClick(byId(h, "btn-slide-layout-ok"));
  await flushAsyncTurns(6);
  assert.equal(slide0().masterDefaults?.titleSizePt, 36);
  assert.equal(slide0().masterDefaults?.titleColor, "2563EB");

  const undoItem = h.document.querySelector('[data-studio-menu-cmd="studio-undo"]');
  assert.ok(undoItem);
  h.userClick(undoItem);
  await flushAsyncTurns(8);
  assert.equal(slide0().masterDefaults, undefined, "single undo must restore previous masterDefaults");
  assert.equal(slide0().layout, initialLayout);

  // Layout-only change in the same dialog must NOT pollute masterDefaults or require two undos
  canvas.dialogs.openLayoutDialog();
  byId(h, "slide-layout-dialog-select").value = "twoColumn";
  h.userClick(byId(h, "btn-slide-layout-ok"));
  await flushAsyncTurns(6);
  assert.equal(slide0().layout, "twoColumn");
  assert.equal(slide0().masterDefaults, undefined, "layout-only change must not inject default masterDefaults");
  h.userClick(undoItem);
  await flushAsyncTurns(8);
  assert.equal(slide0().layout, initialLayout, "single undo must revert layout-only change");

  // Simultaneous layout + masterDefaults change in one dialog confirmation must revert BOTH in a single undo
  canvas.dialogs.openLayoutDialog();
  byId(h, "slide-layout-dialog-select").value = "twoColumn";
  byId(h, "slide-master-title-sz").value = "32";
  byId(h, "slide-master-body-color").value = "#dc2626";
  h.userClick(byId(h, "btn-slide-layout-ok"));
  await flushAsyncTurns(6);
  assert.equal(slide0().layout, "twoColumn");
  assert.equal(slide0().masterDefaults?.titleSizePt, 32);
  assert.equal(slide0().masterDefaults?.bodyColor, "DC2626");
  h.userClick(undoItem);
  await flushAsyncTurns(8);
  assert.equal(slide0().layout, initialLayout, "single undo must revert layout alongside masterDefaults");
  assert.equal(slide0().masterDefaults, undefined, "single undo must revert masterDefaults alongside layout");

  // Blank or non-numeric font size input must not clamp "" -> 6pt or push a spurious undo snapshot
  canvas.dialogs.openLayoutDialog();
  byId(h, "slide-master-title-sz").value = "";
  byId(h, "slide-master-body-sz").value = "abc";
  h.userClick(byId(h, "btn-slide-layout-ok"));
  await flushAsyncTurns(6);
  assert.equal(slide0().masterDefaults, undefined, "blank/NaN master font sizes must not shrink to 6pt or pollute masterDefaults");
});

test("Audit #3b: mail-merge file loader checks file.size against 2 MiB cap before calling file.text()", async () => {
  const h = await createWorkspaceHarness({ search: "?module=DOC&win=w-audit-3b" });
  await flushAsyncTurns(8);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:mailmerge"), true);
  await flushAsyncTurns(5);

  const fileInput = byId(h, "doc-mailmerge-file-input");
  const mmData = h.host.__EASYOFFICE_DOC_MAILMERGE_DATA__;
  const maxBytes = mmData.MAX_SOURCE_BYTES;
  let readCalled = false;
  Object.defineProperty(fileInput, "files", {
    configurable: true,
    value: [{
      name: "huge.csv",
      size: maxBytes + 1,
      text: async () => {
        readCalled = true;
        return "성명\n김철수\n";
      },
    }],
  });
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(10);
  assert.equal(readCalled, false, "file.text() must NOT be called when file.size exceeds 2 MiB");
  assert.match(byId(h, "doc-mailmerge-status").textContent, /2 MiB/);

  // Negative file.size must also fail closed before file.text()
  let negReadCalled = false;
  Object.defineProperty(fileInput, "files", {
    configurable: true,
    value: [{
      name: "neg.csv",
      size: -1,
      text: async () => {
        negReadCalled = true;
        return "성명\n김철수\n";
      },
    }],
  });
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(10);
  assert.equal(negReadCalled, false, "file.text() must NOT be called for negative file.size");

  // UTF-8 byte cap: 800,000 Korean characters is < 2M UTF-16 code units but 2.4 MiB UTF-8 (> 2 MiB)
  const multibyteOver = "성명\n" + "가".repeat(800_000);
  const multibyteRes = mmData.parseDataSourceText(multibyteOver, "korean.csv");
  assert.match(multibyteRes?.error || "", /2 MiB/, "parseDataSourceText must enforce 2 MiB on UTF-8 byte length, not UTF-16 length");

  // Boundary: exact 2 MiB file.size is allowed to be read
  let boundaryReadCalled = false;
  Object.defineProperty(fileInput, "files", {
    configurable: true,
    value: [{
      name: "ok.csv",
      size: maxBytes,
      text: async () => {
        boundaryReadCalled = true;
        return "성명,부서\n김철수,기획팀\n";
      },
    }],
  });
  fileInput.dispatchEvent({ type: "change", target: fileInput });
  await flushAsyncTurns(10);
  assert.equal(boundaryReadCalled, true, "file.size === 2 MiB must be allowed");
  assert.match(byId(h, "doc-mailmerge-status").textContent, /레코드 1건 불러옴/);

  // .dotx template file loader must also reject > 10 MiB file.size before calling file.arrayBuffer()
  assert.equal(h.host.__EASYOFFICE_DOC_TEMPLATES__.openDialog({ document: h.document }), true);
  const tplInput = byId(h, "doc-template-file-input");
  let tplReadCalled = false;
  Object.defineProperty(tplInput, "files", {
    configurable: true,
    value: [{
      name: "huge.dotx",
      size: (10 * 1024 * 1024) + 1,
      arrayBuffer: async () => {
        tplReadCalled = true;
        return new ArrayBuffer(8);
      },
    }],
  });
  tplInput.dispatchEvent({ type: "change", target: tplInput });
  await flushAsyncTurns(10);
  assert.equal(tplReadCalled, false, "template file.arrayBuffer() must NOT be called when file.size exceeds 10 MiB");
  assert.match(byId(h, "status-command-feedback").textContent, /10 MiB/);
});
