import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule, studioItem } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";

// The sheet tabs (PD-209): insert, delete, rename, copy, move, hide and show again, each one undo
// step; the references to a renamed or deleted sheet come from the engine (`sheetRefs`, stood in
// for here by a small rewriter); the order and the hidden flag reach the save request.

const SHEET = "[A-Za-z_][A-Za-z0-9_]*";
const quoted = (name) => (new RegExp(`^${SHEET}$`).test(name) && !/^[A-Za-z]{1,3}\d+$/.test(name) ? name : `'${name.replaceAll("'", "''")}'`);

// What the engine does with a rename or a deletion, for the references these tests write.
function rewrite(raw, op, sheet, newName) {
  const old = `(?:'${sheet.replaceAll("'", "''")}'|${sheet})`;
  const unit = String.raw`\$?[A-Z]+\$?\d+(?::\$?[A-Z]+\$?\d+)?`;
  // nosemgrep: detect-non-literal-regexp 시험 기대값을 만드는 참조 구현이고 sheet는 시험이 넘기는 시트 이름 리터럴이다
  if (op === "delete") return raw.replace(new RegExp(`${old}!${unit}`, "g"), "#REF!");
  // nosemgrep: detect-non-literal-regexp 위와 같다
  return raw.replace(new RegExp(`${old}!`, "g"), `${quoted(newName)}!`);
}

// What the engine does with a move, for the plain spans these tests write (`Start:End!`): an end that goes past the
// other end is replaced by its neighbor inside the old span that did not move; a span left with one sheet is that sheet.
function moveSpans(raw, { sheets: moved, order: after }, before) {
  return raw.replace(/([A-Za-z0-9_]+):([A-Za-z0-9_]+)!/g, (whole, start, end) => {
    const hitStart = moved.includes(start);
    if (hitStart === moved.includes(end)) return whole;
    const [at, other] = hitStart ? [start, end] : [end, start];
    const [from, to] = [before.indexOf(at), before.indexOf(other)];
    if ((from < to) === (after.indexOf(at) < after.indexOf(other))) return whole;
    const step = to > from ? 1 : -1;
    let heir = from + step;
    while (moved.includes(before[heir])) heir += step;
    const [first, last] = hitStart ? [before[heir], end] : [start, before[heir]];
    return first === last ? `${first}!` : `${first}:${last}!`;
  });
}

function fakeEngine() {
  const requests = [];
  const state = { refuse: "" };
  const cells = new Map();
  let sessions = 0;
  let tabOrder = [];
  async function evaluate(body) {
    requests.push(body);
    switch (body.sessionAction) {
      case "open":
        cells.clear();
        tabOrder = body.sheets;
        sessions += 1;
        return { session: "s" + sessions };
      case "apply":
        for (const c of body.changes) {
          const key = c.sheet + "!" + c.cell;
          if (c.value === "") cells.delete(key);
          else cells.set(key, c.value);
        }
        return { session: body.session, changed: [], circular: false };
      case "sheetRefs": {
        if (state.refuse) throw new Error(state.refuse);
        if (body.op === "move") {
          const formulas = [];
          for (const [key, raw] of cells) {
            const [sheet, cell] = key.split("!");
            const next = raw.startsWith("=") ? moveSpans(raw, body, tabOrder) : raw;
            if (next !== raw) formulas.push({ sheet, cell, value: next });
          }
          return { session: body.session, formulas, rules: {} };
        }
        if (body.op === "rename" && /[\\/?*[\]:]/.test(body.newName)) throw new Error("시트 이름에 쓸 수 없는 글자입니다");
        const formulas = [];
        for (const [key, raw] of cells) {
          const [sheet, cell] = key.split("!");
          if (body.op === "delete" && sheet === body.sheet) continue;
          if (!raw.startsWith("=")) continue;
          const next = rewrite(raw, body.op, body.sheet, body.newName);
          if (next !== raw) formulas.push({ sheet, cell, value: next });
        }
        const rules = {};
        for (const [sheet, r] of Object.entries(body.rules || {})) {
          const text = JSON.stringify(r);
          const next = rewrite(text, body.op, body.sheet, body.newName);
          if (next !== text) rules[sheet] = JSON.parse(next);
        }
        return { session: body.session, formulas, rules };
      }
      case "tableColumn": {
        if (body.op !== "renameBatch") return { rewrites: [], names: null };
        const applyPairs = (text) => {
          let cur = text;
          for (const [from, to] of body.renames || []) {
            cur = cur.replace(new RegExp(`(?<![A-Za-z0-9_가-힣])${from}(?![A-Za-z0-9_가-힣!])`, "gi"), to);
          }
          return cur;
        };
        const rewrites = (body.formulas || [])
          .map((f) => ({ ...f, next: applyPairs(f.text) }))
          .filter((f) => f.next !== f.text)
          .map((f) => ({ sheet: f.sheet, cell: f.cell, text: f.next }));
        let namesChanged = false;
        const namesOut = (body.names || []).map((d) => {
          const next = applyPairs(d.refersTo);
          if (next !== d.refersTo) namesChanged = true;
          return { ...d, refersTo: next };
        });
        const textRewrites = [];
        (body.texts || []).forEach((t, idx) => {
          const next = applyPairs(t);
          if (next !== t) textRewrites.push([idx, next]);
        });
        return { rewrites, names: namesChanged ? namesOut : null, ...(textRewrites.length ? { textRewrites } : {}) };
      }
      default:
        return {};
    }
  }
  return { requests, evaluate, state };
}

async function open() {
  const engine = fakeEngine();
  const converts = [];
  let model = { sheets: [] };
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: true, openTabs: [] });
      if (command === "evaluate_sheet") return engine.evaluate(JSON.parse(args.payload));
      if (command === "convert_document_format") {
        const body = JSON.parse(args.payload);
        if (body.action === "decode") {
          return JSON.stringify({ status: "OK", module: "SHEET", format: "xlsx", kind: "workbook", itemCount: model.sheets.length, warnings: [], ...model });
        }
        converts.push(body);
        return JSON.stringify({ status: "OK", convertedBase64: "", fileName: "x.xlsx" });
      }
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns();
  const { document, userClick } = harness;
  // The demo page carries a second tab of its own; the app's page has one tab.
  harness.host.__EASYOFFICE_SHEET_TAB_STRIP__.render({ document, keys: ["Sheet1"], active: "Sheet1" });
  const tabs = () => [...document.querySelectorAll("#sheet-tab-bar .sheet-tab-btn[data-sheet-tab]")];
  const names = () => tabs().map((t) => t.dataset.sheetTab);
  const labels = () => tabs().map((t) => t.textContent);
  const active = () => document.querySelector("#sheet-tab-bar .sheet-tab-btn.active")?.dataset.sheetTab;
  const tab = (name) => tabs().find((t) => t.dataset.sheetTab === name);
  const status = () => document.getElementById("status-command-feedback").textContent;
  const menu = () => document.getElementById("sheet-tab-menu");
  const history = async (cmd) => {
    userClick(studioItem(document, cmd));
    await flushAsyncTurns(30);
  };
  // The tab's menu item of `act`.
  const tabMenu = async (name, act) => {
    const t = tab(name);
    t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
    const item = menu().querySelector(`[data-tab-act="${act}"]`);
    userClick(item);
    await flushAsyncTurns(30);
    return item;
  };
  // The 이동/복사 dialog of `name`: the sheet (or a copy of it) goes before the tab `before` (null for 끝으로 이동).
  const movePlace = async (name, before, copy = false) => {
    await tabMenu(name, "move-copy");
    await confirmPlace(harness, before, copy);
  };
  // A copy right after its source / the sheet one tab to the left or right, by way of the dialog.
  const copyAfter = (name) => movePlace(name, names()[names().indexOf(name) + 1] ?? null, true);
  const moveBy = (name, delta) => {
    const list = names();
    return movePlace(name, list[list.indexOf(name) + (delta < 0 ? -1 : 2)] ?? null);
  };
  const add = async () => {
    userClick(document.getElementById("btn-add-sheet-tab"));
    await flushAsyncTurns(30);
  };
  // Opens a workbook of `sheets` (`{ name, cells: { ref: raw }, ...layout }`) as a file would.
  const openBook = async (sheets) => {
    model = { sheets: sheets.map(({ name, cells, ...rest }) => ({ name, cells: Object.entries(cells || {}).map(([ref, raw]) => ({ ref, raw })), ...rest })) };
    const bytes = new TextEncoder().encode("book");
    const result = await harness.sandbox.__EASYOFFICE_WORKSPACE_API__.openDocumentFromBytes("book.xlsx", bytes);
    await flushAsyncTurns(40);
    assert.equal(result.ok, true);
  };
  // What a save would send: the sheets in tab order with their cells as `{ ref: raw }`.
  const saved = async () => {
    userClick(studioItem(document, "studio-save"));
    await flushAsyncTurns(40);
    return converts.at(-1).sheets.map((sheet) => ({ ...sheet, cells: Object.fromEntries(sheet.cells.map((c) => [c.ref, c.raw])) }));
  };
  const book = async () => Object.fromEntries((await saved()).map((sheet) => [sheet.name, sheet]));
  return { ...harness, engine, converts, tabs, names, labels, active, tab, status, menu, tabMenu, movePlace, copyAfter, moveBy, add, history, openBook, saved, book };
}

test("a new sheet is named after the numbers in use and goes after the last tab", async () => {
  const h = await open();
  await h.add();
  await h.add();
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3"]);
  assert.deepEqual(h.labels(), ["시트 1", "시트 2", "시트 3"]);
  assert.equal(h.active(), "Sheet3");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  assert.equal(h.active(), "Sheet2");
  await h.history("studio-redo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3"]);
  // Deleting the middle one leaves "Sheet3" in use, so the next one is "Sheet4".
  await h.tabMenu("Sheet2", "delete");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet3"]);
  await h.add();
  assert.deepEqual(h.names(), ["Sheet1", "Sheet3", "Sheet4"]);
});

function userClickOk(h, dialogId) {
  const dialog = h.document.getElementById(dialogId);
  h.userClick(dialog.querySelector(".dialog-btn-primary"));
}

test("the menu inserts a sheet before the tab it was opened on and shows the new one", async () => {
  const h = await open();
  await h.add();
  await h.add();
  await h.tabMenu("Sheet2", "insert");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet4", "Sheet2", "Sheet3"]);
  assert.equal(h.active(), "Sheet4");
  assert.equal(h.menu().hidden, true);
  assert.match(h.status(), /시트 삽입: 시트 4/);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3"]);
  assert.equal(h.active(), "Sheet3");
});

