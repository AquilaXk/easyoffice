// Clean-room DrawingML table merge grid (`ECMA-376-1` §21.1.3.16 `a:tc`, `PD-402` / `PD-415`):
// normalized merge spans, 32-bit row bitmask occupancy checks, range growth, merge, split and row/col shift.

(function (host) {
  "use strict";

  // Merged cells of a slide table (PD-402). A table element keeps `merges`: one `{ row, col, rowSpan, colSpan }`
  // per merge, matching `TableSpan` (`rich_slide_table.rs`). Merges outside `[MAX_ROWS, MAX_COLS]` or overlapping
  // earlier merges are dropped (fail-closed) using a 32-bit per-row occupancy bitmask.
  const MAX_ROWS = 64;
  const MAX_COLS = 32;

  const asInt = (v) => (Number.isInteger(v) && v >= 0 && v <= 65535 ? v : null);

  function colMaskOf(col, colSpan) {
    const base = 0xffffffff >>> (32 - colSpan);
    return (base << col) >>> 0;
  }

  // The merges that fit a `rows` x `cols` grid, in reading order, with no cell covered twice.
  function normalizeMerges(raw, rows, cols) {
    if (!Array.isArray(raw) || rows < 1 || cols < 1) return [];
    const maxR = Math.min(rows, MAX_ROWS);
    const maxC = Math.min(cols, MAX_COLS);
    const occupied = new Uint32Array(maxR);
    const limit = Math.min(raw.length, MAX_ROWS * MAX_COLS);
    const out = [];
    for (let i = 0; i < limit; i += 1) {
      const m = raw[i];
      const row = asInt(m?.row), col = asInt(m?.col), rowSpan = asInt(m?.rowSpan), colSpan = asInt(m?.colSpan);
      if (row === null || col === null || rowSpan === null || colSpan === null) continue;
      if (rowSpan < 1 || colSpan < 1 || (rowSpan === 1 && colSpan === 1)) continue;
      if (row + rowSpan > maxR || col + colSpan > maxC) continue;
      const mask = colMaskOf(col, colSpan);
      let overlaps = false;
      for (let r = row; r < row + rowSpan; r += 1) {
        if ((occupied[r] & mask) !== 0) { overlaps = true; break; }
      }
      if (overlaps) continue;
      for (let r = row; r < row + rowSpan; r += 1) occupied[r] = (occupied[r] | mask) >>> 0;
      out.push({ row, col, rowSpan, colSpan });
    }
    return out.sort((a, b) => a.row - b.row || a.col - b.col);
  }

  // `map[r][c]` is `{ origin: m }` at top-left, or `{ covered: m }` under an accepted merge.
  function coverMap(merges, rows, cols) {
    const map = Array.from({ length: rows }, () => Array.from({ length: cols }, () => null));
    for (const m of normalizeMerges(merges, rows, cols)) {
      for (let r = m.row; r < m.row + m.rowSpan; r += 1) {
        for (let c = m.col; c < m.col + m.colSpan; c += 1) {
          map[r][c] = r === m.row && c === m.col ? { origin: m } : { covered: m };
        }
      }
    }
    return map;
  }

  // A range `{ r0, c0, r1, c1 }` grown monotonically until no merge boundary crosses its edge.
  function growRange(range, merges) {
    let { r0, c0, r1, c1 } = range;
    for (let again = true; again;) {
      again = false;
      for (let i = 0; i < merges.length; i += 1) {
        const m = merges[i];
        const mR1 = m.row + m.rowSpan - 1;
        const mC1 = m.col + m.colSpan - 1;
        if (m.row > r1 || mR1 < r0 || m.col > c1 || mC1 < c0) continue;
        const nr0 = Math.min(r0, m.row), nc0 = Math.min(c0, m.col);
        const nr1 = Math.max(r1, mR1), nc1 = Math.max(c1, mC1);
        if (nr0 !== r0 || nc0 !== c0 || nr1 !== r1 || nc1 !== c1) {
          r0 = nr0; c0 = nc0; r1 = nr1; c1 = nc1;
          again = true;
        }
      }
    }
    return { r0, c0, r1, c1 };
  }

  // Merge `range` into a single cell (joining non-empty texts in reading order, bounded to 4096 chars).
  function mergeRange(rows, merges, range) {
    const onTable = (r, c) => Number.isInteger(r) && Number.isInteger(c) && r >= 0 && c >= 0 && r < rows.length && c < (rows[r]?.length ?? 0);
    if (!onTable(range?.r0, range?.c0) || !onTable(range?.r1, range?.c1)) return null;
    const cols = rows[0]?.length ?? 0;
    const valid = normalizeMerges(merges, rows.length, cols);
    const full = growRange(range, valid);
    if (full.r0 === full.r1 && full.c0 === full.c1) return null;
    const texts = [];
    const nextRows = rows.map((r) => [...r]);
    for (let r = full.r0; r <= full.r1; r += 1) {
      for (let c = full.c0; c <= full.c1; c += 1) {
        if (nextRows[r][c]) texts.push(nextRows[r][c]);
        nextRows[r][c] = "";
      }
    }
    nextRows[full.r0][full.c0] = texts.join("\n").slice(0, 4096);
    const inside = (m) => m.row >= full.r0 && m.row <= full.r1 && m.col >= full.c0 && m.col <= full.c1;
    const kept = valid.filter((m) => !inside(m));
    kept.push({ row: full.r0, col: full.c0, rowSpan: full.r1 - full.r0 + 1, colSpan: full.c1 - full.c0 + 1 });
    return { rows: nextRows, merges: normalizeMerges(kept, rows.length, cols), range: full };
  }

  // Split an existing merged cell back into unmerged grid cells (keeping text in origin cell).
  function splitAt(merges, rows, cols, at) {
    if (!at || !Number.isInteger(at.row) || !Number.isInteger(at.col)) return null;
    const list = normalizeMerges(merges, rows, cols);
    const hit = list.find((m) => at.row >= m.row && at.row < m.row + m.rowSpan && at.col >= m.col && at.col < m.col + m.colSpan);
    return hit ? list.filter((m) => m !== hit) : null;
  }

  // Split an unmerged cell `(at.row, at.col)` into two horizontal cells by inserting a grid column
  // and merging the new column into adjacent cells on all other rows (`ECMA-376` `a:tblGrid`).
  function splitUnmerged(rows, merges, at) {
    if (!at || !Number.isInteger(at.row) || !Number.isInteger(at.col)) return null;
    const rCount = rows.length;
    const cCount = rows[0]?.length ?? 0;
    if (at.row < 0 || at.row >= rCount || at.col < 0 || at.col >= cCount || cCount >= MAX_COLS) return null;
    const valid = normalizeMerges(merges, rCount, cCount);
    if (valid.some((m) => at.row >= m.row && at.row < m.row + m.rowSpan && at.col >= m.col && at.col < m.col + m.colSpan)) {
      return null;
    }
    const nextRows = rows.map((r) => {
      const copy = [...r];
      copy.splice(at.col + 1, 0, "");
      return copy;
    });
    const shifted = valid.map((m) => {
      if (m.col > at.col) return { ...m, col: m.col + 1 };
      if (m.col <= at.col && m.col + m.colSpan > at.col) return { ...m, colSpan: m.colSpan + 1 };
      return { ...m };
    });
    const nextCols = cCount + 1;
    const covered = coverMap(shifted, rCount, nextCols);
    for (let r = 0; r < rCount; r += 1) {
      if (r === at.row) continue;
      if (!covered[r][at.col] && !covered[r][at.col + 1]) {
        shifted.push({ row: r, col: at.col, rowSpan: 1, colSpan: 2 });
      }
    }
    return { rows: nextRows, merges: normalizeMerges(shifted, rCount, nextCols) };
  }

  // Adjust merge coordinates when a row or column is inserted (`delta = 1`) or removed (`delta = -1`).
  function shiftMerges(merges, axis, index, delta) {
    const [start, span] = axis === "row" ? ["row", "rowSpan"] : ["col", "colSpan"];
    return merges.map((m) => {
      const next = { ...m };
      if (m[start] >= index + (delta < 0 ? 1 : 0)) next[start] = m[start] + delta;
      else if (m[start] + m[span] > index) next[span] = m[span] + delta;
      return next;
    });
  }

  host.__EASYOFFICE_SLIDE_TABLE_SPAN__ = Object.freeze({ MAX_ROWS, MAX_COLS, normalizeMerges, coverMap, growRange, mergeRange, splitAt, splitUnmerged, shiftMerges });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
