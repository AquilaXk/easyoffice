// SpreadsheetML table style resolution and cell renderer per ECMA-376 Part 1 §18.8.40-42,
// §18.18.77 (ST_TableStyleType cascade precedence), and §18.3.1.15 (HLS theme tinting) (PD-231).

(function (host) {
  "use strict";

  // ECMA-376 §18.18.77 element application precedence (lowest to highest priority).
  const ORDER = ["w", "c1", "c2", "r1", "r2", "lc", "fc", "h", "t", "fh", "lh", "ft", "lt"];
  const [E_WHOLE, E_C1, E_C2, E_R1, E_R2, E_LC, E_FC, E_HDR, E_TOT, E_FH, E_LH, E_FT, E_LT] =
    ORDER.map((_, idx) => idx);
  const EDGES = ["t", "b", "l", "r", "h", "v"];
  const [EDGE_TOP, EDGE_BOT, EDGE_LEFT, EDGE_RIGHT, EDGE_HORIZ, EDGE_VERT] = EDGES.map((_, idx) => idx);
  const WEIGHT_PX = { thin: 1, medium: 2, thick: 3, double: 2 };

  // Office default 12-slot theme color table (ECMA-376 §20.1.6.2).
  const DEFAULT_THEME = Object.freeze([
    "ffffff", "000000", "e7e6e6", "44546a", "4472c4", "ed7d31",
    "a5a5a5", "ffc000", "5b9bd5", "70ad47", "0563c1", "954f72",
  ]);
  const AUTOMATIC_HEX = "000000";
  const DARK_FILL_LUMA = 62;
  const BUCKET_ROWS = 64;
  const MAX_BUCKETED_SPANS = 4096;
  const PRESETS = host.__EASYOFFICE_SHEET_TABLE_PRESETS__ || {};
  const layoutApi = () => host.__EASYOFFICE_SHEET_LAYOUT__;

  let activeTheme = [...DEFAULT_THEME];
  let themeVersion = 0;
  const sessionCustomStyles = Object.create(null);
  const compiledPresets = new Map();
  let compiledDefs = new WeakMap();
  const sheetSpatialCache = new Map();

  // ---- ECMA-376 §18.3.1.15 HLS color tinting ----

  function applyTint(hexRgb, tint) {
    if (!tint) return hexRgb;
    const packed = Number.parseInt(hexRgb, 16);
    const r = ((packed >> 16) & 0xff) / 255;
    const g = ((packed >> 8) & 0xff) / 255;
    const b = (packed & 0xff) / 255;
    const hi = Math.max(r, g, b);
    const lo = Math.min(r, g, b);
    const span = hi - lo;
    let l = (hi + lo) * 0.5;
    let h = 0;
    let s = 0;
    if (span !== 0) {
      s = span / (1 - Math.abs(2 * l - 1));
      if (hi === r) h = (((g - b) / span) % 6 + 6) % 6;
      else if (hi === g) h = (b - r) / span + 2;
      else h = (r - g) / span + 4;
    }
    l = tint < 0 ? l * (1 + tint) : l * (1 - tint) + tint;
    const chroma = (1 - Math.abs(2 * l - 1)) * s;
    const mid = chroma * (1 - Math.abs((h % 2) - 1));
    const sector = [
      [chroma, mid, 0],
      [mid, chroma, 0],
      [0, chroma, mid],
      [0, mid, chroma],
      [mid, 0, chroma],
      [chroma, 0, mid],
    ][Math.min(5, Math.floor(h))];
    const offset = l - chroma * 0.5;
    const toByte = (v) => Math.max(0, Math.min(255, Math.round((v + offset) * 255)));
    return ((toByte(sector[0]) << 16) | (toByte(sector[1]) << 8) | toByte(sector[2]))
      .toString(16)
      .padStart(6, "0");
  }

  function normalizeTheme(colors) {
    if (!Array.isArray(colors) || colors.length !== 12) return null;
    const cleaned = [];
    for (const entry of colors) {
      if (typeof entry !== "string" || !/^[0-9a-f]{6}$/i.test(entry)) return null;
      cleaned.push(entry.toLowerCase());
    }
    return cleaned;
  }

  function colorOf(spec) {
    if (!spec) return null;
    if (spec[0] !== "t") return spec;
    const colon = spec.indexOf(":");
    const slot = Number(colon === -1 ? spec.slice(1) : spec.slice(1, colon));
    const base = activeTheme[slot];
    if (!base) return null;
    if (colon === -1) return base;
    return applyTint(base, Number(spec.slice(colon + 1)));
  }

  function compileBorderSpec(spec) {
    if (!spec) return null;
    const sep = spec.indexOf(":");
    if (sep === -1) return null;
    const weight = spec.slice(0, sep);
    return {
      px: WEIGHT_PX[weight] || 1,
      color: colorOf(spec.slice(sep + 1)) || AUTOMATIC_HEX,
    };
  }

  function compileElementFormat(raw) {
    const bdMap = raw.bd;
    let edges = null;
    if (bdMap && Object.keys(bdMap).length > 0) {
      edges = EDGES.map((key) => compileBorderSpec(bdMap[key]));
    }
    return {
      f: colorOf(raw.f),
      c: colorOf(raw.c),
      b: Boolean(raw.b),
      i: Boolean(raw.i),
      sz: Math.max(1, Math.min(9, Number(raw.sz) || 1)),
      bd: edges,
    };
  }

  const compileStyleDef = (def) => ORDER.map((key) => (def?.[key] ? compileElementFormat(def[key]) : null));

  function setTheme(colors) {
    const next = normalizeTheme(colors) || [...DEFAULT_THEME];
    if (next.every((hex, i) => hex === activeTheme[i])) return false;
    activeTheme = next;
    compiledPresets.clear();
    compiledDefs = new WeakMap();
    themeVersion += 1;
    return true;
  }

  const getTheme = () => (activeTheme.every((hex, i) => hex === DEFAULT_THEME[i]) ? null : [...activeTheme]);
  const themeColors = () => [...activeTheme];

  function putCustomStyle(name, def) {
    if (!name || !def || typeof def !== "object") return;
    sessionCustomStyles[name] = structuredClone(def);
    compiledDefs = new WeakMap();
  }

  const getCustomStyles = () => structuredClone(sessionCustomStyles);

  function setCustomStyles(map) {
    for (const existing of Object.keys(sessionCustomStyles)) delete sessionCustomStyles[existing];
    for (const [name, def] of Object.entries(map || {})) {
      if (name && def && typeof def === "object" && !Object.hasOwn(PRESETS, name)) {
        sessionCustomStyles[name] = structuredClone(def);
      }
    }
    compiledDefs = new WeakMap();
  }

  function styleOf(table) {
    const styleName = table?.style;
    if (!styleName) return null;
    if (Object.hasOwn(PRESETS, styleName)) {
      let cached = compiledPresets.get(styleName);
      if (!cached) {
        cached = compileStyleDef(PRESETS[styleName]);
        compiledPresets.set(styleName, cached);
      }
      return cached;
    }
    const def = table.styleDef || sessionCustomStyles[styleName];
    if (!def || typeof def !== "object") return null;
    let cached = compiledDefs.get(def);
    if (!cached) {
      cached = compileStyleDef(def);
      compiledDefs.set(def, cached);
    }
    return cached;
  }

  // ---- Spatial lookup over sheet table rectangles ----

  const geometryOf = (table) => layoutApi().tableBox(table);

  function spatialIndexFor(sheet) {
    const layout = layoutApi();
    const version = layout.version();
    const tables = layout.tablesOf(sheet);
    const cached = sheetSpatialCache.get(sheet);
    if (cached && cached.version === version && cached.tables === tables) return cached;

    const index = { version, tables, buckets: new Map(), fullScan: [] };
    for (const table of tables) {
      const box = geometryOf(table);
      if (box.r2 < box.r1) continue;
      const b0 = Math.floor(box.r1 / BUCKET_ROWS);
      const b1 = Math.floor(box.r2 / BUCKET_ROWS);
      if (b1 - b0 >= MAX_BUCKETED_SPANS) {
        index.fullScan.push(table);
        continue;
      }
      for (let b = b0; b <= b1; b += 1) {
        let bucket = index.buckets.get(b);
        if (!bucket) {
          bucket = [];
          index.buckets.set(b, bucket);
        }
        bucket.push(table);
      }
    }
    sheetSpatialCache.set(sheet, index);
    return index;
  }

  const containsCell = (box, row, col) => row >= box.r1 && row <= box.r2 && col >= box.c1 && col <= box.c2;

  function tableAt(sheet, row, col) {
    const index = spatialIndexFor(sheet);
    if (index.buckets.size === 0 && index.fullScan.length === 0) return null;
    const candidates = index.buckets.get(Math.floor(row / BUCKET_ROWS));
    if (candidates) {
      for (const t of candidates) if (containsCell(geometryOf(t), row, col)) return t;
    }
    for (const t of index.fullScan) if (containsCell(geometryOf(t), row, col)) return t;
    return null;
  }

  // ---- ECMA-376 cell element matching & shared edge resolution ----

  function resolveStripeSpan(pos, origin, limit, width1, width2) {
    const period = width1 + width2;
    const offset = (pos - origin) % period;
    const isFirstBand = offset < width1;
    const spanStart = pos - (isFirstBand ? offset : offset - width1);
    const spanEnd = Math.min(limit, spanStart + (isFirstBand ? width1 : width2) - 1);
    return [spanStart, spanEnd, isFirstBand];
  }

  // Reusable flat tuple buffer: [priority, fmt, r1, r2, c1, c2, ...].
  const REG_STRIDE = 6;
  const regScratchMain = [];
  const regScratchAdj = [];

  function collectMatchingRegions(out, table, box, compiled, row, col) {
    out.length = 0;
    const hasHeader = table.header !== false;
    const hasTotals = table.totals === true;
    const emit = (prio, r1, r2, c1, c2) => {
      const fmt = compiled[prio];
      if (fmt) out.push(prio, fmt, r1, r2, c1, c2);
    };

    emit(E_WHOLE, box.r1, box.r2, box.c1, box.c2);

    if (table.columnStripes) {
      const w1 = compiled[E_C1]?.sz || 1;
      const w2 = compiled[E_C2]?.sz || 1;
      const [c1, c2, first] = resolveStripeSpan(col, box.c1, box.c2, w1, w2);
      emit(first ? E_C1 : E_C2, box.r1, box.r2, c1, c2);
    }

    const bodyFirstRow = box.r1 + (hasHeader ? 1 : 0);
    if (table.rowStripes && row >= bodyFirstRow) {
      const h1 = compiled[E_R1]?.sz || 1;
      const h2 = compiled[E_R2]?.sz || 1;
      const [r1, r2, first] = resolveStripeSpan(row, bodyFirstRow, box.r2, h1, h2);
      emit(first ? E_R1 : E_R2, r1, r2, box.c1, box.c2);
    }

    if (table.lastColumn && col === box.c2) emit(E_LC, box.r1, box.r2, box.c2, box.c2);
    if (table.firstColumn && col === box.c1) emit(E_FC, box.r1, box.r2, box.c1, box.c1);

    if (hasHeader && row === box.r1) {
      emit(E_HDR, box.r1, box.r1, box.c1, box.c2);
      if (col === box.c1) emit(E_FH, box.r1, box.r1, box.c1, box.c1);
      if (col === box.c2) emit(E_LH, box.r1, box.r1, box.c2, box.c2);
    }

    if (hasTotals && row === box.r2) {
      emit(E_TOT, box.r2, box.r2, box.c1, box.c2);
      if (col === box.c1) emit(E_FT, box.r2, box.r2, box.c1, box.c1);
      if (col === box.c2) emit(E_LT, box.r2, box.r2, box.c2, box.c2);
    }
  }

  function highestEdgeIn(regions, currentBest, picker) {
    let best = currentBest;
    for (let i = 0; i < regions.length; i += REG_STRIDE) {
      const edges = regions[i + 1].bd;
      if (!edges) continue;
      const picked = picker(edges, regions, i);
      if (picked && (!best || regions[i] >= best[0])) {
        best = [regions[i], picked];
      }
    }
    return best;
  }

  function lookOf(table, box, compiled, row, col) {
    collectMatchingRegions(regScratchMain, table, box, compiled, row, col);
    const out = { fill: null, color: null, bold: false, italic: false, edges: [null, null, null, null] };
    for (let i = 0; i < regScratchMain.length; i += REG_STRIDE) {
      const fmt = regScratchMain[i + 1];
      if (fmt.f) out.fill = fmt.f;
      if (fmt.c) out.color = fmt.c;
      out.bold ||= fmt.b;
      out.italic ||= fmt.i;
    }

    const resolveSeam = (adjRow, adjCol, ownPicker, adjPicker) => {
      let best = highestEdgeIn(regScratchMain, null, ownPicker);
      if (adjRow >= 0) {
        collectMatchingRegions(regScratchAdj, table, box, compiled, adjRow, adjCol);
        best = highestEdgeIn(regScratchAdj, best, adjPicker);
      }
      return best ? best[1] : null;
    };

    if (row === box.r1) {
      out.edges[0] = resolveSeam(-1, -1, (bd, regs, i) => bd[row === regs[i + 2] ? EDGE_TOP : EDGE_HORIZ], null);
    }
    if (col === box.c1) {
      out.edges[2] = resolveSeam(-1, -1, (bd, regs, i) => bd[col === regs[i + 4] ? EDGE_LEFT : EDGE_VERT], null);
    }
    out.edges[1] = resolveSeam(
      row < box.r2 ? row + 1 : -1,
      col,
      (bd, regs, i) => bd[row === regs[i + 3] ? EDGE_BOT : EDGE_HORIZ],
      (bd, regs, i) => bd[row + 1 === regs[i + 2] ? EDGE_TOP : EDGE_HORIZ],
    );
    out.edges[3] = resolveSeam(
      col < box.c2 ? row : -1,
      col + 1,
      (bd, regs, i) => bd[col === regs[i + 5] ? EDGE_RIGHT : EDGE_VERT],
      (bd, regs, i) => bd[col + 1 === regs[i + 4] ? EDGE_LEFT : EDGE_VERT],
    );
    return out;
  }

  function autoTextColor(fillHex) {
    const packed = Number.parseInt(fillHex, 16);
    const luma = (((packed >> 16) & 255) * 76 + ((packed >> 8) & 255) * 151 + (packed & 255) * 29) >> 8;
    return luma <= DARK_FILL_LUMA ? "ffffff" : "000000";
  }

  // ---- Grid DOM shadow painter ----

  const INSET_CSS = [
    (px, c) => `inset 0 ${px}px 0 0 ${c}`,
    (px, c) => `inset 0 -${px}px 0 0 ${c}`,
    (px, c) => `inset ${px}px 0 0 0 ${c}`,
    (px, c) => `inset -${px}px 0 0 0 ${c}`,
  ];
  const cssColor = (hex) => (hex === AUTOMATIC_HEX ? "var(--color-text)" : "#" + hex);
  const GRID_LINE_CSS = "var(--ui-border-light)";

  function shadowsOf(look, grid = [false, false, false, false]) {
    const list = [];
    for (let side = 0; side < 4; side += 1) {
      const edge = look.edges[side];
      if (edge) list.push(INSET_CSS[side](edge.px, cssColor(edge.color)));
    }
    if (grid[1]) list.push(INSET_CSS[1](1, GRID_LINE_CSS));
    if (grid[3]) list.push(INSET_CSS[3](1, GRID_LINE_CSS));
    return list;
  }

  function clearCellDom(td) {
    const s = td.style;
    s.removeProperty("--ts-fill");
    s.removeProperty("--ts-fg");
    s.removeProperty("--ts-shadow");
    delete td.dataset.tsF;
    delete td.dataset.tsC;
    delete td.dataset.tsB;
    delete td.dataset.tsI;
    td.classList.remove("ts-shadow");
    delete td.dataset.ts;
    td._ts = "";
  }

  function paintTd(td, sheet) {
    const table = tableAt(sheet, td._row, td._col);
    const compiled = table ? styleOf(table) : null;
    if (!compiled) {
      if (td._ts) clearCellDom(td);
      return;
    }
    const box = geometryOf(table);
    const look = lookOf(table, box, compiled, td._row, td._col);
    const direct = td._st;
    const ownFill = direct?.fill || "";
    const ownFg = direct?.fontColor || "";

    let fg = "";
    if (!ownFg) {
      if (look.color && !(look.color === AUTOMATIC_HEX && !look.fill && !ownFill)) fg = look.color;
      else if (look.fill && !ownFill) fg = autoTextColor(look.fill);
    }

    const grid = [
      false,
      !look.fill && !look.edges[1] && !td.style.borderBottomStyle,
      false,
      !look.fill && !look.edges[3] && !td.style.borderRightStyle,
    ];
    const shadows = shadowsOf(look, grid);
    const sig = `${themeVersion}|${look.fill || ""}|${fg}|${look.bold ? 1 : 0}|${look.italic ? 1 : 0}|${shadows.join(",")}`;
    if (td._ts === sig) return;
    td._ts = sig;

    const s = td.style;
    td.dataset.ts = "1";
    if (look.fill) {
      s.setProperty("--ts-fill", "#" + look.fill);
      td.dataset.tsF = "1";
    } else {
      s.removeProperty("--ts-fill");
      delete td.dataset.tsF;
    }
    if (fg) {
      s.setProperty("--ts-fg", "#" + fg);
      td.dataset.tsC = "1";
    } else {
      s.removeProperty("--ts-fg");
      delete td.dataset.tsC;
    }
    if (look.bold) td.dataset.tsB = "1";
    else delete td.dataset.tsB;
    if (look.italic) td.dataset.tsI = "1";
    else delete td.dataset.tsI;
    if (shadows.length > 0) s.setProperty("--ts-shadow", shadows.join(", "));
    else s.removeProperty("--ts-shadow");
    td.classList.toggle("ts-shadow", shadows.length > 0);
  }

  // ---- Gallery 5x5 thumbnail preview ----

  const PREVIEW_ROWS = 5;
  const PREVIEW_COLS = 5;

  function previewCells(name, options, def) {
    const table = { style: name, styleDef: def, ...options };
    const compiled = styleOf(table);
    if (!compiled) return null;
    const box = { range: "", r1: 1, c1: 1, r2: PREVIEW_ROWS, c2: PREVIEW_COLS };
    const rows = [];
    for (let r = 1; r <= PREVIEW_ROWS; r += 1) {
      const line = [];
      for (let c = 1; c <= PREVIEW_COLS; c += 1) line.push(lookOf(table, box, compiled, r, c));
      rows.push(line);
    }
    return rows;
  }

  const familyList = (kind, total) => Array.from({ length: total }, (_, i) => "TableStyle" + kind + (i + 1));
  const BUILT_IN = {
    light: familyList("Light", Object.keys(PRESETS).filter((k) => k.startsWith("TableStyleLight")).length),
    medium: familyList("Medium", Object.keys(PRESETS).filter((k) => k.startsWith("TableStyleMedium")).length),
    dark: familyList("Dark", Object.keys(PRESETS).filter((k) => k.startsWith("TableStyleDark")).length),
  };
  const DEFAULT_STYLE = "TableStyleMedium2";

  host.__EASYOFFICE_SHEET_TABLE_STYLE__ = {
    ORDER,
    EDGES,
    WEIGHT_PX,
    DEFAULT_THEME,
    applyTint,
    colorOf,
    getTheme,
    setTheme,
    themeColors,
    putCustomStyle,
    getCustomStyles,
    setCustomStyles,
    styleOf,
    geometryOf,
    tableAt,
    lookOf,
    paintTd,
    previewCells,
    shadowsOf,
    cssColor,
    autoTextColor,
    BUILT_IN,
    DEFAULT_STYLE,
    PREVIEW_ROWS,
    PREVIEW_COLS,
    isBuiltIn: (name) => Object.hasOwn(PRESETS, name),
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
