// 참조 구현 (reference implementation): rhwp `src/ole_chart/svg_renderer.rs` lines 39-296 (MIT, Copyright (c) 2025-2026
// Edward Kim; see `THIRD_PARTY_NOTICES.md`) for plot frame, category/legend geometry and axis tick formatting, combined
// with Paul Heckbert's Nice Numbers scale algorithm (Graphics Gems, 1990). Rewritten with `document.createElementNS` SVG
// DOM nodes for 5 spreadsheet chart types (`column`, `bar`, `line`, `pie`, `scatter`), negative baselines, single-pass
// cross-sheet series extraction and theme/print palettes.

(function (host) {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";
  const {
    CHART_PALETTE,
    CHART_TYPE_LABELS,
    isRoundKind,
    MAX_CHART_SERIES,
    round2,
    parseCellNumber,
    parseSheetRangeRef,
    formatAbsRange,
    deriveChartSeries,
    extractChartDataset,
    buildNiceScale,
    formatTickValue,
    truncateLabel,
    seriesColor,
    seriesExtent,
    normRatio,
  } = host.__EASYOFFICE_SHEET_CHART_DATA__;

  function makeSvgEl(document, tag, attrs, text) {
    const el = typeof document.createElementNS === "function"
      ? document.createElementNS(SVG_NS, tag)
      : document.createElement(tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (v !== undefined && v !== null) el.setAttribute(k, String(v));
      }
    }
    if (text !== undefined) el.textContent = String(text);
    return el;
  }

  function themePalette(forPrint) {
    if (forPrint) {
      return {
        bg: "#ffffff",
        border: "#b4b4b4",
        text: "#111827",
        muted: "#333333",
        grid: "#d8d8d8",
        axis: "#666666",
      };
    }
    return {
      bg: "var(--ui-surface)",
      border: "var(--ui-border-light)",
      text: "var(--ui-text)",
      muted: "var(--ui-text-secondary)",
      grid: "var(--ui-border-light)",
      axis: "var(--ui-border-strong)",
    };
  }

  function renderLegendGroup(document, svg, items, pos, bounds, colors) {
    if (!items.length || pos === "none") return;
    const g = makeSvgEl(document, "g", { class: "eo-chart-legend", "data-legend-pos": pos });
    if (pos === "right" || pos === "left") {
      const startX = round2(bounds.legendX);
      let y = round2(bounds.plotTop + 10);
      const maxY = bounds.plotTop + bounds.plotH - 6;
      for (let i = 0; i < items.length && y <= maxY; i += 1) {
        g.appendChild(makeSvgEl(document, "rect", { x: startX, y: round2(y - 7), width: 9, height: 9, rx: 1.5, fill: items[i].color }));
        g.appendChild(makeSvgEl(document, "text", { x: round2(startX + 13), y: round2(y + 1), fill: colors.text, "font-size": "10", "font-family": "sans-serif" }, truncateLabel(items[i].label, 10)));
        y += 16;
      }
    } else {
      const y = round2(bounds.legendY);
      let x = round2(bounds.plotLeft);
      const maxX = bounds.width - 10;
      for (let i = 0; i < items.length; i += 1) {
        const text = truncateLabel(items[i].label, 12);
        const itemW = Math.max(44, Array.from(text).length * 7 + 20);
        if (x + itemW > maxX && i > 0) break;
        g.appendChild(makeSvgEl(document, "rect", { x, y: round2(y - 7), width: 9, height: 9, rx: 1.5, fill: items[i].color }));
        g.appendChild(makeSvgEl(document, "text", { x: round2(x + 13), y: round2(y + 1), fill: colors.text, "font-size": "10", "font-family": "sans-serif" }, text));
        x = round2(x + itemW);
      }
    }
    svg.appendChild(g);
  }

  const fmtApi = () => host.__EASYOFFICE_SHEET_CHART_FORMAT__;
  const scaleOf = (lo, hi, z, n, ch) => (fmtApi() ? fmtApi().resolveScale(buildNiceScale, lo, hi, z, n, ch) : buildNiceScale(lo, hi, z, n));
  const showGrid = (ch) => !fmtApi() || fmtApi().showGridlines(ch);

  function renderColumnPlot(document, svg, dataset, box, colors, chart) {
    const ext = seriesExtent(dataset.series);
    if (!ext) return false;
    const scale = scaleOf(ext.min, ext.max, true, 5, chart);
    const span = scale.max - scale.min;
    const yOf = (v) => box.top + box.height - normRatio(v, scale.min, span) * box.height;
    const zeroY = yOf(0);
    const labels = [];

    for (const tick of scale.ticks) {
      const ty = round2(yOf(tick));
      if (showGrid(chart)) svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-gridline", x1: box.left, y1: ty, x2: round2(box.left + box.width), y2: ty, stroke: colors.grid, "stroke-width": "1" }));
      svg.appendChild(
        makeSvgEl(
          document,
          "text",
          { class: "eo-chart-tick", x: round2(box.left - 6), y: round2(ty + 3), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "end" },
          formatTickValue(tick, dataset.allPercent)
        )
      );
    }

    const catCount = Math.max(1, dataset.categories.length);
    const sCount = Math.max(1, dataset.series.length);
    const groupW = box.width / catCount;
    const innerW = groupW * 0.72;
    const barW = Math.max(2, innerW / sCount);
    const padX = (groupW - barW * sCount) / 2;

    for (let c = 0; c < catCount; c += 1) {
      for (let s = 0; s < sCount; s += 1) {
        const val = dataset.series[s].values[c];
        if (typeof val !== "number" || !Number.isFinite(val)) continue;
        const vy = yOf(val);
        const topY = Math.min(vy, zeroY);
        const barH = Math.max(val === 0 ? 1 : 0.5, Math.abs(zeroY - vy));
        const bx = box.left + c * groupW + padX + s * barW;
        const wBar = Math.max(1.5, barW - (sCount > 1 ? 1 : 0));
        svg.appendChild(makeSvgEl(document, "rect", { class: "eo-chart-bar", x: round2(bx), y: round2(topY), width: round2(wBar), height: round2(barH), fill: seriesColor(s), "data-series": s, "data-index": c, "data-value": val }));
        const lblY = vy <= zeroY ? Math.max(box.top + 8, topY - 3) : Math.min(box.top + box.height + 9, topY + barH + 9);
        labels.push({ x: bx + wBar / 2, y: lblY, val, cat: dataset.categories[c], allPercent: dataset.allPercent });
      }
      const stride = Math.max(1, Math.ceil(catCount / Math.max(2, Math.floor(box.width / 44))));
      if (c % stride === 0) {
        svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-cat", x: round2(box.left + (c + 0.5) * groupW), y: round2(box.top + box.height + 14), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "middle" }, truncateLabel(dataset.categories[c] ?? String(c + 1), 9)));
      }
    }
    svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis", x1: box.left, y1: round2(zeroY), x2: round2(box.left + box.width), y2: round2(zeroY), stroke: colors.axis, "stroke-width": "1" }));
    fmtApi()?.renderDataLabels(document, svg, labels, chart, colors, CHART_KIT);
    return true;
  }

  function renderBarPlot(document, svg, dataset, box, colors, chart) {
    const ext = seriesExtent(dataset.series);
    if (!ext) return false;
    const scale = scaleOf(ext.min, ext.max, true, 5, chart);
    const span = scale.max - scale.min;
    const xOf = (v) => box.left + normRatio(v, scale.min, span) * box.width;
    const zeroX = xOf(0);
    const labels = [];

    for (const tick of scale.ticks) {
      const tx = round2(xOf(tick));
      if (showGrid(chart)) svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-gridline", x1: tx, y1: box.top, x2: tx, y2: round2(box.top + box.height), stroke: colors.grid, "stroke-width": "1" }));
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-tick", x: tx, y: round2(box.top + box.height + 14), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "middle" }, formatTickValue(tick, dataset.allPercent)));
    }

    const catCount = Math.max(1, dataset.categories.length);
    const sCount = Math.max(1, dataset.series.length);
    const groupH = box.height / catCount;
    const innerH = groupH * 0.72;
    const barH = Math.max(2, innerH / sCount);
    const padY = (groupH - barH * sCount) / 2;

    for (let c = 0; c < catCount; c += 1) {
      for (let s = 0; s < sCount; s += 1) {
        const val = dataset.series[s].values[c];
        if (typeof val !== "number" || !Number.isFinite(val)) continue;
        const vx = xOf(val);
        const leftX = Math.min(vx, zeroX);
        const barW = Math.max(val === 0 ? 1 : 0.5, Math.abs(vx - zeroX));
        const by = box.top + c * groupH + padY + s * barH;
        const hBar = Math.max(1.5, barH - (sCount > 1 ? 1 : 0));
        svg.appendChild(makeSvgEl(document, "rect", { class: "eo-chart-bar", x: round2(leftX), y: round2(by), width: round2(barW), height: round2(hBar), fill: seriesColor(s), "data-series": s, "data-index": c, "data-value": val }));
        const pos = vx >= zeroX;
        labels.push({ x: pos ? Math.min(box.left + box.width - 2, leftX + barW + 4) : Math.max(box.left + 2, leftX - 4), y: by + hBar / 2 + 3, anchor: pos ? "start" : "end", val, cat: dataset.categories[c], allPercent: dataset.allPercent });
      }
      const stride = Math.max(1, Math.ceil(catCount / Math.max(2, Math.floor(box.height / 16))));
      if (c % stride === 0) {
        svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-cat", x: round2(box.left - 6), y: round2(box.top + (c + 0.5) * groupH + 3), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "end" }, truncateLabel(dataset.categories[c] ?? String(c + 1), 8)));
      }
    }
    svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis", x1: round2(zeroX), y1: box.top, x2: round2(zeroX), y2: round2(box.top + box.height), stroke: colors.axis, "stroke-width": "1" }));
    fmtApi()?.renderDataLabels(document, svg, labels, chart, colors, CHART_KIT);
    return true;
  }

  function renderLinePlot(document, svg, dataset, box, colors, chart) {
    const ext = seriesExtent(dataset.series);
    if (!ext) return false;
    const scale = scaleOf(ext.min, ext.max, true, 5, chart);
    const span = scale.max - scale.min;
    const yOf = (v) => box.top + box.height - normRatio(v, scale.min, span) * box.height;
    const zeroY = round2(yOf(0));
    const labels = [];

    for (const tick of scale.ticks) {
      const ty = round2(yOf(tick));
      if (showGrid(chart)) svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-gridline", x1: box.left, y1: ty, x2: round2(box.left + box.width), y2: ty, stroke: colors.grid, "stroke-width": "1" }));
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-tick", x: round2(box.left - 6), y: round2(ty + 3), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "end" }, formatTickValue(tick, dataset.allPercent)));
    }

    const catCount = Math.max(1, dataset.categories.length);
    const xAt = (c) => (catCount === 1 ? box.left + box.width / 2 : box.left + (c / (catCount - 1)) * box.width);
    svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis", x1: box.left, y1: zeroY, x2: round2(box.left + box.width), y2: zeroY, stroke: colors.axis, "stroke-width": "1" }));

    for (let s = 0; s < dataset.series.length; s += 1) {
      const color = seriesColor(s);
      const segments = [];
      let penDown = false;
      const markers = [];
      for (let c = 0; c < catCount; c += 1) {
        const val = dataset.series[s].values[c];
        if (typeof val !== "number" || !Number.isFinite(val)) {
          penDown = false;
          continue;
        }
        const px = round2(xAt(c));
        const py = round2(yOf(val));
        segments.push((penDown ? "L " : "M ") + px + " " + py);
        penDown = true;
        markers.push({ px, py, c, val });
        labels.push({ x: px, y: Math.max(box.top + 8, py - 6), val, cat: dataset.categories[c], allPercent: dataset.allPercent });
      }
      if (segments.length > 0) svg.appendChild(makeSvgEl(document, "path", { class: "eo-chart-line", d: segments.join(" "), fill: "none", stroke: color, "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "data-series": s }));
      for (const m of markers) svg.appendChild(makeSvgEl(document, "circle", { class: "eo-chart-marker", cx: m.px, cy: m.py, r: "3.2", fill: color, "data-series": s, "data-index": m.c, "data-value": m.val }));
    }

    const stride = Math.max(1, Math.ceil(catCount / Math.max(2, Math.floor(box.width / 44))));
    for (let c = 0; c < catCount; c += stride) {
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-cat", x: round2(xAt(c)), y: round2(box.top + box.height + 14), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "middle" }, truncateLabel(dataset.categories[c] ?? String(c + 1), 9)));
    }
    fmtApi()?.renderDataLabels(document, svg, labels, chart, colors, CHART_KIT);
    return true;
  }

  function renderPiePlot(document, svg, dataset, box, colors, chart) {
    const first = dataset.series[0];
    if (!first) return { ok: false, legendItems: [] };
    const slices = [];
    let maxVal = 0;
    for (let i = 0; i < first.values.length; i += 1) {
      const v = first.values[i];
      if (typeof v === "number" && Number.isFinite(v) && v > 0) {
        slices.push({ index: i, label: dataset.categories[i] || String(i + 1), value: v, color: seriesColor(i) });
        if (v > maxVal) maxVal = v;
      }
    }
    let scaledTotal = 0;
    for (let i = 0; i < slices.length; i += 1) scaledTotal += slices[i].value / maxVal;
    if (slices.length === 0 || !(maxVal > 0) || !(scaledTotal > 0) || !Number.isFinite(scaledTotal)) {
      return { ok: false, legendItems: [] };
    }

    const cx = round2(box.left + box.width / 2);
    const cy = round2(box.top + box.height / 2);
    const radius = round2(Math.max(16, Math.min(box.width, box.height) * 0.43));
    const shareOf = (v) => (v / maxVal) / scaledTotal;
    const legendItems = slices.map((sl) => ({ color: sl.color, label: sl.label + " (" + Math.round(shareOf(sl.value) * 1000) / 10 + "%)" }));
    const labels = [];

    if (slices.length === 1) {
      svg.appendChild(makeSvgEl(document, "circle", { class: "eo-chart-slice", cx, cy, r: radius, fill: slices[0].color, stroke: colors.bg, "stroke-width": "1", "data-index": slices[0].index, "data-value": slices[0].value }));
      labels.push({ x: cx, y: cy + 3, val: slices[0].value, cat: slices[0].label, pct: 1, allPercent: dataset.allPercent });
      fmtApi()?.renderDataLabels(document, svg, labels, chart, colors, CHART_KIT);
      return { ok: true, legendItems };
    }

    let angle = -Math.PI / 2;
    for (const sl of slices) {
      const frac = shareOf(sl.value);
      const sweep = frac * Math.PI * 2;
      const nextAngle = angle + sweep;
      const mid = angle + sweep / 2;
      const x1 = round2(cx + radius * Math.cos(angle));
      const y1 = round2(cy + radius * Math.sin(angle));
      const x2 = round2(cx + radius * Math.cos(nextAngle));
      const y2 = round2(cy + radius * Math.sin(nextAngle));
      const largeArc = sweep > Math.PI ? 1 : 0;
      const d = `M ${cx} ${cy} L ${x1} ${y1} A ${radius} ${radius} 0 ${largeArc} 1 ${x2} ${y2} Z`;
      svg.appendChild(makeSvgEl(document, "path", { class: "eo-chart-slice", d, fill: sl.color, stroke: colors.bg, "stroke-width": "1.2", "data-index": sl.index, "data-value": sl.value }));
      labels.push({ x: cx + radius * 0.65 * Math.cos(mid), y: cy + radius * 0.65 * Math.sin(mid) + 3, val: sl.value, cat: sl.label, pct: frac, allPercent: dataset.allPercent });
      angle = nextAngle;
    }
    fmtApi()?.renderDataLabels(document, svg, labels, chart, colors, CHART_KIT);
    return { ok: true, legendItems };
  }

  function renderScatterPlot(document, svg, dataset, box, colors, chart) {
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    let totalPts = 0;
    const seriesPoints = dataset.series.map((s) => {
      const pts = [];
      for (let i = 0; i < s.values.length; i += 1) {
        const y = s.values[i];
        const x = dataset.xValues[i] ?? i + 1;
        if (typeof x === "number" && Number.isFinite(x) && typeof y === "number" && Number.isFinite(y)) {
          if (x < minX) minX = x;
          if (x > maxX) maxX = x;
          if (y < minY) minY = y;
          if (y > maxY) maxY = y;
          pts.push({ x, y, index: i });
          totalPts += 1;
        }
      }
      return pts;
    });
    if (totalPts === 0) return false;

    const xScale = buildNiceScale(minX, maxX, minX >= 0 && minX <= maxX * 0.25, 5);
    const yScale = scaleOf(minY, maxY, minY >= 0 && minY <= maxY * 0.25, 5, chart);
    const xSpan = xScale.max - xScale.min;
    const ySpan = yScale.max - yScale.min;
    const xOf = (v) => box.left + normRatio(v, xScale.min, xSpan) * box.width;
    const yOf = (v) => box.top + box.height - normRatio(v, yScale.min, ySpan) * box.height;
    const labels = [];

    for (const txVal of xScale.ticks) {
      const tx = round2(xOf(txVal));
      if (showGrid(chart)) svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-gridline", x1: tx, y1: box.top, x2: tx, y2: round2(box.top + box.height), stroke: colors.grid, "stroke-width": "1" }));
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-tick", x: tx, y: round2(box.top + box.height + 14), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "middle" }, formatTickValue(txVal, false)));
    }
    for (const tyVal of yScale.ticks) {
      const ty = round2(yOf(tyVal));
      if (showGrid(chart)) svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-gridline", x1: box.left, y1: ty, x2: round2(box.left + box.width), y2: ty, stroke: colors.grid, "stroke-width": "1" }));
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-tick", x: round2(box.left - 6), y: round2(ty + 3), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "end" }, formatTickValue(tyVal, dataset.allPercent)));
    }
    svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis", x1: box.left, y1: round2(box.top + box.height), x2: round2(box.left + box.width), y2: round2(box.top + box.height), stroke: colors.axis, "stroke-width": "1" }));
    svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis", x1: box.left, y1: box.top, x2: box.left, y2: round2(box.top + box.height), stroke: colors.axis, "stroke-width": "1" }));

    for (let s = 0; s < seriesPoints.length; s += 1) {
      const color = seriesColor(s);
      const pts = seriesPoints[s];
      if (pts.length > 1) {
        const sorted = [...pts].sort((a, b) => a.x - b.x);
        const d = sorted.map((p, idx) => (idx === 0 ? "M " : "L ") + round2(xOf(p.x)) + " " + round2(yOf(p.y))).join(" ");
        svg.appendChild(makeSvgEl(document, "path", { class: "eo-chart-scatter-line", d, fill: "none", stroke: color, "stroke-width": "1.2", "stroke-opacity": "0.55", "data-series": s }));
      }
      for (const p of pts) {
        const px = round2(xOf(p.x));
        const py = round2(yOf(p.y));
        svg.appendChild(makeSvgEl(document, "circle", { class: "eo-chart-point", cx: px, cy: py, r: "3.6", fill: color, "data-series": s, "data-index": p.index, "data-x": p.x, "data-y": p.y }));
        labels.push({ x: px, y: Math.max(box.top + 8, py - 6), val: p.y, cat: dataset.categories[p.index], allPercent: dataset.allPercent });
      }
    }
    fmtApi()?.renderDataLabels(document, svg, labels, chart, colors, CHART_KIT);
    return true;
  }

  // What the renderers of the other kinds take from this file.
  const CHART_KIT = Object.freeze({ makeSvgEl, seriesColor, round2, buildNiceScale, formatTickValue, truncateLabel, seriesExtent, normRatio });

  function renderChartSvg(opts) {
    const { document, chart, sheetName, sheetDataStore, forPrint = false } = opts;
    const width = Math.max(120, Math.round(Number(opts.width || chart?.anchor?.width) || 420));
    const height = Math.max(90, Math.round(Number(opts.height || chart?.anchor?.height) || 260));
    const colors = themePalette(forPrint);
    const svg = makeSvgEl(document, "svg", {
      class: "eo-chart-svg",
      viewBox: `0 0 ${width} ${height}`,
      width,
      height,
      "aria-hidden": "true",
      focusable: "false",
    });

    svg.appendChild(makeSvgEl(document, "rect", { class: "eo-chart-bg", x: 0, y: 0, width, height, fill: colors.bg }));
    if (forPrint) {
      svg.appendChild(makeSvgEl(document, "rect", { x: 0.5, y: 0.5, width: width - 1, height: height - 1, fill: "none", stroke: colors.border, "stroke-width": "1" }));
    }

    const titleText = String(chart?.title ?? "").trim();
    let plotTop = 14;
    if (titleText) {
      svg.appendChild(
        makeSvgEl(
          document,
          "text",
          { class: "eo-chart-title", x: round2(width / 2), y: 20, fill: colors.text, "font-size": "12.5", "font-weight": "600", "font-family": "sans-serif", "text-anchor": "middle" },
          truncateLabel(titleText, 36)
        )
      );
      plotTop = 32;
    }

    const legendPos = chart?.legend || "right";
    const isPie = isRoundKind(chart?.chartType);
    const isBar = chart?.chartType === "bar";
    const sideLegendW = Math.min(104, Math.max(76, Math.round(width * 0.24)));
    const leftReserve = legendPos === "left" ? sideLegendW : 0;
    const rightReserve = legendPos === "right" ? sideLegendW : 14;
    const topLegendH = legendPos === "top" ? 20 : 0;
    const bottomLegendH = legendPos === "bottom" ? 20 : 0;
    const plotLeft = leftReserve + (isPie ? 14 : (isBar ? 58 : 48) + (chart?.yAxisTitle ? 14 : 0));
    const bottomAxisH = isPie ? 10 : 22 + (chart?.xAxisTitle ? 12 : 0);
    const actualTop = plotTop + topLegendH;
    const plotW = Math.max(40, width - plotLeft - rightReserve);
    const plotH = Math.max(36, height - actualTop - bottomAxisH - bottomLegendH);

    const dataset = extractChartDataset(chart, sheetName, sheetDataStore);
    const box = { left: plotLeft, top: actualTop, width: plotW, height: plotH };
    let rendered = false;
    let legendItems = dataset.series.map((s, idx) => ({ color: seriesColor(idx), label: s.name }));

    if (chart?.chartType === "bar") rendered = renderBarPlot(document, svg, dataset, box, colors, chart);
    else if (chart?.chartType === "line") rendered = renderLinePlot(document, svg, dataset, box, colors, chart);
    else if (chart?.chartType === "pie") {
      const pieRes = renderPiePlot(document, svg, dataset, box, colors, chart);
      rendered = pieRes.ok;
      legendItems = pieRes.legendItems;
    } else if (chart?.chartType === "scatter") rendered = renderScatterPlot(document, svg, dataset, box, colors, chart);
    else if (Object.hasOwn(host.__EASYOFFICE_CHART_KINDS__ || {}, chart?.chartType)) {
      // doughnut, radar, bubble, stock and combo draw in their own files (`chart-kind-*.js`).
      const res = host.__EASYOFFICE_CHART_KINDS__[chart.chartType].render(CHART_KIT, document, svg, dataset, box, colors, chart);
      rendered = res.ok;
      legendItems = res.legendItems;
    } else rendered = renderColumnPlot(document, svg, dataset, box, colors, chart);

    if (!rendered) {
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-empty", x: round2(width / 2), y: round2(height / 2), fill: colors.muted, "font-size": "11", "font-family": "sans-serif", "text-anchor": "middle" }, "데이터 없음"));
    } else {
      if (!isPie) fmtApi()?.renderAxisTitles(document, svg, chart, box, colors, CHART_KIT, leftReserve);
      if (legendPos !== "none") {
        renderLegendGroup(
          document,
          svg,
          legendItems,
          legendPos,
          {
            width,
            plotLeft,
            plotTop: actualTop,
            plotH,
            legendX: legendPos === "left" ? 8 : plotLeft + plotW + 10,
            legendY: legendPos === "top" ? plotTop + 12 : actualTop + plotH + bottomAxisH + 12,
          },
          colors
        );
      }
    }

    return svg;
  }

  function nextChartId(existingCharts) {
    const used = new Set((existingCharts || []).map((c) => String(c?.id || "")));
    let n = (existingCharts?.length || 0) + 1;
    while (used.has("chart-" + n)) n += 1;
    return "chart-" + n;
  }

  function createChartModel({ sheetName, sheetDataStore, existingCharts = [], spec = {}, anchorFromRect }) {
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    if (existingCharts.length >= (layoutApi?.MAX_CHARTS_PER_SHEET ?? 64)) {
      throw new Error("시트당 차트 수 한도(64개)를 초과했습니다.");
    }
    const chartType = String(spec.chartType || "column");
    if (!(layoutApi?.CHART_TYPES || Object.keys(CHART_TYPE_LABELS)).includes(chartType)) {
      throw new Error("지원하지 않는 차트 종류입니다: " + chartType);
    }
    const dataRange = String(spec.dataRange ?? spec.range ?? "").trim();
    const box = parseSheetRangeRef(dataRange, sheetName);
    if (!box) throw new Error("유효한 데이터 범위를 입력하세요: " + dataRange);
    const switchRowCol = spec.switchRowCol === true;
    const legend = (layoutApi?.CHART_LEGENDS || ["right", "bottom", "top", "none", "left"]).includes(spec.legend)
      ? spec.legend
      : "right";
    const title = String(spec.title ?? "").trim().slice(0, 160);
    const series = deriveChartSeries({ chartType, dataRange, switchRowCol }, sheetName, sheetDataStore);
    if (series.length > MAX_CHART_SERIES) {
      throw new Error("차트 계열 수 한도(32개)를 초과했습니다.");
    }
    const idx = existingCharts.length;
    const colPx = layoutApi?.defaultColPxOf?.(sheetName) ?? 72; // the sheet's default column (PD-305)
    const baseLeft = 56 + box.c2 * colPx + 16 + (idx % 4) * 24;
    const baseTop = 26 + (box.r1 - 1) * 22 + 4 + (idx % 4) * 20;
    const width = Math.max(180, Math.min(1600, Math.round(Number(spec.width) || 420)));
    const height = Math.max(140, Math.min(1200, Math.round(Number(spec.height) || 260)));
    const anchor = typeof anchorFromRect === "function"
      ? anchorFromRect(baseLeft, baseTop, width, height)
      : {
          fromCol: Math.min(16383, box.c2),
          fromRow: Math.max(0, box.r1 - 1),
          toCol: Math.min(16383, box.c2 + Math.max(1, Math.ceil(width / colPx))),
          toRow: Math.min(1048575, Math.max(0, box.r1 - 1) + Math.max(1, Math.ceil(height / 22))),
          left: baseLeft,
          top: baseTop,
          width,
          height,
        };
    const out = { id: nextChartId(existingCharts), chartType, title, dataRange, switchRowCol, legend, anchor };
    const alt = String(spec.alt ?? "").trim().slice(0, 1024);
    if (alt) out.alt = alt;
    if (series.length > 0) out.series = series;
    fmtApi()?.copyFormat(spec, out);
    return out;
  }

  host.__EASYOFFICE_SHEET_CHART_SVG__ = {
    CHART_PALETTE,
    CHART_TYPE_LABELS,
    parseCellNumber,
    parseSheetRangeRef,
    formatAbsRange,
    deriveChartSeries,
    extractChartDataset,
    buildNiceScale,
    renderChartSvg,
    nextChartId,
    createChartModel,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
