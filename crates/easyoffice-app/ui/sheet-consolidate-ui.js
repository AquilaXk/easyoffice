(function (host) {
  "use strict";

  // 데이터 > 통합 of the sheet window (PD-406): the 통합 dialog (함수, 참조, 추가, 삭제, 모든 참조, 사용할 레이블 첫 행·왼쪽 열) and the
  // step that writes the result. The result starts at the active cell and is written as values in one undo step. The numbers come
  // from the engine: each result cell is a `SUBTOTAL` formula over the cells that meet in it, evaluated on a copy of the sheet,
  // so the functions are those of 부분합 and nothing is added to the engine. 원본 데이터에 연결 (links that follow the sources) and
  // 찾아보기 (sources in other workbooks) are not offered: a window holds one workbook and the result is values.
  const MESSAGES = {
    ref: "참조가 올바르지 않습니다",
    limit: "통합할 데이터가 너무 많습니다",
    none: "참조를 추가하세요",
    function: "사용할 함수를 고르세요",
    pick: "삭제할 참조를 고르세요",
    twice: "이미 추가한 참조입니다",
    overlap: "참조 영역이 결과 영역과 겹칩니다",
    bounds: "결과가 시트의 끝을 넘습니다",
    engine: "계산하지 못했습니다",
    protectedCell: "보호된 칸은 바꿀 수 없습니다",
  };

  function createSheetConsolidateUi(deps) {
    const { document, kit, sheetDataStore, getActiveSheetName, getRange, snapshotDomSheetCells, commitIfEditing, applyCellEdits, sheetStoreHelpers, grid, say } = deps;
    const consolidate = host.__EASYOFFICE_SHEET_CONSOLIDATE__;
    const subtotal = host.__EASYOFFICE_SHEET_SUBTOTAL__;
    const names = host.__EASYOFFICE_SHEET_NAMES__;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const { $, note } = kit;
    // The references of the last use stay in the dialog while the window lives, as in the program.
    let sources = [];
    let selected = -1;
    let bound = false;

    const textOf = (source) => consolidate.referenceText(source, refsApi.colName);
    const sameSource = (a, b) => names.fold(a.sheet) === names.fold(b.sheet) && a.r1 === b.r1 && a.c1 === b.c1 && a.r2 === b.r2 && a.c2 === b.c2;

    function paintList() {
      const list = $("sheet-consolidate-list");
      list.replaceChildren();
      sources.forEach((source, i) => {
        const item = document.createElement("li");
        item.setAttribute("role", "option");
        item.setAttribute("aria-selected", i === selected ? "true" : "false");
        item.textContent = textOf(source);
        item.addEventListener("click", () => {
          selected = i;
          paintList();
        });
        list.appendChild(item);
      });
    }

    function add() {
      const found = consolidate.parseReference(kit.val("sheet-consolidate-ref"), {
        home: getActiveSheetName(),
        sheets: Object.keys(sheetDataStore),
        names,
        maxRows: grid.MAX_ROWS,
        maxCols: grid.MAX_COLS,
      });
      if (found.error) return note("sheet-consolidate-status", MESSAGES[found.error]);
      if (sources.some((source) => sameSource(source, found))) return note("sheet-consolidate-status", MESSAGES.twice);
      if (sources.length >= consolidate.MAX_REFERENCES) return note("sheet-consolidate-status", MESSAGES.limit);
      sources.push(found);
      selected = -1;
      kit.setVal("sheet-consolidate-ref", "");
      note("sheet-consolidate-status", "");
      paintList();
      return true;
    }

    function remove() {
      if (selected < 0) return note("sheet-consolidate-status", MESSAGES.pick);
      sources.splice(selected, 1);
      selected = -1;
      note("sheet-consolidate-status", "");
      paintList();
      return true;
    }

    // The value the engine gives each formula, by the cell it sits in: the formulas stand on a copy of the sheet, so the sheet is
    // not touched when the answer fails.
    async function evaluate(map, sheet, formulas) {
      const copy = { ...map };
      for (const [ref, formula] of formulas) copy[ref] = { value: "", formula };
      const live = await sheetStoreHelpers.evaluateLiveFormulaTargets({ ...sheetDataStore, [sheet]: copy }, sheet);
      if (!live) return null;
      const wanted = new Set(formulas.keys());
      const answers = new Map();
      live.formulaTargets.forEach((target, at) => {
        if (target.sheet !== sheet || !wanted.has(target.cell)) return;
        answers.set(target.cell, sheetStoreHelpers.extractEvaluatedTargetValue(live.rpcRes, live.targetValues, live.batchValues, target, at, live.formulaTargets.length));
      });
      return answers;
    }

    // 확인: plans the result, asks the engine for its numbers and writes the cells.
    async function run() {
      if (sources.length === 0) return note("sheet-consolidate-status", MESSAGES.none);
      const fn = subtotal.functionOf(kit.val("sheet-consolidate-fn"));
      if (!fn) return note("sheet-consolidate-status", MESSAGES.function);
      const sheet = getActiveSheetName();
      const map = snapshotDomSheetCells();
      const cellsOf = (name) => (name === sheet ? map : sheetDataStore[name] || {});
      const entryAt = (name, row, col) => cellsOf(name)[refsApi.refOf(row, col)];
      const read = (name, row, col) => String(entryAt(name, row, col)?.value ?? "").trim();
      const filled = (name, row, col) => {
        const entry = entryAt(name, row, col);
        return Boolean(entry) && (Boolean(entry.formula) || String(entry.value ?? "") !== "");
      };
      const planned = consolidate.plan(sources, { useTop: kit.checked("sheet-consolidate-top"), useLeft: kit.checked("sheet-consolidate-left") }, read, filled);
      if (planned.error) return note("sheet-consolidate-status", MESSAGES[planned.error]);
      const at = getRange();
      const origin = { row: at.r1, col: at.c1 };
      if (origin.row + planned.rows - 1 > grid.MAX_ROWS || origin.col + planned.cols - 1 > grid.MAX_COLS) return note("sheet-consolidate-status", MESSAGES.bounds);
      if (consolidate.overlaps(sources, sheet, origin, planned.rows, planned.cols, names.fold)) return note("sheet-consolidate-status", MESSAGES.overlap);

      const formulas = new Map();
      planned.cells.forEach((line, i) =>
        line.forEach((cell, j) => {
          const formula = cell?.refs ? consolidate.formulaFor(fn.code, cell.refs, refsApi.colName) : "";
          if (formula) formulas.set(refsApi.refOf(origin.row + i, origin.col + j), formula);
        })
      );
      const linkSource = kit.checked("sheet-consolidate-link");
      const edits = [];
      if (linkSource) {
        planned.cells.forEach((line, i) =>
          line.forEach((cell, j) => {
            if (!cell) return;
            const ref = refsApi.refOf(origin.row + i, origin.col + j);
            if (cell.label !== undefined) {
              edits.push({ ref, value: String(cell.label), formula: "" });
            } else if (formulas.has(ref)) {
              edits.push({ ref, value: "", formula: formulas.get(ref) });
            }
          })
        );
      } else {
        note("sheet-consolidate-status", "계산 중…");
        const answers = formulas.size > 0 ? await evaluate(map, sheet, formulas) : new Map();
        if (!answers) return note("sheet-consolidate-status", MESSAGES.engine);
        planned.cells.forEach((line, i) =>
          line.forEach((cell, j) => {
            if (!cell) return;
            const ref = refsApi.refOf(origin.row + i, origin.col + j);
            const value = cell.label !== undefined ? cell.label : formulas.has(ref) ? answers.get(ref) : "";
            if (value === undefined || value === null) return;
            edits.push({ ref, value: String(value), formula: "" });
          })
        );
        if (edits.length < formulas.size) return note("sheet-consolidate-status", MESSAGES.engine);
      }
      kit.closeDialog("sheet-consolidate-dialog");
      const done = await applyCellEdits(edits, "통합");
      say(done ? "통합: " + planned.rows + "행 x " + planned.cols + "열" : MESSAGES.protectedCell);
      return done;
    }

    function bind() {
      $("btn-sheet-consolidate-add")?.addEventListener("click", add);
      $("btn-sheet-consolidate-delete")?.addEventListener("click", remove);
      $("btn-sheet-consolidate-ok")?.addEventListener("click", () => void run());
      $("sheet-consolidate-ref")?.addEventListener("keydown", (event) => {
        if (event.key !== "Enter") return;
        event.preventDefault();
        add();
      });
      return true;
    }

    function open() {
      commitIfEditing();
      bound ||= bind();
      kit.fillOptions("sheet-consolidate-fn", subtotal.FUNCTIONS.map((f) => [f.id, f.label]));
      if (!subtotal.functionOf(kit.val("sheet-consolidate-fn"))) kit.setSelect("sheet-consolidate-fn", "sum");
      const at = getRange();
      kit.setVal("sheet-consolidate-ref", textOf({ sheet: getActiveSheetName(), r1: at.r1, c1: at.c1, r2: at.r2, c2: at.c2 }));
      note("sheet-consolidate-status", "");
      paintList();
      kit.openDialog("sheet-consolidate-dialog");
      return true;
    }

    return { open, actions: { consolidate: () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_CREATE_SHEET_CONSOLIDATE_UI__ = createSheetConsolidateUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
