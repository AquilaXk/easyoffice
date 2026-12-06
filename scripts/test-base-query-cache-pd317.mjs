import assert from "node:assert/strict";
import test from "node:test";
import { loadUiModule } from "./test-support/load-ui-module.mjs";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const UI = "../crates/easyoffice-app/ui/";
const MODULES = ["sheet-nav.js", "base-model.js", "base-query-cache.js", "base-virtual.js", "base-grid-window.js", "base-cell-nav.js", "base-clipboard.js", "base-cell-select.js", "base-studio.js"];

function normalizeQuery(q) {
  return {
    totalCount: q.totalCount,
    filteredCount: q.filteredCount,
    numericSums: q.numericSums,
    rows: q.rows.map((r) => ({ id: r.record.id, origIdx: r.origIdx, values: r.values, displays: r.displays })),
    groups: q.groups.map((g) => ({
      key: g.key, label: g.label, count: g.count, collapsed: g.collapsed, numericSums: g.numericSums,
      ids: g.records.map((r) => r.record.id),
    })),
  };
}

async function openBase() {
  const { document, host } = await createWorkspaceHarness();
  for (const name of MODULES) loadUiModule(new URL(UI + name, import.meta.url), host);
  const root = document.createElement("section");
  root.id = "pane-base";
  root.className = "editor-pane base-pane";
  document.querySelector(".canvas-stage").appendChild(root);
  root.hidden = false;
  const studio = host.__EASYOFFICE_CREATE_BASE_STUDIO__({
    document, rootEl: root, invokeIpc: () => null, deliverExport: () => ({ ok: true }),
    setFeedback: () => {}, recordUndo: () => {}, captureUndo: () => JSON.stringify(studio.getState()), commitUndo: () => {}, noteActivity: () => {},
  });
  studio.bind();
  return { M: host.__EASYOFFICE_BASE_MODEL__, C: host.__EASYOFFICE_CREATE_BASE_QUERY_CACHE__, studio, root };
}

test("PD-317 incremental query matches stateless queryTableView across edits, paste, sort, filter, group, relations, and floats", async () => {
  const { root, M, studio } = await openBase();
  const fields = [
    { id: "f1", name: "이름", type: "text" },
    { id: "f2", name: "수량", type: "number" },
    { id: "f3", name: "상태", type: "select", options: ["대기", "진행", "완료"] },
    { id: "f4", name: "고객", type: "relation", relationTableId: "tc" },
    { id: "f5", name: "합계", type: "formula", formula: "ROUND({수량} / 3, 4)" },
    { id: "f6", name: "확인", type: "checkbox" },
    { id: "f7", name: "날짜", type: "date" },
  ];
  const records = [
    { id: "r0", values: { f1: "항목 0", f2: 10, f3: "진행", f4: ["c0"], f6: true, f7: "2026-11-01" } },
    { id: "r1", values: { f1: "항목 1", f2: 0.1, f3: "대기", f4: ["c1"], f6: false, f7: "2026-11-02" } },
    { id: "r2", values: { f1: "항목 2", f2: 0.2, f3: "대기", f4: ["c0"], f6: true, f7: "2026-11-03" } },
    { id: "r3", values: { f1: "항목 3", f2: 10, f3: "완료", f4: [], f6: false, f7: "" } },
    { id: "r4", values: { f1: "항목 4", f2: null, f3: "", f4: ["c1"], f6: false, f7: "2026-11-05" } },
  ];
  const tc = { id: "tc", name: "고객", fields: [{ id: "c1", name: "이름", type: "text" }], records: [{ id: "c0", values: { c1: "김" } }, { id: "c1", values: { c1: "이" } }] };
  studio.setState({ version: 1, activeTableId: "t1", tables: [{ id: "t1", name: "표", fields, records }, tc] });

  const check = (label, tblId = "t1") => {
    const snap = studio.getState();
    snap.activeTableId = tblId;
    const expected = normalizeQuery(M.queryTableView(snap, tblId));
    const actual = normalizeQuery(studio.liveQuery());
    assert.deepEqual(actual, expected, label);
    assert.deepEqual(Object.keys(studio.liveQuery()), Object.keys(M.queryTableView(snap, tblId)), label + " keys");
  };

  check("initial");
  studio.updateCell("r1", "f1", "수정 1"); check("default non-numeric edit");
  studio.updateCell("r0", "f2", 25); check("default numeric edit with float sum in col");
  studio.addRecord({ f1: "추가 A", f2: 30, f3: "완료", f6: true }); check("default addRecord");
  studio.deleteRecord("r2"); check("default delete middle row");

  studio.setSorts([{ fieldId: "f2", dir: "asc" }, { fieldId: "f1", dir: "desc" }]); check("multi-sort set");
  studio.updateCell("r0", "f2", 10); check("sort key edit ties with origIdx");
  studio.updateCell("r1", "f2", 0); check("div/non-int formula update");

  studio.setFilters([{ fieldId: "f2", op: "gte", value: "0.1" }, { fieldId: "f6", op: "eq", value: "true" }], "or"); check("OR filter set");
  studio.updateCell("r4", "f2", 15); check("filter miss -> hit");
  studio.updateCell("r4", "f2", null); check("filter hit -> miss");
  studio.updateCells([{ recordId: "r0", fieldId: "f1", value: "배치" }, { recordId: "r3", fieldId: "f2", value: 12 }]); check("batch updateCells");

  studio.setGroupBy("f3"); check("group by select");
  studio.updateCell("r0", "f3", "완료"); check("group bucket move");
  studio.updateCell("r0", "f2", 40); check("in-bucket sum update");
  studio.setGroupBy("f6"); check("group by checkbox");
  studio.deleteRecord("r0"); check("delete inside grouped view");
  studio.setFieldWidth("f1", 220); studio.setRowHeight(32); check("width/rowHeight keep query exact");

  // Edit target relation table `고객` and switch back to `표` to verify external dependency invalidation.
  const st2 = studio.getState(); st2.activeTableId = "tc"; studio.setState(st2);
  check("customer table", "tc");
  studio.updateCell("c1", "c1", "박");
  root.querySelector('[data-table-id="t1"]').click();
  check("relation target rename propagated to 표");

  // Schema mutations invalidate cache cleanly.
  studio.addField({ name: "메모", type: "text" }); check("addField");
  studio.updateField("f5", { name: "몫", type: "formula", formula: "{수량} * 3" }); check("updateField formula");
  studio.deleteField("f7"); check("deleteField");
});

