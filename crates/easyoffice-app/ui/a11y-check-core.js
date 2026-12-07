(function (host) {
  "use strict";

  // 접근성 검사 (PD-463): the rules and the pure helpers the three windows share. The rule names and the "why" sentences are
  // the official Korean help page "접근성 검사에 대한 규칙" (rule table: 규칙, 접근성 검사에서 검사하는 항목, 이 오류를 해결해야 하는
  // 이유); the "how" sentences are ours, written for the dialogs this app has. A rule is here only when the document model of the
  // window can decide it. Reuse (구현 원칙 3단계): (1) no library fits (the rules engines with a permissive license check HTML
  // pages, not these models; the one with the broadest rules is MPL-2.0, `scripts/verify-licenses.mjs`); (2) the contrast
  // ratio is the WCAG 2.x formula, 15 lines; (3) nothing ported.

  const SEVERITY = Object.freeze({ error: "오류", warning: "경고", tip: "팁" });
  const SEVERITY_ORDER = Object.freeze(["error", "warning", "tip"]);
  const WHY_HEADING = "이 오류를 해결해야 하는 이유";
  // The official pane lists the fixes under `권장 작업` (help page "접근성 검사를 통해 접근성 향상").
  const HOW_HEADING = "권장 작업";

  const RULES = Object.freeze({
    altText: {
      severity: "error",
      name: "텍스트 형태가 아닌 모든 콘텐츠에 대체 텍스트가 있습니다.",
      why: "화면 읽기 프로그램에서 사용자가 볼 수 없는, 텍스트 형태가 아닌 콘텐츠와 이미지를 설명하기 위해 대체 텍스트를 소리내어 읽어 줍니다.",
      how: "그림의 속성에서 대체 텍스트에 그림의 내용을 설명하는 문장을 입력합니다. 파일 이름이나 확장명은 쓰지 않습니다.",
    },
    tableHeader: {
      severity: "error",
      name: "표에서 열 머리글 정보를 지정합니다.",
      why: "사용자는 테이블 헤더를 사용하여 화면 읽기 프로그램에서 나중에 읽는 콘텐츠를 이해합니다.",
      how: "표의 첫 행을 머리글 행으로 지정합니다.",
    },
    slideTitle: {
      severity: "error",
      name: "모든 슬라이드에 제목이 있습니다.",
      why: "사용자는 슬라이드 제목을 사용하여 즉시 이동하려는 슬라이드를 찾아서 선택하는 등 프레젠테이션을 탐색할 수 있습니다.",
      how: "슬라이드의 제목 칸에 슬라이드를 나타내는 제목을 입력합니다.",
    },
    contentControlTitle: {
      severity: "error",
      name: "모든 콘텐츠 컨트롤 필드에는 제목이 있습니다.",
      why: "양식 제목은 사용자에게 필드의 콘텐츠 및 요청되는 정보가 무엇인지 알려줍니다.",
      how: "양식 컨트롤을 두 번 클릭해 필드 이름에 내용을 설명하는 제목을 입력합니다.",
    },
    simpleTable: {
      severity: "warning",
      name: "표 구조가 단순합니다.",
      why: "사용자는 바로 가기 키, 그리고 단순한 표 구조를 바탕으로 하는 보조 기술을 사용하여 표를 탐색합니다.",
      how: "병합한 셀을 나누고 표를 단순한 직사각형 구조로 바꿉니다.",
    },
    sheetName: {
      severity: "warning",
      name: "시트 탭에는 적절한 이름이 있습니다.",
      why: "“10월 판매액 합계”와 같은 설명적인 시트 이름을 사용하면 “Sheet1”과 같은 기본 시트 이름을 사용하는 것보다 통합 문서를 탐색하기 쉽습니다.",
      how: "시트 탭 이름을 바꾸기에서 시트 내용을 설명하는 이름을 입력합니다.",
    },
    emptySheet: {
      severity: "warning",
      name: "시트 탭에는 적절한 이름이 있습니다.",
      why: "빈 시트가 있으면 화면 읽기 프로그램 사용자가 통합 문서에 내용이 없다고 오해하거나 불필요하게 탐색하게 됩니다.",
      how: "사용하지 않는 빈 시트를 삭제하거나 내용을 입력합니다.",
    },
    negativeRedOnly: {
      severity: "warning",
      name: "워크시트의 셀은 음수에 빨간색 전용 서식을 사용하지 않습니다.",
      why: "색을 구분하는 데 어려움을 겪는 사용자는 양수 값과 음수 값의 차이를 구별하기 어렵습니다.",
      how: "표시 형식의 음수 구역에 빼기 기호(-)나 괄호(())를 함께 표시하도록 바꿉니다.",
    },
    sectionName: {
      severity: "warning",
      name: "모든 섹션에는 의미 있는 이름이 있습니다.",
      why: "고유하고 의미 있는 섹션 이름을 사용하면 축소판 그림 창, 슬라이드 정렬기 보기 및 그리드 보기에서 대규모 프레젠테이션을 더 쉽게 탐색할 수 있습니다.",
      how: "구역 이름 바꾸기를 실행해 섹션 내용을 설명하는 이름을 입력합니다.",
    },
    contrast: {
      severity: "warning",
      name: "텍스트와 배경의 대비가 충분합니다.",
      why: "시력이 약한 사람들은 종종 배경과 대비되지 않는 텍스트를 읽기 어렵습니다.",
      how: "글꼴 색 또는 배경 색을 바꿔 대비를 높입니다. 일반 글자는 4.5:1, 큰 글자(18pt 이상 또는 14pt 이상 굵은 글자)는 3:1 이상이어야 합니다.",
    },
    readingOrder: {
      severity: "warning",
      name: "슬라이드 프레젠테이션에 있는 개체의 읽기 순서는 논리적입니다.",
      why: "보조 기술이 지정된 순서대로 슬라이드와 슬라이드의 요소를 읽습니다. 읽는 순서가 논리적이지 않으면 콘텐츠를 이해하기가 힘듭니다.",
      how: "선택 창에서 개체를 위에서 아래, 왼쪽에서 오른쪽 순서로 읽히도록 끌어 옮깁니다. 목록의 아래쪽 개체가 먼저 읽힙니다.",
    },
    uniqueTitle: {
      severity: "tip",
      name: "데크의 슬라이드 제목은 고유합니다.",
      why: "사용자는 데크에서의 현재 위치를 파악하고 데크를 탐색할 때 제목에 의존합니다.",
      how: "같은 제목을 쓴 슬라이드마다 서로 다른 제목을 입력합니다.",
    },
    uniqueSection: {
      severity: "tip",
      name: "데크의 섹션 이름은 고유합니다.",
      why: "섹션 이름을 고유하게 지정하면 축소판 그림 창, 슬라이드 정렬기 보기 및 그리드 보기에서 대규모 프레젠테이션을 더 쉽게 탐색할 수 있습니다.",
      how: "같은 이름을 쓴 구역마다 서로 다른 구역 이름을 입력합니다.",
    },
    headingStyle: {
      severity: "tip",
      name: "문서에서는 제목 스타일을 사용합니다.",
      why: "사용자는 머리글 및 목차로 콘텐츠의 구조를 파악하고 문서를 탐색하며 손쉽게 검색할 수 있습니다.",
      how: "제목이 될 문단을 선택하고 스타일에서 제목 1~6 중 하나를 적용합니다.",
    },
  });

  // One pass is bounded: a hostile file cannot make one click cost more than this.
  const LIMITS = Object.freeze({ findings: 500, cells: 400000, docNodes: 50000, slides: 2000, slideElements: 2000, sections: 128 });
  // A document with fewer text blocks than this is too short to need headings.
  const HEADING_MIN_BLOCKS = 10;
  const CONTRAST_NORMAL = 4.5;
  const CONTRAST_LARGE = 3;
  const LARGE_PT = 18;
  const LARGE_BOLD_PT = 14;
  const PT_PER_PX = 0.75;
  const MAX_NUMFMT_SCAN = 512;
  const IMAGE_EXTENSION = /\.(?:png|jpe?g|gif|bmp|svg|webp|tiff?)$/i;
  const DEFAULT_SHEET_NAME = /^(?:sheet|시트)\s*\d+$/i;
  const DEFAULT_SECTION_NAME = /^(?:기본\s*(?:구역|섹션)|제목\s*없는\s*(?:구역|섹션)|default\s*section|untitled\s*section|(?:구역|섹션|section)\s*\d+)$/i;
  const DEFAULT_CONTROL_TITLE = /^(?:check|dropdown|text|컨트롤|필드)\s*\d*$/i;
  const RED_BRACKET_RE = /^\[(?:red|빨강|color\s*3)\]$/i;
  const COND_BRACKET_RE = /^\[(<=|>=|<>|<|>|=)\s*(-?\d+(?:\.\d+)?)\]$/;
  const MAX_ALT_TEXT_BYTES = 1024;

  // Strips control chars, trims, and bounds to `maxBytes` UTF-8 bytes without splitting code points.
  function cleanAltText(raw, maxBytes = MAX_ALT_TEXT_BYTES) {
    const s = String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim();
    if (!s) return "";
    let out = "";
    let used = 0;
    for (const ch of s) {
      const cp = ch.codePointAt(0);
      const b = cp <= 0x7f ? 1 : cp <= 0x7ff ? 2 : cp <= 0xffff ? 3 : 4;
      if (used + b > maxBytes) break;
      out += ch;
      used += b;
    }
    return out;
  }

  // `[r, g, b]` (0..255) of `#rgb`, `#rrggbb`, `rrggbb` or `rgb(r, g, b)`; null for anything else (a name, a transparent or
  // half-transparent color): such a text is not judged, never guessed.
  function parseColor(text) {
    const raw = String(text ?? "").trim();
    const hex = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(raw);
    if (hex) {
      const h = hex[1].length === 3 ? [...hex[1]].map((c) => c + c).join("") : hex[1];
      return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
    }
    const fn = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*([\d.]+)\s*)?\)$/i.exec(raw);
    if (!fn || (fn[4] !== undefined && Number(fn[4]) < 1)) return null;
    const rgb = [fn[1], fn[2], fn[3]].map(Number);
    return rgb.every((v) => v <= 255) ? rgb : null;
  }

  const linear = (v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const luminance = ([r, g, b]) => 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);

  // The WCAG 2.x contrast ratio (1..21) of two `[r, g, b]` colors.
  function contrastRatio(a, b) {
    const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
  }

  // True when the text color `fg` on `bg` (color texts) is under the ratio its size asks for. False when a color is unknown.
  function lowContrast(fg, bg, sizePt, bold) {
    const f = parseColor(fg);
    const b = parseColor(bg);
    if (!f || !b) return false;
    const large = sizePt >= LARGE_PT || (bold && sizePt >= LARGE_BOLD_PT);
    return contrastRatio(f, b) < (large ? CONTRAST_LARGE : CONTRAST_NORMAL);
  }

  // The size in points of a CSS size in `pt` or `px`; `fallback` for anything else (empty, `em`, a name).
  function cssSizePt(text, fallback) {
    const m = /^([\d.]+)(pt|px)$/.exec(String(text ?? ""));
    if (!m) return fallback;
    return m[2] === "pt" ? Number(m[1]) : Number(m[1]) * PT_PER_PX;
  }

  const isBoldWeight = (weight) => weight === "bold" || Number(weight) >= 700;

  // The problem of an alternative text: "missing" (blank) or "filename" (an image file name with its extension), else null.
  function altProblem(alt) {
    const text = String(alt ?? "").trim();
    if (!text) return "missing";
    return IMAGE_EXTENSION.test(text) ? "filename" : null;
  }

  const isDefaultSheetName = (name) => DEFAULT_SHEET_NAME.test(String(name ?? "").trim());

  const isDefaultSectionName = (name) => {
    const text = String(name ?? "").trim();
    return !text || DEFAULT_SECTION_NAME.test(text);
  };

  const isMissingControlTitle = (name) => {
    const text = String(name ?? "").trim();
    return !text || DEFAULT_CONTROL_TITLE.test(text);
  };

  function inspectNumFmtSection(sec) {
    let hasRed = false;
    let hasSign = false;
    let openParen = false;
    let closeParen = false;
    let cond = null;
    let quoted = false;
    for (let i = 0; i < sec.length; i += 1) {
      const ch = sec[i];
      if (ch === '"') {
        quoted = !quoted;
        continue;
      }
      if (!quoted) {
        if (ch === "_" || ch === "*") {
          i += 1;
          continue;
        }
        if (ch === "\\") {
          const next = sec[i + 1] || "";
          if (next === "-") hasSign = true;
          else if (next === "(") openParen = true;
          else if (next === ")") closeParen = true;
          i += 1;
          continue;
        }
        if (ch === "[") {
          const end = sec.indexOf("]", i + 1);
          if (end < 0) break;
          const token = sec.slice(i, end + 1);
          if (RED_BRACKET_RE.test(token)) hasRed = true;
          else {
            const cm = COND_BRACKET_RE.exec(token);
            if (cm) {
              const op = cm[1];
              const val = Number(cm[2]);
              cond = (op === "<" || op === "<=") && val <= 0 ? "neg" : "other";
            }
          }
          i = end;
          continue;
        }
      }
      if (ch === "-") hasSign = true;
      else if (ch === "(") openParen = true;
      else if (ch === ")") closeParen = true;
    }
    return { redOnly: hasRed && !hasSign && !(openParen && closeParen), cond };
  }

  // True when a custom number format renders negative values in red without `-` or `(...)`.
  function isNegativeRedOnlyFormat(fmt) {
    const raw = String(fmt ?? "").slice(0, MAX_NUMFMT_SCAN);
    const sections = [];
    let start = 0;
    let inQuote = false;
    for (let i = 0; i < raw.length && sections.length < 4; i += 1) {
      const ch = raw[i];
      if (ch === "\\" && !inQuote) {
        i += 1;
        continue;
      }
      if (ch === '"') {
        inQuote = !inQuote;
        continue;
      }
      if (ch === ";" && !inQuote) {
        sections.push(raw.slice(start, i));
        start = i + 1;
      }
    }
    if (sections.length < 4) sections.push(raw.slice(start));
    const parsed = sections.map(inspectNumFmtSection);
    if (parsed.some((p) => p.cond === "neg")) {
      return parsed.some((p) => p.cond === "neg" && p.redOnly);
    }
    if (parsed.length < 2 || parsed[1].cond === "other") return false;
    return parsed[1].redOnly;
  }

  // The slides (0-based) whose non-blank title another slide has too, as `Map(title -> [index...])` of the repeated ones.
  function repeatedTitles(titles) {
    const seen = new Map();
    titles.forEach((title, i) => {
      const key = String(title ?? "").trim().toLowerCase();
      if (key) seen.set(key, [...(seen.get(key) ?? []), i]);
    });
    return new Map([...seen].filter(([, at]) => at.length > 1));
  }

  // The first pair `[earlier, later]` of `boxes` (`{ y, h }` in reading order) where the later one lies wholly above the earlier
  // one, so a person reading top to bottom meets it first; null when the order never contradicts the page.
  function firstReadingInversion(boxes) {
    for (let i = 0; i < boxes.length; i += 1) {
      for (let j = i + 1; j < boxes.length; j += 1) {
        if (boxes[j].y + boxes[j].h <= boxes[i].y) return [i, j];
      }
    }
    return null;
  }

  // A bounded list of findings `{ rule, where, target }`. `add` returns false for a finding past `limit` (the caller stops);
  // `over()` then tells the report that findings were left out.
  function createCollector(limit = LIMITS.findings) {
    const findings = [];
    let over = false;
    return {
      add(finding) {
        if (findings.length >= limit) {
          over = true;
          return false;
        }
        findings.push(finding);
        return true;
      },
      over: () => over,
      findings,
    };
  }

  // The report of a collector: the findings ordered 오류, 경고, 팁 (stable inside a class) with their counts.
  function buildReport(collector) {
    const counts = { error: 0, warning: 0, tip: 0 };
    const items = collector.findings.map((f) => ({ ...f, severity: RULES[f.rule].severity }));
    for (const item of items) counts[item.severity] += 1;
    items.sort((a, b) => SEVERITY_ORDER.indexOf(a.severity) - SEVERITY_ORDER.indexOf(b.severity));
    return { items, counts, total: items.length, truncated: collector.over() };
  }

  host.__EASYOFFICE_A11Y_CORE__ = Object.freeze({
    SEVERITY, SEVERITY_ORDER, WHY_HEADING, HOW_HEADING, RULES, LIMITS, HEADING_MIN_BLOCKS,
    parseColor, contrastRatio, lowContrast, cssSizePt, isBoldWeight, altProblem, cleanAltText, isDefaultSheetName,
    isDefaultSectionName, isMissingControlTitle, isNegativeRedOnlyFormat, repeatedTitles, firstReadingInversion,
    createCollector, buildReport,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