test("a sheet is not inserted past the number a save takes", async () => {
  const h = await open();
  await h.openBook(Array.from({ length: 256 }, (_, i) => ({ name: "S" + (i + 1), cells: {} })));
  assert.equal(h.tabs().length, 256);
  await h.add();
  assert.equal(h.tabs().length, 256);
  assert.match(h.status(), /시트는 256개까지/);
  await h.copyAfter("S1");
  assert.equal(h.tabs().length, 256);
  assert.match(h.status(), /시트는 256개까지/);
  const insert = await h.tabMenu("S1", "insert");
  assert.equal(insert.getAttribute("aria-disabled"), "true");
});

test("deleting asks first, turns the references to the sheet into #REF!, and one undo brings it all back", async () => {
  const h = await open();
  await h.openBook([
    { name: "첫째", cells: { A1: "7", B1: "=둘째!A1+1" }, tabColor: "3366cc" },
    { name: "둘째", cells: { A1: "5", B1: "=SUM(첫째!A1:A3)" }, tabColor: "cc3333", freeze: { rows: 1, cols: 0 } },
  ]);
  await h.tabMenu("둘째", "delete");
  const dialog = h.document.getElementById("sheet-tab-delete-dialog");
  assert.equal(dialog.open, true);
  assert.equal(h.document.getElementById("sheet-tab-delete-message").textContent, "'둘째' 시트를 삭제하시겠습니까?");
  // Cancel changes nothing.
  h.userClick(dialog.querySelector("[data-dialog-close].dialog-btn"));
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["첫째", "둘째"]);
  await h.tabMenu("둘째", "delete");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["첫째"]);
  assert.equal(h.active(), "첫째");
  assert.match(h.status(), /시트 삭제: 둘째/);
  let book = await h.book();
  assert.deepEqual(Object.keys(book), ["첫째"], "the sheet and every store of it are gone");
  assert.equal(book["첫째"].cells.B1, "=#REF!+1");
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf("둘째"), null);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["첫째", "둘째"]);
  book = await h.book();
  assert.equal(book["첫째"].cells.B1, "=둘째!A1+1");
  assert.equal(book["둘째"].cells.B1, "=SUM(첫째!A1:A3)");
  assert.equal(book["둘째"].tabColor, "cc3333");
  assert.deepEqual(book["둘째"].freeze, { rows: 1, cols: 0 });
  await h.history("studio-redo");
  assert.deepEqual(h.names(), ["첫째"]);
});

test("the last shown sheet cannot be deleted or hidden", async () => {
  const h = await open();
  for (const act of ["delete", "hide"]) {
    const item = await h.tabMenu("Sheet1", act);
    assert.equal(item.getAttribute("aria-disabled"), "true", act);
  }
  assert.deepEqual(h.names(), ["Sheet1"]);
  assert.notEqual(h.document.getElementById("sheet-tab-delete-dialog").open, true);
  // The sheet menu's command says why.
  userClickMenuAct(h, "tab-delete");
  await flushAsyncTurns(30);
  assert.match(h.status(), /마지막 시트는 삭제할 수 없음/);
  userClickMenuAct(h, "tab-hide");
  await flushAsyncTurns(30);
  assert.match(h.status(), /모든 시트를 숨길 수 없음/);
});

function userClickMenuAct(h, act) {
  h.userClick(h.document.querySelector(`.md-item[data-sheet-act="${act}"]`));
}

// Picks the tab `before` (null for 끝으로 이동) in the open 이동/복사 dialog, sets 복사본 만들기 and confirms.
async function confirmPlace(h, before, copy = false) {
  h.userClick([...h.document.querySelectorAll("#sheet-tab-move-list li")].find((r) => r.dataset.sheet === (before ?? "")));
  h.document.getElementById("sheet-tab-move-copy").checked = copy;
  h.userClick(h.document.getElementById("btn-sheet-tab-move-ok"));
  await flushAsyncTurns(40);
}

// The sheet menu's 이동/복사 on the active sheet.
async function menuPlace(h, before, copy = false) {
  userClickMenuAct(h, "tab-move-copy");
  await flushAsyncTurns(30);
  await confirmPlace(h, before, copy);
}

test("renaming types the name in the tab, rewrites the formulas that name it and follows every store", async () => {
  const h = await open();
  await h.openBook([
    { name: "Sheet1", cells: { A1: "7", B1: "=Sheet2!A1+Sheet2!B1" } },
    { name: "Sheet2", cells: { A1: "5" }, tabColor: "3366cc", freeze: { rows: 1, cols: 0 }, columns: [{ index: 2, widthPx: 140 }] },
  ]);
  await h.tabMenu("Sheet1", "insert");
  await h.history("studio-undo");
  const { document, host } = h;
  const t = h.tab("Sheet2");
  t.dispatchEvent({ type: "dblclick", target: t });
  const input = document.querySelector("#sheet-tab-bar .sheet-tab-edit");
  assert.equal(input.value, "시트 2", "the tab shows the page's label, which is what is edited");
  assert.equal(input.maxLength, 31);
  assert.equal(t.hidden, true);
  input.value = "월별 합계";
  input.dispatchEvent({ type: "keydown", key: "Enter", target: input });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet1", "월별 합계"]);
  assert.equal(document.querySelector("#sheet-tab-bar .sheet-tab-edit"), null);
  let book = await h.book();
  assert.equal(book.Sheet1.cells.B1, "='월별 합계'!A1+'월별 합계'!B1");
  assert.equal(book["월별 합계"].cells.A1, "5");
  assert.equal(book.Sheet2, undefined);
  assert.equal(book["월별 합계"].tabColor, "3366cc");
  assert.deepEqual(book["월별 합계"].freeze, { rows: 1, cols: 0 });
  assert.deepEqual(book["월별 합계"].columns, [{ index: 2, widthPx: 140 }]);
  assert.equal(h.active(), "Sheet1");
  assert.deepEqual(h.engine.requests.filter((r) => r.sessionAction === "sheetRefs").map((r) => [r.op, r.sheet, r.newName]), [["rename", "Sheet2", "월별 합계"]]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  book = await h.book();
  assert.equal(book.Sheet1.cells.B1, "=Sheet2!A1+Sheet2!B1");
  assert.equal(book.Sheet2.tabColor, "3366cc");
  await h.history("studio-redo");
  assert.deepEqual(h.names(), ["Sheet1", "월별 합계"]);
  assert.ok(host);
});

test("the active sheet keeps being active under its new name", async () => {
  const h = await open();
  await h.add();
  assert.equal(h.active(), "Sheet2");
  const t = h.tab("Sheet2");
  t.dispatchEvent({ type: "dblclick", target: t });
  const input = h.document.querySelector("#sheet-tab-bar .sheet-tab-edit");
  input.value = "둘째";
  input.dispatchEvent({ type: "keydown", key: "Enter", target: input });
  await flushAsyncTurns(30);
  assert.equal(h.active(), "둘째");
  assert.equal(h.document.activeElement, h.tab("둘째"), "the focus goes to the renamed tab");
});

test("a name that breaks a rule keeps the tab in editing with the reason, Escape leaves it and blur drops it", async () => {
  const h = await open();
  await h.add();
  const { document } = h;
  const start = () => {
    const t = h.tab("Sheet2");
    t.focus();
    t.dispatchEvent({ type: "keydown", key: "F2", target: t });
    return document.querySelector("#sheet-tab-bar .sheet-tab-edit");
  };
  const press = (input, key) => input.dispatchEvent({ type: "keydown", key, target: input });
  let input = start();
  const bad = [
    ["", /시트 이름을 입력/],
    ["가".repeat(32), /31자까지/],
    ["a/b", /쓸 수 없는 글자: \//],
    ["'a", /작은따옴표/],
    ["history", /예약된 시트 이름/],
    ["시트 1", /이미 있는 시트 이름/],
    ["SHEET1", /이미 있는 시트 이름/],
  ];
  for (const [text, reason] of bad) {
    input.value = text;
    press(input, "Enter");
    await flushAsyncTurns(10);
    assert.match(h.status(), reason, JSON.stringify(text));
    assert.equal(input.getAttribute("aria-invalid"), "true");
    assert.equal(document.querySelector("#sheet-tab-bar .sheet-tab-edit"), input, "still editing");
  }
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  press(input, "Escape");
  await flushAsyncTurns(10);
  assert.equal(document.querySelector("#sheet-tab-bar .sheet-tab-edit"), null);
  assert.equal(h.tab("Sheet2").hidden, false);
  // Blur with a bad name drops the edit and says why; with the unchanged label it changes nothing.
  input = start();
  input.value = "a?b";
  input.blur();
  await flushAsyncTurns(10);
  assert.equal(document.querySelector("#sheet-tab-bar .sheet-tab-edit"), null);
  assert.match(h.status(), /쓸 수 없는 글자/);
  input = start();
  press(input, "Enter");
  await flushAsyncTurns(10);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  assert.equal(h.engine.requests.some((r) => r.sessionAction === "sheetRefs"), false);
  // A name another sheet shows as its label is taken: "시트 1" is Sheet1's.
  input = start();
  input.value = "시트 1";
  press(input, "Enter");
  assert.match(h.status(), /이미 있는 시트 이름/);
});

test("a rename needs no engine when nothing names a sheet, and what the engine refuses changes nothing", async () => {
  const h = await open();
  await h.openBook([{ name: "Sheet1", cells: { A1: "x" } }]);
  await h.add();
  const t = h.tab("Sheet2");
  t.dispatchEvent({ type: "dblclick", target: t });
  const input = h.document.querySelector("#sheet-tab-bar .sheet-tab-edit");
  input.value = "둘째";
  input.dispatchEvent({ type: "keydown", key: "Enter", target: input });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet1", "둘째"]);
  assert.equal(h.engine.requests.some((r) => r.sessionAction === "sheetRefs"), false);
});

test("with a formula in the book the engine is asked, and a name it refuses leaves the sheets as they were", async () => {
  const h = await open();
  await h.openBook([{ name: "A", cells: { A1: "=B!A1" } }, { name: "B", cells: {} }]);
  const rename = async (name) => {
    const t = h.tab("B");
    t.dispatchEvent({ type: "dblclick", target: t });
    const edit = h.document.querySelector("#sheet-tab-bar .sheet-tab-edit");
    edit.value = name;
    edit.dispatchEvent({ type: "keydown", key: "Enter", target: edit });
    await flushAsyncTurns(30);
  };
  h.engine.state.refuse = "이미 있는 시트 이름입니다.";
  await rename("fine");
  assert.equal(h.engine.requests.filter((r) => r.sessionAction === "sheetRefs").length, 1);
  assert.match(h.status(), /이미 있는 시트 이름입니다/);
  assert.deepEqual(h.names(), ["A", "B"]);
  assert.equal(h.document.querySelector("#sheet-tab-bar .sheet-tab-edit"), null);
  assert.deepEqual((await h.saved()).map((sheet) => sheet.cells.A1), ["=B!A1", undefined]);
  h.engine.state.refuse = "";
  await rename("fine");
  assert.deepEqual(h.names(), ["A", "fine"]);
  assert.equal((await h.saved())[0].cells.A1, "=fine!A1");
});

test("a copy goes right after its source, keeps formulas as written and takes the layout and the rules", async () => {
  const h = await open();
  await h.openBook([
    { name: "Sheet1", cells: { A1: "7", B1: "=A1+Sheet2!A1+Sheet1!A1" }, tabColor: "3366cc", merges: ["A3:B4"] },
    { name: "Sheet2", cells: { A1: "5" } },
  ]);
  await h.copyAfter("Sheet1");
  assert.deepEqual(h.names(), ["Sheet1", "시트 1 (2)", "Sheet2"]);
  assert.equal(h.active(), "시트 1 (2)");
  const book = await h.book();
  assert.equal(book["시트 1 (2)"].cells.B1, "=A1+Sheet2!A1+Sheet1!A1", "text kept: the bare reference now points into the copy, the named ones where they did");
  assert.deepEqual(book.Sheet1.cells, { A1: "7", B1: "=A1+Sheet2!A1+Sheet1!A1" });
  assert.equal(book["시트 1 (2)"].tabColor, "3366cc");
  assert.deepEqual(book["시트 1 (2)"].merges, ["A3:B4"]);
  await h.copyAfter("Sheet1");
  assert.deepEqual(h.names(), ["Sheet1", "시트 1 (3)", "시트 1 (2)", "Sheet2"]);
  await h.history("studio-undo");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.get("시트 1 (2)"), null);
});

test("a copy takes the tables of its source under names of their own and a save sends all of them (PD-224)", async () => {
  const h = await open();
  const table = (name, range) => ({ name, range, header: true, totals: false, columns: ["a", "b"], rowStripes: true, columnStripes: false, firstColumn: false, lastColumn: false });
  await h.openBook([
    { name: "Sheet1", cells: { A1: "a", B1: "b" }, tables: [table("Sales", "A1:B4")] },
    { name: "Sheet2", cells: {}, tables: [table("Other", "C1:D3")] },
  ]);
  let book = await h.book();
  assert.deepEqual(book.Sheet1.tables.map((t) => t.name), ["Sales"]);
  assert.deepEqual(book.Sheet2.tables.map((t) => t.name), ["Other"]);
  await h.copyAfter("Sheet1");
  book = await h.book();
  assert.deepEqual(book["시트 1 (2)"].tables.map((t) => [t.name, t.range]), [["Sales_2", "A1:B4"]]);
  assert.deepEqual(book.Sheet1.tables.map((t) => t.name), ["Sales"], "the source keeps its name");
  await h.history("studio-undo");
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.get("시트 1 (2)"), null);
  assert.deepEqual((await h.book()).Sheet1.tables.map((t) => t.name), ["Sales"]);
  // Deleting a sheet takes its tables with it; undo brings them back.
  await h.tabMenu("Sheet2", "delete");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.equal((await h.book()).Sheet2, undefined);
  await h.history("studio-undo");
  assert.deepEqual((await h.book()).Sheet2.tables.map((t) => t.name), ["Other"]);
});