test("PD-317 handles self-cyclic and mutual-cyclic relation tables safely without stale cache (PD-265)", async () => {
  const { root, M, studio } = await openBase();
  studio.setState({
    version: 1,
    activeTableId: "A",
    tables: [
      { id: "A", name: "A", fields: [{ id: "t", name: "제목", type: "formula", formula: "{참조}" }, { id: "r", name: "참조", type: "relation", relationTableId: "B" }], records: [{ id: "ra", values: { r: ["rb"] } }] },
      { id: "B", name: "B", fields: [{ id: "t2", name: "제목", type: "formula", formula: "{참조}" }, { id: "r2", name: "참조", type: "relation", relationTableId: "A" }], records: [{ id: "rb", values: { r2: ["ra"] } }] },
    ],
  });
  assert.equal(studio.liveQuery().rows[0].displays.r, "#CYCLE!");
  studio.updateCell("ra", "r", []);
  assert.deepEqual(normalizeQuery(studio.liveQuery()), normalizeQuery(M.queryTableView(studio.getState(), "A")));
});

test("PD-317 benchmark compares stateless queryTableView vs incremental cache on 10,000 and 100,000 rows", async () => {
  const { M, C, studio } = await openBase();
  const makeState = (n) => ({
    version: 1,
    activeTableId: "t1",
    tables: [
      {
        id: "t1", name: "표",
        fields: [
          { id: "f1", name: "이름", type: "text" }, { id: "f2", name: "수량", type: "number" },
          { id: "f3", name: "상태", type: "select", options: ["대기", "진행", "완료"] },
          { id: "f4", name: "고객", type: "relation", relationTableId: "tc" },
          { id: "f5", name: "합계", type: "formula", formula: "{수량} * 2" },
        ],
        records: Array.from({ length: n }, (_, i) => ({
          id: "r" + i, values: { f1: "항목 " + i, f2: i, f3: ["대기", "진행", "완료"][i % 3], f4: i % 2 === 0 ? ["c" + (i % 20)] : [] },
        })),
      },
      { id: "tc", name: "고객", fields: [{ id: "c1", name: "이름", type: "text" }], records: Array.from({ length: 20 }, (_, i) => ({ id: "c" + i, values: { c1: "고객 " + i } })) },
    ],
  });

  // Track deterministic work via row-object identity preservation (10k studio) and a wrapped model
  // (100k cache) instead of wall-clock ms assertions.
  const st10k = makeState(10000);
  let untouchedReads = 0;
  for (let i = 0; i < 100; i += 1) {
    const raw = st10k.tables[0].records[i].values;
    st10k.tables[0].records[i].values = new Proxy(raw, {
      get(t, p, r) { untouchedReads += 1; return Reflect.get(t, p, r); },
    });
  }
  M.queryTableView(st10k, "t1");
  assert.ok(untouchedReads >= 100, `stateless queryTableView scanned ${untouchedReads} sentinel cells`);

  // Incremental studio.updateCell preserves untouched row references (no full rebuild) while updating r9000.
  studio.setState(makeState(10000));
  studio.updateCell("r9000", "f2", 9001);
  const beforeRows = studio.liveQuery().rows;
  const untouchedRefs = [beforeRows[0], beforeRows[100], beforeRows[5000], beforeRows[9999]];
  const prevDirtyRow = beforeRows[9000];
  for (let i = 0; i < 12; i += 1) {
    studio.updateCell("r9000", "f2", 9100 + i);
  }
  const afterRows = studio.liveQuery().rows;
  assert.equal(afterRows[0], untouchedRefs[0], "incremental studio edit keeps row 0 object identity");
  assert.equal(afterRows[100], untouchedRefs[1], "incremental studio edit keeps row 100 object identity");
  assert.equal(afterRows[5000], untouchedRefs[2], "incremental studio edit keeps row 5000 object identity");
  assert.equal(afterRows[9999], untouchedRefs[3], "incremental studio edit keeps row 9999 object identity");
  assert.notEqual(afterRows[9000], prevDirtyRow, "dirty row r9000 was re-evaluated");
  assert.equal(afterRows[9000].values.f5, (9100 + 11) * 2, "dirty row formula reflects latest edit");

  // 100,000 rows isolated query comparison with wrapped model methods (works even when M is frozen).
  let formulaCalls = 0, formatCalls = 0;
  const trackedM = {
    ...M,
    evaluateFormula(...args) { formulaCalls += 1; return M.evaluateFormula(...args); },
    formatCellDisplay(...args) { formatCalls += 1; return M.formatCellDisplay(...args); },
  };
  const countWork = (fn) => {
    const f0 = formulaCalls, d0 = formatCalls;
    fn();
    return { formulas: formulaCalls - f0, formats: formatCalls - d0 };
  };

  const st100k = makeState(100000);
  const cache = C(trackedM);
  const build100kWork = countWork(() => { cache.query(st100k, "t1"); });
  const inc100kWork = countWork(() => {
    for (let i = 0; i < 10; i += 1) {
      M.updateCell(st100k, "t1", "r95000", "f2", 50000 + i, cache.index(st100k));
      cache.noteUpdate(st100k, "t1", ["r95000"]);
      cache.query(st100k, "t1");
    }
  });

  st100k.tables[0].sorts = [{ fieldId: "f2", dir: "desc" }];
  st100k.tables[0].filters = [{ fieldId: "f2", op: "gte", value: "100" }];
  st100k.tables[0].groupByFieldId = "f3";
  cache.query(st100k, "t1");
  const inc100kGroupedWork = countWork(() => {
    for (let i = 0; i < 10; i += 1) {
      M.updateCell(st100k, "t1", "r95000", "f2", 95000 + i, cache.index(st100k));
      cache.noteUpdate(st100k, "t1", ["r95000"]);
      cache.query(st100k, "t1");
    }
  });

  assert.equal(build100kWork.formulas, 100000, "initial 100k build evaluates every row");
  assert.equal(inc100kWork.formulas, 10, "10 incremental 100k plain edits evaluate 1 dirty row each");
  assert.equal(inc100kGroupedWork.formulas, 10, "10 incremental 100k filter+sort+group edits evaluate 1 dirty row each");
  assert.ok(inc100kWork.formats <= 10 * 10 && inc100kGroupedWork.formats <= 10 * 10,
    `incremental 100k formats: plain=${inc100kWork.formats}, grouped=${inc100kGroupedWork.formats}`);
});

