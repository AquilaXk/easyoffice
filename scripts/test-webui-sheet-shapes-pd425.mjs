import test from "node:test";
import assert from "node:assert/strict";
import { createWorkspaceHarness, flushAsyncTurns } from "./webui-dom-harness.mjs";

const byId = (h, id) => h.document.getElementById(id);

test("PD-425: 시트 도형·텍스트 상자 삽입·서식 수정·실행 취소·삭제 및 네이티브 메뉴 연동", async () => {
  const h = await createWorkspaceHarness({ search: "?module=SHEET&win=w-sheet-shapes" });
  await flushAsyncTurns(10);

  // Open via 삽입 > 도형 (insert:shape)
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("insert:shape"), true);
  await flushAsyncTurns(5);
  const dlg = byId(h, "sheet-shape-dialog");
  assert.equal(dlg.open, true);

  byId(h, "sheet-shape-kind").value = "callout";
  byId(h, "sheet-shape-text").value = "핵심 요약";
  byId(h, "sheet-shape-fill").value = "#fef3c7";
  byId(h, "sheet-shape-stroke").value = "#d97706";
  byId(h, "sheet-shape-stroke-width").value = "2";
  byId(h, "sheet-shape-bold").checked = true;
  h.userClick(byId(h, "btn-sheet-shape-apply"));
  await flushAsyncTurns(10);
  assert.equal(dlg.open, false);

  const layout = h.host.__EASYOFFICE_SHEET_LAYOUT__;
  let shapes = layout.shapesOf("Sheet1");
  assert.equal(shapes.length, 1);
  assert.equal(shapes[0].kind, "callout");
  assert.equal(shapes[0].text, "핵심 요약");
  assert.equal(shapes[0].fill, "#FEF3C7");
  assert.equal(shapes[0].bold, true);

  const layer = byId(h, "sheet-shape-layer");
  assert.equal(layer.hidden, false);
  const cards = layer.querySelectorAll(".sheet-shape-card");
  assert.equal(cards.length, 1);
  assert.equal(cards[0].querySelector(".sheet-shape-label").textContent, "핵심 요약");

  // Insert text box via native menu sheet:insert-textbox
  assert.equal(h.host.__EASYOFFICE_NATIVE_MENU__("sheet:insert-textbox"), true);
  await flushAsyncTurns(5);
  assert.equal(dlg.open, true);
  assert.equal(byId(h, "sheet-shape-kind").value, "textBox");
  byId(h, "sheet-shape-text").value = "메모 상자";
  h.userClick(byId(h, "btn-sheet-shape-apply"));
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").length, 2);
  assert.equal(layout.shapesOf("Sheet1")[1].kind, "textBox");

  // Edit first shape via card edit button
  h.userClick(layer.querySelector('.sheet-shape-card [data-shape-act="edit"]'));
  await flushAsyncTurns(5);
  assert.equal(dlg.open, true);
  assert.equal(byId(h, "btn-sheet-shape-delete").hidden, false);
  byId(h, "sheet-shape-text").value = "수정됨";
  h.userClick(byId(h, "btn-sheet-shape-apply"));
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1")[0].text, "수정됨");

  // Undo restores previous text
  h.host.__EASYOFFICE_NATIVE_MENU__("edit:undo");
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1")[0].text, "핵심 요약");

  // Delete via shape card delete button
  h.userClick(layer.querySelector('.sheet-shape-card [data-shape-act="delete"]'));
  await flushAsyncTurns(10);
  assert.equal(layout.shapesOf("Sheet1").length, 1);
});