test("a copy of a long name is cut to fit the name length", async () => {
  const h = await open();
  const long = "가".repeat(31);
  await h.openBook([{ name: long, cells: { A1: "x" } }, { name: "다른", cells: {} }]);
  await h.copyAfter(long);
  const copyName = h.names()[1];
  assert.equal(h.names()[0], long);
  assert.ok(copyName.length <= 31 && copyName.endsWith(" (2)"), copyName);
  assert.equal(copyName, "가".repeat(27) + " (2)");
  await h.copyAfter(long);
  assert.equal(h.names()[1], "가".repeat(27) + " (3)");
});

test("the 이동/복사 dialog moves a tab one place left or right; the tab menu has no item of its own for it", async () => {
  const h = await open();
  await h.add();
  await h.add();
  for (const act of ["copy", "move-left", "move-right"]) assert.equal(h.menu().querySelector(`[data-tab-act="${act}"]`), null, act);
  await h.moveBy("Sheet1", 1);
  assert.deepEqual(h.names(), ["Sheet2", "Sheet1", "Sheet3"]);
  assert.equal(h.active(), "Sheet1", "the moved sheet becomes the active one, as 이동/복사 does");
  await h.moveBy("Sheet3", -1);
  assert.deepEqual(h.names(), ["Sheet2", "Sheet3", "Sheet1"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet2", "Sheet1", "Sheet3"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3"]);
  // A name that looks like a number keeps its place (an object's keys would sort it first).
  await h.moveBy("Sheet3", -1);
  const t = h.tab("Sheet1");
  t.dispatchEvent({ type: "dblclick", target: t });
  const input = h.document.querySelector("#sheet-tab-bar .sheet-tab-edit");
  input.value = "2024";
  input.dispatchEvent({ type: "keydown", key: "Enter", target: input });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["2024", "Sheet3", "Sheet2"]);
});

test("dragging a tab past its neighbours moves the sheet, and the click that ends the drag does not switch tabs", async () => {
  const h = await open();
  await h.add();
  await h.add();
  const { document } = h;
  // Three tabs of 80px side by side.
  h.tabs().forEach((t, i) => {
    t.getBoundingClientRect = () => ({ left: 10 + i * 80, top: 0, width: 80, height: 24 });
  });
  const first = h.tab("Sheet1");
  first.dispatchEvent({ type: "mousedown", target: first, clientX: 40, button: 0 });
  // Under the threshold it is a click, not a drag.
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 42 });
  assert.equal(first.classList.contains("dragging"), false);
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 150 });
  assert.equal(first.classList.contains("dragging"), true);
  assert.equal(first.style.transform, "translateX(110px)");
  assert.equal(h.tab("Sheet2").style.transform, "translateX(-80px)", "the tab it passed makes room");
  assert.equal(h.tab("Sheet3").style.transform, "", "the tab it did not reach stays");
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 150 });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet2", "Sheet1", "Sheet3"]);
  assert.equal(h.active(), "Sheet3");
  assert.ok(h.tabs().every((t) => t.style.transform === "" && !t.classList.contains("dragging")));
  // The click that ends a drag is swallowed once.
  h.tab("Sheet1").click();
  await flushAsyncTurns(30);
  assert.equal(h.active(), "Sheet3");
  h.tab("Sheet1").click();
  await flushAsyncTurns(30);
  assert.equal(h.active(), "Sheet1");
  // A drag that ends where it began moves nothing and adds no undo step.
  h.tabs().forEach((t, i) => {
    t.getBoundingClientRect = () => ({ left: 10 + i * 80, top: 0, width: 80, height: 24 });
  });
  const before = h.names();
  const second = h.tab("Sheet2");
  second.dispatchEvent({ type: "mousedown", target: second, clientX: 40, button: 0 });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 60 });
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 60 });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), before);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3"], "the one undo step is the first drag's");
});

test("hiding takes the tab away and keeps the sheet; the list brings it back, and each is one undo step", async () => {
  const h = await open();
  await h.openBook([{ name: "하나", cells: {} }, { name: "둘", cells: { A1: "hidden data" } }, { name: "셋", cells: {} }]);
  await h.tabMenu("둘", "hide");
  assert.deepEqual(h.names(), ["하나", "셋"]);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.hiddenOf("둘"), true);
  assert.match(h.status(), /시트 숨김: 둘/);
  // The order keeps the hidden sheet where it was, and the save request carries both.
  const sent = await h.saved();
  assert.deepEqual(sent.map((s) => s.name), ["하나", "둘", "셋"]);
  assert.deepEqual(sent.map((s) => s.hidden === true), [false, true, false]);
  assert.equal(sent[1].cells.A1, "hidden data");
  // The list shows what is hidden by its label; the first row is picked at first.
  assert.equal((await h.tabMenu("하나", "unhide")).getAttribute("aria-disabled"), null);
  const dialog = h.document.getElementById("sheet-tab-unhide-dialog");
  assert.equal(dialog.open, true);
  const rows = [...h.document.querySelectorAll("#sheet-tab-unhide-list li")];
  assert.deepEqual(rows.map((r) => r.textContent), ["둘"]);
  assert.equal(rows[0].getAttribute("aria-selected"), "true");
  h.userClick(dialog.querySelector(".dialog-btn-primary"));
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["하나", "둘", "셋"]);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.hiddenOf("둘"), false);
  assert.equal((await h.tabMenu("하나", "unhide")).getAttribute("aria-disabled"), "true", "nothing is hidden now");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["하나", "셋"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["하나", "둘", "셋"]);
});

function userClickStudioSave(h) {
  h.userClick(studioItem(h.document, "studio-save"));
}

test("hiding the active sheet shows its neighbour, hidden sheets are skipped by moves, and a list can bring back several", async () => {
  const h = await open();
  await h.openBook(["하나", "둘", "셋", "넷"].map((name) => ({ name, cells: {} })));
  await h.tabMenu("넷", "hide");
  await h.moveBy("하나", 1);
  assert.deepEqual(h.names(), ["둘", "하나", "셋"]);
  await h.tabMenu("둘", "hide");
  assert.deepEqual(h.names(), ["하나", "셋"]);
  assert.equal(h.active(), "하나");
  // Moving 셋 left passes the hidden 둘 and lands before 하나.
  await h.moveBy("셋", -1);
  assert.deepEqual(h.names(), ["셋", "하나"]);
  assert.deepEqual((await h.saved()).map((s) => s.name), ["둘", "셋", "하나", "넷"], "the hidden sheets stay where they were");
  await h.tabMenu("하나", "unhide");
  const rows = [...h.document.querySelectorAll("#sheet-tab-unhide-list li")];
  assert.deepEqual(rows.map((r) => r.textContent).sort((a, b) => a.localeCompare(b)), ["넷", "둘"]);
  rows[1].dispatchEvent({ type: "click", target: rows[1], ctrlKey: true });
  assert.deepEqual(rows.map((r) => r.getAttribute("aria-selected")), ["true", "true"]);
  h.userClick(h.document.querySelector("#sheet-tab-unhide-dialog .dialog-btn-primary"));
  await flushAsyncTurns(30);
  assert.equal(h.tabs().length, 4);
  assert.match(h.status(), /시트 숨기기 취소: /);
});

test("the hiding of the active sheet shows the sheet after it, else the one before", async () => {
  const h = await open();
  await h.add();
  await h.add();
  await h.tabMenu("Sheet3", "hide");
  assert.equal(h.active(), "Sheet2");
  await h.tabMenu("Sheet2", "hide");
  assert.equal(h.active(), "Sheet1");
});

test("closing the hidden-sheet list any other way picks nothing", async () => {
  const h = await open();
  await h.add();
  await h.tabMenu("Sheet1", "hide");
  await h.tabMenu("Sheet2", "unhide");
  const dialog = h.document.getElementById("sheet-tab-unhide-dialog");
  h.userClick(dialog.querySelector("[data-dialog-close].dialog-btn"));
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet2"]);
  assert.equal(dialog.open, false);
});

