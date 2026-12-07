(function (host) {
  "use strict";

  // Document Design tab (`디자인 ▸ 테마·문서 서식…`, `#doc-design-dialog`, `PD-471`):
  // 테마 (8 built-in themes sharing DrawingML palettes with `slide-themes.js` / `sheet-theme-ui.js`),
  // 스타일 집합, 색, 글꼴, 단락 간격, 효과, and `기본값으로 설정`.

  const STORAGE_KEY = "easyoffice.doc-default-theme";
  const COLOR_SCHEMES = Object.freeze([
    { id: "office", name: "Office", colors: ["000000", "FFFFFF", "44546A", "E7E6E6", "4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47", "0563C1", "954F72"] },
    { id: "easyoffice", name: "EasyOffice", colors: ["000000", "FFFFFF", "1C1F2E", "EEF0F6", "4F5BD5", "7A5AF8", "2E9E6B", "D98E04", "C2410C", "0E7490", "2563EB", "7C3AED"] },
    { id: "facet", name: "패싯", colors: ["000000", "FFFFFF", "2C3C43", "EBEBEB", "90C226", "54A021", "E6B91E", "E76618", "C42F1A", "918655", "99CA3C", "B9D181"] },
    { id: "ion", name: "이온", colors: ["000000", "FFFFFF", "1B1F3B", "E5E7EB", "B01513", "EA6312", "E6B729", "6AAC90", "54849A", "9E5E9B", "58C1BA", "828282"] },
    { id: "organic", name: "유기적", colors: ["000000", "FFFFFF", "212121", "DADADA", "83992A", "3C9770", "44709D", "A23C33", "D97828", "DEB340", "7097D3", "9B8F7C"] },
    { id: "retrospect", name: "회고", colors: ["000000", "FFFFFF", "637052", "CCD1B9", "E48312", "BD582C", "865640", "9B8357", "C2BC80", "94A088", "E48312", "BD582C"] },
    { id: "slice", name: "슬라이스", colors: ["000000", "FFFFFF", "17375E", "DCE6F1", "052F61", "A50E82", "14967C", "6A9E1F", "E87D37", "C62324", "0563C1", "954F72"] },
    { id: "grayscale", name: "회색조", colors: ["000000", "FFFFFF", "333333", "E6E6E6", "595959", "7F7F7F", "A6A6A6", "BFBFBF", "D9D9D9", "404040", "404040", "7F7F7F"] },
  ]);

  const FONT_SCHEMES = Object.freeze([
    { id: "malgun", name: "맑은 고딕", majorFont: "맑은 고딕", minorFont: "맑은 고딕" },
    { id: "nanum", name: "나눔고딕", majorFont: "나눔고딕", minorFont: "나눔고딕" },
    { id: "noto", name: "본고딕 (Noto Sans KR)", majorFont: "Noto Sans KR", minorFont: "Noto Sans KR" },
    { id: "batang", name: "바탕", majorFont: "바탕", minorFont: "바탕" },
    { id: "dotum", name: "돋움", majorFont: "돋움", minorFont: "돋움" },
    { id: "calibri", name: "Calibri", majorFont: "Calibri", minorFont: "Calibri" },
  ]);

  const STYLE_SETS = Object.freeze([
    { id: "default", name: "기본", h1Pt: 20, h2Pt: 15, h1Bold: true },
    { id: "simple", name: "단순", h1Pt: 18, h2Pt: 14, h1Bold: false },
    { id: "modern", name: "현대적", h1Pt: 22, h2Pt: 16, h1Bold: true },
    { id: "formal", name: "공식", h1Pt: 17, h2Pt: 13, h1Bold: true },
    { id: "shaded", name: "음영", h1Pt: 19, h2Pt: 14, h1Bold: true },
  ]);

  const PARA_SPACINGS = Object.freeze([
    { id: "none", name: "공백 없음", line: "1.0", afterPt: 0 },
    { id: "compact", name: "좁게", line: "1.0", afterPt: 4 },
    { id: "tight", name: "보통(좁음)", line: "1.15", afterPt: 6 },
    { id: "open", name: "열림", line: "1.15", afterPt: 10 },
    { id: "relaxed", name: "넓게", line: "1.5", afterPt: 12 },
    { id: "double", name: "이중", line: "2.0", afterPt: 8 },
  ]);

  const EFFECTS = Object.freeze([
    { id: "office", name: "Office" },
    { id: "subtle", name: "미세한 효과" },
    { id: "moderate", name: "보통 효과" },
    { id: "intense", name: "강한 효과" },
  ]);

  const THEMES = Object.freeze([
    { id: "office", name: "Office", colorId: "office", fontId: "malgun", styleSet: "default", paraSpacing: "open", effect: "office" },
    { id: "easyoffice", name: "EasyOffice", colorId: "easyoffice", fontId: "malgun", styleSet: "modern", paraSpacing: "open", effect: "office" },
    { id: "facet", name: "패싯", colorId: "facet", fontId: "noto", styleSet: "modern", paraSpacing: "tight", effect: "moderate" },
    { id: "ion", name: "이온", colorId: "ion", fontId: "nanum", styleSet: "shaded", paraSpacing: "compact", effect: "intense" },
    { id: "organic", name: "유기적", colorId: "organic", fontId: "batang", styleSet: "formal", paraSpacing: "relaxed", effect: "subtle" },
    { id: "retrospect", name: "회고", colorId: "retrospect", fontId: "dotum", styleSet: "simple", paraSpacing: "tight", effect: "moderate" },
    { id: "slice", name: "슬라이스", colorId: "slice", fontId: "noto", styleSet: "shaded", paraSpacing: "open", effect: "intense" },
    { id: "grayscale", name: "회색조", colorId: "grayscale", fontId: "calibri", styleSet: "simple", paraSpacing: "none", effect: "subtle" },
  ]);

  const metaApi = () => host.__EASYOFFICE_SAVE_DOC_META__;
  const byIdIn = (list, id) => list.find((item) => item.id === id) || list[0];

  const feedback = (document, text) => {
    const el = document?.getElementById?.("status-command-feedback");
    if (el) el.textContent = text;
  };

  function applyThemeVisualToEditor(editor, docTheme) {
    if (!editor || !docTheme) return;
    const spacing = byIdIn(PARA_SPACINGS, docTheme.paraSpacing || "open");
    const styleSet = byIdIn(STYLE_SETS, docTheme.styleSet || "default");
    const accent1 = "#" + (docTheme.colors?.[4] || "4472C4");
    const accent2 = "#" + (docTheme.colors?.[5] || "ED7D31");
    editor.dataset.eoThemeName = docTheme.name;
    editor.dataset.eoThemeEffect = docTheme.effect || "office";
    editor.style.fontFamily = docTheme.minorFont;
    for (const h of editor.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
      h.style.fontFamily = docTheme.majorFont;
      h.style.color = h.tagName === "H1" ? accent1 : accent2;
      if (h.tagName === "H1") h.style.fontSize = styleSet.h1Pt + "pt";
      if (h.tagName === "H2") h.style.fontSize = styleSet.h2Pt + "pt";
      h.style.fontWeight = styleSet.h1Bold ? "700" : "400";
    }
    const helper = host.__EASYOFFICE_DOC_TABLE_RUNS__;
    for (const p of editor.querySelectorAll(":scope > p")) {
      p.style.lineHeight = spacing.line;
      if (helper?.writeSpacingPt) helper.writeSpacingPt(p, "after", spacing.afterPt);
      else p.style.marginBottom = spacing.afterPt + "pt";
    }
  }

  function applyTheme(env, docTheme, statusMsg) {
    const editor = env.editor;
    if (!editor) return false;
    const M = metaApi();
    env.runs.withUndo(() => {
      const cur = M.readWordMeta(editor.dataset.eoWordMeta);
      cur.docTheme = docTheme;
      const packed = M.packWordMeta(cur);
      if (packed) editor.dataset.eoWordMeta = packed;
      applyThemeVisualToEditor(editor, docTheme);
      return { changed: true };
    });
    feedback(env.document, statusMsg || "테마 적용: " + docTheme.name);
    return true;
  }

  let sessionDefaultTheme = null;

  function loadDefaultTheme() {
    try {
      const raw = JSON.parse(host.localStorage?.getItem(STORAGE_KEY) ?? "null");
      if (raw && typeof raw === "object" && Array.isArray(raw.colors) && raw.colors.length === 12) {
        return raw;
      }
    } catch {
      // Blocked storage falls back to session memory.
    }
    return sessionDefaultTheme;
  }

  function saveDefaultTheme(docTheme) {
    sessionDefaultTheme = docTheme;
    try {
      host.localStorage?.setItem(STORAGE_KEY, JSON.stringify(docTheme));
      return true;
    } catch {
      return false;
    }
  }

  function fillSelect(document, id, items) {
    const sel = document.getElementById(id);
    if (!sel || sel.children.length > 0) return;
    for (const item of items) {
      const opt = document.createElement("option");
      opt.value = item.id;
      opt.textContent = item.name;
      sel.appendChild(opt);
    }
  }

  function install(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;

    fillSelect(document, "doc-design-theme", THEMES);
    fillSelect(document, "doc-design-style-set", STYLE_SETS);
    fillSelect(document, "doc-design-colors", COLOR_SCHEMES);
    fillSelect(document, "doc-design-fonts", FONT_SCHEMES);
    fillSelect(document, "doc-design-spacing", PARA_SPACINGS);
    fillSelect(document, "doc-design-effect", EFFECTS);

    const buildFromForm = () => {
      const theme = byIdIn(THEMES, kit.val("doc-design-theme"));
      const color = byIdIn(COLOR_SCHEMES, kit.val("doc-design-colors"));
      const font = byIdIn(FONT_SCHEMES, kit.val("doc-design-fonts"));
      return {
        name: theme.name,
        colors: color.colors.slice(),
        majorFont: font.majorFont,
        minorFont: font.minorFont,
        styleSet: kit.val("doc-design-style-set") || "default",
        paraSpacing: kit.val("doc-design-spacing") || "open",
        effect: kit.val("doc-design-effect") || "office",
      };
    };

    document.getElementById("doc-design-theme")?.addEventListener("change", () => {
      const preset = byIdIn(THEMES, kit.val("doc-design-theme"));
      kit.setSelect("doc-design-colors", preset.colorId);
      kit.setSelect("doc-design-fonts", preset.fontId);
      kit.setSelect("doc-design-style-set", preset.styleSet);
      kit.setSelect("doc-design-spacing", preset.paraSpacing);
      kit.setSelect("doc-design-effect", preset.effect);
    });

    document.getElementById("btn-doc-design-default")?.addEventListener("click", () => {
      const built = buildFromForm();
      saveDefaultTheme(built);
      kit.note("doc-design-status", "기본값으로 설정 완료: " + built.name);
    });

    document.getElementById("btn-doc-design-ok")?.addEventListener("click", () => {
      const built = buildFromForm();
      applyTheme(env, built, "디자인 적용: " + built.name);
      kit.closeDialog("doc-design-dialog");
    });

    return (e) => {
      env = e;
      const stored = metaApi()?.readWordMeta?.(e.editor?.dataset?.eoWordMeta)?.docTheme || loadDefaultTheme();
      const matchedTheme = stored ? THEMES.find((t) => t.name === stored.name) || THEMES[0] : THEMES[0];
      const matchedColor = stored
        ? COLOR_SCHEMES.find((c) => c.colors[4] === stored.colors?.[4]) || byIdIn(COLOR_SCHEMES, matchedTheme.colorId)
        : byIdIn(COLOR_SCHEMES, matchedTheme.colorId);
      const matchedFont = stored
        ? FONT_SCHEMES.find((f) => f.minorFont === stored.minorFont) || byIdIn(FONT_SCHEMES, matchedTheme.fontId)
        : byIdIn(FONT_SCHEMES, matchedTheme.fontId);
      kit.setSelect("doc-design-theme", matchedTheme.id);
      kit.setSelect("doc-design-colors", matchedColor.id);
      kit.setSelect("doc-design-fonts", matchedFont.id);
      kit.setSelect("doc-design-style-set", stored?.styleSet || matchedTheme.styleSet);
      kit.setSelect("doc-design-spacing", stored?.paraSpacing || matchedTheme.paraSpacing);
      kit.setSelect("doc-design-effect", stored?.effect || matchedTheme.effect);
      kit.note("doc-design-status", "");
      kit.openDialog("doc-design-dialog");
    };
  }

  let open = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("doc-design", (env) => {
    open ??= install(env);
    open(env);
  });

  host.__EASYOFFICE_DOC_DESIGN__ = {
    THEMES,
    COLOR_SCHEMES,
    FONT_SCHEMES,
    STYLE_SETS,
    PARA_SPACINGS,
    EFFECTS,
    applyThemeVisualToEditor,
    loadDefaultTheme,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
