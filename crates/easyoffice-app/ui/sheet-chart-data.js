// 참조 구현 (reference implementation): rhwp `src/ole_chart/svg_renderer.rs` lines 39-296 (MIT, Copyright (c) 2025-2026
// Edward Kim; see `THIRD_PARTY_NOTICES.md`) for category/axis tick formatting, combined with Paul Heckbert's
// Nice Numbers scale algorithm (Graphics Gems, 1990). Data extraction and axis scale helpers for `sheet-chart-svg.js`.

(function (host) {
  "use strict";

  const CHART_PALETTE = Object.freeze(["#4472c4", "#ed7d31", "#a5a5a5", "#ffc000", "#5b9bd5", "#70ad47"]);
  const CHART_TYPE_LABELS = Object.freeze({
    column: "묶은 세로 막대형",
    bar: "묶은 가로 막대형",
    line: "꺾은선형",
    pie: "원형",
    scatter: "분산형",
    doughnut: "도넛형",
    radar: "방사형",
    bubble: "거품형",
    stock: "주식형",
    combo: "콤보",
  });
  // The kinds whose categories are X values: scatter and the bubble chart.
  const usesX = (chartType) => chartType === "scatter" || chartType === "bubble";
  // The kinds drawn inside one round plot with no axes of the rectangle kind: no room for an axis label row.
  const isRoundKind = (chartType) => chartType === "pie" || chartType === "doughnut" || chartType === "radar";
  const MAX_CHART_SERIES = 32;
  const MAX_SERIES_POINTS = 2048;

  const PLAIN_NUM_RE = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/;
  const PCT_NUM_RE = /^([+-]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?|[+-]?\.\d+)\s*%$/;
  const GROUPED_NUM_RE = /^[+-]?\d{1,3}(?:,\d{3})+(?:\.\d+)?$/;
  const CURRENCY_NUM_RE = /^([+-]?)\s*(?:NT\$|HK\$|R\$|[₩$€£¥₽₫])\s*([+-]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)$/;
  const PAREN_NEG_RE = /^\(\s*(?:NT\$|HK\$|R\$|[₩$€£¥₽₫])?\s*((?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?)\s*\)$/;

  const round2 = (n) => {
    const num = Number(n);
    if (!Number.isFinite(num)) return 0;
    const scaled = Math.round(num * 100) / 100;
    return Number.isFinite(scaled) ? scaled : 0;
  };

  function parseCellNumber(entry) {
    if (!entry || entry.t === "s" || entry.style?.numFmt === "@") return null;
    const raw = String(entry.value ?? "").trim();
    if (!raw || raw.startsWith("#")) return null;
    const fmtPct = Boolean(entry.style?.numFmt && String(entry.style.numFmt).includes("%"));
    if (PLAIN_NUM_RE.test(raw)) {
      const n = Number(raw);
      return Number.isFinite(n) ? { value: n, percent: fmtPct } : null;
    }
    const pct = PCT_NUM_RE.exec(raw);
    if (pct) {
      const n = Number(pct[1].replaceAll(",", "")) / 100;
      return Number.isFinite(n) ? { value: n, percent: true } : null;
    }
    if (GROUPED_NUM_RE.test(raw)) {
      const n = Number(raw.replaceAll(",", ""));
      return Number.isFinite(n) ? { value: n, percent: fmtPct } : null;
    }
    const cur = CURRENCY_NUM_RE.exec(raw);
    if (cur) {
      const neg = cur[1] === "-" || cur[2].startsWith("-");
      const mag = Number(cur[2].replace(/^[+-]/, "").replaceAll(",", ""));
      return Number.isFinite(mag) ? { value: neg ? -mag : mag, percent: false } : null;
    }
    const paren = PAREN_NEG_RE.exec(raw);
    if (paren) {
      const mag = Number(paren[1].replaceAll(",", ""));
      return Number.isFinite(mag) ? { value: -mag, percent: false } : null;
    }
    return null;
  }

  function formatCellLabel(entry) {
    if (!entry) return "";
    const raw = String(entry.value ?? "").trim();
    if (!raw) return "";
    const nf = entry.style?.numFmt;
    if (nf && entry.t !== "s" && nf !== "@") {
      const shown = host.__EASYOFFICE_SHEET_NUMFMT_DISPLAY__?.shown?.(nf, raw, entry.t);
      if (shown?.t) return shown.t;
    }
    return raw;
  }

  function resolveSheetMap(sheetDataStore, sheetName) {
    if (!sheetDataStore || !sheetName) return {};
    if (Object.prototype.hasOwnProperty.call(sheetDataStore, sheetName)) return sheetDataStore[sheetName] || {};
    const target = String(sheetName).toLowerCase();
    for (const key of Object.keys(sheetDataStore)) {
      if (key.toLowerCase() === target) return sheetDataStore[key] || {};
    }
    return {};
  }

  function parseSheetRangeRef(refText, defaultSheet) {
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const text = String(refText ?? "").trim().replace(/^=/, "");
    if (!text || !refs) return null;
    let sheet = defaultSheet || "Sheet1";
    let rest = text;
    if (text.startsWith("'")) {
      let i = 1;
      let name = "";
      for (;;) {
        const q = text.indexOf("'", i);
        if (q < 0) return null;
        name += text.slice(i, q);
        if (text[q + 1] === "'") {
          name += "'";
          i = q + 2;
        } else {
          if (text[q + 1] !== "!") return null;
          sheet = name;
          rest = text.slice(q + 2);
          break;
        }
      }
    } else {
      const bang = text.indexOf("!");
      if (bang > 0) {
        sheet = text.slice(0, bang).trim();
        rest = text.slice(bang + 1);
      }
    }
    const parts = rest.replaceAll("$", "").split(":");
    if (parts.length > 2) return null;
    const p = refs.parseRef(parts[0]);
    const q = refs.parseRef(parts[1] ?? parts[0]);
    if (p && q) {
      return {
        sheet,
        r1: Math.min(p.row, q.row),
        c1: Math.min(p.col, q.col),
        r2: Math.max(p.row, q.row),
        c2: Math.max(p.col, q.col),
      };
    }
    const def = host.__EASYOFFICE_SHEET_NAMES__?.find?.(text, defaultSheet);
    if (def?.refersTo && def.refersTo !== refText) return parseSheetRangeRef(def.refersTo, defaultSheet);
    return null;
  }

  function formatAbsRange(sheet, r1, c1, r2, c2) {
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const quote = host.__EASYOFFICE_SHEET_UTILS__.quoteFormulaSheetName;
    const a = "$" + refs.colName(c1) + "$" + r1;
    const b = r1 === r2 && c1 === c2 ? "" : ":$" + refs.colName(c2) + "$" + r2;
    return quote(sheet) + "!" + a + b;
  }

  function inspectMatrixLayout(box, swapped, map, isScatter) {
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const nMajor = swapped ? box.c2 - box.c1 + 1 : box.r2 - box.r1 + 1;
    const nMinor = swapped ? box.r2 - box.r1 + 1 : box.c2 - box.c1 + 1;
    const at = (maj, min) => {
      const r = swapped ? box.r1 + min : box.r1 + maj;
      const c = swapped ? box.c1 + maj : box.c1 + min;
      return map[refs.refOf(r, c)];
    };
    const cornerText = formatCellLabel(at(0, 0)).trim();
    const cornerBlank = cornerText === "";
    if (isScatter) {
      const hasCatAxis = nMinor >= 2;
      let firstMajorText = false;
      const scanMin = Math.min(nMinor - 1, MAX_CHART_SERIES);
      for (let m = 0; m <= scanMin; m += 1) {
        const e = at(0, m);
        if (formatCellLabel(e) !== "" && parseCellNumber(e) === null) {
          firstMajorText = true;
          break;
        }
      }
      const hasSeriesHeader = nMajor >= 2 && (firstMajorText || (hasCatAxis && cornerBlank));
      return { nMajor, nMinor, at, hasCatAxis, hasSeriesHeader };
    }
    let firstMinorText = false;
    const scanMaj = Math.min(nMajor - 1, 64);
    for (let j = nMajor >= 2 ? 1 : 0; j <= scanMaj; j += 1) {
      const e = at(j, 0);
      if (formatCellLabel(e) !== "" && parseCellNumber(e) === null) {
        firstMinorText = true;
        break;
      }
    }
    const hasCatAxis = nMinor >= 2 && (firstMinorText || (cornerBlank && nMajor >= 2));
    let firstMajorText = false;
    const startMin = hasCatAxis ? 1 : 0;
    const scanMin = Math.min(nMinor - 1, startMin + MAX_CHART_SERIES - 1);
    for (let m = startMin; m <= scanMin; m += 1) {
      const e = at(0, m);
      if (formatCellLabel(e) !== "" && parseCellNumber(e) === null) {
        firstMajorText = true;
        break;
      }
    }
    const hasSeriesHeader = nMajor >= 2 && (firstMajorText || (hasCatAxis && cornerBlank));
    return { nMajor, nMinor, at, hasCatAxis, hasSeriesHeader };
  }

  function deriveChartSeries(chart, defaultSheet, sheetDataStore) {
    const box = parseSheetRangeRef(chart.dataRange, defaultSheet);
    if (!box) return [];
    const map = resolveSheetMap(sheetDataStore, box.sheet);
    const swapped = chart.switchRowCol === true;
    const isScatter = usesX(chart.chartType);
    const { nMajor, nMinor, at, hasCatAxis, hasSeriesHeader } = inspectMatrixLayout(box, swapped, map, isScatter);
    const startMaj = hasSeriesHeader ? 1 : 0;
    const endMaj = Math.min(nMajor - 1, startMaj + MAX_SERIES_POINTS - 1);
    if (endMaj < startMaj) return [];
    const startMin = hasCatAxis ? 1 : 0;
    const endMin = Math.min(nMinor - 1, startMin + MAX_CHART_SERIES - 1);
    if (endMin < startMin) return [];

    const rangeForTrack = (minIdx, maj0, maj1) =>
      swapped
        ? formatAbsRange(box.sheet, box.r1 + minIdx, box.c1 + maj0, box.r1 + minIdx, box.c1 + maj1)
        : formatAbsRange(box.sheet, box.r1 + maj0, box.c1 + minIdx, box.r1 + maj1, box.c1 + minIdx);

    const categoriesRef = hasCatAxis ? rangeForTrack(0, startMaj, endMaj) : "";
    const out = [];
    for (let m = startMin; m <= endMin; m += 1) {
      const idx = m - startMin;
      const headLabel = hasSeriesHeader ? formatCellLabel(at(0, m)) : "";
      const item = {
        name: headLabel || "계열 " + (idx + 1),
        valuesRef: rangeForTrack(m, startMaj, endMaj),
      };
      if (hasSeriesHeader) item.nameRef = rangeForTrack(m, 0, 0);
      if (categoriesRef) item.categoriesRef = categoriesRef;
      out.push(item);
    }
    return out;
  }

  function readCellsInBox(box, sheetDataStore) {
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const map = resolveSheetMap(sheetDataStore, box.sheet);
    const cells = [];
    for (let r = box.r1; r <= box.r2 && cells.length < MAX_SERIES_POINTS; r += 1) {
      for (let c = box.c1; c <= box.c2 && cells.length < MAX_SERIES_POINTS; c += 1) {
        cells.push(map[refs.refOf(r, c)]);
      }
    }
    return cells;
  }

  function extractFromExplicitSeries(chart, defaultSheet, sheetDataStore) {
    const isScatter = usesX(chart.chartType);
    const seriesList = chart.series.slice(0, MAX_CHART_SERIES);
    const parsedSeries = [];
    let maxPoints = 0;
    let totalFinite = 0;
    let pctCount = 0;
    for (let i = 0; i < seriesList.length; i += 1) {
      const s = seriesList[i];
      let name = String(s.name || "").trim();
      if (s.nameRef) {
        const nb = parseSheetRangeRef(s.nameRef, defaultSheet);
        if (nb) {
          const liveName = formatCellLabel(readCellsInBox(nb, sheetDataStore)[0]);
          if (liveName) name = liveName;
        }
      }
      if (!name) name = "계열 " + (i + 1);
      const vb = s.valuesRef ? parseSheetRangeRef(s.valuesRef, defaultSheet) : null;
      const entries = vb ? readCellsInBox(vb, sheetDataStore) : [];
      const values = entries.map((entry) => {
        const num = parseCellNumber(entry);
        if (!num) return null;
        totalFinite += 1;
        if (num.percent) pctCount += 1;
        return num.value;
      });
      if (values.length > maxPoints) maxPoints = values.length;
      parsedSeries.push({ name, values });
    }
    const catRef = seriesList.find((s) => s.categoriesRef)?.categoriesRef || "";
    const cb = catRef ? parseSheetRangeRef(catRef, defaultSheet) : null;
    const catEntries = cb ? readCellsInBox(cb, sheetDataStore) : [];
    const count = Math.max(maxPoints, catEntries.length);
    const categories = [];
    const xValues = [];
    for (let k = 0; k < count; k += 1) {
      const entry = catEntries[k];
      categories.push(formatCellLabel(entry) || String(k + 1));
      if (isScatter) {
        const nx = parseCellNumber(entry);
        xValues.push(nx ? nx.value : k + 1);
      }
    }
    return {
      categories,
      xValues,
      series: parsedSeries,
      allPercent: totalFinite > 0 && pctCount === totalFinite,
    };
  }

  function extractChartDataset(chart, defaultSheet, sheetDataStore) {
    if (Array.isArray(chart?.series) && chart.series.length > 0) {
      return extractFromExplicitSeries(chart, defaultSheet, sheetDataStore);
    }
    const box = parseSheetRangeRef(chart?.dataRange, defaultSheet);
    if (!box) return { categories: [], xValues: [], series: [], allPercent: false };
    const map = resolveSheetMap(sheetDataStore, box.sheet);
    const swapped = chart?.switchRowCol === true;
    const isScatter = usesX(chart?.chartType);
    const { nMajor, nMinor, at, hasCatAxis, hasSeriesHeader } = inspectMatrixLayout(box, swapped, map, isScatter);
    const startMaj = hasSeriesHeader ? 1 : 0;
    const endMaj = Math.min(nMajor - 1, startMaj + MAX_SERIES_POINTS - 1);
    const startMin = hasCatAxis ? 1 : 0;
    const endMin = Math.min(nMinor - 1, startMin + MAX_CHART_SERIES - 1);
    if (endMaj < startMaj || endMin < startMin) {
      return { categories: [], xValues: [], series: [], allPercent: false };
    }
    const categories = [];
    const xValues = [];
    for (let j = startMaj; j <= endMaj; j += 1) {
      const idx = j - startMaj;
      if (hasCatAxis) {
        const e = at(j, 0);
        categories.push(formatCellLabel(e) || String(idx + 1));
        if (isScatter) {
          const nx = parseCellNumber(e);
          xValues.push(nx ? nx.value : idx + 1);
        }
      } else {
        categories.push(String(idx + 1));
        if (isScatter) xValues.push(idx + 1);
      }
    }
    const series = [];
    let totalFinite = 0;
    let pctCount = 0;
    for (let m = startMin; m <= endMin; m += 1) {
      const sIdx = m - startMin;
      const name = (hasSeriesHeader ? formatCellLabel(at(0, m)) : "") || "계열 " + (sIdx + 1);
      const values = [];
      for (let j = startMaj; j <= endMaj; j += 1) {
        const num = parseCellNumber(at(j, m));
        if (num) {
          totalFinite += 1;
          if (num.percent) pctCount += 1;
          values.push(num.value);
        } else {
          values.push(null);
        }
      }
      series.push({ name, values });
    }
    return {
      categories,
      xValues,
      series,
      allPercent: totalFinite > 0 && pctCount === totalFinite,
    };
  }

  function niceNum(range, round) {
    if (!(range > 0) || !Number.isFinite(range)) return 1;
    const exp = Math.floor(Math.log10(range));
    const pow10 = 10 ** exp;
    if (!(pow10 > 0) || !Number.isFinite(pow10)) return range;
    const f = range / pow10;
    let nf;
    if (round) {
      if (f < 1.5) nf = 1;
      else if (f < 3) nf = 2;
      else if (f < 7) nf = 5;
      else nf = 10;
    } else if (f <= 1) nf = 1;
    else if (f <= 2) nf = 2;
    else if (f <= 5) nf = 5;
    else nf = 10;
    const out = nf * pow10;
    return Number.isFinite(out) && out > 0 ? out : range;
  }

  function defaultScale() {
    return { min: 0, max: 1, step: 0.25, ticks: [0, 0.25, 0.5, 0.75, 1] };
  }

  function linearScale(lo, hi, targetTicks) {
    const span = hi - lo;
    if (!Number.isFinite(lo) || !Number.isFinite(hi) || !Number.isFinite(span) || !(span > 0)) return null;
    const n = Math.max(2, targetTicks);
    const step = span / (n - 1);
    if (!Number.isFinite(step) || !(step > 0)) return null;
    const eps = step * 1e-9;
    const ticks = [];
    for (let i = 0; i < n; i += 1) {
      const t = i === 0 ? lo : i === n - 1 ? hi : Math.max(lo, Math.min(hi, lo + step * i));
      const v = Math.abs(t) < eps ? 0 : t;
      if (ticks.length === 0 || v > ticks[ticks.length - 1]) ticks.push(v);
    }
    return ticks.length >= 2 ? { min: lo, max: hi, step, ticks } : null;
  }

  function buildNiceScale(rawMin, rawMax, includeZero, targetTicks = 5) {
    let lo = Number.isFinite(rawMin) ? rawMin : 0;
    let hi = Number.isFinite(rawMax) ? rawMax : 1;
    if (lo > hi) [lo, hi] = [hi, lo];
    if (includeZero) {
      if (lo > 0) lo = 0;
      if (hi < 0) hi = 0;
    }
    if (lo === hi) {
      if (lo === 0) hi = 1;
      else {
        const pad = Math.abs(lo) * 0.2 || 1;
        const nextLo = includeZero && lo > 0 ? 0 : lo - pad;
        const nextHi = includeZero && hi < 0 ? 0 : hi + pad;
        if (Number.isFinite(nextLo) && Number.isFinite(nextHi) && Number.isFinite(nextHi - nextLo) && nextHi > nextLo) {
          lo = nextLo;
          hi = nextHi;
        } else {
          return defaultScale();
        }
      }
    }
    if (!Number.isFinite(hi - lo) || !(hi > lo)) return defaultScale();
    const span = niceNum(hi - lo, false);
    const step = niceNum(span / Math.max(2, targetTicks - 1), true);
    const niceMin = Math.floor(lo / step + 1e-9) * step;
    const niceMax = Math.ceil(hi / step - 1e-9) * step;
    const niceSpan = niceMax - niceMin;
    if (
      !Number.isFinite(step) ||
      !(step > 0) ||
      !Number.isFinite(niceMin) ||
      !Number.isFinite(niceMax) ||
      !Number.isFinite(niceSpan) ||
      !(niceSpan > 0) ||
      !(niceMin + step > niceMin && niceMax - step < niceMax)
    ) {
      return linearScale(lo, hi, targetTicks) || defaultScale();
    }
    const count = Math.min(16, Math.max(1, Math.round(niceSpan / step)));
    const keepExact = Math.max(Math.abs(niceMin), Math.abs(niceMax)) > step * 1e10;
    const ticks = [];
    for (let i = 0; i <= count; i += 1) {
      const raw = i === 0 ? niceMin : i === count ? niceMax : Math.max(niceMin, Math.min(niceMax, niceMin + i * step));
      const v = Math.abs(raw) < step * 1e-9 ? 0 : keepExact ? raw : Number(raw.toPrecision(12));
      if (!Number.isFinite(v) || (ticks.length > 0 && v <= ticks[ticks.length - 1])) {
        return linearScale(lo, hi, targetTicks) || defaultScale();
      }
      ticks.push(v);
    }
    const outMin = ticks[0];
    const outMax = ticks[ticks.length - 1];
    if (ticks.length < 2 || !Number.isFinite(outMax - outMin) || !(outMax > outMin)) {
      return linearScale(lo, hi, targetTicks) || defaultScale();
    }
    return { min: outMin, max: outMax, step, ticks };
  }

  function formatTickValue(val, asPercent) {
    if (!Number.isFinite(val)) return "0";
    if (asPercent) {
      const scaled = val * 100;
      if (!Number.isFinite(scaled)) return String(Number(val.toPrecision(6))) + "×100%";
      const p = Number(scaled.toPrecision(10));
      return p + "%";
    }
    if (Math.abs(val) >= 1000 && Math.abs(val) < 1e15 && Math.abs(val - Math.round(val)) < 1e-9) {
      return Math.round(val).toLocaleString("en-US");
    }
    return String(Number(val.toPrecision(10)));
  }

  function truncateLabel(text, maxChars) {
    const chars = Array.from(String(text ?? ""));
    return chars.length > maxChars ? chars.slice(0, Math.max(1, maxChars - 1)).join("") + "…" : chars.join("");
  }

  function seriesColor(idx) {
    const theme = host.__EASYOFFICE_SHEET_TABLE_STYLE__?.themeColors?.();
    if (Array.isArray(theme) && theme.length >= 10) {
      const hex = theme[4 + (idx % 6)];
      if (typeof hex === "string" && /^[0-9a-f]{6}$/i.test(hex)) return "#" + hex.toLowerCase();
    }
    return CHART_PALETTE[idx % CHART_PALETTE.length];
  }

  function seriesExtent(seriesList) {
    let min = Infinity;
    let max = -Infinity;
    let count = 0;
    for (const s of seriesList) {
      for (const v of s.values) {
        if (typeof v === "number" && Number.isFinite(v)) {
          if (v < min) min = v;
          if (v > max) max = v;
          count += 1;
        }
      }
    }
    return count > 0 ? { min, max, count } : null;
  }

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const normRatio = (v, min, span) => {
    if (!Number.isFinite(v) || !Number.isFinite(min) || !Number.isFinite(span) || !(span > 0)) return 0;
    const r = (v - min) / span;
    return Number.isNaN(r) ? 0 : clamp(r, 0, 1);
  };

  host.__EASYOFFICE_SHEET_CHART_DATA__ = {
    CHART_PALETTE,
    CHART_TYPE_LABELS,
    usesX,
    isRoundKind,
    MAX_CHART_SERIES,
    MAX_SERIES_POINTS,
    round2,
    parseCellNumber,
    formatCellLabel,
    resolveSheetMap,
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
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
