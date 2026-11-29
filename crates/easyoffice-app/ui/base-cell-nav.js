// EasyOffice BASE 데이터시트 키 의도 해석(WAI-ARIA 1.2 Grid) 및 RFC 4180 경계 제한 TSV 클립보드 코덱 (PD-294).

(function (host) {
  "use strict";

  const MAX_PASTE_CHARS = 8 * 1024 * 1024, MAX_PASTE_ROWS = 10000, MAX_PASTE_COLS = 64;
  const ARROW_DELTA = Object.freeze({ ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] });
  const SINGLE_PRINTABLE = /^[\p{L}\p{M}\p{N}\p{S}\p{P}]$/u;

  const EDIT_KEY_BINDINGS = Object.freeze({
    Escape: () => ({ t: "cancel" }),
    Enter: (ev) => ({ t: "walk", dr: ev.shiftKey ? -1 : 1, dc: 0 }),
    Tab: (ev) => ({ t: "walk", dr: 0, dc: ev.shiftKey ? -1 : 1 }),
  });

  function decodeEditKeyIntent(ev) {
    if (ev.altKey || ev.ctrlKey || ev.metaKey) return null;
    const handler = EDIT_KEY_BINDINGS[ev.key];
    return handler ? handler(ev) : null;
  }

  const PLAIN_GRID_KEYS = Object.freeze({
    Enter: { t: "edit" },
    F2: { t: "edit" },
    " ": { t: "edit" },
    Delete: { t: "clear" },
    Backspace: { t: "clear" },
    Escape: { t: "escape" },
  });

  const CTRL_GRID_LETTERS = Object.freeze({
    a: { t: "all" },
    d: { t: "fill", dir: "down" },
    r: { t: "fill", dir: "right" },
  });

  function decodeCtrlGridKey(key, shift) {
    if (ARROW_DELTA[key]) {
      const [dr, dc] = ARROW_DELTA[key];
      return { t: "move", dr, dc, jump: true, extend: shift };
    }
    if (key === "Home" || key === "End") return { t: key === "Home" ? "home" : "end", whole: true, extend: shift };
    if (key === " " && !shift) return { t: "selectCol" };
    if (shift) return null;
    return CTRL_GRID_LETTERS[key.toLowerCase()] || null;
  }

  function decodeGridKeyIntent(ev) {
    const key = ev.key;
    const shift = Boolean(ev.shiftKey);
    const hasMod = Boolean(ev.ctrlKey || ev.metaKey);
    const isChar = !hasMod && SINGLE_PRINTABLE.test(key);
    if (ev.altKey) return isChar ? { t: "type", text: key } : null;
    if (hasMod) return decodeCtrlGridKey(key, shift);
    if (key === " " && shift) return { t: "selectRow" };
    if (ARROW_DELTA[key]) {
      const [dr, dc] = ARROW_DELTA[key];
      return { t: "move", dr, dc, jump: false, extend: shift };
    }
    if (key === "Home" || key === "End") return { t: key === "Home" ? "home" : "end", whole: false, extend: shift };
    if (key === "PageDown" || key === "PageUp") return { t: "page", dr: key === "PageDown" ? 1 : -1, extend: shift };
    if (key === "Tab") return { t: "walk", dr: 0, dc: shift ? -1 : 1 };
    if (Object.hasOwn(PLAIN_GRID_KEYS, key)) return PLAIN_GRID_KEYS[key];
    return isChar ? { t: "type", text: key } : null;
  }

  const intentOf = (ev, editing) => (editing ? decodeEditKeyIntent(ev) : decodeGridKeyIntent(ev));
  const rangeOf = (sel) => sel.span || { r1: Math.min(sel.ar, sel.cr), r2: Math.max(sel.ar, sel.cr), c1: Math.min(sel.ac, sel.cc), c2: Math.max(sel.ac, sel.cc) };
  const single = (r, c) => ({ ar: r, ac: c, cr: r, cc: c, span: null, tabFrom: null });
  const isSingle = (range) => range.r1 === range.r2 && range.c1 === range.c2;

  const ARIA_FOCUS_RESOLVERS = Object.freeze({
    move: (nav, view, focus, _anchor, intent) =>
      intent.jump ? nav.jump(view, focus, intent.dr, intent.dc) : nav.step(view, focus, intent.dr, intent.dc),
    home: (nav, view, _focus, anchor, intent) => nav.home(view, anchor, intent.whole),
    end: (nav, view, focus, _anchor, intent) => (intent.whole ? nav.end(view) : { r: focus.r, c: view.maxCols }),
    page: (nav, view, focus, _anchor, intent, pageSpan) => nav.page(view, focus, intent.dr, 0, pageSpan),
  });

  function selectionAfter(view, sel, intent, pageSpan) {
    const resolver = ARIA_FOCUS_RESOLVERS[intent.t];
    if (!resolver) return sel;
    const nav = host.__EASYOFFICE_SHEET_NAV__;
    const extend = Boolean(intent.extend);
    const baseSel = sel.span ? { ...sel, cr: sel.ar, cc: sel.ac, span: null } : sel;
    const anchor = { r: baseSel.ar, c: baseSel.ac };
    const focus = extend ? { r: baseSel.cr, c: baseSel.cc } : anchor;
    const dest = resolver(nav, view, focus, anchor, intent, pageSpan);
    if (!dest) return sel;
    return extend ? { ...baseSel, cr: dest.r, cc: dest.c, tabFrom: null } : single(dest.r, dest.c);
  }

  function walkAfter(view, sel, dr, dc) {
    const nav = host.__EASYOFFICE_SHEET_NAV__;
    const box = rangeOf(sel);
    const active = { r: sel.ar, c: sel.ac };
    if (!isSingle(box)) {
      const wrapped = nav.cycle(view, box, active, dr, dc);
      return { ...sel, ar: wrapped.r, ac: wrapped.c, cr: wrapped.r, cc: wrapped.c, span: box, tabFrom: null };
    }
    // 표 입력 흐름: 오른쪽 Tab 행의 시작 열을 기억해 Enter 시 다음 행의 시작 열로 되돌린다.
    const nextTabOrigin = dc > 0 && dr === 0 ? sel.tabFrom || active : null;
    const startCell = dr > 0 && sel.tabFrom ? sel.tabFrom : active;
    const dest = nav.step(view, startCell, dr, dc);
    return { ...single(dest.r, dest.c), tabFrom: nextTabOrigin };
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