test("the sheet menu runs the same commands on the active sheet", async () => {
  const h = await open();
  userClickMenuAct(h, "tab-insert");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet2", "Sheet1"], "inserted before the active sheet");
  // 이동/복사 of the active sheet: a copy to the end, then the copy to the front.
  await menuPlace(h, null, true);
  assert.equal(h.tabs().length, 3);
  const copied = h.active();
  await menuPlace(h, h.names()[0]);
  assert.equal(h.names()[0], copied, "the copy went before the first tab");
  userClickMenuAct(h, "tab-hide");
  await flushAsyncTurns(30);
  assert.equal(h.tabs().length, 2);
  userClickMenuAct(h, "tab-rename");
  await flushAsyncTurns(30);
  assert.ok(h.document.querySelector("#sheet-tab-bar .sheet-tab-edit"));
});

test("the menu is greyed per tab and its keys skip what cannot run", async () => {
  const h = await open();
  await h.add();
  const t = h.tab("Sheet1");
  t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  const off = [...h.menu().querySelectorAll(".md-item")].filter((el) => el.getAttribute("aria-disabled") === "true").map((el) => el.dataset.tabAct);
  assert.deepEqual(off, ["unhide", "ungroup"]);
  const focused = () => h.document.activeElement.dataset.tabAct;
  assert.equal(focused(), "insert");
  const press = (key) => h.menu().dispatchEvent({ type: "keydown", key, target: h.document.activeElement });
  press("End");
  assert.equal(focused(), "select-all", "ungroup is greyed and skipped");
  press("ArrowUp");
  assert.equal(focused(), "hide", "unhide is greyed and skipped");
  press("ArrowUp");
  assert.equal(h.document.activeElement.dataset.tabSub, "color");
  press("ArrowUp");
  assert.equal(focused(), "move-copy");
  press("Escape");
  assert.equal(h.menu().hidden, true);
});

test("a file opens in its own order on its first shown sheet, and the order and the hidden flag come back out of a save", async () => {
  const h = await open();
  await h.openBook([
    { name: "숨김", cells: { A1: "h" }, hidden: true },
    { name: "2024", cells: { A1: "a" } },
    { name: "10", cells: { A1: "b" } },
    { name: "가", cells: { A1: "c" }, hidden: true },
    { name: "Sheet9", cells: { A1: "d" } },
  ]);
  assert.deepEqual(h.names(), ["2024", "10", "Sheet9"], "numeric names keep the file's order, not an object's");
  assert.deepEqual(h.labels(), ["2024", "10", "시트 9"]);
  assert.equal(h.active(), "2024", "the hidden first sheet is not the one shown");
  const sent = await h.saved();
  assert.deepEqual(sent.map((s) => [s.name, s.hidden === true]), [["숨김", true], ["2024", false], ["10", false], ["가", true], ["Sheet9", false]]);
  assert.deepEqual(sent.map((s) => s.cells.A1), ["h", "a", "b", "c", "d"]);
});

// A step of a sheet's name or existence puts the sheet back with everything its layout holds, and a protection (with the
// digest of its password) is never lost or lifted by it (PD-216, PD-221).
test("renaming and deleting a protected sheet, then undo and redo, keep its protection, password digest and layout", async () => {
  const h = await open();
  await h.add();
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const pwd = { kind: "both", alg: "SHA-512", hash: "OFFLINE-1-1", salt: "S", spin: 1, key: "K" };
  const protect = { on: true, deny: ["formatCells"], ranges: [{ name: "r", sqref: ["B2:B3"], pwd }], pwd };
  layout.setProtect("Sheet2", protect);
  layout.setFreeze("Sheet2", { rows: 1, cols: 0 });
  layout.setPage("Sheet2", { orientation: "landscape" });
  layout.setHidden("Sheet2", "row", 3, 4, true);
  layout.addMerge("Sheet2", 1, 1, 2, 2);
  layout.setFilter("Sheet2", { range: { r1: 5, c1: 1, r2: 9, c2: 3 }, columns: [], hidden: [] });
  const kept = structuredClone(layout.getAll());
  assert.deepEqual(layout.protectOf("Sheet2"), protect);
  const same = (label) => {
    assert.deepEqual(layout.getAll(), kept, label);
    assert.deepEqual(layout.protectOf("Sheet2"), protect, label + ": the protection and the digest of the password");
  };
  const t = h.tab("Sheet2");
  t.dispatchEvent({ type: "dblclick", target: t });
  const input = h.document.querySelector("#sheet-tab-bar .sheet-tab-edit");
  input.value = "둘째";
  input.dispatchEvent({ type: "keydown", key: "Enter", target: input });
  await flushAsyncTurns(30);
  assert.deepEqual(layout.protectOf("둘째"), protect, "the rename carries the protection");
  assert.equal(layout.protectOf("Sheet2"), null);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  same("undo of the rename");
  await h.history("studio-redo");
  assert.deepEqual(layout.protectOf("둘째"), protect, "redo of the rename");
  assert.equal(layout.protectOf("Sheet2"), null);
  await h.history("studio-undo");
  same("and the undo again");

  await h.tabMenu("Sheet2", "delete");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet1"]);
  assert.equal(layout.protectOf("Sheet2"), null, "the deleted sheet has none");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
  same("undo of the delete");
  await h.history("studio-redo");
  assert.deepEqual(h.names(), ["Sheet1"]);
  await h.history("studio-undo");
  same("and the undo of the delete again");
});

test("a very hidden sheet has no tab, is not offered by 숨기기 취소, and stays very hidden through a save (PD-209)", async () => {
  const h = await open();
  await h.openBook([
    { name: "보임", cells: { A1: "a" } },
    { name: "숨김", cells: { A1: "h" }, hidden: true },
    { name: "깊은", cells: { A1: "v" }, hidden: true, veryHidden: true },
  ]);
  assert.deepEqual(h.names(), ["보임"]);
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  assert.equal(layout.veryHiddenOf("깊은"), true);
  assert.equal(layout.veryHiddenOf("숨김"), false);
  await h.tabMenu("보임", "unhide");
  const rows = [...h.document.querySelectorAll("#sheet-tab-unhide-list li")];
  assert.deepEqual(rows.map((r) => r.textContent), ["숨김"], "the list holds the hidden sheet only");
  h.userClick(h.document.querySelector("#sheet-tab-unhide-dialog .dialog-btn-primary"));
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["보임", "숨김"]);
  // With only a very hidden sheet left, the command is greyed.
  const t = h.tab("보임");
  t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  assert.equal(h.menu().querySelector('[data-tab-act="unhide"]').getAttribute("aria-disabled"), "true", "only a very hidden sheet is left");
  const sent = await h.saved();
  assert.deepEqual(sent.map((s) => [s.name, s.hidden === true, s.veryHidden === true]), [["보임", false, false], ["숨김", false, false], ["깊은", true, true]]);
  // A sheet that was hidden by the menu goes out as hidden, not as very hidden.
  await h.tabMenu("숨김", "hide");
  const again = await h.saved();
  assert.deepEqual(again.map((s) => [s.name, s.hidden === true, s.veryHidden === true]), [["보임", false, false], ["숨김", true, false], ["깊은", true, true]]);
});

test("a drag with Ctrl held copies the sheet before the tab the pointer is at, and shows the slot (PD-209)", async () => {
  const h = await open();
  await h.openBook([
    { name: "Sheet1", cells: { A1: "1" } },
    { name: "Sheet2", cells: { A1: "2" } },
    { name: "Sheet3", cells: { A1: "3" } },
  ]);
  const { document } = h;
  const place = () => h.tabs().forEach((t, i) => {
    t.getBoundingClientRect = () => ({ left: 10 + i * 80, top: 0, width: 80, height: 24 });
  });
  place();
  const first = h.tab("Sheet1");
  first.dispatchEvent({ type: "mousedown", target: first, clientX: 40, button: 0 });
  // Between the middles of the second and third tab: the slot is before Sheet3.
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 200, ctrlKey: true });
  assert.equal(document.getElementById("sheet-tab-bar").classList.contains("copying"), true);
  assert.deepEqual(h.tabs().map((t) => t.classList.contains("drop-before")), [false, false, true]);
  assert.ok(h.tabs().every((t) => t.style.transform === ""), "the tabs stay where they are");
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 200, ctrlKey: true });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "시트 1 (2)", "Sheet3"]);
  assert.equal(h.active(), "시트 1 (2)");
  assert.ok(h.tabs().every((t) => !t.classList.contains("drop-before") && !t.classList.contains("drop-end")));
  assert.equal(document.getElementById("sheet-tab-bar").classList.contains("copying"), false);
  const book = await h.book();
  assert.equal(book["시트 1 (2)"].cells.A1, "1");
  // Past the last tab the copy goes to the end; the mark is on the right edge of the last tab.
  place();
  const second = h.tab("Sheet2");
  second.dispatchEvent({ type: "mousedown", target: second, clientX: 100, button: 0 });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 500, ctrlKey: true });
  assert.equal(h.tabs().at(-1).classList.contains("drop-end"), true);
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 500, ctrlKey: true });
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "시트 1 (2)", "Sheet3", "시트 2 (2)"]);
  // Letting go of Ctrl before the drop is a move again.
  place();
  const third = h.tab("Sheet3");
  third.dispatchEvent({ type: "mousedown", target: third, clientX: 270, button: 0 });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 200, ctrlKey: true });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 90 });
  assert.equal(document.getElementById("sheet-tab-bar").classList.contains("copying"), false);
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 90 });
  await flushAsyncTurns(30);
  assert.equal(h.names().length, 5, "no sheet was added");
  assert.equal(h.names().indexOf("Sheet3") < 3, true);
  // One undo step takes a copy back.
  await h.history("studio-undo");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "시트 1 (2)", "Sheet3", "시트 2 (2)"].filter((n) => n !== "시트 2 (2)"));
});

