// Worksheet Paste Special planner (PD-206): computes tiled destination edits, merge rectangles,
// column widths, and transposed coordinates/references across `all`, `values`, `formats`,
// `formulas`, and `widths` modes under strict cell-count and merge-count limits.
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
    const cells = [];
    for (let j = 0; j < snap.cols; j += 1) cells.push(snap.cells.map((row) => row[j]));
    return cells;
  }

  // Computes repeated copy anchor rectangles when target dimensions cleanly divide source dimensions.
  function getRepeatRange(source, target, strict = false) {
    const srcRows = source.endRow - source.startRow + 1;
    const srcCols = source.endColumn - source.startColumn + 1;
    const dstRows = target.endRow - target.startRow + 1;
    const dstCols = target.endColumn - target.startColumn + 1;
    const repeatRelativeRange = { startRow: 0, endRow: srcRows - 1, startColumn: 0, endColumn: srcCols - 1 };
    const fitRows = dstRows % srcRows === 0 ? dstRows / srcRows : 0;
    const fitCols = dstCols % srcCols === 0 ? dstCols / srcCols : 0;
    const tiles = [];
    const tileAt = (rOff, cOff) => ({
      repeatRelativeRange,
      startRange: {
        startRow: target.startRow + rOff,
        endRow: target.startRow + rOff,
        startColumn: target.startColumn + cOff,
        endColumn: target.startColumn + cOff,
      },
    });
    if (fitRows && fitCols) {
      for (let ri = 0; ri < fitRows; ri += 1) {
        for (let ci = 0; ci < fitCols; ci += 1) {
          tiles.push(tileAt(srcRows * ri, srcCols * ci));
        }
      }
    } else if (!strict && fitRows) {
      for (let ri = 0; ri < fitRows; ri += 1) tiles.push(tileAt(srcRows * ri, 0));
    } else if (!strict && fitCols) {
      for (let ci = 0; ci < fitCols; ci += 1) tiles.push(tileAt(0, srcCols * ci));
    } else {
      tiles.push(tileAt(0, 0));
    }
    return tiles;
  }

  // The size of the block as it lands (rows and columns turned over when asked) and the copies of it
  // the `target` selection takes: `{ outRows, outCols, tiles }`, each tile `{ row, col }` its top left cell (1-based).
  function layoutOf(snap, transpose, target) {
    const outRows = transpose ? snap.cols : snap.cells.length;
    const outCols = transpose ? snap.cells.length : snap.cols;
    if (outRows === 0 || outCols === 0) return { outRows, outCols, tiles: [] };
    const source = { startRow: 0, endRow: outRows - 1, startColumn: 0, endColumn: outCols - 1 };
    const aim = { startRow: target.r1, endRow: target.r2, startColumn: target.c1, endColumn: target.c2 };
    const tiles = getRepeatRange(source, aim, true).map((t) => ({ row: t.startRange.startRow, col: t.startRange.startColumn }));
    return { outRows, outCols, tiles };
  }

  // How many copies of a block of `outRows` x `outCols` the `target` takes, without listing them (`getRepeatRange` strict).
  function repeatCount(outRows, outCols, target) {
    const rows = target.r2 - target.r1 + 1;
    const cols = target.c2 - target.c1 + 1;
    return rows % outRows === 0 && cols % outCols === 0 ? (rows / outRows) * (cols / outCols) : 1;
  }

  const carriesMerges = (snap, mode) => (mode === "all" || mode === "formats") && (snap.rows !== null || snap.rich === true) && (snap.merges || []).length > 0;

  /**
   * Why a paste is not made: `"cells"` when it would write over two million cells, `"merges"` when it would add more merges
   * than a sheet holds, else null. Counts by arithmetic: nothing is built.
   */
  function refusalOf(opts) {
    const { snap, mode, transpose, target } = opts;
    if (mode === "widths" || snap.cells.length === 0) return null;
    const outRows = transpose ? snap.cols : snap.cells.length;
    const outCols = transpose ? snap.cells.length : snap.cols;
    if (outRows === 0 || outCols === 0) return null;
    const copies = repeatCount(outRows, outCols, target);
    if (copies * outRows * outCols > MAX_PASTE_CELLS) return "cells";
    if (carriesMerges(snap, mode) && copies * snap.merges.length > maxMerges()) return "merges";
    return null;
  }

  // The area a paste covers: the copies together, from the target's top left.
  function areaOf(snap, transpose, target) {
    const { outRows, outCols, tiles } = layoutOf(snap, transpose, target);
    if (tiles.length === 0) return { r1: target.r1, c1: target.c1, r2: target.r1, c2: target.c1 };
    const last = tiles[tiles.length - 1];
    return { r1: target.r1, c1: target.c1, r2: last.row + outRows - 1, c2: last.col + outCols - 1 };
  }

  // The merges a paste of `mode` writes: `clear` is the area whose merges go, `add` the merges of the copies (the grid's
  // own, 1-based); none for the modes that leave the format alone. A merge that leaves the grid is not written.
  function planMerges(opts) {
    const { snap, mode, transpose, target, grid } = opts;
    // Text from outside has no format: it leaves the merges where they are.
    if ((mode !== "all" && mode !== "formats") || !snap.cells.length || (snap.rows === null && snap.rich !== true)) return null;
    if (refusalOf(opts) === "merges") return { refused: "merges" };
    const area = areaOf(snap, transpose, target);
    const add = [];
    const { tiles } = layoutOf(snap, transpose, target);
    for (const tile of tiles) {
      for (const m of snap.merges || []) {
        const [r1, c1, r2, c2] = transpose ? [m.c1, m.r1, m.c2, m.r2] : [m.r1, m.c1, m.r2, m.c2];
        const rect = { r1: tile.row + r1, c1: tile.col + c1, r2: tile.row + r2, c2: tile.col + c2 };
        if (rect.r2 <= grid.MAX_ROWS && rect.c2 <= grid.MAX_COLS) add.push(rect);
      }
    }
    return { clear: area, add };
  }

  // The writes of pasting `snap` at `target` ({ r1, c1, r2, c2 }): `{ edits, widths, clipped }`.
  // `getEntry(ref)` reads the target cell (the format mode keeps its content); `shiftFormula` moves
  // the relative references of a formula; `isFormulaStr` tells a typed formula from text.
  function planPaste(opts) {
    const { snap, mode, transpose, target, getEntry, shiftFormula, isFormulaStr, grid } = opts;
    const copied = snap.rows !== null;
    const rich = copied || snap.rich === true;
    const cells = transpose ? transposed(snap) : snap.cells;
    const { outRows, outCols, tiles } = layoutOf(snap, transpose, target);
    const result = { edits: [], widths: null, clipped: 0 };
    if (mode === "widths") {
      result.widths = rich && snap.widths.length > 0 ? widthsOf(snap, target, grid) : null;
      return result;
    }
    for (const tile of tiles) {
      for (let i = 0; i < outRows; i += 1) {
        for (let j = 0; j < outCols; j += 1) {
          const row = tile.row + i;
          const col = tile.col + j;
          if (row > grid.MAX_ROWS || col > grid.MAX_COLS) {
            result.clipped += 1;
            continue;
          }
          const edit = writeOf(cells[i][j], mode, copied, rich, isFormulaStr);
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
    return result;
  }

  // One cell's write for a mode. `from` is null for an empty source cell: it empties what it
  // covers. Null when the mode has nothing to write for the block.
  function writeOf(from, mode, copied, rich, isFormulaStr) {
    if (!rich && (mode === "formats" || mode === "widths")) return null;
    // A result of a copied array formula is not pasted next to it (PD-217); a values paste writes it.
    if (from?.spillChild && (mode === "all" || mode === "formulas")) return null;
    const value = String(from?.value ?? "");
    // A cell the source marks as text (`t: "s"`) stays text even when it reads like a formula.
    const pinned = rich && from?.t === "s";
    const formula = from?.formula || (!copied && mode !== "values" && !pinned && isFormulaStr(value) ? value : "");
    const text = formula ? "" : value;
    const t = rich && !formula && from?.t ? from.t : undefined;
    const ph = !formula && from?.ph && from.ph.b === text ? from.ph : null;
    if (mode === "values") return t ? { value, formula: "", t, ph: null } : { value, formula: "", ph: null };
    if (mode === "formats") return { value: "", formula: "", style: plainStyle(from?.style) };
    if (mode === "formulas") return t ? { value: text, formula, t, ph: null } : { value: text, formula, ph: null };
    // A block from outside with formats (a table of HTML) brings its styles and leaves the cell's hyperlink.
    if (!copied) {
      if (!rich) return { value: text, formula, ph: null };
      return t ? { value: text, formula, t, style: plainStyle(from?.style), ph: null } : { value: text, formula, style: plainStyle(from?.style), ph: null };
    }
    // A plain paste brings the source's hyperlink or none; the special pastes of values, formulas and formats leave the
    // hyperlink of the cell they land on (PD-218).
    return t
      ? { value: text, formula, t, style: plainStyle(from?.style), link: from?.link ?? null, ph }
      : { value: text, formula, style: plainStyle(from?.style), link: from?.link ?? null, ph };
  }

  // Column widths of the pasted columns by column; a source column at the default width resets the
  // target column. Hidden source columns carry the default width.
  function widthsOf(snap, target, grid) {
    const out = {};
    for (let j = 0; j < snap.cols; j += 1) {
      const col = target.c1 + j;
      if (col > grid.MAX_COLS) break;
      out[col] = snap.widths[j] || grid.DEFAULT_COL_W;
    }
    return out;
  }

  host.__EASYOFFICE_SHEET_PASTE_CORE__ = { MODES, MAX_PASTE_CELLS, planPaste, planMerges, refusalOf, areaOf, getRepeatRange, transposed, plainStyle };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
