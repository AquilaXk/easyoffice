(function (host) {
  "use strict";

  // 수식 > 수식 분석 > 오류 검사 (PD-454): the dialog that goes through the cells of the shown sheet whose formula comes to an
  // error value, from the selected cell on, with `계산 단계 표시`, `오류 무시`, `수식 입력줄에서 편집`, `이전` and `다음`. Only the
  // rule "a formula results in an error" is checked. An error that is ignored is skipped until the window is closed (it is not
  // saved). One pass reads the cells once: a sheet with more cells than `MAX_SCANNED_CELLS` is not checked, and the list holds
  // `MAX_LISTED` errors at most, so a hostile workbook cannot make one click cost more than one bounded pass.

  const MAX_SCANNED_CELLS = 400000;
  const MAX_LISTED = 1000;
  const ERROR_RE = /^#(?:DIV\/0!|N\/A|NAME\?|NULL!|NUM!|REF!|VALUE!|SPILL!|CALC!|BLOCKED!|CONNECT!)$/;
  // What each error value says, after the help page of the error values.
  const EXPLAIN = {
    "#DIV/0!": "수식이 0이나 빈 셀로 나눕니다.",
    "#N/A": "수식이나 함수에 쓸 수 있는 값이 없습니다.",
    "#NAME?": "수식에 알 수 없는 텍스트가 있습니다.",
    "#NULL!": "서로 겹치지 않는 두 영역의 교차 부분을 지정했습니다.",
    "#NUM!": "수식이나 함수에 올바르지 않은 숫자 값이 있습니다.",
    "#REF!": "셀 참조가 올바르지 않습니다.",
    "#VALUE!": "수식에 데이터 형식이 맞지 않는 셀이 있습니다.",
    "#SPILL!": "수식 결과를 채울 자리가 비어 있지 않습니다.",
    "#CALC!": "수식을 계산하지 못했습니다.",
    "#BLOCKED!": "보안 설정에 따라 수식 계산이 차단되었습니다.",
    "#CONNECT!": "외부 데이터 원본에 연결할 수 없습니다.",
  };
  const MESSAGES = {
    none: "오류 검사: 오류가 없음",
    scan: "셀이 너무 많아 오류를 검사할 수 없음",
    truncated: "오류가 너무 많아 처음 " + MAX_LISTED + "개만 검사",
  };

  // The errors `{ ref, row, col, error }` of the formula cells of `map`, by row and then column, without the `ignored` refs; or
  // `{ refused: "scan" }`. `truncated` is true when more errors than `MAX_LISTED` were found.
  function scan(map, parseRef, ignored) {
    const refs = Object.keys(map);
    if (refs.length > MAX_SCANNED_CELLS) return { refused: "scan" };
    const errors = [];
    let truncated = false;
    for (const ref of refs) {
      const entry = map[ref];
      const value = String(entry?.value ?? "").trim();
      if (!entry?.formula || !ERROR_RE.test(value) || ignored.has(ref)) continue;
      if (errors.length >= MAX_LISTED) {
        truncated = true;
        break;
      }
      const at = parseRef(ref);
      if (at) errors.push({ ref, row: at.row, col: at.col, error: value });
    }
    errors.sort((a, b) => a.row - b.row || a.col - b.col);
    return { errors, truncated };
  }

  function createSheetErrorCheck(deps) {
    const { document, kit, say, grid, getActiveSheetName, getSelection, selectRange, commitIfEditing, snapshotDomSheetCells, openFormulaEval } = deps;
    const $ = (id) => document.getElementById(id);
    // The refs of each sheet the person chose to ignore, until the window closes.
    const ignoredBySheet = new Map();
    let list = [];
    let at = 0;
    let bound = false;

    function show() {
      const item = list[at];
      kit.note("sheet-errcheck-cell", "셀 " + item.ref);
      kit.note("sheet-errcheck-kind", item.error);
      kit.note("sheet-errcheck-explain", EXPLAIN[item.error] ?? "");
      selectRange({ r1: item.row, c1: item.col, r2: item.row, c2: item.col });
    }

    const go = (step) => {
      at = (at + step + list.length) % list.length;
      show();
    };

    function ignoreCurrent() {
      const sheet = getActiveSheetName();
      const ignored = ignoredBySheet.get(sheet) ?? new Set();
      ignored.add(list[at].ref);
      ignoredBySheet.set(sheet, ignored);
      list.splice(at, 1);
      if (list.length === 0) {
        kit.closeDialog("sheet-errcheck-dialog");
        say(MESSAGES.none);
        return;
      }
      go(0);
    }

    function bind() {
      $("btn-sheet-errcheck-steps")?.addEventListener("click", () => {
        kit.closeDialog("sheet-errcheck-dialog");
        openFormulaEval();
      });
      $("btn-sheet-errcheck-ignore")?.addEventListener("click", ignoreCurrent);
      $("btn-sheet-errcheck-edit")?.addEventListener("click", () => {
        kit.closeDialog("sheet-errcheck-dialog");
        $("formula-input")?.focus();
      });
      $("btn-sheet-errcheck-prev")?.addEventListener("click", () => go(-1));
      $("btn-sheet-errcheck-next")?.addEventListener("click", () => go(1));
      return true;
    }

    function open() {
      commitIfEditing();
      const result = scan(snapshotDomSheetCells(), grid.parseRef, ignoredBySheet.get(getActiveSheetName()) ?? new Set());
      if (result.refused) {
        say(MESSAGES[result.refused]);
        return false;
      }
      if (result.errors.length === 0) {
        say(MESSAGES.none);
        return false;
      }
      bound ||= bind();
      list = result.errors;
      // The check starts at the selected cell and goes on to the cells after it.
      const sel = getSelection();
      const first = list.findIndex((e) => e.row > sel.ar || (e.row === sel.ar && e.col >= sel.ac));
      at = Math.max(first, 0);
      show();
      if (result.truncated) say(MESSAGES.truncated);
      kit.openDialog("sheet-errcheck-dialog");
      return true;
    }

    return { open, actions: { "error-check": () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_SHEET_ERROR_CHECK__ = { MAX_SCANNED_CELLS, MAX_LISTED, EXPLAIN, MESSAGES, scan };
  host.__EASYOFFICE_CREATE_SHEET_ERROR_CHECK__ = createSheetErrorCheck;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
