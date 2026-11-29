// Scroll frames of a sheet with 10,000 sparklines against the same sheet with none, in a real browser (PD-406):
//   EO_APP=... EO_PW_DIR=... PLAYWRIGHT_BROWSERS_PATH=... node scripts/bench-sheet-sparklines.mjs [rows] [runs]
// The sheet holds `rows` lines of 8 numbers (A:H); the sparkline run adds one line sparkline per row in column J. The viewport is scrolled
// by a step per animation frame from the top to near the last row, and the gaps between frames, the time of the grid's cell painting
// (`paintTd` of the sparkline painter) and the cells with a picture in the page at the end are reported. Only the cells in view are drawn.
import { findEngine, loadPlaywright, startEngine, paste } from "./webkit-dom/support.mjs";

const ROWS = Number(process.argv[2] || 10000);
const RUNS = Number(process.argv[3] || 3);
const STEP_ROWS = 30;

const tsv = Array.from({ length: ROWS }, (_, r) => Array.from({ length: 8 }, (_, c) => ((r * 7 + c * 13) % 23) - 5).join("\t")).join("\n");
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];

async function scrollRun(page, withSparklines) {
  return page.evaluate(
    async ({ rows, step, withSparklines: on }) => {
      const spark = window.__EASYOFFICE_SHEET_SPARK__;
      const viewport = document.getElementById("sheet-viewport");
      viewport.scrollTop = 0;
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      let paintMs = 0;
      let painted = 0;
      const original = spark.paintTd;
      spark.paintTd = (td, sheet) => {
        const t = performance.now();
        original(td, sheet);
        paintMs += performance.now() - t;
        painted += 1;
      };
      const gaps = [];
      const rowHeight = 22;
      const last = (rows - 60) * rowHeight;
      await new Promise((resolve) => {
        let previous = performance.now();
        const frame = (now) => {
          gaps.push(now - previous);
          previous = now;
          if (viewport.scrollTop >= last) return resolve();
          viewport.scrollTop += step * rowHeight;
          requestAnimationFrame(frame);
        };
        requestAnimationFrame(frame);
      });
      spark.paintTd = original;
      return { gaps: gaps.slice(1), paintMs, painted, inPage: document.querySelectorAll("#pane-sheet td[data-spark]").length, cells: document.querySelectorAll("#pane-sheet td").length, on };
    },
    { rows: ROWS, step: STEP_ROWS, withSparklines }
  );
}

const stats = (runs) => {
  const gaps = runs.flatMap((r) => r.gaps);
  const sorted = [...gaps].sort((a, b) => a - b);
  const at = (p) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * p))];
  return {
    frames: median(runs.map((r) => r.gaps.length)),
    meanMs: +(gaps.reduce((a, b) => a + b, 0) / gaps.length).toFixed(2),
    p50Ms: +at(0.5).toFixed(2),
    p95Ms: +at(0.95).toFixed(2),
    maxMs: +sorted[sorted.length - 1].toFixed(2),
    over25ms: median(runs.map((r) => r.gaps.filter((g) => g > 25).length)),
    sparkPaintMs: +median(runs.map((r) => r.paintMs)).toFixed(2),
    sparkPaintCalls: median(runs.map((r) => r.painted)),
    spriteCellsInPage: median(runs.map((r) => r.inPage)),
    tdsInPage: median(runs.map((r) => r.cells)),
  };
};

const playwright = loadPlaywright();
const engine = await startEngine(findEngine());
const browser = await playwright.webkit.launch();
try {
  const context = await browser.newContext({ viewport: { width: 1100, height: 700 } });
  const page = await context.newPage();
  page.setDefaultTimeout(120000);
  await page.goto(`http://127.0.0.1:${engine.port}/?module=SHEET&win=bench-spark`);
  await page.waitForSelector("#pane-sheet td[data-cell]");
  await page.click('#pane-sheet td[data-cell="A1"]');
  await paste(page, { "text/plain": tsv });
  await page.waitForFunction((rows) => {
    const vp = document.getElementById("sheet-viewport");
    vp.scrollTop = (rows - 30) * 22;
    return Boolean(document.querySelector(`#pane-sheet td[data-cell="H${rows}"]`)?.textContent);
  }, ROWS, { polling: 500 });
  const result = {};
  const plain = [];
  for (let i = 0; i < RUNS; i += 1) plain.push(await scrollRun(page, false));
  result.without = stats(plain);
  await page.evaluate((rows) => {
    const items = Array.from({ length: rows }, (_, i) => [`Sheet1!A${i + 1}:H${i + 1}`, `J${i + 1}`]);
    const group = { kind: "line", weight: 0.75, empty: "zero", markers: true, high: true, colors: ["376092", "d00000", "000000", "d00000", "d00000", "d00000", "d00000", "d00000"], items };
    window.__EASYOFFICE_SHEET_LAYOUT__.setSparklines("Sheet1", { groups: [group], kept: [], rejected: 0 });
    document.getElementById("sheet-viewport").scrollTop = 0;
  }, ROWS);
  await page.waitForTimeout(500);
  const withSparks = [];
  for (let i = 0; i < RUNS; i += 1) withSparks.push(await scrollRun(page, true));
  result.with = stats(withSparks);
  console.log(JSON.stringify({ rows: ROWS, sparklines: ROWS, step: `${STEP_ROWS} rows per frame`, runs: RUNS, ...result }, null, 2));
} finally {
  await browser.close();
  await engine.stop();
}
