// The board scene: shapes put on the canvas, moved by dragging, named by double click and typing, joined with the right-angle connector,
// and a chart card added beside them. The rich version (screenshots) draws a second row, a note and puts the chart lower right.
import { glide, press, sleep, typeKeys } from "./lib.mjs";

const FIRST_ROW = [
  { kind: "roundRect", label: "접수", left: 180, top: 120 },
  { kind: "diamond", label: "검토", left: 580, top: 100 },
  { kind: "roundRect", label: "승인", left: 980, top: 120 },
];
const SECOND_ROW = [
  { kind: "roundRect", label: "재고 확인", left: 180, top: 420 },
  { kind: "ellipse", label: "포장", left: 580, top: 420 },
  { kind: "roundRect", label: "출고", left: 980, top: 420 },
];

const cards = (page) => page.locator("#board-viewport .board-node");
const corner = async (page) => {
  const area = await page.locator("#board-viewport").boundingBox();
  return [area.x + area.width - 40, area.y + area.height - 40];
};

/** Puts a shape of `kind` on the canvas with the 도형 button, drags it to `left`, `top` (viewport px) and types its name. */
async function addShape(page, { kind, label, left, top }, pace) {
  await glide(page, "#board-shape-kind");
  await page.selectOption("#board-shape-kind", kind);
  await press(page, "#btn-board-add-shape");
  await sleep(300);
  const card = cards(page).last();
  const box = await card.boundingBox();
  const area = await page.locator("#board-viewport").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 12 });
  await sleep(150);
  await page.mouse.down();
  await page.mouse.move(area.x + left + box.width / 2, area.y + top + box.height / 2, { steps: 24 });
  await page.mouse.up();
  await sleep(250);
  await card.dblclick();
  await sleep(200);
  await page.keyboard.press("Meta+a");
  await typeKeys(page, label, pace);
  await page.mouse.click(...(await corner(page)));
  await sleep(250);
}

/** The right-angle connector button, then one click on each card. */
async function connect(page, from, to) {
  await press(page, "#btn-board-connect-ortho");
  await press(page, cards(page).nth(from));
  await sleep(200);
  await press(page, cards(page).nth(to));
  await sleep(300);
}

/** A text card from the 텍스트 button, dragged to `left`, `top` and filled with `text`. */
async function addNote(page, text, left, top, pace) {
  await press(page, "#btn-board-add-text");
  await sleep(300);
  const card = cards(page).last();
  const box = await card.boundingBox();
  const area = await page.locator("#board-viewport").boundingBox();
  await page.mouse.move(box.x + 20, box.y + 14, { steps: 10 });
  await sleep(150);
  await page.mouse.down();
  await page.mouse.move(area.x + left + 20, area.y + top + 14, { steps: 24 });
  await page.mouse.up();
  await sleep(250);
  await card.dblclick();
  await sleep(200);
  await page.keyboard.press("Meta+a");
  await typeKeys(page, text, pace);
  await page.mouse.click(...(await corner(page)));
  await sleep(250);
}

async function addChart(page, left, top) {
  await press(page, "#btn-board-select");
  await press(page, "#btn-board-add-chart");
  await sleep(300);
  const area = await page.locator("#board-viewport").boundingBox();
  const box = await cards(page).last().boundingBox();
  await page.mouse.move(box.x + 30, box.y + 14, { steps: 10 });
  await sleep(150);
  await page.mouse.down();
  await page.mouse.move(area.x + left, area.y + top, { steps: 24 });
  await page.mouse.up();
  await page.mouse.click(...(await corner(page)));
  await sleep(500);
}

export async function drawFlow(page, pace, { rich = false } = {}) {
  for (const step of FIRST_ROW) await addShape(page, step, pace);
  await connect(page, 0, 1);
  await connect(page, 1, 2);
  if (rich) {
    for (const step of SECOND_ROW) await addShape(page, step, pace);
    await connect(page, 3, 4);
    await connect(page, 4, 5);
    await addNote(page, "승인된 주문은 영업일 2일 안에 출고합니다", 180, 290, pace);
  }
  await press(page, "#btn-board-select");
  await addChart(page, rich ? 1190 : 560, rich ? 110 : 340);
}
