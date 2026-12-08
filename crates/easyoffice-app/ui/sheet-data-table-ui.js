(function (host) {
  "use strict";

  // 데이터 > 예측 > 가상 분석 > 데이터 테이블 (PD-464). 선택 범위가 표(머리글 포함)이고, 대화상자는 행 입력 셀과 열 입력 셀을 묻는다.
  // 배치(공식 도움말): 열 입력 셀만이면 값은 왼쪽 열·수식은 값 열 위 행의 오른쪽 칸, 행 입력 셀만이면 값은 위쪽 행·수식은 첫 값 왼쪽 열의
  // 아래 칸, 둘 다이면 왼쪽 위 모서리의 수식. 결과 칸은 엔진이 계산하고 값으로 써 넣는다. 어떤 표를 만들었는지(`tables`)는 시트 이름별로
  // 기억하고 `recalculate`가 다시 계산한다(공식도 데이터 테이블은 자동 계산에서 빼고 F9로 다시 계산한다).
  const MESSAGES = {
    range: "머리글과 결과 칸을 담을 범위(2행 2열 이상)를 먼저 선택하세요",
    input: "행 입력 셀이나 열 입력 셀을 입력하세요",
    protectedCell: "보호된 칸은 바꿀 수 없습니다",
    total: "한 시트의 데이터 테이블 결과 칸은 모두 2만 개까지입니다",
    dropped: "계산하는 동안 시트가 바뀌어 결과를 쓰지 않았습니다",
  };
  // 한 시트의 모든 데이터 테이블 결과 칸 합계(F9 한 번이 모두 계산한다). 엔진과 파일의 상한과 같다.
  const MAX_SHEET_CELLS = 20000;
  let activeSheetLookup = null;
  let autoRecalcHook = null;

  function formatTableFormula(def) {
    if (!def) return "";
    const row = String(def.rowInput || "").trim();
    const col = String(def.colInput || "").trim();
    if (!row && !col) return "";
    return "{=TABLE(" + row + "," + col + ")}";
  }

  function tableFormulaAt(sheet, row1, col1) {
    const sh = sheet || activeSheetLookup?.() || "";
    if (!sh || !(row1 >= 2) || !(col1 >= 2)) return "";
    const tables = host.__EASYOFFICE_SHEET_LAYOUT__?.whatIfOf?.(sh)?.dataTables ?? [];
    for (let i = tables.length - 1; i >= 0; i -= 1) {
      const def = tables[i];
      if (row1 >= def.top + 2 && row1 <= def.bottom + 1 && col1 >= def.left + 2 && col1 <= def.right + 1) {
        return formatTableFormula(def);
      }
    }
    return "";
  }

  function createSheetDataTableUi(deps) {
    const {
      document, kit, say, getRange, getActiveSheetName, commitIfEditing,
      snapshotDomSheetCells, applyCellEdits, engine, sheetDataStore, refreshWindowFromModel,
      recalculateActiveSheetFormulas,
    } = deps;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const $ = (id) => document.getElementById(id);
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    let bound = false;
    let busy = false;
    activeSheetLookup = getActiveSheetName;

    // 만든 표는 시트의 배치 자료(`whatIf`)에 두어 저장·다시 열기를 따라간다(파일에는 `<f t="dataTable">`로 간다).
    const tablesOf = (sheet) => layoutApi.whatIfOf(sheet)?.dataTables ?? [];
    const storeTables = (sheet, list) => layoutApi.setWhatIf(sheet, { scenarios: [], ...layoutApi.whatIfOf(sheet), dataTables: list });
    const overlaps = (a, b) => a.top <= b.bottom && b.top <= a.bottom && a.left <= b.right && b.left <= a.right;

    const cellsOf = (def) => (def.bottom - def.top) * (def.right - def.left);

    // 칸마다 값과 수식이 같은 표의 첫 결과 칸을 사람이 수식으로 바꿨는지(그러면 그 표는 더 이어 가지 않는다).
    function firstCellIsFormula(def, cells) {
      return Boolean(cells[refsApi.refOf(def.top + 2, def.left + 2)]?.formula);
    }

    // 결과 칸의 값. 대화상자가 닫혔거나 시트가 바뀌어 답을 버렸으면 `null`.
    async function compute(def, options) {
      const answer = await engine.run({ op: "dataTable", ...def }, options);
      if (answer === null) return null;
      const edits = [];
      let at = 0;
      for (let r = 0; r < answer.rows; r += 1) {
        for (let c = 0; c < answer.cols; c += 1) {
          edits.push({ ref: refsApi.refOf(answer.top + r + 1, answer.left + c + 1), value: String(answer.values[at]), formula: "" });
          at += 1;
        }
      }
      return edits;
    }

    async function run() {
      const at = getRange();
      const def = {
        top: at.r1 - 1,
        left: at.c1 - 1,
        bottom: at.r2 - 1,
        right: at.c2 - 1,
        rowInput: kit.val("sheet-datatable-row").trim(),
        colInput: kit.val("sheet-datatable-col").trim(),
      };
      if (def.bottom <= def.top || def.right <= def.left) return kit.note("sheet-datatable-status", MESSAGES.range);
      if (!def.rowInput && !def.colInput) return kit.note("sheet-datatable-status", MESSAGES.input);
      const sheet = getActiveSheetName();
      const kept = tablesOf(sheet).filter((t) => !overlaps(t, def));
      if (kept.reduce((sum, t) => sum + cellsOf(t), cellsOf(def)) > MAX_SHEET_CELLS) return kit.note("sheet-datatable-status", MESSAGES.total);
      kit.note("sheet-datatable-status", "계산 중…");
      let edits;
      try {
        edits = await compute(def, { dialogId: "sheet-datatable-dialog" });
      } catch (err) {
        return kit.note("sheet-datatable-status", String(err.message || err));
      }
      // 계산하는 동안 대화상자를 닫았거나 시트가 바뀌었으면 아무것도 쓰지 않는다.
      if (edits === null) return kit.note("sheet-datatable-status", MESSAGES.dropped);
      kit.closeDialog("sheet-datatable-dialog");
      const done = await applyCellEdits(edits, "데이터 테이블");
      if (!done) return say(MESSAGES.protectedCell);
      storeTables(sheet, [...kept, def]);
      if (typeof refreshWindowFromModel === "function") refreshWindowFromModel(true);
      say("데이터 테이블: " + edits.length + "칸");
      return true;
    }

    async function computeLiveEdits(sheet) {
      const cells = snapshotDomSheetCells();
      const all = tablesOf(sheet);
      if (all.length === 0) return { edits: [], live: [] };
      // 첫 결과 칸이 수식이 된 표는 더 이어 가지 않는다(수식을 지우지 않는다). 시트 합계 상한 안에서만 계산한다.
      const live = all.filter((def) => !firstCellIsFormula(def, cells));
      if (live.length !== all.length) storeTables(sheet, live);
      if (live.reduce((sum, def) => sum + cellsOf(def), 0) > MAX_SHEET_CELLS) {
        say(MESSAGES.total);
        return null;
      }
      const edits = [];
      for (const def of live) {
        const part = await compute(def, {});
        if (part === null) return null;
        edits.push(...part);
      }
      return { edits, live };
    }

    // 만든 표를 모두 다시 계산한다(명시적 재계산).
    async function recalculate() {
      if (busy) return false;
      busy = true;
      try {
        const sheet = getActiveSheetName();
        const before = engine.stamp();
        const res = await computeLiveEdits(sheet);
        if (!res || res.edits.length === 0 || engine.stamp() !== before) return false;
        return await applyCellEdits(res.edits, "데이터 테이블 다시 계산");
      } finally {
        busy = false;
      }
    }

    // 계산 옵션이 `자동`(`auto`)이거나 강제 계산(`F9`/`Shift+F9`)일 때 데이터 테이블 결과 칸을 자동 갱신한다(PD-476).
    // 별도 실행 취소 단계를 쌓지 않고 캐시 값만 반영하며, 바뀐 값이 있으면 종속 수식을 한 번만 다시 계산한다.
    async function autoRecalculate(options = {}) {
      if (busy) return false;
      const sheet = getActiveSheetName();
      if (tablesOf(sheet).length === 0) return false;
      const calcMode = host.__EASYOFFICE_SHEET_CALC_OPTIONS__?.mode?.() ?? "auto";
      const forced = options.force === "all" || options.force === "sheet";
      if (!forced && calcMode !== "auto") return false;
      busy = true;
      try {
        const before = engine.stamp();
        const res = await computeLiveEdits(sheet);
        if (!res || res.edits.length === 0 || engine.stamp() !== before) return false;
        const map = sheetDataStore?.[sheet] ?? (sheetDataStore ? (sheetDataStore[sheet] = {}) : null);
        if (!map) return false;
        let changed = false;
        for (const edit of res.edits) {
          const prev = map[edit.ref];
          if (prev?.formula) continue;
          if ((prev?.value ?? "") !== edit.value) {
            map[edit.ref] = prev ? { ...prev, value: edit.value, formula: "" } : { value: edit.value, formula: "" };
            changed = true;
          }
        }
        if (changed) {
          if (typeof refreshWindowFromModel === "function") refreshWindowFromModel(true);
          if (typeof recalculateActiveSheetFormulas === "function") {
            const nextOpts = options.force
              ? { force: options.force, updateFocusedDisplay: Boolean(options.updateFocusedDisplay), skipDataTableRecalc: true }
              : { skipDataTableRecalc: true };
            await recalculateActiveSheetFormulas(nextOpts);
          }
        }
        return changed;
      } finally {
        busy = false;
      }
    }
    autoRecalcHook = autoRecalculate;

    function open() {
      commitIfEditing();
      if (!bound) {
        $("btn-sheet-datatable-ok")?.addEventListener("click", () => void run());
        bound = true;
      }
      kit.setVal("sheet-datatable-row", "");
      kit.setVal("sheet-datatable-col", "");
      kit.note("sheet-datatable-status", "");
      kit.openDialog("sheet-datatable-dialog");
      return true;
    }

    return {
      open,
      recalculate,
      autoRecalculate,
      tableFormulaAt,
      actions: { "data-table": () => Promise.resolve(open()), "data-table-recalc": () => recalculate() },
    };
  }

  host.__EASYOFFICE_SHEET_DATA_TABLE__ = {
    formatTableFormula,
    tableFormulaAt,
    autoRecalculate: (opts) => (typeof autoRecalcHook === "function" ? autoRecalcHook(opts) : Promise.resolve(false)),
  };
  host.__EASYOFFICE_CREATE_SHEET_DATA_TABLE_UI__ = createSheetDataTableUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
