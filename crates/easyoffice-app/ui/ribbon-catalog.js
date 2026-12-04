(function (host) {
  "use strict";

  const MODULE_LABELS = {
    DOC: "문서 (DOCX)",
    HWP: "한글 (HWP/HWPX)",
    SHEET: "시트 (XLSX)",
    SLIDE: "슬라이드 (PPTX)",
    PDF: "PDF 스튜디오",
    CONV: "일괄 변환기",
  };

  const MODULE_SPECS = {
    DOC: "문서",
    HWP: "한글",
    SHEET: "시트",
    SLIDE: "슬라이드",
    PDF: "PDF",
    CONV: "변환",
  };

  const CONTEXTUAL_TOOL_BADGES = {
    DOC: "표·개체 도구",
    HWP: "쪽·결재·원고지 도구",
    SHEET: "수식·피벗 분석",
    SLIDE: "발표자·레이저 도구",
    BASE: "관계형·수식·보기 도구",
    BOARD: "캔버스·연결선 도구",
    PDF: "전자결재·주석 도구",
    CONV: "포맷 일괄 변환",
  };

  const MODULE_SHORT_BADGES = {
    DOC: "문서",
    HWP: "한글",
    SHEET: "시트",
    SLIDE: "슬라이드",
    BASE: "데이터베이스",
    BOARD: "보드",
    PDF: "PDF",
    CONV: "변환",
  };

  const RIBBON_STYLE_LABELS = {
    standard: ["홈", "삽입", "레이아웃", "수식·데이터", "모듈 전용", "검토", "보기"],
    hangul: ["편집", "입력", "쪽·원고지", "표·개체", "시트·차트", "보안·도구", "보기"],
  };

  const RIBBON_CATEGORY_ORDER = [
    "home",
    "insert",
    "layout",
    "formulasAndData",
    "moduleSpecific",
    "review",
    "view",
  ];

  const COMMON_CATEGORY_SPECS = {
    home: [
      { suffix: "home-bold", title: "굵게", shortcut: "⌘B" },
      { suffix: "home-italic", title: "기울임꼴", shortcut: "⌘I" },
      { suffix: "home-underline", title: "밑줄", shortcut: "⌘U" },
      { suffix: "home-style", title: "스타일 적용", shortcut: "⌥⌘S" },
    ],
    insert: [
      { suffix: "insert-table", title: "표 삽입", shortcut: "⌃⌘T" },
      { suffix: "insert-chart", title: "차트", shortcut: "⌃⌘C" },
      { suffix: "insert-shape", title: "도형·다이어그램", shortcut: "⌃⌘S" },
      { suffix: "insert-link", title: "링크", shortcut: "⌘K" },
    ],
    layout: [
      { suffix: "layout-paper", title: "용지 설정", shortcut: "⇧⌘P" },
      { suffix: "layout-orientation", title: "용지 방향", shortcut: "⌥⌘O" },
      { suffix: "layout-columns", title: "다단 설정", shortcut: "⌥⌘M" },
      { suffix: "layout-margins", title: "여백", shortcut: "⌥⌘G" },
    ],
    formulasAndData: [
      { suffix: "data-autosum", title: "자동 합계", shortcut: "⇧⌘T" },
      { suffix: "data-fn-browser", title: "함수 삽입", shortcut: "⇧F3" },
      { suffix: "data-sort", title: "오름차순·내림차순 정렬", shortcut: "⌃⌥S" },
      { suffix: "data-validation", title: "데이터 유효성 검사", shortcut: "⌥⌘V" },
    ],
    review: [
      { suffix: "review-track", title: "변경 내용 추적", shortcut: "⇧⌘E" },
      { suffix: "review-comment", title: "새 메모", shortcut: "⌥⌘C" },
      { suffix: "review-verify", title: "문서 보안 검사", shortcut: "⌃⌘V" },
      { suffix: "review-stats", title: "문서 통계·글자 수", shortcut: "⇧⌘I" },
    ],
    view: [
      { suffix: "view-split", title: "창 나누기", shortcut: "⌃⌘2" },
      { suffix: "view-ribbon", title: "리본 접기·펼치기", shortcut: "⌥⌘R" },
      { suffix: "view-theme", title: "밝게/어둡게 전환", shortcut: "⌃⌥D" },
      { suffix: "view-zoom", title: "100%", shortcut: "⌘0" },
    ],
  };

  const MODULE_SPECIFIC_SPECS = {
    DOC: [
      { id: "doc-mod-toc", title: "목차", shortcut: "⌃⌥T" },
      { id: "doc-mod-footnote", title: "각주 삽입", shortcut: "⌥⌘F" },
      { id: "doc-mod-mailmerge", title: "편지 병합", shortcut: "⌃⌘M" },
      { id: "doc-mod-tableformula", title: "표 셀 수식 계산", shortcut: "⌃⌘=" },
    ],
    HWP: [
      { id: "hwp-mod-header", title: "행정 공문서 두문·결재란", shortcut: "⌃⌥H" },
      { id: "hwp-mod-field", title: "누름틀 필드 삽입", shortcut: "⌃⌘E" },
      { id: "hwp-mod-border", title: "이중선·대각선 테두리", shortcut: "⌃⌘B" },
      { id: "hwp-mod-manuscript", title: "200자 원고지 매수 검산", shortcut: "⌃⌘W" },
    ],
    SHEET: [
      { id: "sheet-mod-pivot", title: "피벗 테이블…", shortcut: "⌥⌘P" },
      { id: "sheet-mod-chart", title: "차트", shortcut: "⌥F1" },
      { id: "sheet-mod-condfmt", title: "조건부 서식…", shortcut: "⌃⌘F" },
      { id: "sheet-mod-freeze", title: "틀 고정", shortcut: "⌃⌘L" },
    ],
    SLIDE: [
      { id: "slide-mod-master", title: "슬라이드 마스터", shortcut: "⇧⌘M" },
      { id: "slide-mod-snap", title: "스마트 가이드", shortcut: "⌘;" },
      { id: "slide-mod-transition", title: "전환 효과", shortcut: "⌥⌘T" },
      { id: "slide-mod-presenter", title: "발표자 보기", shortcut: "⌥⌘P" },
    ],
    PDF: [
      { id: "pdf-mod-highlight", title: "형광펜·밑줄 주석", shortcut: "⌃⌘H" },
      { id: "pdf-mod-rotate", title: "페이지 90° 회전", shortcut: "⌘R" },
      { id: "pdf-mod-splitmerge", title: "페이지 분할·병합", shortcut: "⇧⌘S" },
      { id: "pdf-mod-tooffice", title: "편집 문서 변환", shortcut: "⇧⌘E" },
    ],
  };

  const HWP_CATALOG_TITLES = {
    "home-bold": "진하게",
    "home-italic": "기울임",
    "layout-paper": "편집 용지",
    "view-zoom": "실제 크기",
  };

  // The word processor window names the word count as the Word program does.
  const DOC_CATALOG_TITLES = { "review-stats": "단어 수" };

  function buildRibbonCatalog() {
    const prefixes = {
      DOC: "document",
      HWP: "hwp",
      SHEET: "sheet",
      SLIDE: "slide",
      PDF: "pdf",
    };
    const catalog = {};
    Object.keys(prefixes).forEach((modKey) => {
      const prefix = prefixes[modKey];
      catalog[modKey] = {};
      Object.keys(COMMON_CATEGORY_SPECS).forEach((catKey) => {
        catalog[modKey][catKey] = COMMON_CATEGORY_SPECS[catKey].map((item) => ({
          id: prefix + "-" + item.suffix,
          title: (modKey === "HWP" && HWP_CATALOG_TITLES[item.suffix]) || (modKey === "DOC" && DOC_CATALOG_TITLES[item.suffix]) || item.title,
          shortcut: item.shortcut,
        }));
      });
      catalog[modKey].moduleSpecific = MODULE_SPECIFIC_SPECS[modKey].slice();
    });
    return catalog;
  }

  const RIBBON_CATEGORY_TOOLS = buildRibbonCatalog();

  function createEmptySlideStyleFields() {
    return {
      titleStyle: {
        fontWeight: "",
        fontStyle: "",
        textDecoration: "",
        color: "",
        fontSize: "",
      },
      lowerColumnCount: "",
      stagePadding: "",
      stageOutline: "",
      stageLayoutState: "",
      aspect: "16:9",
      layout: "titleAndContent",
      elements: [],
    };
  }

  function createInitialSlideDeckState() {
    return [{ title: "", lower: "", notes: "", transition: "none", ...createEmptySlideStyleFields(), layout: "titleSlide" }];
  }

  function textSpec(v) {
    return { t: "text", v };
  }

  function elSpec(tag, attrs, data, children) {
    return { t: "el", tag, attrs: attrs || {}, data: data || {}, children: children || [] };
  }

  const DEFAULT_HWP_EDITOR_NODES = [
    elSpec("p", {}, {}, [elSpec("br")]),
    elSpec("p", { id: "hwp-manuscript-preview", class: "manuscript-notice", hidden: "" }, {}, [
      textSpec("200자 원고지"),
    ]),
  ];

  function createDefaultRibbonState() {
    return {
      activeModule: "DOC",
      activeCategory: "home",
      ribbonStyle: "standard",
      isBold: false,
      isItalic: false,
      isUnderline: false,
      stylePresetIndex: 0,
      insertedTableCount: 0,
      insertedChartCount: 0,
      insertedShapeCount: 0,
      insertedLinkCount: 0,
      paperSize: "A4",
      columnCount: 1,
      isLandscape: false,
      marginPresetIndex: 0,
      autosumAppliedCount: 0,
      formulaWizardOpen: false,
      sortAscending: true,
      validationGuardEnabled: true,
      tocGenerated: false,
      footnoteCount: 0,
      mailMergeAppliedCount: 0,
      tableFormulaEvaluatedCount: 0,
      manuscriptGridEnabled: false,
      approvalHeaderEnabled: true,
      clickHereFieldCount: 0,
      doubleDiagonalBorderEnabled: false,
      pivotSummaryEnabled: false,
      conditionalFormatEnabled: false,
      freezePanesEnabled: false,
      masterLayoutIndex: 0,
      snapGuideEnabled: true,
      slideTransitionIndex: 0,
      presenterModeActive: false,
      pdfHighlightCount: 0,
      pdfRotationDegrees: 0,
      pdfSplitMergeCount: 0,
      pdfConvertedToOfficeCount: 0,
      trackChangesEnabled: false,
      reviewCommentCount: 0,
      securityVerifiedCount: 0,
      statsInspectedCount: 0,
      splitViewEnabled: false,
      ribbonCollapsed: false,
      darkThemeEnabled: false,
      zoomPercent: 100,
      executedCount: 0,
    };
  }

  const RIBBON_STATE_SYNC_KEYS = Object.keys(createDefaultRibbonState());

  function normalizeModuleCode(rawMod) {
    const up = String(rawMod || "").trim().toUpperCase();
    if (up === "DOCUMENT" || up === "DOC") return "DOC";
    if (up === "HWP" || up === "HWPX") return "HWP";
    if (up === "SHEET" || up === "XLSX") return "SHEET";
    if (up === "SLIDE" || up === "PPTX") return "SLIDE";
    if (up === "PDF") return "PDF";
    if (up === "CONV") return "CONV";
    return null;
  }

  function syncLocalRibbonStateFromBackend(localRibbonState, rawOrParsed) {
    if (!localRibbonState || rawOrParsed === undefined || rawOrParsed === null) {
      return localRibbonState;
    }
    let parsed = rawOrParsed;
    if (typeof rawOrParsed === "string") {
      try {
        parsed = JSON.parse(rawOrParsed);
      } catch {
        return localRibbonState;
      }
    }
    if (!parsed || typeof parsed !== "object") return localRibbonState;
    for (const key of RIBBON_STATE_SYNC_KEYS) {
      if (parsed[key] === undefined) continue;
      if (key === "activeModule") {
        const modCode = normalizeModuleCode(parsed.activeModule);
        if (modCode) localRibbonState.activeModule = modCode;
      } else {
        localRibbonState[key] = parsed[key];
      }
    }
    return localRibbonState;
  }

  // Reference implementation (MIT, Copyright (c) 2025-2026 Edward Kim; see THIRD_PARTY_NOTICES.md),
  // `apps/studio-host/src/core/platform.ts` `normalizeShortcutLabel`: the same macOS glyph notation.
  // "Ctrl+Alt+O" -> "⌥⌘O": macOS writes the modifiers as glyphs in the order ⌃⌥⇧⌘, with no "+".
  const MAC_MODIFIER_GLYPHS = [["Ctrl", "⌘"], ["Cmd", "⌘"], ["Option", "⌥"], ["Alt", "⌥"], ["Shift", "⇧"]];
  const MAC_MODIFIER_ORDER = "⌃⌥⇧⌘";
  const PLUS_SHORTCUT = /^(?:(?:Ctrl|Cmd|Option|Alt|Shift)\+)+[^+\s]+$/;

  function toMacShortcut(text) {
    if (!PLUS_SHORTCUT.test(text)) return text;
    const parts = text.split("+");
    const key = parts.pop();
    const glyphs = parts.map((name) => MAC_MODIFIER_GLYPHS.find(([word]) => word === name)[1]);
    return [...new Set(glyphs)].sort((a, b) => MAC_MODIFIER_ORDER.indexOf(a) - MAC_MODIFIER_ORDER.indexOf(b)).join("") + key;
  }

  function formatPlatformShortcut(rawShortcut, shortcutModifier) {
    const text = String(rawShortcut || "");
    if (!text) return text;
    if (shortcutModifier === "⌘") return toMacShortcut(text);
    if (shortcutModifier !== "Ctrl") return text;
    return text
      .replaceAll("⌃⌘", "Ctrl+Alt+")
      .replace(/\bCtrl\+Cmd\+/g, "Ctrl+Alt+")
      .replaceAll("⌘", "Ctrl+")
      .replaceAll("⌃", "Ctrl+")
      .replaceAll("⌥", "Alt+")
      .replaceAll("⇧", "Shift+")
      .replace(/\bCmd\+/g, "Ctrl+")
      .replace(/\bOption\+/g, "Alt+")
      .replaceAll("Ctrl+Ctrl+", "Ctrl+");
  }

  // Single source of truth for every shortcut label the WebUI renders (menus, tooltips, ribbon,
  // palette). Each entry is dispatched by app.js `handleWorkspaceShortcutKeydown`, except
  // `native` entries (browser editing keys left untouched) and `external` entries (handled by
  // workspace-tools.js). Browser-reserved keys (Ctrl+N/T/W/R, Ctrl+Shift+R/T/J/C/N/I, F5, ...)
  // must never be listed here, except the commands marked `desktopOnly` (new and close window, the table of a
  // sheet): they are bound only inside the desktop shell, which owns its windows (PD-088). `forwardFromEditor` marks the
  // combos the embedded HWP editor forwards to the shell over the embed port (the editor sends the
  // combo string only, never typed text). `macOnly` binds the combo on macOS alone.
  // PDF export has no key: the official Ctrl+E is the editor's 지우기 on every OS (PD-396).
  const WORKSPACE_SHORTCUT_BINDINGS = Object.freeze([
    { keys: "Ctrl+O", action: "file-open", forwardFromEditor: true },
    { keys: "Ctrl+N", action: "file-new", desktopOnly: true, forwardFromEditor: true },
    { keys: "Ctrl+W", action: "window-close", desktopOnly: true, forwardFromEditor: true },
    { keys: "Ctrl+Q", action: "app-quit", desktopOnly: true, forwardFromEditor: true },
    { keys: "Ctrl+S", action: "studio-save", forwardFromEditor: true },
    { keys: "Ctrl+Shift+S", action: "file-save-as", forwardFromEditor: true },
    { keys: "Ctrl+Z", action: "studio-undo" },
    { keys: "Ctrl+Y", action: "studio-redo" },
    { keys: "Ctrl+Shift+Z", action: "studio-redo" },
    { keys: "Ctrl+Alt+O", action: "recent-dialog", forwardFromEditor: true },
    { keys: "Ctrl+P", action: "print", desktopOnly: true, forwardFromEditor: true },
    // The command search is Ctrl+/ as in the reference editor (`engine/input-handler-keyboard.ts` `handleCtrlKey`); the Hangul
    // window keeps the editor's own key, so it is not forwarded. Ctrl+K is the hyperlink of the Office programs: the
    // document, spreadsheet and slide windows open their hyperlink dialog with one press (PD-218); the Hangul editor keeps
    // its own Ctrl+K,H. A text field takes Ctrl+K for itself.
    { keys: "Ctrl+/", action: "palette" },
    { keys: "Ctrl+K", action: "insert-link", ribbon: true, modules: ["DOC", "SHEET", "SLIDE"], notInField: true },
    // The table of a sheet is made with Ctrl+T (Cmd+T on a Mac) as in the spreadsheet program; a browser keeps the key for a new
    // tab, so it is bound in the desktop shell only (PD-231).
    { keys: "Ctrl+T", action: "insert-table", ribbon: true, module: "SHEET", desktopOnly: true, notInField: true },
    // Find and replace as in the spreadsheet and word processor programs: Ctrl+F finds and Ctrl+H replaces. On macOS the
    // replace key is the Control key itself (`macControl`): ⌘H is the system's "hide" key and never reaches the page. The
    // Hangul editor keeps its own Ctrl+F2, so that window answers it too (PD-391).
    { keys: "Ctrl+F", action: "find" },
    { keys: "Ctrl+H", action: "replace", macControl: true },
    { keys: "Ctrl+F2", action: "replace", module: "HWP" },
    // 이동 of the spreadsheet: Ctrl+G, and on macOS the Control key itself, as ⌘G is the system's find-next key (PD-391).
    { keys: "Ctrl+G", action: "sheet-goto", module: "SHEET", macControl: true, notInField: true },
    { keys: "Ctrl+B", action: "home-bold", ribbon: true },
    { keys: "Ctrl+I", action: "home-italic", ribbon: true },
    { keys: "Ctrl+U", action: "home-underline", ribbon: true },
    // Zoom keys as in the reference app (Ctrl+= / Ctrl+- / Ctrl+0). The embedded editor keeps its own
    // zoom keys, so they are not forwarded; Ctrl+Shift++ is the same key as Ctrl+= on layouts where + needs Shift.
    { keys: "Ctrl+=", action: "zoom-in" },
    { keys: "Ctrl+Shift++", action: "zoom-in" },
    { keys: "Ctrl+-", action: "zoom-out" },
    { keys: "Ctrl+0", action: "view-zoom", ribbon: true },
    { keys: "Ctrl+Alt+D", action: "view-theme", ribbon: true },
    { keys: "Ctrl+X", action: "clip-cut", native: true },
    { keys: "Ctrl+C", action: "clip-copy", native: true },
    { keys: "Ctrl+V", action: "clip-paste", native: true },
    { keys: "/", action: "palette", bareKey: true },
    { keys: "Insert", action: "insert-mode", bareKey: true, external: true },
    // The page break is made by the document editor itself (doc-pages.js); the menu item and the palette run the same command.
    { keys: "Ctrl+Enter", action: "doc-page-break", module: "DOC", external: true },
    { keys: "Ctrl+Shift+=", action: "home-superscript", module: "DOC", external: true },
    // 서식 복사 and 서식 붙여넣기 of the document window are made by doc-format-tools.js (a keydown on the editor). Ctrl+Shift+C
    // is a browser key (the element picker), so it is listed as a desktop shell key like Ctrl+N.
    { keys: "Ctrl+Shift+C", action: "format-painter", module: "DOC", desktopOnly: true, external: true },
    { keys: "Ctrl+Shift+V", action: "format-paste", module: "DOC", external: true },
    // 선택하여 붙여넣기 of the document window is opened by doc-paste-special.js (a keydown on the editor, PD-446).
    { keys: "Ctrl+Alt+V", action: "doc-paste-special", module: "DOC", external: true },
    // The 골라 붙이기 dialog is opened by the grid's own key handler (sheet-input.js); the menu item and the palette run the same command.
    { keys: "Ctrl+Alt+V", action: "sheet-paste-special", module: "SHEET", external: true },
    // Pivot refresh is handled by the pivot bar's key listener when the active cell is inside a pivot table (PD-255).
    { keys: "Alt+F5", action: "sheet-pivot-refresh", module: "SHEET", external: true },
    // Cell note insertion and editing is handled by sheet-note-ui.js on Shift+F2 (PD-256).
    { keys: "Shift+F2", action: "sheet-note-edit", module: "SHEET", external: true },
    // Defined-name paste dialog is opened by sheet-structure.js on F3 (PD-344).
    { keys: "F3", action: "sheet-name-paste", module: "SHEET", external: true },
    // Manual workbook/sheet recalculation is handled by sheet-structure.js on F9 and Shift+F9 (PD-309).
    { keys: "F9", action: "sheet-calc-now", module: "SHEET", external: true },
    { keys: "Shift+F9", action: "sheet-calc-sheet", module: "SHEET", external: true },
    // Sheet formatting, filter toggle, and AutoSum handled by sheet-shortcuts.js / toolbar (PD-356).
    { keys: "Ctrl+1", action: "sheet-cell-format", module: "SHEET", external: true },
    { keys: "Ctrl+Shift+L", action: "sheet-filter-toggle", module: "SHEET", external: true },
    { keys: "Alt+=", action: "data-autosum", module: "SHEET", external: true },
    // 서식 복사 and 서식 붙여넣기 of the sheet window (sheet-shortcuts.js, PD-400); Ctrl+Shift+C is a browser key, so the desktop shell only.
    { keys: "Ctrl+Shift+C", action: "sheet-format-painter", module: "SHEET", desktopOnly: true, external: true },
    { keys: "Ctrl+Shift+V", action: "sheet-format-paste", module: "SHEET", external: true },
    // 편집 > 채우기 > 아래쪽 and 오른쪽 (PD-444): sheet-shortcuts.js takes the keys inside the sheet pane. Ctrl+D and Ctrl+R are browser keys, so the desktop shell only.
    { keys: "Ctrl+D", action: "sheet-fill-down", module: "SHEET", desktopOnly: true, external: true },
    { keys: "Ctrl+R", action: "sheet-fill-right", module: "SHEET", desktopOnly: true, external: true },
    // 수식 표시 is Ctrl+` (the Control key on a Mac); sheet-shortcuts.js handles it (PD-400).
    { keys: "Ctrl+`", action: "sheet-view-formulas", module: "SHEET", external: true },
    // Slide module only. `module` gates the binding to the active module (every other module keeps
    // the browser default, e.g. F5 reload); `bareKey` keeps keys out of text fields; `scope`
    // requires focus inside the given selector. F5 is browser-reserved, so it is only taken over
    // in the slide module while focus is outside every text field (documented in PD-080).
    { keys: "F5", action: "slide-show-start", module: "SLIDE", bareKey: true },
    { keys: "Shift+F5", action: "slide-show-current", module: "SLIDE", bareKey: true },
    { keys: "Alt+ArrowUp", action: "slide-move-up", module: "SLIDE", scope: "#slide-thumb-list" },
    { keys: "Alt+ArrowDown", action: "slide-move-down", module: "SLIDE", scope: "#slide-thumb-list" },
    { keys: "Delete", action: "slide-delete", module: "SLIDE", bareKey: true, scope: "#slide-thumb-list" },
    // Group and ungroup of the slide objects. Ctrl+G is also the spreadsheet's 이동: the same combination may be
    // bound once per module. On macOS the slide keys are ⌘⌥G / ⌘⌥⇧G only (`notMac` leaves ⌘G to the system's
    // find-next).
    { keys: "Ctrl+G", action: "slide-group", module: "SLIDE", notMac: true, bareKey: true },
    { keys: "Ctrl+Shift+G", action: "slide-ungroup", module: "SLIDE", notMac: true, bareKey: true },
    { keys: "Ctrl+Alt+G", action: "slide-group", module: "SLIDE", macOnly: true, bareKey: true },
    { keys: "Ctrl+Alt+Shift+G", action: "slide-ungroup", module: "SLIDE", macOnly: true, bareKey: true },
    // The reference Pages app's keys (PD-399); `flavor: "pages"` binds them in the Pages document window only. The browser keeps
    // Ctrl+T, Ctrl+Shift+W and Ctrl+Shift+I, so they are bound inside the desktop shell. The page break is Ctrl+Enter above.
    { keys: "Ctrl+T", action: "pages-font-window", module: "DOC", flavor: "pages", desktopOnly: true, notInField: true },
    { keys: "Ctrl+Shift+H", action: "pages-highlight", module: "DOC", flavor: "pages", notInField: true },
    { keys: "Ctrl+Alt+B", action: "pages-bookmark", module: "DOC", flavor: "pages", notInField: true },
    { keys: "Ctrl+Shift+W", action: "pages-word-count", module: "DOC", flavor: "pages", desktopOnly: true, notInField: true },
    { keys: "Ctrl+Shift+I", action: "pages-marks", module: "DOC", flavor: "pages", desktopOnly: true, notInField: true },
    // 서식 복사 and 서식 붙여넣기 of the slide objects (PD-398), the keys of the word processor window. Ctrl+Shift+C is a browser key.
    { keys: "Ctrl+Shift+C", action: "slide-format-copy", module: "SLIDE", desktopOnly: true, bareKey: true },
    { keys: "Ctrl+Shift+V", action: "slide-format-paste", module: "SLIDE", bareKey: true },
    // 글꼴 크기 크게·작게 of the slide text (PD-443): the keys of the office programs. They also work in the text being edited.
    { keys: "Ctrl+Shift+>", action: "slide-font-grow", module: "SLIDE" },
    { keys: "Ctrl+Shift+<", action: "slide-font-shrink", module: "SLIDE" },
    // 주석 추가 is ⇧⌘K in the reference app, so the Pages window takes the key from the copilot (`notPages` in workspace-session.js):
    // the copilot is the toolbar button there. The other windows keep Ctrl+Shift+K for the copilot (PD-400).
    { keys: "Ctrl+Shift+K", action: "pages-comment", module: "DOC", flavor: "pages", notInField: true },
    // 대/소문자 바꾸기 cycle of the word processor window (`doc-text-case.js`); the Pages window has no such key.
    { keys: "Shift+F3", action: "doc-case-cycle", module: "DOC", notPages: true },
  ]);

  // ---- menu bar -> ribbon command (PD-098) ----------------------------------------------------
  // Menu items carry `data-studio-menu-cmd`: either the suffix of a ribbon command id (`home-bold`,
  // run as `<module>-home-bold`), a module-specific id (`sheet-mod-pivot`, only in its module), or
  // one of three legacy aliases the editor menus used before. This is the one place that maps them.
  const MENU_MODULE_PREFIX = { DOC: "document", HWP: "hwp", SHEET: "sheet", SLIDE: "slide", PDF: "pdf", CONV: "document" };
  const MODULE_SPECIFIC_PREFIX = { DOC: "doc", HWP: "hwp", SHEET: "sheet", SLIDE: "slide", PDF: "pdf" };
  const MODULE_SPECIFIC_ID = /^(doc|hwp|sheet|slide|pdf)-mod-/;
  const LEGACY_MENU_ALIASES = {
    "mod-footnote": { DOC: "doc-mod-footnote" },
    // The page frame commands are studio commands (`doc-page-frame.js`, the Hangul editor's own commands), not ribbon ones.
    "mod-header": {},
    "mod-footer": {},
  };

  function allRibbonCommandIds() {
    const ids = [];
    for (const mod of Object.keys(RIBBON_CATEGORY_TOOLS)) {
      for (const cat of Object.keys(RIBBON_CATEGORY_TOOLS[mod])) {
        for (const tool of RIBBON_CATEGORY_TOOLS[mod][cat]) ids.push(tool.id);
      }
    }
    return ids;
  }
  const ALL_RIBBON_COMMAND_ID_SET = new Set(allRibbonCommandIds());

  // The ribbon command id a menu command runs in `moduleCode`, or null when it has none there.
  function resolveMenuCommand(cmd, moduleCode) {
    const alias = LEGACY_MENU_ALIASES[cmd];
    if (alias) return alias[moduleCode] || null;
    if (MODULE_SPECIFIC_ID.test(cmd)) {
      return MODULE_SPECIFIC_PREFIX[moduleCode] && cmd.startsWith(MODULE_SPECIFIC_PREFIX[moduleCode] + "-mod-") ? cmd : null;
    }
    const id = (MENU_MODULE_PREFIX[moduleCode] || "document") + "-" + cmd;
    return ALL_RIBBON_COMMAND_ID_SET.has(id) ? id : null;
  }

  function resolveRibbonShortcutLabel(commandId, rawShortcut) {
    const suffix = String(commandId || "").replace(/^[a-z]+-/, "");
    const normalized = formatPlatformShortcut(String(rawShortcut || ""), "Ctrl");
    const bound = WORKSPACE_SHORTCUT_BINDINGS.some(
      (b) => b.ribbon && b.action === suffix && b.keys === normalized
    );
    return bound ? String(rawShortcut) : "";
  }

  host.__EASYOFFICE_RIBBON_CATALOG__ = {
    WORKSPACE_SHORTCUT_BINDINGS,
    resolveRibbonShortcutLabel,
    resolveMenuCommand,
    allRibbonCommandIds,
    MODULE_LABELS,
    MODULE_SPECS,
    CONTEXTUAL_TOOL_BADGES,
    MODULE_SHORT_BADGES,
    RIBBON_STYLE_LABELS,
    RIBBON_CATEGORY_ORDER,
    RIBBON_CATEGORY_TOOLS,
    DEFAULT_HWP_EDITOR_NODES,
    createEmptySlideStyleFields,
    createInitialSlideDeckState,
    createDefaultRibbonState,
    syncLocalRibbonStateFromBackend,
    formatPlatformShortcut,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
