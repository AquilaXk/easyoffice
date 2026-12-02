import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

test("PD-428 status bar aggregation right-click toggles metrics and persists selection", async () => {
  const store = new Map();
  const localStorage = {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
    removeItem: (k) => store.delete(k),
  };
  const { document, host } = await createWorkspaceHarness({ search: "?module=SHEET&win=w-pd428-agg", localStorage });
  await flushAsyncTurns(10);
  const aggCfg = host.__EASYOFFICE_SHEET_AGG_CONFIG__;
  assert.ok(aggCfg, "agg config exposed");
  const full = aggCfg.formatAggregate({ nums: [10, 20, 30], filled: 3 });
  assert.match(full, /평균: 20/);
  assert.match(full, /합계: 60/);
  const onlySum = aggCfg.formatAggregate({ nums: [10, 20, 30], filled: 3 }, new Set(["sum"]));
  assert.equal(onlySum, "합계: 60");

  const aggEl = document.getElementById("status-sheet-agg");
  const menu = document.getElementById("sheet-agg-menu");
  assert.ok(aggEl && menu);
  aggEl.dispatchEvent({ type: "contextmenu", clientX: 40, clientY: 500, preventDefault() {} });
  assert.equal(menu.hidden, false, "agg menu opens on right click");
  const avgItem = menu.querySelector('.md-item[data-agg-metric="avg"]');
  assert.equal(avgItem.getAttribute("aria-checked"), "true");
  avgItem.click();
  assert.equal(avgItem.getAttribute("aria-checked"), "false");
  assert.equal(aggCfg.readAggMetrics().has("avg"), false, "persisted to localStorage");
  assert.equal(aggCfg.readAggMetrics().has("sum"), true);
});

test("PD-428 Go To Special supports objects, rowDiff, colDiff, precedents, dependents, condFmt, validation", async () => {
  const { host } = await createWorkspaceHarness({ search: "?module=SHEET&win=w-pd428-special" });
  await flushAsyncTurns(8);
  const special = host.__EASYOFFICE_SHEET_SPECIAL_CELLS__;
  const grid = {
    A1: { value: "10" }, B1: { value: "10" }, C1: { value: "99" },
    A2: { value: "10" }, B2: { value: "20" }, C2: { value: "10" },
    D1: { value: "30", formula: "=A1+B2" },
    E1: { value: "40", formula: "=D1+10" },
  };
  const colName = (c) => String.fromCharCode(64 + c);
  const refOf = (r, c) => colName(c) + r;
  const view = {
    sheetName: "Sheet1",
    maxRows: 100,
    maxCols: 26,
    usedRows: 5,
    usedCols: 5,
    entryAt: (r, c) => grid[refOf(r, c)],
    objectCount: () => 2,
    ruleBoxes: (kind) => (kind === "condFmt" ? [{ r1: 1, c1: 1, r2: 2, c2: 1 }] : [{ r1: 2, c1: 2, r2: 2, c2: 3 }]),
    allLevels: false,
    forEachEntry(visit) {
      for (const [ref, entry] of Object.entries(grid)) {
        const col = ref.charCodeAt(0) - 64;
        const row = Number(ref.slice(1));
        visit(row, col, entry);
      }
    },
    isFilled: (r, c) => Boolean(grid[refOf(r, c)]),
    hasNote: () => false,
    rowHidden: () => false,
    colHidden: () => false,
    arrayAt: () => null,
    inferTag: () => "n",
  };

  assert.equal(special.findSpecial(view, { kind: "objects" }).objects, 2);

  const rowDiff = special.findSpecial(view, { kind: "rowDiff", scope: [{ r1: 1, c1: 1, r2: 1, c2: 3 }], active: { row: 1, col: 1 } });
  assert.deepEqual(rowDiff.ranges, [{ r1: 1, c1: 3, r2: 1, c2: 3 }], "C1 differs from A1");

  const colDiff = special.findSpecial(view, { kind: "colDiff", scope: [{ r1: 1, c1: 2, r2: 2, c2: 2 }], active: { row: 1, col: 2 } });
  assert.deepEqual(colDiff.ranges, [{ r1: 2, c1: 2, r2: 2, c2: 2 }], "B2 differs from B1");

  const directPrec = special.findSpecial(view, { kind: "precedents", active: { row: 1, col: 5 } });
  assert.deepEqual(directPrec.ranges, [{ r1: 1, c1: 4, r2: 1, c2: 4 }], "E1 directly precedes D1");

  const allPrec = special.findSpecial({ ...view, allLevels: true }, { kind: "precedents", active: { row: 1, col: 5 } });
  assert.equal(allPrec.ranges.length, 3, "all-level precedents of E1 finds D1, A1, B2");

  const directDep = special.findSpecial(view, { kind: "dependents", active: { row: 1, col: 1 } });
  assert.deepEqual(directDep.ranges, [{ r1: 1, c1: 4, r2: 1, c2: 4 }], "D1 depends directly on A1");

  const allDep = special.findSpecial({ ...view, allLevels: true }, { kind: "dependents", active: { row: 1, col: 1 } });
  assert.deepEqual(allDep.ranges, [{ r1: 1, c1: 4, r2: 1, c2: 5 }], "all-level dependents of A1 finds D1:E1");

  const cf = special.findSpecial(view, { kind: "condFmt" });
  assert.deepEqual(cf.ranges, [{ r1: 1, c1: 1, r2: 2, c2: 1 }]);

  const dv = special.findSpecial(view, { kind: "validation" });
  assert.deepEqual(dv.ranges, [{ r1: 2, c1: 2, r2: 2, c2: 3 }]);
});