test("PD-317 workspace harness records O(1) base-cells undo delta and round-trips undo/redo on 10,000 rows", async () => {
  const h = await createWorkspaceHarness({ search: "?module=BASE&win=w-base-undo-pd317" });
  const { host, document } = h;
  const studio = host.__EASYOFFICE_BASE_BOARD_HOST__.getBaseStudio();
  const H = host.__EASYOFFICE_WORKSPACE_HISTORY__;
  studio.setState({
    version: 1,
    activeTableId: "t1",
    tables: [{
      id: "t1",
      name: "표",
      fields: [{ id: "f1", name: "이름", type: "text" }, { id: "f2", name: "수량", type: "number" }],
      records: Array.from({ length: 10000 }, (_, i) => ({ id: "r" + i, values: { f1: "항목 " + i, f2: i + 1 } })),
    }],
  });
  const sumBefore = studio.liveQuery().numericSums.f2;
  const bytesBefore = H.sizes().bytes;
  assert.equal(studio.updateCell("r9000", "f2", 109001).ok, true);
  assert.equal(studio.updateCells([{ recordId: "r1", fieldId: "f1", value: "일괄" }, { recordId: "r2", fieldId: "f2", value: 1002 }]).ok, true);
  const deltaBytes = H.sizes().bytes - bytesBefore;
  assert.ok(deltaBytes > 0 && deltaBytes <= 1024, `expected compact base-cells undo steps, got ${deltaBytes}`);
  assert.equal(studio.liveQuery().numericSums.f2, sumBefore + 100000 + (1002 - 3));

  const undoBtn = document.querySelector('.md-item[data-studio-menu-cmd="studio-undo"]');
  const redoBtn = document.querySelector('.md-item[data-studio-menu-cmd="studio-redo"]');
  h.userClick(undoBtn);
  await flushAsyncTurns(6);
  assert.equal(studio.liveQuery().rows[1].values.f1, "항목 1");
  assert.equal(studio.liveQuery().numericSums.f2, sumBefore + 100000);
  h.userClick(undoBtn);
  await flushAsyncTurns(6);
  assert.equal(studio.liveQuery().rows[9000].values.f2, 9001);
  assert.equal(studio.liveQuery().numericSums.f2, sumBefore);
  h.userClick(redoBtn);
  await flushAsyncTurns(6);
  assert.equal(studio.liveQuery().rows[9000].values.f2, 109001);
  assert.equal(studio.liveQuery().numericSums.f2, sumBefore + 100000);
});

