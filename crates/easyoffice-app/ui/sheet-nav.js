// Spreadsheet grid cursor movement and visible worksheet tab navigation (PD-280, PD-291, PD-346):
// arrow steps across merged cells and hidden bands, Ctrl+Arrow contiguous data/gap jumps,
// Enter/Tab wrapping within a selection range, Page/Home/End scrolling, and worksheet tab/group stepping.
(function (host) {
  "use strict";

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const inSheet = (view, r, c) => r >= 1 && c >= 1 && r <= view.maxRows && c <= view.maxCols;

  function resolveMergeAnchor(view, pos) {
    const m = view.mergeAt(pos.r, pos.c);
    return m ? { r: m.r1, c: m.c1 } : pos;
  }

  function projectMergeEdge(view, pos, dr, dc) {
    const m = view.mergeAt(pos.r, pos.c);
    if (!m) return pos;
    return {
      r: dr > 0 ? m.r2 : dr < 0 ? m.r1 : pos.r,
      c: dc > 0 ? m.c2 : dc < 0 ? m.c1 : pos.c,
    };
  }

  function findNextVisibleCell(view, pos, dr, dc) {
    let r = pos.r + dr;
    let c = pos.c + dc;
    while (inSheet(view, r, c)) {
      if (!((dr !== 0 && view.rowHidden(r)) || (dc !== 0 && view.colHidden(c)))) {
        return { r, c };
      }
      r += dr;
      c += dc;
    }
    return null;
  }

  function step(view, from, dr, dc) {
    const next = findNextVisibleCell(view, projectMergeEdge(view, from, dr, dc), dr, dc);
    return next ? resolveMergeAnchor(view, next) : from;
  }

  function cellPopulated(view, pos) {
    const anchor = resolveMergeAnchor(view, pos);
    return view.hasValue(anchor.r, anchor.c);
  }

  // Advances along `(dr, dc)` to the boundary of the current occupied run or next occupied cell,
  // snapping over trailing empty regions outside used data limits cleanly in O(1).
  function jump(view, from, dr, dc) {
    let cursor = projectMergeEdge(view, from, dr, dc);
    let inRun = cellPopulated(view, from);
    let firstProbe = true;
    for (;;) {
      if (!inRun) {
        if ((dr > 0 && cursor.r >= view.dataRows) || (dc > 0 && cursor.c >= view.dataCols)) {
          return { r: dr > 0 ? view.maxRows : cursor.r, c: dc > 0 ? view.maxCols : cursor.c };
        }
        if (dr < 0 && cursor.r > view.dataRows + 1) cursor = { r: view.dataRows + 1, c: cursor.c };
        if (dc < 0 && cursor.c > view.dataCols + 1) cursor = { r: cursor.r, c: view.dataCols + 1 };
      }
      const next = findNextVisibleCell(view, cursor, dr, dc);
      if (!next) return cursor;
      const nextPop = cellPopulated(view, next);
      if (inRun && !nextPop && !firstProbe) return cursor;
      cursor = projectMergeEdge(view, next, dr, dc);
      if (!inRun && nextPop) return cursor;
      inRun = nextPop;
      firstProbe = false;
    }
  }

  function scanVisibleAxis(start, delta, lo, hi, hidden) {
    for (let p = start + delta; p >= lo && p <= hi; p += delta) {
      if (!hidden(p)) return p;
    }
    return null;
  }

  function firstVisibleInAxis(delta, lo, hi, hidden) {
    const entry = delta > 0 ? lo - 1 : hi + 1;
    return scanVisibleAxis(entry, delta, lo, hi, hidden) ?? (delta > 0 ? lo : hi);
  }

  function axisDescriptor(view, range, at, merge, isRow, delta) {
    if (isRow) {
      return {
        lo: range.r1,
        hi: range.r2,
        hidden: view.rowHidden,
        pos: merge ? (delta > 0 ? merge.r2 : merge.r1) : at.r,
      };
    }
    return {
      lo: range.c1,
      hi: range.c2,
      hidden: view.colHidden,
      pos: merge ? (delta > 0 ? merge.c2 : merge.c1) : at.c,
    };
  }

  function cycle(view, range, at, dr, dc) {
    const vertical = dr !== 0;
    const delta = vertical ? dr : dc;
    const merge = view.mergeAt(at.r, at.c);
    const primary = axisDescriptor(view, range, at, merge, vertical, delta);
    const secondary = axisDescriptor(view, range, at, merge, !vertical, delta);
    let nextPrim = scanVisibleAxis(primary.pos, delta, primary.lo, primary.hi, primary.hidden);
    let nextSec = secondary.pos;
    if (nextPrim === null) {
      nextPrim = firstVisibleInAxis(delta, primary.lo, primary.hi, primary.hidden);
      nextSec =
        scanVisibleAxis(secondary.pos, delta, secondary.lo, secondary.hi, secondary.hidden) ??
        firstVisibleInAxis(delta, secondary.lo, secondary.hi, secondary.hidden);
    }
    return resolveMergeAnchor(view, vertical ? { r: nextPrim, c: nextSec } : { r: nextSec, c: nextPrim });
  }

  const afterTabs = (view, origin, dr) => step(view, origin, dr, 0);

  function page(view, from, dr, dc, span) {
    let cursor = projectMergeEdge(view, from, dr, dc);
    for (let i = 0; i < span; i += 1) {
      const next = findNextVisibleCell(view, cursor, dr, dc);
      if (!next) break;
      cursor = next;
    }
    return resolveMergeAnchor(view, cursor);
  }

  function firstVisibleFrom(start, limit, hidden) {
    const hi = Math.max(1, Number(limit) || 1);
    const isHidden = typeof hidden === "function" ? hidden : () => false;
    const s = clamp(start, 1, hi);
    for (let i = s; i <= hi; i += 1) if (!isHidden(i)) return i;
    for (let i = 1; i < s; i += 1) if (!isHidden(i)) return i;
    return s;
  }

  function freezeBound(raw, max) {
    const n = Number(raw);
    return !Number.isFinite(n) || !Number.isFinite(max) || max <= 1 ? 0 : clamp(Math.trunc(n), 0, max - 1);
  }

  function home(view, from, whole) {
    if (!whole) return { r: from.r, c: firstVisibleFrom(1, view.maxCols, view.colHidden) };
    return {
      r: firstVisibleFrom(freezeBound(view.freezeRows, view.maxRows) + 1, view.maxRows, view.rowHidden),
      c: firstVisibleFrom(freezeBound(view.freezeCols, view.maxCols) + 1, view.maxCols, view.colHidden),
    };
  }

  function end(view) {
    return { r: clamp(view.dataRows, 1, view.maxRows), c: clamp(view.dataCols, 1, view.maxCols) };
  }

  function tabDirection(ev, mac, expectShift) {
    if (!ev || Boolean(ev.shiftKey) !== expectShift) return 0;
    const { key } = ev;
    if ((key === "PageDown" || key === "PageUp") && ev.ctrlKey && !ev.metaKey && !ev.altKey) {
      return key === "PageDown" ? 1 : -1;
    }
    if (mac && (key === "ArrowRight" || key === "ArrowLeft") && ev.altKey && !ev.ctrlKey && !ev.metaKey) {
      return key === "ArrowRight" ? 1 : -1;
    }
    return 0;
  }

  const sheetStep = (ev, mac) => tabDirection(ev, mac, false);
  const sheetGroupStep = (ev, mac) => tabDirection(ev, mac, true);

  function sheetTarget(shown, active, dir) {
    if (!Array.isArray(shown) || !Number.isInteger(dir) || dir === 0) return null;
    const idx = shown.indexOf(active);
    const nextIdx = idx + dir;
    return idx >= 0 && nextIdx >= 0 && nextIdx < shown.length ? shown[nextIdx] : null;
  }

  function sheetSpanBetween(shown, anchor, active, target) {
    if (!Array.isArray(shown)) return null;
    const to = shown.indexOf(target);
    if (to < 0) return null;
    const aIdx = shown.indexOf(anchor);
    const cIdx = shown.indexOf(active);
    const from = aIdx >= 0 ? aIdx : cIdx >= 0 ? cIdx : to;
    return {
      anchor: shown[from],
      active: target,
      selected: shown.slice(Math.min(from, to), Math.max(from, to) + 1),
    };
  }

  function sheetGroupRange(shown, anchor, active, dir) {
    const target = sheetTarget(shown, active, dir);
    if (target === null) return null;
    return sheetSpanBetween(shown, shown.includes(anchor) ? anchor : active, active, target);
  }

  host.__EASYOFFICE_SHEET_NAV__ = {
    step,
    jump,
    cycle,
    afterTabs,
    page,
    home,
    end,
    sheetStep,
    sheetGroupStep,
    sheetTarget,
    sheetSpanBetween,
    sheetGroupRange,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
