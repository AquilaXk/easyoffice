// OOXML SpreadsheetML number format presets, category classification, and single-pass
// section tokenizer / decimal precision planner (ECMA-376 Part 1 §18.8.30 / §18.8.31).
(function (host) {
  "use strict";

  const MAX_DECIMALS = 30;
  const MAX_CODE_BYTES = 255;
  const MAX_CODES = 512;
  const DEFAULT_CURRENCY = "₩";
  const CURRENCY_SYMBOLS = ["₩", "$", "¥", "€", "₽", "₫", "NT$", "HK$", "R$", "Rp", "zł", "﷼"];

  const isDefaultFormat = (code) => !code || String(code).trim().toLowerCase() === "general";
  const isTextFormat = (code) => String(code || "").trim() === "@";
  const getDecimalString = (length) => "0".repeat(Math.min(Math.max(0, Number(length) || 0), MAX_DECIMALS));

  // Tokenizes a format string into sections (split on unquoted/unbracketed `;`) where each
  // token is `{ lit: boolean, text: string }` (`"..."`, `[...]`, `\x` are literal; unquoted syntax is not).
  function splitSectionTokens(code) {
    const s = String(code ?? "");
    const sections = [[]];
    let cur = sections[0];
    let rawFrom = 0;

    const flushSyntax = (end) => {
      if (end > rawFrom) cur.push({ lit: false, text: s.slice(rawFrom, end) });
    };

    for (let i = 0; i < s.length; i += 1) {
      const ch = s[i];
      if (ch === '"') {
        flushSyntax(i);
        const start = i;
        i += 1;
        while (i < s.length && s[i] !== '"') i += 1;
        if (i < s.length) i += 1;
        cur.push({ lit: true, text: s.slice(start, i) });
        rawFrom = i;
        i -= 1;
      } else if (ch === "[") {
        flushSyntax(i);
        const start = i;
        i += 1;
        while (i < s.length && s[i] !== "]") i += 1;
        if (i < s.length) i += 1;
        cur.push({ lit: true, text: s.slice(start, i) });
        rawFrom = i;
        i -= 1;
      } else if (ch === "\\") {
        flushSyntax(i);
        const end = Math.min(s.length, i + 2);
        cur.push({ lit: true, text: s.slice(i, end) });
        rawFrom = end;
        i = end - 1;
      } else if (ch === ";") {
        flushSyntax(i);
        cur = [];
        sections.push(cur);
        rawFrom = i + 1;
      }
    }
    flushSyntax(s.length);
    return sections;
  }

  function rewriteSectionDecimals(tokens, decimalLength) {
    const n = Math.min(Math.max(0, Number(decimalLength) || 0), MAX_DECIMALS);
    const tail = (n > 0 ? "." : "") + getDecimalString(n);
    const hasDot = tokens.some((tok) => !tok.lit && tok.text.includes("."));
    let out = "";
    if (hasDot) {
      for (let i = 0; i < tokens.length; i += 1) {
        const tok = tokens[i];
        out += tok.lit ? tok.text : tok.text.replace(/\.0*/g, tail);
      }
      return out;
    }
    let inserted = false;
    for (let i = 0; i < tokens.length; i += 1) {
      const tok = tokens[i];
      if (!inserted && !tok.lit) {
        const replaced = tok.text.replace(/0+/, (m) => m + tail);
        if (replaced !== tok.text) {
          inserted = true;
          out += replaced;
          continue;
        }
      }
      out += tok.text;
    }
    return out;
  }

  function setPatternDecimal(patterns, decimalLength) {
    const sections = splitSectionTokens(patterns);
    const out = new Array(sections.length);
    for (let i = 0; i < sections.length; i += 1) {
      out[i] = rewriteSectionDecimals(sections[i], decimalLength);
    }
    return out.join(";");
  }

  function isPatternHasDecimal(pattern) {
    const sections = splitSectionTokens(pattern);
    for (let s = 0; s < sections.length; s += 1) {
      for (let i = 0; i < sections[s].length; i += 1) {
        const tok = sections[s][i];
        if (!tok.lit && (tok.text.includes(".") || tok.text.includes("0"))) return true;
      }
    }
    return false;
  }

  function decimalsOf(pattern, fallback = 0) {
    if (!pattern) return fallback;
    const first = splitSectionTokens(pattern)[0];
    let syntax = "";
    for (let i = 0; i < first.length; i += 1) {
      if (!first[i].lit) syntax += first[i].text;
    }
    const m = /\.([0#?]*)/.exec(syntax);
    return m ? m[1].length : fallback;
  }

  const NUMBER_RE = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/;
  const isNumberText = (raw) => NUMBER_RE.test(String(raw ?? "").trim());
  const isScientificText = (raw) => isNumberText(raw) && /e/i.test(String(raw));

  function scientificFormat(raw) {
    const text = String(raw);
    const e = text.search(/e/i);
    const dot = text.indexOf(".");
    const len = e > -1 && dot > -1 ? e - dot - 1 : 0;
    return `0.${"0".repeat(Math.max(2, len))}E+00`;
  }

  const DECIMAL_KINDS = new Set(["number", "currency", "accounting", "percent", "scientific", "custom"]);

  function planDecimalChange(cells, delta) {
    let maxDecimals = 0;
    for (const { code, raw } of cells) {
      if (!isDefaultFormat(code)) {
        if (DECIMAL_KINDS.has(patternKind(code))) maxDecimals = Math.max(maxDecimals, decimalsOf(code));
      } else if (isScientificText(raw)) {
        maxDecimals = Math.max(maxDecimals, decimalsOf(scientificFormat(raw)));
      } else if (!maxDecimals && isNumberText(raw)) {
        const m = /\.(\d*)$/.exec(String(raw).trim());
        if (m && m[1].length) maxDecimals = Math.max(maxDecimals, m[1].length);
      }
    }
    const decimals = maxDecimals + delta;
    const fallback = setPatternDecimal(`0${decimals > 0 ? ".0" : delta > 0 ? "" : "."}`, decimals);
    return cells.map(({ code, raw }) => {
      if (isDefaultFormat(code)) {
        if (!isNumberText(raw)) return undefined;
        return isScientificText(raw) ? setPatternDecimal(scientificFormat(raw), decimals) : fallback;
      }
      if (!DECIMAL_KINDS.has(patternKind(code))) return undefined;
      const next = setPatternDecimal(code, decimalsOf(code) + delta);
      return next === code ? undefined : next;
    });
  }

  function currencyFormat(symbol = DEFAULT_CURRENCY, digits = symbol === DEFAULT_CURRENCY ? 0 : 2) {
    const n = Math.min(Math.max(0, digits), MAX_DECIMALS);
    const decimal = n > 0 ? "." + "0".repeat(n) : "";
    return `"${symbol}"#,##0${decimal}_);[Red]("${symbol}"#,##0${decimal})`;
  }

  const PRESETS = Object.freeze([
    { id: "general", label: "일반", code: "" },
    { id: "text", label: "텍스트", code: "@" },
    { id: "number", label: "숫자", code: "0" },
    { id: "percent", label: "백분율", code: "0.00%" },
    { id: "scientific", label: "지수", code: "0.00E+00" },
    { id: "accounting", label: "회계", code: `"${DEFAULT_CURRENCY}" #,##0_);[Red]("${DEFAULT_CURRENCY}"#,##0)` },
    // 쉼표 스타일: the reference's built-in format 43 (ECMA-376 Part 1 §18.8.30, the accounting format without a symbol).
    { id: "comma", label: "쉼표 스타일", code: '_(* #,##0.00_);_(* \\(#,##0.00\\);_(* "-"??_);_(@_)' },
    { id: "financial", label: "재무", code: "#,##0.00;[Red]#,##0.00" },
    { id: "currency", label: "통화", code: currencyFormat(DEFAULT_CURRENCY) },
    { id: "rounding-currency", label: "통화(정수)", code: `"${DEFAULT_CURRENCY}"#,##0;[Red]"${DEFAULT_CURRENCY}"#,##0` },
    { id: "date", label: "날짜", code: "yyyy-mm-dd;@" },
    { id: "time", label: "시간", code: 'am/pm h":"mm":"ss' },
    { id: "datetime", label: "날짜 시간", code: "yyyy-m-d am/pm h:mm" },
    { id: "duration", label: "경과 시간", code: "[h]:mm:ss" },
  ]);
  const presetById = (id) => PRESETS.find((p) => p.id === id) || null;

  const KO_DATES = ["yyyy-MM-dd", "yyyy. mm. dd.", 'yyyy"년" m"월" d"일"', '[$-412]yyyy"년" m"월" d"일" dddd', 'yyyy"년" m"월"', "mm-dd", 'm"월" d"일"'];
  const KO_TIMES = ["h:mm:ss", "h:mm", "[$-412]AM/PM hh:mm", "[$-412]AM/PM h:mm", "[$-412]AM/PM h:mm:ss", 'h"시" mm"분"', 'h"시" mm"분" ss"초"'];
  const KO_DATE_TIMES = ["yyyy-m-d h:mm", "[$-412]mm-dd AM/PM hh:mm"];
  const DATE_CODES = Object.freeze([...KO_DATES, ...KO_DATE_TIMES]);
  const TIME_CODES = Object.freeze(KO_TIMES);
  const DATE_SAMPLE = "11175.562847222222";

  const FRACTION_CODES = Object.freeze(["# ?/?", "# ??/??", "# ???/???", "# ?/2", "# ?/4", "# ?/8", "# ?/16", "# ?/10", "# ?/100"]);
  const SPECIAL_CODES = Object.freeze(["00000", "000000-0000000", "[DBNum1]General", "[DBNum2]General", "[DBNum3]General", "[DBNum4]General"]);
  const SPECIAL_SET = new Set(SPECIAL_CODES);

  const LIST_LABELS = Object.freeze({
    "# ?/?": "한 자리 분모",
    "# ??/??": "두 자리 분모",
    "# ???/???": "세 자리 분모",
    "# ?/2": "2를 분모로",
    "# ?/4": "4를 분모로",
    "# ?/8": "8을 분모로",
    "# ?/16": "16을 분모로",
    "# ?/10": "10을 분모로",
    "# ?/100": "100을 분모로",
    "00000": "우편 번호",
    "000000-0000000": "주민 등록 번호",
    "[DBNum1]General": "숫자(한자)",
    "[DBNum2]General": "숫자(갖은 한자)",
    "[DBNum3]General": "숫자(전각)",
    "[DBNum4]General": "숫자(한글)",
  });

  const NEGATIVES = Object.freeze([
    { id: "minus", label: "-1,234.00" },
    { id: "red-minus", label: "-1,234.00 (빨강)" },
    { id: "paren", label: "(1,234.00)" },
    { id: "red-paren", label: "(1,234.00) (빨강)" },
  ]);

  function withNegative(body, negative) {
    switch (negative) {
      case "red-minus":
        return `${body}_);[Red]-${body}`;
      case "paren":
        return `${body}_);(${body})`;
      case "red-paren":
        return `${body}_);[Red](${body})`;
      default:
        return body;
    }
  }

  function digitsBody(decimals, thousands) {
    const n = Math.min(Math.max(0, decimals | 0), MAX_DECIMALS);
    return (thousands ? "#,##0" : "0") + (n > 0 ? "." + "0".repeat(n) : "");
  }

  function buildCode(kind, fields) {
    const f = { decimals: 2, thousands: true, symbol: DEFAULT_CURRENCY, negative: "minus", code: "", ...fields };
    switch (kind) {
      case "general":
        return "";
      case "text":
        return "@";
      case "number":
        return withNegative(digitsBody(f.decimals, f.thousands), f.negative);
      case "currency":
        return withNegative(`"${f.symbol}"${digitsBody(f.decimals, true)}`, f.negative);
      case "accounting":
        return `"${f.symbol}" ${digitsBody(f.decimals, true)}_);[Red]("${f.symbol}"${digitsBody(f.decimals, true)})`;
      case "percent":
        return digitsBody(f.decimals, false) + "%";
      case "scientific":
        return digitsBody(f.decimals, false) + "E+00";
      default:
        return String(f.code || "");
    }
  }

  // Classifies an OOXML number format code by inspecting unquoted syntax tokens in its primary section.
  function patternKind(code) {
    const c = String(code || "");
    if (isDefaultFormat(c)) return "general";
    if (isTextFormat(c)) return "text";
    if (SPECIAL_SET.has(c)) return "special";
    const first = splitSectionTokens(c)[0];
    let plain = "";
    let rawFirst = "";
    for (let i = 0; i < first.length; i += 1) {
      rawFirst += first[i].text;
      if (!first[i].lit) plain += first[i].text;
    }
    if (/E[+-]/i.test(plain)) return "scientific";
    if (plain.includes("%")) return "percent";
    if (/\?\/[?\d]/.test(plain)) return "fraction";
    const clock = plain.replace(/AM\/PM|A\/P/gi, "");
    const hasTime = /\[(?:h+|m+|s+)\]/i.test(rawFirst) || /[hs]/i.test(clock) || clock !== plain;
    const hasDate = /[yd]/i.test(clock) || /m{3,}/i.test(clock) || (/m/i.test(clock) && !hasTime && !/[0#]/.test(clock));
    if (hasDate) return "date";
    if (hasTime) return "time";
    if (CURRENCY_SYMBOLS.some((sym) => rawFirst.includes(sym)) || rawFirst.includes("[$")) {
      return /"\s+#|\*\s/.test(rawFirst) ? "accounting" : "currency";
    }
    return /[0#]/.test(plain) ? "number" : "custom";
  }

  function fitNumber(text, width, measure) {
    if (measure(text) <= width) return text;
    const mark = measure("#");
    return "#".repeat(Math.max(1, mark > 0 ? Math.floor(width / mark) : 1));
  }

  const codeWithinBounds = (code) => new TextEncoder().encode(String(code)).length <= MAX_CODE_BYTES && !/[\u0000-\u001f]/.test(code);

  host.__EASYOFFICE_SHEET_NUMFMT__ = Object.freeze({
    MAX_DECIMALS,
    MAX_CODE_BYTES,
    MAX_CODES,
    DEFAULT_CURRENCY,
    CURRENCY_SYMBOLS,
    PRESETS,
    DATE_CODES,
    TIME_CODES,
    DATE_SAMPLE,
    FRACTION_CODES,
    SPECIAL_CODES,
    LIST_LABELS,
    NEGATIVES,
    presetById,
    isDefaultFormat,
    isTextFormat,
    getDecimalString,
    setPatternDecimal,
    isPatternHasDecimal,
    decimalsOf,
    isNumberText,
    planDecimalChange,
    currencyFormat,
    buildCode,
    patternKind,
    codeWithinBounds,
    fitNumber,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
