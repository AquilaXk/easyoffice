(function (host) {
  "use strict";

  // Position-bound layout of every sheet (PD-194): merged ranges and hidden rows and columns.
  // Rows and columns are 1-based. A run is `[first, last]`; the runs of one axis are sorted and
  // disjoint. A merge is `{ r1, c1, r2, c2 }` (the anchor is its top-left cell). The engine moves
  // them with the cells (`structure` session action), so this module only stores and looks up.
  // The auto filter (PD-198) is `{ range: { r1, c1, r2, c2 }, columns, hidden }`: `columns` are the
  // engine's column conditions as sent and received, `hidden` the rows the filter hides, kept apart
  // from `hiddenRows` (the user's). The grid asks for the union through a per-sheet row index.
  // The tables (PD-224) are the engine's JSON as sent and received: `[{ name, range: "A1:C5", header, totals, columns,
  // style, firstColumn, lastColumn, rowStripes, columnStripes, filter? }]`. The engine moves their ranges with the cells
  // (`structure` session action); this module stores them and gives a copied sheet's tables names of their own.
  // The sheet is hidden (PD-209): `hidden` is true for a sheet without a tab; `veryHidden` marks one the sheet menu
  // does not list either (a file's `veryHidden` sheet), which is hidden as well.
  // The protection (PD-216): `protect` is the engine's JSON `{ on, deny: [flag], pwd, ranges }` (the password only as the
  // digest the engine made), `unlockedRows` and `unlockedCols` are runs of rows and columns whose own format is
  // unlocked (`sheet-protect.js` reads them).
  // The view (PD-208): `freeze` `{ rows, cols }` (counts), `tabColor` `"rrggbb"` and the outline
  // (`sheet-outline.js` owns its rules): level runs `[first, last, level]` and the folded runs
  // `foldedRows`, `foldedCols`, which are hidden like `hiddenRows` but belong to the groups.

  const OBJ = host.__EASYOFFICE_SHEET_LAYOUT_OBJECTS__;
  const MAX_MERGES = 100000;
  const MAX_CHARTS_PER_SHEET = OBJ?.MAX_CHARTS_PER_SHEET ?? 64, MAX_CHART_SERIES = OBJ?.MAX_CHART_SERIES ?? 32;
  const MAX_IMAGES_PER_SHEET = OBJ?.MAX_IMAGES_PER_SHEET ?? 64, MAX_IMAGES_WORKBOOK = OBJ?.MAX_IMAGES_WORKBOOK ?? 256, MAX_SINGLE_IMAGE_BYTES = OBJ?.MAX_SINGLE_IMAGE_BYTES ?? 32 * 1024 * 1024, MAX_TOTAL_IMAGE_BYTES = OBJ?.MAX_TOTAL_IMAGE_BYTES ?? 128 * 1024 * 1024;
  const MAX_SHAPES_PER_SHEET = OBJ?.MAX_SHAPES_PER_SHEET ?? 64, MAX_SHAPES_WORKBOOK = OBJ?.MAX_SHAPES_WORKBOOK ?? 256, MAX_SHAPE_TEXT_BYTES = OBJ?.MAX_SHAPE_TEXT_BYTES ?? 8192;
  const MAX_NOTES_PER_SHEET = OBJ?.MAX_NOTES_PER_SHEET ?? 4096, MAX_NOTES_WORKBOOK = OBJ?.MAX_NOTES_WORKBOOK ?? 16384, MAX_NOTE_AUTHOR_BYTES = OBJ?.MAX_NOTE_AUTHOR_BYTES ?? 256, MAX_NOTE_TEXT_BYTES = OBJ?.MAX_NOTE_TEXT_BYTES ?? 32768, EMU_PER_PX = OBJ?.EMU_PER_PX ?? 9525;
  const CHART_TYPES = OBJ?.CHART_TYPES ?? Object.freeze(["column", "bar", "line", "pie", "scatter", "doughnut", "radar", "bubble", "stock", "combo"]);
  const CHART_LEGENDS = OBJ?.CHART_LEGENDS ?? Object.freeze(["right", "bottom", "top", "none", "left"]);
  const BLOCK = 64, TALL_BLOCKS = 4096, DEFAULT_COL_PX = OBJ?.DEFAULT_COL_PX ?? 72, MIN_COL_PX = 8, MAX_DEFAULT_COL_PX = 2000; // the last three: PD-305, PD-306, `default_col_px`

  const bySheet = Object.create(null), listeners = [];
  let version = 0;

  function blank() {
    return { merges: [], hiddenRows: [], hiddenCols: [], rowHeights: new Map(), defaultRowHeight: null, defaultColWidth: null, defaultColPx: null, filter: null, freeze: null, tabColor: null, hidden: false, veryHidden: false, outline: null, page: null, protect: null, unlockedRows: [], unlockedCols: [], tables: [], charts: [], pivots: [], images: [], shapes: [], objectArrange: null, notes: [], sparklines: null, whatIf: null, background: null, noteMap: null, index: null, rows: null };
  }

  const entry = (name) => bySheet[name] || (bySheet[name] = blank());

  function isEmpty(l) {
    return !l || (!l.merges.length && !l.hiddenRows.length && !l.hiddenCols.length && !l.rowHeights.size && l.defaultRowHeight === null && !l.defaultColWidth && !l.filter && !l.freeze && !l.tabColor && !l.hidden && !l.veryHidden && !l.outline && !l.page && !l.protect && !l.unlockedRows.length && !l.unlockedCols.length && !l.tables.length && !l.charts.length && !l.pivots.length && !l.images.length && !l.shapes.length && !l.objectArrange && !l.notes.length && !l.sparklines && !l.whatIf && !l.background);
  }

  function touch() {
    version += 1;
    listeners.forEach((fn) => fn());
  }

  // ---- runs -----------------------------------------------------------------------------------
  function runContains(runs, i) {
    let lo = 0;
    let hi = runs.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (runs[mid][1] < i) lo = mid + 1;
      else if (runs[mid][0] > i) hi = mid - 1;
      else return true;
    }
    return false;
  }

  // The run that holds `i`, or null.
  function runAt(runs, i) {
    for (const run of runs) {
      if (run[0] > i) return null;
      if (run[1] >= i) return run;
    }
    return null;
  }

  // Number of hidden indexes below `i`.
  function hiddenBefore(runs, i) {
    let n = 0;
    for (let k = 0; k < runs.length && runs[k][0] < i; k += 1) n += Math.min(runs[k][1], i - 1) - runs[k][0] + 1;
    return n;
  }

  function hiddenTotal(runs) {
    let n = 0;
    for (const [a, b] of runs) n += b - a + 1;
    return n;
  }

  // The index of the `v`-th (0-based) visible position, counting from 1.
  function visibleToIndex(runs, v) {
    let i = v + 1;
    for (const [a, b] of runs) {
      if (a > i) break;
      i += b - a + 1;
    }
    return i;
  }

  function addRun(runs, a, b) {
    const next = runs.concat([[a, b]]).sort((x, y) => x[0] - y[0]);
    const out = [];
    for (const run of next) {
      const last = out[out.length - 1];
      if (last && run[0] <= last[1] + 1) last[1] = Math.max(last[1], run[1]);
      else out.push([run[0], run[1]]);
    }
    return out;
  }

  function removeRun(runs, a, b) {
    const out = [];
    for (const [s, e] of runs) {
      if (e < a || s > b) out.push([s, e]);
      else {
        if (s < a) out.push([s, a - 1]);
        if (e > b) out.push([b + 1, e]);
      }
    }
    return out;
  }

  // ---- merges ---------------------------------------------------------------------------------
  function buildIndex(layout) {
    const buckets = new Map();
    const tall = [];
    for (const m of layout.merges) {
      const first = Math.floor(m.r1 / BLOCK);
      const last = Math.floor(m.r2 / BLOCK);
      if (last - first > TALL_BLOCKS) {
        tall.push(m);
        continue;
      }
      for (let b = first; b <= last; b += 1) {
        const list = buckets.get(b);
        if (list) list.push(m);
        else buckets.set(b, [m]);
      }
    }
    layout.index = { buckets, tall };
  }

  function contains(m, r, c) {
    return r >= m.r1 && r <= m.r2 && c >= m.c1 && c <= m.c2;
  }

  function mergeAt(name, r, c) {
    const layout = bySheet[name];
    if (!layout || layout.merges.length === 0) return null;
    if (!layout.index) buildIndex(layout);
    const list = layout.index.buckets.get(Math.floor(r / BLOCK));
    if (list) for (const m of list) if (contains(m, r, c)) return m;
    for (const m of layout.index.tall) if (contains(m, r, c)) return m;
    return null;
  }

  function mergesIn(name, r1, c1, r2, c2) {
    const layout = bySheet[name];
    if (!layout) return [];
    return layout.merges.filter((m) => m.r1 <= r2 && m.r2 >= r1 && m.c1 <= c2 && m.c2 >= c1);
  }

  // Merges the range; merges it overlaps are replaced (the reference's add-merge rule).
  function addMerge(name, r1, c1, r2, c2) {
    const layout = entry(name);
    layout.merges = layout.merges.filter((m) => !(m.r1 <= r2 && m.r2 >= r1 && m.c1 <= c2 && m.c2 >= c1));
    if ((r2 > r1 || c2 > c1) && layout.merges.length < MAX_MERGES) layout.merges.push({ r1, c1, r2, c2 });
    layout.index = null;
    touch();
  }

  // Adds the merges of a pasted block in one pass and one version step. The rectangles do not overlap each other and lie where
  // the caller has just cleared (`removeMerges`), so none replaces another; a single cell or an upside-down rectangle is no
  // merge, and the sheet's bound ends the list.
  function addMerges(name, list) {
    const layout = entry(name);
    for (const m of list) {
      if (layout.merges.length >= MAX_MERGES) break;
      if (m.r2 >= m.r1 && m.c2 >= m.c1 && (m.r2 > m.r1 || m.c2 > m.c1)) layout.merges.push({ r1: m.r1, c1: m.c1, r2: m.r2, c2: m.c2 });
    }
    layout.index = null;
    touch();
  }

  // Unmerges every merge that touches the range; returns how many it removed.
  function removeMerges(name, r1, c1, r2, c2) {
    const layout = entry(name);
    const before = layout.merges.length;
    layout.merges = layout.merges.filter((m) => !(m.r1 <= r2 && m.r2 >= r1 && m.c1 <= c2 && m.c2 >= c1));
    layout.index = null;
    if (layout.merges.length !== before) touch();
    return before - layout.merges.length;
  }

  // ---- hidden rows and columns ------------------------------------------------------------------
  function setHidden(name, axis, a, b, hidden) {
    const layout = entry(name);
    const key = axis === "row" ? "hiddenRows" : "hiddenCols";
    layout[key] = hidden ? addRun(layout[key], a, b) : removeRun(layout[key], a, b);
    layout.rows = null;
    touch();
  }

  // ---- the rows the user or the filter hides ------------------------------------------------------
  // Sorted union of two sorted run lists.
  function unionRuns(a, b) {
    if (b.length === 0) return a;
    if (a.length === 0) return b;
    const out = [];
    let i = 0;
    let j = 0;
    while (i < a.length || j < b.length) {
      const next = j >= b.length || (i < a.length && a[i][0] <= b[j][0]) ? a[i++] : b[j++];
      const last = out[out.length - 1];
      if (last && next[0] <= last[1] + 1) last[1] = Math.max(last[1], next[1]);
      else out.push([next[0], next[1]]);
    }
    return out;
  }

  // Typed arrays over the union of the two kinds of hidden rows: every lookup is a binary search
  // (the filter can hide tens of thousands of separate runs, so a scan per row is not an option).
  function rowIndex(layout) {
    if (layout.rows) return layout.rows;
    const folded = layout.outline?.foldedRows || [];
    const tableRuns = (layout.tables || []).reduce((all, t) => unionRuns(all, t.filterHidden || []), []);
    const runs = unionRuns(unionRuns(unionRuns(layout.hiddenRows, layout.filter ? layout.filter.hidden : []), tableRuns), folded);
    const n = runs.length;
    const starts = new Int32Array(n);
    const ends = new Int32Array(n);
    const before = new Int32Array(n + 1);
    for (let k = 0; k < n; k += 1) {
      starts[k] = runs[k][0];
      ends[k] = runs[k][1];
      before[k + 1] = before[k] + (runs[k][1] - runs[k][0] + 1);
    }
    layout.rows = { n, starts, ends, before };
    return layout.rows;
  }

  // Number of runs whose first row is below `i` (`strict`) or at most `i`.
  function runsStartingBefore(ix, i, strict) {
    let lo = 0;
    let hi = ix.n;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (strict ? ix.starts[mid] < i : ix.starts[mid] <= i) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  const NO_ROWS = { n: 0, starts: new Int32Array(0), ends: new Int32Array(0), before: new Int32Array(1) };
  const NO_RUNS = { hidden: [], filtered: [] };
  const rowsOf = (name) => (bySheet[name] ? rowIndex(bySheet[name]) : NO_ROWS);

  // What the engine is told of the hidden rows of a sheet (PD-232): the rows a user hid or a folded group hid, and the rows the sheet's
  // filter and the tables' filters hid (1-based runs). `SUBTOTAL` and `AGGREGATE` leave them out. Held in the row index, which a
  // change of the layout may drop, so two answers are compared by `sameHiddenRuns`.
  function hiddenRunsOf(name) {
    const layout = bySheet[name];
    if (!layout) return NO_RUNS;
    const ix = rowIndex(layout);
    if (!ix.engine) {
      const tableRuns = (layout.tables || []).reduce((all, t) => unionRuns(all, t.filterHidden || []), []);
      ix.engine = { hidden: unionRuns(layout.hiddenRows, layout.outline?.foldedRows || []), filtered: unionRuns(layout.filter ? layout.filter.hidden : [], tableRuns) };
    }
    return ix.engine;
  }
  const sameRuns = (a, b) => a.length === b.length && a.every((run, i) => run[0] === b[i][0] && run[1] === b[i][1]);
  const sameHiddenRuns = (a, b) => a === b || (sameRuns(a.hidden, b.hidden) && sameRuns(a.filtered, b.filtered));

  // Rows hidden above row `i`.
  function rowsHiddenBefore(name, i) {
    const ix = rowsOf(name);
    const k = runsStartingBefore(ix, i, true);
    if (k === 0) return 0;
    const cut = ix.ends[k - 1] >= i ? ix.ends[k - 1] - i + 1 : 0;
    return ix.before[k] - cut;
  }

  const rowsHiddenTotal = (name) => rowsOf(name).before[rowsOf(name).n];

  // The row at 0-based visible position `v`.
  function rowAtVisible(name, v) {
    const ix = rowsOf(name);
    let lo = 0;
    let hi = ix.n;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (ix.starts[mid] - 1 - ix.before[mid] <= v) lo = mid + 1;
      else hi = mid;
    }
    return v + 1 + ix.before[lo];
  }

  function rowHidden(name, r) {
    const ix = rowsOf(name);
    const k = runsStartingBefore(ix, r, false);
    return k > 0 && ix.ends[k - 1] >= r;
  }
  // Columns the user hid and the ones a folded group hid.
  const hiddenColRuns = (name) => unionRuns(bySheet[name]?.hiddenCols || [], bySheet[name]?.outline?.foldedCols || []);
  const colHidden = (name, c) =>
    Boolean(bySheet[name]) && (runContains(bySheet[name].hiddenCols, c) || runContains(bySheet[name].outline?.foldedCols || [], c));

  // ---- JSON form (the page's save payload and the engine's `structure` answer) ---------------------
  function toJson(layout) {
    const out = {};
    if (layout.merges.length) {
      out.merges = layout.merges.map((m) => refOf(m.r1, m.c1) + ":" + refOf(m.r2, m.c2));
    }
    if (layout.hiddenRows.length) out.hiddenRows = layout.hiddenRows.map((r) => [r[0], r[1]]);
    if (layout.hiddenCols.length) out.hiddenCols = layout.hiddenCols.map((r) => [r[0], r[1]]);
    if (layout.rowHeights?.size) out.rowHeights = host.__EASYOFFICE_SHEET_ROW_HEIGHT__.toJson(layout.rowHeights);
    const defaultHeight = host.__EASYOFFICE_SHEET_ROW_HEIGHT__.defaultToJson(layout.defaultRowHeight);
    if (defaultHeight) out.defaultRowHeight = defaultHeight;
    if (layout.defaultColWidth) Object.assign(out, { defaultColWidth: { ...layout.defaultColWidth } }, layout.defaultColPx ? { defaultColPx: layout.defaultColPx } : null);
    if (layout.filter) out.filter = filterToJson(layout.filter);
    if (layout.freeze) out.freeze = { rows: layout.freeze.rows, cols: layout.freeze.cols };
    if (layout.tabColor) out.tabColor = layout.tabColor;
    if (layout.hidden) out.hidden = true;
    if (layout.veryHidden) out.veryHidden = true;
    if (layout.outline) out.outline = structuredClone(layout.outline);
    if (layout.page) out.page = structuredClone(layout.page);
    if (layout.protect) out.protect = structuredClone(layout.protect);
    if (layout.unlockedRows?.length) out.unlockedRows = layout.unlockedRows.map((r) => [r[0], r[1]]);
    if (layout.unlockedCols?.length) out.unlockedCols = layout.unlockedCols.map((r) => [r[0], r[1]]);
    if (layout.tables?.length) out.tables = structuredClone(layout.tables);
    if (layout.charts?.length) out.charts = structuredClone(layout.charts);
    if (layout.pivots?.length) out.pivots = structuredClone(layout.pivots);
    if (layout.images?.length) out.images = structuredClone(layout.images);
    if (layout.shapes?.length) out.shapes = structuredClone(layout.shapes);
    if (layout.objectArrange) out.objectArrange = structuredClone(layout.objectArrange);
    if (layout.notes?.length) out.notes = structuredClone(layout.notes);
    if (layout.sparklines) out.sparklines = structuredClone(layout.sparklines);
    if (layout.whatIf) out.whatIf = structuredClone(layout.whatIf);
    if (layout.background) out.background = { ...layout.background };
    return out;
  }

  function filterToJson(f) {
    const out = {
      range: refOf(f.range.r1, f.range.c1) + ":" + refOf(f.range.r2, f.range.c2),
      columns: structuredClone(f.columns),
    };
    if (f.hidden.length) out.hidden = f.hidden.map((r) => [r[0], r[1]]);
    if (f.hiddenButtons?.length) out.hiddenButtons = [...f.hiddenButtons];
    return out;
  }

  function filterFromJson(json) {
    const parse = host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
    const [a, b] = String(json?.range ?? "").split(":");
    const p = parse(a);
    const q = parse(b ?? "");
    if (!p || !q) return null;
    const out = {
      range: { r1: p.row, c1: p.col, r2: q.row, c2: q.col },
      columns: Array.isArray(json.columns) ? structuredClone(json.columns) : [],
      hidden: Array.isArray(json.hidden) ? json.hidden.map((r) => [r[0], r[1]]) : [],
    };
    if (Array.isArray(json.hiddenButtons) && json.hiddenButtons.length) out.hiddenButtons = [...json.hiddenButtons];
    return out;
  }

  function refOf(r, c) {
    return host.__EASYOFFICE_SHEET_GRID_UTILS__.refOf(r, c);
  }

  const objApi = () => host.__EASYOFFICE_SHEET_LAYOUT_OBJECTS__;
  const trimUtf8 = (str, maxBytes) => (objApi() ? objApi().trimUtf8(str, maxBytes) : String(str ?? ""));
  const chartsFromJson = (rawList) => (objApi() ? objApi().chartsFromJson(rawList) : Array.isArray(rawList) ? structuredClone(rawList) : []);
  const parseImageHeader = (u8) => objApi()?.parseImageHeader(u8) ?? null;
  const normalizeImageAnchor = (raw, w, h) => objApi()?.normalizeImageAnchor(raw, w, h) ?? raw;
  const imagesFromJson = (rawList) => (objApi() ? objApi().imagesFromJson(rawList) : Array.isArray(rawList) ? structuredClone(rawList) : []);
  const shapesFromJson = (rawList) => (objApi() ? objApi().shapesFromJson(rawList) : Array.isArray(rawList) ? structuredClone(rawList) : []);
  const objectArrangeFromJson = (raw) => (objApi() ? objApi().objectArrangeFromJson(raw) : raw && typeof raw === "object" ? structuredClone(raw) : null);
  const notesFromJson = (rawList) => (objApi() ? objApi().notesFromJson(rawList) : Array.isArray(rawList) ? structuredClone(rawList) : []);
  const backgroundFromJson = (raw) => (objApi() ? objApi().backgroundFromJson(raw) : raw && typeof raw === "object" ? { ...raw } : null);

  function fromJson(json) {
    const layout = blank();
    const parse = host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
    for (const text of Array.isArray(json?.merges) ? json.merges : []) {
      const [a, b] = String(text).split(":");
      const p = parse(a);
      const q = parse(b ?? "");
      if (p && q && layout.merges.length < MAX_MERGES) layout.merges.push({ r1: p.row, c1: p.col, r2: q.row, c2: q.col });
    }
    const runs = (list) =>
      (Array.isArray(list) ? list : []).filter((p) => Array.isArray(p) && p[0] >= 1 && p[1] >= p[0]).map((p) => [p[0], p[1]]);
    layout.hiddenRows = runs(json?.hiddenRows);
    layout.hiddenCols = runs(json?.hiddenCols);
    layout.rowHeights = host.__EASYOFFICE_SHEET_ROW_HEIGHT__.fromJson(json?.rowHeights);
    layout.defaultRowHeight = host.__EASYOFFICE_SHEET_ROW_HEIGHT__.defaultFromJson(json?.defaultRowHeight);
    layout.defaultColWidth = json?.defaultColWidth && typeof json.defaultColWidth === "object" ? { ...json.defaultColWidth } : null; // XLSX `defaultColWidth`, `baseColWidth`: kept so a save writes them back (PD-303)
    layout.defaultColPx = layout.defaultColWidth && Number.isInteger(json.defaultColPx) && json.defaultColPx >= MIN_COL_PX && json.defaultColPx <= MAX_DEFAULT_COL_PX ? json.defaultColPx : null; // the width the engine worked out for them (PD-305)
    layout.filter = json?.filter ? filterFromJson(json.filter) : null;
    layout.freeze = normalizeFreeze(json?.freeze);
    layout.tabColor = /^[0-9a-f]{6}$/i.test(json?.tabColor || "") ? json.tabColor.toLowerCase() : null;
    layout.veryHidden = json?.veryHidden === true;
    layout.hidden = json?.hidden === true || layout.veryHidden;
    layout.outline = json?.outline && Object.keys(json.outline).length > 0 ? structuredClone(json.outline) : null;
    layout.page = json?.page && Object.keys(json.page).length > 0 ? structuredClone(json.page) : null;
    layout.protect = json?.protect && typeof json.protect === "object" ? structuredClone(json.protect) : null;
    layout.unlockedRows = runs(json?.unlockedRows);
    layout.unlockedCols = runs(json?.unlockedCols);
    layout.tables = Array.isArray(json?.tables) ? structuredClone(json.tables) : [];
    layout.charts = chartsFromJson(json?.charts);
    layout.pivots = host.__EASYOFFICE_SHEET_PIVOT_MODEL__
      ? host.__EASYOFFICE_SHEET_PIVOT_MODEL__.pivotsFromJson(json?.pivots)
      : Array.isArray(json?.pivots)
        ? structuredClone(json.pivots)
        : [];
    layout.images = imagesFromJson(json?.images);
    layout.shapes = shapesFromJson(json?.shapes);
    layout.objectArrange = objectArrangeFromJson(json?.objectArrange);
    layout.notes = notesFromJson(json?.notes);
    layout.sparklines = Array.isArray(json?.sparklines?.groups) && json.sparklines.groups.length > 0 ? structuredClone(json.sparklines) : null; // PD-406
    layout.whatIf = json?.whatIf?.scenarios?.length || json?.whatIf?.dataTables?.length ? structuredClone(json.whatIf) : null; // PD-464
    layout.background = backgroundFromJson(json?.background); // PD-470
    return layout;
  }

  function getAll() {
    const out = {};
    for (const name of Object.keys(bySheet)) {
      const json = toJson(bySheet[name]);
      if (Object.keys(json).length > 0) out[name] = json;
    }
    return out;
  }

  function replaceAll(all) {
    const nextMap = Object.create(null);
    for (const name of Object.keys(all || {})) {
      const layout = fromJson(all[name]);
      if (!isEmpty(layout)) nextMap[name] = layout;
    }
    for (const name of Object.keys(bySheet)) delete bySheet[name];
    Object.assign(bySheet, nextMap);
    touch();
  }

  // Replaces one sheet's layout with the JSON the engine answered.
  function setSheet(name, json) {
    const prev = bySheet[name];
    const prevCharts = json && json.charts === undefined ? prev?.charts : undefined;
    const prevPivots = json && json.pivots === undefined ? prev?.pivots : undefined;
    const prevImages = json && json.images === undefined ? prev?.images : undefined;
    const prevShapes = json && json.shapes === undefined ? prev?.shapes : undefined;
    const prevObjectArrange = json && json.objectArrange === undefined ? prev?.objectArrange : undefined;
    const prevNotes = json && json.notes === undefined ? prev?.notes : undefined;
    const prevSparklines = json && json.sparklines === undefined ? prev?.sparklines : undefined;
    const prevWhatIf = json && json.whatIf === undefined ? prev?.whatIf : undefined;
    const prevBackground = json && json.background === undefined ? prev?.background : undefined;
    // The engine's answer to a row or column edit does not carry the default row height: the sheet keeps its own.
    const prevDefault = json && json.defaultRowHeight === undefined ? prev?.defaultRowHeight : null;
    let hydrated = json;
    if (Array.isArray(json?.images) && prev?.images?.length) {
      const byId = new Map(prev.images.map((im) => [im.id, im]));
      hydrated = {
        ...json,
        images: json.images.map((im) => {
          if (!im || typeof im !== "object" || im.imageId || im.data) return im;
          const old = byId.get(im.id);
          return old ? { imageId: old.imageId, naturalWidthPx: old.naturalWidthPx, naturalHeightPx: old.naturalHeightPx, ...im } : im;
        }),
      };
    }
    const layout = fromJson(hydrated);
    if (prevDefault) layout.defaultRowHeight = prevDefault;
    if (prevCharts?.length && layout.charts.length === 0) layout.charts = structuredClone(prevCharts);
    if (prevPivots?.length && layout.pivots.length === 0) layout.pivots = structuredClone(prevPivots);
    if (prevImages?.length && layout.images.length === 0) layout.images = structuredClone(prevImages);
    if (prevShapes?.length && layout.shapes.length === 0) layout.shapes = structuredClone(prevShapes);
    if (prevObjectArrange && !layout.objectArrange) layout.objectArrange = structuredClone(prevObjectArrange);
    // A fresh layout has no note index (`noteMap` is null), so the kept notes need none either.
    if (prevNotes?.length && layout.notes.length === 0) layout.notes = structuredClone(prevNotes);
    if (prevSparklines && !layout.sparklines) layout.sparklines = structuredClone(prevSparklines);
    if (prevWhatIf && !layout.whatIf) layout.whatIf = structuredClone(prevWhatIf);
    if (prevBackground && !layout.background) layout.background = { ...prevBackground };
    if (isEmpty(layout)) delete bySheet[name];
    else bySheet[name] = layout;
    touch();
  }

  const chartsOf = (name) => bySheet[name]?.charts || [];
  function setCharts(name, charts) {
    const next = chartsFromJson(charts);
    const layout = entry(name);
    layout.charts = next;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  const imagesOf = (name) => bySheet[name]?.images || [];
  function setImages(name, images) {
    const next = imagesFromJson(images);
    const layout = entry(name);
    layout.images = next;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  const shapesOf = (name) => bySheet[name]?.shapes || [];
  function setShapes(name, shapes) {
    const next = shapesFromJson(shapes);
    const layout = entry(name);
    layout.shapes = next;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  const objectArrangeOf = (name) => bySheet[name]?.objectArrange || null;
  function setObjectArrange(name, arrange) {
    const next = objectArrangeFromJson(arrange);
    const layout = entry(name);
    layout.objectArrange = next;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  function setFloatingObjects(name, patch) {
    const layout = entry(name);
    if (patch.charts !== undefined) layout.charts = chartsFromJson(patch.charts);
    if (patch.images !== undefined) layout.images = imagesFromJson(patch.images);
    if (patch.shapes !== undefined) layout.shapes = shapesFromJson(patch.shapes);
    if (patch.objectArrange !== undefined) layout.objectArrange = objectArrangeFromJson(patch.objectArrange);
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  const notesOf = (name) => bySheet[name]?.notes || [];
  function setNotes(name, notes) {
    const next = notesFromJson(notes);
    const layout = entry(name);
    layout.notes = next;
    layout.noteMap = null;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  function noteAtRef(name, ref) {
    const layout = bySheet[name];
    if (!layout || layout.notes.length === 0 || !ref) return null;
    let map = layout.noteMap;
    if (!map) {
      map = new Map();
      for (let i = 0; i < layout.notes.length; i += 1) map.set(layout.notes[i].ref, layout.notes[i]);
      layout.noteMap = map;
    }
    const key = host.__EASYOFFICE_SHEET_UTILS__ ? host.__EASYOFFICE_SHEET_UTILS__.asciiUpperJs(ref) : String(ref).toUpperCase();
    return map.get(key) || null;
  }

  const pivotBoxes = new WeakMap();
  const pivotsOf = (name) => bySheet[name]?.pivots || [];
  function setPivots(name, pivots) {
    const model = host.__EASYOFFICE_SHEET_PIVOT_MODEL__;
    const next = model ? model.pivotsFromJson(pivots) : structuredClone(pivots || []);
    const layout = entry(name);
    layout.pivots = next;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  function parseRef1(refText) {
    const gridParse = host.__EASYOFFICE_SHEET_GRID_UTILS__?.parseRef;
    if (gridParse) return gridParse(refText);
    const p = host.__EASYOFFICE_SHEET_RULES__?.parseCell(refText);
    return p ? { row: p.row + 1, col: p.col + 1 } : null;
  }

  function pivotBox(pivot) {
    const loc = String(pivot?.location || "");
    const held = pivot && typeof pivot === "object" ? pivotBoxes.get(pivot) : null;
    if (held && held.location === loc) return held;
    const [rawA, rawB] = loc.split(":");
    const a = parseRef1(rawA);
    const b = parseRef1(rawB ?? rawA);
    const box = a && b
      ? { location: loc, r1: Math.min(a.row, b.row), c1: Math.min(a.col, b.col), r2: Math.max(a.row, b.row), c2: Math.max(a.col, b.col) }
      : { location: loc, r1: 1, c1: 1, r2: 0, c2: 0 };
    if (pivot && typeof pivot === "object") pivotBoxes.set(pivot, box);
    return box;
  }

  function pivotsIn(name, r1, c1, r2, c2) {
    return pivotsOf(name).filter((p) => {
      const b = pivotBox(p);
      return b.r2 >= b.r1 && b.r1 <= r2 && b.r2 >= r1 && b.c1 <= c2 && b.c2 >= c1;
    });
  }

  const pivotAt = (name, row1, col1) => pivotsIn(name, row1, col1, row1, col1)[0] || null;

  // ---- the auto filter ---------------------------------------------------------------------------
  const filterOf = (name) => bySheet[name]?.filter || null;

  // Sets (or with null removes) the sheet's filter.
  function setFilter(name, filter) {
    const layout = entry(name);
    layout.filter = filter;
    layout.rows = null;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  // Sets the rows (1-based runs) the conditions of a table's own filter hide (PD-226).
  function setTableFilterHidden(name, tableName, runs) {
    const layout = bySheet[name];
    const table = layout?.tables?.find((t) => t.name === tableName);
    if (!table) return false;
    if (runs.length) table.filterHidden = runs.map((r) => [r[0], r[1]]);
    else delete table.filterHidden;
    layout.rows = null;
    touch();
    return true;
  }

  // Sets the conditions of a table's own filter (a list, empty for buttons without conditions; `null` for a table
  // without filter buttons) and the rows they hide.
  function setTableFilter(name, tableName, columns, runs) {
    const layout = bySheet[name];
    const table = layout?.tables?.find((t) => t.name === tableName);
    if (!table) return false;
    if (columns === null) {
      delete table.filter;
      delete table.hiddenButtons;
    } else {
      table.filter = columns;
    }
    if (runs?.length) table.filterHidden = runs.map((r) => [r[0], r[1]]);
    else delete table.filterHidden;
    layout.rows = null;
    touch();
    return true;
  }

  // Who owns the filter button of the header cell `row`, `col` of a sheet (PD-232, PD-237): a table's name for a table with filter buttons whose
  // header row has the cell (unless `hiddenButtons` hides that column's button), `null` for the sheet's filter when its header row has it
  // (unless `hiddenButtons` hides it), `undefined` for a cell with no button. The grid draws the button and the panel opens by this answer.
  function filterOwnerAt(name, row, col) {
    const table = host.__EASYOFFICE_SHEET_TABLE_STYLE__?.tableAt(name, row, col);
    if (table && table.header !== false && Array.isArray(table.filter) && tableBox(table).r1 === row) {
      return table.hiddenButtons?.includes(col) ? undefined : table.name;
    }
    const f = bySheet[name]?.filter;
    if (f && row === f.range.r1 && col >= f.range.c1 && col <= f.range.c2) {
      return f.hiddenButtons?.includes(col) ? undefined : null;
    }
    return undefined;
  }

  // Clears the conditions of a table's own filter and the rows they hide (the table keeps its filter buttons).
  // True when there was anything to clear.
  function clearTableFilter(name, tableName) {
    const layout = bySheet[name];
    const table = layout?.tables?.find((t) => t.name === tableName);
    if (!table || (!table.filter?.length && !table.filterHidden?.length)) return false;
    if (table.filter) table.filter = [];
    delete table.filterHidden;
    layout.rows = null;
    touch();
    return true;
  }

  // ---- the tables (PD-224) ----------------------------------------------------------------------------------------
  const tablesOf = (name) => bySheet[name]?.tables || [];

  // A table's rectangle `{ range, r1, c1, r2, c2 }` (1-based), parsed once per range text; `r2 < r1` for a range that is none.
  const boxes = new WeakMap();
  function tableBox(table) {
    const held = boxes.get(table);
    if (held && held.range === table.range) return held;
    const parse = host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
    const [a, b] = String(table.range).split(":").map((ref) => parse(ref));
    const box = a && b ? { range: table.range, r1: a.row, c1: a.col, r2: b.row, c2: b.col } : { range: table.range, r1: 1, c1: 1, r2: 0, c2: 0 };
    boxes.set(table, box);
    return box;
  }

  // The tables of the sheet that share a cell with the rectangle `r1..r2` by `c1..c2`.
  function tablesIn(name, r1, c1, r2, c2) {
    return tablesOf(name).filter((t) => {
      const b = tableBox(t);
      return b.r2 >= b.r1 && b.r1 <= r2 && b.r2 >= r1 && b.c1 <= c2 && b.c2 >= c1;
    });
  }

  // Replaces the tables of a sheet (the page's own changes to them: a new table, a new style, a new size); one version step.
  function setTables(name, tables) {
    const layout = entry(name);
    layout.tables = tables;
    layout.rows = null;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  // A header cell holds the text of its name: a formula typed there is fixed as the text of its result, as the
  // spreadsheet program does. `map` is the sheet's cell model, whose formula cells already hold their values.
  // True when a cell changed.
  function settleTableHeaders(map, name) {
    let changed = false;
    for (const t of tablesIn(name, 1, 1, 1048576, 16384)) {
      if (!t.header || !map) continue;
      const [from, to] = String(t.range).split(":").map((ref) => host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef(ref));
      for (let c = from.col; c <= to.col; c += 1) {
        const entry = map[refOf(from.row, c)];
        if (entry && String(entry.formula || "").startsWith("=")) {
          entry.formula = "";
          changed = true;
        }
      }
    }
    return changed;
  }

  // ---- the column names of a table follow its header cells (PD-225) ----------------------------------------------
  // `columns` of a table is what structured references are resolved against. A header cell the user changes names its
  // column anew: the list says which columns got a new name, the page rewrites the formulas that name them with the engine
  // (`tableColumn`) and then sets the name here. A header seen for the first time (a file just opened) only becomes the
  // baseline, and a header that is empty, a formula, over 255 characters or the name of another column of the table is left
  // to the engine, which repairs such names when the file is written.
  const seenHeaders = new Map();

  function tableColumnRenames(stores) {
    const renames = [];
    const parse = host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef;
    for (const name of Object.keys(bySheet)) {
      const map = stores?.[name];
      for (const t of tablesOf(name)) {
        if (!t.header || !map) continue;
        const from = parse(String(t.range).split(":")[0]);
        if (!from) continue;
        t.columns.forEach((column, i) => {
          const cell = map[refOf(from.row, from.col + i)];
          const text = String(cell?.value ?? "");
          const key = name + "|" + t.name + "|" + i;
          const before = seenHeaders.get(key);
          seenHeaders.set(key, text);
          const same = (other) => other.toLowerCase() === text.toLowerCase();
          if (before === undefined || text === before || text === column || text === "" || String(cell?.formula || "").startsWith("=")) return;
          if (Array.from(text).length > MAX_TABLE_NAME || t.columns.some((other, j) => j !== i && same(other))) return;
          renames.push({ sheet: name, table: t.name, index: i, from: column, to: text });
        });
      }
    }
    return renames;
  }

  // Forgets the header texts seen: a document opened or closed starts its tables afresh (the next look is a baseline).
  const resetTableHeaders = () => seenHeaders.clear();

  // Gives column `index` of the table the name `columnName`; true when it changed.
  function setTableColumn(sheet, table, index, columnName) {
    const t = tablesOf(sheet).find((x) => x.name === table);
    if (!t || index < 0 || index >= t.columns.length || t.columns[index] === columnName) return false;
    t.columns[index] = columnName;
    touch();
    return true;
  }

  // The table of that name on any sheet, or the table of `sheet` that has the cell (1-based row and column).
  function tableNamed(name) {
    const folded = String(name).toLowerCase();
    for (const sheet of Object.keys(bySheet)) {
      const found = tablesOf(sheet).find((t) => String(t.name).toLowerCase() === folded);
      if (found) return found;
    }
    return null;
  }

  const tableAt = (sheet, row, col) => tablesIn(sheet, row, col, row, col)[0] || null;

  const MAX_TABLE_NAME = 255;

  // `tables` of a copied sheet with names that no table of `layouts` (sheet name -> layout JSON) has: `Name_2`, `Name_3`, ...
  // cut so that the name keeps within the 255 characters a file allows.
  function copiedTables(tables, layouts) {
    const taken = new Set();
    for (const json of Object.values(layouts || {})) for (const t of json?.tables || []) taken.add(String(t.name).toLowerCase());
    return structuredClone(tables).map((t) => {
      let name = t.name;
      for (let n = 2; taken.has(name.toLowerCase()); n += 1) {
        const suffix = "_" + n;
        name = Array.from(t.name).slice(0, MAX_TABLE_NAME - suffix.length).join("") + suffix;
      }
      taken.add(name.toLowerCase());
      return { ...t, name };
    });
  }

  // ---- the view: frozen panes, tab colour and groups (PD-208) -------------------------------------
  const freezeOf = (name) => bySheet[name]?.freeze || null;
  const tabColorOf = (name) => bySheet[name]?.tabColor || null;
  const outlineOf = (name) => bySheet[name]?.outline || null;
  const hiddenOf = (name) => bySheet[name]?.hidden === true;
  const veryHiddenOf = (name) => bySheet[name]?.veryHidden === true;

  function setView(name, key, value) {
    const layout = entry(name);
    layout[key] = value;
    layout.rows = null;
    if (isEmpty(layout)) delete bySheet[name];
    touch();
  }

  const freezeAxis = (v) => (Number.isFinite(Number(v)) && Number(v) > 0 ? Math.trunc(Number(v)) : 0);
  const normalizeFreeze = (f) => { const rows = freezeAxis(f?.rows), cols = freezeAxis(f?.cols); return rows > 0 || cols > 0 ? { rows, cols } : null; };
  const setFreeze = (name, freeze) => setView(name, "freeze", normalizeFreeze(freeze));
  // The colour of the sheet's tab as "rrggbb", null for none (PD-229).
  const setTabColor = (name, rgb) => setView(name, "tabColor", /^[0-9a-f]{6}$/i.test(rgb || "") ? rgb.toLowerCase() : null);
  const setHiddenSheet = (name, hidden) => setView(name, "hidden", hidden === true);
  // The page setup of the sheet (`sheet-page.js`): the engine's `page` JSON, null for the default.
  const pageOf = (name) => bySheet[name]?.page || null;
  const setPage = (name, page) => setView(name, "page", page && Object.keys(page).length > 0 ? structuredClone(page) : null);
  // The protection of the sheet (`sheet-protect.js`): the engine's `protect` JSON, null for none.
  const protectOf = (name) => bySheet[name]?.protect || null;
  const setProtect = (name, protect) => setView(name, "protect", protect ? structuredClone(protect) : null);
  // Rows and columns whose own format is unlocked, as runs.
  const unlockedOf = (name, axis) => bySheet[name]?.[axis === "row" ? "unlockedRows" : "unlockedCols"] || [];
  const setUnlocked = (name, axis, runs) => setView(name, axis === "row" ? "unlockedRows" : "unlockedCols", runs.map((r) => [r[0], r[1]]));
  // The heights a user set (`sheet-row-height.js`): a `Map` of the row to points, replaced whole.
  const rowHeightsOf = (name) => bySheet[name]?.rowHeights || null;
  const setRowHeights = (name, map) => setView(name, "rowHeights", map);
  // The default row height in points (`sheet-row-height.js`), null for the grid's own: the height of every row with none of its own.
  const defaultRowHeightOf = (name) => bySheet[name]?.defaultRowHeight ?? null;
  const setDefaultRowHeight = (name, pt) => setView(name, "defaultRowHeight", host.__EASYOFFICE_SHEET_ROW_HEIGHT__.defaultFromJson([pt]));
  const setOutline = (name, outline) => setView(name, "outline", outline && Object.keys(outline).length > 0 ? outline : null);
  const sparklinesOf = (name) => bySheet[name]?.sparklines || null, setSparklines = (name, value) => setView(name, "sparklines", Array.isArray(value?.groups) && value.groups.length > 0 ? value : null); // the engine's `sparklines` JSON, null for none (PD-406)

  // The scenarios and data tables of a sheet (`{ scenarios: [...], dataTables: [...] }`), null for none (PD-464).
  const whatIfOf = (name) => bySheet[name]?.whatIf || null;
  const setWhatIf = (name, value) => setView(name, "whatIf", value?.scenarios?.length || value?.dataTables?.length ? value : null);
  // The worksheet page background picture (`{ mime, imageId, widthPx, heightPx }`), null for none (PD-470).
  const backgroundOf = (name) => bySheet[name]?.background || null;
  const setBackground = (name, value) => setView(name, "background", value ? backgroundFromJson(value) : null);

  // ---- how a row or column edit moves a position (the engine moves the formulas) -----------------
  // `edit` is `{ axis: "row"|"col", op: "insert"|"delete", at, count }`, `at` 1-based.
  function mapIndex(edit, i) {
    if (i < edit.at) return i;
    if (edit.op === "insert") return i + edit.count;
    return i >= edit.at + edit.count ? i - edit.count : null;
  }

  // `ref` after the edit; null when a deletion removes it.
  function remapRef(edit, ref) {
    const p = host.__EASYOFFICE_SHEET_GRID_UTILS__.parseRef(ref);
    if (!p) return ref;
    const scope = edit.axis === "row" ? edit.cols : edit.rows;
    const across = edit.axis === "row" ? p.col : p.row;
    if (scope && (across < scope[0] || across > scope[1])) return ref;
    const row = edit.axis === "row" ? mapIndex(edit, p.row) : p.row;
    const col = edit.axis === "col" ? mapIndex(edit, p.col) : p.col;
    return row === null || col === null ? null : refOf(row, col);
  }

  host.__EASYOFFICE_SHEET_LAYOUT__ = {
    mapIndex, remapRef, get: (name) => bySheet[name] || null, version: () => version, onChange: (fn) => listeners.push(fn),
    isEmpty, runContains, runAt, addRun, removeRun, hiddenBefore, hiddenTotal, visibleToIndex,
    mergeAt, mergesIn, addMerge, addMerges, removeMerges, setHidden, rowHidden, rowsHiddenBefore, rowsHiddenTotal, rowAtVisible,
    tablesOf, tablesIn, tableBox, setTables, settleTableHeaders, tableColumnRenames, resetTableHeaders, tableNamed, tableAt, setTableColumn, copiedTables,
    filterOf, setFilter, setTableFilterHidden, setTableFilter, filterOwnerAt, hiddenRunsOf, sameHiddenRuns, NO_RUNS, clearTableFilter, filterToJson,
    colHidden, hiddenColRuns, freezeOf, setFreeze, tabColorOf, setTabColor, hiddenOf, veryHiddenOf, setHiddenSheet,
    outlineOf, setOutline, rowHeightsOf, setRowHeights, defaultRowHeightOf, setDefaultRowHeight, defaultColPxOf: (name) => bySheet[name]?.defaultColPx || host.__EASYOFFICE_SHEET_DEFAULT_FONT__?.colPx() || DEFAULT_COL_PX, DEFAULT_COL_PX, pageOf, setPage, protectOf, setProtect, unlockedOf, setUnlocked,
    getAll, replaceAll, setSheet, toJson, chartsOf, setCharts, pivotsOf, setPivots, pivotBox, pivotsIn, pivotAt,
    imagesOf, setImages, shapesOf, setShapes, objectArrangeOf, setObjectArrange, setFloatingObjects, notesOf, setNotes, noteAtRef, sparklinesOf, setSparklines, whatIfOf, setWhatIf, backgroundOf, setBackground, backgroundFromJson, parseImageHeader, normalizeImageAnchor, trimUtf8,
    MAX_MERGES, MAX_CHARTS_PER_SHEET, MAX_CHART_SERIES, CHART_TYPES, CHART_LEGENDS,
    MAX_IMAGES_PER_SHEET, MAX_IMAGES_WORKBOOK, MAX_SINGLE_IMAGE_BYTES, MAX_TOTAL_IMAGE_BYTES,
    MAX_SHAPES_PER_SHEET, MAX_SHAPES_WORKBOOK, MAX_SHAPE_TEXT_BYTES,
    MAX_NOTES_PER_SHEET, MAX_NOTES_WORKBOOK, MAX_NOTE_AUTHOR_BYTES, MAX_NOTE_TEXT_BYTES, EMU_PER_PX,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
