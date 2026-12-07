(function (host) {
  "use strict";

  // 디자인 ▸ 페이지 배경 ▸ 페이지 색, and the 페이지 테두리 tab of 테두리 및 음영 (PD-446). The color and the border are
  // settings of the document (`eoWordMeta.pageColor` and `.pageBorder`, `save-payload-doc-meta.js`), so one undo step takes
  // one dialog back and the workspace snapshots carry them. DOCX `w:background` and `w:pgBorders`, ODT page layout.
  // Reuse (구현 원칙 3단계): (1) the paragraph border's styles, widths, validation and CSS (`doc-word-blocks.js`), its dialog and
  // tabs (`doc-para-border.js`), the shared palette (`color-picker.js`) and the settings edit with undo (`doc-word-layout.js`);
  // (2) no library holds a page border; (3) the rest is plain DOM work. The border's room is a box on each page
  // (`doc-page-overlays.js` calls `showOn`), the color the editor's `--doc-page-color` that the page sheets inherit.
  // Not carried: art borders and options that surround the header and footer. Per-section page borders (`이 구역`)
  // ride in `eoWordMeta.sectionSetups` (`PD-474`).

  const SIDES = ["top", "right", "bottom", "left"];
  const PRESET_EFFECT = { box: "none", shadow: "shadow", threeD: "threeD" };
  const DEFAULT_SPACE_PT = 24;
  const PX_PER_PT = 96 / 72;
  const BORDER_CLASS = "eo-page-border";
  const meta = () => host.__EASYOFFICE_SAVE_DOC_META__;
  const blocks = () => host.__EASYOFFICE_DOC_WORD_BLOCKS__;
  const cap = (side) => side[0].toUpperCase() + side.slice(1);
  const px = (value) => Math.round(value * 100) / 100 + "px";
  const feedback = (env, text) => {
    const el = env.document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // The page color is printed and put in an exported PDF only when `파일 ▸ 옵션 ▸ 표시 ▸ 인쇄 옵션 ▸ 배경색 및 이미지 인쇄`
  // is on (`doc-options.js`, off by default; PD-462). The page border is always printed.

  // ---- on the page

  // The pixel width the paragraph border's CSS gives a line (`doc-word-blocks.js` `borderCss`).
  const widthPx = (line) => Math.max(line.style === "double" ? 3 : 1, Math.round((line.eighths / 8) * PX_PER_PT));

  // The color of the document's pages as the editor shows it: the pages and the flow inherit the variable.
  function syncColor(editor) {
    const color = meta().readWordMeta(editor?.dataset?.eoWordMeta).pageColor;
    if (!editor?.style) return;
    if (color) editor.style.setProperty("--doc-page-color", "#" + color);
    else editor.style.removeProperty("--doc-page-color");
  }

  // The box of the page border on `page`; `geo` is the page layout's (`pad*` are the margins in px), needed for the border
  // measured from the text. A page with no layout shows no border measured from the text.
  function showOn(document, page, border, geo) {
    if (!border || (border.fromText && !geo)) return;
    const box = document.createElement("div");
    box.className = BORDER_CLASS;
    box.setAttribute("aria-hidden", "true");
    box.dataset.eoEffect = border.effect;
    const pad = geo && { top: geo.padTop, right: geo.padRight, bottom: geo.padBottom, left: geo.padLeft };
    for (const side of SIDES) {
      const line = border[side];
      if (line) box.style["border" + cap(side)] = blocks().borderCss(line);
      const space = (line?.space ?? 0) * PX_PER_PT;
      const offset = border.fromText ? Math.max(0, pad[side] - space - (line ? widthPx(line) : 0)) : space;
      box.style[side] = px(offset);
    }
    page.appendChild(box);
  }

  // ---- 페이지 색

  function install(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const byId = (id) => document.getElementById(id);
    let env = env0;
    let chosen = "";
    const paintChip = (hex) => byId("doc-pc-color-host")?.querySelector(".dialog-swatch-chip")?.style.setProperty("--dialog-swatch", hex ? "#" + hex : "");
    const choose = (picked) => {
      chosen = /^#[0-9a-f]{6}$/i.test(picked) ? picked.slice(1).toUpperCase() : "";
      paintChip(chosen);
    };
    host.__EASYOFFICE_COLOR_PICKER__?.setupColorPicker(byId("doc-pc-color-host"), choose, { clear: true, clearLabel: "색 없음" });
    byId("btn-doc-pc-ok")?.addEventListener("click", () => {
      const changed = host.__EASYOFFICE_DOC_WORD_LAYOUT__.updateMeta(env, (settings) => {
        if (chosen) settings.pageColor = chosen;
        else delete settings.pageColor;
      });
      kit.closeDialog("doc-page-color-dialog");
      feedback(env, chosen ? "페이지 색 적용 완료" : changed ? "페이지 색을 지웠습니다" : "페이지 색이 그대로입니다");
    });
    return (e) => {
      env = e;
      chosen = meta().readWordMeta(e.editor.dataset.eoWordMeta).pageColor ?? "";
      kit.setVal("doc-pc-color", chosen ? "#" + chosen.toLowerCase() : "#ffffff");
      paintChip(chosen);
      kit.openDialog("doc-page-color-dialog");
    };
  }

  // ---- the 페이지 테두리 tab: `data-pg-*` controls in `#doc-para-border-dialog`; `doc-para-border.js` calls these.

  // The tab's state. `load(border)` shows a border; `read()` is the border the controls make, or null for 없음.
  function createPageTab(document) {
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const byId = (id) => document.getElementById(id);
    const all = (selector) => document.querySelectorAll("#doc-para-border-dialog " + selector);
    let sides = new Set();
    let effect = "none";
    let style = "single";
    let eighths = 4;
    let color = "";

    const lineOf = () => ({ style, eighths, color, space: Math.round(Number(kit.val("doc-pg-space"))) });
    const spaceOk = () => {
      const space = Math.round(Number(kit.val("doc-pg-space")));
      return Number.isFinite(space) && space >= 0 && space <= 31;
    };

    function paint() {
      const preview = byId("doc-pg-preview");
      if (preview) {
        const line = { ...lineOf(), space: 0, color };
        for (const side of SIDES) preview.style["border" + cap(side)] = sides.has(side) ? blocks().borderCss(line) : "";
        preview.dataset.eoEffect = effect;
      }
      const preset = sides.size === 0 ? "none" : sides.size === SIDES.length && effect === "none" ? "box" : sides.size === SIDES.length ? effect : "custom";
      for (const btn of all("[data-pg-preset]")) btn.setAttribute("aria-pressed", String(btn.dataset.pgPreset === preset));
      for (const btn of all("[data-pg-side]")) btn.setAttribute("aria-pressed", String(sides.has(btn.dataset.pgSide)));
      for (const item of all("[data-pg-style]")) item.setAttribute("aria-checked", String(item.dataset.pgStyle === style));
    }

    function load(border, scope = "whole") {
      const first = border && SIDES.map((s) => border[s]).find(Boolean);
      sides = new Set(border ? SIDES.filter((s) => border[s]) : []);
      effect = border?.effect ?? "none";
      style = first?.style ?? "single";
      eighths = first?.eighths ?? 4;
      color = first?.color ?? "";
      kit.setVal("doc-pg-color", "#" + (color || "000000").toLowerCase());
      kit.setSelect("doc-pg-width", String(eighths));
      kit.setSelect("doc-pg-from", border?.fromText ? "text" : "page");
      kit.setVal("doc-pg-space", String(first?.space ?? DEFAULT_SPACE_PT));
      kit.setSelect("doc-pg-apply-to", scope === "section" ? "section" : "whole");
      paint();
    }

    // The border the controls make: `{ border, scope }` (null for none), or `{ error }`.
    function read() {
      const scope = kit.val("doc-pg-apply-to") === "section" ? "section" : "whole";
      if (sides.size === 0) return { border: null, scope };
      if (!spaceOk()) return { error: "간격은 0에서 31pt 사이여야 합니다" };
      const line = lineOf();
      const border = { fromText: kit.val("doc-pg-from") === "text", effect };
      for (const side of SIDES) if (sides.has(side)) border[side] = { ...line };
      return { border, scope };
    }

    for (const btn of all("[data-pg-preset]")) {
      btn.addEventListener("click", () => {
        // 사용자 지정 names the state of the four side buttons; it changes nothing by itself.
        if (btn.dataset.pgPreset === "custom") return;
        const preset = btn.dataset.pgPreset;
        sides = new Set(preset === "none" ? [] : SIDES);
        effect = PRESET_EFFECT[preset] ?? "none";
        paint();
      });
    }
    for (const btn of all("[data-pg-side]")) {
      btn.addEventListener("click", () => {
        sides[sides.has(btn.dataset.pgSide) ? "delete" : "add"](btn.dataset.pgSide);
        // A shadow or a 3-D look belongs to the whole box.
        if (sides.size < SIDES.length) effect = "none";
        paint();
      });
    }
    for (const item of all("[data-pg-style]")) {
      item.addEventListener("click", () => {
        style = item.dataset.pgStyle;
        paint();
      });
    }
    byId("doc-pg-width")?.addEventListener("change", () => {
      eighths = Number(kit.val("doc-pg-width")) || 4;
      paint();
    });
    byId("doc-pg-color")?.addEventListener("input", () => {
      const picked = kit.val("doc-pg-color").replace("#", "").toUpperCase();
      color = picked === "000000" ? "" : picked;
      paint();
    });
    return { load, read, paint };
  }

  // Sets the page border from the tab; one undo step. `border` null removes it.
  // `scope === "section"` updates only `sectionSetups[sectionIdx]` (PD-474).
  function applyBorder(env, border, scope = "whole", sectionIdx = 0) {
    host.__EASYOFFICE_DOC_WORD_LAYOUT__.updateMeta(env, (settings) => {
      if (scope === "section") {
        const count = Math.max(meta().sectionCountOf?.(env.editor) ?? 1, sectionIdx + 1);
        const setups = Array.isArray(settings.sectionSetups) ? settings.sectionSetups.map((s) => ({ ...s })) : [];
        while (setups.length < count) setups.push({});
        const prevBorder = settings.pageBorder ?? null;
        for (let k = 0; k < setups.length; k += 1) {
          if (k !== sectionIdx && !Object.hasOwn(setups[k], "pageBorder")) {
            setups[k].pageBorder = prevBorder;
          }
        }
        setups[sectionIdx] = { ...setups[sectionIdx], pageBorder: border ?? null };
        settings.sectionSetups = setups;
        if (sectionIdx === 0) {
          if (border) settings.pageBorder = border;
          else delete settings.pageBorder;
        }
      } else {
        if (border) settings.pageBorder = border;
        else delete settings.pageBorder;
        if (Array.isArray(settings.sectionSetups)) {
          settings.sectionSetups = settings.sectionSetups.map((s) => {
            const next = { ...s };
            delete next.pageBorder;
            return next;
          });
          if (!settings.sectionSetups.some((s) => Object.keys(s).length > 0)) delete settings.sectionSetups;
        }
      }
    });
    feedback(env, border ? (scope === "section" ? "구역 페이지 테두리 적용 완료" : "페이지 테두리 적용 완료") : "페이지 테두리를 지웠습니다");
  }

  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  let openColor = null;
  commands?.register("layout-page-color", (env) => {
    openColor ??= install(env);
    openColor(env);
  });

  host.__EASYOFFICE_DOC_PAGE_LOOK__ = { BORDER_CLASS, syncColor, showOn, createPageTab, applyBorder };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
