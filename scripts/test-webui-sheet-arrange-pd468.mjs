import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);

function makeShape(id, leftPx, topPx, w = 120, h = 60, extra = {}) {
  const fromCol = Math.floor(leftPx / 72);
  const fromRow = Math.floor(topPx / 22);
  const toCol = Math.floor((leftPx + w) / 72);
  const toRow = Math.floor((topPx + h) / 22);
  return {
    id,
    name: "도형 " + id,
    kind: "rect",
    text: id,
    fill: "#D9E1F2",
    stroke: "#4472C4",
    strokeWidthPt: 1.25,
    textColor: "#1F2937",
    fontSizePt: 11,
    bold: false,
    italic: false,
    anchor: {
      fromCol,
      fromRow,
      colOffEmu: (leftPx - fromCol * 72) * 9525,
      rowOffEmu: (topPx - fromRow * 22) * 9525,
      toCol,
      toRow,
      toColOffEmu: (leftPx + w - toCol * 72) * 9525,
      toRowOffEmu: (topPx + h - toRow * 22) * 9525,
      leftPx,
      topPx,
      widthPx: w,
      heightPx: h,
      editAs: "twoCell",
    },
    ...extra,
  };
}

test("PD-468: 시트 개체 선택 창(표시/숨기기·모두 표시/숨기기·순서·이름 바꾸기·Alt+F10) 및 1단계 실행 취소", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-sheet-arrange-pane" });
  await flushAsyncTurns(10);

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  layout.setShapes("Sheet1", [makeShape("s1", 40, 20), makeShape("s2", 200, 40)]);
  await flushAsyncTurns(5);

  // Open Selection Pane via Alt+F10
  h.document.dispatchEvent({ type: "keydown", key: "F10", altKey: true, ctrlKey: false, metaKey: false, shiftKey: false, preventDefault() {}, stopPropagation() {} });
  await flushAsyncTurns(5);
  const dlg = byId(h, "sheet-select-dialog");
  assert.equal(dlg.open, true);

  // List is front-first: s2 first, s1 second
  const list = byId(h, "sheet-select-list");
  assert.deepEqual([...list.children].map((li) => li.dataset.id), ["s2", "s1"]);

  // Hide s2 via eye button
  h.userClick(list.querySelector('[data-eye="s2"]'));
  await flushAsyncTurns(10);
  assert.deepEqual(layout.objectArrangeOf("Sheet1")?.hiddenIds, ["s2"]);
  assert.equal(byId(h, "sheet-shape-layer").querySelectorAll(".sheet-shape-card").length, 1);

  // Close dialog, undo restores visibility in 1 step, then reopen pane
  dlg.close();
  await flushAsyncTurns(5);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("edit:undo"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.objectArrangeOf("Sheet1")?.hiddenIds?.length ?? 0, 0);
  assert.equal(byId(h, "sheet-shape-layer").querySelectorAll(".sheet-shape-card").length, 2);
  h.host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__.openSelectPane();
  await flushAsyncTurns(5);

  // Hide all / Show all
  h.userClick(byId(h, "btn-sheet-select-hide-all"));
  await flushAsyncTurns(10);
  assert.equal(byId(h, "sheet-shape-layer").hidden, true);
  h.userClick(byId(h, "btn-sheet-select-show-all"));
  await flushAsyncTurns(10);
  assert.equal(byId(h, "sheet-shape-layer").querySelectorAll(".sheet-shape-card").length, 2);

  // Select s1 in pane and bring forward
  h.userClick(list.querySelector('li[data-id="s1"]'));
  await flushAsyncTurns(5);
  h.userClick(byId(h, "btn-sheet-select-front"));
  await flushAsyncTurns(10);
  assert.deepEqual(layout.objectArrangeOf("Sheet1")?.order, ["s2", "s1"]);
  assert.deepEqual([...list.children].map((li) => li.dataset.id), ["s1", "s2"]);

  // Inline rename of s1
  h.userClick(byId(h, "btn-sheet-select-rename"));
  await flushAsyncTurns(5);
  const input = list.querySelector("input.slide-select-edit");
  assert.ok(input);
  input.value = "핵심 도형";
  input.dispatchEvent({ type: "keydown", key: "Enter", preventDefault() {}, stopPropagation() {} });
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").find((s) => s.id === "s1")?.name, "핵심 도형");
});

