(function (host) {
  "use strict";

  // 페이지 레이아웃 ▸ 테마 ▸ 테마 / 색 / 글꼴 / 효과 (PD-470).
  // Reuses `sheet-table-style.js` (`setTheme`/`getTheme`/`themeColors`, SpreadsheetML 12-slot order
  // `[lt1, dk1, lt2, dk2, accent1..6, hlink, folHlink]`) and `sheet-default-font.js` (`set`/`get`).
  // Color schemes mirror `slide-themes.js` re-ordered from DrawingML `[dk1, lt1, dk2, lt2, ...]` to SpreadsheetML.
  const DIALOG = "sheet-theme-dialog";

  const COLOR_SCHEMES = Object.freeze([
    {
      id: "office",
      name: "Office",
      colors: ["ffffff", "000000", "e7e6e6", "44546a", "4472c4", "ed7d31", "a5a5a5", "ffc000", "5b9bd5", "70ad47", "0563c1", "954f72"],
    },
    {
      id: "easyoffice",
      name: "EasyOffice",
      colors: ["ffffff", "000000", "eef0f6", "1c1f2e", "4f5bd5", "7a5af8", "2e9e6b", "d98e04", "c2410c", "0e7490", "2563eb", "7c3aed"],
    },
    {
      id: "facet",
      name: "패싯",
      colors: ["ffffff", "000000", "ebebeb", "2c3c43", "90c226", "54a021", "e6b91e", "e76618", "c42f1a", "918655", "99ca3c", "b9d181"],
    },
    {
      id: "ion",
      name: "이온",
      colors: ["ffffff", "000000", "e5e7eb", "1b1f3b", "b01513", "ea6312", "e6b729", "6aac90", "54849a", "9e5e9b", "58c1ba", "828282"],
    },
    {
      id: "organic",
      name: "유기적",
      colors: ["ffffff", "000000", "dadada", "212121", "83992a", "3c9770", "44709d", "a23c33", "d97828", "deb340", "7097d3", "9b8f7c"],
    },
    {
      id: "retrospect",
      name: "회고",
      colors: ["ffffff", "000000", "ccd1b9", "637052", "e48312", "bd582c", "865640", "9b8357", "c2bc80", "94a088", "e48312", "bd582c"],
    },
    {
      id: "slice",
      name: "슬라이스",
      colors: ["ffffff", "000000", "dce6f1", "17375e", "052f61", "a50e82", "14967c", "6a9e1f", "e87d37", "c62324", "0563c1", "954f72"],
    },
    {
      id: "grayscale",
      name: "회색조",
      colors: ["ffffff", "000000", "e6e6e6", "333333", "595959", "7f7f7f", "a6a6a6", "bfbfbf", "d9d9d9", "404040", "404040", "7f7f7f"],
    },
  ]);

  const FONT_SCHEMES = Object.freeze([
    { id: "malgun", name: "맑은 고딕 (기본)", fontName: "맑은 고딕", sizePt: 11 },
    { id: "nanum", name: "나눔고딕", fontName: "나눔고딕", sizePt: 11 },
    { id: "noto", name: "본고딕 (Noto Sans KR)", fontName: "Noto Sans KR", sizePt: 11 },
    { id: "batang", name: "바탕", fontName: "바탕", sizePt: 11 },
    { id: "dotum", name: "돋움", fontName: "돋움", sizePt: 10 },
    { id: "calibri", name: "Calibri", fontName: "Calibri", sizePt: 11 },
  ]);

  const EFFECT_PRESETS = Object.freeze([
    { id: "office", name: "Office", strokeWidthPt: 1.25 },
    { id: "subtle", name: "미세한 효과", strokeWidthPt: 0.75 },
    { id: "moderate", name: "보통 효과", strokeWidthPt: 1.5 },
    { id: "intense", name: "강한 효과", strokeWidthPt: 2.25 },
  ]);

  const THEMES = Object.freeze([
    { id: "office", name: "Office", colorId: "office", fontId: "malgun", effectId: "office" },
    { id: "easyoffice", name: "EasyOffice", colorId: "easyoffice", fontId: "malgun", effectId: "office" },
    { id: "facet", name: "패싯", colorId: "facet", fontId: "noto", effectId: "moderate" },
    { id: "ion", name: "이온", colorId: "ion", fontId: "nanum", effectId: "intense" },
    { id: "organic", name: "유기적", colorId: "organic", fontId: "batang", effectId: "subtle" },
    { id: "retrospect", name: "회고", colorId: "retrospect", fontId: "dotum", effectId: "moderate" },
    { id: "slice", name: "슬라이스", colorId: "slice", fontId: "noto", effectId: "intense" },
    { id: "grayscale", name: "회색조", colorId: "grayscale", fontId: "calibri", effectId: "subtle" },
  ]);

  function createSheetThemeUi(deps) {
    const {
      document,
      grid,
      commitIfEditing,
      focusAnchor,
      refreshWindowFromModel,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      kit,
      say,
    } = deps;

    const tableStyle = () => host.__EASYOFFICE_SHEET_TABLE_STYLE__;
    const defaultFont = () => host.__EASYOFFICE_SHEET_DEFAULT_FONT__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let activeEffectId = EFFECT_PRESETS[0].id;

    const findScheme = (list, id) => list.find((item) => item.id === id) || list[0];
    const getEffect = () => findScheme(EFFECT_PRESETS, activeEffectId);

    function currentCustomColors() {
      const cur = tableStyle()?.getTheme?.();
      if (!Array.isArray(cur) || cur.length !== 12) return null;
      const hit = COLOR_SCHEMES.find((s) => s.colors.every((hex, i) => hex === String(cur[i] || "").toLowerCase()));
      return hit ? null : cur.map((hex) => String(hex).toLowerCase());
    }

    function detectColorId() {
      const cur = tableStyle()?.themeColors?.() || COLOR_SCHEMES[0].colors;
      const hit = COLOR_SCHEMES.find((s) => s.colors.every((hex, i) => hex === String(cur[i] || "").toLowerCase()));
      if (hit) return hit.id;
      return currentCustomColors() ? "custom" : COLOR_SCHEMES[0].id;
    }

    function currentCustomFont() {
      const cur = defaultFont()?.get?.();
      if (!cur || !cur.name) return null;
      const hit = FONT_SCHEMES.find((f) => f.fontName === cur.name && f.sizePt === cur.size);
      return hit
        ? null
        : {
            id: "custom",
            name: `현재 통합 문서 글꼴 (${cur.name} ${cur.size}pt)`,
            fontName: cur.name,
            sizePt: cur.size,
            colPx: cur.colPx,
          };
    }

    function detectFontId() {
      const cur = defaultFont()?.get?.();
      if (!cur) return FONT_SCHEMES[0].id;
      const hit = FONT_SCHEMES.find((f) => f.fontName === cur.name && f.sizePt === cur.size);
      return hit ? hit.id : "custom";
    }

    function resolveColorScheme(colorId) {
      if (colorId === "custom") {
        const custom = currentCustomColors();
        if (custom) return { id: "custom", name: "현재 통합 문서 색", colors: custom };
      }
      return findScheme(COLOR_SCHEMES, colorId);
    }

    function resolveFontScheme(fontId) {
      if (fontId === "custom") {
        const custom = currentCustomFont();
        if (custom) return custom;
      }
      return findScheme(FONT_SCHEMES, fontId);
    }

    function renderPreview(colorId, fontId, effectId) {
      const cs = resolveColorScheme(colorId);
      const fs = resolveFontScheme(fontId);
      const ef = findScheme(EFFECT_PRESETS, effectId);
      const box = $("sheet-theme-preview");
      if (box) {
        const labels = ["강조 1", "강조 2", "강조 3", "강조 4", "강조 5", "강조 6"];
        box.replaceChildren(
          ...labels.map((label, i) => {
            const hex = cs.colors[4 + i];
            const chip = document.createElement("span");
            chip.className = "dialog-swatch-chip";
            chip.style.setProperty("--dialog-swatch", "#" + hex);
            chip.title = label + " #" + hex.toUpperCase();
            return chip;
          })
        );
      }
      const meta = $("sheet-theme-meta");
      if (meta) {
        meta.textContent = `${cs.name} · ${fs.fontName} ${fs.sizePt}pt · ${ef.name}`;
      }
    }

    async function applyThemeSelection({ colorId, fontId, effectId }) {
      const cs = resolveColorScheme(colorId);
      const fs = resolveFontScheme(fontId);
      const ef = findScheme(EFFECT_PRESETS, effectId);
      const nextColors = cs.id === "office" ? null : [...cs.colors];
      const nextFont = fs.fontName === "맑은 고딕" && fs.sizePt === 11 ? null : { name: fs.fontName, size: fs.sizePt };
      const curFont = defaultFont()?.get?.();
      const keepsWorkbookColPx = curFont && curFont.name === fs.fontName && curFont.size === fs.sizePt && Number.isInteger(curFont.colPx);
      const nextColPx = keepsWorkbookColPx ? curFont.colPx : defaultFont()?.STANDARD_COL_PX;
      activeEffectId = ef.id;
      await enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        const step = sheetHistory.begin({ parts: ["workbookTheme", "defaultFont"] });
        tableStyle()?.setTheme?.(nextColors);
        defaultFont()?.set?.(nextFont, nextColPx, document);
        sheetHistory.commit(step);
      });
      refreshWindowFromModel?.();
      grid.layoutChanged?.();
      host.__EASYOFFICE_SHEET_CHART_UI__?.syncLayer?.();
      say(`테마 적용: ${cs.name} (${fs.fontName}, ${ef.name})`);
      return true;
    }

    function open() {
      ensureBound();
      const custom = currentCustomColors();
      const colorOpts = COLOR_SCHEMES.map((c) => [c.id, c.name]);
      if (custom) colorOpts.unshift(["custom", "현재 통합 문서 색"]);
      const customFont = currentCustomFont();
      const fontOpts = FONT_SCHEMES.map((f) => [f.id, f.name]);
      if (customFont) fontOpts.unshift(["custom", customFont.name]);
      kit.fillOptions("sheet-theme-preset", THEMES.map((t) => [t.id, t.name]));
      kit.fillOptions("sheet-theme-colors", colorOpts);
      kit.fillOptions("sheet-theme-fonts", fontOpts);
      kit.fillOptions("sheet-theme-effects", EFFECT_PRESETS.map((e) => [e.id, e.name]));
      const colorId = detectColorId();
      const fontId = detectFontId();
      const preset = THEMES.find((t) => t.colorId === colorId && t.fontId === fontId) || THEMES.find((t) => t.colorId === colorId) || THEMES[0];
      kit.setSelect("sheet-theme-preset", preset.id);
      kit.setSelect("sheet-theme-colors", colorId);
      kit.setSelect("sheet-theme-fonts", fontId);
      kit.setSelect("sheet-theme-effects", activeEffectId);
      kit.note("sheet-theme-status", "");
      renderPreview(colorId, fontId, activeEffectId);
      if (!kit.openDialog(DIALOG)) return false;
      $("btn-sheet-theme-ok")?.focus?.();
      return true;
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      $("sheet-theme-preset")?.addEventListener("change", () => {
        const preset = findScheme(THEMES, kit.val("sheet-theme-preset"));
        kit.setSelect("sheet-theme-colors", preset.colorId);
        kit.setSelect("sheet-theme-fonts", preset.fontId);
        kit.setSelect("sheet-theme-effects", preset.effectId);
        renderPreview(preset.colorId, preset.fontId, preset.effectId);
      });
      for (const id of ["sheet-theme-colors", "sheet-theme-fonts", "sheet-theme-effects"]) {
        $(id)?.addEventListener("change", () => {
          renderPreview(kit.val("sheet-theme-colors"), kit.val("sheet-theme-fonts"), kit.val("sheet-theme-effects"));
        });
      }
      $("btn-sheet-theme-ok")?.addEventListener("click", () => {
        const spec = {
          colorId: kit.val("sheet-theme-colors"),
          fontId: kit.val("sheet-theme-fonts"),
          effectId: kit.val("sheet-theme-effects"),
        };
        kit.closeDialog(DIALOG);
        void applyThemeSelection(spec).then(() => focusAnchor?.());
      });
    }

    const actions = {
      "sheet-theme": () => Promise.resolve(open()),
    };

    const api = { bind: ensureBound, actions, open, applyThemeSelection, getEffect, THEMES, COLOR_SCHEMES, FONT_SCHEMES, EFFECT_PRESETS };
    host.__EASYOFFICE_SHEET_THEME__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_THEME_UI__ = createSheetThemeUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
