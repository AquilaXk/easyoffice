(function (host) {
  "use strict";

  // 콤보 chart (PD-402, PD-476): every series selects its own chart kind (`column`, `line`, `area`)
  // and primary/secondary value axis (`chart.comboSeries`). Missing specs default to series 0 = column
  // and series 1.. = line on the primary axis for full PD-402 backward compatibility.
  const BAND_FILL = 0.6;
  const SEC_GUTTER = 34;

  function specFor(chart, idx) {
    const raw = Array.isArray(chart?.comboSeries) ? chart.comboSeries[idx] : null;
    const kind = raw && (raw.kind === "column" || raw.kind === "line" || raw.kind === "area")
      ? raw.kind
      : idx === 0
        ? "column"
        : "line";
    return { kind, secondaryAxis: Boolean(raw?.secondaryAxis) };
  }

  function render(kit, document, svg, dataset, rawBox, colors, chart) {
    const n = dataset.categories.length;
    const allExtent = kit.seriesExtent(dataset.series);
    if (n === 0 || !allExtent) return { ok: false, legendItems: [] };
    const { makeSvgEl, seriesColor, round2, buildNiceScale, formatTickValue, truncateLabel } = kit;
    const norm = kit.normRatio || ((v, m, s) => (Number.isFinite(v) && Number.isFinite(m) && Number.isFinite(s) && s > 0 ? Math.max(0, Math.min(1, (v - m) / s || 0)) : 0));
    const fmtApi = host.__EASYOFFICE_SHEET_CHART_FORMAT__;
    const specs = dataset.series.map((_, idx) => specFor(chart, idx));
    const primarySeries = dataset.series.filter((_, idx) => !specs[idx].secondaryAxis);
    const secondarySeries = dataset.series.filter((_, idx) => specs[idx].secondaryAxis);
    const hasSecondary = secondarySeries.length > 0;
    const box = hasSecondary && rawBox.width > SEC_GUTTER + 40
      ? { left: rawBox.left, top: rawBox.top, width: rawBox.width - SEC_GUTTER, height: rawBox.height }
      : rawBox;
    const primExtent = kit.seriesExtent(primarySeries.length > 0 ? primarySeries : dataset.series) || allExtent;
    const scale1 = fmtApi
      ? fmtApi.resolveScale(buildNiceScale, Math.min(0, primExtent.min), Math.max(0, primExtent.max), true, 5, chart)
      : buildNiceScale(Math.min(0, primExtent.min), Math.max(0, primExtent.max), true, 5);
    const span1 = scale1.max - scale1.min;
    const yOf1 = (v) => box.top + box.height - norm(v, scale1.min, span1) * box.height;
    const base1 = yOf1(Math.max(scale1.min, Math.min(0, scale1.max)));

    let scale2 = null;
    let yOf2 = yOf1;
    let base2 = base1;
    if (hasSecondary) {
      const secExtent = kit.seriesExtent(secondarySeries) || allExtent;
      scale2 = buildNiceScale(Math.min(0, secExtent.min), Math.max(0, secExtent.max), true, 5);
      const span2 = scale2.max - scale2.min;
      yOf2 = (v) => box.top + box.height - norm(v, scale2.min, span2) * box.height;
      base2 = yOf2(Math.max(scale2.min, Math.min(0, scale2.max)));
    }

    const showGrid = !fmtApi || fmtApi.showGridlines(chart);
    const labels = [];
    for (const t of scale1.ticks) {
      const ty = round2(yOf1(t));
      if (showGrid) svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-gridline", x1: box.left, y1: ty, x2: round2(box.left + box.width), y2: ty, stroke: colors.grid, "stroke-width": "1" }));
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-tick", x: round2(box.left - 6), y: round2(ty + 3), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "end" }, formatTickValue(t, dataset.allPercent)));
    }
    svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis", x1: box.left, y1: round2(base1), x2: round2(box.left + box.width), y2: round2(base1), stroke: colors.axis, "stroke-width": "1" }));

    if (scale2) {
      const rightX = round2(box.left + box.width);
      svg.appendChild(makeSvgEl(document, "line", { class: "eo-chart-axis-secondary", x1: rightX, y1: box.top, x2: rightX, y2: round2(box.top + box.height), stroke: colors.axis, "stroke-width": "1" }));
      for (const t of scale2.ticks) {
        const ty = round2(yOf2(t));
        svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-tick eo-chart-tick-secondary", x: round2(box.left + box.width + 6), y: round2(ty + 3), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "start" }, formatTickValue(t, false)));
      }
    }

    const band = box.width / n;
    const xOf = (i) => box.left + (i + 0.5) * band;
    const labelEvery = Math.max(1, Math.ceil(n / Math.max(1, Math.floor(box.width / 48))));
    for (let i = 0; i < n; i += labelEvery) {
      svg.appendChild(makeSvgEl(document, "text", { class: "eo-chart-cat", x: round2(xOf(i)), y: round2(box.top + box.height + 14), fill: colors.muted, "font-size": "9.5", "font-family": "sans-serif", "text-anchor": "middle" }, truncateLabel(dataset.categories[i] || String(i + 1), 8)));
    }

    // 1. Area series (back layer)
    dataset.series.forEach((s, idx) => {
      if (specs[idx].kind !== "area") return;
      const sec = specs[idx].secondaryAxis;
      const yFn = sec ? yOf2 : yOf1;
      const bY = sec ? base2 : base1;
      const color = seriesColor(idx);
      const pts = s.values.map((v, i) => (typeof v === "number" && Number.isFinite(v) ? { x: xOf(i), y: yFn(v), i, v } : null)).filter(Boolean);
      if (pts.length > 1) {
        const linePath = pts.map((p, j) => (j === 0 ? "M " : "L ") + round2(p.x) + " " + round2(p.y)).join(" ");
        const areaPath = linePath + " L " + round2(pts[pts.length - 1].x) + " " + round2(bY) + " L " + round2(pts[0].x) + " " + round2(bY) + " Z";
        svg.appendChild(makeSvgEl(document, "path", { class: "eo-chart-area", d: areaPath, fill: color, "fill-opacity": "0.28", stroke: "none", "data-series": idx, "data-axis": sec ? "secondary" : "primary" }));
        svg.appendChild(makeSvgEl(document, "path", { class: "eo-chart-line", d: linePath, fill: "none", stroke: color, "stroke-width": "1.75", "data-series": idx, "data-axis": sec ? "secondary" : "primary" }));
      }
      pts.forEach((p) => {
        labels.push({ x: p.x, y: Math.max(box.top + 8, p.y - 6), val: p.v, cat: dataset.categories[p.i], allPercent: dataset.allPercent });
      });
    });

    // 2. Column series (clustered side-by-side within each category band)
    const colIndices = specs.map((sp, idx) => (sp.kind === "column" ? idx : -1)).filter((idx) => idx >= 0);
    if (colIndices.length > 0) {
      const groupW = band * BAND_FILL;
      const barW = groupW / colIndices.length;
      colIndices.forEach((idx, slot) => {
        const s = dataset.series[idx];
        const sec = specs[idx].secondaryAxis;
        const yFn = sec ? yOf2 : yOf1;
        const bY = sec ? base2 : base1;
        const color = seriesColor(idx);
        s.values.forEach((v, i) => {
          if (typeof v !== "number" || !Number.isFinite(v)) return;
          const y = yFn(v);
          const topY = Math.min(y, bY);
          const barH = Math.max(1, Math.abs(bY - y));
          const x = xOf(i) - groupW / 2 + slot * barW;
          svg.appendChild(makeSvgEl(document, "rect", {
            class: "eo-chart-bar", x: round2(x), y: round2(topY), width: round2(Math.max(1, barW - (colIndices.length > 1 ? 1 : 0))),
            height: round2(barH), fill: color, "data-series": idx, "data-index": i, "data-value": v, "data-axis": sec ? "secondary" : "primary",
          }));
          labels.push({ x: x + barW / 2, y: y <= bY ? Math.max(box.top + 8, topY - 3) : Math.min(box.top + box.height + 9, topY + barH + 9), val: v, cat: dataset.categories[i], allPercent: dataset.allPercent });
        });
      });
    }

    // 3. Line series (front layer)
    dataset.series.forEach((s, idx) => {
      if (specs[idx].kind !== "line") return;
      const sec = specs[idx].secondaryAxis;
      const yFn = sec ? yOf2 : yOf1;
      const color = seriesColor(idx);
      const pts = s.values.map((v, i) => (typeof v === "number" && Number.isFinite(v) ? { x: xOf(i), y: yFn(v), i, v } : null)).filter(Boolean);
      if (pts.length > 1) {
        svg.appendChild(makeSvgEl(document, "path", { class: "eo-chart-line", d: pts.map((p, j) => (j === 0 ? "M " : "L ") + round2(p.x) + " " + round2(p.y)).join(" "), fill: "none", stroke: color, "stroke-width": "2", "data-series": idx, "data-axis": sec ? "secondary" : "primary" }));
      }
      pts.forEach((p) => {
        svg.appendChild(makeSvgEl(document, "circle", { class: "eo-chart-point", cx: round2(p.x), cy: round2(p.y), r: "3", fill: color, "data-series": idx, "data-index": p.i, "data-value": p.v, "data-axis": sec ? "secondary" : "primary" }));
        labels.push({ x: p.x, y: Math.max(box.top + 8, p.y - 6), val: p.v, cat: dataset.categories[p.i], allPercent: dataset.allPercent });
      });
    });

    fmtApi?.renderDataLabels(document, svg, labels, chart, colors, kit);
    return { ok: true, legendItems: dataset.series.map((s, idx) => ({ color: seriesColor(idx), label: s.name })) };
  }

  host.__EASYOFFICE_CHART_KINDS__ = Object.assign(host.__EASYOFFICE_CHART_KINDS__ || {}, { combo: { render, specFor } });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
