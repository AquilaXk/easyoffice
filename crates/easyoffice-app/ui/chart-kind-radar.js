// Clean-room SVG radar chart layout built from ECMA-376 Part 1 §21.2.2.153 (`radarChart`):
// equiangular polar spokes starting at 12 o'clock (π/2) proceeding counterclockwise, 75% plot radius, 5-step scale.

(function (host) {
  "use strict";

  const START_ANGLE = Math.PI / 2;
  const TAU = Math.PI * 2;
  const RADIUS_RATIO = 0.75;
  const MIN_RADIUS_PX = 16;
  const LABEL_GAP_PX = 9;
  const TARGET_TICKS = 5;

  // Screen coordinates on spoke `i` of `n` at distance `radius` from center (12-o'clock origin, counterclockwise).
  function axisPoint(cx, cy, radius, i, n) {
    const angle = START_ANGLE + (i * TAU) / n;
    return { x: cx + radius * Math.cos(angle), y: cy - radius * Math.sin(angle), angle };
  }

  function render(kit, document, svg, dataset, box, colors, chart) {
    const cats = Array.isArray(dataset?.categories) ? dataset.categories : [];
    const series = Array.isArray(dataset?.series) ? dataset.series : [];
    const n = cats.length;
    if (n < 3 || !(box?.width > 0 && box?.height > 0)) return { ok: false, legendItems: [] };
    const extent = kit.seriesExtent(series);
    if (!extent) return { ok: false, legendItems: [] };

    const { makeSvgEl, seriesColor, round2, buildNiceScale, formatTickValue, truncateLabel } = kit;
    const norm = kit.normRatio || ((v, m, s) => (Number.isFinite(v) && Number.isFinite(m) && Number.isFinite(s) && s > 0 ? Math.max(0, Math.min(1, (v - m) / s || 0)) : 0));
    const fmtApi = host.__EASYOFFICE_SHEET_CHART_FORMAT__;
    const scale = fmtApi
      ? fmtApi.resolveScale(buildNiceScale, Math.min(0, extent.min), Math.max(0, extent.max), true, TARGET_TICKS, chart)
      : buildNiceScale(Math.min(0, extent.min), Math.max(0, extent.max), true, TARGET_TICKS);
    const showGrid = !fmtApi || fmtApi.showGridlines(chart);
    const span = scale.max - scale.min;
    const cx = round2(box.left + box.width / 2);
    const cy = round2(box.top + box.height / 2);
    const radius = Math.max(MIN_RADIUS_PX, (Math.min(box.width, box.height) / 2) * RADIUS_RATIO);

    // Precompute spoke unit vectors once to avoid redundant trigonometry across grid rings and series polygons.
    const spokes = new Array(n);
    for (let i = 0; i < n; i += 1) {
      const angle = START_ANGLE + (i * TAU) / n;
      spokes[i] = { cos: Math.cos(angle), sin: Math.sin(angle), angle };
    }
    const coords = (r) => {
      let str = "";
      for (let i = 0; i < n; i += 1) {
        if (i > 0) str += " ";
        str += round2(cx + r * spokes[i].cos) + "," + round2(cy - r * spokes[i].sin);
      }
      return str;
    };

    for (let t = 0; t < scale.ticks.length; t += 1) {
      const tick = scale.ticks[t];
      if (tick <= scale.min) continue;
      const r = norm(tick, scale.min, span) * radius;
      if (showGrid) {
        svg.appendChild(makeSvgEl(document, "polygon", {
          class: "eo-chart-gridline",
          points: coords(r),
          fill: "none",
          stroke: colors.grid,
          "stroke-width": "1",
        }));
      }
      svg.appendChild(makeSvgEl(document, "text", {
        class: "eo-chart-tick",
        x: round2(cx + r * spokes[0].cos + 3),
        y: round2(cy - r * spokes[0].sin + 3),
        fill: colors.muted,
        "font-size": "8.5",
        "font-family": "sans-serif",
      }, formatTickValue(tick, dataset.allPercent)));
    }

    for (let i = 0; i < n; i += 1) {
      const sp = spokes[i];
      svg.appendChild(makeSvgEl(document, "line", {
        class: "eo-chart-axis",
        x1: cx,
        y1: cy,
        x2: round2(cx + radius * sp.cos),
        y2: round2(cy - radius * sp.sin),
        stroke: colors.axis,
        "stroke-width": "1",
      }));
      const labelR = radius + LABEL_GAP_PX;
      const anchor = Math.abs(sp.cos) < 0.2 ? "middle" : sp.cos > 0 ? "start" : "end";
      svg.appendChild(makeSvgEl(document, "text", {
        class: "eo-chart-cat",
        x: round2(cx + labelR * sp.cos),
        y: round2(cy - labelR * sp.sin + 3),
        fill: colors.text,
        "font-size": "9.5",
        "font-family": "sans-serif",
        "text-anchor": anchor,
      }, truncateLabel(cats[i] || String(i + 1), 10)));
    }

    const legendItems = new Array(series.length);
    const labels = [];
    for (let idx = 0; idx < series.length; idx += 1) {
      const s = series[idx];
      const vals = Array.isArray(s?.values) ? s.values : [];
      const color = seriesColor(idx);
      const pts = new Array(n);
      let polyPts = "";
      for (let i = 0; i < n; i += 1) {
        const raw = vals[i];
        const finite = typeof raw === "number" && Number.isFinite(raw);
        const v = finite ? raw : scale.min;
        const r = norm(v, scale.min, span) * radius;
        const px = round2(cx + r * spokes[i].cos);
        const py = round2(cy - r * spokes[i].sin);
        pts[i] = { x: px, y: py };
        if (finite) labels.push({ x: px, y: py - 5, val: raw, cat: cats[i], allPercent: dataset.allPercent });
        if (i > 0) polyPts += " ";
        polyPts += px + "," + py;
      }
      svg.appendChild(makeSvgEl(document, "polygon", {
        class: "eo-chart-radar-area",
        points: polyPts,
        fill: color,
        "fill-opacity": "0.2",
        stroke: color,
        "stroke-width": "1.6",
        "data-series": idx,
      }));
      for (let i = 0; i < n; i += 1) {
        svg.appendChild(makeSvgEl(document, "circle", {
          class: "eo-chart-point",
          cx: pts[i].x,
          cy: pts[i].y,
          r: "2.6",
          fill: color,
          "data-series": idx,
          "data-index": i,
        }));
      }
      legendItems[idx] = { color, label: s?.name || "" };
    }
    fmtApi?.renderDataLabels(document, svg, labels, chart, colors, kit);
    return { ok: true, legendItems };
  }

  host.__EASYOFFICE_CHART_KINDS__ = Object.assign(host.__EASYOFFICE_CHART_KINDS__ || {}, {
    radar: { render, axisPoint },
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
