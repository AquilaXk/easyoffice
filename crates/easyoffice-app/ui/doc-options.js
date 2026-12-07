(function (host) {
  "use strict";

  // 파일 ▸ 옵션 (`일반` · `표시` · `언어 교정` · `저장` · `고급`, PD-462 + PD-471).
  // Keeps every existing `표시` behavior 100% intact and adds official remaining tabs backed by localStorage
  // and wired to live editor state (author name/initials, auto-correct, default save format, ruler unit, drag-edit).

  const STORAGE_KEY = "easyoffice.doc-options";
  const TAB_MARKS_ATTR = "eoShowTabMarks";
  const RULER_UNIT_ATTR = "eoRulerUnit";
  const MARK_SWITCHES = [
    ["doc-opt-para-marks", "btn-toggle-para-marks", "showParaMarks"],
    ["doc-opt-ctrl-marks", "btn-toggle-ctrl-marks", "showCtrlMarks"],
  ];
  const SAVE_FORMATS = ["docx", "odt", "hwpx", "rtf"];
  const RULER_UNITS = ["cm", "mm", "in", "pt"];
  const PASTE_MODES = ["keep", "merge", "text"];

  const DEFAULTS = Object.freeze({
    // 표시 (PD-462)
    tabMarks: false,
    printBackground: false,
    // 일반
    userName: "작성자",
    userInitials: "",
    miniToolbar: true,
    // 언어 교정
    autoCorrectQuotes: false,
    autoCorrectArrows: false,
    autoCorrectCap: false,
    // 저장
    defaultSaveFormat: "docx",
    autoRecoverMinutes: 10,
    // 고급
    rulerUnit: "cm",
    dragDropEdit: true,
    defaultPasteMode: "keep",
  });

  let options = { ...DEFAULTS };

  function clampInt(v, lo, hi, fallback) {
    const n = Number(v);
    return Number.isInteger(n) && n >= lo && n <= hi ? n : fallback;
  }

  function cleanStr(v, maxLen, fallback) {
    const s = String(v ?? "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, maxLen);
    return s || fallback;
  }

  function load() {
    try {
      const raw = JSON.parse(host.localStorage?.getItem(STORAGE_KEY) ?? "null");
      if (!raw || typeof raw !== "object") {
        options = { ...DEFAULTS };
        return;
      }
      options = {
        tabMarks: raw.tabMarks === true,
        printBackground: raw.printBackground === true,
        userName: cleanStr(raw.userName, 64, DEFAULTS.userName),
        userInitials: cleanStr(raw.userInitials, 16, ""),
        miniToolbar: raw.miniToolbar !== false,
        autoCorrectQuotes: raw.autoCorrectQuotes === true,
        autoCorrectArrows: raw.autoCorrectArrows === true,
        autoCorrectCap: raw.autoCorrectCap === true,
        defaultSaveFormat: SAVE_FORMATS.includes(raw.defaultSaveFormat) ? raw.defaultSaveFormat : "docx",
        autoRecoverMinutes: clampInt(raw.autoRecoverMinutes, 1, 120, 10),
        rulerUnit: RULER_UNITS.includes(raw.rulerUnit) ? raw.rulerUnit : "cm",
        dragDropEdit: raw.dragDropEdit !== false,
        defaultPasteMode: PASTE_MODES.includes(raw.defaultPasteMode) ? raw.defaultPasteMode : "keep",
      };
    } catch {
      options = { ...DEFAULTS };
    }
  }

  function save() {
    try {
      host.localStorage?.setItem(STORAGE_KEY, JSON.stringify(options));
    } catch {
      // A blocked store keeps the choice for this session only.
    }
  }

  function applyDomOptions() {
    const root = host.document?.documentElement;
    if (root) {
      root.dataset[TAB_MARKS_ATTR] = String(options.tabMarks);
      root.dataset[RULER_UNIT_ATTR] = options.rulerUnit;
      root.dataset.eoMiniToolbar = String(options.miniToolbar);
      root.dataset.eoDragEdit = String(options.dragDropEdit);
    }
  }

  function autoCorrectText(text) {
    let out = String(text ?? "");
    if (options.autoCorrectArrows) {
      out = out.replace(/-->/g, "\u2192").replace(/<--/g, "\u2190").replace(/1\/2/g, "\u00BD").replace(/1\/4/g, "\u00BC").replace(/3\/4/g, "\u00BE");
    }
    if (options.autoCorrectQuotes) {
      out = out.replace(/(^|\s)"([^"]+)"/g, "$1\u201C$2\u201D");
    }
    if (options.autoCorrectCap && /^[a-z]/.test(out)) {
      out = out[0].toUpperCase() + out.slice(1);
    }
    return out;
  }

  function install(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;

    const tabs = Array.from(document.querySelectorAll("#doc-options-dialog .dialog-tab"));
    const panels = Array.from(document.querySelectorAll("#doc-options-dialog [data-opt-panel]"));
    const activateTab = (tabName) => {
      for (const tab of tabs) {
        const on = tab.dataset.optTab === tabName;
        tab.classList.toggle("active", on);
        tab.setAttribute("aria-selected", on ? "true" : "false");
      }
      for (const panel of panels) panel.hidden = panel.dataset.optPanel !== tabName;
    };
    for (const tab of tabs) {
      tab.addEventListener("click", () => activateTab(tab.dataset.optTab || "display"));
    }

    document.getElementById("btn-doc-opt-ok")?.addEventListener("click", () => {
      for (const [checkId, buttonId, key] of MARK_SWITCHES) {
        if (kit.checked(checkId) !== (env.editor?.dataset?.[key] === "true")) document.getElementById(buttonId)?.click();
      }
      options = {
        tabMarks: kit.checked("doc-opt-tab-marks"),
        printBackground: kit.checked("doc-opt-print-background"),
        userName: cleanStr(kit.val("doc-opt-user-name"), 64, DEFAULTS.userName),
        userInitials: cleanStr(kit.val("doc-opt-user-initials"), 16, ""),
        miniToolbar: kit.checked("doc-opt-mini-toolbar"),
        autoCorrectQuotes: kit.checked("doc-opt-ac-quotes"),
        autoCorrectArrows: kit.checked("doc-opt-ac-arrows"),
        autoCorrectCap: kit.checked("doc-opt-ac-cap"),
        defaultSaveFormat: SAVE_FORMATS.includes(kit.val("doc-opt-save-fmt")) ? kit.val("doc-opt-save-fmt") : "docx",
        autoRecoverMinutes: clampInt(kit.val("doc-opt-autorecover-min"), 1, 120, 10),
        rulerUnit: RULER_UNITS.includes(kit.val("doc-opt-ruler-unit")) ? kit.val("doc-opt-ruler-unit") : "cm",
        dragDropEdit: kit.checked("doc-opt-drag-edit"),
        defaultPasteMode: PASTE_MODES.includes(kit.val("doc-opt-paste-mode")) ? kit.val("doc-opt-paste-mode") : "keep",
      };
      save();
      applyDomOptions();
      kit.closeDialog("doc-options-dialog");
    });

    return (e) => {
      env = e;
      for (const [checkId, , key] of MARK_SWITCHES) kit.setChecked(checkId, e.editor?.dataset?.[key] === "true");
      kit.setChecked("doc-opt-tab-marks", options.tabMarks);
      kit.setChecked("doc-opt-print-background", options.printBackground);
      kit.setVal("doc-opt-user-name", options.userName);
      kit.setVal("doc-opt-user-initials", options.userInitials);
      kit.setChecked("doc-opt-mini-toolbar", options.miniToolbar);
      kit.setChecked("doc-opt-ac-quotes", options.autoCorrectQuotes);
      kit.setChecked("doc-opt-ac-arrows", options.autoCorrectArrows);
      kit.setChecked("doc-opt-ac-cap", options.autoCorrectCap);
      kit.setSelect("doc-opt-save-fmt", options.defaultSaveFormat);
      kit.setVal("doc-opt-autorecover-min", String(options.autoRecoverMinutes));
      kit.setSelect("doc-opt-ruler-unit", options.rulerUnit);
      kit.setChecked("doc-opt-drag-edit", options.dragDropEdit);
      kit.setSelect("doc-opt-paste-mode", options.defaultPasteMode);
      activateTab("display");
      kit.openDialog("doc-options-dialog");
    };
  }

  load();
  applyDomOptions();

  let open = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("doc-options", (env) => {
    open ??= install(env);
    open(env);
  });

  host.__EASYOFFICE_DOC_OPTIONS__ = {
    printBackground: () => options.printBackground,
    savePdfField: () => (options.printBackground ? { pdf: { printBackground: true } } : {}),
    getAll: () => ({ ...options }),
    userName: () => options.userName,
    defaultSaveFormat: () => options.defaultSaveFormat,
    rulerUnit: () => options.rulerUnit,
    autoCorrectText,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
