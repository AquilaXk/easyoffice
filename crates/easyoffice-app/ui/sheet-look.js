// 참조 구현 (reference implementation): Univer (https://github.com/dream-num/univer, Apache-2.0,
// Copyright 2023-present DreamNum Co., Ltd., commit 5a06a7842c8e13fa0646d0733dc3662cf4b330b9):
//   packages/sheets/src/commands/commands/set-border.command.ts -> prepareEdgeRange (:109-176), the
//     inner edges (:257-319), outlineBorder (:353-389) and clearBorder (:389-452): an edge is written on
//     both cells that share it, and the ring around the range takes the facing side;
//   packages/engine-render/src/components/sheets/sheet.render-skeleton.ts -> _setBorderProps (:1764-1800):
//     a cell draws its own sides and the later cell wins a shared slot.
// Modifications: edges are `"<line>:<rrggbb>"` strings on a frozen per-cell object shared through the
// style intern table, the plan is a list of changed cells, there are no diagonals, and the DOM table
// draws each shared edge once in the grid line of the first cell.
//

(function (host) {
  "use strict";

  // Alignment, wrapping, borders and colors of a sheet cell (PD-207, PD-227): the style keys, the border edit
  // plans and the CSS a cell takes. `fill` and `fontColor` are `rrggbb` strings (no key: no fill, automatic
  // text). A cell style carries `textAlign` (`left|center|right`),
  // `verticalAlign` (`top|middle`; the bottom is the default and has no key), `wrap` (`true`) and
  // `border`, a frozen `{ t, r, b, l }` whose edges are `"<line>:<rrggbb>"` strings (the save payload
  // uses the same text). Edges are kept on both cells that share them, so an edit of a range also
  // writes the facing side of the ring around it; where two cells disagree the cell after wins.

  const H_ALIGNS = ["left", "center", "right"];
  const V_ALIGNS = ["top", "middle"];
  const LINES = ["thin", "thick", "dashed", "dotted", "double"];
  const SIDES = ["t", "r", "b", "l"];
  const DEFAULT_COLOR = "000000";
  // CSS of a line kind: [style, width in px].
  const LINE_CSS = { thin: ["solid", 1], thick: ["solid", 2], dashed: ["dashed", 1], dotted: ["dotted", 1], double: ["double", 3] };
  const SIDE_CSS = { t: "Top", r: "Right", b: "Bottom", l: "Left" };
  // The protection flags of a cell (PD-216) travel as style keys too: `unlocked`, `locked` (kept locked inside an
  // unlocked row or column) and `hideFormula`, all `true` or absent.
  // `cellStyle` is the name of the named cell style the cell is made from (PD-404, `sheet-cell-style-list.js`): it travels with the look.
  const LOOK_KEYS = ["textAlign", "verticalAlign", "wrap", "textRotation", "border", "unlocked", "locked", "hideFormula", "fill", "fontColor", "cellStyle"];
  // Text with no color of its own is white on a dark fill (a luminance of 62 of 255 or less), black on
  // any other fill, and the theme's text color on a cell without a fill.
  const DARK_FILL_LUMINANCE = 62;

  // `rrggbb` from `#rrggbb`, `rrggbb` or `#rgb` (any case); null for anything else.
  function normalizeColor(text) {
    const t = String(text ?? "").trim().replace(/^#/, "").toLowerCase();
    if (/^[0-9a-f]{6}$/.test(t)) return t;
    if (/^[0-9a-f]{3}$/.test(t)) return t[0] + t[0] + t[1] + t[1] + t[2] + t[2];
    return null;
  }

  function parseEdge(text) {
    if (typeof text !== "string") return null;
    const at = text.indexOf(":");
    if (at < 0) return null;
    const line = text.slice(0, at);
    const color = text.slice(at + 1);
    return LINES.includes(line) && /^[0-9a-f]{6}$/.test(color) ? { line, color } : null;
  }

  // The edge text of a line kind and a color; null when either is not allowed.
  function edgeText(line, color) {
    const rgb = normalizeColor(color ?? DEFAULT_COLOR);
    return LINES.includes(line) && rgb ? line + ":" + rgb : null;
  }

  // A frozen border of the valid edges of `border`, or "" when it has none.
  function freezeBorder(border) {
    if (!border || typeof border !== "object") return "";
    const out = {};
    let any = false;
    for (const side of SIDES) {
      if (parseEdge(border[side])) {
        out[side] = border[side];
        any = true;
      }
    }
    return any ? Object.freeze(out) : "";
  }

  const borderKey = (b) => (b ? (b.t || "") + "|" + (b.r || "") + "|" + (b.b || "") + "|" + (b.l || "") : "");

  // The same text for every style with this look: the part of `internStyle`'s key that is new.
  const protectKey = (st) => (st.unlocked ? "u" : "") + (st.locked ? "l" : "") + (st.hideFormula ? "h" : "");
  const normRot = (v) => (Number.isInteger(v) && v >= -90 && v <= 90 ? v : 0);
  const lookKey = (st) => (st ? (st.textAlign || "") + "|" + (st.verticalAlign || "") + "|" + (st.wrap ? 1 : 0) + "|" + normRot(st.textRotation) + "|" + borderKey(st.border) + "|" + protectKey(st) + "|" + (st.fill || "") + "|" + (st.fontColor || "") : "|||0|0||||");

  // Whether a wrapped cell was ever made in this page: a sheet is scanned for wrapped rows only then (every
  // wrapped style comes from `internStyle`, a clone of the model, or a file open, and each of them notes it).
  let wrapSeen = false;
  const markWrap = () => {
    wrapSeen = true;
  };
  // A font this large (px) makes a row taller than the grid's row height, which is the least a row is (22 px, `sheet-row-fit.js`).
  const TALL_FONT_PX = 18;
  // Notes a style that can make its row taller than the plain one: a wrapped cell or a large font.
  const noteRowFit = (st) => {
    if (st.wrap || Number.parseFloat(st.fontSize) >= TALL_FONT_PX) wrapSeen = true;
  };

  const hasLook = (st) => Boolean(st) && Boolean(st.textAlign || st.verticalAlign || st.wrap || normRot(st.textRotation) || st.border || st.unlocked || st.locked || st.hideFormula || st.fill || st.fontColor || st.cellStyle);

  // The text color a cell shows as `rrggbb`, "" for the theme's own.
  function autoTextColor(fill) {
    const n = Number.parseInt(fill, 16);
    return ((((n >> 16) & 255) * 76 + ((n >> 8) & 255) * 151 + (n & 255) * 29) >> 8) <= DARK_FILL_LUMINANCE ? "ffffff" : "000000";
  }
  const textColorOf = (st) => st?.fontColor || (st?.fill ? autoTextColor(st.fill) : "");

  // `border` with the edge of `side` replaced (`null` removes it); "" when no edge is left.
  function withSide(border, side, edge) {
    const next = { ...(border || {}) };
    if (edge) next[side] = edge;
    else delete next[side];
    return freezeBorder(next);
  }

  // ---- border edit plans -------------------------------------------------------------------------
  // `kind`: `all`, `outer`, `inner`, `innerH`, `innerV`, `top`, `bottom`, `left`, `right` or `none`; `edge` is an edge text.
  // `rg` is `{ r1, c1, r2, c2 }`; `borderAt(r, c)` answers a cell's current border ("" or undefined for
  // none) and `maxRow`/`maxCol` bound the ring. The result lists `{ r, c, border }` for the cells whose
  // border changes (`border` is "" when no edge is left).
  function planBorders(rg, kind, edge, borderAt, maxRow, maxCol) {
    const changed = new Map();
    const key = (r, c) => r * 32768 + c;
    const set = (r, c, side, value) => {
      if (r < 1 || c < 1 || r > maxRow || c > maxCol) return;
      const at = key(r, c);
      const hit = changed.get(at);
      const current = hit ? hit.border : borderAt(r, c);
      if ((current?.[side] || null) === (value || null)) return;
      changed.set(at, { r, c, border: withSide(current, side, value) });
    };
    const top = (value) => {
      for (let c = rg.c1; c <= rg.c2; c += 1) {
        set(rg.r1, c, "t", value);
        set(rg.r1 - 1, c, "b", value);
      }
    };
    const bottom = (value) => {
      for (let c = rg.c1; c <= rg.c2; c += 1) {
        set(rg.r2, c, "b", value);
        set(rg.r2 + 1, c, "t", value);
      }
    };
    const left = (value) => {
      for (let r = rg.r1; r <= rg.r2; r += 1) {
        set(r, rg.c1, "l", value);
        set(r, rg.c1 - 1, "r", value);
      }
    };
    const right = (value) => {
      for (let r = rg.r1; r <= rg.r2; r += 1) {
        set(r, rg.c2, "r", value);
        set(r, rg.c2 + 1, "l", value);
      }
    };
    const innerV = (value) => {
      for (let r = rg.r1; r <= rg.r2; r += 1) {
        for (let c = rg.c1; c < rg.c2; c += 1) {
          set(r, c, "r", value);
          set(r, c + 1, "l", value);
        }
      }
    };
    const innerH = (value) => {
      for (let r = rg.r1; r < rg.r2; r += 1) {
        for (let c = rg.c1; c <= rg.c2; c += 1) {
          set(r, c, "b", value);
          set(r + 1, c, "t", value);
        }
      }
    };
    const inner = (value) => {
      innerV(value);
      innerH(value);
    };
    const outer = (value) => {
      top(value);
      bottom(value);
      left(value);
      right(value);
    };
    if (kind === "none") {
      for (let r = rg.r1; r <= rg.r2; r += 1) {
        for (let c = rg.c1; c <= rg.c2; c += 1) for (const side of SIDES) set(r, c, side, null);
      }
      outer(null);
    } else if (kind === "all") {
      outer(edge);
      inner(edge);
    } else if (kind === "outer") outer(edge);
    else if (kind === "inner") inner(edge);
    else if (kind === "top") top(edge);
    else if (kind === "bottom") bottom(edge);
    else if (kind === "left") left(edge);
    else if (kind === "right") right(edge);
    else if (kind === "innerH") innerH(edge);
    else if (kind === "innerV") innerV(edge);
    return [...changed.values()];
  }

  // ---- CSS of a cell -------------------------------------------------------------------------------
  const LINE_HEIGHT_RATIO = 1.35;
  const WRAP_PAD_V = 3;

  // Print draws the edge as a real border in its own color.
  function edgeCss(edge) {
    const e = parseEdge(edge);
    if (!e) return null;
    const [style, width] = LINE_CSS[e.line];
    return { style, width: width + "px", color: "#" + e.color };
  }

  // The screen draws an edge so that it never moves the cell's content: a shared edge sits in the grid
  // line (a 1px border, the width the grid line already has), a thick or double line adds the rest of its
  // width as an inset shadow, and the first row's top and the first column's left edge are shadows too
  // (dashed and dotted lines there need a border). A black edge is the automatic color: it follows the
  // theme's text color, the file keeps `000000`.
  const AUTO_COLOR = "var(--color-text)";
  const GAP_COLOR = "var(--ui-surface)";
  const SHADOW_DIR = { t: [0, 1], r: [-1, 0], b: [0, -1], l: [1, 0] };
  const shadow = (side, px, color) => {
    const [dx, dy] = SHADOW_DIR[side];
    return "inset " + dx * px + "px " + dy * px + "px 0 0 " + color;
  };

  function screenEdge(side, edge, slot) {
    const e = parseEdge(edge);
    if (!e) return null;
    const color = e.color === DEFAULT_COLOR ? AUTO_COLOR : "#" + e.color;
    const dashed = e.line === "dashed" || e.line === "dotted";
    if (slot) {
      const shadows = e.line === "thick" ? [shadow(side, 1, color)] : e.line === "double" ? [shadow(side, 1, GAP_COLOR), shadow(side, 2, color)] : [];
      return { border: { style: dashed ? e.line : "solid", color }, shadows };
    }
    if (dashed) return { border: { style: e.line, color }, shadows: [] };
    const bands = e.line === "thick" ? [shadow(side, 2, color)] : e.line === "double" ? [shadow(side, 1, color), shadow(side, 2, GAP_COLOR), shadow(side, 3, color)] : [shadow(side, 1, color)];
    return { border: null, shadows: bands };
  }

  // Sets or clears the border of one side of `td`; the shadows of the side are returned.
  function paintSide(td, side, edge) {
    const css = screenEdge(side, edge, side === "r" || side === "b");
    const name = "border" + SIDE_CSS[side];
    td.style[name + "Style"] = css?.border ? css.border.style : "";
    td.style[name + "Width"] = css?.border ? "1px" : "";
    td.style[name + "Color"] = css?.border ? css.border.color : "";
    return css ? css.shadows : [];
  }

  // The edge each side of the cell at (row, col) takes: the right and bottom edges are drawn in the
  // grid line of this cell and come from the cell after when it has one, the top and left edges of the
  // first row and column are drawn by the cell itself. `borderAt(r, c)` is as in `planBorders`;
  // `span` is `{ r2, c2 }` of a merged range anchored here.
  function resolveEdges(row, col, borderAt, span) {
    const own = borderAt(row, col);
    const lastRow = span ? span.r2 : row;
    const lastCol = span ? span.c2 : col;
    const rightOwn = lastCol === col ? own : borderAt(row, lastCol);
    const bottomOwn = lastRow === row ? own : borderAt(lastRow, col);
    return {
      t: row === 1 ? own?.t || null : null,
      l: col === 1 ? own?.l || null : null,
      r: borderAt(row, lastCol + 1)?.l || rightOwn?.r || null,
      b: borderAt(lastRow + 1, col)?.t || bottomOwn?.b || null,
    };
  }

  // The border a cell is drawn with when conditional formats draw edges too (PD-284): the edges a rule draws on the cell
  // (`here`) and the facing edges of the cells around it win over the cell's own, the way the style of a rule wins over the
  // cell's. A shared edge is drawn once (see `resolveEdges`), so a neighbour's rule edge must reach this cell's side as well.
  // `own` and the rule edges are `{ t, r, b, l }` or undefined; the result is a plain object that is not kept.
  function overlayRuleEdges(own, here, above, right, below, left) {
    return {
      t: here?.t || above?.b || own?.t,
      r: here?.r || right?.l || own?.r,
      b: here?.b || below?.t || own?.b,
      l: here?.l || left?.r || own?.l,
    };
  }

  // The fill and text color go through custom properties and attributes, as the conditional format colors do:
  // the selection, the conditional format and the number format color keep their own place above them in CSS.
  // Explicit black text on a cell with no fill is marked `black`: the dark theme shows it as the theme's text.
  function paintColors(td, st) {
    const s = td.style;
    const fill = st?.fill || "";
    const fg = st?.fontColor || "";
    // Most cells have no color and had none: nothing to write or remove.
    if (!fill && !fg && !td._colored) return;
    td._colored = Boolean(fill || fg);
    // Text with no color of its own on a fill is black or white by the fill (`--cell-auto-fg`); CSS keeps it
    // below the hyperlink look.
    const auto = !fg && fill ? autoTextColor(fill) : "";
    for (const [name, mark, value, markValue] of [
      ["--cell-fill", "fill", fill, "1"],
      ["--cell-fg", "fg", fg, fg === "000000" && !fill ? "black" : "1"],
      ["--cell-auto-fg", null, auto, ""],
    ]) {
      if (value) {
        s.setProperty(name, "#" + value);
        if (mark) td.dataset[mark] = markValue;
      } else {
        s.removeProperty(name);
        if (mark) delete td.dataset[mark];
      }
    }
  }

  function syncRotSpan(td) {
    const doc = td?.ownerDocument || host.document;
    if (!td || !doc) return;
    const rot = normRot(Number(td.dataset?.rot));
    const existing = td.firstElementChild?.classList?.contains?.("cell-rot") ? td.firstElementChild : null;
    if (!rot || td.classList.contains("editing")) {
      if (existing) td.textContent = existing.textContent || "";
      return;
    }
    if (existing) return;
    if (!td.firstChild) return;
    const span = doc.createElement("span");
    span.className = "cell-rot";
    while (td.firstChild) span.appendChild(td.firstChild);
    td.appendChild(span);
  }

  function paintRotation(td, st) {
    const rot = normRot(st?.textRotation);
    const s = td.style;
    if (rot) {
      td.dataset.rot = String(rot);
      s.setProperty("--cell-rot", -rot + "deg");
    } else if (td.dataset.rot !== undefined) {
      delete td.dataset.rot;
      s.removeProperty("--cell-rot");
    }
    syncRotSpan(td);
  }

  // Draws the look of `st` on `td` (alignment, wrapping, rotation and the resolved edges); a cell painted before
  // with another look is reset first. `fontPx` is the line height basis of wrapped text.
  function paintTd(td, st, row, col, borderAt, span) {
    const edges = resolveEdges(row, col, borderAt, span);
    const basePx = host.__EASYOFFICE_SHEET_DEFAULT_FONT__?.baseFontPx?.() ?? 14.67;
    const sig = lookKey(st) + "/" + (edges.t || "") + (edges.r || "") + (edges.b || "") + (edges.l || "") + (st?.wrap ? "/" + (st.fontSize || basePx) : "");
    if (td._lk === sig) {
      if (normRot(st?.textRotation)) syncRotSpan(td);
      return;
    }
    td._lk = sig;
    const s = td.style;
    s.textAlign = st?.textAlign || "";
    s.verticalAlign = st?.verticalAlign || "";
    const shadows = SIDES.flatMap((side) => paintSide(td, side, edges[side]));
    if (shadows.length > 0) s.setProperty("--lk-shadow", shadows.join(", "));
    else s.removeProperty("--lk-shadow");
    td.classList.toggle("lk-shadow", shadows.length > 0);
    paintColors(td, st);
    paintRotation(td, st);
    if (st?.wrap) {
      s.whiteSpace = "pre-wrap";
      s.overflowWrap = "anywhere";
      s.textOverflow = "clip";
      const px = Number.parseFloat(st.fontSize) || basePx;
      s.lineHeight = Math.round(px * LINE_HEIGHT_RATIO) + "px";
      s.paddingTop = WRAP_PAD_V + "px";
      s.paddingBottom = WRAP_PAD_V + "px";
    } else if (s.whiteSpace) {
      s.whiteSpace = "";
      s.overflowWrap = "";
      s.textOverflow = "";
      s.lineHeight = "";
      s.paddingTop = "";
      s.paddingBottom = "";
    }
  }

  // The look of a printed cell (PD-207): alignment, wrapping and the cell's own edges through the CSS object
  // model; where two neighbours disagree the collapsed table borders decide.
  function printStyle(td, st) {
    if (!st) return;
    const s = td.style;
    if (st.fontSize) s.fontSize = st.fontSize;
    if (st.fontFamily) s.fontFamily = st.fontFamily;
    if (st.textAlign) s.textAlign = st.textAlign;
    s.verticalAlign = st.verticalAlign || "bottom";
    if (st.wrap) {
      s.whiteSpace = "pre-wrap";
      s.overflowWrap = "anywhere";
    }
    if (st.fill) s.backgroundColor = "#" + st.fill;
    const fg = textColorOf(st);
    if (fg) s.color = "#" + fg;
    const rot = normRot(st.textRotation);
    if (rot) {
      td.dataset.rot = String(rot);
      s.setProperty("--cell-rot", -rot + "deg");
      syncRotSpan(td);
    }
    printEdges(s, st.border);
  }

  // The edges `{ t, r, b, l }` of a printed cell through the CSS object model.
  function printEdges(s, border) {
    for (const side of SIDES) {
      const css = edgeCss(border?.[side]);
      if (!css) continue;
      const name = "border" + SIDE_CSS[side];
      s[name + "Style"] = css.style;
      s[name + "Width"] = css.width;
      s[name + "Color"] = css.color;
    }
  }

  // The classes of the printed page for the font flags of a rule (`1` bold, `2` italic, `4` underline, `8` strike).
  const PRINT_FLAG_CLASSES = [[1, "eo-print-b"], [2, "eo-print-i"], [4, "eo-print-u"], [8, "eo-print-s"]];

  // The look the conditional formats give a printed cell (PD-289), as `td[data-cf]` gives it on the grid (`styles.css`): the fill and
  // the text color of the rule replace the cell's, its font flags add to the cell's, and `edges` (the cell's own with the edges of the
  // rules laid over, `overlayRuleEdges`) replace the cell's. `fx` is the rule's answer (`sheet-rules.js` `lookAt`). The data bar and the
  // icon are `printFx` of `sheet-rules.js` (PD-300).
  function printRule(td, fx, edges) {
    const s = td.style;
    if (fx?.bg) s.backgroundColor = fx.bg;
    if (fx?.fg) s.color = fx.fg;
    for (const [bit, name] of PRINT_FLAG_CLASSES) if ((fx?.flags | 0) & bit) td.classList.add(name);
    printEdges(s, edges);
  }

  host.__EASYOFFICE_SHEET_LOOK__ = {
    printStyle,
    printRule,
    edgeCss,
    overlayRuleEdges,
    H_ALIGNS,
    V_ALIGNS,
    LINES,
    SIDES,
    DEFAULT_COLOR,
    LOOK_KEYS,
    LINE_HEIGHT_RATIO,
    WRAP_PAD_V,
    normalizeColor,
    parseEdge,
    edgeText,
    freezeBorder,
    borderKey,
    lookKey,
    hasLook,
    autoTextColor,
    textColorOf,
    markWrap,
    noteRowFit,
    TALL_FONT_PX,
    wrapSeen: () => wrapSeen,
    withSide,
    planBorders,
    resolveEdges,
    paintTd,
    syncRotSpan,
    normRot,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
