// The Hangul scene: a sample document of the pinned rhwp checkout (placeholder text only) opened with 파일 > 열기 in the embedded editor, and a few
// words typed into its title line. The editor is a frame of its own, so its menu is reached through the frame.
import path from "node:path";
import { REPO } from "../webkit-dom/support.mjs";
import { press, sleep, typeKeys } from "./lib.mjs";

export const HWP_SAMPLE = path.join(REPO, "third_party/rhwp/rhwp-studio/public/samples/biz_plan.hwp");
const READY_MS = 40000;

export const waitHwpReady = (page) => page.waitForFunction(() => document.querySelector(".hwp-host-status")?.hidden === true, undefined, { timeout: READY_MS });

/** 파일 > 열기 with the real pointer; the picker the page asks for is answered with the sample. */
export async function openSample(page) {
  await waitHwpReady(page);
  // The page is a managed window: it opens a file in a new window. A recording follows one page, so the picker opens it in place (as scripts/webkit-dom/hwp.mjs does).
  await page.evaluate(() => { window.open = undefined; });
  const studio = page.frameLocator("#hwp-frame");
  await press(page, studio.locator('.menu-item[data-menu="file"] .menu-title'));
  await sleep(300);
  const picked = page.waitForEvent("filechooser", { timeout: 8000 });
  await press(page, studio.locator('.menu-item[data-menu="file"] .md-item', { hasText: /^열기/ }));
  await (await picked).setFiles(HWP_SAMPLE);
  await page.waitForFunction(() => /열기 완료/.test(document.getElementById("status-command-feedback")?.textContent || ""), undefined, { timeout: READY_MS });
  await sleep(2200);
}

/** The screenshots show the sample's third page (its text and numbered items) instead of the mostly empty cover; a page is 1150 px of scrolling. */
export async function showContentPage(page) {
  await page.mouse.move(page.viewportSize().width / 2, 500);
  for (let i = 0; i < 2; i += 1) {
    await page.mouse.wheel(0, 1150);
    await sleep(1200);
  }
}

/** A click just right of the title line's last word (the page is centred in the frame; the line sits 345 px from the top at every size) and a few typed words. */
export async function editTitle(page, pace) {
  const x = page.viewportSize().width / 2 + 160;
  const y = 345;
  await page.mouse.move(x, y, { steps: 20 });
  await sleep(200);
  await page.mouse.down();
  await page.mouse.up();
  await sleep(300);
  await typeKeys(page, " 2단계", Math.max(pace, 90));
  await sleep(600);
}
