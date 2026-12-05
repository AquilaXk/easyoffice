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

  function createSheetDataTableUi(deps) {
    const { document, kit, say, getRange, getActiveSheetName, commitIfEditing, snapshotDomSheetCells, applyCellEdits, engine } = deps;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const $ = (id) => document.getElementById(id);
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    let bound = false;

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
      say("데이터 테이블: " + edits.length + "칸");
      return true;
    }

    // 만든 표를 모두 다시 계산한다(F9).
    async function recalculate() {
      const sheet = getActiveSheetName();
      const before = engine.stamp();
      const cells = snapshotDomSheetCells();
      // 첫 결과 칸이 수식이 된 표는 더 이어 가지 않는다(수식을 지우지 않는다). 시트 합계 상한 안에서만 계산한다.
      const live = tablesOf(sheet).filter((def) => !firstCellIsFormula(def, cells));
      if (live.length !== tablesOf(sheet).length) storeTables(sheet, live);
      if (live.reduce((sum, def) => sum + cellsOf(def), 0) > MAX_SHEET_CELLS) return say(MESSAGES.total);
      const edits = [];
      for (const def of live) {
        const part = await compute(def, {});
        if (part === null) return false;
        edits.push(...part);
      }
      // 표마다 계산하는 사이에 시트가 바뀌었으면 쓰지 않는다.
      if (edits.length === 0 || engine.stamp() !== before) return false;
      return applyCellEdits(edits, "데이터 테이블 다시 계산");
    }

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
      actions: { "data-table": () => Promise.resolve(open()), "data-table-recalc": () => recalculate() },
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_DATA_TABLE_UI__ = createSheetDataTableUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
