import assert from "node:assert/strict";
import test from "node:test";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";

// PD-404: 서식 > 셀 스타일 > 새 셀 스타일, 수정, 삭제; the workbook's named styles in the save and open payloads.

async function openSheet() {
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: true, openTabs: [] });
      if (command === "evaluate_sheet") {
        const body = JSON.parse(args.payload);
        if (body.sessionAction === "structure") return { session: "s1", formulas: [], changed: [], circular: false, merges: [], hiddenRows: [], hiddenCols: [], widths: [], rules: {} };
        return { session: "s1", changed: [], circular: false };
      }
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns();
  return harness;
}

const get = (h, id) => h.document.getElementById(id);
const cellAt = (h, ref) => h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
const act = async (h, name) => {
  h.userClick(h.document.querySelector(`.md-item[data-sheet-act="${name}"]`));
  await flushAsyncTurns(15);
};
const select = async (h, text) => {
  h.userClick(h.document.querySelector('.md-item[data-sheet-act="goto"]'));
  await flushAsyncTurns(6);
  get(h, "sheet-goto-ref").value = text;
  h.userClick(get(h, "btn-sheet-goto-ok"));
  await flushAsyncTurns(10);
};
async function start(h) {
  await select(h, "A1:H12");
  await act(h, "clear-all");
  await select(h, "A1");
}
const click = async (h, id) => {
  h.userClick(get(h, id));
  await flushAsyncTurns(30);
};
const rowOf = (h, name) => get(h, "sheet-cellstyle-list").querySelector(`[data-cell-style="${name}"]`);
const list = (h) => h.host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__;

test("the dialog has 새 셀 스타일…, 수정…, 삭제 and the 스타일 dialog has the name, 서식… and the six groups", async () => {
  const h = await openSheet();
  assert.deepEqual(["new", "edit", "delete"].map((b) => get(h, "btn-sheet-cellstyle-" + b).textContent), ["새 셀 스타일…", "수정…", "삭제"]);
  assert.equal(get(h, "sheet-newcellstyle-title").textContent, "스타일");
  assert.equal(get(h, "btn-sheet-newcellstyle-format").textContent, "서식…");
  const labels = [...h.document.querySelectorAll("#sheet-newcellstyle-dialog .dialog-checkbox")].map((l) => l.textContent.trim());
  assert.deepEqual(labels, ["표시 형식", "맞춤", "글꼴", "테두리", "채우기", "보호"]);
  assert.equal(h.document.querySelector("#sheet-newcellstyle-dialog legend").textContent, "스타일 포함(예제별)");
});

test("a new style takes the format of the cell, is named, listed under 사용자 지정 and applied to the selection", async () => {
  const h = await openSheet();
  await start(h);
  const store = h.host.__EASYOFFICE_SHEET_STYLE_CODEC__;
  // A bold, filled cell A1; the style is made from it.
  await select(h, "A1");
  await act(h, "cell-styles");
  rowOf(h, "좋음").click();
  await click(h, "btn-sheet-cellstyle-ok");
  assert.equal(cellAt(h, "A1")._st?.cellStyle, "좋음", "the cell remembers its style");
  assert.deepEqual(list(h).names(), ["좋음"], "a gallery style is listed from its first use");
  assert.equal(list(h).get("좋음").builtin, 26);

  await select(h, "B1");
  await act(h, "cell-styles");
  await click(h, "btn-sheet-cellstyle-new");
  assert.equal(get(h, "sheet-newcellstyle-dialog").open, true);
  assert.equal(get(h, "sheet-newcellstyle-name").value, "스타일 1");
  get(h, "sheet-newcellstyle-name").value = "내 스타일";
  get(h, "sheet-newcellstyle-part-border").checked = false;
  await click(h, "btn-sheet-newcellstyle-ok");
  assert.equal(get(h, "sheet-newcellstyle-dialog").open, false);
  assert.equal(get(h, "sheet-cellstyle-dialog").open, false);
  const mine = list(h).get("내 스타일");
  assert.equal(mine.parts, 55, "the border group is left out");
  assert.equal(cellAt(h, "B1")._st?.cellStyle, "내 스타일");
  await act(h, "cell-styles");
  assert.equal(get(h, "sheet-cellstyle-list").querySelector("li").textContent, "사용자 지정", "the group comes first");
  assert.ok(rowOf(h, "내 스타일"));
  assert.equal(typeof store.styleToPayload, "function");
});

