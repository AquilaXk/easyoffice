// Clean-room SVG bubble chart layout built from ECMA-376 Part 1 §21.2.2.20 (`bubbleChart`) and
// §21.2.2.174 (`sizeRepresents` = area, `bubbleScale` = 100): radius scales with sqrt(size / maxSize).

(function (host) {
  "use strict";

  const LARGEST_DIAMETER_RATIO = 0.25;
  const MIN_RADIUS_PX = 3;
  const TARGET_TICKS = 5;

  // Groups dataset tracks into paired `(ySeries, sizeSeries)` tuples.
  function pairs(dataset) {
    const series = Array.isArray(dataset?.series) ? dataset.series : [];
    const out = [];
    for (let i = 0; i < series.length; i += 2) {
      out.push({ y: series[i], size: series[i + 1] || null, index: i >> 1 });
    }
    return out;
  }

  // Area-proportional radius: A_i / A_max = size / maxSize => r_i = maxRadius * sqrt(size / maxSize).
  function radiusOf(size, maxSize, maxRadius) {
    if (typeof size === "number" && Number.isFinite(size) && size > 0 && maxSize > 0 && maxRadius > 0) {
      return Math.max(MIN_RADIUS_PX, maxRadius * Math.sqrt(size / maxSize));
    }
    return MIN_RADIUS_PX;
  }

  function render(kit, document, svg, dataset, box, colors, chart) {
    if (!(box?.width > 0 && box?.height > 0)) return { ok: false, legendItems: [] };
    const { makeSvgEl, seriesColor, round2, buildNiceScale, formatTickValue } = kit;
    const fmtApi = host.__EASYOFFICE_SHEET_CHART_FORMAT__;
    const showGrid = !fmtApi || fmtApi.showGridlines(chart);
    const groups = pairs(dataset);
    const xValues = Array.isArray(dataset?.xValues) ? dataset.xValues : [];

    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    let maxSize = 0;
    let count = 0;

    const bubbles = groups.map((g) => {
      const yVals = Array.isArray(g.y?.values) ? g.y.values : [];
      const sVals = Array.isArray(g.size?.values) ? g.size.values : null;
      const list = [];
      for (let i = 0; i < yVals.length; i += 1) {
        const y = yVals[i];
        const x = xValues[i] ?? i + 1;
        if (typeof x !== "number" || !Number.isFinite(x) || typeof y !== "number" || !Number.isFinite(y)) continue;
        const rawSize = sVals ? sVals[i] : 0;
        const size = typeof rawSize === "number" && Number.isFinite(rawSize) && rawSize > 0 ? rawSize : 0;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        if (size > maxSize) maxSize = size;
        list.push({ x, y, size, index: i });
        count += 1;
      }
      return list;
    });
    if (count === 0) return { ok: false, legendItems: [] };

    const xScale = buildNiceScale(minX, maxX, minX >= 0 && minX <= maxX * 0.25, TARGET_TICKS);
    const yScale = fmtApi
      ? fmtApi.resolveScale(buildNiceScale, minY, maxY, minY >= 0 && minY <= maxY * 0.25, TARGET_TICKS, chart)
      : buildNiceScale(minY, maxY, minY >= 0 && minY <= maxY * 0.25, TARGET_TICKS);
    const xSpan = xScale.max - xScale.min || 1;
    const ySpan = yScale.max - yScale.min || 1;
    const xOf = (v) => box.left + ((v - xScale.min) / xSpan) * box.width;
    const yOf = (v) => box.top + box.height - ((v - yScale.min) / ySpan) * box.height;
    const clampX = (x) => Math.max(box.left, Math.min(box.left + box.width, x));
    const clampY = (y) => Math.max(box.top, Math.min(box.top + box.height, y));

    for (let i = 0; i < xScale.ticks.length; i += 1) {
      const tx = round2(clampX(xOf(xScale.ticks[i])));
      if (showGrid) {
        svg.appendChild(makeSvgEl(document, "line", {
          class: "eo-chart-gridline",
          x1: tx,
          y1: box.top,
          x2: tx,
          y2: round2(box.top + box.height),
          stroke: colors.grid,
          "stroke-width": "1",
        }));
      }
      svg.appendChild(makeSvgEl(document, "text", {
        class: "eo-chart-tick",
        x: tx,
        y: round2(box.top + box.height + 14),
        fill: colors.muted,
        "font-size": "9.5",
        "font-family": "sans-serif",
        "text-anchor": "middle",
      }, formatTickValue(xScale.ticks[i], false)));
    }

    for (let i = 0; i < yScale.ticks.length; i += 1) {
      const ty = round2(yOf(yScale.ticks[i]));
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
      }, formatTickValue(yScale.ticks[i], dataset.allPercent)));
    }

    svg.appendChild(makeSvgEl(document, "line", {
      class: "eo-chart-axis",
      x1: box.left,
      y1: round2(box.top + box.height),
      x2: round2(box.left + box.width),
      y2: round2(box.top + box.height),
      stroke: colors.axis,
      "stroke-width": "1",
    }));
    svg.appendChild(makeSvgEl(document, "line", {
      class: "eo-chart-axis",
      x1: box.left,
      y1: box.top,
      x2: box.left,
      y2: round2(box.top + box.height),
      stroke: colors.axis,
      "stroke-width": "1",
    }));

    const maxRadius = (Math.min(box.width, box.height) * LARGEST_DIAMETER_RATIO) / 2;
    const legendItems = new Array(groups.length);
    const labels = [];
    for (let g = 0; g < groups.length; g += 1) {
      const color = seriesColor(g);
      const sorted = bubbles[g].slice().sort((a, b) => b.size - a.size);
      for (let i = 0; i < sorted.length; i += 1) {
        const b = sorted[i];
        const bx = round2(clampX(xOf(b.x)));
        const by = round2(clampY(yOf(b.y)));
        const br = round2(radiusOf(b.size, maxSize, maxRadius));
        svg.appendChild(makeSvgEl(document, "circle", {
          class: "eo-chart-bubble",
          cx: bx,
          cy: by,
          r: br,
          fill: color,
          "fill-opacity": "0.65",
          stroke: color,
          "stroke-width": "1",
          "data-series": g,
          "data-index": b.index,
          "data-x": b.x,
          "data-y": b.y,
          "data-size": b.size,
        }));
        labels.push({ x: bx, y: Math.max(box.top + 8, by - br - 3), val: b.y, cat: dataset.categories?.[b.index], allPercent: dataset.allPercent });
      }
      legendItems[g] = { color: seriesColor(groups[g].index), label: groups[g].y?.name || "" };
    }

    fmtApi?.renderDataLabels(document, svg, labels, chart, colors, kit);
    return { ok: true, legendItems };
  }

  host.__EASYOFFICE_CHART_KINDS__ = Object.assign(host.__EASYOFFICE_CHART_KINDS__ || {}, {
    bubble: { render, pairs, radiusOf },
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
