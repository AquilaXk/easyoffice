// The document scene: a title, a paragraph, a heading and a list typed into the editor, then formatted with the real buttons and boxes
// of the toolbar. (On macOS Home and End move the view, so the line keys are Cmd+Arrow.)
import path from "node:path";
import { REPO } from "../webkit-dom/support.mjs";
import { chooseMenu, glide, press, sleep, typeKeys } from "./lib.mjs";

const EDITOR = "#doc-editor";
export const REPORT_SAMPLE = path.join(REPO, "docs/media-src/quarter-report.md");
const TITLE = "2분기 제품 판매 보고";
const BODY = "2분기에는 노트와 파일의 판매가 늘었고, 클립은 소폭 줄었습니다. 전체 판매량은 직전 분기보다 약 8% 늘었습니다.";
const HEADING = "다음 분기 계획";
const ITEMS = ["노트 재고를 20% 늘립니다.", "클립은 묶음 상품으로 바꿉니다.", "월말에 판매 현황을 다시 점검합니다."];

const line = (page) => (key) => page.keyboard.press(key);

/** Picks a style of the style box: the pointer goes to the box, the choice is made as a keyboard user would. */
async function pickStyle(page, value) {
  await glide(page, "#doc-style-select");
  await sleep(200);
  await page.selectOption("#doc-style-select", value);
  await sleep(300);
}

/** Puts the caret into the paragraph that holds `text` with a click. */
async function clickInto(page, text) {
  await press(page, page.locator(`${EDITOR} :is(p, h1, h2, li)`, { hasText: text }), { dx: -20 });
}

/** The report sample (docs/media-src/quarter-report.md) opened through the page's own file input, as 파일 > 열기 does; the page opens it in place. */
export async function openReport(page) {
  await page.evaluate(() => { window.open = undefined; });
  await page.setInputFiles("#file-open-input", REPORT_SAMPLE);
  await page.waitForFunction(() => /열기 완료/.test(document.getElementById("status-command-feedback")?.textContent || ""), undefined, { timeout: 20000 });
  await sleep(800);
}

/** A column chart below the introduction: the caret goes to the end of that paragraph and 삽입 > 차트 is filled in. */
export async function addReportChart(page, pace) {
  await clickInto(page, "아래에 제품별");
  await page.keyboard.press("Alt+ArrowDown");
  await chooseMenu(page, "삽입", "차트");
  await page.waitForSelector("#doc-chart-dialog[open]");
  await sleep(400);
  await press(page, "#doc-chart-title-input");
  await page.fill("#doc-chart-title-input", "");
  await typeKeys(page, "제품별 분기 판매량", pace);
  await page.fill("#doc-chart-categories", "노트, 펜, 클립, 파일, 스테이플러");
  await page.fill("#doc-chart-series", "1분기: 120, 80, 60, 95, 40\n2분기: 135, 95, 55, 100, 46");
  await sleep(300);
  await press(page, "#btn-doc-chart-ok");
  await page.waitForFunction(() => !document.getElementById("doc-chart-dialog").open);
  await sleep(700);
}

export async function writeReport(page, pace) {
  const key = line(page);
  await press(page, EDITOR);
  for (const text of [TITLE, BODY, HEADING]) {
    await typeKeys(page, text, pace);
    await key("Enter");
  }
  for (const [index, item] of ITEMS.entries()) {
    await typeKeys(page, item, pace);
    if (index < ITEMS.length - 1) await key("Enter");
  }
  await sleep(300);
  // The three items become a bulleted list: they are selected from the last line up to the start of the first.
  await key("Shift+ArrowUp");
  await key("Shift+ArrowUp");
  await key("Meta+Shift+ArrowLeft");
  await press(page, '[data-studio-cmd="para-bullet"]');
  await sleep(300);
  await clickInto(page, HEADING);
  await pickStyle(page, "제목 2");
  await clickInto(page, TITLE);
  await pickStyle(page, "제목 1");
  await press(page, "#btn-align-center");
  // The last words of the paragraph in bold.
  await clickInto(page, "전체 판매량");
  await key("Meta+ArrowRight");
  await key("Alt+Shift+ArrowLeft");
  await key("Alt+Shift+ArrowLeft");
  await press(page, "#btn-stylebar-bold");
  await sleep(500);
}