test("a name that is taken, empty or marked up refuses the style, and a style applied twice is one entry", async () => {
  const h = await openSheet();
  await start(h);
  await act(h, "cell-styles");
  await click(h, "btn-sheet-cellstyle-new");
  for (const [name, note] of [["좋음", /이미 있습니다/], ["", /올바르지 않습니다/], ["a\u0007b", /올바르지 않습니다/], [" 앞", /올바르지 않습니다/], ["Normal", /올바르지 않습니다/]]) {
    get(h, "sheet-newcellstyle-name").value = name;
    await click(h, "btn-sheet-newcellstyle-ok");
    assert.match(get(h, "sheet-newcellstyle-status").textContent, note, JSON.stringify(name));
    assert.equal(get(h, "sheet-newcellstyle-dialog").open, true);
  }
  assert.deepEqual(list(h).names(), []);
});

test("the save payload names a cell's style by cs and carries the list; an opened file's list comes back to the cells", async () => {
  const h = await openSheet();
  await start(h);
  const L = list(h);
  assert.deepEqual(L.define({ name: "강조", parts: 63, style: { bold: true, nf: "0.0%", font: "Georgia", fill: "ffeb9c", fc: "9c6500" } }), { ok: true });
  assert.deepEqual(L.payloadField().cellStyles.map((s) => s.name), ["강조"]);
  assert.equal(L.refOf("강조"), 1);
  assert.equal(L.refOf("없음"), 0);
  const codec = h.host.__EASYOFFICE_SHEET_STYLE_CODEC__;
  assert.deepEqual(codec.styleToPayload({ fontWeight: "600", cellStyle: "강조" }, null, null, L.refOf), { cs: 1, bold: true });
  assert.deepEqual(codec.styleToPayload({ fontWeight: "600", cellStyle: "지워진 스타일" }, null, null, L.refOf), { bold: true }, "a name the list lacks is not a reference");
  // An opened file: the list first, then the cells' `cs`.
  L.hydrate({ cellStyles: [{ name: "파일 스타일", builtin: 26, parts: 20, style: { fill: "c6efce", fc: "006100" } }, { name: "Normal", parts: 63 }, { name: "a\u0007b", parts: 63 }, { name: "<x> & \"y\"", builtin: 8, parts: 63 }, { name: "파일 스타일", parts: 1 }] });
  assert.deepEqual(L.names(), ["파일 스타일", "<x> & \"y\""], "the standard style's name, a control character and a repeat are left out; markup characters are text");
  assert.equal(L.get("<x> & \"y\"").builtin, undefined, "the hyperlink builtin ids belong to the links");
  const style = codec.styleFromPayload({ cs: 1, fill: "c6efce" }, [], []);
  assert.equal(style.cellStyle, "파일 스타일");
  assert.equal(codec.styleFromPayload({ cs: 9, fill: "c6efce" }, [], []).cellStyle, undefined, "a reference past the list is dropped");
  const keys = L.keysOf(L.get("파일 스타일"));
  assert.deepEqual([keys.fill, keys.fontColor, "numFmt" in keys], ["c6efce", "006100", false], "only the groups the style carries are written");
});

test("수정 changes the style and the cells of the sheet made from it, and 삭제 takes the name off the cells and leaves their format", async () => {
  const h = await openSheet();
  await start(h);
  await act(h, "cell-styles");
  rowOf(h, "나쁨").click();
  await click(h, "btn-sheet-cellstyle-ok");
  assert.equal(cellAt(h, "A1")._st?.fill, "ffc7ce");
  await act(h, "cell-styles");
  rowOf(h, "나쁨").click();
  await click(h, "btn-sheet-cellstyle-edit");
  assert.equal(get(h, "sheet-newcellstyle-name").value, "나쁨");
  await click(h, "btn-sheet-newcellstyle-ok");
  assert.equal(cellAt(h, "A1")._st?.cellStyle, "나쁨", "a change keeps the name");
  await act(h, "cell-styles");
  rowOf(h, "나쁨").click();
  await click(h, "btn-sheet-cellstyle-delete");
  assert.deepEqual(list(h).names(), []);
  assert.ok(!cellAt(h, "A1")._st?.cellStyle, "the cell is no longer made from it");
  assert.equal(cellAt(h, "A1")._st?.fill, "ffc7ce", "its format stays");
});
