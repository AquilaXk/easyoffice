(function (host) {
  "use strict";

  // 삽입 ▸ 차트 ▸ 피벗 차트 & 피벗 테이블 분석 ▸ 도구 ▸ 피벗 차트 (PD-470).
  // Creates a `SheetChart` linked via `pivotSource` to an existing PivotTable (or creates a PivotTable
  // from the active data region first) and keeps linked charts synchronized whenever the pivot table's
  // output location/size changes on refresh, edit, or slicer filter.
  const DIALOG = "sheet-pivot-chart-dialog";
  const PIVOT_CHART_TYPES = Object.freeze([
    ["column", "묶은 세로 막대형"],
    ["bar", "묶은 가로 막대형"],
    ["line", "꺾은선형"],
    ["pie", "원형"],
    ["doughnut", "도넛형"],
    ["radar", "방사형"],
    ["combo", "콤보"],
  ]);
  const LEGENDS = Object.freeze([
    ["right", "오른쪽"],
    ["bottom", "아래쪽"],
    ["top", "위쪽"],
    ["none", "없음"],
  ]);

  function createSheetPivotChartUi(deps) {
    const {
      document,
      grid,
      sheetDataStore,
      getActiveSheetName,
      commitIfEditing,
      focusAnchor,
      snapshotDomSheetCells,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      kit,
      say,
    } = deps;

    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const svgApi = () => host.__EASYOFFICE_SHEET_CHART_SVG__;
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let syncing = false;
    let running = false;

    function isProtected(sheet, notify) {
      const guard = host.__EASYOFFICE_SHEET_PROTECT__;
      if (!guard?.isOn(sheet)) return false;
      if (notify) {
        guard.alertBlocked?.();
        say("보호된 시트에서는 피벗 차트를 삽입할 수 없습니다.");
      }
      return true;
    }

    function allPivots() {
      const out = [];
      const all = layoutApi.getAll();
      for (const sheet of Object.keys(all)) {
        for (const pivot of all[sheet]?.pivots || []) {
          out.push({ sheet, pivot });
        }
      }
      return out;
    }

    function pivotChartDataRange(pivotSheet, pivot) {
      const box = layoutApi.pivotBox(pivot);
      if (box.r2 < box.r1 || box.c2 < box.c1) return "";
      const q = utils.quoteFormulaSheetName(pivotSheet);
      // Exclude the grand-total bottom row when the pivot has at least 3 rows so category bars stay legible.
      const lastRow = box.r2 - box.r1 >= 2 ? box.r2 - 1 : box.r2;
      const a = "$" + refs.colName(box.c1) + "$" + box.r1;
      const b = "$" + refs.colName(box.c2) + "$" + lastRow;
      return `${q}!${a}:${b}`;
    }

    function syncLinkedCharts() {
      if (syncing) return;
      syncing = true;
      try {
        const pivotsByName = new Map();
        for (const item of allPivots()) {
          pivotsByName.set(item.pivot.name, item);
        }
        const all = layoutApi.getAll();
        for (const chartSheet of Object.keys(all)) {
          const charts = layoutApi.chartsOf(chartSheet);
          if (!charts.length) continue;
          let changed = false;
          const next = charts.map((chart) => {
            if (!chart.pivotSource) return chart;
            const found = pivotsByName.get(chart.pivotSource);
            if (!found) return chart;
            const targetRange = pivotChartDataRange(found.sheet, found.pivot);
            if (!targetRange || targetRange === chart.dataRange) return chart;
            changed = true;
            const updated = { ...chart, dataRange: targetRange };
            const series = svgApi()?.deriveChartSeries?.(updated, chartSheet, sheetDataStore) || [];
            if (series.length > 0) updated.series = series;
            else delete updated.series;
            return updated;
          });
          if (changed) layoutApi.setCharts(chartSheet, next);
        }
      } finally {
        syncing = false;
      }
    }

    function onPivotRenamed(oldName, newName) {
      if (!oldName || !newName || oldName === newName) return;
      const all = layoutApi.getAll();
      for (const chartSheet of Object.keys(all)) {
        const charts = layoutApi.chartsOf(chartSheet);
        if (!charts.some((c) => c.pivotSource === oldName)) continue;
        layoutApi.setCharts(
          chartSheet,
          charts.map((c) => (c.pivotSource === oldName ? { ...c, pivotSource: newName } : c))
        );
      }
    }

    function onPivotDeleted(pivotName) {
      if (!pivotName) return;
      const all = layoutApi.getAll();
      for (const chartSheet of Object.keys(all)) {
        const charts = layoutApi.chartsOf(chartSheet);
        if (!charts.some((c) => c.pivotSource === pivotName)) continue;
        layoutApi.setCharts(
          chartSheet,
          charts.map((c) => {
            if (c.pivotSource !== pivotName) return c;
            const copy = { ...c };
            delete copy.pivotSource;
            return copy;
          })
        );
      }
    }

    async function insertPivotChart({ pivotName, chartType, title, legend, switchRowCol }) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return { ok: false, error: "보호된 시트에서는 피벗 차트를 삽입할 수 없습니다." };
      const found = allPivots().find((p) => p.pivot.name === pivotName);
      if (!found) {
        return { ok: false, error: "연결할 피벗 테이블을 찾지 못했습니다." };
      }
      if (layoutApi.chartsOf(sheet).length >= layoutApi.MAX_CHARTS_PER_SHEET) {
        return { ok: false, error: "시트당 차트 수 한도(" + layoutApi.MAX_CHARTS_PER_SHEET + "개)를 초과했습니다." };
      }
      snapshotDomSheetCells?.();
      const dataRange = pivotChartDataRange(found.sheet, found.pivot);
      if (!dataRange) return { ok: false, error: "피벗 테이블 범위가 올바르지 않습니다." };
      let created = null;
      let limitError = "";
      await enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        if (isProtected(sheet, true)) {
          limitError = "보호된 시트에서는 피벗 차트를 삽입할 수 없습니다.";
          return;
        }
        const current = layoutApi.chartsOf(sheet);
        if (current.length >= layoutApi.MAX_CHARTS_PER_SHEET) {
          limitError = "시트당 차트 수 한도(" + layoutApi.MAX_CHARTS_PER_SHEET + "개)를 초과했습니다.";
          return;
        }
        const liveFound = allPivots().find((p) => p.pivot.name === pivotName);
        if (!liveFound) {
          limitError = "연결할 피벗 테이블을 찾지 못했습니다.";
          return;
        }
        const liveRange = pivotChartDataRange(liveFound.sheet, liveFound.pivot) || dataRange;
        const box = layoutApi.pivotBox(liveFound.pivot);
        const baseLeft = (liveFound.sheet === sheet ? grid.colLeft(Math.min(grid.MAX_COLS, box.c2 + 1)) : grid.colLeft(2)) + 16 + (current.length % 4) * 24;
        const baseTop = (liveFound.sheet === sheet ? grid.rowTop(box.r1) : grid.rowTop(2)) + 4 + (current.length % 4) * 20;
        const anchor = {
          ...grid.anchorAt(baseLeft, baseTop, 420, 260),
          left: baseLeft,
          top: baseTop,
          width: 420,
          height: 260,
          editAs: "twoCell",
        };
        try {
          created = svgApi().createChartModel({
            sheetName: sheet,
            sheetDataStore,
            existingCharts: current,
            spec: {
              chartType: chartType || "column",
              dataRange: liveRange,
              title: String(title || liveFound.pivot.name).trim().slice(0, 160),
              legend: legend || "right",
              switchRowCol: Boolean(switchRowCol),
            },
            anchorFromRect: () => anchor,
          });
        } catch (err) {
          limitError = err?.message || "피벗 차트를 삽입하지 못했습니다.";
          return;
        }
        created.pivotSource = liveFound.pivot.name;
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setCharts(sheet, [...current, created]);
        sheetHistory.commit(step);
      });
      if (limitError || !created) return { ok: false, error: limitError || "피벗 차트를 삽입하지 못했습니다." };
      say("피벗 차트 삽입");
      return { ok: true, chart: created };
    }

    function openDialogForPivot(preferredPivot = null) {
      ensureBound();
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const list = allPivots();
      if (list.length === 0) {
        say("피벗 테이블이 없습니다.");
        host.__EASYOFFICE_SHEET_PIVOT__?.openPivotDialog?.();
        return false;
      }
      kit.fillOptions(
        "sheet-pchart-source",
        list.map(({ sheet: sh, pivot }) => [pivot.name, `${pivot.name} (${sh}!${pivot.location})`])
      );
      kit.fillOptions("sheet-pchart-type", PIVOT_CHART_TYPES);
      kit.fillOptions("sheet-pchart-legend", LEGENDS);
      const active = preferredPivot || host.__EASYOFFICE_SHEET_PIVOT__?.pivotAtActive?.() || list[0].pivot;
      kit.setSelect("sheet-pchart-source", active.name);
      kit.setSelect("sheet-pchart-type", "column");
      kit.setSelect("sheet-pchart-legend", "right");
      kit.setVal("sheet-pchart-title", active.name);
      kit.setChecked("sheet-pchart-switch", false);
      kit.note("sheet-pchart-status", "");
      if (!kit.openDialog(DIALOG)) return false;
      $("btn-sheet-pchart-ok")?.focus?.();
      return true;
    }

    async function handleOk() {
      if (running) return;
      running = true;
      const okBtn = $("btn-sheet-pchart-ok");
      if (okBtn) okBtn.disabled = true;
      kit.note("sheet-pchart-status", "");
      try {
        const res = await insertPivotChart({
          pivotName: kit.val("sheet-pchart-source"),
          chartType: kit.val("sheet-pchart-type"),
          title: kit.val("sheet-pchart-title"),
          legend: kit.val("sheet-pchart-legend"),
          switchRowCol: kit.checked("sheet-pchart-switch"),
        });
        if (!res.ok) {
          kit.note("sheet-pchart-status", res.error || "피벗 차트를 삽입하지 못했습니다.");
          return;
        }
        kit.closeDialog(DIALOG);
        focusAnchor?.();
      } catch (err) {
        kit.note("sheet-pchart-status", err?.message || "피벗 차트를 삽입하지 못했습니다.");
      } finally {
        running = false;
        if (okBtn) okBtn.disabled = false;
      }
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      $("btn-sheet-pchart-ok")?.addEventListener("click", () => void handleOk());
      layoutApi.onChange(syncLinkedCharts);
    }

    const actions = {
      "insert-pivot-chart": () => Promise.resolve(openDialogForPivot(null)),
    };

    const api = { bind: ensureBound, actions, openDialogForPivot, insertPivotChart, syncLinkedCharts, onPivotRenamed, onPivotDeleted };
    host.__EASYOFFICE_SHEET_PIVOT_CHART__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_PIVOT_CHART_UI__ = createSheetPivotChartUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