test("이동/복사 lists the sheets with a tab and 끝으로 이동, moves or copies before the one picked, and cancelling does nothing (PD-209)", async () => {
  const h = await open();
  await h.openBook([
    { name: "A", cells: { A1: "a" } },
    { name: "B", cells: { A1: "b" }, hidden: true },
    { name: "C", cells: { A1: "c" } },
    { name: "D", cells: { A1: "d" } },
  ]);
  const { document, userClick } = h;
  const dialog = () => document.getElementById("sheet-tab-move-dialog");
  const rows = () => [...document.querySelectorAll("#sheet-tab-move-list li")];
  const pick = async (label, copy) => {
    userClick(rows().find((r) => r.textContent === label));
    document.getElementById("sheet-tab-move-copy").checked = copy;
    userClick(document.getElementById("btn-sheet-tab-move-ok"));
    await flushAsyncTurns(30);
  };
  await h.tabMenu("A", "move-copy");
  assert.equal(dialog().open, true);
  assert.equal(document.getElementById("sheet-tab-move-title").textContent, "이동/복사");
  assert.deepEqual(rows().map((r) => r.textContent), ["A", "C", "D", "(끝으로 이동)"], "a hidden sheet is not listed");
  assert.equal(rows().find((r) => r.getAttribute("aria-selected") === "true").textContent, "C", "the sheet after this one is picked first");
  assert.equal(document.getElementById("sheet-tab-move-copy").checked, false);
  // 취소 changes nothing.
  userClick(dialog().querySelector("[data-dialog-close].dialog-btn"));
  await flushAsyncTurns(20);
  assert.deepEqual(h.names(), ["A", "C", "D"]);
  // Move A to the end.
  await h.tabMenu("A", "move-copy");
  await pick("(끝으로 이동)", false);
  assert.deepEqual(h.names(), ["C", "D", "A"]);
  assert.equal(h.active(), "A");
  // Copy D before C.
  await h.tabMenu("D", "move-copy");
  await pick("C", true);
  assert.deepEqual(h.names(), ["D (2)", "C", "D", "A"]);
  assert.equal(h.active(), "D (2)");
  // A move before itself is nothing and adds no step.
  await h.tabMenu("C", "move-copy");
  await pick("C", false);
  assert.deepEqual(h.names(), ["D (2)", "C", "D", "A"]);
  // Each of the two steps is one undo step; the hidden sheet kept its place in the order.
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["C", "D", "A"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["A", "C", "D"]);
  const sent = await h.saved();
  assert.deepEqual(sent.map((s) => s.name), ["A", "B", "C", "D"]);
});

test("a copy brings the names scoped to its source and refers to itself, and the limit of sheets and a protected structure stop it (PD-214, PD-216)", async () => {
  const h = await open();
  await h.openBook([
    { name: "Sheet1", cells: { A1: "1", B1: "=Local" } },
    { name: "Sheet2", cells: { A1: "2" } },
  ]);
  const namesApi = h.host.__EASYOFFICE_SHEET_NAMES__;
  namesApi.replaceAll([
    { name: "Local", scope: "Sheet1", refersTo: "Sheet1!$A$1:Sheet1!$B$2+Sheet2!$A$1+\"Sheet1!\"" },
    { name: "Global", refersTo: "Sheet1!$A$1" },
    { name: "Other", scope: "Sheet2", refersTo: "Sheet2!$A$1" },
  ], true);
  await h.copyAfter("Sheet1");
  const copy = h.active();
  assert.equal(copy, "시트 1 (2)");
  const all = namesApi.getAll();
  assert.equal(all.length, 4);
  assert.deepEqual(all.find((d) => d.scope === copy), { name: "Local", scope: copy, refersTo: "'시트 1 (2)'!$A$1:'시트 1 (2)'!$B$2+Sheet2!$A$1+\"Sheet1!\"" });
  assert.equal(all.find((d) => d.name === "Local" && d.scope === "Sheet1").refersTo.startsWith("Sheet1!"), true, "the source keeps its own");
  assert.equal(all.find((d) => d.name === "Global").scope, undefined, "a name of the workbook is not copied");
  // The names go with the step: one undo takes the copy and its names back.
  await h.history("studio-undo");
  assert.equal(namesApi.getAll().length, 3);
  // A protected structure refuses the dialog and the copy alike.
  h.host.__EASYOFFICE_SHEET_PROTECT__.setWorkbook({ structure: true, windows: false });
  const t = h.tab("Sheet1");
  t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  assert.equal(h.menu().querySelector('[data-tab-act="move-copy"]').getAttribute("aria-disabled"), "true");
  h.host.__EASYOFFICE_SHEET_PROTECT__.setWorkbook(null);
});

test("the key held as the button goes up decides between a copy and a move, and a move to the same place is no step (PD-209)", async () => {
  const h = await open();
  await h.openBook([{ name: "Sheet1", cells: { A1: "1" } }, { name: "Sheet2", cells: { A1: "2" } }, { name: "Sheet3", cells: { A1: "3" } }]);
  const { document } = h;
  const place = () => h.tabs().forEach((t, i) => {
    t.getBoundingClientRect = () => ({ left: 10 + i * 80, top: 0, width: 80, height: 24 });
  });
  // Ctrl went up before the pointer moved on and the button goes up without it: a move, not a copy.
  place();
  const first = h.tab("Sheet1");
  first.dispatchEvent({ type: "mousedown", target: first, clientX: 40, button: 0 });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 200, ctrlKey: true });
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 200 });
  await flushAsyncTurns(30);
  assert.equal(h.names().length, 3, "no copy");
  // The other way round: Ctrl goes down after the last move and is held at the release: a copy at the release point.
  place();
  const second = h.tab("Sheet2");
  second.dispatchEvent({ type: "mousedown", target: second, clientX: 100, button: 0 });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 40 });
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 40, ctrlKey: true });
  await flushAsyncTurns(30);
  assert.equal(h.names().length, 4, "one copy");
  // A move before the sheet that already follows it, or before itself, changes nothing.
  const steps = async () => (await h.saved()).length;
  const before = h.names();
  const only = h.tab(before[0]);
  await h.tabMenu(before[0], "move-copy");
  const rows = [...document.querySelectorAll("#sheet-tab-move-list li")];
  h.userClick(rows[1]);
  h.userClick(document.getElementById("btn-sheet-tab-move-ok"));
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), before);
  await h.history("studio-undo");
  assert.equal(h.names().length, 3, "the one undo step is the copy's, the move before the next tab made none");
  assert.ok(only && (await steps()) === 3);
});

test("a copy of a sheet takes its names with their references moved by the sheet name, never by a part of another name, and is refused when it cannot take them whole (PD-214)", async () => {
  const h = await open();
  await h.openBook([{ name: "시트1", cells: { A1: "1" } }, { name: "Sheet2", cells: { A1: "2" } }]);
  const namesApi = h.host.__EASYOFFICE_SHEET_NAMES__;
  assert.equal(namesApi.retarget("내시트1!A1+[1]시트1!A1+시트1!A1+'시트1'!B2+\"시트1!x\"", "시트1", "시트1 (2)"), "내시트1!A1+[1]시트1!A1+'시트1 (2)'!A1+'시트1 (2)'!B2+\"시트1!x\"");
  assert.equal(namesApi.retarget("Xsheet1!A1+sheet1!A1+Sheet1_2!A1+Sheet1.x!A1", "Sheet1", "Z"), "Xsheet1!A1+Z!A1+Sheet1_2!A1+Sheet1.x!A1");
  // A definition that would pass its length is refused whole, and so is a list that would pass the limit.
  const long = "시트1!$A$1" + "+1".repeat(4100);
  namesApi.replaceAll([{ name: "Long", scope: "시트1", refersTo: long }, { name: "Short", scope: "시트1", refersTo: "시트1!$A$1" }], true);
  assert.equal(namesApi.copiedFor(namesApi.getAll(), "시트1", "시트1 (2)"), null, "a longer name text than the limit");
  namesApi.replaceAll([{ name: "Short", scope: "시트1", refersTo: "시트1!$A$1" }], true);
  assert.equal(namesApi.copiedFor(namesApi.getAll(), "시트1", "시트1 (2)").length, 1);
  const many = Array.from({ length: namesApi.MAX_NAMES - 1 }, (_, i) => ({ name: "N" + i, refersTo: "Sheet2!$A$1" }));
  namesApi.replaceAll([...many, { name: "Own", scope: "시트1", refersTo: "시트1!$A$1" }], true);
  assert.equal(namesApi.copiedFor(namesApi.getAll(), "시트1", "시트1 (2)"), null, "the list would pass its limit");
  await h.copyAfter("시트1");
  assert.deepEqual(h.names(), ["시트1", "Sheet2"], "no copy was made");
  assert.match(h.status(), /이름 정의가 한도를 넘어/);
});

test("탭 색 colours the tab as the other spreadsheet program does: the colour is the background of a tab that is not chosen, a bar under the chosen one (PD-229)", async () => {
  const h = await open();
  await h.openBook([{ name: "Sheet1", cells: { A1: "1" }, tabColor: "112244" }, { name: "Sheet2", cells: { A1: "2" }, tabColor: "ffcc00" }, { name: "Sheet3", cells: { A1: "3" } }]);
  const style = (name, prop) => h.tab(name).style.getPropertyValue(prop);
  // Sheet1 is chosen: it has the bar value and the text it already had; Sheet2 is the colour with black text on the light colour.
  assert.equal(h.tab("Sheet1").dataset.tabColor, "112244");
  assert.equal(style("Sheet1", "--tab-color"), "#112244");
  assert.equal(style("Sheet1", "--tab-text"), "#ffffff", "white on a dark colour");
  assert.equal(style("Sheet2", "--tab-color"), "#ffcc00");
  assert.equal(style("Sheet2", "--tab-text"), "#000000", "black on a light colour");
  assert.equal(h.tab("Sheet3").dataset.tabColor, undefined);
  assert.equal(h.tab("Sheet3").style.getPropertyValue("--tab-color"), "");
  // Choosing a tab moves nothing: the colour stays on the tab and only the look (CSS) differs.
  h.tab("Sheet2").click();
  await flushAsyncTurns(30);
  assert.equal(h.active(), "Sheet2");
  assert.equal(h.tab("Sheet2").dataset.tabColor, "ffcc00");
});

test("the 탭 색 palette sets the colour of the tab it was opened on, 색 없음 takes it off, each is one undo step and the file gets it back (PD-229)", async () => {
  const h = await open();
  await h.openBook([{ name: "Sheet1", cells: { A1: "1" } }, { name: "Sheet2", cells: { A1: "2" } }]);
  const { document, userClick } = h;
  const openMenu = (name) => {
    const t = h.tab(name);
    t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  };
  const swatches = () => [...document.querySelectorAll("#sheet-tab-color-panel .sb-hl-swatch")];
  openMenu("Sheet2");
  assert.equal(document.querySelector('#sheet-tab-menu [data-tab-sub="color"]').getAttribute("aria-disabled"), null);
  const red = swatches().find((s) => s.title === "#ff0000");
  userClick(red);
  await flushAsyncTurns(40);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf("Sheet2"), "ff0000");
  assert.equal(h.tab("Sheet2").style.getPropertyValue("--tab-color"), "#ff0000");
  assert.equal(h.tab("Sheet1").dataset.tabColor, undefined, "only the tab it was opened on");
  assert.equal(document.getElementById("sheet-tab-menu").hidden, true, "the menu closes");
  assert.equal((await h.saved()).find((s) => s.name === "Sheet2").tabColor, "ff0000");
  // The palette marks the colour in use; the colour of another picker ("다른 색...") goes the same way.
  openMenu("Sheet2");
  assert.equal(swatches().find((s) => s.classList.contains("selected"))?.title, "#ff0000");
  const input = document.getElementById("sheet-tab-color-input");
  input.value = "#123456";
  input.onchange();
  await flushAsyncTurns(40);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf("Sheet2"), "123456");
  // 색 없음.
  openMenu("Sheet2");
  userClick([...document.querySelectorAll("#sheet-tab-color-panel .sb-hl-palette-actions button")][0]);
  await flushAsyncTurns(40);
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf("Sheet2"), null);
  assert.equal(h.tab("Sheet2").dataset.tabColor, undefined);
  // The same colour again is no step; each of the others is exactly one.
  openMenu("Sheet1");
  userClick(swatches().find((s) => s.title === "#00ff00"));
  await flushAsyncTurns(40);
  openMenu("Sheet1");
  userClick(swatches().find((s) => s.title === "#00ff00"));
  await flushAsyncTurns(40);
  await h.history("studio-undo");
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf("Sheet1"), null, "one undo takes the colour off, as the second press was no step");
  await h.history("studio-undo");
  assert.equal(h.host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf("Sheet2"), "123456");
  assert.equal(h.tab("Sheet2").dataset.tabColor, "123456", "the strip follows the undo");
});

