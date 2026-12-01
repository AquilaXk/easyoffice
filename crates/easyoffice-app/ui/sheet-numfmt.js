// OOXML SpreadsheetML number format presets, category classification, and decimal adjustment
// planner (PD-193) per ECMA-376 Part 1 §18.8.30 (`numFmt`). Pure string transforms with masked
// quoted literals, `[...]` locale/color brackets, and `\x` escapes.
(function (host) {
  "use strict";

  const MAX_DECIMALS = 30;
  const MAX_CODE_BYTES = 255;
  const MAX_CODES = 512;
  const DEFAULT_CURRENCY = "₩";
  // Masked currency symbols; default locale currency (Korean won) first.
  const CURRENCY_SYMBOLS = ["₩", "$", "¥", "€", "₽", "₫", "NT$", "HK$", "R$", "Rp", "zł", "﷼"];

  const isDefaultFormat = (code) => !code || String(code).trim().toLowerCase() === "general";
  const isTextFormat = (code) => String(code || "").trim() === "@";

  const getDecimalString = (length) => "0".repeat(Math.min(Math.max(0, Number(length) || 0), MAX_DECIMALS));

  const MASK_RE = /"[^"]*"|\[[^\]]*\]|\\./g;
  const MASK_BASE = 0xe000;
  function mask(code) {
    const kept = [];
    const text = String(code).replace(MASK_RE, (m) => {
      kept.push(m);
      return String.fromCharCode(MASK_BASE + kept.length - 1);
    });
    return { text, restore: (s) => s.replace(/[\ue000-\uf8ff]/g, (ch) => kept[ch.charCodeAt(0) - MASK_BASE] ?? ch) };
  }

  // Rewrites fractional placeholder runs (`0` / `.0*`) across all format sections to `decimalLength`.
  function setPatternDecimal(patterns, decimalLength) {
    const { text, restore } = mask(patterns);
    const digits = getDecimalString(decimalLength);
    const dot = decimalLength > 0 ? "." : "";
    const out = text.split(";").map((pattern) => {
      if (/\.0?/.test(pattern)) return pattern.replace(/\.0*/g, dot + digits);
      if (/0([^0]?)|0$/.test(pattern)) return pattern.replace(/0([^0]+)|0$/, `0${dot}${digits}$1`);
      return pattern;
    });
    return restore(out.join(";"));
  }

  const isPatternHasDecimal = (pattern) => {
    const { text } = mask(pattern);
    return /\.0?/.test(text) || /0([^0]?)|0$/.test(text);
  };

  // Extracts decimal placeholder count from the primary section.
  function decimalsOf(pattern, fallback = 0) {
    if (!pattern) return fallback;
    const first = mask(pattern).text.split(";")[0];
    const m = /\.([0#?]*)/.exec(first);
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

  // Codes whose digits the decimal commands edit; dates, times, fractions and text are left alone.
  const DECIMAL_KINDS = new Set(["number", "currency", "accounting", "percent", "scientific", "custom"]);

  // New codes for `cells` ([{ code, raw }]) after adding (`delta` 1) or removing (-1) a decimal place.
  // Returns one entry per cell: the new code, or undefined for a cell that stays as it is.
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
    { id: "financial", label: "재무", code: "#,##0.00;[Red]#,##0.00" },
    { id: "currency", label: "통화", code: currencyFormat(DEFAULT_CURRENCY) },
    { id: "rounding-currency", label: "통화(정수)", code: `"${DEFAULT_CURRENCY}"#,##0;[Red]"${DEFAULT_CURRENCY}"#,##0` },
    { id: "date", label: "날짜", code: "yyyy-mm-dd;@" },
    { id: "time", label: "시간", code: 'am/pm h":"mm":"ss' },
    { id: "datetime", label: "날짜 시간", code: "yyyy-m-d am/pm h:mm" },
    { id: "duration", label: "경과 시간", code: "[h]:mm:ss" },
  ]);
  const presetById = (id) => PRESETS.find((p) => p.id === id) || null;

  // Korean built-in date and time codes (ECMA-376 built-ins 31-34 and long date formats).
  const KO_DATES = ["yyyy-MM-dd", "yyyy. mm. dd.", 'yyyy"년" m"월" d"일"', '[$-412]yyyy"년" m"월" d"일" dddd', 'yyyy"년" m"월"', "mm-dd", 'm"월" d"일"'];
  const KO_TIMES = ["h:mm:ss", "h:mm", "[$-412]AM/PM hh:mm", "[$-412]AM/PM h:mm", "[$-412]AM/PM h:mm:ss", 'h"시" mm"분"', 'h"시" mm"분" ss"초"'];
  const KO_DATE_TIMES = ["yyyy-m-d h:mm", "[$-412]mm-dd AM/PM hh:mm"];
  const DATE_CODES = Object.freeze([...KO_DATES, ...KO_DATE_TIMES]);
  const TIME_CODES = Object.freeze(KO_TIMES);
  const DATE_SAMPLE = "11175.562847222222";

  // The fraction list of the dialog: up to one, two or three digits of the denominator, or the halves to hundredths.
  const FRACTION_CODES = Object.freeze(["# ?/?", "# ??/??", "# ???/???", "# ?/2", "# ?/4", "# ?/8", "# ?/16", "# ?/10", "# ?/100"]);

  // The 기타 category: the postal and resident registration number, and the number read in Hanja or Hangul digits.
  const SPECIAL_CODES = Object.freeze(["00000", "000000-0000000", "[DBNum1]General", "[DBNum2]General", "[DBNum3]General", "[DBNum4]General"]);

  // The names the list shows for the codes whose text is no help (the fractions, the 기타 category).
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

  // Negative number styles supported by number and currency categories.
  const NEGATIVES = Object.freeze([
    { id: "minus", label: "-1,234.00" },
    { id: "red-minus", label: "-1,234.00 (빨강)" },
    { id: "paren", label: "(1,234.00)" },
    { id: "red-paren", label: "(1,234.00) (빨강)" },
  ]);

  // `body` is the digits part (`#,##0.00`, `"₩"#,##0`); `negative` is a NEGATIVES id.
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

  // The code a dialog category builds from its fields; `fields` is { decimals, thousands, symbol, negative, code }.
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

  // Classifies an OOXML number format code into a dialog category.
  function patternKind(code) {
    const c = String(code || "");
    if (isDefaultFormat(c)) return "general";
    if (isTextFormat(c)) return "text";
    if (SPECIAL_CODES.includes(c)) return "special";
    const literal = c.split(";")[0];
    const plain = mask(literal).text;
    if (/E[+-]/i.test(plain)) return "scientific";
    if (plain.includes("%")) return "percent";
    if (/\?\/[?\d]/.test(plain)) return "fraction";
    const clock = plain.replace(/AM\/PM|A\/P/gi, "");
    const hasTime = /\[(?:h+|m+|s+)\]/i.test(literal) || /[hs]/i.test(clock) || clock !== plain;
    const hasDate = /[yd]/i.test(clock) || /m{3,}/i.test(clock) || (/m/i.test(clock) && !hasTime && !/[0#]/.test(clock));
    if (hasDate) return "date";
    if (hasTime) return "time";
    if (CURRENCY_SYMBOLS.some((sym) => literal.includes(sym)) || literal.includes("[$")) {
      return /"\s+#|\*\s/.test(literal) ? "accounting" : "currency";
    }
    return /[0#]/.test(plain) ? "number" : "custom";
  }

  // A number wider than its cell shows as hash marks, as spreadsheets do: `measure(text)` is the text's
  // width and `width` the room in the cell; the marks fill the room (at least one).
  function fitNumber(text, width, measure) {
    if (measure(text) <= width) return text;
    const mark = measure("#");
    return "#".repeat(Math.max(1, mark > 0 ? Math.floor(width / mark) : 1));
  }

  // The code is something the sheet can hold: within the length and count bounds.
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
