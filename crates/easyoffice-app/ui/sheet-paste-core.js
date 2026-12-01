// Worksheet Paste Special planner (PD-206): computes exact block tiling, merge rectangles,
// column widths, and transposed coordinates/formulas across `all`, `values`, `formats`,
// `formulas`, and `widths` modes under strict cell-count and merge-count budgets.
(function (host) {
  "use strict";

  const MODES = Object.freeze(["all", "values", "formats", "formulas", "widths"]);
  const MAX_PASTE_CELLS = 2000000;
  const DEFAULT_MAX_MERGES = 100000;
  const maxMerges = () => host.__EASYOFFICE_SHEET_LAYOUT__?.MAX_MERGES ?? DEFAULT_MAX_MERGES;

  function plainStyle(style) {
    if (!style || !style.frozenPanes) return style || null;
    const { frozenPanes, ...rest } = style;
    return Object.values(rest).some(Boolean) ? rest : null;
  }

  function transposed(snap) {
    const out = new Array(snap.cols);
    for (let c = 0; c < snap.cols; c += 1) {
      const row = new Array(snap.cells.length);
      for (let r = 0; r < snap.cells.length; r += 1) row[r] = snap.cells[r][c];
      out[c] = row;
    }
    return out;
  }

  // Exact rectangular tiling grid when `target` is an integer multiple of block dimensions;
  // otherwise a single copy anchored at `target` top-left (`1x1`).
  function tilingGrid(snap, transpose, target) {
    const outRows = transpose ? snap.cols : snap.cells.length;
    const outCols = transpose ? snap.cells.length : snap.cols;
    if (outRows === 0 || outCols === 0) {
      return { outRows, outCols, repRows: 0, repCols: 0 };
    }
    const spanRows = target.r2 - target.r1 + 1;
    const spanCols = target.c2 - target.c1 + 1;
    const exactFit = spanRows % outRows === 0 && spanCols % outCols === 0;
    return {
      outRows,
      outCols,
      repRows: exactFit ? spanRows / outRows : 1,
      repCols: exactFit ? spanCols / outCols : 1,
    };
  }

  const carriesMerges = (snap, mode) =>
    (mode === "all" || mode === "formats") &&
    (snap.rows !== null || snap.rich === true) &&
    (snap.merges || []).length > 0;

  /**
   * Checks cell and merge capacity limits before allocating edit plans.
   * Returns `"cells"`, `"merges"`, or `null`.
   */
  function refusalOf(opts) {
    const { snap, mode, transpose, target } = opts;
    if (mode === "widths" || snap.cells.length === 0) return null;
    const { outRows, outCols, repRows, repCols } = tilingGrid(snap, transpose, target);
    if (repRows === 0 || repCols === 0) return null;
    const copies = repRows * repCols;
    if (copies * outRows * outCols > MAX_PASTE_CELLS) return "cells";
    if (carriesMerges(snap, mode) && copies * snap.merges.length > maxMerges()) return "merges";
    return null;
  }

  // Full covered 1-based destination box across all tiled copies.
  function areaOf(snap, transpose, target) {
    const { outRows, outCols, repRows, repCols } = tilingGrid(snap, transpose, target);
    if (repRows === 0 || repCols === 0) {
      return { r1: target.r1, c1: target.c1, r2: target.r1, c2: target.c1 };
    }
    return {
      r1: target.r1,
      c1: target.c1,
      r2: target.r1 + repRows * outRows - 1,
      c2: target.c1 + repCols * outCols - 1,
    };
  }

  // Computes `{ clear, add }` merge edits for modes carrying formatting (`all` / `formats`).
  function planMerges(opts) {
    const { snap, mode, transpose, target, grid } = opts;
    if ((mode !== "all" && mode !== "formats") || !snap.cells.length || (snap.rows === null && snap.rich !== true)) {
      return null;
    }
    if (refusalOf(opts) === "merges") return { refused: "merges" };
    const tiling = tilingGrid(snap, transpose, target);
    const { outRows, outCols, repRows, repCols } = tiling;
    const clear = {
      r1: target.r1,
      c1: target.c1,
      r2: target.r1 + repRows * outRows - 1,
      c2: target.c1 + repCols * outCols - 1,
    };
    const add = [];
    const srcMerges = snap.merges || [];
    for (let tr = 0; tr < repRows; tr += 1) {
      const baseR = target.r1 + tr * outRows;
      for (let tc = 0; tc < repCols; tc += 1) {
        const baseC = target.c1 + tc * outCols;
        for (let mIdx = 0; mIdx < srcMerges.length; mIdx += 1) {
          const m = srcMerges[mIdx];
          const r1 = baseR + (transpose ? m.c1 : m.r1);
          const c1 = baseC + (transpose ? m.r1 : m.c1);
          const r2 = baseR + (transpose ? m.c2 : m.r2);
          const c2 = baseC + (transpose ? m.r2 : m.c2);
          if (r2 <= grid.MAX_ROWS && c2 <= grid.MAX_COLS) add.push({ r1, c1, r2, c2 });
        }
      }
    }
    return { clear, add };
  }

  function emitCellWrite(from, mode, copied, rich, isFormulaStr) {
    if (!rich && (mode === "formats" || mode === "widths")) return null;
    if (from?.spillChild && (mode === "all" || mode === "formulas")) return null;
    const value = String(from?.value ?? "");
    const pinned = rich && from?.t === "s";
    const formula = from?.formula || (!copied && mode !== "values" && !pinned && isFormulaStr(value) ? value : "");
    const text = formula ? "" : value;
    const t = rich && !formula && from?.t ? from.t : undefined;
    const ph = !formula && from?.ph && from.ph.b === text ? from.ph : null;
    if (mode === "values") return t ? { value, formula: "", t, ph: null } : { value, formula: "", ph: null };
    if (mode === "formats") return { value: "", formula: "", style: plainStyle(from?.style) };
    if (mode === "formulas") return t ? { value: text, formula, t, ph: null } : { value: text, formula, ph: null };
    if (!copied) {
      const style = plainStyle(from?.style);
      return !rich ? { value: text, formula, ph: null } : t ? { value: text, formula, t, style, ph: null } : { value: text, formula, style, ph: null };
    }
    const base = { value: text, formula, style: plainStyle(from?.style), link: from?.link ?? null, ph };
    if (t) base.t = t;
    return base;
  }

  function planColumnWidths(snap, target, grid) {
    const out = {};
    for (let j = 0; j < snap.cols; j += 1) {
      const col = target.c1 + j;
      if (col > grid.MAX_COLS) break;
      out[col] = snap.widths[j] || grid.DEFAULT_COL_W;
    }
    return out;
  }

  /**
   * Plans cell/width mutations for pasting `snap` at 1-based `target` box.
   */
  function planPaste(opts) {
    const { snap, mode, transpose, target, getEntry, shiftFormula, isFormulaStr, grid } = opts;
    const copied = snap.rows !== null;
    const rich = copied || snap.rich === true;
    const result = { edits: [], widths: null, clipped: 0 };
    if (mode === "widths") {
      result.widths = rich && snap.widths.length > 0 ? planColumnWidths(snap, target, grid) : null;
      return result;
    }
    const cells = transpose ? transposed(snap) : snap.cells;
    const { outRows, outCols, repRows, repCols } = tilingGrid(snap, transpose, target);
    for (let tr = 0; tr < repRows; tr += 1) {
      const baseR = target.r1 + tr * outRows;
      for (let tc = 0; tc < repCols; tc += 1) {
        const baseC = target.c1 + tc * outCols;
        for (let i = 0; i < outRows; i += 1) {
          const row = baseR + i;
          if (row > grid.MAX_ROWS) {
            result.clipped += outCols;
            continue;
          }
          for (let j = 0; j < outCols; j += 1) {
            const col = baseC + j;
            if (col > grid.MAX_COLS) {
              result.clipped += 1;
              continue;
            }
            const edit = emitCellWrite(cells[i][j], mode, copied, rich, isFormulaStr);
            if (!edit) continue;
            const ref = grid.refOf(row, col);
            if (copied && edit.formula) {
              const srcRow = snap.rows[transpose ? j : i];
              const srcCol = snap.c1 + (transpose ? i : j);
              const turn = transpose ? { fromRow: srcRow, fromCol: srcCol, toRow: row, toCol: col } : undefined;
              edit.formula = shiftFormula(edit.formula, row - srcRow, col - srcCol, turn);
            }
            if (mode === "formats") {
              const now = getEntry(ref);
              edit.value = now?.value ?? "";
              edit.formula = now?.formula ?? "";
              if (now?.t) edit.t = now.t;
              if (now?.ph) edit.ph = now.ph;
            }
            edit.ref = ref;
            result.edits.push(edit);
          }
        }
      }
    }
    return result;
  }

  host.__EASYOFFICE_SHEET_PASTE_CORE__ = { MODES, MAX_PASTE_CELLS, planPaste, planMerges, refusalOf, areaOf, transposed, plainStyle };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
