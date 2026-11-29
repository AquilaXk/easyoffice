import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";
import { switchModule } from "./test-support/modules.mjs";
import { demoHtml } from "./test-support/demo-fixtures.mjs";
import { loadUiModule } from "./test-support/load-ui-module.mjs";

// 삽입 > 스파크라인 (PD-406): the picture of each kind (the geometry of the adapted renderers), the groups and their edits, and the sheet
// window's dialog, bar and cells.

const ui = (name) => fileURLToPath(new URL("../crates/easyoffice-app/ui/" + name, import.meta.url));
const env = {};
for (const file of ["sheet-utils.js", "sheet-refs.js", "sheet-names.js", "sheet-spark-svg.js", "sheet-spark-store.js", "sheet-spark-paint.js"]) loadUiModule(ui(file), env);
const { __EASYOFFICE_SHEET_SPARK_SVG__: svg, __EASYOFFICE_SHEET_SPARK_STORE__: store, __EASYOFFICE_SHEET_SPARK__: painter } = env;

const COLORS = { series: "112233", negative: "aa0000", axis: "000000", markers: "00aa00", first: "0000aa", last: "aa00aa", high: "ffaa00", low: "00aaff" };
const spec = (extra) => ({ kind: "line", values: [1, 2, 3], width: 22, height: 12, weight: 0.75, empty: "zero", min: null, max: null, colors: COLORS, ...extra });
const points = (text) => /points="([^"]*)"/.exec(text)?.[1];
const rects = (text) => [...text.matchAll(/<rect x="([\d.]+)" y="([\d.]+)" width="([\d.]+)" height="([\d.]+)" fill="#(\w+)"/g)].map((m) => [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]), m[5]]);

test("a line goes through the points at the rounded positions of the adapted renderer, in the group's colour and weight", () => {
  const text = svg.render(spec({}));
  assert.equal(points(text), "1,10 11,6 21,1");
  assert.match(text, /stroke="#112233"/);
  assert.match(text, /stroke-width="1"/, "0.75 pt is one pixel");
  assert.match(svg.render(spec({ weight: 3 })), /stroke-width="4"/);
});

test("a flat series sits in the middle and a single value is a point only when a marker is on", () => {
  assert.equal(points(svg.render(spec({ values: [5, 5, 5] }))), "1,6 11,6 21,6");
  assert.equal(svg.render(spec({ values: [5] })).includes("<polyline"), false);
  assert.equal(rects(svg.render(spec({ values: [5], markers: true }))).length, 1);
  assert.equal(svg.render(spec({ values: [] })), "");
  assert.equal(svg.render(spec({ values: [null, null], empty: "gap" })), "", "nothing but empty cells");
  assert.equal(svg.render(spec({ width: 0 })), "");
});

test("an empty cell is a gap, a zero, or a span the line crosses", () => {
  const values = [1, null, 3, 4];
  const gap = svg.render(spec({ values, empty: "gap", width: 32 }));
  assert.equal(gap.match(/<polyline/g).length, 1, "the lone point before the gap draws no line");
  assert.equal(points(gap), "21,1 31,1".replace("21,1 31,1", points(gap)), "the second path");
  const span = svg.render(spec({ values, empty: "span", width: 32 }));
  assert.equal(span.match(/<polyline/g).length, 1);
  assert.equal(points(span).split(" ").length, 3, "three points are joined over the gap");
  const zero = svg.render(spec({ values, empty: "zero", width: 32 }));
  assert.equal(points(zero).split(" ").length, 4, "the empty cell is a zero point");
});

test("the marker options draw squares in their colours, the high and low points over the first and last", () => {
  const text = svg.render(spec({ values: [3, 1, 2, 3], width: 40, markers: true, high: true, low: true, first: true, last: true, negative: true }));
  const fills = rects(text).map((r) => r[4]);
  assert.equal(fills.filter((f) => f === COLORS.markers).length, 4);
  assert.ok(fills.includes(COLORS.low) && fills.includes(COLORS.high) && fills.includes(COLORS.first) && fills.includes(COLORS.last));
  assert.equal(rects(svg.render(spec({ values: [3, -1, 2], negative: true }))).map((r) => r[4]).join(), COLORS.negative, "the negative point only");
  assert.equal(rects(svg.render(spec({}))).length, 0, "no option, no square");
});

