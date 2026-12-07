// Real WebKit DOM checks for Stage 4 remaining 7 sheet features (PD-470):
// Page Layout view, Page Background, Equation insertion, Workbook Theme, Pivot Chart,
// Forecast Sheet (live FORECAST.ETS engine), and Data Analysis (live Analysis ToolPak IPC).
import assert from "node:assert/strict";

const TINY_PNG_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";
const SAMPLE_OMML =
  "<m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath>";

const sheetAct = (page, act) =>
  page.evaluate((a) => {
    const el = document.querySelector(`[data-sheet-act="${a}"]`);
    if (!el) throw new Error(`missing [data-sheet-act="${a}"]`);
    el.click();
  }, act);

async function typeCell(page, ref, text) {
  await page.click(`#pane-sheet td[data-cell="${ref}"]`);
  await page.keyboard.press("Meta+a").catch(() => {});
  await page.keyboard.type(text);
  await page.keyboard.press("Enter");
}

export const sheetPd470Steps = [
  ["페이지 레이아웃 보기·배경·수식·테마: live WebKit DOM rendering and 1-step undo (PD-470)", async (page) => {
    // 1. Page Layout view
    await sheetAct(page, "view-page-layout");
    await page.waitForFunction(() => document.getElementById("pane-sheet")?.dataset.pageLayout === "on");
    const plBarHidden = await page.evaluate(() => document.getElementById("sheet-page-layout-bar").hidden);
    assert.equal(plBarHidden, false);
    await page.click("#btn-sheet-pl-normal");
    await page.waitForFunction(() => document.getElementById("pane-sheet")?.dataset.pageLayout === "");

    // 2. Page Background
    const bgOk = await page.evaluate(
      (b64) => window.__EASYOFFICE_SHEET_BG__.setBackground("Sheet1", { mime: "image/png", data: b64 }),
      TINY_PNG_B64
    );
    assert.equal(bgOk.ok, true);
    await page.waitForFunction(() => document.getElementById("sheet-bg-layer")?.hidden === false);
    await sheetAct(page, "page-background-clear");
    await page.waitForFunction(() => document.getElementById("sheet-bg-layer")?.hidden === true);

    // 3. Equation insertion (OMML -> MathML inside floating shape card)
    const eqRes = await page.evaluate(
      (omml) => window.__EASYOFFICE_SHEET_EQUATION__.insertEquationOmml(omml, "a/b"),
      SAMPLE_OMML
    );
    assert.equal(eqRes.ok, true);
    await page.waitForSelector('#sheet-shape-layer .sheet-shape-card[data-shape-math="1"] math');

    // 4. Workbook Theme (color + font + chart palette) + 1-step undo
    await sheetAct(page, "sheet-theme");
    await page.waitForSelector("#sheet-theme-dialog[open]");
    await page.selectOption("#sheet-theme-preset", "facet");
    await page.click("#btn-sheet-theme-ok");
    await page.waitForFunction(() => window.__EASYOFFICE_SHEET_TABLE_STYLE__.themeColors()[4] === "90c226");
    const fontAfter = await page.evaluate(() => window.__EASYOFFICE_SHEET_DEFAULT_FONT__.get()?.name);
    assert.equal(fontAfter, "Noto Sans KR");
    await page.evaluate(() => window.__EASYOFFICE_NATIVE_MENU__("edit:undo"));
    await page.waitForFunction(() => window.__EASYOFFICE_SHEET_TABLE_STYLE__.getTheme() === null);
  }],

  ["피벗 차트·예측 시트·데이터 분석: live Rust engine evaluation and charts in WebKit (PD-470)", async (page) => {
    // Seed clean 2-column dataset on Sheet1
    await typeCell(page, "A1", "월");
    await typeCell(page, "B1", "매출");
    await typeCell(page, "A2", "1");
    await typeCell(page, "B2", "100");
    await typeCell(page, "A3", "2");
    await typeCell(page, "B3", "120");
    await typeCell(page, "A4", "3");
    await typeCell(page, "B4", "140");
    await typeCell(page, "A5", "4");
    await typeCell(page, "B5", "160");

    // 5. Forecast Sheet -> real FORECAST.ETS engine evaluation
    await sheetAct(page, "forecast-sheet");
    await page.waitForSelector("#sheet-forecast-dialog[open]");
    await page.fill("#sheet-forecast-timeline", "A1:A5");
    await page.fill("#sheet-forecast-values", "B1:B5");
    await page.fill("#sheet-forecast-steps", "2");
    await page.check("#sheet-forecast-stats");
    await page.click("#btn-sheet-forecast-ok");
    await page.waitForFunction(() => {
      const c6 = document.querySelector('#pane-sheet td[data-cell="C6"]');
      return c6 && Number.isFinite(Number(c6.textContent)) && Number(c6.textContent) > 160;
    });
    await page.waitForSelector("#sheet-chart-layer .sheet-chart-card svg");

    // Switch back to Sheet1 and run Data Analysis (descriptive + regression with chartOutput + ANOVA sanitized sheet name)
    await page.click('.sheet-tab-btn[data-sheet-tab="Sheet1"]');
    await page.waitForFunction(() => document.querySelector('#pane-sheet td[data-cell="B2"]')?.textContent === "100");

    await sheetAct(page, "data-analysis");
    await page.waitForSelector("#sheet-analysis-dialog[open]");
    await page.selectOption("#sheet-analysis-tool", "descriptive");
    await page.fill("#sheet-analysis-input1", "B1:B5");
    await page.click("#btn-sheet-analysis-ok");
    await page.waitForFunction(() => {
      const b2 = document.querySelector('#pane-sheet td[data-cell="B2"]');
      return b2 && Math.abs(Number(b2.textContent) - 130) < 1e-6;
    });

    // Regression with chartOutput=true (2-range input) creates fitted line chart on live engine
    await page.click('.sheet-tab-btn[data-sheet-tab="Sheet1"]');
    await page.waitForFunction(() => document.querySelector('#pane-sheet td[data-cell="B2"]')?.textContent === "100");
    await sheetAct(page, "data-analysis");
    await page.waitForSelector("#sheet-analysis-dialog[open]");
    await page.selectOption("#sheet-analysis-tool", "regression");
    await page.fill("#sheet-analysis-input1", "B1:B5");
    await page.fill("#sheet-analysis-input2", "A1:A5");
    await page.check("#sheet-analysis-chart");
    await page.click("#btn-sheet-analysis-ok");
    await page.waitForSelector("#sheet-chart-layer .sheet-chart-card svg");

    // ANOVA (colon title) produces valid colon-free sheet tab name
    await page.click('.sheet-tab-btn[data-sheet-tab="Sheet1"]');
    await sheetAct(page, "data-analysis");
    await page.waitForSelector("#sheet-analysis-dialog[open]");
    await page.selectOption("#sheet-analysis-tool", "anovaSingle");
    await page.fill("#sheet-analysis-input1", "A1:B5");
    await page.click("#btn-sheet-analysis-ok");
    await page.waitForFunction(() => {
      const tabs = [...document.querySelectorAll(".sheet-tab-btn[data-sheet-tab]")].map((el) => el.dataset.sheetTab);
      return tabs.some((t) => t.startsWith("분산 분석") && !t.includes(":"));
    });

    // 6. Pivot Chart linked to a PivotTable
    await page.click('.sheet-tab-btn[data-sheet-tab="Sheet1"]');
    await page.evaluate(() => {
      window.__EASYOFFICE_SHEET_LAYOUT__.setPivots("Sheet1", [
        {
          name: "PivotTable1",
          cacheId: 1,
          sourceSheet: "Sheet1",
          sourceRange: "A1:B5",
          hasHeader: true,
          location: "A1:B5",
          fieldNames: ["월", "매출"],
          rowFields: [0],
          colFields: [],
          filterFields: [],
          valueFields: [{ col: 1, agg: "sum", label: "합계: 매출" }],
          filters: [],
          slicers: [],
        },
      ]);
    });
    await sheetAct(page, "insert-pivot-chart");
    await page.waitForSelector("#sheet-pivot-chart-dialog[open]");
    await page.click("#btn-sheet-pchart-ok");
    await page.waitForSelector('#sheet-chart-layer .sheet-pivot-chart-badge[data-pivot-source="PivotTable1"]');
  }],
];