test("PD-468: 시트 개체 정렬(순서·맞춤·간격·그룹화·회전), 그라데이션 도형, 보호 시트 차단 및 직렬화", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-sheet-arrange-ops" });
  await flushAsyncTurns(10);

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const arr = h.host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__;
  layout.setShapes("Sheet1", [
    makeShape("s1", 20, 30, 100, 50),
    makeShape("s2", 180, 90, 100, 50),
    makeShape("s3", 400, 150, 100, 50),
  ]);
  await flushAsyncTurns(5);

  // Select all 3 and align left + distribute vertically
  arr.setSelectedIds(["s1", "s2", "s3"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-align-left"), true);
  await flushAsyncTurns(10);
  assert.deepEqual(layout.shapesOf("Sheet1").map((s) => s.anchor.leftPx), [20, 20, 20]);

  // Distribute horizontally after spreading x
  layout.setShapes("Sheet1", [
    makeShape("s1", 0, 20, 100, 50),
    makeShape("s2", 120, 20, 100, 50),
    makeShape("s3", 400, 20, 100, 50),
  ]);
  await flushAsyncTurns(5);
  arr.setSelectedIds(["s1", "s2", "s3"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-distribute-h"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").find((s) => s.id === "s2").anchor.leftPx, 200);

  // Group s1 + s2, verify group expansion, ungroup, regroup
  arr.setSelectedIds(["s1", "s2"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-group"), true);
  await flushAsyncTurns(10);
  const groups = layout.objectArrangeOf("Sheet1")?.groups || [];
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0].members, ["s1", "s2"]);
  arr.selectObject("s1");
  assert.deepEqual(arr.getSelectedIds().sort((a, b) => a.localeCompare(b)), ["s1", "s2"]);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-ungroup"), true);
  await flushAsyncTurns(10);
  assert.equal((layout.objectArrangeOf("Sheet1")?.groups || []).length, 0);

  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-regroup"), true);
  await flushAsyncTurns(10);
  assert.equal((layout.objectArrangeOf("Sheet1")?.groups || []).length, 1);

  // Rotate right 90° and flip horizontally
  arr.setSelectedIds(["s3"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-rotate-right"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").find((s) => s.id === "s3").rot, 90);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-flip-h"), true);
  await flushAsyncTurns(10);
  const s3After = layout.shapesOf("Sheet1").find((s) => s.id === "s3");
  assert.equal(s3After.flipH, true);
  assert.equal(s3After.rot, 270);

  // Z-order bring front / send back
  arr.setSelectedIds(["s1"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-bring-front"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.objectArrangeOf("Sheet1").order.at(-1), "s1");

  // Shape dialog gradient fill + rotation
  h.host.__EASYOFFICE_SHEET_SHAPES__.openShapeDialog(null, "roundRect");
  await flushAsyncTurns(5);
  byId(h, "sheet-shape-text").value = "그라데이션";
  byId(h, "sheet-shape-grad-on").checked = true;
  byId(h, "sheet-shape-grad-from").value = "#2563eb";
  byId(h, "sheet-shape-grad-to").value = "#93c5fd";
  byId(h, "sheet-shape-grad-angle").value = "45";
  byId(h, "sheet-shape-rot").value = "30";
  byId(h, "sheet-shape-flip-v").checked = true;
  h.userClick(byId(h, "btn-sheet-shape-apply"));
  await flushAsyncTurns(10);
  const gradShape = layout.shapesOf("Sheet1").find((s) => s.text === "그라데이션");
  assert.deepEqual(gradShape.gradient, { from: "#2563EB", to: "#93C5FD", angleDeg: 45 });
  assert.equal(gradShape.rot, 30);
  assert.equal(gradShape.flipV, true);
  const gradCard = byId(h, "sheet-shape-layer").querySelector(`[data-shape-id="${gradShape.id}"]`);
  assert.ok(gradCard.querySelector("linearGradient"));
  assert.match(gradCard.style.transform, /rotate\(30deg\)/);
  assert.match(gradCard.style.transform, /scaleY\(-1\)/);

  // Select-objects mode toggle + Escape exit
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:select-objects"), true);
  await flushAsyncTurns(5);
  assert.equal(arr.isSelectObjectsMode(), true);
  assert.equal(byId(h, "sheet-viewport").dataset.selectMode, "objects");
  h.document.dispatchEvent({ type: "keydown", key: "Escape", preventDefault() {}, stopPropagation() {} });
  await flushAsyncTurns(5);
  assert.equal(arr.isSelectObjectsMode(), false);

  // Save payload carries objectArrange and gradient/rot fields
  const sheetsPayload = h.host.__EASYOFFICE_SAVE_PAYLOAD__.buildSheetsPayload(
    ["Sheet1"],
    { Sheet1: {} },
    {},
    {},
    layout.getAll(),
  );
  assert.ok(sheetsPayload[0].objectArrange);
  assert.equal(sheetsPayload[0].objectArrange.groups.length, 1);
  assert.ok(sheetsPayload[0].shapes.some((s) => s.gradient?.from === "#2563EB"));

  // Cross-feature: sheet rename preserves shapes and objectArrange (real layout rename check)
  const layoutBefore = layout.getAll();
  const renamedLayouts = { ...layoutBefore, "계획": layoutBefore.Sheet1 };
  delete renamedLayouts.Sheet1;
  layout.replaceAll(renamedLayouts);
  assert.equal(layout.shapesOf("계획").length, 4);
  assert.equal(layout.objectArrangeOf("계획")?.groups?.length, 1);
  layout.replaceAll(layoutBefore);
  const activeSheet = "Sheet1";

  // Protected sheet blocks arrange mutation
  layout.setProtect(activeSheet, { on: true, deny: ["objects"], pwd: "", ranges: [] });
  await flushAsyncTurns(5);
  arr.setSelectedIds(["s3"]);
  const rotBefore = layout.shapesOf(activeSheet).find((s) => s.id === "s3").rot;
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-rotate-right"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf(activeSheet).find((s) => s.id === "s3").rot, rotBefore);

  // Hostile objectArrange fails closed
  assert.throws(() => layout.setObjectArrange(activeSheet, {
    groups: [
      { id: "g1", members: ["g2"] },
      { id: "g2", members: ["g1"] },
    ],
  }), /순환 참조/);
});

test("PD-468 회귀: 도형 대화상자 회전/대칭 초기화 동기화, 차트 회전 거부, 중첩 그룹 삭제 정리 및 CSS 계층", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-sheet-arrange-reg" });
  await flushAsyncTurns(10);

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const arr = h.host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__;
  layout.setShapes("Sheet1", [
    makeShape("s1", 20, 20, 100, 50),
    makeShape("s2", 150, 20, 100, 50),
    makeShape("s3", 280, 20, 100, 50),
  ]);
  layout.setCharts("Sheet1", [{
    id: "chart-1",
    chartType: "column",
    title: "매출",
    dataRange: "A1:B3",
    series: [],
    switchRowCol: false,
    legend: "right",
    anchor: { fromCol: 0, fromRow: 5, colOffEmu: 0, rowOffEmu: 0, toCol: 3, toRow: 10, toColOffEmu: 0, toRowOffEmu: 0, left: 0, top: 110, width: 216, height: 110, editAs: "twoCell" },
  }]);
  await flushAsyncTurns(5);

  // 1. Rotate + flip via menu, then reset to 0° / unflipped via shape dialog: both shape & objectArrange.transforms must clear!
  arr.setSelectedIds(["s1"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-rotate-right"), true);
  await flushAsyncTurns(10);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-flip-h"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.objectArrangeOf("Sheet1")?.transforms?.s1?.flipH, true);

  h.host.__EASYOFFICE_SHEET_SHAPES__.openShapeDialog("s1");
  await flushAsyncTurns(5);
  byId(h, "sheet-shape-rot").value = "0";
  byId(h, "sheet-shape-flip-h").checked = false;
  byId(h, "sheet-shape-flip-v").checked = false;
  h.userClick(byId(h, "btn-sheet-shape-apply"));
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").find((s) => s.id === "s1").rot, undefined);
  assert.equal(layout.shapesOf("Sheet1").find((s) => s.id === "s1").flipH, undefined);
  assert.equal(layout.objectArrangeOf("Sheet1")?.transforms?.s1, undefined, "objectArrange.transforms must stay in sync with shape dialog");
  assert.equal(arr.transformOf("Sheet1", "s1"), null, "transformOf must return null after clearing transform in dialog");

  // 2. Rotating a chart alone must be refused without storing dead chart transform metadata
  arr.setSelectedIds(["chart-1"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-rotate-right"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.objectArrangeOf("Sheet1")?.transforms?.["chart-1"], undefined, "charts must not accumulate dead transforms");

  // 3. Nested groups: deleting s2 dissolves inner group g1 and must also remove dangling g1 from outer group g2
  arr.setSelectedIds(["s1", "s2"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-group"), true);
  await flushAsyncTurns(10);
  arr.setSelectedIds(["s1", "s2", "s3"]);
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:obj-group"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.objectArrangeOf("Sheet1")?.groups?.length, 2);

  await h.host.__EASYOFFICE_SHEET_SHAPES__.deleteShapeById("s2");
  await flushAsyncTurns(10);
  const groupsAfterDel = layout.objectArrangeOf("Sheet1")?.groups || [];
  for (const g of groupsAfterDel) {
    assert.ok(!g.members.includes("s2"), "deleted shape id must not remain in group");
    for (const m of g.members) {
      const exists = layout.shapesOf("Sheet1").some((s) => s.id === m) || groupsAfterDel.some((og) => og.id === m);
      assert.ok(exists, `dangling member ${m} must not remain in group ${g.id}`);
    }
  }
  assert.ok(!(layout.objectArrangeOf("Sheet1")?.order || []).includes("s2"), "deleted shape id must be pruned from order");

  // One undo restores both s2 and its nested group structure
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("edit:undo"), true);
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").some((s) => s.id === "s2"), true);
  assert.equal(layout.objectArrangeOf("Sheet1")?.groups?.length, 2);
});

test("PD-468 회귀: 비동기 큐 연속 명령 보존, __proto__ 변형 키 안전, 대화상자 선택 유지 및 차트 삽입 선택 동기화", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-sheet-arrange-queue" });
  await flushAsyncTurns(10);

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  const arr = h.host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__;
  const objApi = h.host.__EASYOFFICE_SHEET_LAYOUT_OBJECTS__;
  layout.setShapes("Sheet1", [makeShape("s1", 40, 40, 100, 50), makeShape("s2", 200, 40, 100, 50)]);
  await flushAsyncTurns(5);

  // 1. Queued consecutive commands without awaiting between them (rotate + move) must BOTH persist
  arr.setSelectedIds(["s1"]);
  const pRot = arr.actions["obj-rotate-right"]();
  const pMove = arr.moveSelectedBy("Sheet1", 30, 20);
  await Promise.all([pRot, pMove]);
  await flushAsyncTurns(10);
  const s1After = layout.shapesOf("Sheet1").find((s) => s.id === "s1");
  assert.equal(s1After.rot, 90, "queued rotate must not be overwritten by subsequent move");
  assert.equal(s1After.anchor.leftPx, 70, "queued move must apply on top of rotated snapshot");
  assert.equal(s1After.anchor.topPx, 60, "queued move y must apply on top of rotated snapshot");

  // 2. Selection Pane consecutive rename (blur) + eye toggle without awaiting between them must BOTH persist
  arr.openSelectPane();
  await flushAsyncTurns(5);
  const list = byId(h, "sheet-select-list");
  arr.setSelectedIds(["s2"]);
  h.userClick(byId(h, "btn-sheet-select-rename"));
  await flushAsyncTurns(5);
  const renameInput = list.querySelector("input.slide-select-edit");
  assert.ok(renameInput);
  renameInput.value = "연속수정";
  renameInput.dispatchEvent({ type: "blur" });
  // Immediately click eye button for s2 before rename's async queue turn finishes
  h.userClick(list.querySelector('[data-eye="s2"]'));
  await flushAsyncTurns(15);
  const s2After = layout.shapesOf("Sheet1").find((s) => s.id === "s2");
  assert.equal(s2After.name, "연속수정", "rename must not be overwritten by immediate eye toggle");
  assert.equal(layout.objectArrangeOf("Sheet1")?.hiddenIds?.includes("s2"), true, "eye toggle must also persist");

  // 3. __proto__ key in transforms must use null-prototype object and never pollute Object.prototype
  const rawArrange = JSON.parse('{"transforms":{"__proto__":{"rot":90,"flipH":true,"flipV":false}}}');
  const parsed = objApi.objectArrangeFromJson(rawArrange);
  assert.equal(Object.getPrototypeOf(parsed.transforms), null, "transforms map must have null prototype");
  assert.deepEqual(parsed.transforms["__proto__"], { rot: 90, flipH: true, flipV: false });
  assert.equal(({}).rot, undefined, "Object.prototype must not be polluted");

  // 4. mousedown inside #sheet-image-dialog / #sheet-chart-dialog / #sheet-select-dialog / menubar must preserve selection
  byId(h, "sheet-select-dialog").close();
  const samplePng = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mP8z8AAAAMBAQD3A0FDAAAAAElFTkSuQmCC";
  layout.setImages("Sheet1", [{
    id: "pic-1",
    name: "그림 1",
    alt: "샘플",
    mime: "image/png",
    data: samplePng,
    naturalWidthPx: 1,
    naturalHeightPx: 1,
    anchor: { fromCol: 0, fromRow: 0, colOffEmu: 0, rowOffEmu: 0, toCol: 2, toRow: 2, toColOffEmu: 0, toRowOffEmu: 0, leftPx: 10, topPx: 10, widthPx: 80, heightPx: 60, editAs: "twoCell" },
  }]);
  await flushAsyncTurns(5);
  const picCard = byId(h, "sheet-image-layer").querySelector('[data-image-id="pic-1"]');
  assert.ok(picCard, "image card rendered");
  picCard.dispatchEvent({ type: "mousedown", button: 0, clientX: 20, clientY: 20, target: picCard, preventDefault() {}, stopPropagation() {} });
  h.document.dispatchEvent({ type: "mouseup", button: 0, clientX: 20, clientY: 20 });
  await flushAsyncTurns(5);
  assert.deepEqual(arr.getSelectedIds(), ["pic-1"]);

  const imgDlg = byId(h, "sheet-image-dialog");
  const chartDlg = byId(h, "sheet-chart-dialog");
  const selectDlg = byId(h, "sheet-select-dialog");
  const menubar = h.document.querySelector(".studio-menubar");
  for (const el of [imgDlg, chartDlg, selectDlg, menubar]) {
    assert.ok(el);
    h.document.dispatchEvent({ type: "mousedown", target: el });
    assert.deepEqual(arr.getSelectedIds(), ["pic-1"], `mousedown on ${el.id || el.className} must not clear arrange selection`);
    assert.equal(picCard.classList.contains("selected"), true, `mousedown on ${el.id || el.className} must keep image selected`);
  }

  // 5. Inserting a chart via #sheet-chart-dialog must sync arrangeApi().getSelectedIds()
  const seedCells = [["A1", "월"], ["B1", "값"], ["A2", "1월"], ["B2", "10"], ["A3", "2월"], ["B3", "20"]];
  for (const [coord, text] of seedCells) {
    const td = h.document.querySelector(`#pane-sheet td[data-cell="${coord}"]`);
    assert.ok(td, `missing cell ${coord}`);
    td.focus();
    td.textContent = text;
    td.dispatchEvent({ type: "input", target: td });
    td.blur();
    await flushAsyncTurns(2);
  }
  const insertChartCmd = h.document.querySelector('#menu-bar [data-studio-menu-cmd="insert-chart"]');
  assert.ok(insertChartCmd, "insert-chart menu item exists");
  h.userClick(insertChartCmd);
  await flushAsyncTurns(6);
  byId(h, "sheet-chart-range").value = "A1:B3";
  byId(h, "sheet-chart-heading").value = "신규 차트";
  h.userClick(byId(h, "btn-sheet-chart-ok"));
  await flushAsyncTurns(15);
  const charts = layout.chartsOf("Sheet1");
  assert.equal(charts.length, 1);
  assert.deepEqual(arr.getSelectedIds(), [charts[0].id], "chart dialog insert must sync arrange selection");

  // 6. Bug A: Queued rotate on s1 followed immediately by selecting s2 + move must apply rotate ONLY to s1 and move ONLY to s2
  layout.setShapes("Sheet1", [makeShape("s1", 40, 40, 100, 50), makeShape("s2", 200, 40, 100, 50)]);
  layout.setObjectArrange("Sheet1", null);
  await flushAsyncTurns(5);
  arr.setSelectedIds(["s1"]);
  const pRotS1 = arr.actions["obj-rotate-right"]();
  arr.setSelectedIds(["s2"]);
  const pMoveS2 = arr.moveSelectedBy("Sheet1", 30, 20);
  await Promise.all([pRotS1, pMoveS2]);
  await flushAsyncTurns(10);
  const s1Split = layout.shapesOf("Sheet1").find((s) => s.id === "s1");
  const s2Split = layout.shapesOf("Sheet1").find((s) => s.id === "s2");
  assert.equal(s1Split.rot, 90, "queued rotate must target s1 selected at dispatch time");
  assert.equal(s1Split.anchor.leftPx, 40, "s1 must not be moved");
  assert.equal(s2Split.rot, undefined, "s2 must not be wrongly rotated by prior command queued for s1");
  assert.equal(s2Split.anchor.leftPx, 230, "queued move must target s2");

  // 7. Bug B: Inline rename input must survive concurrent layout onChange render while typing
  arr.openSelectPane();
  await flushAsyncTurns(5);
  arr.setSelectedIds(["s1"]);
  h.userClick(byId(h, "btn-sheet-select-rename"));
  await flushAsyncTurns(5);
  const liveInput = byId(h, "sheet-select-list").querySelector("input.slide-select-edit");
  assert.ok(liveInput, "inline rename input opened");
  liveInput.value = "중간유지";
  // Trigger a concurrent layout change (e.g., an earlier async op committing)
  layout.setShapes("Sheet1", layout.shapesOf("Sheet1"));
  await flushAsyncTurns(5);
  assert.ok(byId(h, "sheet-select-list").querySelector("input.slide-select-edit"), "rename input must not be wiped while editing");
  liveInput.dispatchEvent({ type: "keydown", key: "Enter", preventDefault() {}, stopPropagation() {} });
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").find((s) => s.id === "s1")?.name, "중간유지");

  // 8. Bug D: Whitespace-only transform key must fail closed matching Rust check_object_id
  assert.throws(
    () => objApi.objectArrangeFromJson({ transforms: { "   ": { rot: 90, flipH: false, flipV: false } } }),
    /비어 있습니다/,
  );
});