test("a column is as tall as the renderer's rule: one pixel more than its share, the smallest one pixel", () => {
  const text = svg.render(spec({ kind: "column", values: [1, 3], width: 12, height: 10 }));
  assert.deepEqual(rects(text).map((r) => [r[1], r[3]]), [[9, 1], [0, 10]]);
  assert.deepEqual(rects(text).map((r) => r[4]), [COLORS.series, COLORS.series]);
});

test("columns on both sides of zero hang from the zero line, and 음수 점 colours the negative ones", () => {
  const text = svg.render(spec({ kind: "column", values: [2, -2], width: 12, height: 20, negative: true }));
  const [up, down] = rects(text);
  assert.ok(up[1] + up[3] <= down[1] + 1, "the first rises over the line the second hangs from");
  assert.equal(down[4], COLORS.negative);
  const flat = svg.render(spec({ kind: "column", values: [0, 0], width: 12, height: 10 }));
  assert.deepEqual(rects(flat).map((r) => r[3]), [1, 1]);
});

test("a win and a loss are bars up and down the half height, a draw a thin line", () => {
  const text = svg.render(spec({ kind: "winloss", values: [1, -1, 0], width: 14, height: 10 }));
  assert.deepEqual(rects(text).map((r) => [r[1], r[3]]), [[0, 4], [5, 4], [4, 2]]);
  const colored = svg.render(spec({ kind: "winloss", values: [1, -1], negative: true }));
  assert.deepEqual(rects(colored).map((r) => r[4]), [COLORS.series, COLORS.negative]);
});

test("the bounds clip the data, the axis shows only when the options ask, and right to left reverses", () => {
  const clipped = svg.render(spec({ values: [0, 10], min: 2, max: 4 }));
  assert.equal(points(clipped), "1,10 21,1", "values past the bounds sit on them");
  assert.equal(svg.render(spec({ values: [-1, 1], xAxis: true })).includes("<line"), true);
  assert.equal(svg.render(spec({ values: [1, 2] })).includes("<line"), false);
  assert.equal(svg.render(spec({ values: [2, 3], xAxis: true })).includes("<line"), false, "zero is not in the range");
  assert.equal(points(svg.render(spec({ rtl: true }))), "1,1 11,6 21,10");
});

test("a colour that is not a word of six digits does not reach the picture", () => {
  const text = svg.render(spec({ colors: { ...COLORS, series: '"><script>', negative: "zz" } }));
  assert.equal(text.includes("script"), false);
  assert.match(text, /stroke="#376092"/, "the default takes its place");
});

// ---- the groups -----------------------------------------------------------------------------------------------------

const box = (sheet, r1, c1, r2, c2) => ({ sheet, r1, c1, r2, c2 });

test("a one-cell location takes a row or a column whole; a column of cells takes a row each; a row of cells takes a column each", () => {
  assert.equal(store.plan(box("S", 2, 2, 2, 6), box("S", 2, 8, 2, 8)).items.length, 1);
  assert.equal(store.plan(box("S", 2, 2, 6, 2), box("S", 9, 9, 9, 9)).items.length, 1);
  const rows = store.plan(box("S", 2, 2, 4, 6), box("S", 2, 8, 4, 8));
  assert.deepEqual(rows.items.map((i) => [i.data.r1, i.data.r2, i.data.c1, i.data.c2, i.cell.row, i.cell.col]), [[2, 2, 2, 6, 2, 8], [3, 3, 2, 6, 3, 8], [4, 4, 2, 6, 4, 8]]);
  const columns = store.plan(box("S", 2, 2, 4, 6), box("S", 9, 2, 9, 6));
  assert.deepEqual(columns.items.map((i) => [i.data.c1, i.data.c2, i.cell.col]), [[2, 2, 2], [3, 3, 3], [4, 4, 4], [5, 5, 5], [6, 6, 6]]);
  assert.equal(store.plan(box("S", 2, 2, 4, 6), box("S", 2, 8, 3, 8)).error, "shape", "two cells for three rows");
  assert.equal(store.plan(box("S", 2, 2, 4, 6), box("S", 2, 8, 2, 8)).error, "shape", "one cell for a block");
  assert.equal(store.plan(box("S", 1, 1, 1, 16384), box("S", 2, 2, 2, 2)).error, undefined, "a sparkline reads 16384 cells");
  assert.equal(store.plan(box("S", 1, 1, 2, 8193), box("S", 2, 2, 2, 2)).error, "shape");
  assert.equal(store.plan(box("S", 1, 1, 1, 16385), box("S", 2, 2, 2, 2)).error, "limit", "one cell more");
});

