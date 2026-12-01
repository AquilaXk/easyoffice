// Clean-room SVG OHLC / HLC stock chart layout built from ECMA-376 Part 1 §21.2.2.199 (`stockChart`):
// vertical high-low range line (`hiLoLines`) with open-close candlestick box (4-series) or close tick (3-series).

(function (host) {
  "use strict";

  const RISE = "#eb5454";
  const FALL = "#47b262";
  const TARGET_TICKS = 5;

  function finiteAt(series, idx, catIdx) {
    const v = series?.[idx]?.values?.[catIdx];
    return typeof v === "number" && Number.isFinite(v) ? v : null;
  }

  // Extracts `{ open, high, low, close }` for category `i` (3 series: H-L-C with `open: null`; >=4 series: O-H-L-C).
  function candleAt(series, i) {
    if (!Array.isArray(series) || series.length < 3) return null;
    const hasOpen = series.length >= 4;
    const open = hasOpen ? finiteAt(series, 0, i) : null;
    const high = finiteAt(series, hasOpen ? 1 : 0, i);
    const low = finiteAt(series, hasOpen ? 2 : 1, i);
    const close = finiteAt(series, hasOpen ? 3 : 2, i);
    if (high === null || low === null || close === null || (hasOpen && open === null)) return null;
    return { open, high, low, close };
  }

  function render(kit, document, svg, dataset, box, colors, chart) {
    const cats = Array.isArray(dataset?.categories) ? dataset.categories : [];
    const series = Array.isArray(dataset?.series) ? dataset.series : [];
    const n = cats.length;
    if (series.length < 3 || n === 0 || !(box?.width > 0 && box?.height > 0)) {
      return { ok: false, legendItems: [] };
    }

    const { makeSvgEl, round2, buildNiceScale, formatTickValue, truncateLabel } = kit;
    const norm = kit.normRatio || ((v, m, s) => (Number.isFinite(v) && Number.isFinite(m) && Number.isFinite(s) && s > 0 ? Math.max(0, Math.min(1, (v - m) / s || 0)) : 0));
    const fmtApi = host.__EASYOFFICE_SHEET_CHART_FORMAT__;
    const showGrid = !fmtApi || fmtApi.showGridlines(chart);
    const candles = new Array(n);
    let minVal = Infinity;
    let maxVal = -Infinity;
    for (let i = 0; i < n; i += 1) {
      const c = candleAt(series, i);
      candles[i] = c;
      if (!c) continue;
      if (c.low < minVal) minVal = c.low;
      if (c.high < minVal) minVal = c.high;
      if (c.close < minVal) minVal = c.close;
      if (c.open !== null && c.open < minVal) minVal = c.open;
      if (c.high > maxVal) maxVal = c.high;
      if (c.low > maxVal) maxVal = c.low;
      if (c.close > maxVal) maxVal = c.close;
      if (c.open !== null && c.open > maxVal) maxVal = c.open;
    }
    if (!Number.isFinite(minVal) || !Number.isFinite(maxVal)) return { ok: false, legendItems: [] };

    const scale = fmtApi
      ? fmtApi.resolveScale(buildNiceScale, minVal, maxVal, false, TARGET_TICKS, chart)
      : buildNiceScale(minVal, maxVal, false, TARGET_TICKS);
    const span = scale.max - scale.min;
    const yOf = (v) => box.top + box.height - norm(v, scale.min, span) * box.height;

    for (let t = 0; t < scale.ticks.length; t += 1) {
      const ty = round2(yOf(scale.ticks[t]));
      if (showGrid) {
        svg.appendChild(makeSvgEl(document, "line", {
          class: "eo-chart-gridline",
          x1: box.left,
          y1: ty,
          x2: round2(box.left + box.width),
          y2: ty,
          stroke: colors.grid,
          "stroke-width": "1",
        }));
      }
      svg.appendChild(makeSvgEl(document, "text", {
        class: "eo-chart-tick",
        x: round2(box.left - 6),
        y: round2(ty + 3),
        fill: colors.muted,
        "font-size": "9.5",
        "font-family": "sans-serif",
        "text-anchor": "end",
      }, formatTickValue(scale.ticks[t], false)));
    }

    const baseY = round2(box.top + box.height);
    svg.appendChild(makeSvgEl(document, "line", {
      class: "eo-chart-axis",
      x1: box.left,
      y1: baseY,
      x2: round2(box.left + box.width),
      y2: baseY,
      stroke: colors.axis,
      "stroke-width": "1",
    }));

    const band = box.width / n;
    const bodyW = Math.max(1, band * 0.5);
    const halfBody = bodyW * 0.5;
    const labelEvery = Math.max(1, Math.ceil(n / Math.max(1, Math.floor(box.width / 44))));
    const labels = [];

    for (let i = 0; i < n; i += 1) {
      const cx = box.left + (i + 0.5) * band;
      if (i % labelEvery === 0) {
        svg.appendChild(makeSvgEl(document, "text", {
          class: "eo-chart-cat",
          x: round2(cx),
          y: round2(box.top + box.height + 14),
          fill: colors.muted,
          "font-size": "9.5",
          "font-family": "sans-serif",
          "text-anchor": "middle",
        }, truncateLabel(cats[i] || String(i + 1), 8)));
      }
      const c = candles[i];
      if (!c) continue;
      const color = c.close >= (c.open ?? c.close) ? RISE : FALL;
      const rx = round2(cx);
      const yHigh = yOf(c.high);
      const yLow = yOf(c.low);
      svg.appendChild(makeSvgEl(document, "line", {
        class: "eo-chart-whisker",
        x1: rx,
        y1: round2(yHigh),
        x2: rx,
        y2: round2(yLow),
        stroke: color,
        "stroke-width": "1.2",
        "data-index": i,
      }));
      if (c.open === null) {
        const yClose = round2(yOf(c.close));
        svg.appendChild(makeSvgEl(document, "line", {
          class: "eo-chart-close-tick",
          x1: rx,
          y1: yClose,
          x2: round2(cx + halfBody),
          y2: yClose,
          stroke: color,
          "stroke-width": "1.6",
          "data-index": i,
        }));
      } else {
        const topVal = Math.max(c.open, c.close);
        const botVal = Math.min(c.open, c.close);
        const yTop = yOf(topVal);
        const bodyH = Math.max(1, yOf(botVal) - yTop);
        svg.appendChild(makeSvgEl(document, "rect", {
          class: "eo-chart-candle",
          x: round2(cx - halfBody),
          y: round2(yTop),
          width: round2(bodyW),
          height: round2(bodyH),
          fill: color,
          stroke: color,
          "stroke-width": "1",
          "data-index": i,
        }));
      }
      labels.push({ x: cx, y: Math.max(box.top + 8, yHigh - 4), val: c.close, cat: cats[i], allPercent: false });
    }

    fmtApi?.renderDataLabels(document, svg, labels, chart, colors, kit);
    return { ok: true, legendItems: [{ color: RISE, label: "상승" }, { color: FALL, label: "하락" }] };
  }

  host.__EASYOFFICE_CHART_KINDS__ = Object.assign(host.__EASYOFFICE_CHART_KINDS__ || {}, {
    stock: { render, candleAt, RISE, FALL },
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
