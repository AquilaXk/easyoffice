(function (host) {
  "use strict";

  // 데이터 ▸ 분석 ▸ 데이터 분석 (Analysis ToolPak, PD-470).
  // Dispatches all 12 statistical analysis tools to the Rust sheet engine (`whatIf` op `dataAnalysis`)
  // and writes the resulting table (plus optional chart) to a new worksheet or target range in one undo step.
  const DIALOG = "sheet-analysis-dialog";

  const TOOLS = Object.freeze([
    { id: "descriptive", label: "기술 통계법", needs2: false, hasGroup: true, hasAlpha: false, hasConf: true, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: false },
    { id: "anovaSingle", label: "분산 분석: 일원 배치법", needs2: false, hasGroup: true, hasAlpha: true, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: false },
    { id: "correlation", label: "상관 분석", needs2: false, hasGroup: true, hasAlpha: false, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: false },
    { id: "covariance", label: "공분산", needs2: false, hasGroup: true, hasAlpha: false, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: false },
    { id: "regression", label: "회귀 분석", needs2: true, label1: "Y 입력 범위:", label2: "X 입력 범위:", hasGroup: false, hasAlpha: true, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: true },
    { id: "histogram", label: "히스토그램", needs2: true, label1: "입력 범위:", label2: "계급 구간:", hasGroup: false, hasAlpha: false, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: true },
    { id: "movingAverage", label: "이동 평균", needs2: false, hasGroup: false, hasAlpha: false, hasConf: false, hasInterval: true, hasDamp: false, hasMeanDiff: false, hasChart: true },
    { id: "exponentialSmoothing", label: "지수 평활법", needs2: false, hasGroup: false, hasAlpha: false, hasConf: false, hasInterval: false, hasDamp: true, hasMeanDiff: false, hasChart: true },
    { id: "tTestEqual", label: "t-검정: 등분산 가정 두 집단", needs2: true, label1: "변수 1 입력 범위:", label2: "변수 2 입력 범위:", hasGroup: false, hasAlpha: true, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: true, hasChart: false },
    { id: "tTestUnequal", label: "t-검정: 이분산 가정 두 집단", needs2: true, label1: "변수 1 입력 범위:", label2: "변수 2 입력 범위:", hasGroup: false, hasAlpha: true, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: true, hasChart: false },
    { id: "tTestPaired", label: "t-검정: 쌍체 비교", needs2: true, label1: "변수 1 입력 범위:", label2: "변수 2 입력 범위:", hasGroup: false, hasAlpha: true, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: true, hasChart: false },
    { id: "fTest", label: "F-검정: 분산에 대한 두 집단", needs2: true, label1: "변수 1 입력 범위:", label2: "변수 2 입력 범위:", hasGroup: false, hasAlpha: true, hasConf: false, hasInterval: false, hasDamp: false, hasMeanDiff: false, hasChart: false },
  ]);

  const GROUP_OPTIONS = Object.freeze([
    ["columns", "열"],
    ["rows", "행"],
  ]);
  const OUTPUT_OPTIONS = Object.freeze([
    ["newSheet", "새 워크시트"],
    ["range", "출력 범위"],
  ]);

  function createSheetAnalysisUi(deps) {
    const {
      document,
      grid,
      sheetDataStore,
      sheetRowCounts,
      getActiveSheetName,
      getRange,
      commitIfEditing,
      focusAnchor,
      snapshotDomSheetCells,
      refreshWindowFromModel,
      switchSheet,
      recalculateActiveSheetFormulas,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      engine,
      kit,
      say,
    } = deps;

    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const tabNames = () => host.__EASYOFFICE_SHEET_TAB_NAMES__;
    const chartData = () => host.__EASYOFFICE_SHEET_CHART_DATA__;
    const chartSvg = () => host.__EASYOFFICE_SHEET_CHART_SVG__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let running = false;

    const toolMeta = (id) => TOOLS.find((t) => t.id === id) || TOOLS[0];

    function nextSheetName(base) {
      const names = Object.keys(sheetDataStore);
      const api = tabNames();
      if (api?.uniqueName) return api.uniqueName(base, names);
      return "분석 결과";
    }

    function syncFields() {
      const meta = toolMeta(kit.val("sheet-analysis-tool"));
      const l1 = $("sheet-analysis-input1-label");
      const l2 = $("sheet-analysis-input2-label");
      if (l1) l1.textContent = meta.label1 || "입력 범위:";
      if (l2) l2.textContent = meta.label2 || "입력 범위 2:";
      const toggle = (id, show) => {
        const el = $(id);
        if (el) el.hidden = !show;
      };
      toggle("sheet-analysis-row-input2", meta.needs2);
      toggle("sheet-analysis-row-group", meta.hasGroup);
      toggle("sheet-analysis-row-alpha", meta.hasAlpha);
      toggle("sheet-analysis-row-conf", meta.hasConf);
      toggle("sheet-analysis-row-interval", meta.hasInterval);
      toggle("sheet-analysis-row-damping", meta.hasDamp);
      toggle("sheet-analysis-row-meandiff", meta.hasMeanDiff);
      toggle("sheet-analysis-row-chart", meta.hasChart);
      const outMode = kit.val("sheet-analysis-output-mode");
      toggle("sheet-analysis-row-outrange", outMode === "range");
    }

    function buildOutputCells(rows, startRow, startCol) {
      const cells = {};
      let maxRow = startRow;
      let maxCol = startCol;
      for (let r = 0; r < rows.length; r += 1) {
        const row = rows[r];
        if (!Array.isArray(row)) continue;
        const rr = startRow + r;
        if (rr > grid.MAX_ROWS) break;
        if (rr > maxRow) maxRow = rr;
        for (let c = 0; c < row.length; c += 1) {
          const raw = row[c];
          if (raw === null || raw === undefined || raw === "") continue;
          const cc = startCol + c;
          if (cc > grid.MAX_COLS) break;
          if (cc > maxCol) maxCol = cc;
          const ref = refs.refOf(rr, cc);
          let entry;
          if (typeof raw === "object") {
            if (typeof raw.h === "string") entry = { value: raw.h, style: { bold: true } };
            else if (typeof raw.t === "string") entry = { value: raw.t };
            else if (typeof raw.n === "number" && Number.isFinite(raw.n)) entry = { value: String(raw.n) };
            else continue;
          } else {
            entry = { value: String(raw) };
            if (r === 0) entry.style = { bold: true };
          }
          cells[ref] = entry;
        }
      }
      return { cells, maxRow, maxCol };
    }

    function maybeCreateChart(targetSheet, answer, startRow, startCol, maxCol) {
      const hint = answer?.chartHint;
      if (!hint || typeof hint !== "object") return null;
      const r1 = startRow + Math.max(0, Math.trunc(Number(hint.r1) || 0));
      const r2 = Math.min(grid.MAX_ROWS, startRow + Math.max(0, Math.trunc(Number(hint.r2) || 0)));
      const c1 = startCol + Math.max(0, Math.trunc(Number(hint.c1) || 0));
      const c2 = Math.min(grid.MAX_COLS, startCol + Math.max(0, Math.trunc(Number(hint.c2) || 0)));
      if (r1 > grid.MAX_ROWS || c1 > grid.MAX_COLS || r2 <= r1 || c2 <= c1) return null;
      const existing = layoutApi.chartsOf(targetSheet);
      if (existing.length >= layoutApi.MAX_CHARTS_PER_SHEET) return null;
      const chartLeft = grid.colLeft(Math.min(grid.MAX_COLS, maxCol + 2));
      const chartTop = grid.rowTop(startRow);
      try {
        return chartSvg().createChartModel({
          sheetName: targetSheet,
          sheetDataStore,
          existingCharts: existing,
          spec: {
            chartType: hint.chartType === "column" ? "column" : "line",
            dataRange: `${refs.refOf(r1, c1)}:${refs.refOf(r2, c2)}`,
            title: String(hint.title || answer.title || "분석 차트"),
            legend: "bottom",
            switchRowCol: false,
          },
          anchorFromRect: () => ({
            ...grid.anchorAt(chartLeft, chartTop, 440, 260),
            left: chartLeft,
            top: chartTop,
            width: 440,
            height: 260,
            editAs: "twoCell",
          }),
        });
      } catch {
        return null;
      }
    }

    function parseFiniteParam(raw, { integer = false } = {}) {
      if (typeof raw === "number") {
        if (!Number.isFinite(raw)) return null;
        if (integer && !Number.isInteger(raw)) return null;
        return raw;
      }
      if (typeof raw !== "string") return null;
      const text = raw.trim();
      if (!text) return null;
      const v = Number(text);
      if (!Number.isFinite(v)) return null;
      if (integer && !Number.isInteger(v)) return null;
      return v;
    }

    async function runAnalysis(spec) {
      if (!engine) return { ok: false, error: "분석 엔진을 사용할 수 없습니다." };
      const meta = toolMeta(spec.tool);
      const inputRange = String(spec.inputRange || "").trim();
      const inputRange2 = String(spec.inputRange2 || "").trim();
      if (!inputRange) return { ok: false, error: "입력 범위가 비어 있습니다." };
      if (meta.needs2 && meta.id !== "histogram" && !inputRange2) {
        return { ok: false, error: "두 번째 입력 범위가 비어 있습니다." };
      }
      const req = {
        op: "dataAnalysis",
        tool: meta.id,
        inputRange,
        byRows: spec.groupedBy === "rows",
        labels: Boolean(spec.labels),
        chartOutput: Boolean(spec.chartOutput && meta.hasChart),
      };
      if (meta.needs2 && inputRange2) req.inputRange2 = inputRange2;
      if (meta.hasAlpha) {
        const alpha = parseFiniteParam(spec.alpha);
        if (alpha === null) return { ok: false, error: "유의 수준(알파)에 올바른 숫자를 입력하세요." };
        req.alpha = alpha;
      }
      if (meta.hasConf) {
        const confidence = parseFiniteParam(spec.confidence);
        if (confidence === null) return { ok: false, error: "신뢰 수준에 올바른 숫자를 입력하세요." };
        req.confidencePct = confidence;
      }
      if (meta.hasInterval) {
        const interval = parseFiniteParam(spec.interval, { integer: true });
        if (interval === null) return { ok: false, error: "간격에 올바른 정수를 입력하세요." };
        req.interval = interval;
      }
      if (meta.hasDamp) {
        const damping = parseFiniteParam(spec.damping);
        if (damping === null) return { ok: false, error: "감쇠 계수에 올바른 숫자를 입력하세요." };
        req.damping = damping;
      }
      if (meta.hasMeanDiff) {
        const meanDiff = parseFiniteParam(spec.hypothesizedMeanDiff);
        if (meanDiff === null) return { ok: false, error: "가설 평균차에 올바른 숫자를 입력하세요." };
        req.hypothesizedMeanDiff = meanDiff;
      }

      let targetMode = spec.outputMode === "range" ? "range" : "newSheet";
      let startRow = 1;
      let startCol = 1;
      const activeSheet = getActiveSheetName();
      let targetRangeSheet = activeSheet;
      if (targetMode === "range") {
        const rawOut = String(spec.outputRange || "").trim();
        const box = chartData()?.parseSheetRangeRef?.(rawOut, activeSheet);
        if (box) {
          if (!Object.prototype.hasOwnProperty.call(sheetDataStore, box.sheet)) {
            return { ok: false, error: `출력 시트 '${box.sheet}'을(를) 찾을 수 없습니다.` };
          }
          targetRangeSheet = box.sheet;
          startRow = box.r1;
          startCol = box.c1;
        } else {
          const p = refs.parseRef(rawOut.replaceAll("$", "").split(":")[0]);
          if (!p) return { ok: false, error: "출력 범위가 올바르지 않습니다." };
          startRow = p.row;
          startCol = p.col;
        }
      }

      const answer = await engine.run(req, { dialogId: DIALOG });
      if (!answer) return { ok: false, cancelled: true };
      if (!Array.isArray(answer.rows) || answer.rows.length === 0) {
        return { ok: false, error: "분석 결과를 생성하지 못했습니다." };
      }

      const guard = host.__EASYOFFICE_SHEET_PROTECT__;
      if (targetMode === "newSheet") {
        if (guard && !guard.guardStructure()) {
          return { ok: false, error: "통합 문서 구조가 보호되어 새 시트를 추가할 수 없습니다." };
        }
        const maxSheets = tabNames()?.MAX_SHEETS || 256;
        if (Object.keys(sheetDataStore).length >= maxSheets) {
          return { ok: false, error: `시트는 ${maxSheets}개까지 만들 수 있습니다.` };
        }
        const built = buildOutputCells(answer.rows, 1, 1);
        let targetSheet = "";
        let newSheetError = "";
        await enqueueWorkspaceHistoryOp(async () => {
          await drainInFlightSheetWork();
          commitIfEditing?.();
          if (guard && !guard.guardStructure()) {
            newSheetError = "통합 문서 구조가 보호되어 새 시트를 추가할 수 없습니다.";
            return;
          }
          if (Object.keys(sheetDataStore).length >= maxSheets) {
            newSheetError = `시트는 ${maxSheets}개까지 만들 수 있습니다.`;
            return;
          }
          targetSheet = nextSheetName(answer.title || meta.label || "분석 결과");
          const change = sheetHistory.begin({ addsSheets: true, parts: ["sheetRowCounts", "sheetOrder", "sheetLayout"] });
          sheetDataStore[targetSheet] = built.cells;
          sheetRowCounts[targetSheet] = Math.max(24, built.maxRow + 4);
          const chart = maybeCreateChart(targetSheet, answer, 1, 1, built.maxCol);
          if (chart) layoutApi.setCharts(targetSheet, [chart]);
          host.__EASYOFFICE_SHEET_TAB_STRIP__?.render({
            document,
            keys: Object.keys(sheetDataStore),
            active: getActiveSheetName(),
          });
          sheetHistory.commit(change);
        });
        if (!targetSheet) return { ok: false, error: newSheetError || `시트는 ${maxSheets}개까지 만들 수 있습니다.` };
        await switchSheet?.(targetSheet);
        host.__EASYOFFICE_SHEET_CHART_UI__?.syncLayer?.();
        say(`데이터 분석 완료: ${meta.label}`);
        return { ok: true, sheetName: targetSheet, rows: answer.rows.length };
      }

      const built = buildOutputCells(answer.rows, startRow, startCol);
      let blockedError = "";
      await enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        snapshotDomSheetCells?.();
        if (!Object.prototype.hasOwnProperty.call(sheetDataStore, targetRangeSheet)) {
          blockedError = `출력 시트 '${targetRangeSheet}'을(를) 찾을 수 없습니다.`;
          return;
        }
        if (guard?.isOn(targetRangeSheet)) {
          const curMap = sheetDataStore[targetRangeSheet] || {};
          for (let r = startRow; r <= built.maxRow; r += 1) {
            for (let c = startCol; c <= built.maxCol; c += 1) {
              if (!guard.cellEditable(targetRangeSheet, r, c, curMap[refs.refOf(r, c)]?.style)) {
                guard.alertBlocked?.();
                blockedError = "보호된 셀에는 결과를 기록할 수 없습니다.";
                return;
              }
            }
          }
        }
        const allowChart = !(
          guard?.isOn(targetRangeSheet) &&
          (!Array.isArray(layoutApi.protectOf(targetRangeSheet)?.deny) ||
            layoutApi.protectOf(targetRangeSheet).deny.includes("objects"))
        );
        const change = sheetHistory.begin({
          sheet: targetRangeSheet,
          range: { r1: startRow, c1: startCol, r2: built.maxRow, c2: built.maxCol },
          parts: ["sheetRowCounts", "sheetLayout"],
        });
        const map = sheetDataStore[targetRangeSheet] || (sheetDataStore[targetRangeSheet] = {});
        for (let r = startRow; r <= built.maxRow; r += 1) {
          for (let c = startCol; c <= built.maxCol; c += 1) {
            const ref = refs.refOf(r, c);
            if (built.cells[ref]) map[ref] = built.cells[ref];
            else delete map[ref];
          }
        }
        sheetRowCounts[targetRangeSheet] = Math.max(sheetRowCounts[targetRangeSheet] || 24, built.maxRow + 4);
        const chart = allowChart ? maybeCreateChart(targetRangeSheet, answer, startRow, startCol, built.maxCol) : null;
        if (chart) layoutApi.setCharts(targetRangeSheet, [...layoutApi.chartsOf(targetRangeSheet), chart]);
        sheetHistory.commit(change);
      });
      if (blockedError) return { ok: false, error: blockedError };
      if (targetRangeSheet !== getActiveSheetName()) {
        await switchSheet?.(targetRangeSheet);
      } else {
        refreshWindowFromModel?.();
      }
      await recalculateActiveSheetFormulas?.({ force: "sheet", updateFocusedDisplay: true });
      host.__EASYOFFICE_SHEET_CHART_UI__?.syncLayer?.();
      say(`데이터 분석 완료: ${meta.label}`);
      return { ok: true, sheetName: targetRangeSheet, rows: answer.rows.length };
    }

    function open() {
      ensureBound();
      snapshotDomSheetCells?.();
      const rg = getRange?.() || { r1: 1, c1: 1, r2: 1, c2: 1 };
      const r1 = Math.min(rg.r1, rg.r2);
      const c1 = Math.min(rg.c1, rg.c2);
      const r2 = Math.max(rg.r1, rg.r2);
      const c2 = Math.max(rg.c1, rg.c2);
      const rangeText = r1 === r2 && c1 === c2 ? refs.refOf(r1, c1) : `${refs.refOf(r1, c1)}:${refs.refOf(r2, c2)}`;
      kit.fillOptions("sheet-analysis-tool", TOOLS.map((t) => [t.id, t.label]));
      kit.fillOptions("sheet-analysis-group", GROUP_OPTIONS);
      kit.fillOptions("sheet-analysis-output-mode", OUTPUT_OPTIONS);
      kit.setSelect("sheet-analysis-tool", "descriptive");
      kit.setVal("sheet-analysis-input1", rangeText);
      kit.setVal("sheet-analysis-input2", "");
      kit.setSelect("sheet-analysis-group", "columns");
      kit.setChecked("sheet-analysis-labels", true);
      kit.setVal("sheet-analysis-alpha", "0.05");
      kit.setVal("sheet-analysis-conf", "95");
      kit.setVal("sheet-analysis-interval", "3");
      kit.setVal("sheet-analysis-damping", "0.3");
      kit.setVal("sheet-analysis-meandiff", "0");
      kit.setChecked("sheet-analysis-chart", false);
      kit.setSelect("sheet-analysis-output-mode", "newSheet");
      kit.setVal("sheet-analysis-output-range", refs.refOf(1, Math.min(grid.MAX_COLS, c2 + 2)));
      kit.note("sheet-analysis-status", "");
      syncFields();
      if (!kit.openDialog(DIALOG)) return false;
      $("btn-sheet-analysis-ok")?.focus?.();
      return true;
    }

    async function handleOk() {
      if (running) return;
      running = true;
      const okBtn = $("btn-sheet-analysis-ok");
      if (okBtn) okBtn.disabled = true;
      kit.note("sheet-analysis-status", "");
      try {
        const res = await runAnalysis({
          tool: kit.val("sheet-analysis-tool"),
          inputRange: kit.val("sheet-analysis-input1"),
          inputRange2: kit.val("sheet-analysis-input2"),
          groupedBy: kit.val("sheet-analysis-group"),
          labels: kit.checked("sheet-analysis-labels"),
          alpha: kit.val("sheet-analysis-alpha"),
          confidence: kit.val("sheet-analysis-conf"),
          interval: kit.val("sheet-analysis-interval"),
          damping: kit.val("sheet-analysis-damping"),
          hypothesizedMeanDiff: kit.val("sheet-analysis-meandiff"),
          chartOutput: kit.checked("sheet-analysis-chart"),
          outputMode: kit.val("sheet-analysis-output-mode"),
          outputRange: kit.val("sheet-analysis-output-range"),
        });
        if (res.cancelled) return;
        if (!res.ok) {
          kit.note("sheet-analysis-status", res.error || "분석을 실행하지 못했습니다.");
          return;
        }
        kit.closeDialog(DIALOG);
        focusAnchor?.();
      } catch (err) {
        kit.note("sheet-analysis-status", err?.message || "분석을 실행하지 못했습니다.");
      } finally {
        running = false;
        if (okBtn) okBtn.disabled = false;
      }
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      $("sheet-analysis-tool")?.addEventListener("change", syncFields);
      $("sheet-analysis-output-mode")?.addEventListener("change", syncFields);
      $("btn-sheet-analysis-ok")?.addEventListener("click", () => void handleOk());
    }

    const actions = {
      "data-analysis": () => Promise.resolve(open()),
    };

    const api = { bind: ensureBound, actions, open, runAnalysis, TOOLS };
    host.__EASYOFFICE_SHEET_ANALYSIS__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_ANALYSIS_UI__ = createSheetAnalysisUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