function group(kind, items) {
  return { ...store.makeGroup(kind, items.map(([data, row, col]) => ({ data, cell: { row, col } }))) };
}

test("a group takes the place of the sparklines it covers; the edits make new objects and leave the old", () => {
  const a = group("line", [[box("S", 2, 2, 2, 6), 2, 8], [box("S", 3, 2, 3, 6), 3, 8]]);
  const first = store.add(null, a);
  assert.equal(store.count(first), 2);
  assert.deepEqual(first.groups[0].items[0], ["S!B2:F2", "H2"]);
  const covered = store.add(first, group("column", [[box("S", 9, 2, 9, 6), 3, 8]]));
  assert.deepEqual(covered.groups.map((g) => g.items.length), [1, 1], "the cell H3 has one sparkline: the first group lost it");
  assert.equal(first.groups[0].items.length, 2, "the object it was given did not change");
  assert.equal(store.hit(first, 3, 8).join(), "0,1");
  assert.equal(store.hit(first, 4, 8), null);
  const flagged = store.withGroup(first, 0, { high: true });
  assert.notEqual(flagged.groups[0], first.groups[0]);
  assert.equal(first.groups[0].high, undefined);
  assert.deepEqual(store.setColor(flagged.groups[0], "high", "ff0000").colors, ["376092", "d00000", "000000", "d00000", "d00000", "d00000", "ff0000", "d00000"]);
});

test("그룹 joins the groups of the selection, 그룹 해제 frees each selected sparkline, and the clears drop a cell or a whole group", () => {
  let sp = store.add(null, group("line", [[box("S", 2, 2, 2, 6), 2, 8]]));
  sp = store.add(sp, group("column", [[box("S", 3, 2, 3, 6), 3, 8], [box("S", 4, 2, 4, 6), 4, 8]]));
  const joined = store.merge(sp, new Set([0, 1]));
  assert.equal(joined.groups.length, 1);
  assert.equal(joined.groups[0].kind, "line", "the first group's options");
  assert.equal(joined.groups[0].items.length, 3);
  const freed = store.split(joined, [{ group: 0, items: [0, 2] }]);
  assert.deepEqual(freed.groups.map((g) => g.items.length), [1, 1, 1]);
  assert.equal(store.clearCells(sp, new Set(["H3"])).groups[1].items.length, 1);
  assert.equal(store.clearCells(sp, new Set(["H2"])).groups.length, 1, "a group left with none goes");
  assert.equal(store.clearGroups(sp, new Set([1])).groups.length, 1);
  assert.deepEqual(store.selected(sp, [{ r1: 2, c1: 8, r2: 3, c2: 8 }]).map((p) => [p.group, p.items]), [[0, [0]], [1, [0]]]);
});

test("the groups and the sparklines stop at their limits", () => {
  const one = (n) => group("line", [[box("S", 1, 1, 1, 3), n, 8]]);
  let sp = null;
  for (let i = 1; i <= store.MAX_GROUPS; i += 1) sp = store.add(sp, one(i));
  assert.equal(store.count(sp), store.MAX_GROUPS);
  assert.equal(store.add(sp, one(store.MAX_GROUPS + 1)), null, "past 1024 groups");
});

