(function (host) {
  "use strict";

  // 홈 > 편집 > 채우기 of the sheet window (PD-444): 아래쪽 (Ctrl+D), 오른쪽 (Ctrl+R), 위쪽, 왼쪽 and the 계열 dialog. The four directions
  // copy the first cell row or column of the selection (the last one for 위쪽 and 왼쪽) over the rest, or the cell beside a one-cell
  // selection; they go through `planFill` of sheet-fill-core.js in its copy mode, which moves the relative references of a formula
  // and keeps the format. 계열 plans through sheet-fill-series.js. Rows the filter or the user hides are not written, the merged cells
  // refuse the fill whole, a protected sheet decides which cells it may write, and the fill is one undo step.
  // Reuse (구현 원칙 3단계): (1) no library; (2) `planFill`, `applyCellEdits`, the dialog kit and the `tool-dialog` markup; (3) nothing ported.
  const MAX_BATCH_CELLS = 200000;
  const DIRECTIONS = {
    down: { vertical: true, label: "아래쪽 채우기" },
    up: { vertical: true, label: "위쪽 채우기" },
    right: { vertical: false, label: "오른쪽 채우기" },
    left: { vertical: false, label: "왼쪽 채우기" },
  };
  const MESSAGES = {
    limit: "채우기 범위 초과",
    batch: "채우기 범위가 너무 큼",
    merged: "병합된 셀에는 채울 수 없습니다.",
    spill: "배열 수식 결과 셀은 바꿀 수 없습니다.",
    multi: "여러 영역에는 계열을 쓸 수 없습니다",
    nothing: "채울 셀이 없습니다",
    option: "계열 설정이 올바르지 않습니다",
    step: "단계 값이 올바르지 않습니다",
    stepText: "단계 값은 숫자여야 합니다",
    stopText: "종료 값이 올바르지 않습니다",
    needStop: "셀이 하나뿐이면 종료 값이 필요합니다",
    nonNumeric: "시작 값이 숫자가 아닙니다",
    trend: "추세를 계산할 수 없습니다. 급수 추세는 0보다 큰 숫자만 쓸 수 있습니다",
    overflow: "계산한 값이 표시할 수 있는 범위를 벗어납니다",
  };
  const TYPE_IDS = ["linear", "growth", "date", "auto"];
  const UNIT_IDS = ["day", "weekday", "month", "year"];

  function createSheetFillMenu(deps) {
    const { document, grid, kit, getRange, getRanges, setRange, getEntry, getSheetName, applyCellEdits, shiftFormula, commitIfEditing, feedback } = deps;
    const { $, val, checked, setChecked, openDialog, closeDialog } = kit;
    const core = host.__EASYOFFICE_SHEET_FILL_CORE__;
    const series = host.__EASYOFFICE_SHEET_FILL_SERIES__;
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const protectApi = host.__EASYOFFICE_SHEET_PROTECT__;
    const entryAt = (r, c) => getEntry(grid.refOf(r, c));
    const rowHidden = (r) => Boolean(layoutApi?.rowHidden(getSheetName(), r));

    // The cells that copy over `rg` in `direction`: the source row or column and the number of cells to fill, or null at the sheet edge.
    function sourceOf(rg, direction) {
      const { r1, c1, r2, c2 } = rg;
      switch (direction) {
        case "down":
          if (r2 > r1) return { source: { ...rg, r2: r1 }, count: r2 - r1 };
          return r1 > 1 ? { source: { ...rg, r1: r1 - 1, r2: r1 - 1 }, count: 1 } : null;
        case "up":
          if (r2 > r1) return { source: { ...rg, r1: r2 }, count: r2 - r1 };
          return r2 < grid.MAX_ROWS ? { source: { ...rg, r1: r2 + 1, r2: r2 + 1 }, count: 1 } : null;
        case "right":
          if (c2 > c1) return { source: { ...rg, c2: c1 }, count: c2 - c1 };
          return c1 > 1 ? { source: { ...rg, c1: c1 - 1, c2: c1 - 1 }, count: 1 } : null;
        default:
          if (c2 > c1) return { source: { ...rg, c1: c2 }, count: c2 - c1 };
          return c2 < grid.MAX_COLS ? { source: { ...rg, c1: c2 + 1, c2: c2 + 1 }, count: 1 } : null;
      }
    }

    const unionOf = (a, b) => ({ r1: Math.min(a.r1, b.r1), c1: Math.min(a.c1, b.c1), r2: Math.max(a.r2, b.r2), c2: Math.max(a.c2, b.c2) });

    function tableFor(_name, r, c) {
      const found = (layoutApi?.tablesOf(getSheetName()) || []).find((t) => {
        const b = layoutApi.tableBox(t);
        return r >= b.r1 && r <= b.r2 && c >= b.c1 && c <= b.c2;
      });
      return found || null;
    }

    // The edits of one direction over every selected range, a cell once, and the regions they touch; `false` over the bounds.
    function planDirection(direction, ranges) {
      const { vertical } = DIRECTIONS[direction];
      const edits = [];
      const regions = [];
      const seen = new Set();
      for (const rg of ranges) {
        const found = sourceOf(rg, direction);
        if (!found) continue;
        const { source, count } = found;
        const plan = core.planFill({ source, direction, count, mode: "copy", cellAt: entryAt, shiftFormula, refOf: grid.refOf, tableFor });
        if (plan.refused) return { refused: MESSAGES.limit };
        regions.push(unionOf(rg, source));
        for (let i = 0; i < plan.edits.length; i += 1) {
          const edit = plan.edits[i];
          // The edits run line by line, `count` cells away from the source in each.
          const away = (i % count) + 1;
          const row = direction === "down" ? source.r2 + away : source.r1 - away;
          if (vertical && rowHidden(row)) continue;
          if (seen.has(edit.ref)) continue;
          seen.add(edit.ref);
          edits.push(edit);
          if (edits.length > MAX_BATCH_CELLS) return { refused: MESSAGES.batch };
        }
      }
      return { edits, regions };
    }

    // The merge, array result and protection rules every write of the fill obeys: the message of the first break, or null.
    function blockedBy(edits, regions) {
      const sheet = getSheetName();
      if (regions.some((rg) => layoutApi?.mergesIn(sheet, rg.r1, rg.c1, rg.r2, rg.c2)?.length > 0)) return MESSAGES.merged;
      const guarded = Boolean(protectApi?.isOn(sheet));
      for (const edit of edits) {
        const entry = getEntry(edit.ref);
        if (entry?.spillOf) return MESSAGES.spill;
        const at = guarded ? grid.parseRef(edit.ref) : null;
        if (at && !protectApi.cellEditable(sheet, at.row, at.col, entry?.style)) return "protected";
      }
      return null;
    }

    // Writes `edits` as one undo step; `select` is the range the fill leaves selected, taken once the rules above allow the write.
    async function write(edits, regions, label, select = null) {
      const blocked = blockedBy(edits, regions);
      if (blocked === "protected") {
        protectApi.alertBlocked();
        return false;
      }
      if (blocked) {
        feedback(blocked);
        return false;
      }
      if (select) setRange(select);
      return applyCellEdits(edits, label);
    }

    async function fillDirection(direction) {
      commitIfEditing();
      const planned = planDirection(direction, getRanges());
      if (planned.refused) {
        feedback(planned.refused);
        return false;
      }
      if (planned.edits.length === 0) return false;
      return write(planned.edits, planned.regions, DIRECTIONS[direction].label);
    }

    // ---- 계열 dialog ---------------------------------------------------------------------------------
    let bound = false;
    const status = (text) => {
      const el = $("sheet-series-status");
      if (el) el.textContent = text;
    };
    const pick = (ids, group) => ids.find((id) => checked(`sheet-series-${group}-${id}`)) ?? ids[0];

    // The date units apply to the date type only and the trend to the linear and growth types.
    function syncEnabled() {
      const type = pick(TYPE_IDS, "type");
      for (const id of UNIT_IDS) {
        const el = $(`sheet-series-unit-${id}`);
        if (el) el.disabled = type !== "date";
      }
      const trend = $("sheet-series-trend");
      if (trend) trend.disabled = type !== "linear" && type !== "growth";
      status("");
    }

    function readOptions() {
      const type = pick(TYPE_IDS, "type");
      const stepText = val("sheet-series-step").trim();
      const stopText = val("sheet-series-stop").trim();
      const step = stepText === "" ? 1 : series.parseNumber(stepText);
      if (step === null) return { error: MESSAGES.stepText };
      const stop = stopText === "" ? null : type === "date" ? series.parseStopDate(stopText, series.calendarOf(host.__EASYOFFICE_SHEET_UTILS__?.getDate1904?.() === true)) : series.parseNumber(stopText);
      if (stopText !== "" && stop === null) return { error: MESSAGES.stopText };
      const trendable = type === "linear" || type === "growth";
      return { type, axis: pick(["rows", "cols"], "axis"), unit: pick(UNIT_IDS, "unit"), step, stop, trend: trendable && checked("sheet-series-trend") };
    }

    function planOf(range, options) {
      return series.planSeries({
        ...options,
        range,
        date1904: host.__EASYOFFICE_SHEET_UTILS__?.getDate1904?.() === true,
        cellAt: entryAt,
        refOf: grid.refOf,
        shiftFormula,
        tableFor,
        rowHidden,
        maxRow: grid.MAX_ROWS,
        maxCol: grid.MAX_COLS,
      });
    }

    async function apply(range) {
      const options = readOptions();
      if (options.error) return status(options.error);
      const plan = planOf(range, options);
      if (plan.refused) return status(MESSAGES[plan.refused] ?? MESSAGES.option);
      if (plan.edits.length === 0) return status(MESSAGES.nothing);
      closeDialog("sheet-series-dialog");
      return write(plan.edits, [plan.extent], "계열 채우기", plan.extent);
    }

    function open() {
      commitIfEditing();
      if (getRanges().length > 1) {
        feedback(MESSAGES.multi);
        return Promise.resolve(false);
      }
      const range = getRange();
      if (!bound) {
        bound = true;
        $("btn-sheet-series-ok")?.addEventListener("click", () => void apply(getRange()).catch(() => {}));
        for (const id of TYPE_IDS) $(`sheet-series-type-${id}`)?.addEventListener("change", syncEnabled);
      }
      // A selection that is one row of several cells is a series along the row; anything else runs down its columns.
      const along = range.r1 === range.r2 && range.c2 > range.c1 ? "rows" : "cols";
      setChecked("sheet-series-axis-rows", along === "rows");
      setChecked("sheet-series-axis-cols", along === "cols");
      TYPE_IDS.forEach((id) => setChecked(`sheet-series-type-${id}`, id === "linear"));
      UNIT_IDS.forEach((id) => setChecked(`sheet-series-unit-${id}`, id === "day"));
      setChecked("sheet-series-trend", false);
      const step = $("sheet-series-step");
      const stop = $("sheet-series-stop");
      if (step) step.value = "1";
      if (stop) stop.value = "";
      syncEnabled();
      openDialog("sheet-series-dialog");
      return Promise.resolve(true);
    }

    return {
      fillDirection,
      actions: {
        "fill-down": () => fillDirection("down"),
        "fill-up": () => fillDirection("up"),
        "fill-right": () => fillDirection("right"),
        "fill-left": () => fillDirection("left"),
        "fill-series": open,
      },
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_FILL_MENU__ = createSheetFillMenu;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