test("a protected workbook structure and a protected sheet keep the tab colour from changing (PD-216, PD-229)", async () => {
  const h = await open();
  await h.openBook([{ name: "Sheet1", cells: { A1: "1" } }, { name: "Sheet2", cells: { A1: "2" }, protect: { on: true, deny: [] } }]);
  const { document } = h;
  const sub = () => document.querySelector('#sheet-tab-menu [data-tab-sub="color"]');
  const openMenu = (name) => {
    const t = h.tab(name);
    t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  };
  openMenu("Sheet2");
  assert.equal(sub().getAttribute("aria-disabled"), "true", "a protected sheet");
  assert.equal(await h.host.__EASYOFFICE_SHEET_PROTECT__ && true, true);
  openMenu("Sheet1");
  assert.equal(sub().getAttribute("aria-disabled"), null);
  h.host.__EASYOFFICE_SHEET_PROTECT__.setWorkbook({ structure: true, windows: false });
  openMenu("Sheet1");
  assert.equal(sub().getAttribute("aria-disabled"), "true", "a protected structure");
  h.host.__EASYOFFICE_SHEET_PROTECT__.setWorkbook(null);
});

test("the keyboard reaches the 탭 색 palette: Right opens it, the arrows move in it, Left and Escape go back to the item (PD-229)", async () => {
  const h = await open();
  await h.openBook([{ name: "Sheet1", cells: { A1: "1" } }, { name: "Sheet2", cells: { A1: "2" } }]);
  const { document } = h;
  const t = h.tab("Sheet1");
  t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  const sub = document.querySelector('#sheet-tab-menu [data-tab-sub="color"]');
  const panel = document.getElementById("sheet-tab-color-panel");
  sub.focus();
  const press = (key) => h.menu().dispatchEvent({ type: "keydown", key, target: document.activeElement });
  press("ArrowRight");
  assert.equal(sub.classList.contains("open"), true);
  assert.equal(panel.contains(document.activeElement), true);
  const first = document.activeElement;
  press("ArrowRight");
  assert.notEqual(document.activeElement, first);
  press("End");
  assert.equal(document.activeElement.textContent, "다른 색…");
  press("ArrowLeft");
  assert.equal(document.activeElement, sub);
  assert.equal(sub.classList.contains("open"), false);
  assert.equal(h.menu().hidden, false, "Left only leaves the palette");
  press("ArrowRight");
  press("Escape");
  assert.equal(document.activeElement, sub);
  assert.equal(h.menu().hidden, false, "Escape in the palette goes back first");
});

test("the text on a tab colour is white on a dark colour and black on a light one, by the reference's brightness rule, not the cell rule (PD-229)", async () => {
  const h = await open();
  const want = { "3366cc": "#ffffff", "1f3864": "#ffffff", c00000: "#ffffff", "00b050": "#ffffff", ffc000: "#000000", e2e2f8: "#000000", "808080": "#000000", "7f7f7f": "#ffffff" };
  await h.openBook([{ name: "Sheet1", cells: { A1: "1" } }, ...Object.keys(want).map((rgb, i) => ({ name: "S" + (i + 2), cells: { A1: "x" }, tabColor: rgb }))]);
  for (const [i, [rgb, text]] of Object.entries(want).entries()) assert.equal(h.tab("S" + (i + 2)).style.getPropertyValue("--tab-text"), text, rgb);
});

test("copying a sheet rewrites structured references on the copy to the copied table while leaving the source intact (PD-237)", async () => {
  const h = await open();
  const table = {
    name: "표1",
    range: "A1:B3",
    header: true,
    totals: false,
    columns: ["단가", "합계"],
    calculatedColumns: [null, "=표1[@단가]*2"],
    rowStripes: true,
    columnStripes: false,
    firstColumn: false,
    lastColumn: false,
  };
  await h.openBook([
    {
      name: "Sheet1",
      cells: { A1: "단가", B1: "합계", A2: "10", B2: "=표1[@단가]*2", A3: "20", B3: "=표1[@단가]*2", D1: "=SUM(표1[단가])+COUNTA(표1)" },
      tables: [table],
    },
    { name: "Sheet2", cells: { A1: "=SUM(Sheet1!A2:A3)+SUM(표1[단가])" } },
  ]);
  h.host.__EASYOFFICE_SHEET_NAMES__.replaceAll([
    { name: "LocalTotal", scope: "Sheet1", refersTo: "=SUM(표1[단가])" },
    { name: "GlobalTotal", refersTo: "=SUM(표1[단가])" },
  ]);
  await h.copyAfter("Sheet1");
  const book = await h.book();
  assert.equal(book["시트 1 (2)"].tables[0].name, "표1_2");
  assert.equal(book["시트 1 (2)"].cells.D1, "=SUM(표1_2[단가])+COUNTA(표1_2)");
  assert.equal(book["시트 1 (2)"].cells.B2, "=표1_2[@단가]*2");
  assert.deepEqual(book["시트 1 (2)"].tables[0].calculatedColumns, [null, "=표1_2[@단가]*2"]);
  // Source sheet, other sheet, and workbook-scoped name still point at 표1.
  assert.equal(book.Sheet1.cells.D1, "=SUM(표1[단가])+COUNTA(표1)");
  assert.equal(book.Sheet2.cells.A1, "=SUM(Sheet1!A2:A3)+SUM(표1[단가])");
  const defs = h.host.__EASYOFFICE_SHEET_NAMES__.getAll();
  assert.equal(defs.find((d) => d.scope === "시트 1 (2)")?.refersTo, "=SUM(표1_2[단가])");
  assert.equal(defs.find((d) => !d.scope && d.name === "GlobalTotal")?.refersTo, "=SUM(표1[단가])");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2"]);
});

// ---- grouped sheet tabs: Shift/Ctrl click, menu actions, safe mutations, file/close reset (PD-346) ----------------

test("Shift+click and Ctrl/Cmd+click manage sheet groups, never allow 0 selected, and plain click outside ungroups (PD-346)", async () => {
  const h = await open();
  await h.openBook([
    { name: "Sheet1", cells: { A1: "1" } },
    { name: "Sheet2", cells: { A1: "2" } },
    { name: "Sheet3", cells: { A1: "3" } },
    { name: "Sheet4", cells: { A1: "4" } },
  ]);
  const clickTab = async (name, mods = {}) => {
    const t = h.tab(name);
    t.focus?.();
    if (mods.shiftKey || mods.ctrlKey || mods.metaKey || mods.altKey) {
      const base = { button: 0, bubbles: true, cancelable: true, ...mods };
      t.dispatchEvent({ type: "mousedown", target: t, ...base });
      t.dispatchEvent({ type: "mouseup", target: t, ...base });
      t.dispatchEvent({ type: "click", target: t, ...base });
    } else {
      h.userClick(t);
    }
    await flushAsyncTurns(30);
  };
  const selected = () => h.tabs().filter((b) => b.getAttribute("aria-selected") === "true").map((b) => b.dataset.sheetTab);
  const groupedAttr = () => h.tabs().filter((b) => b.dataset.tabGrouped === "true").map((b) => b.dataset.sheetTab);

  // Shift+click from Sheet1 to Sheet3 selects [Sheet1, Sheet2, Sheet3] with Sheet3 active.
  await clickTab("Sheet3", { shiftKey: true });
  assert.equal(h.active(), "Sheet3");
  assert.deepEqual(selected(), ["Sheet1", "Sheet2", "Sheet3"]);
  assert.deepEqual(groupedAttr(), ["Sheet1", "Sheet2"]);

  // Shift+click back onto Sheet2 shrinks toward anchor Sheet1 -> [Sheet1, Sheet2].
  await clickTab("Sheet2", { shiftKey: true });
  assert.equal(h.active(), "Sheet2");
  assert.deepEqual(selected(), ["Sheet1", "Sheet2"]);
  assert.deepEqual(groupedAttr(), ["Sheet1"]);

  // Plain click on Sheet1 (inside the group) switches active to Sheet1 without clearing group.
  await clickTab("Sheet1");
  assert.equal(h.active(), "Sheet1");
  assert.deepEqual(selected(), ["Sheet1", "Sheet2"]);
  assert.deepEqual(groupedAttr(), ["Sheet2"]);

  // Plain click on Sheet4 (outside the group) clears group cleanly.
  await clickTab("Sheet4");
  assert.equal(h.active(), "Sheet4");
  assert.deepEqual(selected(), ["Sheet4"]);
  assert.deepEqual(groupedAttr(), []);

  // Ctrl+click on sole selected Sheet4 cannot reduce selection to 0.
  await clickTab("Sheet4", { ctrlKey: true });
  assert.equal(h.active(), "Sheet4");
  assert.deepEqual(selected(), ["Sheet4"]);

  // Cmd+click adds non-adjacent Sheet2 while keeping Sheet4 active, then Ctrl+click toggles Sheet4 off and moves active to nearest grouped Sheet2.
  await clickTab("Sheet2", { metaKey: true });
  assert.equal(h.active(), "Sheet4");
  assert.deepEqual(selected(), ["Sheet2", "Sheet4"]);
  assert.deepEqual(groupedAttr(), ["Sheet2"]);
  await clickTab("Sheet4", { ctrlKey: true });
  assert.equal(h.active(), "Sheet2");
  assert.deepEqual(selected(), ["Sheet2"]);
  assert.deepEqual(groupedAttr(), []);

  // Non-contiguous [Sheet1, Sheet3, Sheet4] with active Sheet4: Ctrl+click Sheet4 moves active to nearest left (Sheet3), not Sheet1.
  await clickTab("Sheet1");
  await clickTab("Sheet3", { ctrlKey: true });
  await clickTab("Sheet4", { ctrlKey: true });
  await clickTab("Sheet4"); // make Sheet4 active inside group [Sheet1, Sheet3, Sheet4]
  assert.equal(h.active(), "Sheet4");
  await clickTab("Sheet4", { ctrlKey: true });
  assert.equal(h.active(), "Sheet3", "deselecting rightmost active tab activates nearest left grouped tab");
  assert.deepEqual(selected(), ["Sheet1", "Sheet3"]);
});

