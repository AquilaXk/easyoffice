// The slide scene: a title and bullets typed into the layout's own zones, a column chart inserted from the 삽입 menu and, for the screenshots,
// two more slides added with the 새 슬라이드 button so the thumbnail list is filled too.
import { chooseMenu, glide, press, sleep, typeKeys } from "./lib.mjs";

const stage = (page) => page.locator("#slide-stage-box");
const SHORT_BULLETS = ["노트와 파일 판매 증가", "전체 판매량 약 8% 증가"];

/** A click inside the stage at a share of its width and height. */
async function clickStage(page, shareX, shareY) {
  const box = await stage(page).boundingBox();
  await page.mouse.move(box.x + box.width * shareX, box.y + box.height * shareY, { steps: 14 });
  await sleep(200);
  await page.mouse.down();
  await page.mouse.up();
  await sleep(250);
}

async function fillField(page, selector, value, pace) {
  await press(page, selector);
  await page.fill(selector, "");
  await typeKeys(page, value, pace);
}

/** The title zone is the top tenth of the stage; the body zone is the rest. */
async function typeSlide(page, pace, title, bullets) {
  await clickStage(page, 0.5, 0.05);
  await typeKeys(page, title, pace);
  await sleep(500);
  await clickStage(page, 0.3, 0.45);
  for (const [index, bullet] of bullets.entries()) {
    if (index > 0) await page.keyboard.press("Enter");
    await typeKeys(page, bullet, pace);
  }
  await sleep(300);
}

export async function writeSlide(page, pace, bullets = SHORT_BULLETS) {
  await glide(page, "#slide-layout-select");
  await page.selectOption("#slide-layout-select", "titleAndContent");
  await sleep(400);
  await typeSlide(page, pace, "2분기 판매 요약", bullets);
}

export async function insertSlideChart(page, pace) {
  await chooseMenu(page, "삽입", "차트");
  await page.waitForSelector("#slide-chart-dialog[open]");
  await sleep(400);
  await fillField(page, "#slide-chart-heading", "제품별 2분기 판매량", pace);
  await fillField(page, "#slide-chart-categories", "노트, 펜, 클립, 파일", pace);
  await press(page, "#slide-chart-series");
  await page.fill("#slide-chart-series", "");
  await typeKeys(page, "판매량: 135, 95, 55, 100", pace);
  await page.fill("#slide-chart-x", "500");
  await page.fill("#slide-chart-y", "200");
  await page.fill("#slide-chart-w", "420");
  await page.fill("#slide-chart-h", "260");
  await sleep(300);
  await press(page, "#slide-chart-dialog .dialog-btn-primary");
  await page.waitForFunction(() => !document.getElementById("slide-chart-dialog").open);
  await sleep(700);
}

/** The screenshot deck: the summary slide with four bullets and its chart, then two more slides; the first is selected again at the end. */
export async function richDeck(page, pace) {
  await writeSlide(page, pace, ["노트와 파일 판매 증가", "펜 신제품 출시 첫 달 반영", "클립은 대용량 상자로 이동", "전체 판매량 약 8% 증가"]);
  await insertSlideChart(page, pace);
  for (const [title, bullets] of [
    ["다음 분기 계획", ["노트 재고 20% 확대", "클립 묶음 상품 전환", "월말 판매 현황 점검", "파일 색상 두 가지 추가"]],
    ["일정", ["1월: 재고 확보", "2월: 묶음 상품 출시", "3월: 판매 결과 점검"]],
  ]) {
    await press(page, "#btn-add-slide");
    await sleep(500);
    await typeSlide(page, pace, title, bullets);
  }
  await press(page, page.locator("#slide-thumb-list .slide-thumb").first());
  await sleep(600);
}