test("PD-428 color sort, icon-set filter, subtotal page breaks, and page break preview work", async () => {
  const { document, host } = await createWorkspaceHarness({ search: "?module=SHEET&win=w-pd428-ext" });
  await flushAsyncTurns(10);

  // 1. sortByColor stable partition
  const sortCore = host.__EASYOFFICE_SHEET_SORT_CORE__;
  const map = {
    A2: { value: "a", style: { fill: "cccccc" } },
    A3: { value: "b", style: { fill: "ff0000" } },
    A4: { value: "c", style: { fill: "cccccc" } },
    A5: { value: "d", style: { fill: "ff0000" } },
  };
  const sorted = sortCore.sortByColor(map, { r1: 2, r2: 5, c1: 1, c2: 1 }, 1, "fill", "#FF0000", (r, c) => String.fromCharCode(64 + c) + r);
  assert.deepEqual(sorted.order, [1, 3, 0, 2], "matching red rows move to top stably");
  assert.equal(sorted.moved, 4);

  // 2. filterByIconSet hidden runs
  const filterCore = host.__EASYOFFICE_SHEET_FILTER_CORE__;
  const icons = { 2: { set: 0, index: 2 }, 3: { set: 0, index: 0 }, 4: { set: 0, index: 0 }, 5: { set: 0, index: 2 } };
  const hidden = filterCore.filterByIconSet({ r1: 1, r2: 5, c1: 1, c2: 1 }, 1, (r) => icons[r] || null, { set: 0, index: 2 });
  assert.deepEqual(hidden, [[3, 4]], "non-matching rows 3..4 hidden as contiguous run");

  // 3. subtotal pageBreaks between groups
  const subtotal = host.__EASYOFFICE_SHEET_SUBTOTAL__;
  const rows = [
    [{ value: "부서" }, { value: "금액" }],
    [{ value: "개발" }, { value: "10" }],
    [{ value: "개발" }, { value: "20" }],
    [{ value: "영업" }, { value: "30" }],
    [{ value: "총무" }, { value: "40" }],
  ];
  const planned = subtotal.plan(rows, {
    firstRow: 1,
    firstCol: 1,
    groupCol: 0,
    calcCols: [1],
    fn: subtotal.functionOf("sum"),
    below: true,
    replace: true,
    pageBreaks: true,
    colName: (c) => String.fromCharCode(64 + c),
  });
  assert.deepEqual(planned.pageBreaks, [5, 7], "group 2 starts at row 5, group 3 starts at row 7");

  // 4. Page Break Preview view toggle
  const item = document.querySelector('.md-item[data-sheet-act="view-page-break-preview"]');
  assert.ok(item, "page break preview menu item exists");
  item.click();
  await flushAsyncTurns(4);
  assert.equal(document.getElementById("pane-sheet").dataset.pageBreakPreview, "on");
  assert.equal(item.getAttribute("aria-checked"), "true");
  item.click();
  await flushAsyncTurns(4);
  assert.equal(document.getElementById("pane-sheet").dataset.pageBreakPreview, "");
});

test("PD-428 consolidate link-to-source checkbox, sparkline axis-opts dialog, and cell style cross-sheet merge", async () => {
  const { document, host } = await createWorkspaceHarness({ search: "?module=SHEET&win=w-pd428-ui" });
  await flushAsyncTurns(10);
  assert.ok(document.getElementById("sheet-consolidate-link"), "consolidate link checkbox exists");
  assert.ok(document.getElementById("sheet-subtotal-page-breaks"), "subtotal page breaks checkbox exists");
  assert.ok(document.getElementById("sheet-spark-opts-dialog"), "sparkline axis/display options dialog exists");
  assert.ok(document.querySelector('#sheet-spark-bar [data-spark-act="edit-single"]'), "single sparkline edit button exists");
  assert.ok(document.querySelector('#sheet-spark-bar [data-spark-act="axis-opts"]'), "sparkline axis options button exists");

  // Cell style mergeEntries & undo registry
  const list = host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__;
  const added = list.mergeEntries([
    { name: "병합스타일A", parts: 16, style: { fill: "d9ead3" } },
    { name: "병합스타일B", parts: 4, style: { bold: true } },
  ]);
  assert.equal(added, 2);
  assert.ok(list.get("병합스타일A"));
  assert.equal(list.mergeEntries([{ name: "병합스타일A", parts: 16, style: { fill: "ffffff" } }], { overwrite: false }), 0);
  assert.equal(list.get("병합스타일A").style.fill, "d9ead3");
});
