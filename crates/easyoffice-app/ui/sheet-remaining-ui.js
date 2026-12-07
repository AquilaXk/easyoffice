(function (host) {
  "use strict";

  // Thin facade bundling the 6 remaining sheet feature UIs (PD-470) so `sheet-structure.js` stays well
  // below the 1,000-line ceiling: page background, equation, workbook theme, pivot chart, forecast sheet,
  // data analysis, plus `#sheet-page-layout-bar` quick buttons.
  function createSheetRemainingUi(deps) {
    const { document, runAction } = deps;
    const bgUi = host.__EASYOFFICE_CREATE_SHEET_BG_UI__?.(deps) ?? null;
    const eqUi = host.__EASYOFFICE_CREATE_SHEET_EQUATION_UI__?.(deps) ?? null;
    const themeUi = host.__EASYOFFICE_CREATE_SHEET_THEME_UI__?.(deps) ?? null;
    const pivotChartUi = host.__EASYOFFICE_CREATE_SHEET_PIVOT_CHART_UI__?.(deps) ?? null;
    const forecastUi = host.__EASYOFFICE_CREATE_SHEET_FORECAST_UI__?.(deps) ?? null;
    const analysisUi = host.__EASYOFFICE_CREATE_SHEET_ANALYSIS_UI__?.(deps) ?? null;

    let bound = false;

    function bind() {
      if (bound) return;
      bound = true;
      bgUi?.bind();
      themeUi?.bind();
      pivotChartUi?.bind();
      forecastUi?.bind();
      analysisUi?.bind();
      document.getElementById("btn-sheet-pl-setup")?.addEventListener("click", () => void runAction?.("page-setup"));
      document.getElementById("btn-sheet-pl-normal")?.addEventListener("click", () => void runAction?.("view-normal"));
    }

    function syncLayers() {
      bgUi?.syncLayer();
    }

    const actions = {
      ...(bgUi?.actions || {}),
      ...(eqUi?.actions || {}),
      ...(themeUi?.actions || {}),
      ...(pivotChartUi?.actions || {}),
      ...(forecastUi?.actions || {}),
      ...(analysisUi?.actions || {}),
    };

    return { bind, syncLayers, actions };
  }

  host.__EASYOFFICE_CREATE_SHEET_REMAINING_UI__ = createSheetRemainingUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
