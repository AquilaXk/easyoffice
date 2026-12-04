(function (host) {
  "use strict";

  // 수식 > 참조되는 셀 추적 and 참조하는 셀 추적 (PD-448): which cells a formula reads and which formulas read a cell, on the
  // sheet that is shown. The arrows are a view of the window and are not saved. A reference of another sheet, a defined name
  // and a structured reference name no cell of this sheet and give no arrow. Every request is bounded: a sheet with more
  // formulas than `MAX_SCANNED_FORMULAS` is not scanned, and a trace that would carry more than `MAX_ARROWS` arrows is refused
  // as a whole, so a hostile workbook cannot make a click cost more than one bounded pass per level.

  const MAX_ARROWS = 256;
  const MAX_SCANNED_FORMULAS = 100000;
  const MAX_SCANNED_REFS = 400000; // the references of those formulas together
  const MAX_LEVELS = 64; // a click adds one level; a longer chain than this is not followed

  const unquote = (name) => (name.startsWith("'") ? name.slice(1, -1).replace(/''/g, "'") : name);

  // The boxes `{ r1, c1, r2, c2 }` (1-based, inclusive) of this sheet that the formula text names. `extent` `{ rows, cols }` is
  // the used part of the sheet, which a whole column or row reference is cut to.
  function boxesOf(formula, sheetName, extent) {
    const tokens = host.__EASYOFFICE_SHEET_REF_TOKENS__.TOKEN_RE;
    const grid = host.__EASYOFFICE_SHEET_GRID_UTILS__;
    const mine = sheetName.toLowerCase();
    const boxes = [];
    for (const m of String(formula).matchAll(tokens)) {
      const [, prefix, ref] = m;
      if (ref === undefined) continue;
      if (prefix) {
        const name = unquote(prefix.slice(0, -1));
        if (name.includes(":") && !prefix.startsWith("'")) continue;
        if (name.toLowerCase() !== mine) continue;
      }
      const [first, second = first] = ref.replaceAll("$", "").split(":");
      const a = grid.parseRef(first);
      const b = grid.parseRef(second);
      if (a && b) {
        boxes.push({ r1: Math.min(a.row, b.row), c1: Math.min(a.col, b.col), r2: Math.max(a.row, b.row), c2: Math.max(a.col, b.col) });
      } else if (/^[A-Za-z]+$/.test(first) && /^[A-Za-z]+$/.test(second)) {
        const [c1, c2] = [grid.colIndex(first), grid.colIndex(second)].sort((x, y) => x - y);
        boxes.push({ r1: 1, c1, r2: Math.max(1, extent.rows), c2 });
      } else if (/^\d+$/.test(first) && /^\d+$/.test(second)) {
        const [r1, r2] = [Number(first), Number(second)].sort((x, y) => x - y);
        boxes.push({ r1, c1: 1, r2, c2: Math.max(1, extent.cols) });
      }
    }
    return boxes;
  }

  const inside = (box, row, col) => row >= box.r1 && row <= box.r2 && col >= box.c1 && col <= box.c2;

  // The formula cells of the sheet as `{ row, col, ref, formula }`, or null when there are more than the scan allows.
  function formulaCells(map, parseRef) {
    const out = [];
    for (const ref of Object.keys(map)) {
      const formula = map[ref]?.formula;
      if (!formula) continue;
      if (out.length >= MAX_SCANNED_FORMULAS) return null;
      const p = parseRef(ref);
      if (p) out.push({ row: p.row, col: p.col, ref, formula });
    }
    return out;
  }

  // The arrows `{ from: box, to: { row, col } }` of `levels` steps from the cell `at`: toward the cells it reads
  // (`direction` "precedents") or the formulas that read it ("dependents"). `{ refused }` names why a trace is not drawn:
  // "scan" (too many formulas) or "arrows" (too many arrows). A cell the trace meets twice is followed once.
  function trace({ map, sheetName, at, direction, levels, extent, parseRef }) {
    const cells = formulaCells(map, parseRef);
    if (cells === null) return { refused: "scan" };
    const byPos = new Map(cells.map((c) => [c.row + "," + c.col, c]));
    // Each reference of each formula once: the dependents of a cell are found in one pass over this list.
    const refList = direction === "dependents" ? [] : null;
    for (const cell of refList ? cells : []) {
      for (const box of boxesOf(cell.formula, sheetName, extent)) refList.push({ box, cell });
      if (refList.length > MAX_SCANNED_REFS) return { refused: "scan" };
    }
    const step = (cell) => {
      if (direction === "dependents") {
        const from = { r1: cell.row, c1: cell.col, r2: cell.row, c2: cell.col };
        return refList.filter(({ box }) => inside(box, cell.row, cell.col)).map(({ cell: c }) => ({ from, to: { row: c.row, col: c.col } }));
      }
      const own = byPos.get(cell.row + "," + cell.col);
      return own ? boxesOf(own.formula, sheetName, extent).map((from) => ({ from, to: { row: cell.row, col: cell.col } })) : [];
    };
    const arrows = [];
    const seen = new Set([at.row + "," + at.col]);
    let frontier = [{ row: at.row, col: at.col }];
    for (let level = 0; level < Math.min(levels, MAX_LEVELS) && frontier.length > 0; level += 1) {
      const next = [];
      for (const cell of frontier) {
        for (const arrow of step(cell)) {
          arrows.push(arrow);
          if (arrows.length > MAX_ARROWS) return { refused: "arrows" };
          // The cells the next level starts from: the formulas inside a box read, or the formula that reads.
          const peers = direction === "dependents" ? [arrow.to] : cells.filter((c) => inside(arrow.from, c.row, c.col));
          for (const peer of peers) {
            const key = peer.row + "," + peer.col;
            if (!seen.has(key)) {
              seen.add(key);
              next.push(peer);
            }
          }
        }
      }
      frontier = next;
    }
    return { arrows };
  }

  host.__EASYOFFICE_SHEET_TRACE__ = { MAX_ARROWS, MAX_SCANNED_FORMULAS, MAX_SCANNED_REFS, MAX_LEVELS, boxesOf, trace };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
