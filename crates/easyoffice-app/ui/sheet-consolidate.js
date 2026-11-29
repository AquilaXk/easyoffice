(function (host) {
  "use strict";

  // 데이터 > 통합 (PD-406): the plan of a consolidation. Pure functions: the source ranges go in, the result comes out as a grid of
  // labels and of cell lists, one list per result cell, which the dialog turns into `SUBTOTAL` formulas and lets the engine
  // evaluate (`sheet-consolidate-ui.js`). The aggregation is the engine's `SUBTOTAL` (the same functions as 부분합); this file
  // only decides which cells meet in which result cell.
  // Written from the help page "여러 워크시트의 데이터 통합" of the spreadsheet program (clean room; no outside source exists under
  // an allowed licence, PD-400): by position when no label option is on, else by category with the labels of the first row, the
  // left column or both. A label found in one range only adds a row or column to the result, and the labels keep the order in
  // which the ranges list them. Labels match without regard to case. A row or column with an empty label is left out.

  const MAX_REFERENCES = 100;
  const MAX_SOURCE_CELLS = 1000000;
  const MAX_RESULT_CELLS = 50000;
  // The cells of all the ranges together: the plan reads their labels and asks about each cell it may feed.
  const MAX_SOURCE_TOTAL = 4000000;
  // The references that feed the result cells over all of them (a run of rows is one reference): the length of the formulas the engine
  // gets. Result cells times the ranges is checked first, and the references the labels make are counted as they are made.
  const MAX_FEED = 500000;

  const fold = (text) => String(text ?? "").trim().toLowerCase();
  // A sheet name in a reference: the one policy of the formulas and the charts (`sheet-utils.js`), which quotes `Q1`, `TRUE`, `R1C1`,
  // a name with a space or an edge space and a name that is not ASCII.
  const quoteSheet = (name) => host.__EASYOFFICE_SHEET_UTILS__.quoteFormulaSheetName(name);

  // The range a reference text names: `Sheet2!$A$1:$C$5`, `A1:C5` (on `home`) or a defined name, `{ sheet, r1, c1, r2, c2 }`
  // (1-based), or `{ error }`: `ref` (not a range of this workbook) or `limit` (whole rows or columns, or too many cells).
  function parseReference(text, { home, sheets, names, maxRows, maxCols }) {
    const source = String(text ?? "").trim().replace(/^=/, "");
    if (source === "") return { error: "ref" };
    let at = names.parseRange(source);
    if (!at) {
      const local = names.parseAddress(source);
      if (local && source.indexOf("!") < 0) at = { sheet: home, ...local };
    }
    if (!at && /^[\p{L}_\\][\p{L}\p{N}_.]*$/u.test(source)) {
      const def = names.find(source, home);
      if (def) at = names.parseRange(def.refersTo);
    }
    if (!at) return { error: "ref" };
    const sheet = sheets.find((name) => names.fold(name) === names.fold(at.sheet));
    if (!sheet) return { error: "ref" };
    if (at.r2 > maxRows || at.c2 > maxCols || at.r2 === maxRows || at.c2 === maxCols) return { error: "limit" };
    if ((at.r2 - at.r1 + 1) * (at.c2 - at.c1 + 1) > MAX_SOURCE_CELLS) return { error: "limit" };
    return { sheet, r1: at.r1, c1: at.c1, r2: at.r2, c2: at.c2 };
  }

  // The text of a reference as the 모든 참조 list shows it: `Sheet2!$A$1:$C$5`.
  function referenceText(source, colName) {
    const corner = (r, c) => "$" + colName(c) + "$" + r;
    const body = source.r1 === source.r2 && source.c1 === source.c2 ? corner(source.r1, source.c1) : corner(source.r1, source.c1) + ":" + corner(source.r2, source.c2);
    return quoteSheet(source.sheet) + "!" + body;
  }

  // The labels of one axis in the order the sources list them: `{ order: [text], index: Map(folded -> position) }` and, per
  // source, a `Map(position -> [sheet index along the axis])`. `labelsOf(source)` gives `[[index, text]]` for the source.
  function collectLabels(sources, labelsOf) {
    const index = new Map();
    const order = [];
    const perSource = sources.map((source) => {
      const places = new Map();
      for (const [at, text] of labelsOf(source)) {
        const key = fold(text);
        if (key === "") continue;
        let slot = index.get(key);
        if (slot === undefined) {
          slot = order.length;
          index.set(key, slot);
          order.push(String(text).trim());
        }
        const list = places.get(slot);
        if (list) list.push(at);
        else places.set(slot, [at]);
      }
      return places;
    });
    return { order, perSource };
  }

  // `sources`: `[{ sheet, r1, c1, r2, c2 }]`. `options`: `{ useTop, useLeft }`. `read(sheet, row, col)` answers the cell's text and
  // `filled(sheet, row, col)` whether it holds anything. Answers `{ rows, cols, cells }` or `{ error }` (`none`, `limit`). A result
  // cell is `{ label }` for a label, `{ refs: [{ sheet, row, col }] }` for the cells it sums up (empty `refs`: nothing to show) or
  // `null` (the corner of a result with both label options).
  function plan(sources, options, read, filled) {
    const { useTop = false, useLeft = false } = options;
    if (!Array.isArray(sources) || sources.length === 0) return { error: "none" };
    if (sources.length > MAX_REFERENCES) return { error: "limit" };
    if (sources.reduce((n, s) => n + (s.r2 - s.r1 + 1) * (s.c2 - s.c1 + 1), 0) > MAX_SOURCE_TOTAL) return { error: "limit" };
    const heightOf = (s) => s.r2 - s.r1 + 1;
    const widthOf = (s) => s.c2 - s.c1 + 1;
    const dataTop = (s) => s.r1 + (useTop ? 1 : 0);
    const dataLeft = (s) => s.c1 + (useLeft ? 1 : 0);

    // The result's rows and columns: a label per row or column when the option is on, else one per position.
    const rowAxis = useLeft
      ? collectLabels(sources, (s) => Array.from({ length: Math.max(0, s.r2 - dataTop(s) + 1) }, (_, i) => [dataTop(s) + i, read(s.sheet, dataTop(s) + i, s.c1)]))
      : { order: Array.from({ length: Math.max(...sources.map((s) => heightOf(s) - (useTop ? 1 : 0)), 0) }, () => ""), perSource: null };
    const colAxis = useTop
      ? collectLabels(sources, (s) => Array.from({ length: Math.max(0, s.c2 - dataLeft(s) + 1) }, (_, i) => [dataLeft(s) + i, read(s.sheet, s.r1, dataLeft(s) + i)]))
      : { order: Array.from({ length: Math.max(...sources.map((s) => widthOf(s) - (useLeft ? 1 : 0)), 0) }, () => ""), perSource: null };

    const dataRows = rowAxis.order.length;
    const dataCols = colAxis.order.length;
    const rows = dataRows + (useTop ? 1 : 0);
    const cols = dataCols + (useLeft ? 1 : 0);
    if (rows * cols > MAX_RESULT_CELLS || dataRows * dataCols * sources.length > MAX_FEED) return { error: "limit" };

    // The source rows (columns) that feed result row (column) `k`: the labelled places, or the position `k`.
    const rowsFor = (si, k) => (rowAxis.perSource ? rowAxis.perSource[si].get(k) ?? [] : dataTop(sources[si]) + k <= sources[si].r2 ? [dataTop(sources[si]) + k] : []);
    const colsFor = (si, k) => (colAxis.perSource ? colAxis.perSource[si].get(k) ?? [] : dataLeft(sources[si]) + k <= sources[si].c2 ? [dataLeft(sources[si]) + k] : []);

    const cells = Array.from({ length: rows }, () => new Array(cols).fill(null));
    if (useTop) colAxis.order.forEach((text, k) => (cells[0][k + (useLeft ? 1 : 0)] = { label: text }));
    if (useLeft) rowAxis.order.forEach((text, k) => (cells[k + (useTop ? 1 : 0)][0] = { label: text }));
    let fed = 0;
    for (let i = 0; i < dataRows; i += 1) {
      for (let j = 0; j < dataCols; j += 1) {
        const refs = [];
        sources.forEach((s, si) => {
          const rs = rowsFor(si, i);
          if (rs.length === 0) return;
          for (const c of colsFor(si, j)) {
            // Rows that follow each other in a column are one reference (`B2:B9`).
            for (const r of rs.filter((row) => filled(s.sheet, row, c))) {
              const last = refs[refs.length - 1];
              if (last && last.sheet === s.sheet && last.col === c && last.endRow === r - 1) last.endRow = r;
              else refs.push({ sheet: s.sheet, row: r, col: c, endRow: r });
            }
          }
        });
        fed += refs.length;
        if (fed > MAX_FEED) return { error: "limit" };
        cells[i + (useTop ? 1 : 0)][j + (useLeft ? 1 : 0)] = { refs };
      }
    }
    return { rows, cols, cells };
  }

  // The `SUBTOTAL` formula of a list of references (`{ sheet, row, col, endRow }`: a cell, or a run of rows in a column), with `code` the
  // function's code, or `""` for a list with nothing in it.
  function formulaFor(code, refs, colName) {
    if (refs.length === 0) return "";
    const text = (r) => quoteSheet(r.sheet) + "!" + colName(r.col) + r.row + (r.endRow > r.row ? ":" + colName(r.col) + r.endRow : "");
    return "=SUBTOTAL(" + code + "," + refs.map(text).join(",") + ")";
  }

  // Whether the result at `at` (`{ row, col }`, 1-based top left) and `rows` x `cols` cells meets a source on `sheet`.
  function overlaps(sources, sheet, at, rows, cols, fold2) {
    return sources.some((s) => fold2(s.sheet) === fold2(sheet) && s.r1 < at.row + rows && s.r2 >= at.row && s.c1 < at.col + cols && s.c2 >= at.col);
  }

  host.__EASYOFFICE_SHEET_CONSOLIDATE__ = Object.freeze({ MAX_REFERENCES, MAX_SOURCE_CELLS, MAX_RESULT_CELLS, MAX_FEED, parseReference, referenceText, plan, formulaFor, overlaps });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
