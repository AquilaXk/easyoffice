// The sheet scene: a quarterly table typed cell by cell, a row of SUM formulas filled right with the fill handle, and a column chart inserted
// from the 삽입 menu. `pace` is the delay of a key (0 for screenshots, a human pace for clips). The clips type SHORT_TABLE (they have seconds
// to fill); the screenshots type FULL_TABLE so the grid is filled.
import { cell, chooseMenu, press, sleep, typeKeys } from "./lib.mjs";

const HEADER = ["제품", "1분기", "2분기", "3분기", "4분기"];
export const SHORT_TABLE = [
  HEADER,
  ["노트", "120", "135", "150", "170"],
  ["펜", "80", "95", "90", "110"],
  ["클립", "60", "55", "70", "65"],
  ["파일", "95", "100", "115", "130"],
];
export const FULL_TABLE = [
  ...SHORT_TABLE,
  ["스테이플러", "40", "46", "52", "58"],
  ["테이프", "70", "66", "72", "81"],
  ["가위", "35", "38", "36", "44"],
  ["풀", "52", "49", "57", "60"],
  ["형광펜", "64", "75", "80", "92"],
  ["메모지", "110", "118", "126", "140"],
];

/** Types the table from A1: Tab between the cells, Enter at the end of a row. */
export async function typeTable(page, pace, table = SHORT_TABLE) {
  await press(page, cell(page, "A1"));
  for (const row of table) {
    for (const value of row) {
      await typeKeys(page, value, pace);
      await page.keyboard.press("Tab");
    }
    await page.keyboard.press("Enter");
  }
}

/** A row of totals under the table: `합계` in column A, `=SUM(B2:B<n>)` in B, then the fill handle dragged right to E. */
export async function sumAndFill(page, pace, table = SHORT_TABLE) {
  const last = table.length;
  const total = last + 1;
  const expected = String(table.slice(1).reduce((sum, row) => sum + Number(row[4]), 0));
  await press(page, cell(page, `A${total}`));
  await typeKeys(page, "합계", pace);
  await page.keyboard.press("Tab");
  await typeKeys(page, `=SUM(B2:B${last})`, pace);
  await page.keyboard.press("Enter");
  await press(page, cell(page, `B${total}`));
  const handle = await page.locator(".sheet-fill-handle").first().boundingBox();
  await page.mouse.move(handle.x + handle.width / 2, handle.y + handle.height / 2, { steps: 8 });
  await sleep(200);
  await page.mouse.down();
  const end = await cell(page, `E${total}`).boundingBox();
  await page.mouse.move(end.x + end.width / 2, end.y + end.height / 2, { steps: 16 });
  await page.mouse.up();
  await page.waitForFunction(([ref, value]) => document.querySelector(`#pane-sheet td[data-cell="${ref}"]`)?.textContent === value, [`E${total}`, expected]);
}

/** Drags over the table, opens 삽입 > 차트, titles the chart and confirms. */
export async function insertChart(page, table = SHORT_TABLE) {
  const first = await cell(page, "A1").boundingBox();
  const end = await cell(page, `E${table.length}`).boundingBox();
  await page.mouse.move(first.x + first.width / 2, first.y + first.height / 2, { steps: 12 });
  await sleep(150);
  await page.mouse.down();
  await page.mouse.move(end.x + end.width / 2, end.y + end.height / 2, { steps: 20 });
  await page.mouse.up();
  await chooseMenu(page, "삽입", "차트");
  await page.waitForSelector("#sheet-chart-dialog[open]");
  await sleep(500);
  await press(page, "#sheet-chart-heading");
  await typeKeys(page, "분기별 판매량", 60);
  await sleep(300);
  await press(page, "#btn-sheet-chart-ok");
  await page.waitForSelector(".sheet-chart-card");
  await sleep(600);
}
