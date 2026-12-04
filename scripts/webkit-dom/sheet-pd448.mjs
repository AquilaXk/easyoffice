import assert from "node:assert/strict";

// The sheet steps of PD-448 in a real WebKit against the real engine: the cell shift dialogs, the arrows of the trace, the zoom to the
// selection (layout measured by the browser), the comma style and the font size buttons.

const td = (ref) => `#pane-sheet td[data-cell="${ref}"]`;
const cellText = (page, ref) => page.textContent(td(ref));
const menu = (page, act) => page.evaluate((name) => document.querySelector(`#menu-bar .md-item[data-sheet-act="${name}"]`).click(), act);

async function type(page, ref, text) {
  await page.click(td(ref));
  await page.keyboard.type(text);
  await page.keyboard.press("Enter");
}

async function fill(page, cells) {
  for (const [ref, text] of cells) await type(page, ref, text);
}

const waitText = (page, ref, text) =>
  page.waitForFunction(([r, t]) => document.querySelector(`#pane-sheet td[data-cell="${r}"]`)?.textContent === t, [ref, text]);

export const sheetPd448Steps = [
  ["삽입 > 셀 삽입…: 셀을 오른쪽으로 밀기 moves the cells of the selected rows, rewrites the formulas and one undo takes it back (PD-448)", async (page) => {
    await fill(page, [["A1", "1"], ["B1", "2"], ["C1", "=A1+B1"], ["B2", "keep"], ["C2", "stay"]]);
    await waitText(page, "C1", "3");
    await page.click(td("B1"));
    await menu(page, "cell-insert");
    await page.waitForSelector("#sheet-cell-shift-dialog[open]");
    assert.equal(await page.textContent("#sheet-shift-horiz-label"), "셀을 오른쪽으로 밀기");
    assert.equal(await page.textContent("#sheet-shift-vert-label"), "셀을 아래로 밀기");
    await page.check("#sheet-shift-horiz");
    await page.click("#btn-sheet-cell-shift-ok");
    await waitText(page, "C1", "2");
    assert.equal(await cellText(page, "B1"), "", "the inserted cell is empty");
    assert.equal(await cellText(page, "D1"), "3", "the formula moved and still adds A1 and the moved 2");
    assert.equal(await page.getAttribute(td("D1"), "data-formula"), "=A1+C1", "the engine rewrote the reference");
    assert.equal(await cellText(page, "B2"), "keep", "another row did not move");
    await page.evaluate(() => document.querySelector('.md-item[data-studio-menu-cmd="studio-undo"]').click());
    await waitText(page, "B1", "2");
    assert.equal(await page.getAttribute(td("C1"), "data-formula"), "=A1+B1", "one undo gives the formula back");
    assert.equal(await cellText(page, "D1"), "", "and the moved cell leaves");
  }],

  ["서식 > 셀 삭제…: 셀을 위로 밀기 pulls the cells of the column up and the sum follows (PD-448)", async (page) => {
    await fill(page, [["A1", "1"], ["A2", "2"], ["A3", "4"], ["B3", "=SUM(A1:A3)"], ["B4", "beside"]]);
    await waitText(page, "B3", "7");
    await page.click(td("A2"));
    await menu(page, "cell-delete");
    await page.waitForSelector("#sheet-cell-shift-dialog[open]");
    assert.equal(await page.textContent("#sheet-cell-shift-dialog-title"), "삭제");
    assert.equal(await page.textContent("#sheet-shift-vert-label"), "셀을 위로 밀기");
    await page.click("#btn-sheet-cell-shift-ok");
    await waitText(page, "A2", "4");
    await waitText(page, "B3", "5");
    assert.equal(await page.getAttribute(td("B3"), "data-formula"), "=SUM(A1:A2)", "the range lost its deleted cell");
    assert.equal(await cellText(page, "B4"), "beside", "the cell of the other column did not move");
  }],

  ["수식 > 참조되는 셀 추적 and 참조하는 셀 추적 draw the arrows between the cell middles; 연결선 제거 clears them (PD-448)", async (page) => {
    await fill(page, [["A1", "1"], ["A2", "2"], ["B1", "=A1+A2"], ["C3", "=B1*2"]]);
    await waitText(page, "C3", "6");
    await page.click(td("C3"));
    await menu(page, "trace-precedents");
    await page.waitForSelector("#sheet-trace-layer .sheet-trace-line");
    const geometry = await page.evaluate(() => {
      const mid = (ref) => {
        const r = document.querySelector(`#pane-sheet td[data-cell="${ref}"]`).getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      };
      const line = document.querySelector("#sheet-trace-layer .sheet-trace-line").getBoundingClientRect();
      const layer = document.getElementById("sheet-trace-layer").getBoundingClientRect();
      return { b1: mid("B1"), c3: mid("C3"), line: { left: line.left, right: line.right, top: line.top, bottom: line.bottom }, layer: { left: layer.left, top: layer.top } };
    });
    assert.ok(Math.abs(geometry.line.left - geometry.b1.x) <= 2 && Math.abs(geometry.line.top - geometry.b1.y) <= 2, "the line leaves the middle of B1");
    assert.ok(Math.abs(geometry.line.right - geometry.c3.x) <= 2 && Math.abs(geometry.line.bottom - geometry.c3.y) <= 2, "the line ends in the middle of C3");
    await menu(page, "trace-precedents");
    await page.waitForFunction(() => document.querySelectorAll("#sheet-trace-layer .sheet-trace-line").length === 3);
    await menu(page, "trace-clear");
    await page.waitForFunction(() => document.getElementById("sheet-trace-layer").hidden);
    await page.click(td("A1"));
    await menu(page, "trace-dependents");
    await page.waitForFunction(() => document.querySelectorAll("#sheet-trace-layer .sheet-trace-line").length === 1);
  }],

  ["보기 > 선택 영역 확대/축소 sets the zoom at which the selected cells fill the window (PD-448)", async (page) => {
    await page.click(td("A1"));
    for (let i = 0; i < 3; i += 1) await page.keyboard.press("Shift+ArrowDown");
    for (let i = 0; i < 2; i += 1) await page.keyboard.press("Shift+ArrowRight");
    await menu(page, "zoom-selection");
    await page.waitForFunction(() => document.getElementById("status-zoom-label").textContent !== "100%");
    const fit = await page.evaluate(() => {
      const vp = document.getElementById("sheet-viewport").getBoundingClientRect();
      const last = document.querySelector('#pane-sheet td[data-cell="C4"]').getBoundingClientRect();
      const first = document.querySelector('#pane-sheet td[data-cell="A1"]').getBoundingClientRect();
      return { zoom: Number(document.getElementById("status-zoom-label").textContent.replace("%", "")), vp: { w: vp.width, h: vp.height }, w: last.right - first.left, h: last.bottom - first.top };
    });
    assert.ok(fit.zoom > 100 && fit.zoom <= 400, `the small selection zooms in (${fit.zoom})`);
    assert.ok(fit.w <= fit.vp.w && fit.h <= fit.vp.h, "the selection is inside the window");
    assert.ok(fit.w >= fit.vp.w * 0.7 || fit.h >= fit.vp.h * 0.7, "and it fills one direction of it");
  }],

  ["쉼표 스타일 shows thousands with two decimals and 글꼴 크기 늘리기 steps 11 pt to 12 pt (PD-448)", async (page) => {
    await type(page, "A1", "1234.5");
    await type(page, "A2", "-7");
    await type(page, "A3", "0");
    // The accounting padding of the format needs more than the default width for a number of this size.
    await page.click(td("A1"));
    await menu(page, "col-width");
    await page.waitForSelector("#sheet-size-dialog[open]");
    await page.fill("#sheet-size-input", "20");
    await page.click("#btn-sheet-size-ok");
    await page.waitForFunction(() => document.querySelector('#pane-sheet td[data-cell="A1"]').getBoundingClientRect().width > 120);
    await page.click(td("A1"));
    await page.keyboard.press("Shift+ArrowDown");
    await page.keyboard.press("Shift+ArrowDown");
    await page.click('[data-sheet-numfmt="comma"]');
    await page.waitForFunction(() => /1,234\.50/.test(document.querySelector('#pane-sheet td[data-cell="A1"]').textContent));
    assert.match(await cellText(page, "A2"), /\(7\.00\)/, "a negative number in parentheses");
    assert.match((await cellText(page, "A3")).trim(), /^-$/, "zero as a dash");
    await page.click('[data-sheet-look="font-size-up"]');
    await page.waitForFunction(() => getComputedStyle(document.querySelector('#pane-sheet td[data-cell="A1"]')).fontSize === "16px");
    await page.click('[data-sheet-look="font-size-down"]');
    await page.waitForFunction(() => Math.abs(parseFloat(getComputedStyle(document.querySelector('#pane-sheet td[data-cell="A1"]')).fontSize) - 14.67) < 0.05);
    await page.click('[data-sheet-look="font-size-down"]');
    await page.waitForFunction(() => Math.abs(parseFloat(getComputedStyle(document.querySelector('#pane-sheet td[data-cell="A1"]')).fontSize) - 13.33) < 0.05);
  }],
];