test("tab menu 모든 시트 선택 and 시트 그룹 해제, grouped 색/이동/복사/숨기기/삭제 and all-visible refusal, undo and reset (PD-346)", async () => {
  const h = await open();
  await h.openBook([
    { name: "HiddenS", cells: { A1: "h" }, hidden: true },
    { name: "S1", cells: { A1: "10" } },
    { name: "S2", cells: { A1: "20" } },
    { name: "S3", cells: { A1: "=S1!A1+S2!A1" } },
  ]);
  const selected = () => h.tabs().filter((b) => b.getAttribute("aria-selected") === "true").map((b) => b.dataset.sheetTab);
  const groupedAttr = () => h.tabs().filter((b) => b.dataset.tabGrouped === "true").map((b) => b.dataset.sheetTab);
  const openMenu = (name) => {
    const t = h.tab(name);
    t.dispatchEvent({ type: "contextmenu", target: t, clientX: 40, clientY: 700 });
  };
  const menuState = (act) => h.menu().querySelector(`[data-tab-act="${act}"]`).getAttribute("aria-disabled") === "true";

  // Select all visible sheets via tab menu: S1, S2, S3 (skips HiddenS).
  await h.tabMenu("S1", "select-all");
  assert.deepEqual(selected(), ["S1", "S2", "S3"]);
  assert.deepEqual(groupedAttr(), ["S2", "S3"]);
  assert.match(h.status(), /모든 시트 선택/);

  // With all visible sheets selected, 삭제/숨기기/이름 바꾸기/모든 시트 선택 are disabled; 시트 그룹 해제 is enabled.
  openMenu("S2");
  assert.equal(menuState("delete"), true, "cannot delete all visible sheets");
  assert.equal(menuState("hide"), true, "cannot hide all visible sheets");
  assert.equal(menuState("rename"), true, "cannot rename a multi-sheet group");
  assert.equal(menuState("select-all"), true, "all shown sheets already selected");
  assert.equal(menuState("ungroup"), false, "ungroup is available");
  // Attempt via sheet menu action refuses hiding/deleting all visible sheets even with hidden sheet present.
  h.userClick(h.menu().querySelector('[data-tab-act="hide"]'));
  await flushAsyncTurns(20);
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);
  await h.tabMenu("S2", "ungroup");
  assert.deepEqual(selected(), ["S1"]);
  assert.deepEqual(groupedAttr(), []);
  assert.match(h.status(), /시트 그룹 해제/);

  // Refusing delete & hide when invoked directly while all visible sheets are selected.
  await h.tabMenu("S1", "select-all");
  await h.document.getElementById("btn-add-sheet-tab").blur?.();
  const deleteItem = h.document.querySelector('[data-sheet-act="tab-delete"]');
  if (deleteItem) {
    h.userClick(deleteItem);
    await flushAsyncTurns(30);
    assert.deepEqual(h.names(), ["S1", "S2", "S3"], "all visible sheets stay after refused delete");
  }

  // Group subset [S1, S2] via Shift+click S2.
  const shiftS2 = h.tab("S2");
  h.userClick(h.tab("S1"));
  await flushAsyncTurns(20);
  shiftS2.dispatchEvent({ type: "mousedown", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2.dispatchEvent({ type: "mouseup", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2.dispatchEvent({ type: "click", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  await flushAsyncTurns(20);
  assert.deepEqual(selected(), ["S1", "S2"]);

  // Apply tab color red to [S1, S2] in one undo step.
  openMenu("S1");
  const red = [...h.document.querySelectorAll("#sheet-tab-color-panel .sb-hl-swatch")].find((s) => s.title === "#ff0000");
  h.userClick(red);
  await flushAsyncTurns(30);
  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  assert.equal(layout.tabColorOf("S1"), "ff0000");
  assert.equal(layout.tabColorOf("S2"), "ff0000");
  assert.equal(layout.tabColorOf("S3"), null);
  await h.history("studio-undo");
  assert.equal(layout.tabColorOf("S1"), null);
  assert.equal(layout.tabColorOf("S2"), null);

  // Move group [S1, S2] right past S3, then undo.
  await h.moveBy("S2", 1);
  assert.deepEqual(h.names(), ["S3", "S1", "S2"]);
  assert.deepEqual(selected(), ["S1", "S2"], "group survives moving");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);

  // Hide group [S1, S2] together -> S3 becomes active, HiddenS stays hidden; undo restores both visible.
  await h.tabMenu("S1", "hide");
  assert.deepEqual(h.names(), ["S3"]);
  assert.equal(h.active(), "S3");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);

  // Group [S1, S2] again and delete together -> confirms multi-sheet message, S3 survives with #REF! rewrites; undo restores both.
  const shiftS2Del = h.tab("S2");
  h.userClick(h.tab("S1"));
  await flushAsyncTurns(20);
  shiftS2Del.dispatchEvent({ type: "mousedown", target: shiftS2Del, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2Del.dispatchEvent({ type: "mouseup", target: shiftS2Del, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2Del.dispatchEvent({ type: "click", target: shiftS2Del, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  await flushAsyncTurns(20);
  await h.tabMenu("S2", "delete");
  assert.equal(h.document.getElementById("sheet-tab-delete-dialog").open, true);
  assert.equal(h.document.getElementById("sheet-tab-delete-message").textContent, "'S1, S2' 시트를 삭제하시겠습니까?");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["S3"]);
  assert.equal(h.active(), "S3");
  assert.deepEqual(groupedAttr(), []);
  const afterDel = await h.book();
  assert.equal(afterDel.S3.cells.A1, "=#REF!+#REF!");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);

  // Group [S1, S2] and duplicate together in one undo step, then undo.
  h.userClick(h.tab("S1"));
  await flushAsyncTurns(20);
  const shiftS2Copy = h.tab("S2");
  shiftS2Copy.dispatchEvent({ type: "mousedown", target: shiftS2Copy, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2Copy.dispatchEvent({ type: "mouseup", target: shiftS2Copy, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2Copy.dispatchEvent({ type: "click", target: shiftS2Copy, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  await flushAsyncTurns(20);
  await h.copyAfter("S2");
  assert.deepEqual(h.names(), ["S1", "S2", "S1 (2)", "S2 (2)", "S3"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);

  // Opening a different workbook or closing/discarding resets previous group selection cleanly.
  assert.equal(h.active(), "S2");
  await h.tabMenu("S1", "select-all");
  assert.deepEqual(selected(), ["S1", "S2", "S3"]);
  assert.deepEqual(groupedAttr(), ["S1", "S3"]);
  await h.openBook([{ name: "N1", cells: { A1: "x" } }, { name: "N2", cells: { A1: "y" } }]);
  assert.deepEqual(h.names(), ["N1", "N2"]);
  assert.deepEqual(groupedAttr(), [], "opening another file resets sheet group state");
  assert.deepEqual(selected(), ["N1"]);
  await h.tabMenu("N1", "select-all");
  assert.equal(h.host.__EASYOFFICE_SHEET_TAB_STRIP__.isGrouped(), true);
  h.host.confirm = () => true;
  h.userClick(h.document.querySelector("[data-window-close]"));
  await flushAsyncTurns(30);
  assert.equal(h.host.__EASYOFFICE_SHEET_TAB_STRIP__.isGrouped(), false, "closing window clears sheet group state");
});

test("grouped Ctrl+drag copy, tab menu focus restore, rename guard/preserve, and delete rollback/redo (PD-346)", async () => {
  const h = await open();
  await h.openBook([
    { name: "HiddenS", cells: { A1: "h" }, hidden: true },
    { name: "S1", cells: { A1: "1" }, tabColor: "3366cc" },
    { name: "S2", cells: { A1: "2" }, tabColor: "cc3333" },
    {
      name: "S3",
      cells: { A1: "=S1!A1+S2!A1" },
      rules: { cf: [{ t: "expr", r: "A1", formula: "=S1!A1+S2!A1>0", style: { bold: true } }], dv: [] },
    },
  ]);
  const { document } = h;
  const selected = () => h.tabs().filter((b) => b.getAttribute("aria-selected") === "true").map((b) => b.dataset.sheetTab);

  // 1. Tab menu "모든 시트 선택" restores focus to grid cell so Ctrl+Shift+PageUp works immediately.
  await h.tabMenu("S1", "select-all");
  assert.deepEqual(selected(), ["S1", "S2", "S3"]);
  assert.equal(document.activeElement?.tagName, "TD", "focus returns to active cell after select-all");
  // Also calling select-all again when already all selected is a no-op (disabled in menu).
  const saItem = await h.tabMenu("S1", "select-all");
  assert.equal(saItem.getAttribute("aria-disabled"), "true");

  // Press Ctrl+Shift+PageUp on the focused grid cell: active is S1, wait -> switch to S3 inside group first, then shrink!
  h.userClick(h.tab("S3"));
  await flushAsyncTurns(20);
  h.userClick(document.querySelector('#pane-sheet td[data-cell="A1"]'));
  document.activeElement.dispatchEvent({ type: "keydown", key: "PageUp", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true });
  await flushAsyncTurns(30);
  assert.equal(h.active(), "S2");
  // Now active is S2 (anchor was S1); right-click S2 -> "시트 그룹 해제" -> focus returns to grid cell.
  await h.tabMenu("S2", "ungroup");
  assert.deepEqual(selected(), ["S2"]);
  assert.equal(document.activeElement?.tagName, "TD", "focus returns to active cell after ungroup");

  // 2. Group [S1, S2] and verify UI tab-rename refuses with feedback, while tab menu "탭 색" restores focus.
  h.userClick(h.tab("S1"));
  await flushAsyncTurns(20);
  const shiftS2 = h.tab("S2");
  shiftS2.dispatchEvent({ type: "mousedown", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2.dispatchEvent({ type: "mouseup", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2.dispatchEvent({ type: "click", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  await flushAsyncTurns(20);
  assert.deepEqual(selected(), ["S1", "S2"]);
  userClickMenuAct(h, "tab-rename");
  await flushAsyncTurns(20);
  assert.equal(document.querySelector("#sheet-tab-bar .sheet-tab-edit"), null);
  assert.match(h.status(), /여러 시트를 선택한 상태/);

  // 3. Ctrl+drag on a grouped tab copies all grouped sheets together in one undo step.
  const place = () => {
    h.tabs().forEach((b, i) => {
      b.getBoundingClientRect = () => ({ left: 10 + i * 80, right: 90 + i * 80, top: 700, bottom: 726, width: 80, height: 26 });
    });
  };
  place();
  const t1 = h.tab("S1");
  t1.dispatchEvent({ type: "mousedown", target: t1, clientX: 40, button: 0 });
  document.dispatchEvent({ type: "mousemove", target: document.body, clientX: 500, ctrlKey: true });
  assert.equal(h.tabs().at(-1).classList.contains("drop-end"), true);
  document.dispatchEvent({ type: "mouseup", target: document.body, clientX: 500, ctrlKey: true });
  await flushAsyncTurns(40);
  assert.deepEqual(h.names(), ["S1", "S2", "S3", "S1 (2)", "S2 (2)"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);

  // 4. Multi-sheet delete with CF rules + Undo -> Redo -> Undo, and failure rollback preserves definedNames.
  h.host.__EASYOFFICE_SHEET_NAMES__.replaceAll([{ name: "N_S1", refersTo: "S1!$A$1" }], true);
  h.userClick(h.tab("S1"));
  await flushAsyncTurns(20);
  shiftS2.dispatchEvent({ type: "mousedown", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2.dispatchEvent({ type: "mouseup", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  shiftS2.dispatchEvent({ type: "click", target: shiftS2, button: 0, bubbles: true, cancelable: true, shiftKey: true });
  await flushAsyncTurns(20);
  // Simulate engine failure on rewriteRefs -> refuses deletion and preserves sheets & definedNames.
  h.engine.state.refuse = "수식 오류";
  await h.tabMenu("S1", "delete");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["S1", "S2", "S3"], "refused multi-sheet delete keeps all sheets");
  assert.equal(h.host.__EASYOFFICE_SHEET_NAMES__.getAll()[0]?.refersTo, "S1!$A$1", "definedNames restored on refusal");
  h.engine.state.refuse = "";

  // Now allow deletion -> S3 survives with CF rule rewritten -> Undo -> Redo -> Undo.
  await h.tabMenu("S1", "delete");
  userClickOk(h, "sheet-tab-delete-dialog");
  await flushAsyncTurns(30);
  assert.deepEqual(h.names(), ["S3"]);
  assert.equal(h.host.__EASYOFFICE_SHEET_RULES__.get("S3").cf[0].formula, "=#REF!+#REF!>0");
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);
  assert.equal(h.host.__EASYOFFICE_SHEET_RULES__.get("S3").cf[0].formula, "=S1!A1+S2!A1>0");
  await h.history("studio-redo");
  assert.deepEqual(h.names(), ["S3"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["S1", "S2", "S3"]);

  // 5. Direct createSheetTabs check: can(hidden).copy === false, and rename preserves active group via renameInGroup.
  let restored = null;
  const localStrip = h.host.__EASYOFFICE_SHEET_TAB_STRIP__;
  const store = { S1: {}, S2: {}, S3: {} };
  let curActive = "S1";
  const fakeHistory = {
    begin: () => ({}),
    current: () => ({ scope: "sheet", activeSheetName: curActive, activeSheetCellRef: "A1", sheetColumnWidths: {}, sheetRules: {}, sheetLayout: {}, sheetOrder: ["S1", "S2", "S3"], sheetRowCounts: {}, definedNames: [] }),
    commit: () => {},
  };
  const tabsApi = h.host.__EASYOFFICE_CREATE_SHEET_TABS__({
    document,
    sheetDataStore: store,
    sheetStoreHelpers: {
      sheetMapHasAnyFormula: () => false,
      rewriteSheetRefs: async () => ({ ok: true, answer: { formulas: [], rules: {} } }),
    },
    getActiveSheetName: () => curActive,
    commitIfEditing: () => {},
    focusAnchor: () => {},
    snapshotDomSheetCells: () => store[curActive],
    recalculateActiveSheetFormulas: async () => {},
    refreshChrome: () => {},
    enqueueWorkspaceHistoryOp: (fn) => Promise.resolve().then(fn),
    drainInFlightSheetWork: async () => {},
    sheetHistory: fakeHistory,
    restoreWorkspaceSnapshot: async (next) => {
      restored = next;
      curActive = next.activeSheetName;
      localStrip.render({ document, keys: Object.keys(next.sheets), active: curActive });
    },
    viewLive: { capture: () => {}, restore: () => {} },
    ui: { focusTab: () => {} },
  });
  localStrip.clearGroup("S1");
  localStrip.rangeGroup(["S1", "S2", "S3"], "S1", "S2");
  assert.equal(tabsApi.can("HiddenS").copy, false, "hidden sheet cannot be copied");
  const renamedOk = await tabsApi.rename("S2", "Two");
  assert.equal(renamedOk, true);
  assert.ok(restored);
  assert.deepEqual(localStrip.getGroup(["S1", "Two", "S3"], "S1"), ["S1", "Two"], "renameInGroup preserves group before render reconciles");
});

// ---- moving the end sheet of a 3D span (PD-373) ----------------------------------------------------------------------

// Sheet1..Sheet5 and Sum, whose A1 sums Sheet2:Sheet4, A2 Sheet2:Sheet3 and B1 reads Sheet2 alone.
async function openSpanBook() {
  const h = await open();
  await h.openBook([
    ...[1, 2, 3, 4, 5].map((n) => ({ name: "Sheet" + n, cells: { A1: String(n) } })),
    { name: "Sum", cells: { A1: "=SUM(Sheet2:Sheet4!A1)", A2: "=SUM(Sheet2:Sheet3!A1)", B1: "=Sheet2!A1" } },
  ]);
  const spans = async () => {
    const { cells } = (await h.book()).Sum;
    return [cells.A1, cells.A2, cells.B1];
  };
  const moves = () => h.engine.requests.filter((r) => r.sessionAction === "sheetRefs" && r.op === "move");
  return { h, spans, moves };
}

const ORIGINAL_SPANS = ["=SUM(Sheet2:Sheet4!A1)", "=SUM(Sheet2:Sheet3!A1)", "=Sheet2!A1"];

test("dragging an end sheet of a 3D span past its other end takes the neighbor inside the span, in one undo step (PD-373)", async () => {
  const { h, spans, moves } = await openSpanBook();
  h.tabs().forEach((t, i) => {
    t.getBoundingClientRect = () => ({ left: 10 + i * 80, top: 0, width: 80, height: 24 });
  });
  // Sheet2 goes after Sheet4.
  const second = h.tab("Sheet2");
  second.dispatchEvent({ type: "mousedown", target: second, clientX: 130, button: 0 });
  h.document.dispatchEvent({ type: "mousemove", target: h.document.body, clientX: 300 });
  h.document.dispatchEvent({ type: "mouseup", target: h.document.body, clientX: 300 });
  await flushAsyncTurns(40);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet3", "Sheet4", "Sheet2", "Sheet5", "Sum"]);
  assert.deepEqual(moves().map((r) => [r.sheets, r.order]), [[["Sheet2"], ["Sheet1", "Sheet3", "Sheet4", "Sheet2", "Sheet5", "Sum"]]]);
  assert.deepEqual(await spans(), ["=SUM(Sheet3:Sheet4!A1)", "=SUM(Sheet3!A1)", "=Sheet2!A1"]);
  await h.history("studio-undo");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3", "Sheet4", "Sheet5", "Sum"]);
  assert.deepEqual(await spans(), ORIGINAL_SPANS);
  await h.history("studio-redo");
  assert.deepEqual(await spans(), ["=SUM(Sheet3:Sheet4!A1)", "=SUM(Sheet3!A1)", "=Sheet2!A1"]);
});

test("the menu, the sheet menu key and the 이동/복사 list rewrite the span the same way (PD-373)", async () => {
  // Sheet3 before Sheet2 leaves Sheet2:Sheet3 as Sheet2.
  let { h, spans } = await openSpanBook();
  await h.moveBy("Sheet3", -1);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet3", "Sheet2", "Sheet4", "Sheet5", "Sum"]);
  assert.deepEqual(await spans(), ["=SUM(Sheet2:Sheet4!A1)", "=SUM(Sheet2!A1)", "=Sheet2!A1"]);
  // The sheet menu's command on the active sheet: Sheet2 after Sheet3 (a move that keeps Sheet2:Sheet4 in order).
  ({ h, spans } = await openSpanBook());
  h.userClick(h.tab("Sheet2"));
  await flushAsyncTurns(20);
  await menuPlace(h, "Sheet4");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet3", "Sheet2", "Sheet4", "Sheet5", "Sum"]);
  assert.deepEqual(await spans(), ["=SUM(Sheet2:Sheet4!A1)", "=SUM(Sheet3!A1)", "=Sheet2!A1"]);
  // 이동/복사: Sheet4 before Sheet2.
  ({ h, spans } = await openSpanBook());
  await h.movePlace("Sheet4", "Sheet2");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet4", "Sheet2", "Sheet3", "Sheet5", "Sum"]);
  assert.deepEqual(await spans(), ["=SUM(Sheet2:Sheet3!A1)", "=SUM(Sheet2:Sheet3!A1)", "=Sheet2!A1"]);
});

test("a group moved together sends every moved sheet and keeps a span whose ends both moved (PD-373)", async () => {
  const { h, spans, moves } = await openSpanBook();
  h.userClick(h.tab("Sheet2"));
  await flushAsyncTurns(20);
  const third = h.tab("Sheet3");
  const base = { button: 0, bubbles: true, cancelable: true, shiftKey: true };
  third.dispatchEvent({ type: "mousedown", target: third, ...base });
  third.dispatchEvent({ type: "mouseup", target: third, ...base });
  third.dispatchEvent({ type: "click", target: third, ...base });
  await flushAsyncTurns(20);
  await menuPlace(h, "Sheet5");
  assert.deepEqual(h.names(), ["Sheet1", "Sheet4", "Sheet2", "Sheet3", "Sheet5", "Sum"]);
  assert.deepEqual(moves().map((r) => r.sheets), [["Sheet2", "Sheet3"]]);
  // Sheet2:Sheet4 lost Sheet3 (it moved too) and so holds Sheet4 only; Sheet2:Sheet3 moved as a whole.
  assert.deepEqual(await spans(), ["=SUM(Sheet4!A1)", "=SUM(Sheet2:Sheet3!A1)", "=Sheet2!A1"]);
  await h.history("studio-undo");
  assert.deepEqual(await spans(), ORIGINAL_SPANS);
});

test("a move the engine refuses changes neither the order nor the formulas (PD-373)", async () => {
  const { h, spans } = await openSpanBook();
  h.engine.state.refuse = "engine refused";
  await h.moveBy("Sheet3", -1);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet2", "Sheet3", "Sheet4", "Sheet5", "Sum"]);
  assert.deepEqual(await spans(), ORIGINAL_SPANS);
  h.engine.state.refuse = "";
  await h.moveBy("Sheet3", -1);
  assert.deepEqual(h.names(), ["Sheet1", "Sheet3", "Sheet2", "Sheet4", "Sheet5", "Sum"]);
});
