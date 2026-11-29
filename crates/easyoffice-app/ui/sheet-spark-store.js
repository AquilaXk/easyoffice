(function (host) {
  "use strict";

  // The sparklines of the sheets (PD-406): the engine's `sparklines` JSON of a sheet, `{ groups: [group], kept: [text], rejected }`, with
  // `group = { kind, weight, empty, hidden, markers, high, low, first, last, negative, xAxis, rtl, min, max, dateAxis, colors, items }`.
  // `items` are `[data, cell]` pairs (`"Sheet1!B2:F2"`, `"G2"`), `colors` the eight words series, negative, axis, markers, first, last,
  // high, low as `rrggbb`, `min` and `max` `["group"]` or `["custom", value]` (missing: each sparkline on its own data). The layout holds the
  // JSON (`sheet-layout.js`); this module makes the groups of 삽입 > 스파크라인, edits them without changing what it was given (a change is
  // a new object, so a cache keyed by the object never goes stale), and finds the sparkline of a cell in one lookup.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the layout JSON of the sheet and the reference helpers of the names (`parseRange`); (3) nothing ported.
  const MAX_GROUPS = 1024;
  const MAX_SPARKLINES = 100000;
  const MAX_DATA_CELLS = 16384;
  const MAX_GROUP_DATA_CELLS = 2000000;
  const STRIDE = 32768;
  const COLOR_KEYS = Object.freeze(["series", "negative", "axis", "markers", "first", "last", "high", "low"]);
  const DEFAULT_COLORS = Object.freeze(["376092", "d00000", "000000", "d00000", "d00000", "d00000", "d00000", "d00000"]);
  const KINDS = Object.freeze(["line", "column", "winloss"]);
  const FLAGS = Object.freeze(["markers", "high", "low", "first", "last", "negative"]);

  const refs = () => host.__EASYOFFICE_SHEET_REFS__;
  const names = () => host.__EASYOFFICE_SHEET_NAMES__;
  // The one quoting policy of the formulas and the charts (`sheet-utils.js`).
  const quoteSheet = (name) => host.__EASYOFFICE_SHEET_UTILS__.quoteFormulaSheetName(name);

  // The reference text of a box on a sheet: `Sheet1!B2:F2`.
  function dataText(sheet, box) {
    const corner = (r, c) => refs().colName(c) + r;
    const body = box.r1 === box.r2 && box.c1 === box.c2 ? corner(box.r1, box.c1) : corner(box.r1, box.c1) + ":" + corner(box.r2, box.c2);
    return quoteSheet(sheet) + "!" + body;
  }

  // The cell text of an item as `{ row, col }` (1-based), or null.
  const cellOf = (text) => refs().parseRef(String(text ?? ""));

  const boxes = new WeakMap();
  // The box of the data of an item (`[data, cell]`), `{ sheet, r1, c1, r2, c2 }`; a data text without a sheet is `home`'s.
  function boxOf(item, home) {
    let box = boxes.get(item);
    if (box === undefined) {
      const text = String(item[0] ?? "");
      box = names().parseRange(text) ?? (text.indexOf("!") < 0 ? ((at) => (at ? { sheet: home, ...at } : null))(names().parseAddress(text)) : null);
      boxes.set(item, box);
    }
    return box;
  }

  // How many sparklines a data box and a location box make, and which: a location of one cell takes the whole data (one row or one
  // column of it); a column of cells as tall as the data takes one row each; a row of cells as wide as the data takes one column each.
  // `{ items: [{ data: box, cell: { row, col } }] }` or `{ error: "shape" | "limit" }`.
  function plan(data, place) {
    const dr = data.r2 - data.r1 + 1;
    const dc = data.c2 - data.c1 + 1;
    const lr = place.r2 - place.r1 + 1;
    const lc = place.c2 - place.c1 + 1;
    const at = (r, c) => ({ row: r, col: c });
    const items = [];
    if (lr === 1 && lc === 1 && (dr === 1 || dc === 1)) items.push({ data, cell: at(place.r1, place.c1) });
    else if (lc === 1 && lr === dr) for (let i = 0; i < dr; i += 1) items.push({ data: { ...data, r1: data.r1 + i, r2: data.r1 + i }, cell: at(place.r1 + i, place.c1) });
    else if (lr === 1 && lc === dc) for (let j = 0; j < dc; j += 1) items.push({ data: { ...data, c1: data.c1 + j, c2: data.c1 + j }, cell: at(place.r1, place.c1 + j) });
    else return { error: "shape" };
    const cellsOf = (item) => (item.data.r2 - item.data.r1 + 1) * (item.data.c2 - item.data.c1 + 1);
    // One sparkline reads at most 16,384 cells, and a group 2,000,000 over all of its sparklines (the same limits as the file's).
    return items.some((item) => cellsOf(item) > MAX_DATA_CELLS) || items.reduce((n, item) => n + cellsOf(item), 0) > MAX_GROUP_DATA_CELLS ? { error: "limit" } : { items };
  }

  const itemOf = (entry) => [dataText(entry.data.sheet, entry.data), refs().refOf(entry.cell.row, entry.cell.col)];

  // A new group of `kind` over `entries` (`plan`'s items); `like` is a group whose options it takes.
  function makeGroup(kind, entries, like) {
    const base = like ? { ...like } : { weight: 0.75, empty: "zero", colors: [...DEFAULT_COLORS] };
    return { ...base, kind, items: entries.map(itemOf) };
  }

  const count = (sp) => (sp ? sp.groups.reduce((n, g) => n + g.items.length, 0) : 0);

  const indexes = new WeakMap();
  // The sparkline of every cell as `row * 32768 + col -> [group index, item index]`, built once for a sparklines object.
  function indexOf(sp) {
    let map = indexes.get(sp);
    if (map === undefined) {
      map = new Map();
      sp.groups.forEach((g, gi) =>
        g.items.forEach((item, ii) => {
          const at = cellOf(item[1]);
          if (at) map.set(at.row * STRIDE + at.col, [gi, ii]);
        })
      );
      indexes.set(sp, map);
    }
    return map;
  }

  const hit = (sp, row, col) => (sp ? indexOf(sp).get(row * STRIDE + col) ?? null : null);

  // The groups with a sparkline in `ranges` (`[{ r1, c1, r2, c2 }]`), in order, and the items of each that lie there.
  function selected(sp, ranges) {
    const out = [];
    if (!sp) return out;
    sp.groups.forEach((g, gi) => {
      const items = [];
      g.items.forEach((item, ii) => {
        const at = cellOf(item[1]);
        if (at && ranges.some((r) => at.row >= r.r1 && at.row <= r.r2 && at.col >= r.c1 && at.col <= r.c2)) items.push(ii);
      });
      if (items.length > 0) out.push({ group: gi, items });
    });
    return out;
  }

  const empty = () => ({ groups: [], kept: [], rejected: 0 });
  const next = (sp, groups) => ({ ...(sp ?? empty()), groups });
  const withGroup = (sp, gi, patch) => next(sp, sp.groups.map((g, i) => (i === gi ? { ...g, ...patch } : g)));
  const dropCells = (sp, cells) => ((cells.size === 0 ? sp : next(sp, sp.groups.map((g) => ({ ...g, items: g.items.filter((item) => !cells.has(item[1])) })).filter((g) => g.items.length > 0))));

  // Adds `group`, taking the place of the sparklines it covers (a cell has one sparkline); `null` past the limits.
  function add(sp, group) {
    const base = dropCells(sp ?? empty(), new Set(group.items.map((item) => item[1])));
    if (base.groups.length + 1 > MAX_GROUPS || count(base) + group.items.length > MAX_SPARKLINES) return null;
    return next(base, [...base.groups, group]);
  }

  // The sparklines at `cells` (a set of A1 texts) removed; a group left with none goes.
  const clearCells = dropCells;
  const clearGroups = (sp, gis) => next(sp, sp.groups.filter((_, i) => !gis.has(i)));

  // 그룹: the groups that hold the selected sparklines become one, with the options of the first (the cells keep their order).
  function merge(sp, gis) {
    const list = [...gis].sort((a, b) => a - b);
    if (list.length < 2) return sp;
    const first = sp.groups[list[0]];
    const merged = { ...first, items: list.flatMap((i) => sp.groups[i].items) };
    return next(sp, sp.groups.flatMap((g, i) => (i === list[0] ? [merged] : list.includes(i) ? [] : [g])));
  }

  // 그룹 해제: each selected sparkline (`picks`: `[{ group, items }]`) leaves its group and stands alone with the group's options.
  function split(sp, picks) {
    const leaving = new Map(picks.map((p) => [p.group, new Set(p.items)]));
    const groups = [];
    sp.groups.forEach((g, gi) => {
      const out = leaving.get(gi);
      if (!out) return groups.push(g);
      const rest = g.items.filter((_, ii) => !out.has(ii));
      if (rest.length > 0) groups.push({ ...g, items: rest });
      g.items.forEach((item, ii) => out.has(ii) && groups.push({ ...g, items: [item] }));
    });
    return groups.length > MAX_GROUPS ? null : next(sp, groups);
  }

  const setColor = (g, key, rgb) => ({ colors: g.colors.map((c, i) => (COLOR_KEYS[i] === key ? rgb : c)) });

  // A row or column edit of the sheet `edited` moves the data of the sparklines that read it from other sheets (the engine moves it by the
  // rule of a formula): the request lists them as `[group, item, data]` per sheet, the answer gives the data moved, or null for data a deletion took.
  function readersOf(edited, sheet, sp) {
    const fold = names().fold;
    const out = [];
    sp?.groups.forEach((g, gi) =>
      g.items.forEach((item, ii) => {
        const box = boxOf(item, sheet);
        if (box && fold(box.sheet) === fold(edited)) out.push([gi, ii, item[0]]);
      })
    );
    return out;
  }

  function applyMoved(sp, moved) {
    const to = new Map(moved.map(([gi, ii, data]) => [gi + ":" + ii, data]));
    const groups = sp.groups.map((g, gi) => ({
      ...g,
      items: g.items.flatMap((item, ii) => (to.has(gi + ":" + ii) ? (to.get(gi + ":" + ii) === null ? [] : [[to.get(gi + ":" + ii), item[1]]]) : [item])),
    }));
    return next(sp, groups.filter((g) => g.items.length > 0));
  }

  // The sparklines JSON `sp` with the data that reads the sheet `from` reading `to` instead: a renamed sheet, or the copy of a sheet (whose
  // sparklines read the copy). Every other part is shared with `sp`.
  function retargeted(sp, from, to) {
    const fold = names().fold;
    const move = (item) => {
      const at = names().parseRange(String(item[0]));
      return at && fold(at.sheet) === fold(from) ? [dataText(to, at), item[1]] : item;
    };
    return { ...sp, groups: sp.groups.map((g) => ({ ...g, items: g.items.map(move) })) };
  }

  // 시트 이름 바꾸기: every layout of `layouts` (`{ sheet: json }`) reads the new name.
  function retargetLayouts(layouts, from, to) {
    for (const key of Object.keys(layouts)) {
      if (layouts[key]?.sparklines) layouts[key] = { ...layouts[key], sparklines: retargeted(layouts[key].sparklines, from, to) };
    }
  }

  host.__EASYOFFICE_SHEET_SPARK_STORE__ = Object.freeze({
    retargeted, retargetLayouts,
    MAX_GROUPS, MAX_SPARKLINES, MAX_DATA_CELLS, MAX_GROUP_DATA_CELLS, COLOR_KEYS, DEFAULT_COLORS, KINDS, FLAGS,
    dataText, cellOf, boxOf, plan, makeGroup, count, indexOf, hit, selected, add, withGroup, clearCells, clearGroups, merge, split, setColor,
    readersOf, applyMoved,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
