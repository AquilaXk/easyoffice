(function (host) {
  "use strict";

  // Sheet chart axis formatting & data-label helpers (PD-419).
  // Kept separate from `sheet-chart-svg.js` and `sheet-layout.js` to stay well under
  // the 1,000-line file ceiling while sharing exact validation with `sheet_chart_json.rs`.

  const MAX_TITLE_CHARS = 160;
  const MAX_TITLE_BYTES = 512;
  const MAX_COMBO_SERIES = 32;
  const COMBO_KINDS = new Set(["column", "line", "area"]);

  function normalizeComboSeries(raw) {
    if (!Array.isArray(raw) || raw.length === 0) return null;
    const out = [];
    for (const item of raw.slice(0, MAX_COMBO_SERIES)) {
      if (!item || typeof item !== "object") continue;
      const k = String(item.kind || "").trim().toLowerCase();
      if (!COMBO_KINDS.has(k)) continue;
      out.push({ kind: k, secondaryAxis: Boolean(item.secondaryAxis) });
    }
    return out.length > 0 ? out : null;
  }

  function trimText(raw) {
    const s = String(raw ?? "").trim().slice(0, MAX_TITLE_CHARS);
    const trimUtf8 = host.__EASYOFFICE_SHEET_LAYOUT__?.trimUtf8;
    return typeof trimUtf8 === "function" ? trimUtf8(s, MAX_TITLE_BYTES) : s;
  }

  function parseOptionalBound(raw) {
    if (raw === undefined || raw === null) return { ok: true, value: undefined };
    if (typeof raw !== "number" && typeof raw !== "string") {
      return { ok: false, error: "축 최솟값·최댓값은 유한한 숫자여야 합니다." };
    }
    const text = String(raw).trim();
    if (text === "") return { ok: true, value: undefined };
    const n = Number(text);
    if (!Number.isFinite(n)) return { ok: false, error: "축 최솟값·최댓값은 유한한 숫자여야 합니다." };
    return { ok: true, value: Object.is(n, -0) ? 0 : n };
  }

  function validateBoundPair(loVal, hiVal) {
    if (loVal === undefined || hiVal === undefined) return null;
    if (loVal >= hiVal) return "축 최솟값은 최댓값보다 작아야 합니다.";
    if (!Number.isFinite(hiVal - loVal)) return "축 최솟값과 최댓값의 범위가 너무 큽니다.";
    return null;
  }

  function copyFormat(src, dst, opts) {
    if (!src || typeof src !== "object" || !dst) return dst;
    const strict = opts?.strict !== false;
    const xTitle = trimText(src.xAxisTitle);
    const yTitle = trimText(src.yAxisTitle);
    if (xTitle) dst.xAxisTitle = xTitle;
    if (yTitle) dst.yAxisTitle = yTitle;
    const lo = parseOptionalBound(src.yMin);
    const hi = parseOptionalBound(src.yMax);
    const pairErr = lo.ok && hi.ok ? validateBoundPair(lo.value, hi.value) : null;
    if (!lo.ok || !hi.ok) {
      if (strict) throw new Error(lo.error || hi.error);
    } else if (pairErr) {
      if (strict) throw new Error(pairErr);
    } else {
      if (lo.value !== undefined) dst.yMin = lo.value;
      if (hi.value !== undefined) dst.yMax = hi.value;
    }
    if (src.showGridlines === false) dst.showGridlines = false;
    if (src.showDataLabels === true) dst.showDataLabels = true;
    if (src.showDataLabelCat === true) dst.showDataLabelCat = true;
    if (src.showDataLabelPct === true) dst.showDataLabelPct = true;
    const combo = normalizeComboSeries(src.comboSeries);
    if (combo) dst.comboSeries = combo;
    return dst;
  }

  function fillDialog(kit, existing) {
    kit.setVal("sheet-chart-x-title", existing?.xAxisTitle ?? "");
    kit.setVal("sheet-chart-y-title", existing?.yAxisTitle ?? "");
    kit.setVal("sheet-chart-y-min", existing?.yMin !== undefined ? String(existing.yMin) : "");
    kit.setVal("sheet-chart-y-max", existing?.yMax !== undefined ? String(existing.yMax) : "");
    kit.setChecked("sheet-chart-gridlines", existing ? existing.showGridlines !== false : true);
    kit.setChecked("sheet-chart-dlabels", Boolean(existing?.showDataLabels));
    kit.setChecked("sheet-chart-dlabel-cat", Boolean(existing?.showDataLabelCat));
    kit.setChecked("sheet-chart-dlabel-pct", Boolean(existing?.showDataLabelPct));
  }

  function readDialog(kit) {
    const minEl = typeof kit.$ === "function" ? kit.$("sheet-chart-y-min") : null;
    const maxEl = typeof kit.$ === "function" ? kit.$("sheet-chart-y-max") : null;
    if (minEl?.validity?.badInput || maxEl?.validity?.badInput) {
      return { error: "축 최솟값·최댓값은 유한한 숫자여야 합니다." };
    }
    const lo = parseOptionalBound(kit.val("sheet-chart-y-min"));
    if (!lo.ok) return { error: lo.error };
    const hi = parseOptionalBound(kit.val("sheet-chart-y-max"));
    if (!hi.ok) return { error: hi.error };
    const pairErr = validateBoundPair(lo.value, hi.value);
    if (pairErr) return { error: pairErr };
    return {
      format: {
        xAxisTitle: trimText(kit.val("sheet-chart-x-title")),
        yAxisTitle: trimText(kit.val("sheet-chart-y-title")),
        yMin: lo.value,
        yMax: hi.value,
        showGridlines: kit.checked("sheet-chart-gridlines"),
        showDataLabels: kit.checked("sheet-chart-dlabels"),
        showDataLabelCat: kit.checked("sheet-chart-dlabel-cat"),
        showDataLabelPct: kit.checked("sheet-chart-dlabel-pct"),
      },
    };
  }

  function applyFormatToChart(chart, fmt) {
    for (const key of [
      "xAxisTitle",
      "yAxisTitle",
      "yMin",
      "yMax",
      "showGridlines",
      "showDataLabels",
      "showDataLabelCat",
      "showDataLabelPct",
      "comboSeries",
    ]) {
      delete chart[key];
    }
    return copyFormat(fmt, chart);
  }

  function anyDataLabels(chart) {
    return Boolean(chart?.showDataLabels || chart?.showDataLabelCat || chart?.showDataLabelPct);
  }

  function showGridlines(chart) {
    return chart?.showGridlines !== false;
  }

  function resolveScale(buildNiceScale, rawMin, rawMax, includeZero, maxTicks, chart) {
    const hasMin = typeof chart?.yMin === "number" && Number.isFinite(chart.yMin);
    const hasMax = typeof chart?.yMax === "number" && Number.isFinite(chart.yMax);
    if (!hasMin && !hasMax) return buildNiceScale(rawMin, rawMax, includeZero, maxTicks);
    const base = buildNiceScale(rawMin, rawMax, includeZero && !hasMin, maxTicks);
    const padFor = (v) => Math.max(1, Math.abs(v) * 0.1);
    const lo = hasMin ? chart.yMin : (hasMax && base.min >= chart.yMax ? chart.yMax - padFor(chart.yMax) : base.min);
    const hi = hasMax ? chart.yMax : (hasMin && base.max <= lo ? lo + padFor(lo) : base.max);
    const span = hi - lo;
    if (!Number.isFinite(lo) || !Number.isFinite(hi) || !Number.isFinite(span) || !(span > 0)) {
      return base;
    }
    const count = Math.max(2, maxTicks);
    const step = span / (count - 1);
    if (!Number.isFinite(step) || !(step > 0)) return base;
    const eps = step * 1e-9;
    const ticks = [];
    for (let i = 0; i < count; i += 1) {
      const raw = i === 0 ? lo : i === count - 1 ? hi : Math.max(lo, Math.min(hi, lo + step * i));
      const v = Math.abs(raw) < eps ? 0 : raw;
      if (ticks.length === 0 || v > ticks[ticks.length - 1]) ticks.push(v);
    }
    if (ticks.length < 2) return base;
    return { min: lo, max: hi, step, ticks };
  }

  function buildLabelText(val, cat, pct, allPercent, chart, formatTickValue) {
    const parts = [];
    if (chart?.showDataLabelCat && cat) parts.push(String(cat));
    if (chart?.showDataLabels && typeof val === "number" && Number.isFinite(val)) {
      parts.push(formatTickValue(val, allPercent));
    }
    if (chart?.showDataLabelPct && typeof pct === "number" && Number.isFinite(pct)) {
      const pct10 = Math.round(pct * 1000) / 10;
      if (Number.isFinite(pct10)) parts.push(pct10 + "%");
    }
    return parts.join(" ");
  }

  function renderAxisTitles(document, svg, chart, box, colors, kit, leftReserve = 0) {
    if (!chart) return;
    const xTitle = String(chart.xAxisTitle || "").trim();
    const yTitle = String(chart.yAxisTitle || "").trim();
    if (xTitle) {
      svg.appendChild(
        kit.makeSvgEl(
          document,
          "text",
          {
            class: "eo-chart-x-title",
            x: kit.round2(box.left + box.width / 2),
            y: kit.round2(box.top + box.height + 28),
            fill: colors.text,
            "font-size": "9.5",
            "font-weight": "600",
            "font-family": "sans-serif",
            "text-anchor": "middle",
          },
          kit.truncateLabel(xTitle, 32)
        )
      );
    }
    if (yTitle) {
      const gutter = Math.max(0, Number(leftReserve) || 0);
      const tx = kit.round2(gutter + 12);
      const ty = kit.round2(box.top + box.height / 2);
      svg.appendChild(
        kit.makeSvgEl(
          document,
          "text",
          {
            class: "eo-chart-y-title",
            x: tx,
            y: ty,
            transform: `rotate(-90 ${tx} ${ty})`,
            fill: colors.text,
            "font-size": "9.5",
            "font-weight": "600",
            "font-family": "sans-serif",
            "text-anchor": "middle",
          },
          kit.truncateLabel(yTitle, 28)
        )
      );
    }
  }

  function renderDataLabels(document, svg, entries, chart, colors, kit) {
    if (!anyDataLabels(chart) || !Array.isArray(entries)) return;
    for (const entry of entries) {
      const text = buildLabelText(entry.val, entry.cat, entry.pct, entry.allPercent, chart, kit.formatTickValue);
      if (!text) continue;
      svg.appendChild(
        kit.makeSvgEl(
          document,
          "text",
          {
            class: "eo-chart-data-label",
            x: kit.round2(entry.x),
            y: kit.round2(entry.y),
            fill: colors.text,
            "font-size": "8.5",
            "font-family": "sans-serif",
            "text-anchor": entry.anchor || "middle",
          },
          kit.truncateLabel(text, 18)
        )
      );
    }
  }

  host.__EASYOFFICE_SHEET_CHART_FORMAT__ = {
    copyFormat,
    fillDialog,
    readDialog,
    applyFormatToChart,
    anyDataLabels,
    showGridlines,
    resolveScale,
    buildLabelText,
    renderAxisTitles,
    renderDataLabels,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