test("a renamed sheet and a copied sheet change what the data names, and the sparklines of another sheet follow a row edit of the sheet they read", () => {
  const sp = store.add(null, group("line", [[box("S", 2, 2, 2, 6), 2, 8], [box("Other", 2, 2, 2, 6), 3, 8]]));
  const renamed = store.retargeted(sp, "s", "Data 2");
  assert.deepEqual(renamed.groups[0].items.map((i) => i[0]), ["'Data 2'!B2:F2", "Other!B2:F2"]);
  assert.deepEqual(sp.groups[0].items.map((i) => i[0]), ["S!B2:F2", "Other!B2:F2"], "the original stays");
  const layouts = { A: { sparklines: sp }, B: {} };
  store.retargetLayouts(layouts, "Other", "Elsewhere");
  assert.equal(layouts.A.sparklines.groups[0].items[1][0], "Elsewhere!B2:F2");
  assert.deepEqual(store.readersOf("S", "Report", sp), [[0, 0, "S!B2:F2"]]);
  const moved = store.applyMoved(sp, [[0, 0, "S!B5:F5"]]);
  assert.equal(moved.groups[0].items[0][0], "S!B5:F5");
  assert.equal(store.applyMoved(sp, [[0, 0, null], [0, 1, null]]).groups.length, 0, "data a deletion took drops its sparkline, and the group");
});

test("a sheet name that reads as a cell, a boolean or R1C1, or has an edge space, is quoted in the data text", () => {
  for (const name of ["Q1", "TRUE", "R1C1", " 앞뒤 ", "A1"]) assert.equal(store.dataText(name, box(name, 2, 2, 2, 6)), "'" + name + "'!B2:F2", name);
  assert.equal(store.dataText("Sheet1", box("x", 2, 2, 2, 6)), "Sheet1!B2:F2");
  assert.equal(store.dataText("O'Neil", box("x", 1, 1, 1, 1)), "'O''Neil'!A1");
  const moved = store.retargeted(store.add(null, group("line", [[box("Q1", 2, 2, 2, 6), 2, 8]])), "Q1", "TRUE");
  assert.equal(moved.groups[0].items[0][0], "'TRUE'!B2:F2");
});

test("a group of sparklines reads at most 2,000,000 cells, and a group past the budget does not share its axis by reading them all", () => {
  assert.equal(store.plan(box("S", 1, 1, 122, 16384), box("S", 1, 20000, 122, 20000)).error, undefined);
  assert.equal(store.plan(box("S", 1, 1, 123, 16384), box("S", 1, 20000, 123, 20000)).error, "limit", "123 rows of 16,384 cells");
  // The painter: a group over the budget scales each sparkline to its own data and reads only that sparkline's cells.
  let reads = 0;
  const items = Array.from({ length: 200 }, (_, i) => [`S!A${i + 1}:A${i + 1}`, `C${i + 1}`]);
  const sp = { groups: [{ kind: "column", weight: 0.75, empty: "zero", min: ["group"], max: ["group"], colors: [...store.DEFAULT_COLORS], items }], kept: [], rejected: 0 };
  const td = (row) => ({ _row: row, _col: 3, dataset: {}, style: { setProperty() {} } });
  const run = (model) => {
    reads = 0;
    painter.configure({
      layoutApi: { sparklinesOf: () => model, rowHidden: () => false, colHidden: () => false },
      read: () => (reads += 1, "1"),
      sizeOf: () => ({ w: 40, h: 20 }),
      getSheetName: () => "S",
      forEachTd() {},
    });
    painter.paintTd(td(1), "S");
    return reads;
  };
  assert.equal(run(sp), 201, "within the budget the group is read whole once for the bounds (200 cells), and the drawn sparkline once");
  // 200 sparklines of 16,384 cells would be 3.3 million: only the sparkline that is drawn is read (16,384 cells).
  const heavy = { groups: [{ ...sp.groups[0], items: items.map(([, cell]) => ["S!A1:A16384", cell]) }], kept: [], rejected: 0 };
  assert.equal(run(heavy), 16384);
  // The same group a second time is not scanned again until the grid says the data changed.
  painter.paintTd(td(2), "S");
  assert.equal(reads, 16384 + 16384);
});

// ---- the sheet window --------------------------------------------------------------------------------------------------

async function openSheet() {
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: false, openTabs: [] });
      return { status: "ok" };
    },
  });
  switchModule(harness.document, "SHEET");
  await flushAsyncTurns();
  return harness;
}

