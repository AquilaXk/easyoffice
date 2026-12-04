// The screenshots: one scene per module, taken in the light and the dark scheme at 1600x1000 CSS px and device scale factor 2, then cut to
// the part of the window that holds the content (every cut is 16:10 and 1280 px wide, plus an 800 px WebP for tiles and narrow screens).
// Every scene builds its content with the real controls of the app (see the scene files); nothing is drawn onto the page.
import fs from "node:fs";
import path from "node:path";
import { FULL_TABLE, insertChart, sumAndFill, typeTable } from "./sheet-scene.mjs";
import { addReportChart, openReport } from "./doc-scene.mjs";
import { richDeck } from "./slide-scene.mjs";
import { drawFlow } from "./board-scene.mjs";
import { openSample, showContentPage } from "./hwp-scene.mjs";
import { READY, SHOT, finish, glide, openModule, press, sleep, typeKeys } from "./lib.mjs";
import { REPO } from "../webkit-dom/support.mjs";

const SAMPLES = path.join(REPO, "docs/media-src");
const PACE = 0;
/** Device scale factor of the captures; the crop rectangles below are in CSS px. */
export const SCALE = 2;

/** The PDF the PDF screen opens: the sample report converted by the app's own converter (the page offers the result as a download). Returns its path. */
export async function exportSamplePdf(session, dir) {
  const run = await openModule(session, { module: "CONV", scheme: "light", viewport: SHOT, waitFor: READY.CONV });
  const { page } = run;
  await page.setInputFiles("#conv-source-file", path.join(SAMPLES, "quarter-report.md"));
  await page.selectOption("#conv-dst-fmt", "pdf");
  const download = page.waitForEvent("download");
  await press(page, "#btn-run-convert");
  const file = path.join(dir, "quarter-report.pdf");
  await (await download).saveAs(file);
  await finish(run);
  return file;
}

const doc = async (page) => {
  await openReport(page);
  await addReportChart(page, PACE);
};
const sheet = async (page) => {
  await typeTable(page, PACE, FULL_TABLE);
  await sumAndFill(page, PACE, FULL_TABLE);
  await insertChart(page, FULL_TABLE);
};
const hwp = async (page) => {
  await openSample(page);
  await showContentPage(page);
};

async function base(page) {
  await press(page, page.locator("button:visible", { hasText: /^\s*가져오기\s*$/ }));
  await page.waitForSelector("#base-import-file");
  await page.setInputFiles("#base-import-file", path.join(SAMPLES, "base-tasks.csv"));
  await page.waitForFunction(() => /준비됨/.test(document.querySelector(".base-dlg, dialog[open]")?.textContent || ""));
  await page.fill("#base-import-table-name", "작업 목록");
  await press(page, "#btn-base-import-apply");
  await page.waitForFunction(() => document.querySelectorAll("#pane-base tr.base-grid-row").length >= 20);
  await sleep(500);
}

/** The panel is opened with its button and a question is typed; nothing is sent (no model is connected), so the panel stays empty of answers. */
async function copilot(page) {
  await doc(page);
  await press(page, "#btn-copilot-toggle");
  await page.waitForSelector("#copilot-input");
  await press(page, "#copilot-input");
  await typeKeys(page, "2분기 보고서를 세 줄로 요약해 줘", 0);
  await sleep(400);
}

async function convert(page) {
  await page.setInputFiles("#conv-source-file", path.join(SAMPLES, "quarter-report.md"));
  await page.waitForFunction(() => /quarter-report/.test(document.getElementById("conv-source-name")?.textContent || ""));
  await glide(page, "#conv-dst-fmt");
  await page.selectOption("#conv-dst-fmt", "docx");
  await press(page, "#btn-run-convert");
  await page.waitForFunction(() => /\[OK\]/.test(document.getElementById("conv-result-box")?.textContent || ""));
  await sleep(300);
}

async function pdf(page, { pdfPath }) {
  await page.evaluate(() => { window.open = undefined; });
  await page.setInputFiles("#file-open-input", pdfPath);
  await page.waitForFunction(() => /열기 완료/.test(document.getElementById("status-command-feedback")?.textContent || ""));
  await sleep(1500);
}

/** The whole window. */
const FULL = { x: 0, y: 0, w: SHOT.width };

/** id, module, the scene and the cut (`x`, `y`, `w` in CSS px; the height follows from 16:10). `scene(page, context)` leaves the page ready. */
export const SHOTS = [
  { id: "home", module: "START", scene: async () => {}, crop: { x: 0, y: 0, w: 900 } },
  { id: "doc", module: "DOC", scene: doc, crop: { x: 0, y: 0, w: 1280 } },
  { id: "sheet", module: "SHEET", scene: sheet, crop: { x: 0, y: 0, w: 1280 } },
  { id: "slide", module: "SLIDE", scene: (page) => richDeck(page, PACE), crop: { x: 0, y: 0, w: 1520 } },
  { id: "pdf", module: "PDF", scene: pdf, crop: { x: 100, y: 0, w: 1200 } },
  { id: "hwp", module: "HWP", scene: hwp, crop: { x: 0, y: 0, w: 1280 } },
  { id: "base", module: "BASE", scene: base, crop: FULL },
  { id: "board", module: "BOARD", scene: (page) => drawFlow(page, PACE, { rich: true }), crop: FULL },
  { id: "copilot", module: "DOC", scene: copilot, crop: FULL },
  { id: "convert", module: "CONV", scene: convert, crop: { x: 300, y: 0, w: 1000 } },
];

/** One screenshot (raw PNG at 2x) of `shot` in `scheme`, written to `rawFile`. */
export async function takeShot(session, shot, scheme, rawFile, context) {
  const run = await openModule(session, { module: shot.module, scheme, viewport: SHOT, scale: SCALE, waitFor: READY[shot.module] });
  try {
    await shot.scene(run.page, context);
    await run.page.mouse.move(SHOT.width - 3, SHOT.height / 2);
    await sleep(500);
    fs.mkdirSync(path.dirname(rawFile), { recursive: true });
    await run.page.screenshot({ path: rawFile });
  } finally {
    await finish(run);
  }
}
