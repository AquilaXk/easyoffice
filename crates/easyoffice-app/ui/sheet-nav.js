// Spreadsheet keyboard selection and sheet navigation (PD-291, PD-346): handles arrow steps,
// Ctrl+Arrow gap jumps, Enter/Tab bounded range cycling, merged-cell edge alignment, hidden row/col
// skipping, Page/Home/End positioning, and visible worksheet tab/group stepping.
(function (host) {
  "use strict";

  const inBounds = (view, r, c) => r >= 1 && c >= 1 && r <= view.maxRows && c <= view.maxCols;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

  // Computes far merge edge along movement vector (dr, dc) for merged regions.
  function edgeOf(view, at, dr, dc) {
    const m = view.mergeAt(at.r, at.c);
    if (!m) return at;
    return { r: dr > 0 ? m.r2 : dr < 0 ? m.r1 : at.r, c: dc > 0 ? m.c2 : dc < 0 ? m.c1 : at.c };
  }

  // The cell a merged range is selected by: its top-left cell.
  function anchorOf(view, at) {
    const m = view.mergeAt(at.r, at.c);
    return m ? { r: m.r1, c: m.c1 } : at;
  }

  // The next cell past `at` along `(dr, dc)` whose row and column are shown, or null past the sheet edge.
  function nextShown(view, at, dr, dc) {
    let r = at.r + dr;
    let c = at.c + dc;
    while (inBounds(view, r, c) && ((dr && view.rowHidden(r)) || (dc && view.colHidden(c)))) {
      r += dr;
      c += dc;
    }
    return inBounds(view, r, c) ? { r, c } : null;
  }

  // One arrow step from `from`: past the far edge of a merged range and over hidden rows and columns; the edge of
  // the sheet keeps the cell where it is.
  function step(view, from, dr, dc) {
    const next = nextShown(view, edgeOf(view, from, dr, dc), dr, dc);
    return next ? anchorOf(view, next) : from;
  }

  // Whether the cell, or the merged range it lies in, holds a value.
  function holds(view, at) {
    const a = anchorOf(view, at);
    return view.hasValue(a.r, a.c);
  }

  // Ctrl+Arrow gap traversal: advances to end of active value run, or across blanks to next value/sheet edge.
  function jump(view, from, dr, dc) {
    let at = edgeOf(view, from, dr, dc);
    let has = holds(view, from);
    let first = true;
    for (;;) {
      if (!has) {
        if ((dr > 0 && at.r >= view.dataRows) || (dc > 0 && at.c >= view.dataCols)) {
          return { r: dr > 0 ? view.maxRows : at.r, c: dc > 0 ? view.maxCols : at.c };
        }
        if (dr < 0 && at.r > view.dataRows + 1) at = { r: view.dataRows + 1, c: at.c };
        if (dc < 0 && at.c > view.dataCols + 1) at = { r: at.r, c: view.dataCols + 1 };
      }
      const next = nextShown(view, at, dr, dc);
      if (!next) return at;
      const nextHas = holds(view, next);
      if (has && !nextHas && !first) return at;
      at = edgeOf(view, next, dr, dc);
      if (!has && nextHas) return at;
      has = nextHas;
      first = false;
    }
  }

  // The next index past `base` along `sign` inside `[lo, hi]` that `hidden` does not hide, or null.
  function nextInside(base, sign, lo, hi, hidden) {
    let n = base + sign;
    while (n >= lo && n <= hi && hidden(n)) n += sign;
    return n >= lo && n <= hi ? n : null;
  }

  // The first shown index of `[lo, hi]` from the side `sign` comes from.
  function firstInside(sign, lo, hi, hidden) {
    return nextInside(sign > 0 ? lo - 1 : hi + 1, sign, lo, hi, hidden) ?? (sign > 0 ? lo : hi);
  }

  // Enter/Tab wrap-around stepping inside a selected multi-cell range.
  function cycle(view, range, at, dr, dc) {
    const rows = dr !== 0;
    const sign = rows ? dr : dc;
    const m = view.mergeAt(at.r, at.c);
    const far = (lo, hi) => (m ? (sign > 0 ? m[hi] : m[lo]) : null);
    const major = rows ? { lo: range.r1, hi: range.r2, hid: view.rowHidden, at: far("r1", "r2") ?? at.r } : { lo: range.c1, hi: range.c2, hid: view.colHidden, at: far("c1", "c2") ?? at.c };
    const minor = rows ? { lo: range.c1, hi: range.c2, hid: view.colHidden, at: far("c1", "c2") ?? at.c } : { lo: range.r1, hi: range.r2, hid: view.rowHidden, at: far("r1", "r2") ?? at.r };
    let along = nextInside(major.at, sign, major.lo, major.hi, major.hid);
    let across = minor.at;
    if (along === null) {
      along = firstInside(sign, major.lo, major.hi, major.hid);
      across = nextInside(minor.at, sign, minor.lo, minor.hi, minor.hid) ?? firstInside(sign, minor.lo, minor.hi, minor.hid);
    }
    return anchorOf(view, rows ? { r: along, c: across } : { r: across, c: along });
  }

  // The cell the Enter after a row of Tabs goes to: below (or above) the cell the Tabs started from, in its column.
  function afterTabs(view, origin, dr) {
    return step(view, origin, dr, 0);
  }

  // PageDown, PageUp (rows) and Alt+PageDown, Alt+PageUp (columns): `span` shown rows or columns along the direction,
  // stopping at the edge of the sheet.
  function page(view, from, dr, dc, span) {
    let at = edgeOf(view, from, dr, dc);
    for (let i = 0; i < span; i += 1) {
      const next = nextShown(view, at, dr, dc);
      if (!next) break;
      at = next;
    }
    return anchorOf(view, at);
  }

  // The first shown row or column at or past `start`, falling back to an earlier shown one.
  function firstShownFrom(start, count, hidden) {
    const limit = Math.max(1, Number(count) || 1);
    const isHidden = typeof hidden === "function" ? hidden : () => false;
    const from = clamp(start, 1, limit);
    for (let i = from; i <= limit; i += 1) if (!isHidden(i)) return i;
    for (let i = 1; i < from; i += 1) if (!isHidden(i)) return i;
    return from;
  }

  // The first shown row or column (Home).
  function firstShown(count, hidden) {
    return firstShownFrom(1, count, hidden);
  }

  function freezeOffset(raw, max) {
    const n = Number(raw);
    if (!Number.isFinite(n) || !Number.isFinite(max) || max <= 1) return 0;
    return clamp(Math.trunc(n), 0, max - 1);
  }

  // Home: the first shown column of the row; Ctrl+Home: the top-leftmost shown cell of the unfrozen pane.
  function home(view, from, whole) {
    if (!whole) return { r: from.r, c: firstShown(view.maxCols, view.colHidden) };
    const fr = freezeOffset(view.freezeRows, view.maxRows);
    const fc = freezeOffset(view.freezeCols, view.maxCols);
    return {
      r: firstShownFrom(fr + 1, view.maxRows, view.rowHidden),
      c: firstShownFrom(fc + 1, view.maxCols, view.colHidden),
    };
  }

  // Ctrl+End: the cell where the last used row meets the last used column.
  function end(view) {
    return { r: clamp(view.dataRows, 1, view.maxRows), c: clamp(view.dataCols, 1, view.maxCols) };
  }

  // The keys that go to the next or previous sheet (PD-291): Ctrl+PageDown and Ctrl+PageUp, and on a Mac Option+Right and Option+Left
  // (the Option+Arrow of the text editing is the same key, so the caller leaves it to the text while a cell is edited). Shift
  // with them selects across sheets in the spreadsheet program, which this page has no state for: it is no step. Returns 1, -1 or 0.
  // The page keys of the cell move (PageDown without Ctrl, Alt+PageDown) stay with `page`.
  function sheetStep(ev, mac) {
    if (ev.shiftKey) return 0;
    const { key } = ev;
    if ((key === "PageDown" || key === "PageUp") && ev.ctrlKey && !ev.metaKey && !ev.altKey) return key === "PageDown" ? 1 : -1;
    if (mac && (key === "ArrowRight" || key === "ArrowLeft") && ev.altKey && !ev.ctrlKey && !ev.metaKey) return key === "ArrowRight" ? 1 : -1;
    return 0;
  }

  // The keys that extend or shrink grouped sheet tabs (PD-346): Ctrl+Shift+PageDown/PageUp on all platforms, and
  // Option+Shift+Right/Left on a Mac while not editing a cell. Returns 1, -1 or 0.
  function sheetGroupStep(ev, mac) {
    if (!ev || !ev.shiftKey) return 0;
    const { key } = ev;
    if ((key === "PageDown" || key === "PageUp") && ev.ctrlKey && !ev.metaKey && !ev.altKey) return key === "PageDown" ? 1 : -1;
    if (mac && (key === "ArrowRight" || key === "ArrowLeft") && ev.altKey && !ev.ctrlKey && !ev.metaKey) return key === "ArrowRight" ? 1 : -1;
    return 0;
  }

  // The sheet `step` places from `active` among the shown sheets in tab order, null at the first or last sheet (the spreadsheet
  // program does not wrap) and when `active` is not a shown sheet.
  function sheetTarget(shown, active, step) {
    if (!Array.isArray(shown) || !Number.isInteger(step) || step === 0) return null;
    const at = shown.indexOf(active);
    const to = at + step;
    return at >= 0 && to >= 0 && to < shown.length ? shown[to] : null;
  }

  // Contiguous sheet selection `[anchor..target]` in `shown` tab order. If `anchor` is missing or hidden it falls back
  // to `active` (or `target` if `active` is absent); returns null when `target` is not in `shown`.
  function sheetSpanBetween(shown, anchor, active, target) {
    if (!Array.isArray(shown)) return null;
    const targetAt = shown.indexOf(target);
    if (targetAt < 0) return null;
    const anchorAt = shown.indexOf(anchor);
    const activeAt = shown.indexOf(active);
    const from = anchorAt >= 0 ? anchorAt : activeAt >= 0 ? activeAt : targetAt;
    const lo = Math.min(from, targetAt);
    const hi = Math.max(from, targetAt);
    return { anchor: shown[from], active: target, selected: shown.slice(lo, hi + 1) };
  }

  // Next contiguous sheet selection after stepping `step` from `active` toward/away from `anchor` among `shown` sheets.
  // Shrinking back toward `anchor` narrows the group to `[anchor..target]`; stepping out of bounds does not wrap and returns null.
  function sheetGroupRange(shown, anchor, active, step) {
    const target = sheetTarget(shown, active, step);
    if (target === null) return null;
    const effectiveAnchor = shown.includes(anchor) ? anchor : active;
    return sheetSpanBetween(shown, effectiveAnchor, active, target);
  }

  host.__EASYOFFICE_SHEET_NAV__ = { step, jump, cycle, afterTabs, page, home, end, sheetStep, sheetGroupStep, sheetTarget, sheetSpanBetween, sheetGroupRange };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
