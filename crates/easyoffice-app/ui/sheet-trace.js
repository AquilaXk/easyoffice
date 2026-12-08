(function (host) {
  "use strict";

  // 수식 > 참조되는 셀 추적 and 참조하는 셀 추적 (PD-448, PD-476): which cells a formula reads and which formulas read a cell,
  // including cross-sheet references (dashed line + sheet icon), error-cell red arrows, and live refresh after edits.
  // The arrows are a view of the window and are not saved. Every request is bounded: a workbook with more formulas than
  // `MAX_SCANNED_FORMULAS` is not scanned, and a trace that would carry more than `MAX_ARROWS` arrows is refused as a whole.

  const MAX_ARROWS = 256;
  const MAX_SCANNED_FORMULAS = 100000;
  const MAX_SCANNED_REFS = 400000; // the references of those formulas together
  const MAX_LEVELS = 64; // a click adds one level; a longer chain than this is not followed
  const ERROR_RE = /^#(?:DIV\/0!|N\/A|NAME\?|NULL!|NUM!|REF!|VALUE!|SPILL!|CALC!|BLOCKED!|CONNECT!)$/;

  const unquote = (name) => (name.startsWith("'") ? name.slice(1, -1).replace(/''/g, "'") : name);
  const isErrorValue = (v) => ERROR_RE.test(String(v ?? "").trim());

  function refBox(ref, grid, extent) {
    const [first, second = first] = ref.replaceAll("$", "").split(":");
    const a = grid.parseRef(first);
    const b = grid.parseRef(second);
    if (a && b) {
      return { r1: Math.min(a.row, b.row), c1: Math.min(a.col, b.col), r2: Math.max(a.row, b.row), c2: Math.max(a.col, b.col) };
    }
    if (/^[A-Za-z]+$/.test(first) && /^[A-Za-z]+$/.test(second)) {
      const [c1, c2] = [grid.colIndex(first), grid.colIndex(second)].sort((x, y) => x - y);
      return { r1: 1, c1, r2: Math.max(1, extent.rows), c2 };
    }
    if (/^\d+$/.test(first) && /^\d+$/.test(second)) {
      const [r1, r2] = [Number(first), Number(second)].sort((x, y) => x - y);
      return { r1, c1: 1, r2, c2: Math.max(1, extent.cols) };
    }
    return null;
  }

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
      const box = refBox(ref, grid, extent);
      if (box) boxes.push(box);
    }
    return boxes;
  }

  // References in `formula` targeting a sheet other than `sheetName`: `{ sheet, ref, box }`.
  function externalRefsOf(formula, sheetName, extent = { rows: 1000, cols: 26 }) {
    const tokens = host.__EASYOFFICE_SHEET_REF_TOKENS__.TOKEN_RE;
    const grid = host.__EASYOFFICE_SHEET_GRID_UTILS__;
    const mine = sheetName.toLowerCase();
    const out = [];
    for (const m of String(formula).matchAll(tokens)) {
      const [, prefix, ref] = m;
      if (ref === undefined || !prefix) continue;
      const name = unquote(prefix.slice(0, -1));
      if (!name || name.toLowerCase() === mine) continue;
      const box = refBox(ref, grid, extent);
      if (!box) continue;
      out.push({ sheet: name, ref: ref.replaceAll("$", ""), box });
    }
    return out;
  }

  const inside = (box, row, col) => row >= box.r1 && row <= box.r2 && col >= box.c1 && col <= box.c2;

  function cellValueAt(map, row, col, refOf) {
    if (!map) return "";
    const key = refOf ? refOf(row, col) : host.__EASYOFFICE_SHEET_GRID_UTILS__.refOf(row, col);
    return map[key]?.value ?? "";
  }

  function boxHasError(map, box, refOf) {
    if (!map) return false;
    const cells = (box.r2 - box.r1 + 1) * (box.c2 - box.c1 + 1);
    if (cells <= 256) {
      for (let r = box.r1; r <= box.r2; r += 1) {
        for (let c = box.c1; c <= box.c2; c += 1) {
          if (isErrorValue(cellValueAt(map, r, c, refOf))) return true;
        }
      }
      return false;
    }
    const grid = host.__EASYOFFICE_SHEET_GRID_UTILS__;
    for (const ref of Object.keys(map)) {
      if (!isErrorValue(map[ref]?.value)) continue;
      const p = grid.parseRef(ref);
      if (p && inside(box, p.row, p.col)) return true;
    }
    return false;
  }

  function findSheetMap(sheets, targetName) {
    if (!sheets || !targetName) return null;
    if (Object.hasOwn(sheets, targetName)) return sheets[targetName];
    const lower = targetName.toLowerCase();
    const found = Object.keys(sheets).find((k) => k.toLowerCase() === lower);
    return found ? sheets[found] : null;
  }

  // The formula cells of the sheet as `{ row, col, ref, formula }`, or null when there are more than the scan allows.
  function formulaCells(map, parseRef, budget) {
    const out = [];
    for (const ref of Object.keys(map || {})) {
      const formula = map[ref]?.formula;
      if (!formula) continue;
      if (budget.formulas >= MAX_SCANNED_FORMULAS) return null;
      budget.formulas += 1;
      const p = parseRef(ref);
      if (p) out.push({ row: p.row, col: p.col, ref, formula });
    }
    return out;
  }

  function spanCoversSheet(spanName, sheetNames, targetLower) {
    const colon = spanName.indexOf(":");
    if (colon < 0 || !sheetNames.length) return false;
    const a = spanName.slice(0, colon).toLowerCase();
    const b = spanName.slice(colon + 1).toLowerCase();
    const ia = sheetNames.findIndex((s) => s.toLowerCase() === a);
    const ib = sheetNames.findIndex((s) => s.toLowerCase() === b);
    const it = sheetNames.findIndex((s) => s.toLowerCase() === targetLower);
    if (ia < 0 || ib < 0 || it < 0) return false;
    return it >= Math.min(ia, ib) && it <= Math.max(ia, ib);
  }

  // The arrows of `levels` steps from the cell `at`: toward the cells it reads (`precedents`) or the formulas that read it
  // (`dependents`). Same-sheet arrows are `{ from: box, to: { row, col }, isError }`; cross-sheet references emit
  // `{ kind: "external", direction, anchor: { row, col }, refs: [{ sheet, ref }], isError }`.
  function trace({ map, sheets, sheetName, at, direction, levels, extent, parseRef, refOf }) {
    const budget = { formulas: 0 };
    const cells = formulaCells(map, parseRef, budget);
    if (cells === null) return { refused: "scan" };
    const byPos = new Map(cells.map((c) => [c.row + "," + c.col, c]));
    const refList = direction === "dependents" ? [] : null;
    const extDepList = direction === "dependents" && sheets ? [] : null;
    for (const cell of refList ? cells : []) {
      for (const box of boxesOf(cell.formula, sheetName, extent)) refList.push({ box, cell });
      if (refList.length > MAX_SCANNED_REFS) return { refused: "scan" };
    }
    if (extDepList) {
      const sheetNames = Object.keys(sheets);
      const mineLower = sheetName.toLowerCase();
      let scannedRefs = refList ? refList.length : 0;
      for (const otherName of sheetNames) {
        if (otherName.toLowerCase() === mineLower) continue;
        const otherCells = formulaCells(sheets[otherName], parseRef, budget);
        if (otherCells === null) return { refused: "scan" };
        for (const oc of otherCells) {
          for (const ext of externalRefsOf(oc.formula, otherName, extent)) {
            scannedRefs += 1;
            if (scannedRefs > MAX_SCANNED_REFS) return { refused: "scan" };
            if (ext.sheet.toLowerCase() === mineLower || spanCoversSheet(ext.sheet, sheetNames, mineLower)) {
              extDepList.push({ box: ext.box, sheet: otherName, ref: oc.ref, value: sheets[otherName]?.[oc.ref]?.value ?? "" });
            }
          }
        }
      }
    }

    const step = (cell) => {
      if (direction === "dependents") {
        const from = { r1: cell.row, c1: cell.col, r2: cell.row, c2: cell.col };
        const fromErr = isErrorValue(cellValueAt(map, cell.row, cell.col, refOf));
        const local = refList
          .filter(({ box }) => inside(box, cell.row, cell.col))
          .map(({ cell: c }) => ({
            from,
            to: { row: c.row, col: c.col },
            isError: fromErr || isErrorValue(cellValueAt(map, c.row, c.col, refOf)),
          }));
        const extHits = extDepList ? extDepList.filter(({ box }) => inside(box, cell.row, cell.col)) : [];
        if (extHits.length > 0) {
          local.push({
            kind: "external",
            direction: "dependents",
            anchor: { row: cell.row, col: cell.col },
            refs: extHits.map(({ sheet, ref }) => ({ sheet, ref })),
            isError: fromErr || extHits.some((h) => isErrorValue(h.value)),
          });
        }
        return local;
      }
      const own = byPos.get(cell.row + "," + cell.col);
      if (!own) return [];
      const toErr = isErrorValue(cellValueAt(map, cell.row, cell.col, refOf));
      const local = boxesOf(own.formula, sheetName, extent).map((from) => ({
        from,
        to: { row: cell.row, col: cell.col },
        isError: toErr || boxHasError(map, from, refOf),
      }));
      const extRefs = externalRefsOf(own.formula, sheetName, extent);
      if (extRefs.length > 0) {
        const extErr = toErr || extRefs.some((e) => boxHasError(findSheetMap(sheets, e.sheet), e.box, refOf));
        local.push({
          kind: "external",
          direction: "precedents",
          anchor: { row: cell.row, col: cell.col },
          refs: extRefs.map(({ sheet, ref }) => ({ sheet, ref })),
          isError: extErr,
        });
      }
      return local;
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
          if (arrow.kind === "external") continue;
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

  host.__EASYOFFICE_SHEET_TRACE__ = {
    MAX_ARROWS,
    MAX_SCANNED_FORMULAS,
    MAX_SCANNED_REFS,
    MAX_LEVELS,
    ERROR_RE,
    isErrorValue,
    boxesOf,
    externalRefsOf,
    trace,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