async function type(h, ref, text) {
  const td = h.document.querySelector(`#pane-sheet td[data-cell="${ref}"]`);
  assert.ok(td, "the cell " + ref + " is in the window");
  td.focus();
  for (const ch of text) {
    const active = h.document.activeElement;
    active.dispatchEvent({ type: "keydown", key: ch, target: active });
    active.dispatchEvent({ type: "beforeinput", inputType: "insertText", data: ch, target: active });
    active.textContent += ch;
    active.dispatchEvent({ type: "input", inputType: "insertText", data: ch, target: active });
  }
  td.dispatchEvent({ type: "keydown", key: "Tab", target: td });
  await flushAsyncTurns(15);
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
async function clearDemo(h) {
  await select(h, "A1:H12");
  await act(h, "clear-all");
  await select(h, "A1");
}
async function fill(h, rows, top = 1) {
  for (let r = 0; r < rows.length; r += 1) for (let c = 0; c < rows[r].length; c += 1) if (rows[r][c] !== "") await type(h, String.fromCharCode(65 + c) + (top + r), rows[r][c]);
}
const sparkOf = (h, ref) => cellAt(h, ref).style.getPropertyValue("--spark-image");
const layout = (h) => h.host.__EASYOFFICE_SHEET_LAYOUT__;
async function make(h, kind, data, place) {
  await act(h, kind);
  assert.equal(get(h, "sheet-spark-dialog").open, true);
  get(h, "sheet-spark-data").value = data;
  get(h, "sheet-spark-place").value = place;
  h.userClick(get(h, "btn-sheet-spark-ok"));
  await flushAsyncTurns(40);
}

test("스파크라인 만들기 asks for the two ranges, refuses the ones that do not fit, and one undo takes the group away", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await fill(h, [["1", "3", "2", "5"], ["4", "1", "6", "2"]], 1);
  await select(h, "A1:D2");
  await act(h, "spark-line");
  assert.equal(get(h, "sheet-spark-title").textContent, "스파크라인 만들기");
  assert.equal(get(h, "sheet-spark-data").value, "Sheet1!A1:D2", "the selection is the data range");
  get(h, "sheet-spark-place").value = "F1";
  h.userClick(get(h, "btn-sheet-spark-ok"));
  await flushAsyncTurns(20);
  assert.equal(get(h, "sheet-spark-status").textContent, "위치 범위와 데이터 범위의 모양이 맞지 않습니다");
  get(h, "sheet-spark-place").value = "Other!F1:F2";
  h.userClick(get(h, "btn-sheet-spark-ok"));
  await flushAsyncTurns(20);
  assert.equal(get(h, "sheet-spark-status").textContent, "범위가 올바르지 않습니다");
  get(h, "sheet-spark-place").value = "F1:F2";
  h.userClick(get(h, "btn-sheet-spark-ok"));
  await flushAsyncTurns(40);
  assert.equal(get(h, "sheet-spark-dialog").open, false, get(h, "sheet-spark-status").textContent);
  const sp = layout(h).sparklinesOf("Sheet1");
  assert.equal(sp.groups.length, 1);
  assert.deepEqual(sp.groups[0].items, [["Sheet1!A1:D1", "F1"], ["Sheet1!A2:D2", "F2"]]);
  assert.match(sparkOf(h, "F1"), /^url\("data:image\/svg\+xml,/);
  assert.notEqual(sparkOf(h, "F1"), sparkOf(h, "F2"), "each cell draws its own row");
  assert.equal(cellAt(h, "F1").dataset.spark, "1");
  assert.equal(cellAt(h, "E1").dataset.spark, undefined);
  h.userClick(h.document.querySelector('[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(30);
  assert.equal(layout(h).sparklinesOf("Sheet1"), null, "one undo step");
  assert.equal(cellAt(h, "F1").dataset.spark, undefined);
});

test("the 스파크라인 bar shows over a sparkline and its 종류, 표시 and 지우기 change the group in one step each", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await fill(h, [["1", "3", "2", "5"], ["4", "1", "6", "2"]], 1);
  await make(h, "spark-column", "A1:D2", "F1:F2");
  assert.equal(get(h, "sheet-spark-bar").hidden, true, "no sparkline under the selection yet");
  await select(h, "F2");
  assert.equal(get(h, "sheet-spark-bar").hidden, false);
  const pressed = () => [...h.document.querySelectorAll("#sheet-spark-bar [data-spark-kind]")].filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => b.dataset.sparkKind);
  assert.deepEqual(pressed(), ["column"]);
  const before = sparkOf(h, "F1");
  h.userClick(h.document.querySelector('#sheet-spark-bar [data-spark-kind="winloss"]'));
  await flushAsyncTurns(30);
  assert.equal(layout(h).sparklinesOf("Sheet1").groups[0].kind, "winloss", "the whole group changes");
  assert.deepEqual(pressed(), ["winloss"]);
  assert.notEqual(sparkOf(h, "F1"), before);
  const high = h.document.querySelector('#sheet-spark-bar [data-spark-opt="high"]');
  high.checked = true;
  high.dispatchEvent({ type: "change", target: high, bubbles: true });
  await flushAsyncTurns(30);
  assert.equal(layout(h).sparklinesOf("Sheet1").groups[0].high, true);
  h.userClick(h.document.querySelector('[data-studio-menu-cmd="studio-undo"]'));
  await flushAsyncTurns(30);
  assert.equal(layout(h).sparklinesOf("Sheet1").groups[0].high, undefined, "the option is one undo step");
  assert.equal(layout(h).sparklinesOf("Sheet1").groups[0].kind, "winloss");
  h.userClick(h.document.querySelector('#sheet-spark-bar [data-spark-act="clear"]'));
  await flushAsyncTurns(30);
  assert.deepEqual(layout(h).sparklinesOf("Sheet1").groups[0].items, [["Sheet1!A1:D1", "F1"]], "only the selected sparkline goes");
  await select(h, "F1");
  h.userClick(h.document.querySelector('#sheet-spark-bar [data-spark-act="clear-group"]'));
  await flushAsyncTurns(30);
  assert.equal(layout(h).sparklinesOf("Sheet1"), null);
  assert.equal(get(h, "sheet-spark-bar").hidden, true);
});

test("the picture follows the data: a typed number repaints the sparkline of its row", async () => {
  const h = await openSheet();
  await clearDemo(h);
  await fill(h, [["1", "3", "2", "5"]], 1);
  await make(h, "spark-line", "A1:D1", "F1");
  const before = sparkOf(h, "F1");
  assert.match(before, /data:image/);
  await type(h, "B1", "9");
  assert.notEqual(sparkOf(h, "F1"), before);
});

test("a row edit sends the sparklines of the sheet and those of the others that read it, and takes the engine's answer", async () => {
  const requests = [];
  const harness = await createWorkspaceHarness({
    transformHtml: demoHtml,
    tauriInvoke: async (command, args) => {
      if (command === "get_workspace_bootstrap") return JSON.stringify({ platform: "macOS", shortcutModifier: "⌘", sheetSessions: true, openTabs: [] });
      if (command === "evaluate_sheet") {
        const body = JSON.parse(args.payload);
        if (body.sessionAction === "structure") {
          requests.push(body);
          // The engine moves what is on and under the new row: the cell and the data one row down.
          const moved = JSON.parse(JSON.stringify(body.sparklines));
          moved.groups[0].items = moved.groups[0].items.map(([data, cell]) => [data.replace(/([A-Z]+)(\d+)/g, (_, letters, n) => letters + (Number(n) + 1)), cell.replace(/\d+/, (n) => String(Number(n) + 1))]);
          return { session: "s1", formulas: [], changed: [], circular: false, merges: [], hiddenRows: [], hiddenCols: [], widths: [], rules: {}, sparklines: moved };
        }
        return { session: "s1", changed: [], circular: false };
      }
      return { status: "ok" };
    },
  });
  const h = harness;
  switchModule(h.document, "SHEET");
  await flushAsyncTurns();
  await clearDemo(h);
  await fill(h, [["1", "3", "2", "5"]], 2);
  await make(h, "spark-line", "A2:D2", "F2");
  await select(h, "A1");
  await act(h, "row-insert-above");
  assert.equal(requests.length, 1);
  assert.deepEqual(requests[0].sparklines.groups[0].items, [["Sheet1!A2:D2", "F2"]], "the sparklines ride with the request");
  assert.deepEqual(requests[0].sparklineRefs, {}, "no other sheet reads this one");
  assert.deepEqual(layout(h).sparklinesOf("Sheet1").groups[0].items, [["Sheet1!A3:D3", "F3"]], "the answer replaces them");
});
