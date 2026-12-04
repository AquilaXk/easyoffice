import assert from "node:assert/strict";

// The sheet steps of PD-454 in a real WebKit against the real engine: 수식 계산 (the engine calculates each part), 오류 검사, the
// non-modal 조사식 창 that follows the sheet, and the 병합하고 가운데 맞춤 gallery.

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

const evalBox = (page) => page.textContent("#sheet-evalformula-box");
const evalRef = (page) => page.textContent("#sheet-evalformula-ref");

// Presses a button of 수식 계산 and waits until the box shows something other than `before` (or the status names a refusal).
async function pressEval(page, id, before) {
  await page.click(id);
  await page.waitForFunction(
    (prev) => !document.getElementById("btn-sheet-evalformula-step").disabled
      && (document.getElementById("sheet-evalformula-box").textContent !== prev || document.getElementById("sheet-evalformula-status").textContent !== ""),
    before
  );
}

export const sheetPd454Steps = [
  ["수식 > 수식 계산 goes through the formula with the engine, steps into a cell with a formula and steps out (PD-454)", async (page) => {
    await fill(page, [["A1", "2"], ["A2", "3"], ["B1", "=A1*A2"], ["C1", "=B1+1"], ["D1", '=IF(SUM(A1:A2)>4,C1*2,"small")']]);
    await waitText(page, "D1", "14");
    await page.click(td("D1"));
    await menu(page, "formula-eval");
    await page.waitForSelector("#sheet-evalformula-dialog[open]");
    assert.equal(await evalRef(page), "Sheet1!D1");
    assert.equal(await evalBox(page), 'IF(SUM(A1:A2)>4,C1*2,"small")');
    assert.equal(await page.textContent("#sheet-evalformula-box u"), "SUM(A1:A2)", "the first part to calculate is the sum, its range stays as written");
    let seen = await evalBox(page);
    const boxes = [seen];
    for (let i = 0; i < 12 && (await page.textContent("#btn-sheet-evalformula-step")) === "계산"; i += 1) {
      await pressEval(page, "#btn-sheet-evalformula-step", seen);
      seen = await evalBox(page);
      boxes.push(seen);
    }
    assert.equal(await page.textContent("#btn-sheet-evalformula-step"), "다시 시작");
    assert.equal(boxes.at(-1), "14", `the formula comes to 14 (${boxes.join(" | ")})`);
    assert.ok(boxes.includes("IF(5>4,C1*2,\"small\")") || boxes.some((b) => b.startsWith("IF(TRUE,")), `the comparison is calculated (${boxes.join(" | ")})`);
    // 다시 시작, then into C1 and B1 and back out.
    await page.click("#btn-sheet-evalformula-step");
    await page.waitForFunction(() => document.getElementById("sheet-evalformula-box").textContent.startsWith("IF(SUM"));
    for (let i = 0; i < 6 && (await page.evaluate(() => document.getElementById("btn-sheet-evalformula-in").disabled)); i += 1) {
      const before = await evalBox(page);
      await pressEval(page, "#btn-sheet-evalformula-step", before);
    }
    await page.click("#btn-sheet-evalformula-in");
    await page.waitForFunction(() => document.getElementById("sheet-evalformula-ref").textContent === "Sheet1!C1");
    assert.equal(await evalBox(page), "B1+1");
    await page.click("#btn-sheet-evalformula-in");
    await page.waitForFunction(() => document.getElementById("sheet-evalformula-ref").textContent === "Sheet1!B1");
    assert.equal(await evalBox(page), "A1*A2");
    await page.click("#btn-sheet-evalformula-out");
    await page.waitForFunction(() => document.getElementById("sheet-evalformula-ref").textContent === "Sheet1!C1");
    assert.equal(await evalBox(page), "6+1", "B1 came to 2*3 inside C1");
    await page.click("#btn-sheet-evalformula-out");
    await page.waitForFunction(() => document.getElementById("sheet-evalformula-ref").textContent === "Sheet1!D1");
    assert.match(await evalBox(page), /^IF\(TRUE,7\*2,"small"\)$|^IF\(5>4,7\*2,"small"\)$|^IF\(TRUE,7\*2/, "C1 came to 7 inside the IF");
    await page.click("#sheet-evalformula-dialog [data-dialog-close]");
    assert.equal(await cellText(page, "D1"), "14", "the sheet is as it was");
    assert.equal(await page.evaluate(() => document.querySelector('#pane-sheet td[data-cell="XFD1000000"]')), null);
  }],

  ["수식 계산 shows an error value as the answer and refuses a formula it cannot split (PD-454)", async (page) => {
    await fill(page, [["A1", "0"], ["B1", "=1/A1"], ["C1", "=SUM(A1:A1 A1:A1)"]]);
    await waitText(page, "B1", "#DIV/0!");
    await page.click(td("B1"));
    await menu(page, "formula-eval");
    await page.waitForSelector("#sheet-evalformula-dialog[open]");
    await pressEval(page, "#btn-sheet-evalformula-step", "1/A1");
    assert.equal(await evalBox(page), "1/0");
    await pressEval(page, "#btn-sheet-evalformula-step", "1/0");
    assert.equal(await evalBox(page), "#DIV/0!");
    await page.click("#sheet-evalformula-dialog [data-dialog-close]");
    await page.click(td("C1"));
    await menu(page, "formula-eval");
    await page.waitForFunction(() => document.getElementById("status-command-feedback").textContent === "이 수식은 단계별로 계산할 수 없음");
    assert.equal(await page.evaluate(() => document.getElementById("sheet-evalformula-dialog").open), false);
  }],

  ["수식 > 오류 검사 goes round the cells with an error, ignores one and hands one to the formula bar (PD-454)", async (page) => {
    await fill(page, [["A1", "0"], ["B1", "=1/A1"], ["B3", "=NA()"], ["B4", "=A1+1"]]);
    await waitText(page, "B3", "#N/A");
    await page.click(td("A1"));
    await menu(page, "error-check");
    await page.waitForSelector("#sheet-errcheck-dialog[open]");
    assert.equal(await page.textContent("#sheet-errcheck-cell"), "셀 B1");
    assert.equal(await page.textContent("#sheet-errcheck-kind"), "#DIV/0!");
    assert.ok((await page.textContent("#sheet-errcheck-explain")).length > 5);
    await page.click("#btn-sheet-errcheck-next");
    assert.equal(await page.textContent("#sheet-errcheck-cell"), "셀 B3");
    assert.equal(await page.textContent("#sheet-errcheck-kind"), "#N/A");
    assert.equal(await page.textContent("#active-cell-ref"), "B3", "the cell is selected behind the dialog");
    await page.click("#btn-sheet-errcheck-ignore");
    assert.equal(await page.textContent("#sheet-errcheck-cell"), "셀 B1", "B3 is ignored, B1 is the only one left");
    await page.click("#btn-sheet-errcheck-edit");
    await page.waitForFunction(() => !document.getElementById("sheet-errcheck-dialog").open);
    assert.equal(await page.evaluate(() => document.activeElement?.id), "formula-input");
  }],

  ["수식 > 조사식 창 stays open beside the sheet and its values follow what is typed (PD-454)", async (page) => {
    await fill(page, [["A1", "5"], ["B1", "=A1*2"]]);
    await waitText(page, "B1", "10");
    await page.click(td("B1"));
    await menu(page, "watch-window");
    await page.waitForSelector("#sheet-watch-dialog[open]");
    await page.click("#btn-sheet-watch-add");
    await page.waitForSelector("#sheet-watch-add-dialog[open]");
    assert.equal(await page.inputValue("#sheet-watch-add-ref"), "Sheet1!B1");
    await page.fill("#sheet-watch-add-ref", "Sheet1!A1:B1");
    await page.click("#btn-sheet-watch-add-ok");
    await page.waitForFunction(() => document.querySelectorAll("#sheet-watch-list li").length === 2);
    const rows = () => page.evaluate(() => [...document.querySelectorAll("#sheet-watch-list li")].map((li) => [...li.children].map((s) => s.textContent)));
    assert.deepEqual((await rows()).map((r) => r.slice(1)), [["Sheet1", "", "A1", "5", ""], ["Sheet1", "", "B1", "10", "=A1*2"]]);
    // The window is not modal: the sheet takes the next typing, and the list follows within a refresh.
    await type(page, "A1", "8");
    await page.waitForFunction(() => [...document.querySelectorAll("#sheet-watch-list li")].map((li) => li.children[4].textContent).join() === "8,16");
    const box = await page.evaluate(() => {
      const r = document.getElementById("sheet-watch-dialog").getBoundingClientRect();
      return { right: r.right, left: r.left, top: r.top, width: innerWidth };
    });
    assert.ok(box.right <= box.width && box.left >= 0 && box.top >= 0, "the window is inside the screen");
    await page.click("#sheet-watch-list li:nth-child(2)");
    await page.click("#btn-sheet-watch-delete");
    await page.waitForFunction(() => document.querySelectorAll("#sheet-watch-list li").length === 1);
    assert.equal(await page.evaluate(() => document.getElementById("sheet-watch-dialog").open), true, "still open");
  }],

  ["홈 > 맞춤 > 병합하고 가운데 맞춤, 전체 병합: the cells span the range, the text is centered and the same item splits them again (PD-454)", async (page) => {
    await fill(page, [["A1", "left"], ["A3", "top"]]);
    await page.click(td("A1"));
    await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.press("Shift+ArrowDown");
    await menu(page, "merge-across");
    // A merged cell is an anchor that is as wide and tall as the range; the other cells of the range are covered.
    const size = (ref) => page.evaluate((sel) => {
      const el = document.querySelector(sel);
      const box = el.getBoundingClientRect();
      // The anchor paints over the cells it covers with the size the page keeps in --mw and --mh.
      const mw = parseFloat(el.style.getPropertyValue("--mw"));
      const mh = parseFloat(el.style.getPropertyValue("--mh"));
      return { anchor: el.classList.contains("merge-anchor"), cover: el.classList.contains("merge-cover"), width: Math.round(mw || box.width), height: Math.round(mh || box.height) };
    }, td(ref));
    await page.waitForFunction((sel) => document.querySelector(sel).classList.contains("merge-anchor"), td("A2"));
    const single = await size("D1");
    const a1 = await size("A1");
    assert.ok(a1.anchor && a1.width >= single.width * 3 - 3 && a1.height <= single.height + 1, `A1 spans A1:C1 and one row (${JSON.stringify([a1, single])})`);
    assert.equal((await size("B1")).cover, true);
    assert.equal(await cellText(page, "A1"), "left");
    await page.click(td("A3"));
    await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.press("Shift+ArrowDown");
    await menu(page, "merge-center");
    await page.waitForFunction((sel) => document.querySelector(sel).classList.contains("merge-anchor"), td("A3"));
    const a3 = await size("A3");
    assert.ok(a3.width >= single.width * 3 - 3 && a3.height >= single.height * 2 - 3, `A3 spans A3:C4 (${JSON.stringify([a3, single])})`);
    assert.equal(await page.evaluate((sel) => getComputedStyle(document.querySelector(sel)).textAlign, td("A3")), "center");
    assert.equal(await cellText(page, "A3"), "top");
    await menu(page, "merge-center");
    await page.waitForFunction((sel) => !document.querySelector(sel).classList.contains("merge-anchor"), td("A3"));
  }],
];