test("PD-317 in-place grid refresh keeps table and untouched rows while replacing only edited visible row", async () => {
  const { root, studio } = await openBase();
  studio.setState({
    version: 1,
    activeTableId: "t1",
    tables: [{
      id: "t1",
      name: "표",
      fields: [
        { id: "f1", name: "이름", type: "text" },
        { id: "f2", name: "수량", type: "number" },
        { id: "f3", name: "상태", type: "select", options: ["대기", "진행", "완료"] },
      ],
      records: Array.from({ length: 10000 }, (_, i) => ({
        id: "r" + i,
        values: { f1: "항목 " + i, f2: i, f3: ["대기", "진행", "완료"][i % 3] },
      })),
    }],
  });
  studio.setSorts([{ fieldId: "f2", dir: "desc" }]);
  studio.setFilters([{ fieldId: "f2", op: "gte", value: "100" }], "and");
  studio.setGroupBy("f3");

  const tblBefore = root.querySelector("table.base-grid-table");
  const rowsBefore = root.querySelectorAll("tr.base-grid-row");
  const row0Before = rowsBefore[0];
  const row1Before = rowsBefore[1];
  const firstId = row0Before.dataset.recordId;
  const sumBefore = studio.liveQuery().numericSums.f2;

  assert.equal(studio.updateCell("r9000", "f2", 9001).ok, true);
  assert.equal(root.querySelector("table.base-grid-table"), tblBefore);
  assert.equal(root.querySelectorAll("tr.base-grid-row")[0], row0Before);
  assert.equal(root.querySelectorAll("tr.base-grid-row")[1], row1Before);
  assert.equal(studio.liveQuery().numericSums.f2, sumBefore + 1);
  assert.ok(root.querySelectorAll(".base-footer-sum")[1]?.textContent.includes(String(sumBefore + 1)));

  assert.equal(studio.updateCell(firstId, "f1", "새 이름").ok, true);
  assert.equal(root.querySelector("table.base-grid-table"), tblBefore);
  const rowsAfterVisibleEdit = root.querySelectorAll("tr.base-grid-row");
  assert.notEqual(rowsAfterVisibleEdit[0], row0Before);
  assert.equal(rowsAfterVisibleEdit[0].dataset.recordId, firstId);
  assert.equal(rowsAfterVisibleEdit[0].querySelector('td[data-field-id="f1"] input').value, "새 이름");
  assert.equal(rowsAfterVisibleEdit[1], row1Before);
});
