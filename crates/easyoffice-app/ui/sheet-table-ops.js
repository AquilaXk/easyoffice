// Worksheet table lifecycle and deduplication planner (PD-231, PD-237, PD-242) per
// ECMA-376 Part 1 §18.5.1 (`table`, `tableColumn`, `tableStyleInfo`): handles creation,
// range resizing, neighbor-typing expansion, unique `표N` naming, and typed-key row dedupe.
(function (host) {
  "use strict";

  const MAX_TABLES = 1000;
  const MAX_COLUMNS_TOTAL = 65536;
  const MAX_ROW = 1048576;
  const MAX_COL = 16384;
  const MAX_TEXT = 255;
  const MAX_DEDUPE_ROWS = 200000;
  const DEFAULT_COLUMN = "Column";
  const DEFAULT_TABLE = "표";
  const DEFAULT_STYLE = "TableStyleMedium2";

  const MESSAGES = {
    range: "범위가 올바르지 않음",
    sheet: "현재 시트의 범위만 가능",
    tables: "다른 표와 겹치는 범위에는 표를 만들 수 없음",
    merges: "병합된 칸이 있는 범위에는 표를 만들 수 없음",
    filter: "필터가 있는 범위에는 표를 만들 수 없음",
    limit: "표는 1,000개까지",
    columns: "표의 열은 모두 65,536개까지",
    bottom: "시트의 끝에는 표를 만들 수 없음",
    header: "머리글 행은 같은 행에 있어야 함",
    apart: "새 범위는 원래 범위와 겹쳐야 함",
    small: "범위가 너무 작음",
    resizeTables: "다른 표와 겹치는 범위로는 크기를 바꿀 수 없음",
    resizeMerges: "병합된 칸이 있는 범위로는 크기를 바꿀 수 없음",
    resizeFilter: "필터가 있는 범위로는 크기를 바꿀 수 없음",
    straddle: "아래에 걸친 표·병합·필터가 있어 셀을 내릴 수 없음",
  };

  const ERROR_LITERALS = new Set([
    "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
    "#GETTING_DATA", "#SPILL!", "#CALC!", "#CONNECT!", "#BLOCKED!",
  ]);
  const BOOL_TEXT_RE = /^(?:true|false)$/i;

  const fold = (text) => String(text).toLowerCase();
  const clip = (text) => {
    const arr = Array.from(text);
    return arr.length > MAX_TEXT ? arr.slice(0, MAX_TEXT).join("") : text;
  };
  const refs = () => host.__EASYOFFICE_SHEET_REFS__;
  const rangeText = (r1, c1, r2, c2) => refs().refOf(r1, c1) + ":" + refs().refOf(r2, c2);
  const touches = (a, b) => a.r1 <= b.r2 && a.r2 >= b.r1 && a.c1 <= b.c2 && a.c2 >= b.c1;

  function parseRange(text, sheet) {
    let body = String(text).trim();
    const bang = body.lastIndexOf("!");
    if (bang >= 0) {
      const sheetToken = body.slice(0, bang).replace(/^'(.*)'$/, (_, inner) => inner.replaceAll("''", "'"));
      if (fold(sheetToken) !== fold(sheet)) return "sheet";
      body = body.slice(bang + 1);
    }
    const parts = body.replaceAll("$", "").split(":");
    if (parts.length > 2) return null;
    const parse = host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
    const a = parse(parts[0].trim().toUpperCase());
    const b = parts.length === 2 ? parse(parts[1].trim().toUpperCase()) : a;
    if (!a || !b) return null;
    return { r1: Math.min(a.row, b.row), c1: Math.min(a.col, b.col), r2: Math.max(a.row, b.row), c2: Math.max(a.col, b.col) };
  }

  // Computes next free `표N` above both `count + 1` and any existing `표k` suffix in `taken`.
  function defaultName(taken, count = 0) {
    const used = new Set();
    let candidate = count + 1;
    const pfxLen = DEFAULT_TABLE.length;
    for (const raw of taken) {
      const lower = fold(raw);
      used.add(lower);
      if (lower.startsWith(DEFAULT_TABLE)) {
        const suffix = Number(lower.slice(pfxLen));
        if (Number.isInteger(suffix) && suffix >= candidate) candidate = suffix + 1;
      }
    }
    while (used.has(DEFAULT_TABLE + candidate)) candidate += 1;
    return DEFAULT_TABLE + candidate;
  }

  function nextFreeColumn(used, position) {
    for (let n = position; ; n += 1) {
      const candidate = DEFAULT_COLUMN + n;
      if (!used.has(fold(candidate))) return candidate;
    }
  }

  // Ensures distinct ECMA-376 header names capped to `MAX_TEXT` code points.
  function headerNames(texts, used, first = 1) {
    const out = new Array(texts.length);
    for (let i = 0; i < texts.length; i += 1) {
      const base = clip(String(texts[i] ?? ""));
      let name = base;
      if (name === "") {
        name = nextFreeColumn(used, first + i);
      } else if (used.has(fold(name))) {
        const baseArr = Array.from(base);
        for (let suffix = 2; ; suffix += 1) {
          const suffixStr = String(suffix);
          const keep = Math.max(0, MAX_TEXT - suffixStr.length);
          const candidate = (baseArr.length > keep ? baseArr.slice(0, keep).join("") : base) + suffixStr;
          if (!used.has(fold(candidate))) {
            name = candidate;
            break;
          }
        }
      }
      used.add(fold(name));
      out[i] = name;
    }
    return out;
  }

  const cellText = (ctx, row, col) => {
    const entry = ctx.cellAt(row, col);
    return entry ? String(entry.value ?? "") : "";
  };

  const straddlesBelow = (r1, c1, c2, other) =>
    other.r2 >= r1 && other.c1 <= c2 && other.c2 >= c1 && !(other.c1 >= c1 && other.c2 <= c2);

  function straddleConflict(ctx, r1, c1, c2, skip = null) {
    for (const t of ctx.tables) {
      if (t !== skip && straddlesBelow(r1, c1, c2, ctx.boxOf(t))) return true;
    }
    for (const m of ctx.merges) {
      if (straddlesBelow(r1, c1, c2, m)) return true;
    }
    return Boolean(ctx.filter && straddlesBelow(r1, c1, c2, ctx.filter));
  }

  function normalizeCalc(list, len) {
    const out = new Array(len);
    let any = false;
    for (let i = 0; i < len; i += 1) {
      const f = list?.[i];
      if (typeof f === "string" && f.startsWith("=")) {
        out[i] = f;
        any = true;
      } else {
        out[i] = null;
      }
    }
    return any ? out : undefined;
  }

  function effectiveCalc(table, b, cellAt) {
    const d1 = b.r1 + (table.header === false ? 0 : 1);
    const d2 = b.r2 - (table.totals === true ? 1 : 0);
    return table.columns.map((_, i) => {
      const explicit = table.calculatedColumns?.[i];
      if (typeof explicit === "string" && explicit.startsWith("=")) return explicit;
      if (d1 > d2) return null;
      const col = b.c1 + i;
      const first = cellAt(d1, col)?.formula;
      if (!first || !first.startsWith("=")) return null;
      for (let r = d1 + 1; r <= d2; r += 1) {
        if (cellAt(r, col)?.formula !== first) return null;
      }
      return first;
    });
  }

  function conflict(ctx, box, skip) {
    if (ctx.tables.some((t) => t !== skip && touches(box, ctx.boxOf(t)))) return "tables";
    if (ctx.merges.some((m) => touches(box, m))) return "merges";
    if (ctx.filter && touches(box, ctx.filter)) return "filter";
    return null;
  }

  function planCreate({ box, header, name, ctx, totalTables = ctx.tables.length, totalColumns = 0, takenNames = [] }) {
    const width = box.c2 - box.c1 + 1;
    if (totalTables >= MAX_TABLES) return { error: MESSAGES.limit };
    if (totalColumns + width > MAX_COLUMNS_TOTAL) return { error: MESSAGES.columns };
    const lone = header && box.r1 === box.r2;
    const rows = box.r2 + (lone ? 1 : 0);
    if (rows > MAX_ROW || (!header && box.r2 >= MAX_ROW)) return { error: MESSAGES.bottom };
    const asked = { ...box, r2: rows };
    const refused = conflict(ctx, asked, null);
    if (refused) return { error: MESSAGES[refused] };

    const insertRow = !header;
    if (insertRow) {
      if (straddleConflict(ctx, box.r1, box.c1, box.c2)) return { error: MESSAGES.straddle };
      for (let c = box.c1; c <= box.c2; c += 1) {
        const edge = ctx.cellAt(MAX_ROW, c);
        if (edge && (edge.value || edge.formula)) return { error: MESSAGES.bottom };
      }
    }

    const final = { r1: box.r1, c1: box.c1, r2: rows + (insertRow ? 1 : 0), c2: box.c2 };
    const texts = new Array(width);
    for (let i = 0; i < width; i += 1) {
      texts[i] = insertRow ? "" : cellText(ctx, box.r1, box.c1 + i);
    }
    const columns = headerNames(texts, new Set());
    const headerWrites = [];
    for (let i = 0; i < columns.length; i += 1) {
      const col = box.c1 + i;
      const entry = insertRow ? null : ctx.cellAt(box.r1, col);
      if (insertRow || String(entry?.value ?? "") !== columns[i] || entry?.formula) {
        headerWrites.push({ row: box.r1, col, text: columns[i] });
      }
    }
    const table = {
      name: name || defaultName([...ctx.tables.map((t) => t.name), ...takenNames], totalTables),
      range: rangeText(final.r1, final.c1, final.r2, final.c2),
      header: true,
      totals: false,
      columns,
      style: DEFAULT_STYLE,
      firstColumn: false,
      lastColumn: false,
      rowStripes: true,
      columnStripes: false,
      filter: [],
    };
    return { table, headerWrites, insertRow, box: final };
  }

  function planResize({ table, box, ctx, totalColumns = 0 }) {
    const old = ctx.boxOf(table);
    const header = table.header !== false;
    const totals = table.totals === true;
    if (header && box.r1 !== old.r1) return { error: MESSAGES.header };
    if (!touches(box, old)) return { error: MESSAGES.apart };
    if (box.r2 - box.r1 + 1 < 1 + (header ? 1 : 0) + (totals ? 1 : 0)) return { error: MESSAGES.small };
    if (box.r2 > MAX_ROW || box.c2 > MAX_COL) return { error: MESSAGES.bottom };
    const width = box.c2 - box.c1 + 1;
    if (totalColumns - table.columns.length + width > MAX_COLUMNS_TOTAL) return { error: MESSAGES.columns };
    const refused = conflict(ctx, box, table);
    if (refused) return { error: MESSAGES["resize" + refused[0].toUpperCase() + refused.slice(1)] };

    const used = new Set();
    const columns = new Array(width);
    const headerWrites = [];
    for (let i = 0; i < width; i += 1) {
      const c = box.c1 + i;
      const kept = c >= old.c1 && c <= old.c2 ? table.columns[c - old.c1] : null;
      if (kept !== null) {
        used.add(fold(kept));
        columns[i] = kept;
      } else {
        columns[i] = null;
      }
    }
    for (let i = 0; i < width; i += 1) {
      if (columns[i] !== null) continue;
      const col = box.c1 + i;
      const [colName] = headerNames([header ? cellText(ctx, box.r1, col) : ""], used, i + 1);
      columns[i] = colName;
      const entry = header ? ctx.cellAt(box.r1, col) : null;
      if (header && (String(entry?.value ?? "") !== colName || entry?.formula)) {
        headerWrites.push({ row: box.r1, col, text: colName });
      }
    }

    const next = { ...structuredClone(table), range: rangeText(box.r1, box.c1, box.r2, box.c2), columns };
    const mappedCalc = new Array(width);
    for (let i = 0; i < width; i += 1) {
      const c = box.c1 + i;
      mappedCalc[i] = c >= old.c1 && c <= old.c2 ? table.calculatedColumns?.[c - old.c1] ?? null : null;
    }
    const normCalc = normalizeCalc(mappedCalc, width);
    if (normCalc) {
      next.calculatedColumns = normCalc;
      const oldD2 = old.r2 - (totals ? 1 : 0);
      const newD1 = box.r1 + (header ? 1 : 0);
      const newD2 = box.r2 - (totals ? 1 : 0);
      for (let r = Math.max(newD1, oldD2 + 1); r <= newD2; r += 1) {
        for (let i = 0; i < width; i += 1) {
          const formula = normCalc[i];
          if (!formula) continue;
          const col = box.c1 + i;
          const cur = ctx.cellAt(r, col);
          if (!cur || (!cur.value && !cur.formula)) headerWrites.push({ row: r, col, text: "", formula });
        }
      }
    } else {
      delete next.calculatedColumns;
    }
    if (Array.isArray(next.filter)) next.filter = next.filter.filter((cond) => cond.col >= box.c1 && cond.col <= box.c2);
    if (Array.isArray(next.hiddenButtons)) {
      const hb = next.hiddenButtons.filter((col) => col >= box.c1 && col <= box.c2);
      if (hb.length) next.hiddenButtons = hb;
      else delete next.hiddenButtons;
    }
    if (Array.isArray(next.slicers)) {
      const sl = header
        ? next.slicers
            .map((s) => ({ ...s, abs: old.c1 + s.col }))
            .filter((s) => s.abs >= box.c1 && s.abs <= box.c2)
            .map(({ abs, ...rest }) => ({ ...rest, col: abs - box.c1 }))
        : [];
      if (sl.length) next.slicers = sl;
      else delete next.slicers;
    }
    delete next.filterHidden;
    return { table: next, headerWrites };
  }

  function planExpand({ row, col, ctx, totalColumns = 0, candidates = ctx.tables }) {
    const typed = ctx.cellAt(row, col);
    if (!typed || (!typed.value && !typed.formula)) return null;
    for (const table of candidates) {
      const g = ctx.boxOf(table);
      const header = table.header !== false;
      const below = row === g.r2 + 1 && col >= g.c1 && col <= g.c2 && table.totals !== true && row <= MAX_ROW;
      const beside = col === g.c2 + 1 && row >= g.r1 && row <= g.r2 && col <= MAX_COL && totalColumns < MAX_COLUMNS_TOTAL;
      if (!below && !beside) continue;
      const grown = below ? { ...g, r2: g.r2 + 1 } : { ...g, c2: g.c2 + 1 };
      const added = below ? { r1: row, c1: g.c1, r2: row, c2: g.c2 } : { r1: g.r1, c1: col, r2: g.r2, c2: col };
      if (conflict(ctx, added, table)) return null;
      const next = { ...structuredClone(table), range: rangeText(grown.r1, grown.c1, grown.r2, grown.c2) };
      const headerWrites = [];
      if (beside) {
        const used = new Set(table.columns.map(fold));
        const [name] = headerNames([header ? cellText(ctx, g.r1, col) : ""], used, table.columns.length + 1);
        next.columns = [...table.columns, name];
        if (Array.isArray(next.calculatedColumns)) next.calculatedColumns = [...next.calculatedColumns, null];
        const entry = ctx.cellAt(g.r1, col);
        if (header && (String(entry?.value ?? "") !== name || entry?.formula)) headerWrites.push({ row: g.r1, col, text: name });
      } else {
        const calc = effectiveCalc(table, g, ctx.cellAt);
        const norm = normalizeCalc(calc, table.columns.length);
        if (norm) {
          next.calculatedColumns = norm;
          for (let i = 0; i < norm.length; i += 1) {
            const formula = norm[i];
            const c = g.c1 + i;
            if (!formula || c === col) continue;
            const cur = ctx.cellAt(row, c);
            if (!cur || (!cur.value && !cur.formula)) headerWrites.push({ row, col: c, text: "", formula });
          }
        }
      }
      delete next.filterHidden;
      return { table: next, headerWrites, to: below ? "row" : "column" };
    }
    return null;
  }

  // ---- ECMA-376 typed cell equality and O(R * K) streaming row deduplication (PD-242) ----
  const KIND_EMPTY = 0;
  const KIND_NUMBER = 1;
  const KIND_TEXT = 2;
  const KIND_BOOL = 3;
  const KIND_ERROR = 4;

  function cellDedupeKey(entry) {
    const raw = String(entry?.value ?? "");
    if (raw === "") return [KIND_EMPTY, ""];
    const t = entry?.t || "";
    if (t === "e") return [KIND_ERROR, raw.toUpperCase()];
    if (!t) {
      const upper = raw.toUpperCase();
      if (ERROR_LITERALS.has(upper)) return [KIND_ERROR, upper];
    }
    if (t === "b" || (!t && BOOL_TEXT_RE.test(raw))) return [KIND_BOOL, raw.length === 4 ? "1" : "0"];
    if (t !== "s") {
      const norm = entry?.style?.numFmt ? host.__EASYOFFICE_SHEET_UTILS__?.normalizeFormattedNumericCell?.(raw) ?? raw : raw;
      const trimmed = norm.trim();
      if (trimmed !== "") {
        const n = Number(trimmed);
        if (Number.isFinite(n)) return [KIND_NUMBER, String(n === 0 ? 0 : n)];
      }
    }
    return [KIND_TEXT, raw.toLowerCase()];
  }

  function fnvMix(hash, tag, val) {
    let h = Math.imul(hash ^ (tag + 17), 0x01000193) >>> 0;
    for (let i = 0; i < val.length; i += 1) {
      h = Math.imul(h ^ val.charCodeAt(i), 0x01000193) >>> 0;
    }
    return Math.imul(h ^ val.length, 0x01000193) >>> 0;
  }

  function tuplesEqual(a, b) {
    for (let i = 0; i < a.length; i += 1) {
      if (a[i] !== b[i]) return false;
    }
    return true;
  }

  function dedupeScanRows(d1, d2, c1, uniqueCols, ctx) {
    const totalRows = Math.max(0, d2 - d1 + 1);
    if (totalRows <= 1) return { removed: 0, remaining: totalRows, rowMoves: [], clearFrom: 0 };
    const kLen = uniqueCols.length * 2;
    const buckets = new Map();
    const keptRows = [];
    const tuple = new Array(kLen);

    for (let r = d1; r <= d2; r += 1) {
      let h = 0x811c9dc5;
      for (let j = 0; j < uniqueCols.length; j += 1) {
        const pair = cellDedupeKey(ctx.cellAt(r, c1 + uniqueCols[j]));
        tuple[j * 2] = pair[0];
        tuple[j * 2 + 1] = pair[1];
        h = fnvMix(h, pair[0], pair[1]);
      }
      const list = buckets.get(h);
      if (list) {
        let dup = false;
        for (let m = 0; m < list.length; m += 1) {
          if (tuplesEqual(list[m], tuple)) {
            dup = true;
            break;
          }
        }
        if (dup) continue;
        list.push(tuple.slice());
      } else {
        buckets.set(h, [tuple.slice()]);
      }
      keptRows.push(r);
    }

    const remaining = keptRows.length;
    const removed = totalRows - remaining;
    if (removed === 0) return { removed: 0, remaining, rowMoves: [], clearFrom: 0 };
    const rowMoves = [];
    for (let i = 0; i < remaining; i += 1) {
      const dst = d1 + i;
      if (keptRows[i] !== dst) rowMoves.push([keptRows[i], dst]);
    }
    return { removed, remaining, rowMoves, clearFrom: d1 + remaining };
  }

  function uniqueValidCols(cols, limit) {
    const seen = new Set();
    const out = [];
    for (const c of cols || []) {
      if (Number.isInteger(c) && c >= 0 && c < limit && !seen.has(c)) {
        seen.add(c);
        out.push(c);
      }
    }
    return out.sort((a, b) => a - b);
  }

  function planDedupe({ table, cols, ctx }) {
    const uniqueCols = uniqueValidCols(cols, table.columns.length);
    if (uniqueCols.length === 0) return { error: "열을 하나 이상 선택" };
    const b = ctx.boxOf(table);
    const header = table.header !== false;
    const totals = table.totals === true;
    const d1 = b.r1 + (header ? 1 : 0);
    const d2 = b.r2 - (totals ? 1 : 0);
    if (Math.max(0, d2 - d1 + 1) > MAX_DEDUPE_ROWS) return { error: "중복 제거 범위는 200,000행까지" };
    const scan = dedupeScanRows(d1, d2, b.c1, uniqueCols, ctx);
    if (scan.removed === 0) return { removed: 0, remaining: scan.remaining, table: null, rowMoves: [], clearFrom: 0, box: b };
    const newR2 = d1 + scan.remaining - 1 + (totals ? 1 : 0);
    if (totals) scan.rowMoves.push([b.r2, newR2]);
    const next = { ...structuredClone(table), range: rangeText(b.r1, b.c1, newR2, b.c2) };
    delete next.filterHidden;
    return {
      removed: scan.removed,
      remaining: scan.remaining,
      table: next,
      rowMoves: scan.rowMoves,
      clearFrom: newR2 + 1,
      box: b,
      reapply: Array.isArray(next.filter) && next.filter.length > 0,
    };
  }

  function planRangeDedupe({ box, header, cols, ctx }) {
    const numCols = Math.max(0, box.c2 - box.c1 + 1);
    if (numCols === 0 || numCols > 1000) return { error: "중복 제거 범위는 1,000열까지" };
    if (straddleConflict(ctx, box, ctx.tables)) return { error: "표와 겹쳐 실행할 수 없음" };
    if (ctx.merges?.some((m) => touches(box, m))) return { error: "병합된 칸이 있어 실행할 수 없음" };
    const uniqueCols = uniqueValidCols(cols, numCols);
    if (uniqueCols.length === 0) return { error: "열을 하나 이상 선택" };
    const d1 = box.r1 + (header ? 1 : 0);
    const d2 = box.r2;
    if (Math.max(0, d2 - d1 + 1) > MAX_DEDUPE_ROWS) return { error: "중복 제거 범위는 200,000행까지" };
    const scan = dedupeScanRows(d1, d2, box.c1, uniqueCols, ctx);
    return { ...scan, box };
  }

  host.__EASYOFFICE_SHEET_TABLE_OPS__ = {
    MESSAGES,
    MAX_TABLES,
    MAX_DEDUPE_ROWS,
    DEFAULT_STYLE,
    parseRange,
    defaultName,
    headerNames,
    planCreate,
    planResize,
    planExpand,
    planDedupe,
    planRangeDedupe,
    cellDedupeKey,
    rangeText,
    straddleConflict,
    normalizeCalc,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
