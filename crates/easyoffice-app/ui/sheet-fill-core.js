// Worksheet AutoFill engine (PD-206, PD-225): classifies homogeneous runs across formulas, dates,
// linear/geometric number series, localized weekday/month cycles, and zero-padded numeric tokens,
// extending series values and shifting structured table references within hard cell/step bounds.
(function (host) {
  "use strict";

  const MAX_FILL_STEPS = 100000;
  const MAX_FILL_CELLS = 1000000;
  const NUMERIC_RE = /^-?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/;
  const FORECAST_SCALE = 100000;
  const MAX_EXTEND_DIGITS = 15;
  const plainStyle = (style) => host.__EASYOFFICE_SHEET_PASTE_CORE__.plainStyle(style);

  const WEEK_KO = ["일", "월", "화", "수", "목", "금", "토"];
  const MONTH_KO = Array.from({ length: 12 }, (_, i) => i + 1 + "월");
  const LOOP_SERIES = Object.freeze({
    koWeek1: WEEK_KO,
    koWeek2: WEEK_KO.map((d) => d + "요일"),
    koMonth: MONTH_KO,
    enWeek1: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    enWeek2: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    enMonth1: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    enMonth2: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
  });

  // O(1)-lookup reverse index built once for localized cyclic tokens (first series wins on overlap).
  const LOOP_LOOKUP = (() => {
    const map = new Map();
    for (const name of Object.keys(LOOP_SERIES)) {
      const series = LOOP_SERIES[name];
      for (let i = 0; i < series.length; i += 1) {
        if (!map.has(series[i])) map.set(series[i], { name, series, index: i });
      }
    }
    return map;
  })();

  // Single reverse byte scan extracting the trailing decimal digit span (`0`..`9`) without regex allocs.
  function splitTrailingCounter(text) {
    const s = String(text);
    let end = -1;
    for (let i = s.length - 1; i >= 0; i -= 1) {
      const code = s.charCodeAt(i);
      if (code >= 48 && code <= 57) {
        end = i + 1;
        let start = i;
        while (start > 0) {
          const prev = s.charCodeAt(start - 1);
          if (prev < 48 || prev > 57) break;
          start -= 1;
        }
        const raw = s.slice(start, end);
        return {
          raw,
          number: Number(raw),
          before: s.slice(0, start),
          after: s.slice(end),
        };
      }
    }
    return null;
  }

  const isNumberText = (v) => v !== "" && NUMERIC_RE.test(v.trim()) && Number.isFinite(Number(v));

  function classify(entry, isDateCode) {
    if (!entry) return { type: "other" };
    if (entry.formula) return { type: "formula" };
    const v = String(entry.value ?? "");
    const code = entry.style?.numFmt || "";
    if (code !== "@" && entry.t !== "s" && isNumberText(v)) {
      return { type: code && isDateCode(code) ? "date" : "number" };
    }
    const cycleHit = LOOP_LOOKUP.get(v);
    if (cycleHit) return { type: "loop", key: cycleHit.name };
    const counter = splitTrailingCounter(v);
    if (counter && counter.raw.length <= MAX_EXTEND_DIGITS) {
      return { type: "extend", key: counter.before + "\u0000" + counter.after };
    }
    return { type: "other" };
  }

  function partitionRuns(kinds) {
    const runs = [];
    for (let i = 0; i < kinds.length; i += 1) {
      const kind = kinds[i];
      const tail = runs[runs.length - 1];
      if (tail && tail.type === kind.type && tail.key === kind.key) tail.idx.push(i);
      else runs.push({ type: kind.type, key: kind.key, idx: [i] });
    }
    return runs;
  }

  // Single-pass verification of constant difference permitting at most one reflected bounce across 0.
  function constantStepWithBounce(nums) {
    if (nums.length < 2) return null;
    if (nums.length === 2) return nums[1] - nums[0];
    let delta = nums[1] - nums[0];
    let bounced = false;
    for (let i = 2; i < nums.length; i += 1) {
      const cur = nums[i] - nums[i - 1];
      if (cur === delta) continue;
      if (bounced || cur !== -delta) return null;
      delta = cur;
      bounced = true;
    }
    return delta;
  }

  function constantGeometricRatio(nums) {
    if (nums.length < 3 || nums[0] === 0) return null;
    const ratio = nums[1] / nums[0];
    if (!Number.isFinite(ratio)) return null;
    for (let i = 2; i < nums.length; i += 1) {
      if (nums[i - 1] === 0 || nums[i] / nums[i - 1] !== ratio) return null;
    }
    return ratio;
  }

  // Centered OLS linear extrapolation `y(n + k) = meanY + slope * ((n + k) - (n - 1) / 2)`.
  function projectLinear(ys, forward, count) {
    const n = ys.length;
    const center = (n - 1) * 0.5;
    let sumY = 0;
    for (let i = 0; i < n; i += 1) sumY += ys[i];
    const meanY = sumY / n;
    let sxy = 0;
    let sxx = 0;
    for (let i = 0; i < n; i += 1) {
      const dx = i - center;
      sxy += dx * (ys[i] - meanY);
      sxx += dx * dx;
    }
    const slope = sxx === 0 ? (forward ? 1 : -1) : sxy / sxx;
    const out = new Array(count);
    for (let k = 0; k < count; k += 1) {
      const y = meanY + slope * (n + k - center);
      if (!Number.isFinite(y)) return null;
      out[k] = String(Math.round(y * FORECAST_SCALE) / FORECAST_SCALE);
    }
    return out;
  }

  function extendNumbers(cells, len, reverse) {
    const nums = new Array(cells.length);
    for (let i = 0; i < cells.length; i += 1) {
      nums[i] = Number(cells[reverse ? cells.length - 1 - i : i].value);
    }
    const ratio = constantGeometricRatio(nums);
    if (ratio !== null) {
      const out = new Array(len);
      const base = nums[nums.length - 1];
      for (let i = 0; i < len; i += 1) {
        const val = Number((base * ratio ** (i + 1)).toPrecision(15));
        if (!Number.isFinite(val)) return null;
        out[i] = String(val);
      }
      return out;
    }
    return projectLinear(nums, !reverse, len);
  }

  function extendCounters(cells, len, reverse) {
    const parts = new Array(cells.length);
    for (let i = 0; i < cells.length; i += 1) {
      parts[i] = splitTrailingCounter(String(cells[reverse ? cells.length - 1 - i : i].value));
    }
    let step = reverse ? -1 : 1;
    if (parts.length > 1) {
      const delta = constantStepWithBounce(parts.map((p) => p.number));
      if (delta === null) return null;
      step = delta;
    }
    const anchor = parts[parts.length - 1];
    const out = new Array(len);
    for (let i = 1; i <= len; i += 1) {
      const next = Math.abs(anchor.number + step * i);
      if (!Number.isSafeInteger(next)) return null;
      out[i - 1] = anchor.before + String(next).padStart(anchor.raw.length, "0") + anchor.after;
    }
    return out;
  }

  function extendLoops(cells, len, reverse) {
    const texts = new Array(cells.length);
    for (let i = 0; i < cells.length; i += 1) {
      texts[i] = String(cells[i].value);
    }
    const info = LOOP_LOOKUP.get(texts[0]);
    if (!info) return null;
    const series = info.series;
    const size = series.length;
    let step = reverse ? -1 : 1;
    if (texts.length > 1) {
      let wrap = 0;
      const ordinals = new Array(texts.length);
      for (let i = 0; i < texts.length; i += 1) {
        const pos = series.indexOf(texts[i]);
        if (pos === 0 && i > 0) wrap += 1;
        ordinals[i] = pos + wrap * size;
      }
      if (reverse) {
        texts.reverse();
        ordinals.reverse();
      }
      const delta = constantStepWithBounce(ordinals);
      if (delta === null) return null;
      step = delta;
    }
    const tailPos = series.indexOf(texts[texts.length - 1]);
    const out = new Array(len);
    for (let i = 1; i <= len; i += 1) {
      out[i - 1] = series[(((tailPos + step * i) % size) + size) % size];
    }
    return out;
  }

  const SERIES_BUILDERS = {
    date: extendNumbers,
    number: extendNumbers,
    extend: extendCounters,
    loop: extendLoops,
  };

  function resolveSeries(cells, runs, count, reverse, series) {
    const size = cells.length;
    const runOf = new Array(size);
    for (let r = 0; r < runs.length; r += 1) {
      const idx = runs[r].idx;
      for (let j = 0; j < idx.length; j += 1) runOf[idx[j]] = r;
    }
    const srcAt = new Array(count);
    const runAt = new Array(count);
    const ordAt = new Array(count);
    const taken = new Array(runs.length).fill(0);
    for (let k = 0; k < count; k += 1) {
      const src = reverse ? size - 1 - (k % size) : k % size;
      const rIdx = runOf[src];
      srcAt[k] = src;
      runAt[k] = rIdx;
      ordAt[k] = taken[rIdx];
      taken[rIdx] += 1;
    }
    const generated = runs.map((run, rIdx) => {
      const fn = series ? SERIES_BUILDERS[run.type] : null;
      return fn && taken[rIdx] > 0 ? fn(run.idx.map((i) => cells[i]), taken[rIdx], reverse) : null;
    });
    const out = new Array(count);
    for (let k = 0; k < count; k += 1) {
      const seq = generated[runAt[k]];
      out[k] = { src: srcAt[k], value: seq ? seq[ordAt[k]] : null };
    }
    return out;
  }

  // ---- Structured reference column specifier shifting (ECMA-376 / [MS-XLSX] §2.2.2) ----
  const ESCAPABLE = "[]#'@";
  const MAX_GROUP_DEPTH = 4;
  const NAME_CHAR = /[\p{L}\p{N}_.\\]/u;

  function groupEnd(text, open) {
    let depth = 0;
    for (let i = open; i < text.length; i += 1) {
      const c = text[i];
      if (c === "'" && i + 1 < text.length && ESCAPABLE.includes(text[i + 1])) i += 1;
      else if (c === "[") {
        depth += 1;
        if (depth > MAX_GROUP_DEPTH) return -1;
      } else if (c === "]") {
        depth -= 1;
        if (depth === 0) return i + 1;
        if (depth < 0) return -1;
      }
    }
    return -1;
  }

  const unescapeName = (raw) => raw.replace(/'([[\]#'@])/g, "$1");
  const escapeName = (name) => name.replace(/(['[\]#])/g, "'$1").replace(/^@/, "'@");
  const needsBrackets = (name) => /[\x00-\x1f\x7f!-/:-@[-^`{-~]/.test(name);
  const written = (name, bracketed) => (bracketed || needsBrackets(name) ? "[" + escapeName(name) + "]" : escapeName(name));

  function splitElements(inner) {
    const parts = [];
    let depth = 0;
    let from = 0;
    for (let i = 0; i < inner.length; i += 1) {
      const c = inner[i];
      if (c === "'" && ESCAPABLE.includes(inner[i + 1] || "")) i += 1;
      else if (c === "[") depth += 1;
      else if (c === "]") depth -= 1;
      else if (c === "," && depth === 0) {
        parts.push(inner.slice(from, i));
        from = i + 1;
      }
    }
    parts.push(inner.slice(from));
    return parts;
  }

  function mapColumnElement(text, rename) {
    const t = text.trim();
    const end = groupEnd(t, 0);
    if (!t.startsWith("[") || end < 0) return null;
    const first = rename(unescapeName(t.slice(1, end - 1)));
    if (first === null) return null;
    if (end === t.length) return "[" + escapeName(first) + "]";
    if (t[end] !== ":" || !t.slice(end + 1).startsWith("[")) return null;
    const second = rename(unescapeName(t.slice(end + 2, t.length - 1)));
    return second === null ? null : "[" + escapeName(first) + "]:[" + escapeName(second) + "]";
  }

  function mapGroup(group, rename) {
    const inner = group.slice(1, -1);
    const s = inner.trimStart();
    if (s === "" || s.startsWith("#")) return group;
    if (s.startsWith("@")) {
      const rest = s.slice(1);
      if (rest.trim() === "") return group;
      if (rest.trimStart().startsWith("[")) {
        const mapped = mapColumnElement(rest, rename);
        return mapped === null ? null : "[@" + mapped + "]";
      }
      const name = rename(unescapeName(rest));
      return name === null ? null : "[@" + written(name, false) + "]";
    }
    if (s.startsWith("[")) {
      const parts = [];
      for (const part of splitElements(inner)) {
        const trimmed = part.trim();
        const mapped = trimmed.startsWith("[#") ? trimmed : mapColumnElement(trimmed, rename);
        if (mapped === null) return null;
        parts.push(mapped);
      }
      return "[" + parts.join(",") + "]";
    }
    const name = rename(unescapeName(inner));
    return name === null ? null : "[" + written(name, false) + "]";
  }

  function quotedEnd(text, i) {
    for (let j = i + 1; j < text.length; j += 1) {
      if (text[j] !== text[i]) continue;
      if (text[j + 1] !== text[i]) return j;
      j += 1;
    }
    return text.length - 1;
  }

  function shiftStructured(formula, delta, tableFor) {
    if (!formula.includes("[") || delta === 0) return formula;
    let out = "";
    let copied = 0;
    let nameStart = 0;
    for (let i = 0; i < formula.length; i += 1) {
      const c = formula[i];
      if (c === '"' || c === "'") {
        i = quotedEnd(formula, i);
        continue;
      }
      if (c !== "[") {
        if (!(i > 0 && NAME_CHAR.test(formula[i - 1]))) nameStart = i;
        continue;
      }
      const qualified = i > 0 && NAME_CHAR.test(formula[i - 1]);
      const next = formula.slice(i + 1).trimStart()[0];
      if (!qualified && (next === undefined || !"@#[".includes(next))) continue;
      const end = groupEnd(formula, i);
      if (end < 0) continue;
      const start = qualified ? nameStart : i;
      const open = i;
      const table = tableFor(qualified ? formula.slice(start, i) : null);
      i = end - 1;
      if (!table) continue;
      const rename = (name) => {
        const lower = name.toLowerCase();
        const at = table.columns.findIndex((col) => col.toLowerCase() === lower);
        return at < 0 || at + delta < 0 || at + delta >= table.columns.length ? null : table.columns[at + delta];
      };
      const mapped = mapGroup(formula.slice(open, end), rename);
      out += formula.slice(copied, mapped === null ? start : open) + (mapped === null ? "#REF!" : mapped);
      copied = end;
    }
    return out + formula.slice(copied);
  }

  function planFill(opts) {
    const { source: s, direction, count, cellAt, mode = "auto", shiftFormula, refOf, tableFor } = opts;
    const adjustColumns = Boolean(tableFor) && (direction === "right" || direction === "left" ? mode !== "copy" : mode === "toggle");
    const isDateCode = (code) => host.__EASYOFFICE_SHEET_NUMFMT__?.patternKind(code) === "date";
    const vertical = direction === "down" || direction === "up";
    const reverse = direction === "up" || direction === "left";
    const lineCount = vertical ? s.c2 - s.c1 + 1 : s.r2 - s.r1 + 1;
    const size = vertical ? s.r2 - s.r1 + 1 : s.c2 - s.c1 + 1;
    if (count < 1) return { edits: [], applyType: "copy" };
    if (count > MAX_FILL_STEPS || count * lineCount > MAX_FILL_CELLS) return { refused: "limit" };

    const lines = new Array(lineCount);
    const sources = new Array(lineCount);
    let anySeries = false;
    let onlySingleScalar = true;

    for (let line = 0; line < lineCount; line += 1) {
      const cells = new Array(size);
      const kinds = new Array(size);
      for (let i = 0; i < size; i += 1) {
        const r = vertical ? s.r1 + i : s.r1 + line;
        const c = vertical ? s.c1 + line : s.c1 + i;
        const entry = cellAt(r, c);
        cells[i] = entry;
        kinds[i] = classify(entry, isDateCode);
      }
      const runs = partitionRuns(kinds);
      sources[line] = cells;
      lines[line] = runs;
      if (runs.some((run) => run.type !== "other" && run.type !== "formula")) anySeries = true;
      if (!(runs.length === 1 && runs[0].type === "number" && runs[0].idx.length === 1)) {
        onlySingleScalar = false;
      }
    }

    const preferred = anySeries && !onlySingleScalar ? "series" : "copy";
    const wanted = mode === "copy" ? "copy" : mode === "toggle" ? (preferred === "copy" ? "series" : "copy") : preferred;
    const applyType = anySeries ? wanted : "copy";
    const edits = [];

    for (let line = 0; line < lineCount; line += 1) {
      const steps = resolveSeries(sources[line], lines[line], count, reverse, applyType === "series");
      for (let k = 0; k < steps.length; k += 1) {
        const step = steps[k];
        const fromRow = vertical ? s.r1 + step.src : s.r1 + line;
        const fromCol = vertical ? s.c1 + line : s.c1 + step.src;
        const away = k + 1;
        const row = vertical ? (reverse ? s.r1 - away : s.r2 + away) : fromRow;
        const col = vertical ? fromCol : reverse ? s.c1 - away : s.c2 + away;
        const from = sources[line][step.src];
        const edit = {
          ref: refOf(row, col),
          value: "",
          formula: "",
          style: plainStyle(from?.style),
          link: from?.link ?? null,
          ph: null,
        };
        if (from?.formula) {
          edit.formula = shiftFormula(from.formula, row - fromRow, col - fromCol);
          if (adjustColumns) {
            edit.formula = shiftStructured(edit.formula, vertical ? row - fromRow : col - fromCol, (name) => tableFor(name, fromRow, fromCol));
          }
        } else {
          edit.value = step.value ?? String(from?.value ?? "");
          if (from?.t) edit.t = from.t;
          if (edit.value && edit.value === from?.value && from?.ph && from.ph.b === edit.value) edit.ph = from.ph;
        }
        edits.push(edit);
      }
    }
    return { edits, applyType };
  }

  // Contiguous neighbor-column end row calculation for double-click auto-fill, clipped against occupied destination cells.
  function detectFillEnd(source, hasContent, maxRow, maxCol) {
    const { r2, c1, c2 } = source;
    const first = r2 + 1;
    if (first > maxRow) return null;
    let guideCol = 0;
    if (c1 - 1 >= 1 && hasContent(first, c1 - 1)) guideCol = c1 - 1;
    else if (c2 + 1 <= maxCol && hasContent(first, c2 + 1)) guideCol = c2 + 1;
    if (guideCol === 0) return null;
    let end = first;
    while (end < maxRow && hasContent(end + 1, guideCol)) {
      end += 1;
      if (end - r2 > MAX_FILL_STEPS) return { refused: "limit" };
    }
    for (let r = first; r <= end; r += 1) {
      for (let c = c1; c <= c2; c += 1) {
        if (hasContent(r, c)) return r > first ? { end: r - 1 } : null;
      }
    }
    return { end };
  }

  host.__EASYOFFICE_SHEET_FILL_CORE__ = {
    MAX_FILL_STEPS,
    MAX_FILL_CELLS,
    LOOP_SERIES,
    classify,
    planFill,
    shiftStructured,
    detectFillEnd,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
