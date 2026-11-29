// EasyOffice BASE 데이터시트 키 의도 해석(WAI-ARIA 1.2 Grid) 및 RFC 4180 경계 제한 TSV 클립보드 코덱 (PD-294).

(function (host) {
  "use strict";

  const MAX_PASTE_CHARS = 8 * 1024 * 1024, MAX_PASTE_ROWS = 10000, MAX_PASTE_COLS = 64;
  const ARROW_DELTA = Object.freeze({ ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] });
  const SINGLE_PRINTABLE = /^[\p{L}\p{M}\p{N}\p{S}\p{P}]$/u;

  function decodeEditKeyIntent(ev) {
    if (ev.altKey || ev.ctrlKey || ev.metaKey) return null;
    if (ev.key === "Escape") return { t: "cancel" };
    if (ev.key === "Enter") return { t: "walk", dr: ev.shiftKey ? -1 : 1, dc: 0 };
    if (ev.key === "Tab") return { t: "walk", dr: 0, dc: ev.shiftKey ? -1 : 1 };
    return null;
  }

  function decodeGridKeyIntent(ev) {
    const key = ev.key, shift = Boolean(ev.shiftKey), mod = Boolean(ev.ctrlKey || ev.metaKey);
    const printable = !mod && SINGLE_PRINTABLE.test(key);
    if (ev.altKey) return printable ? { t: "type", text: key } : null;
    if (ARROW_DELTA[key]) { const [dr, dc] = ARROW_DELTA[key]; return { t: "move", dr, dc, jump: mod, extend: shift }; }
    if (key === "Home") return { t: "home", whole: mod, extend: shift };
    if (key === "End") return { t: "end", whole: mod, extend: shift };
    if (key === " " && mod && !shift) return { t: "selectCol" };
    if (key === " " && shift && !mod) return { t: "selectRow" };
    if (mod) {
      const low = key.toLowerCase();
      if (!shift && (low === "d" || low === "r")) return { t: "fill", dir: low === "d" ? "down" : "right" };
      return low === "a" ? { t: "all" } : null;
    }
    if (key === "PageDown" || key === "PageUp") return { t: "page", dr: key === "PageDown" ? 1 : -1, extend: shift };
    if (key === "Tab") return { t: "walk", dr: 0, dc: shift ? -1 : 1 };
    if (key === "Enter" || key === "F2" || key === " ") return { t: "edit" };
    if (key === "Delete" || key === "Backspace") return { t: "clear" };
    if (key === "Escape") return { t: "escape" };
    return printable ? { t: "type", text: key } : null;
  }

  const intentOf = (ev, editing) => (editing ? decodeEditKeyIntent(ev) : decodeGridKeyIntent(ev));
  const rangeOf = (sel) => sel.span || { r1: Math.min(sel.ar, sel.cr), r2: Math.max(sel.ar, sel.cr), c1: Math.min(sel.ac, sel.cc), c2: Math.max(sel.ac, sel.cc) };
  const single = (r, c) => ({ ar: r, ac: c, cr: r, cc: c, span: null, tabFrom: null });
  const isSingle = (range) => range.r1 === range.r2 && range.c1 === range.c2;

  function selectionAfter(view, sel, intent, pageSpan) {
    const nav = host.__EASYOFFICE_SHEET_NAV__, extend = Boolean(intent.extend);
    const anchorSel = sel.span ? { ...sel, cr: sel.ar, cc: sel.ac, span: null } : sel;
    const cursor = extend ? { r: anchorSel.cr, c: anchorSel.cc } : { r: anchorSel.ar, c: anchorSel.ac };
    let nextPos = null;
    if (intent.t === "move") nextPos = intent.jump ? nav.jump(view, cursor, intent.dr, intent.dc) : nav.step(view, cursor, intent.dr, intent.dc);
    else if (intent.t === "home") nextPos = nav.home(view, { r: anchorSel.ar, c: anchorSel.ac }, intent.whole);
    else if (intent.t === "end") nextPos = intent.whole ? nav.end(view) : { r: cursor.r, c: view.maxCols };
    else if (intent.t === "page") nextPos = nav.page(view, cursor, intent.dr, 0, pageSpan);
    if (!nextPos) return sel;
    return extend ? { ...anchorSel, cr: nextPos.r, cc: nextPos.c, tabFrom: null } : single(nextPos.r, nextPos.c);
  }

  function walkAfter(view, sel, dr, dc) {
    const nav = host.__EASYOFFICE_SHEET_NAV__, box = rangeOf(sel), at = { r: sel.ar, c: sel.ac };
    if (!isSingle(box)) {
      const next = nav.cycle(view, box, at, dr, dc);
      return { ...sel, ar: next.r, ac: next.c, cr: next.r, cc: next.c, span: box, tabFrom: null };
    }
    const tabAnchor = dc > 0 && !dr ? sel.tabFrom || at : null;
    const origin = dr > 0 && sel.tabFrom ? sel.tabFrom : at;
    const next = nav.step(view, origin, dr, dc);
    return { ...single(next.r, next.c), tabFrom: tabAnchor };
  }

  function emptyValueOf(field) {
    if (field.type === "checkbox") return false;
    return field.type === "multiSelect" || field.type === "relation" ? [] : "";
  }

  const formatTsvField = (raw) => {
    const str = String(raw ?? "");
    return /[\t\r\n"]/.test(str) ? `"${str.replaceAll('"', '""')}"` : str;
  };
  const toTsv = (rows) => rows.map((row) => row.map(formatTsvField).join("\t")).join("\n");

  // RFC 4180 변형(탭 구분자) 단일 패스 상태 스캐너: 필드 시작의 따옴표만 열리고 8MiB·1만행·64열 초과 시 전체 거부한다.
  function parseTsv(text) {
    const raw = String(text ?? "");
    if (raw.length > MAX_PASTE_CHARS) return null;
    const src = raw.includes("\r") ? raw.replace(/\r\n?/g, "\n") : raw;
    const out = [];
    let currentRow = [], buf = "", fieldStart = 0, atFieldStart = true, inQuotes = false, closedQuote = false;

    const pushField = (endIdx) => {
      if (currentRow.length >= MAX_PASTE_COLS) return false;
      currentRow.push(closedQuote ? buf : src.slice(fieldStart, endIdx));
      buf = ""; fieldStart = endIdx + 1; atFieldStart = true; inQuotes = false; closedQuote = false;
      return true;
    };

    for (let i = 0; i < src.length; i += 1) {
      const ch = src.charCodeAt(i);
      if (inQuotes) {
        if (ch === 34) {
          if (src.charCodeAt(i + 1) === 34) { buf += '"'; i += 1; }
          else { inQuotes = false; closedQuote = true; }
        } else {
          buf += src[i];
        }
        continue;
      }
      if (atFieldStart && ch === 34) { inQuotes = true; atFieldStart = false; continue; }
      if (ch === 9) { if (!pushField(i)) return null; continue; }
      if (ch === 10) {
        if (!pushField(i)) return null;
        if (out.length >= MAX_PASTE_ROWS) return null;
        out.push(currentRow);
        currentRow = [];
        continue;
      }
      atFieldStart = false;
      if (closedQuote) closedQuote = false;
    }

    if (fieldStart < src.length || currentRow.length > 0) {
      if (!pushField(src.length)) return null;
      if (out.length >= MAX_PASTE_ROWS) return null;
      out.push(currentRow);
    }
    return out;
  }

  host.__EASYOFFICE_BASE_CELL_NAV__ = Object.freeze({ intentOf, rangeOf, single, isSingle, selectionAfter, walkAfter, emptyValueOf, toTsv, parseTsv, MAX_PASTE_CHARS, MAX_PASTE_ROWS, MAX_PASTE_COLS });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
