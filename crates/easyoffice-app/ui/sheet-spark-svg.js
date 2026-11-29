// 참조 구현 (reference implementation): jQuery Sparkline 2.1.3 (https://github.com/gwatts/jquery.sparkline, New BSD License, Copyright (c) 2012,
// Splunk Inc., commit 657f42892ee384691e2540fae1f04058da4145d5), `src/chart-line.js` lines 163-347 (`line.render`: the plot area, the x position
// `round(i * width / range)`, the y position `round(height - height * (v - min) / range)`, a path that breaks at an empty value), `src/chart-bar.js`
// lines 59-145 and 193-254 (`bar.init` and `renderRegion`: the zero line as the base when the values reach both sides of it, the base at the
// smallest value when they are all above it, the height `floor(plotHeight * |v - base| / range) + 1`, bars above and below the base) and
// `src/chart-tristate.js` lines 67-96 (`tristate.renderRegion`: a bar up for a win, down for a loss, a two pixel line for a draw).
// Changes: the shapes are written as one SVG text instead of canvas calls; the bars share the width of the cell (slot and gap) instead of a
// fixed bar width; the bounds come from the group (`min`, `max`: a number, or null for the data's own); the colours are the group's eight
// (series, negative, axis, markers, first, last, high, low) and the points are small squares; an empty value is a gap, a zero or a joined
// span as the group says; the 승패 chart draws a draw as the same thin line. Input is trusted only as numbers and `rrggbb` words. See
// THIRD_PARTY_NOTICES.md (PD-406). Reuse judgement: (1) a maintained library under an allowed licence draws these three charts, and its
// geometry is what is adapted here; (2) the page's own chart renderer (`sheet-chart-svg.js`) draws whole charts with axes and legends, not a
// cell-sized one; (3) the three renderers above are ported by hand and not copied.
(function (host) {
  "use strict";

  // 삽입 > 스파크라인: the picture of one sparkline in its cell. `render(spec)` answers an SVG text, or "" when there is nothing to draw.
  const MARK = 3;
  const HEX = /^[0-9a-f]{6}$/;
  const px = (n) => Math.round(n * 100) / 100;
  const hex = (color, fallback) => {
    const text = String(color ?? "").replace(/^#/, "").toLowerCase();
    return "#" + (HEX.test(text) ? text : fallback);
  };

  // `spec`: `{ kind: "line"|"column"|"winloss", values: [number|null], width, height, weight (pt), empty: "gap"|"span"|"zero", markers, high, low,
  // first, last, negative, xAxis, rtl, min, max (a number or null), colors: { series, negative, axis, markers, first, last, high, low } }`.
  function render(spec) {
    const { kind, width, height } = spec;
    if (!(width > 0 && height > 0)) return "";
    let values = spec.rtl ? spec.values.slice().reverse() : spec.values.slice();
    if (spec.empty === "zero") values = values.map((v) => (v === null ? 0 : v));
    const present = values.filter((v) => v !== null);
    if (present.length === 0) return "";
    const color = (name, fallback) => hex(spec.colors?.[name], fallback);
    const lo = Number.isFinite(spec.min) ? spec.min : Math.min(...present);
    const hi = Number.isFinite(spec.max) ? spec.max : Math.max(...present);
    const ctx = { spec, values, present, lo: Math.min(lo, hi), hi: Math.max(lo, hi), width, height, color };
    const body = kind === "line" ? line(ctx) : kind === "column" ? columns(ctx) : kind === "winloss" ? winLoss(ctx) : "";
    return body ? `<svg xmlns="http://www.w3.org/2000/svg" width="${px(width)}" height="${px(height)}" viewBox="0 0 ${px(width)} ${px(height)}" preserveAspectRatio="none">${body}</svg>` : "";
  }

  // The index of the first value that is the largest (or smallest) of the present ones: the point the 높은 점 (낮은 점) marks.
  const firstAt = (values, target) => values.findIndex((v) => v === target);
  const square = (cx, cy, fill) => `<rect x="${px(cx - MARK / 2)}" y="${px(cy - MARK / 2)}" width="${MARK}" height="${MARK}" fill="${fill}"/>`;

  function line(ctx) {
    const { spec, values, present, lo, hi, width, height, color } = ctx;
    const pad = spec.markers || spec.high || spec.low || spec.first || spec.last || spec.negative ? Math.ceil(MARK / 2) + 1 : 1;
    const plotW = width - 2 * pad;
    const plotH = height - 2 * pad - 1;
    if (plotW <= 0 || plotH <= 0) return "";
    const rangeX = Math.max(values.length - 1, 1);
    const rangeY = hi - lo === 0 ? 1 : hi - lo;
    const xAt = (i) => pad + (values.length === 1 ? Math.round(plotW / 2) : Math.round(i * (plotW / rangeX)));
    // A flat series sits in the middle of the cell.
    const yAt = (v) => pad + (hi === lo ? Math.round(plotH / 2) : Math.round(plotH - plotH * ((Math.min(Math.max(v, lo), hi) - lo) / rangeY)));
    let out = "";
    if (spec.xAxis && lo <= 0 && hi >= 0) {
      const y = yAt(0) + 0.5;
      out += `<line x1="0" y1="${y}" x2="${width}" y2="${y}" stroke="${color("axis", "000000")}" stroke-width="1" vector-effect="non-scaling-stroke"/>`;
    }
    const paths = [[]];
    values.forEach((v, i) => {
      if (v !== null) paths[paths.length - 1].push([xAt(i), yAt(v)]);
      else if (spec.empty === "gap" && paths[paths.length - 1].length > 0) paths.push([]);
    });
    const stroke = px(Math.max(0.5, ((spec.weight ?? 0.75) * 96) / 72));
    for (const path of paths) {
      if (path.length > 1) {
        out += `<polyline points="${path.map(([x, y]) => x + "," + y).join(" ")}" fill="none" stroke="${color("series", "376092")}" stroke-width="${stroke}" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke"/>`;
      }
    }
    const point = (i, fill) => (values[i] === null ? "" : square(xAt(i), yAt(values[i]), fill));
    if (spec.markers) values.forEach((v, i) => (out += point(i, color("markers", "d00000"))));
    if (spec.negative) values.forEach((v, i) => (v !== null && v < 0 ? (out += point(i, color("negative", "d00000"))) : ""));
    const last = values.length - 1;
    if (spec.first) out += point(values.findIndex((v) => v !== null), color("first", "d00000"));
    if (spec.last) out += point(last - [...values].reverse().findIndex((v) => v !== null), color("last", "d00000"));
    if (spec.low) out += point(firstAt(values, Math.min(...present)), color("low", "d00000"));
    if (spec.high) out += point(firstAt(values, Math.max(...present)), color("high", "d00000"));
    return out;
  }

  // The fill of the bar `i` of `values` (a column or a win/loss chart): the series colour, the negative one for a negative value when 음수 점
  // is on, and the first, last, lowest and highest one over them.
  function barColor(ctx, i) {
    const { spec, values, present, color } = ctx;
    const v = values[i];
    let fill = color("series", "376092");
    if (spec.negative && v < 0) fill = color("negative", "d00000");
    if (spec.first && i === values.findIndex((x) => x !== null)) fill = color("first", "d00000");
    if (spec.last && i === values.length - 1 - [...values].reverse().findIndex((x) => x !== null)) fill = color("last", "d00000");
    if (spec.low && i === firstAt(values, Math.min(...present))) fill = color("low", "d00000");
    if (spec.high && i === firstAt(values, Math.max(...present))) fill = color("high", "d00000");
    return fill;
  }

  // The x and width of the bar `i`: the cell's width shared by the bars, a pixel apart when the slot allows.
  function slotOf(count, width, i) {
    const slot = (width - 2) / count;
    const gap = slot >= 4 ? Math.max(1, Math.round(slot * 0.2)) : 0;
    return [1 + i * slot + gap / 2, Math.max(1, slot - gap)];
  }

  function columns(ctx) {
    const { spec, values, lo, hi, width, height, color } = ctx;
    const range = hi - lo;
    // The base: zero when the values reach both sides of it, else the end of the range nearest to zero (chart-bar.js `xaxisOffset`).
    const base = lo <= 0 && hi >= 0 ? 0 : lo > 0 ? lo : hi;
    const plotH = lo < 0 ? height - 2 : height - 1;
    let top = height;
    let heightEf = plotH;
    if (lo < base) {
      top = ((hi - base) / (range || 1)) * height;
      if (top !== Math.ceil(top)) heightEf -= 2;
      top = Math.ceil(top);
    }
    let out = "";
    if (spec.xAxis) out += `<line x1="0" y1="${top - 0.5}" x2="${width}" y2="${top - 0.5}" stroke="${color("axis", "000000")}" stroke-width="1" vector-effect="non-scaling-stroke"/>`;
    values.forEach((raw, i) => {
      if (raw === null) return;
      const v = Math.min(Math.max(raw, lo), hi);
      const h = range > 0 ? Math.floor(heightEf * (Math.abs(v - base) / range)) + 1 : 1;
      const y = v < base ? top : top - h;
      const [x, w] = slotOf(values.length, width, i);
      out += `<rect x="${px(x)}" y="${y}" width="${px(w)}" height="${h}" fill="${barColor(ctx, i)}" shape-rendering="crispEdges"/>`;
    });
    return out;
  }

  function winLoss(ctx) {
    const { spec, values, width, height, color } = ctx;
    const half = Math.round(height / 2);
    let out = "";
    if (spec.xAxis) out += `<line x1="0" y1="${half}" x2="${width}" y2="${half}" stroke="${color("axis", "000000")}" stroke-width="1" vector-effect="non-scaling-stroke"/>`;
    values.forEach((v, i) => {
      if (v === null) return;
      const [x, w] = slotOf(values.length, width, i);
      const [y, h] = v < 0 ? [half, half - 1] : v > 0 ? [0, half - 1] : [half - 1, 2];
      out += `<rect x="${px(x)}" y="${y}" width="${px(w)}" height="${Math.max(1, h)}" fill="${barColor(ctx, i)}" shape-rendering="crispEdges"/>`;
    });
    return out;
  }

  host.__EASYOFFICE_SHEET_SPARK_SVG__ = Object.freeze({ render });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
