// Clean-room cell sparkline SVG geometry renderer (`[MS-XLSX]` §2.4.8 `x14:sparklineGroups`, `PD-406` / `PD-415`):
// affine viewport projection for line (`gap`/`span`/`zero`), signed-baseline column bars, and win/loss indicators
// using a single O(N) pass for series bounds and highlighted point indices.
(function (host) {
  "use strict";

  const MARK = 3;
  const HEX = /^[0-9a-f]{6}$/;
  const px = (n) => Math.round(n * 100) / 100;
  const hex = (color, fallback) => {
    const text = String(color ?? "").replace(/^#/, "").toLowerCase();
    return "#" + (HEX.test(text) ? text : fallback);
  };

  function render(spec) {
    const { kind, width, height } = spec;
    if (!(width > 0 && height > 0) || !Array.isArray(spec.values)) return "";
    const n = spec.values.length;
    if (n === 0) return "";
    const fillZero = spec.empty === "zero";
    const values = new Array(n);
    let presentCount = 0;
    let dataMin = Infinity;
    let dataMax = -Infinity;
    let firstIdx = -1;
    let lastIdx = -1;
    let minIdx = -1;
    let maxIdx = -1;

    for (let i = 0; i < n; i += 1) {
      const src = spec.values[spec.rtl ? n - 1 - i : i];
      const v = src === null && fillZero ? 0 : src;
      if (v === null || v === undefined || typeof v !== "number" || !Number.isFinite(v)) {
        values[i] = null;
        continue;
      }
      values[i] = v;
      presentCount += 1;
      if (firstIdx === -1) firstIdx = i;
      lastIdx = i;
      if (v < dataMin) { dataMin = v; minIdx = i; }
      if (v > dataMax) { dataMax = v; maxIdx = i; }
    }
    if (presentCount === 0) return "";

    const rawLo = Number.isFinite(spec.min) ? spec.min : dataMin;
    const rawHi = Number.isFinite(spec.max) ? spec.max : dataMax;
    const color = (name, fallback) => hex(spec.colors?.[name], fallback);
    const ctx = {
      spec,
      values,
      firstIdx,
      lastIdx,
      minIdx,
      maxIdx,
      lo: Math.min(rawLo, rawHi),
      hi: Math.max(rawLo, rawHi),
      width,
      height,
      color,
    };
    const body = kind === "line" ? line(ctx) : kind === "column" ? columns(ctx) : kind === "winloss" ? winLoss(ctx) : "";
    return body ? `<svg xmlns="http://www.w3.org/2000/svg" width="${px(width)}" height="${px(height)}" viewBox="0 0 ${px(width)} ${px(height)}" preserveAspectRatio="none">${body}</svg>` : "";
  }

  const square = (cx, cy, fill) => `<rect x="${px(cx - MARK / 2)}" y="${px(cy - MARK / 2)}" width="${MARK}" height="${MARK}" fill="${fill}"/>`;

  function line(ctx) {
    const { spec, values, firstIdx, lastIdx, minIdx, maxIdx, lo, hi, width, height, color } = ctx;
    const pad = spec.markers || spec.high || spec.low || spec.first || spec.last || spec.negative ? Math.ceil(MARK / 2) + 1 : 1;
    const plotW = width - 2 * pad;
    const plotH = height - 2 * pad - 1;
    if (plotW <= 0 || plotH <= 0) return "";
    const n = values.length;
    const rangeX = Math.max(n - 1, 1);
    const rangeY = hi - lo === 0 ? 1 : hi - lo;
    const xAt = (i) => pad + (n === 1 ? Math.round(plotW / 2) : Math.round(i * (plotW / rangeX)));
    const yAt = (v) => pad + (hi === lo ? Math.round(plotH / 2) : Math.round(plotH - plotH * ((Math.min(Math.max(v, lo), hi) - lo) / rangeY)));

    const out = [];
    if (spec.xAxis && lo <= 0 && hi >= 0) {
      const y = yAt(0) + 0.5;
      out.push(`<line x1="0" y1="${y}" x2="${width}" y2="${y}" stroke="${color("axis", "000000")}" stroke-width="1" vector-effect="non-scaling-stroke"/>`);
    }

    let pts = [];
    const flushPath = (seriesColor, stroke) => {
      if (pts.length > 1) {
        out.push(`<polyline points="${pts.join(" ")}" fill="none" stroke="${seriesColor}" stroke-width="${stroke}" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke"/>`);
      }
      pts = [];
    };
    const stroke = px(Math.max(0.5, ((spec.weight ?? 0.75) * 96) / 72));
    const seriesColor = color("series", "376092");
    for (let i = 0; i < n; i += 1) {
      const v = values[i];
      if (v !== null) pts.push(xAt(i) + "," + yAt(v));
      else if (spec.empty === "gap" && pts.length > 0) flushPath(seriesColor, stroke);
    }
    flushPath(seriesColor, stroke);

    const point = (i, fill) => (i < 0 || values[i] === null ? "" : square(xAt(i), yAt(values[i]), fill));
    if (spec.markers) {
      const markerColor = color("markers", "d00000");
      for (let i = 0; i < n; i += 1) if (values[i] !== null) out.push(square(xAt(i), yAt(values[i]), markerColor));
    }
    if (spec.negative) {
      const negColor = color("negative", "d00000");
      for (let i = 0; i < n; i += 1) if (values[i] !== null && values[i] < 0) out.push(square(xAt(i), yAt(values[i]), negColor));
    }
    if (spec.first) out.push(point(firstIdx, color("first", "d00000")));
    if (spec.last) out.push(point(lastIdx, color("last", "d00000")));
    if (spec.low) out.push(point(minIdx, color("low", "d00000")));
    if (spec.high) out.push(point(maxIdx, color("high", "d00000")));
    return out.join("");
  }

  function barColor(ctx, i) {
    const { spec, values, firstIdx, lastIdx, minIdx, maxIdx, color } = ctx;
    let fill = color("series", "376092");
    if (spec.negative && values[i] < 0) fill = color("negative", "d00000");
    if (spec.first && i === firstIdx) fill = color("first", "d00000");
    if (spec.last && i === lastIdx) fill = color("last", "d00000");
    if (spec.low && i === minIdx) fill = color("low", "d00000");
    if (spec.high && i === maxIdx) fill = color("high", "d00000");
    return fill;
  }

  function slotOf(count, width, i) {
    const slot = (width - 2) / count;
    const gap = slot >= 4 ? Math.max(1, Math.round(slot * 0.2)) : 0;
    return [1 + i * slot + gap / 2, Math.max(1, slot - gap)];
  }

  function columns(ctx) {
    const { spec, values, lo, hi, width, height, color } = ctx;
    const range = hi - lo;
    const base = lo <= 0 && hi >= 0 ? 0 : lo > 0 ? lo : hi;
    const plotH = lo < 0 ? height - 2 : height - 1;
    let top = height;
    let heightEf = plotH;
    if (lo < base) {
      top = ((hi - base) / (range || 1)) * height;
      if (top !== Math.ceil(top)) heightEf -= 2;
      top = Math.ceil(top);
    }
    const out = [];
    if (spec.xAxis) out.push(`<line x1="0" y1="${top - 0.5}" x2="${width}" y2="${top - 0.5}" stroke="${color("axis", "000000")}" stroke-width="1" vector-effect="non-scaling-stroke"/>`);
    const n = values.length;
    for (let i = 0; i < n; i += 1) {
      const raw = values[i];
      if (raw === null) continue;
      const v = Math.min(Math.max(raw, lo), hi);
      const h = range > 0 ? Math.floor(heightEf * (Math.abs(v - base) / range)) + 1 : 1;
      const y = v < base ? top : top - h;
      const [x, w] = slotOf(n, width, i);
      out.push(`<rect x="${px(x)}" y="${y}" width="${px(w)}" height="${h}" fill="${barColor(ctx, i)}" shape-rendering="crispEdges"/>`);
    }
    return out.join("");
  }

  function winLoss(ctx) {
    const { spec, values, width, height, color } = ctx;
    const half = Math.round(height / 2);
    const out = [];
    if (spec.xAxis) out.push(`<line x1="0" y1="${half}" x2="${width}" y2="${half}" stroke="${color("axis", "000000")}" stroke-width="1" vector-effect="non-scaling-stroke"/>`);
    const n = values.length;
    for (let i = 0; i < n; i += 1) {
      const v = values[i];
      if (v === null) continue;
      const [x, w] = slotOf(n, width, i);
      const [y, h] = v < 0 ? [half, half - 1] : v > 0 ? [0, half - 1] : [half - 1, 2];
      out.push(`<rect x="${px(x)}" y="${y}" width="${px(w)}" height="${Math.max(1, h)}" fill="${barColor(ctx, i)}" shape-rendering="crispEdges"/>`);
    }
    return out.join("");
  }

  host.__EASYOFFICE_SHEET_SPARK_SVG__ = Object.freeze({ render });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
