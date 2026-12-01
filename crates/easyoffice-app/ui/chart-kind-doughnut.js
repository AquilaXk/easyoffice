// Clean-room SVG doughnut chart layout built from ECMA-376 Part 1 §21.2.2.50 (`doughnutChart`),
// §21.2.2.54 (`firstSliceAng` = 0 -> top 12-o'clock start), and §21.2.2.82 (`holeSize`, 4:7 inner/outer ring ratio).

(function (host) {
  "use strict";

  const INNER_RATIO = 0.4;
  const OUTER_RATIO = 0.7;
  const RING_SCALE = 0.86;
  const MIN_HALF_PX = 16;
  const TAU = Math.PI * 2;
  const START_RAD = -Math.PI / 2;
  const FULL_CIRCLE_EPS = 0.0001;

  // Extracts positive finite values from the first series in category order.
  function sliceRows(dataset) {
    const first = dataset?.series?.[0];
    if (!first || !Array.isArray(first.values)) return [];
    const cats = Array.isArray(dataset.categories) ? dataset.categories : [];
    const rows = [];
    for (let i = 0; i < first.values.length; i += 1) {
      const v = first.values[i];
      if (typeof v === "number" && Number.isFinite(v) && v > 0) {
        rows.push({ index: i, label: cats[i] || String(i + 1), value: v });
      }
    }
    return rows;
  }

  // Analytical SVG annular-sector path sweeping clockwise from `a0` to `a1` between radii `r0` and `r`.
  function ringPath(cx, cy, r0, r, a0, a1, round2) {
    const pt = (rad, angle) => round2(cx + rad * Math.cos(angle)) + " " + round2(cy + rad * Math.sin(angle));
    const largeArc = a1 - a0 > Math.PI ? 1 : 0;
    return `M ${pt(r, a0)} A ${r} ${r} 0 ${largeArc} 1 ${pt(r, a1)} L ${pt(r0, a1)} A ${r0} ${r0} 0 ${largeArc} 0 ${pt(r0, a0)} Z`;
  }

  function render(kit, document, svg, dataset, box, colors, chart) {
    if (!(box?.width > 0 && box?.height > 0)) return { ok: false, legendItems: [] };
    const rows = sliceRows(dataset);
    let maxVal = 0;
    for (let i = 0; i < rows.length; i += 1) if (rows[i].value > maxVal) maxVal = rows[i].value;
    let scaledTotal = 0;
    for (let i = 0; i < rows.length; i += 1) scaledTotal += rows[i].value / maxVal;
    if (rows.length === 0 || !(maxVal > 0) || !(scaledTotal > 0) || !Number.isFinite(scaledTotal)) {
      return { ok: false, legendItems: [] };
    }

    const { makeSvgEl, seriesColor, round2 } = kit;
    const fmtApi = host.__EASYOFFICE_SHEET_CHART_FORMAT__;
    const half = Math.max(MIN_HALF_PX, Math.min(box.width, box.height) / 2);
    const cx = round2(box.left + box.width / 2);
    const cy = round2(box.top + box.height / 2);
    const outerR = round2(half * RING_SCALE);
    const innerR = round2((outerR * INNER_RATIO) / OUTER_RATIO);
    const midR = (innerR + outerR) / 2;

    const legendItems = new Array(rows.length);
    const labels = [];
    let angle = START_RAD;
    for (let i = 0; i < rows.length; i += 1) {
      const row = rows[i];
      const frac = (row.value / maxVal) / scaledTotal;
      const sweep = rows.length === 1 ? TAU - FULL_CIRCLE_EPS : frac * TAU;
      const mid = angle + sweep / 2;
      const color = seriesColor(row.index);
      svg.appendChild(makeSvgEl(document, "path", {
        class: "eo-chart-slice eo-chart-doughnut",
        d: ringPath(cx, cy, innerR, outerR, angle, angle + sweep, round2),
        fill: color,
        stroke: colors.bg,
        "stroke-width": "1.2",
        "data-index": row.index,
        "data-value": row.value,
      }));
      labels.push({
        x: cx + midR * Math.cos(mid),
        y: cy + midR * Math.sin(mid) + 3,
        val: row.value,
        cat: row.label,
        pct: frac,
        allPercent: dataset.allPercent,
      });
      legendItems[i] = { color, label: row.label + " (" + Math.round(frac * 1000) / 10 + "%)" };
      angle += sweep;
    }
    fmtApi?.renderDataLabels(document, svg, labels, chart, colors, kit);
    return { ok: true, legendItems };
  }

  host.__EASYOFFICE_CHART_KINDS__ = Object.assign(host.__EASYOFFICE_CHART_KINDS__ || {}, {
    doughnut: { render, sliceRows, ringPath },
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
