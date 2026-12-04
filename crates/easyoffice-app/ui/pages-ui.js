(function (host) {
  "use strict";

  // Format Inspector (`#pages-inspector`), DOC/HWP/Pages UI terminology sync,
  // and visual slide-layout wireframe thumbnails inside `#slide-layout-select`.
  function createPagesUi(deps = {}) {
    const doc = deps.document || host.document;
    let inspectorOpen = true;
    let sidebarKind = "format";
    let bound = false;

    const byId = (id) => doc?.getElementById?.(id) || null;
    // The indent fields (cm, the ruler's unit) of the 레이아웃 pane and the paragraph style each one writes.
    const PX_PER_CM = 96 / 2.54;
    const TWIPS_PER_CM = 1440 / 2.54;
    const TWIPS_PER_MM = 1440 / 25.4;
    const HWPUNIT_PER_TWIP = 5;
    const MAX_IMG_FILL_BYTES = 5 * 1024 * 1024;
    const SAFE_HEX_RE = /^#?([0-9a-fA-F]{6})$/;
    const SAFE_IMG_DATA_RE = /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/;
    const INDENT_FIELDS = [
      ["pages-insp-indent-first", "textIndent"],
      ["pages-insp-indent-left", "paddingLeft"],
      ["pages-insp-indent-right", "paddingRight"],
    ];
    const PAGES_DEFAULT_SETUP = { width: 11906, height: 16838, top: 1134, bottom: 1134, left: 1134, right: 1134, header: 709, footer: 850, gutter: 0, binding: 0 };
    const DOC_MARGIN_FIELDS = [
      ["pages-doc-margin-top", "top"],
      ["pages-doc-margin-bottom", "bottom"],
      ["pages-doc-margin-left", "left"],
      ["pages-doc-margin-right", "right"],
    ];
    const selectedBlocks = () => {
      const root = byId("doc-editor");
      const range = deps.getDocRuns?.()?.currentRange?.();
      return root && range ? host.__EASYOFFICE_DOC_RUNS__.blocksInRange(root, range) : [];
    };
    // The list kind of a paragraph: "ordered", "bullet", "task" or "" (not a list item).
    const listKindOf = (block) => {
      if (block?.tagName !== "LI") return "";
      if (block.parentNode?.tagName === "OL") return "ordered";
      return block.parentNode?.dataset?.eoList === "task" ? "task" : "bullet";
    };
    const isPagesActive = () =>
      byId("app")?.dataset?.docFlavor === "pages";

    function triggerCmd(cmd) {
      const target =
        doc.querySelector(`.md-item[data-studio-menu-cmd="${cmd}"]:not([hidden])`) ||
        doc.querySelector(`#icon-toolbar button[data-studio-cmd="${cmd}"]:not([hidden])`) ||
        doc.querySelector(`.md-item[data-studio-menu-cmd="${cmd}"]`);
      target?.click?.();
    }

    function setBtnState(btn, on) {
      if (!btn) return;
      btn.classList[on ? "add" : "remove"]("active");
      btn.setAttribute("aria-pressed", on ? "true" : "false");
    }

    function dispatchChange(el) {
      const ev = typeof host.Event === "function" ? new host.Event("change", { bubbles: true }) : { type: "change", bubbles: true };
      el.dispatchEvent(ev);
    }

    function currentPageSetup() {
      const raw = byId("doc-editor")?.dataset?.eoPage || "";
      const core = host.__EASYOFFICE_DOC_PAGE_SETUP_CORE__;
      return core?.parse?.(raw) || { ...PAGES_DEFAULT_SETUP };
    }

    function syncMarginSummary() {
      const box = byId("pages-insp-margin-summary");
      const raw = byId("doc-editor")?.dataset?.eoPage || "";
      const core = host.__EASYOFFICE_DOC_PAGE_SETUP_CORE__;
      const setup = core?.parse?.(raw);
      const cm = (tw) => (Math.round(((Number(tw) || 0) / TWIPS_PER_CM) * 10) / 10).toFixed(1);
      if (box) {
        box.textContent = setup
          ? `상단 ${cm(setup.top)} · 하단 ${cm(setup.bottom)} · 왼쪽 ${cm(setup.left)} · 오른쪽 ${cm(setup.right)} cm`
          : "상단 3.0 · 하단 2.5 · 왼쪽 2.5 · 오른쪽 2.5 cm";
      }
      const active = setup || PAGES_DEFAULT_SETUP;
      const paperSel = byId("pages-doc-paper");
      if (paperSel && doc.activeElement !== paperSel) {
        const matched = core?.matchPreset?.(active.width, active.height);
        paperSel.value = matched ? matched[0] : "A4";
        host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(paperSel);
      }
      const landscape = active.width > active.height;
      setBtnState(byId("btn-pages-doc-portrait"), !landscape);
      setBtnState(byId("btn-pages-doc-landscape"), landscape);
      for (const [id, key] of DOC_MARGIN_FIELDS) {
        const input = byId(id);
        if (input && doc.activeElement !== input) input.value = cm(active[key]);
      }
      const editor = byId("doc-editor");
      const hdrChk = byId("pages-doc-header-chk");
      if (hdrChk && editor && doc.activeElement !== hdrChk) {
        hdrChk.checked = Boolean(Array.from(editor.children || []).find((el) => el.tagName === "SECTION" && el.dataset?.eoHf === "header"));
      }
      const ftrChk = byId("pages-doc-footer-chk");
      if (ftrChk && editor && doc.activeElement !== ftrChk) {
        ftrChk.checked = Boolean(Array.from(editor.children || []).find((el) => el.tagName === "SECTION" && el.dataset?.eoHf === "footer"));
      }
    }

    function applyDocSidebarPage(mutator) {
      const editor = byId("doc-editor");
      const core = host.__EASYOFFICE_DOC_PAGE_SETUP_CORE__;
      const runs = deps.getDocRuns?.();
      if (!editor || !core) return false;
      const next = { ...currentPageSetup() };
      mutator(next, core);
      next.gutter = 0;
      next.header = Math.min(next.header ?? 0, next.top);
      next.footer = Math.min(next.footer ?? 0, next.bottom);
      const err = core.violation(next, "DOC", true);
      if (err) {
        const fb = byId("status-command-feedback");
        if (fb) fb.textContent = err;
        syncMarginSummary();
        return false;
      }
      const run = () => {
        if (core.encode(next) === editor.dataset.eoPage) return { changed: false };
        core.applyToEditor(editor, next);
        return { changed: true };
      };
      if (runs?.withUndo) runs.withUndo(run);
      else run();
      syncMarginSummary();
      return true;
    }

    function setHeaderFooterEnabled(kind, enabled) {
      const editor = byId("doc-editor");
      const runs = deps.getDocRuns?.();
      if (!editor) return;
      const existing = Array.from(editor.children || []).find((el) => el.tagName === "SECTION" && el.dataset?.eoHf === kind);
      if (enabled) {
        if (!existing) triggerCmd(kind === "header" ? "mod-header" : "mod-footer");
      } else if (existing) {
        const remove = () => {
          existing.remove();
          return { changed: true };
        };
        if (runs?.withUndo) runs.withUndo(remove);
        else remove();
      }
      syncMarginSummary();
    }

    function selectedRunElements() {
      const editor = byId("doc-editor");
      const runs = deps.getDocRuns?.();
      const docRuns = host.__EASYOFFICE_DOC_RUNS__;
      const range = runs?.currentRange?.();
      if (!editor || !docRuns || !range) return [];
      const textLen = (t) => String(t.data ?? t.nodeValue ?? "").length;
      const texts = docRuns.collectTextNodes(editor, editor).filter((t) => {
        if (!range.collapsed) {
          const cmpStart = docRuns.comparePoints(editor, t, textLen(t), range.startContainer, range.startOffset);
          const cmpEnd = docRuns.comparePoints(editor, t, 0, range.endContainer, range.endOffset);
          return cmpStart > 0 && cmpEnd < 0;
        }
        return t === range.startContainer;
      });
      const spans = new Set();
      for (const t of texts) {
        const parent = t.parentElement || t.parentNode;
        const runEl = parent?.classList?.contains?.("eo-run") ? parent : parent?.closest?.(".eo-run");
        if (runEl && editor.contains(runEl)) spans.add(runEl);
      }
      if (spans.size === 0) {
        for (const blk of selectedBlocks()) {
          for (const runEl of blk.querySelectorAll?.(".eo-run") || []) spans.add(runEl);
        }
      }
      return Array.from(spans);
    }

    function syncFillRows(mode) {
      const gradRow = byId("pages-insp-grad-row");
      const imgRow = byId("pages-insp-imgfill-row");
      if (gradRow) gradRow.hidden = mode !== "gradient";
      if (imgRow) imgRow.hidden = mode !== "image";
    }

    function applyTextFillMode(mode, imageDataUrl = null) {
      const runs = deps.getDocRuns?.();
      if (!runs) return false;
      syncFillRows(mode);
      if (mode === "solid") {
        const spans = selectedRunElements();
        runs.withUndo?.(() => {
          for (const span of spans) {
            span.classList.remove("eo-text-grad", "eo-text-img");
            delete span.dataset.eoTgrad;
            delete span.dataset.eoTimg;
            span.style.backgroundImage = "";
          }
          return { changed: spans.length > 0 };
        });
        const color = byId("pages-insp-textcolor")?.value || "#000000";
        runs.setColor?.("color", color);
        syncInspectorValues();
        return true;
      }
      if (mode === "gradient") {
        const m1 = SAFE_HEX_RE.exec(byId("pages-insp-grad-start")?.value || "");
        const m2 = SAFE_HEX_RE.exec(byId("pages-insp-grad-end")?.value || "");
        if (!m1 || !m2) return false;
        const startHex = m1[1].toUpperCase();
        const endHex = m2[1].toUpperCase();
        const rawAngle = Number(byId("pages-insp-grad-angle")?.value);
        const angle = Number.isFinite(rawAngle) ? Math.max(0, Math.min(360, Math.round(rawAngle))) : 90;
        runs.applyPatch?.({ color: startHex, tfill: startHex });
        const spans = selectedRunElements();
        runs.withUndo?.(() => {
          for (const span of spans) {
            span.classList.remove("eo-text-img");
            delete span.dataset.eoTimg;
            span.classList.add("eo-text-grad");
            span.dataset.eoTgrad = `${startHex},${endHex},${angle}`;
            span.style.backgroundImage = `linear-gradient(${angle}deg, #${startHex}, #${endHex})`;
          }
          return { changed: spans.length > 0 };
        });
        syncInspectorValues();
        return true;
      }
      if (mode === "image") {
        if (!imageDataUrl) return false;
        if (imageDataUrl.length > Math.ceil((MAX_IMG_FILL_BYTES * 4) / 3) + 64 || !SAFE_IMG_DATA_RE.test(imageDataUrl)) {
          const fb = byId("status-command-feedback");
          if (fb) fb.textContent = "지원하지 않거나 너무 큰 이미지입니다";
          return false;
        }
        runs.applyPatch?.({ tfill: "000000" });
        const spans = selectedRunElements();
        runs.withUndo?.(() => {
          for (const span of spans) {
            span.classList.remove("eo-text-grad");
            delete span.dataset.eoTgrad;
            span.classList.add("eo-text-img");
            span.dataset.eoTimg = "1";
            span.style.backgroundImage = `url("${imageDataUrl}")`;
          }
          return { changed: spans.length > 0 };
        });
        syncInspectorValues();
        return true;
      }
      return false;
    }

    function syncLayoutExtras(block) {
      const editor = byId("doc-editor");
      const colsMod = host.__EASYOFFICE_DOC_WORD_COLUMNS__;
      const colsInput = byId("pages-insp-cols");
      const gapInput = byId("pages-insp-col-gap");
      if (editor && colsInput && doc.activeElement !== colsInput) {
        colsInput.value = String(Math.max(1, Number.parseInt(editor.style.columnCount || "1", 10) || 1));
      }
      if (editor && gapInput && colsMod?.columnsOf && doc.activeElement !== gapInput) {
        const { gap } = colsMod.columnsOf(editor);
        gapInput.value = (gap / TWIPS_PER_MM).toFixed(1);
      }
      const tabSummary = byId("pages-insp-tab-summary");
      const blocksMod = host.__EASYOFFICE_DOC_WORD_BLOCKS__;
      if (tabSummary && blocksMod?.decodeTabs) {
        const stops = blocksMod.decodeTabs(block?.dataset?.eoTabs || "");
        tabSummary.textContent = stops.length > 0 ? stops.map((s) => `${(s.pos / TWIPS_PER_MM).toFixed(1)}mm`).join(", ") : "없음";
      }
    }

    function syncMorePane() {
      const runs = deps.getDocRuns?.();
      const editor = byId("doc-editor");
      const state = runs?.getState?.() || {};
      const fxMod = host.__EASYOFFICE_DOC_TEXT_FX__;
      const capsSel = byId("pages-insp-caps");
      if (capsSel && fxMod && doc.activeElement !== capsSel) {
        const p = fxMod.parts(Number.isInteger(state.textfx) ? state.textfx : 0);
        capsSel.value = p.allCaps ? "all" : p.smallCaps ? "small" : "none";
        host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(capsSel);
      }
      const ligSel = byId("pages-insp-ligatures");
      if (ligSel && doc.activeElement !== ligSel) {
        const lig = (Number.isInteger(state.opentype) ? state.opentype : 0) & 15;
        ligSel.value = [0, 1, 3, 15].includes(lig) ? String(lig) : "0";
        host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(ligSel);
      }
      const baseEl = byId("pages-insp-baseline");
      if (baseEl && doc.activeElement !== baseEl) {
        const halfPt = Number.isInteger(state.position) ? state.position : 0;
        baseEl.value = String(halfPt / 2);
      }
      const dcMod = host.__EASYOFFICE_DOC_DROP_CAP__;
      const pair = editor && runs && dcMod?.pairAt ? dcMod.pairAt({ editor, runs }) : null;
      const foundCap = dcMod?.capOf?.(pair?.cap);
      const dcChk = byId("pages-insp-dropcap");
      if (dcChk && doc.activeElement !== dcChk) dcChk.checked = Boolean(foundCap);
      const dcLines = byId("pages-insp-dropcap-lines");
      if (dcLines && doc.activeElement !== dcLines) dcLines.value = foundCap?.[1] || "3";
      const outChk = byId("pages-insp-outline");
      if (outChk && doc.activeElement !== outChk) outChk.checked = Boolean(state.toutline);
      const outCol = byId("pages-insp-outline-color");
      if (outCol && state.toutline && doc.activeElement !== outCol) outCol.value = `#${state.toutline}`;
      const shChk = byId("pages-insp-shadow");
      if (shChk && doc.activeElement !== shChk) shChk.checked = state.tshadow === true;
      const fillSel = byId("pages-insp-fill-mode");
      if (fillSel && doc.activeElement !== fillSel) {
        const spans = selectedRunElements();
        const mode = spans.some((s) => s.classList.contains("eo-text-img"))
          ? "image"
          : spans.some((s) => s.classList.contains("eo-text-grad"))
            ? "gradient"
            : "solid";
        if (mode !== "solid" || fillSel.value !== "image") {
          fillSel.value = mode;
          host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(fillSel);
          syncFillRows(mode);
        }
      }
    }

    function mirrorSelect(srcId, dstId) {
      const src = byId(srcId);
      const dst = byId(dstId);
      if (!src || !dst) return;
      const srcOpts = Array.from(src.options || []);
      const dstOpts = Array.from(dst.options || []);
      const same =
        srcOpts.length === dstOpts.length &&
        srcOpts.every((o, i) => dstOpts[i]?.value === o.value && dstOpts[i]?.textContent === o.textContent);
      if (!same) {
        while (dst.firstChild) dst.removeChild(dst.firstChild);
        for (const o of srcOpts) {
          const opt = doc.createElement("option");
          opt.value = o.value;
          opt.textContent = o.textContent;
          dst.appendChild(opt);
        }
      }
      if (dst.value !== src.value) dst.value = src.value;
      host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(dst);
    }

    // 간격: the kind popup (줄, 최소, 고정, 줄 사이) and its amount, in lines for 줄 and in points for the rest.
    const LINE_AMOUNT_LIMITS = { multiple: [0.1, 5, 0.1], atLeast: [1, 1584, 1], exact: [1, 1584, 1], between: [0, 1584, 1] };
    const LINE_KIND_START = { atLeast: "16", exact: "16", between: "0" };
    const lineKinds = () => host.__EASYOFFICE_DOC_LINE_SPACING__;

    function syncLineSpacing(block) {
      const kindEl = byId("pages-insp-linekind");
      const amountEl = byId("pages-insp-lineamount");
      const spec = deps.getDocRuns?.()?.lineSpecOf?.(block);
      if (!kindEl || !amountEl || !spec) return;
      if (doc.activeElement !== kindEl) {
        kindEl.value = spec.kind;
        host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(kindEl);
      }
      const [min, max, step] = LINE_AMOUNT_LIMITS[spec.kind];
      Object.assign(amountEl, { min: String(min), max: String(max), step: String(step) });
      byId("pages-insp-lineunit").hidden = spec.kind === "multiple";
      if (doc.activeElement !== amountEl) amountEl.value = lineKinds().amountOf(spec.kind, spec.value);
    }

    // 문자 간격: percent of the font size on the screen, twips in the run (the selection's size, else the 10 pt default).
    const DEFAULT_HALF_PT = 20;
    const sizeHalfPt = (state) => (Number.isInteger(state?.size) ? state.size : DEFAULT_HALF_PT);

    function syncCharSpacing(force = false) {
      const el = byId("pages-insp-spacing");
      if (!el || (!force && doc.activeElement === el)) return;
      const state = deps.getDocRuns?.()?.getState?.();
      const twips = Number.isInteger(state?.spacing) ? state.spacing : 0;
      el.value = String(Math.round((twips * 100) / (sizeHalfPt(state) * 10)));
    }

    // A value outside the field's range (the `min` and `max` of the input) is cut to it and shown cut, as the official app
    // does; text that is not a number changes nothing and the field goes back to the selection's value.
    const CHAR_SPACING_PERCENT = [-50, 500];
    const MAX_SPACING_TWIPS = 31680; // the model's largest letter spacing (`doc-runs.js`)

    function applyCharSpacing(el) {
      const runs = deps.getDocRuns?.();
      const percent = el.value.trim() === "" ? NaN : Number(el.value);
      if (!runs || !Number.isFinite(percent)) {
        syncCharSpacing(true);
        return;
      }
      const [min, max] = CHAR_SPACING_PERCENT;
      const clamped = Math.min(Math.max(Math.round(percent), min), max);
      // A large size makes even the range's end more twips than the model keeps: cut to that too and show what applies.
      const size = sizeHalfPt(runs.getState?.());
      const twips = Math.max(-MAX_SPACING_TWIPS, Math.min(MAX_SPACING_TWIPS, Math.round((clamped / 100) * size * 10)));
      el.value = String(Math.round((twips * 100) / (size * 10)));
      runs.applyPatch?.({ spacing: twips });
      syncInspectorValues();
    }

    // The style popup above the 서체 포맷 buttons lists the variants of the selection's font (PD-368).
    const fontStyles = host.__EASYOFFICE_CREATE_DOC_FONT_STYLES__?.({ systemFonts: deps.systemFonts });

    function syncFontStyle() {
      const select = byId("pages-insp-face");
      if (select && fontStyles && doc.activeElement !== select) void fontStyles.sync(select, deps.getDocRuns?.()?.getState?.());
    }

    async function applyFontStyle(select) {
      const patch = await fontStyles?.patchFor(select.dataset.eoFamily, select.value);
      if (patch) deps.getDocRuns?.()?.applyPatch?.(patch);
      syncInspectorValues();
    }

    function applyLineSpacing(kind, amountText) {
      const value = lineKinds().valueOf(kind, amountText);
      if (value !== null) deps.getDocRuns?.()?.setLineSpacingRule?.(kind, value);
      syncInspectorValues();
    }

    function syncInspectorValues() {
      if (!byId("pages-inspector")) return;
      mirrorSelect("doc-style-select", "pages-insp-style");
      mirrorSelect("doc-font-select", "pages-insp-font");
      const sizeSrc = byId("doc-font-size-input");
      const sizeDst = byId("pages-insp-size");
      if (sizeSrc && sizeDst && doc.activeElement !== sizeDst) sizeDst.value = sizeSrc.value;
      for (const [key, srcId] of [
        ["bold", "btn-stylebar-bold"],
        ["italic", "btn-stylebar-italic"],
        ["underline", "btn-stylebar-underline"],
        ["strike", "btn-stylebar-strike"],
      ]) {
        const src = byId(srcId);
        const btn = doc.querySelector(`[data-pages-style-btn="${key}"]`);
        setBtnState(btn, src?.getAttribute("aria-pressed") === "true" || src?.classList?.contains("active"));
      }
      for (const mode of ["left", "center", "right", "justify"]) {
        const src = byId("btn-align-" + mode);
        const btn = doc.querySelector(`[data-pages-align-btn="${mode}"]`);
        setBtnState(btn, src?.classList?.contains("active"));
      }
      for (const [dstId, srcId] of [["pages-insp-space-before", "doc-space-before-input"], ["pages-insp-space-after", "doc-space-after-input"]]) {
        const src = byId(srcId);
        const dst = byId(dstId);
        if (src && dst && doc.activeElement !== dst) dst.value = src.value;
      }
      const block = selectedBlocks()[0];
      syncLineSpacing(block);
      syncCharSpacing();
      syncFontStyle();
      const listSel = byId("pages-insp-list");
      if (listSel && doc.activeElement !== listSel) {
        const kind = listKindOf(block);
        listSel.value = kind === "task" ? "" : kind;
        host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(listSel);
      }
      for (const [id, prop] of INDENT_FIELDS) {
        const el = byId(id);
        if (el && block && doc.activeElement !== el) el.value = String(Math.round((Number.parseInt(block.style[prop] || "0", 10) / PX_PER_CM) * 10) / 10);
      }
      syncLayoutExtras(block);
      syncMorePane();
      syncMarginSummary();
    }

    function syncProductLabels(mod, isPages) {
      const corner = byId("ruler-corner");
      if (corner) corner.textContent = mod === "HWP" ? "mm" : "cm";
      const hwp = mod === "HWP";
      const setTitle = (id, text) => {
        const el = byId(id);
        if (el) el.textContent = text;
      };
      setTitle("doc-cell-border-title", hwp ? "셀 테두리/배경" : "테두리 및 음영");
      setTitle("doc-table-props-title", hwp ? "표/셀 속성" : "표 속성");
      setTitle("symbol-picker-title", hwp ? "문자표" : "기호");
      const btnText = (sel, lbl, title) => {
        const btn = doc.querySelector(sel);
        if (!btn) return;
        const span = btn.querySelector(".tb-label");
        if (span) span.textContent = lbl;
        btn.setAttribute("title", title);
        btn.setAttribute("aria-label", title);
      };
      btnText('#icon-toolbar [data-studio-cmd="para-numbering"]', hwp ? "문단\n번호" : "번호\n매기기", hwp ? "문단 번호" : "번호 매기기");
      btnText('#icon-toolbar [data-studio-cmd="para-bullet"]', hwp ? "글머리\n표" : "글머리\n기호", hwp ? "글머리표" : "글머리 기호");
      btnText('#icon-toolbar [data-studio-cmd="mod-symbol"]', hwp ? "문자표" : "기호", hwp ? "문자표" : "기호");
      btnText(
        '#icon-toolbar [data-studio-cmd="para-shape"]',
        hwp ? "양쪽\n정렬" : isPages ? "좌우\n정렬" : "양쪽\n맞춤",
        hwp ? "양쪽 정렬" : isPages ? "좌우 정렬" : "양쪽 맞춤",
      );
      btnText(
        '#icon-toolbar [data-studio-cmd="indent-in"]',
        hwp ? "한 수준\n증가" : isPages ? "들여쓰기\n증가" : "들여쓰기\n늘림",
        hwp ? "한 수준 증가" : isPages ? "들여쓰기 단계 증가" : "들여쓰기 늘림",
      );
      btnText(
        '#icon-toolbar [data-studio-cmd="indent-out"]',
        hwp ? "한 수준\n감소" : isPages ? "들여쓰기\n감소" : "들여쓰기\n줄임",
        hwp ? "한 수준 감소" : isPages ? "들여쓰기 단계 감소" : "들여쓰기 줄임",
      );
      // The Pages window has one button for the marks (the next one): 보이지 않는 요소 보기.
      btnText('#icon-toolbar #btn-toggle-ctrl-marks', hwp ? "조판\n부호" : "모든\n서식 표시", hwp ? "조판 부호 표시" : "모든 서식 표시");
      btnText(
        '#icon-toolbar #btn-toggle-para-marks',
        hwp ? "문단\n부호" : isPages ? "보이지\n않는 요소" : "단락\n표시",
        hwp ? "문단 부호 표시" : isPages ? "보이지 않는 요소 보기" : "단락 표시",
      );
      btnText('#icon-toolbar #btn-toggle-doc-grid', hwp ? "격자\n보기" : "눈금선", hwp ? "격자 보기" : "눈금선 보기");
      btnText('#icon-toolbar [data-studio-cmd="insert-table"]', "표", hwp ? "표 만들기" : "표 삽입");
      btnText('#icon-toolbar [data-studio-cmd="insert-image"]', isPages ? "이미지" : "그림", isPages ? "이미지" : "그림");
      btnText('#icon-toolbar [data-studio-cmd="insert-link"]', hwp ? "하이퍼\n링크" : "링크", hwp ? "하이퍼링크" : "링크");
      // The word processor's 삽입 tab names the notes and the contents button 각주 삽입, 미주 삽입 and 목차 (the 참조 tab); the
      // Pages window keeps its own 각주, 미주 and 자동 목차 생성.
      const word = mod === "DOC" && !isPages;
      btnText('#icon-toolbar [data-studio-cmd="mod-footnote"]', word ? "각주\n삽입" : "각주", word ? "각주 삽입" : "각주");
      btnText('#icon-toolbar [data-studio-cmd="mod-endnote"]', word ? "미주\n삽입" : "미주", word ? "미주 삽입" : "미주");
      for (const [cmd, wordText, baseText] of [
        ["mod-footnote", "각주 삽입", "각주"],
        ["mod-endnote", "미주 삽입", "미주"],
        ["doc-mod-toc", "목차", "자동 목차 생성"],
      ]) {
        for (const label of doc.querySelectorAll(`.md-item[data-studio-menu-cmd="${cmd}"] .md-label`)) label.textContent = word ? wordText : baseText;
      }
      syncPagesDialogTerms(isPages, hwp);
      const alignSuffix = hwp || isPages ? "정렬" : "맞춤";
      const justifyWord = hwp ? "양쪽 정렬" : isPages ? "좌우 정렬" : "양쪽 맞춤";
      for (const [id, text] of [
        ["btn-align-left", `왼쪽 ${alignSuffix}`],
        ["btn-align-center", `가운데 ${alignSuffix}`],
        ["btn-align-right", `오른쪽 ${alignSuffix}`],
        ["btn-align-justify", justifyWord],
      ]) {
        const el = byId(id);
        if (!el) continue;
        el.setAttribute("title", text);
        el.setAttribute("aria-label", text);
      }
      for (const [key, title] of [["bold", "볼드체"], ["italic", "이탤릭체"], ["underline", "밑줄체"], ["strike", "취소선"]]) {
        const el = doc.querySelector(`[data-pages-style-btn="${key}"]`);
        if (!el) continue;
        el.setAttribute("title", title);
        el.setAttribute("aria-label", title);
      }
      syncWordTerms(mod === "DOC" && !isPages, hwp, isPages);
    }

    // The names the dialogs of the commands this window shares with the word processor take here (PD-399): the reference
    // app's 북마크, 워터마크, 주석 and 프린트.
    function syncPagesDialogTerms(isPages, hwp = false) {
      const terms = [
        ["#doc-font-dialog-title", "서체 윈도우", hwp ? "글자 모양" : "글꼴"],
        ["#doc-paragraph-dialog-title", "단락", hwp ? "문단 모양" : "단락"],
        ["#doc-bookmark-title", "북마크", "책갈피"],
        ['label[for="doc-bm-name"]', "북마크 이름(B)", "책갈피 이름(B)"],
        ["#doc-wm-title", "워터마크", "인쇄된 워터마크"],
        ["#doc-comment-dialog-title", "주석 추가", "새 메모"],
        [".print-preview-title", "프린트 미리 보기", "인쇄 미리 보기"],
        ["#btn-pp-print", "프린트", "인쇄"],
      ];
      for (const [selector, pagesText, base] of terms) {
        const el = doc.querySelector(selector);
        if (el) el.textContent = isPages ? pagesText : base;
      }
      doc.querySelector("#doc-bm-list")?.setAttribute("aria-label", isPages ? "북마크 목록" : "책갈피 목록");
      doc.querySelector("#print-preview-pane")?.setAttribute("aria-label", isPages ? "프린트 미리 보기" : "인쇄 미리 보기");
    }

    // Word terms of the style bar, the zoom buttons and the header/footer tools (DOC only); the other products keep the base words.
    // The Pages window takes the reference app's words for the colors, the highlight, the size and the page number fields.
    function syncWordTerms(word, hwp, pages = false) {
      const colorWord = word ? "글꼴 색" : pages ? "텍스트 색상" : "글자 색";
      const highlightWord = word ? "텍스트 강조 색" : pages ? "하이라이트" : "형광펜";
      const sizeWord = hwp || word ? "글꼴 크기" : pages ? "서체 크기" : "글자 크기";
      const labels = [
        ["#btn-stylebar-textcolor", `${colorWord} 적용`, colorWord],
        ["#doc-textcolor-host .sb-color-arrow", `${colorWord} 선택`],
        ["#doc-textcolor-input", `${colorWord} 선택`],
        ["#btn-stylebar-highlight", `${highlightWord} 적용`, highlightWord],
        ["#doc-highlight-host .sb-color-arrow", `${highlightWord} 선택`],
        ["#doc-highlight-input", `${highlightWord} 선택`],
        ["#doc-font-size-input", sizeWord],
        ["#btn-size-up", `${sizeWord} 크게`],
        ["#btn-size-down", `${sizeWord} 작게`],
        ["#btn-zoom-fit-width", word ? "페이지 너비" : "폭 맞춤"],
        ["#btn-zoom-fit-page", word ? "한 페이지" : "쪽 맞춤"],
        // The Pages window gives ⇧⌘K to 주석 추가 (PD-400), so the copilot is the toolbar button only.
        ["#btn-copilot-toggle", "코파일럿", pages ? "코파일럿" : "코파일럿 (Ctrl+Shift+K)"],
        ['[data-hf-action="page-number"]', word || pages ? "페이지 번호 삽입" : "쪽 번호 삽입"],
        ['[data-hf-action="total-pages"]', word || pages ? "페이지 수 삽입" : "총 쪽수 삽입"],
      ];
      for (const [selector, label, title = label] of labels) {
        const el = doc.querySelector(selector);
        if (!el) continue;
        el.setAttribute("title", title);
        el.setAttribute("aria-label", label);
      }
      for (const [action, text] of [["page-number", word || pages ? "페이지 번호" : "쪽번호"], ["total-pages", word || pages ? "페이지 수" : "총쪽수"]]) {
        const label = doc.querySelector(`[data-hf-action="${action}"] .tb-label`);
        if (label) label.textContent = text;
      }
    }

    function sync(mod) {
      const app = byId("app");
      const editor = byId("doc-editor");
      const embed = app?.dataset?.hwpEmbed === "true";
      const start = app?.dataset?.windowKind === "start";
      const isPages = mod === "DOC" && !embed && !start && editor?.dataset?.eoDocFlavor === "pages";
      if (app) {
        if (isPages) app.dataset.docFlavor = "pages";
        else delete app.dataset.docFlavor;
      }
      const insp = byId("pages-inspector");
      if (insp) insp.hidden = !(isPages && inspectorOpen);
      const toggleItem = doc.querySelector("[data-pages-inspector-toggle]");
      if (toggleItem) toggleItem.setAttribute("aria-checked", isPages && inspectorOpen ? "true" : "false");
      syncSidebarKind();
      syncProductLabels(mod, isPages);
      if (isPages) syncInspectorValues();
      host.__EASYOFFICE_TOOLBAR_SCROLL__?.refreshAll?.(doc);
    }

    function enhanceSlideLayoutPicker() {
      const root = doc?.querySelector?.('.custom-select[data-select-id="slide-layout-select"]');
      if (!root) return;
      const menu = root.querySelector(".custom-select-menu");
      if (menu) menu.classList.add("slide-layout-grid-menu");
      for (const row of root.querySelectorAll(".custom-select-option")) {
        if (row.querySelector(".slide-layout-thumb")) continue;
        const thumb = doc.createElement("span");
        thumb.className = "slide-layout-thumb";
        thumb.dataset.thumb = row.dataset.value || "blank";
        thumb.setAttribute("aria-hidden", "true");
        const boxA = doc.createElement("span");
        boxA.className = "slt-a";
        const boxB = doc.createElement("span");
        boxB.className = "slt-b";
        thumb.appendChild(boxA);
        thumb.appendChild(boxB);
        row.insertBefore(thumb, row.firstChild || null);
      }
    }

    // 포맷 sidebar: the 스타일 and 레이아웃 buttons at its top each show their own sections.
    function switchTab(tabName) {
      for (const btn of doc.querySelectorAll("[data-pages-tab]")) {
        const active = btn.dataset.pagesTab === tabName;
        btn.classList[active ? "add" : "remove"]("active");
        btn.setAttribute("aria-selected", active ? "true" : "false");
      }
      for (const pane of doc.querySelectorAll("#pages-format-sidebar [data-pages-pane]")) {
        pane.hidden = pane.dataset.pagesPane !== tabName;
      }
    }

    // The toolbar's 포맷 and 문서 buttons each open their own sidebar; the button of the open one closes it.
    function showSidebar(kind) {
      inspectorOpen = !(inspectorOpen && sidebarKind === kind);
      sidebarKind = kind;
      if (isPagesActive()) sync("DOC");
    }

    function syncSidebarKind() {
      const insp = byId("pages-inspector");
      if (insp) insp.dataset.pagesSidebar = sidebarKind;
      for (const pane of doc.querySelectorAll("[data-pages-sidebar-pane]")) pane.hidden = pane.dataset.pagesSidebarPane !== sidebarKind;
      const title = byId("pages-inspector-title");
      if (title) title.textContent = sidebarKind === "document" ? "문서" : "포맷";
      for (const btn of doc.querySelectorAll("[data-pages-sidebar-toggle]")) {
        btn.setAttribute("aria-pressed", inspectorOpen && btn.dataset.pagesSidebarToggle === sidebarKind ? "true" : "false");
      }
    }

    function bind() {
      if (bound || !doc) return;
      bound = true;
      enhanceSlideLayoutPicker();
      for (const tabBtn of doc.querySelectorAll("[data-pages-tab]")) {
        tabBtn.addEventListener("click", () => switchTab(tabBtn.dataset.pagesTab));
      }
      for (const btn of doc.querySelectorAll("[data-pages-sidebar-toggle]")) {
        btn.addEventListener("click", () => showSidebar(btn.dataset.pagesSidebarToggle));
      }
      byId("btn-pages-inspector-close")?.addEventListener("click", () => {
        inspectorOpen = false;
        if (isPagesActive()) sync("DOC");
      });
      doc.querySelector("[data-pages-inspector-toggle]")?.addEventListener("click", () => {
        inspectorOpen = !inspectorOpen;
        if (isPagesActive()) sync("DOC");
      });
      byId("pages-insp-textcolor")?.addEventListener("change", (ev) => {
        deps.getDocRuns?.()?.setColor?.("color", ev.target.value);
        syncInspectorValues();
      });
      // 구분점 및 목록: the list kind the popup names (없음 takes the paragraphs out of their list).
      byId("pages-insp-list")?.addEventListener("change", (ev) => {
        const runs = deps.getDocRuns?.();
        const now = listKindOf(selectedBlocks()[0]);
        const want = ev.target.value;
        if (runs && want !== now) runs.toggleList(want || now);
        syncInspectorValues();
      });
      for (const [id, which] of [["pages-insp-space-before", "before"], ["pages-insp-space-after", "after"]]) {
        byId(id)?.addEventListener("change", (ev) => {
          deps.getDocRuns?.()?.setSpacing?.(which, ev.target.value);
          syncInspectorValues();
        });
      }
      for (const [id, prop] of INDENT_FIELDS) {
        byId(id)?.addEventListener("change", (ev) => {
          const runs = deps.getDocRuns?.();
          const px = Number(ev.target.value) * PX_PER_CM;
          if (runs && Number.isFinite(px)) runs.withUndo(() => ({ changed: runs.setBlockIndent(prop, px) > 0 }));
          syncInspectorValues();
        });
      }
      for (const btn of doc.querySelectorAll("[data-pages-indent-btn]")) {
        btn.addEventListener("click", () => {
          triggerCmd(btn.dataset.pagesIndentBtn);
          syncInspectorValues();
        });
      }
      byId("pages-insp-linekind")?.addEventListener("change", (ev) => {
        const kind = ev.target.value;
        const fallback = kind === "multiple" ? lineKinds().amountOf("multiple", deps.getDocRuns?.()?.lineSpecOf?.(null)?.value ?? 108) : LINE_KIND_START[kind];
        applyLineSpacing(kind, fallback);
      });
      byId("pages-insp-spacing")?.addEventListener("change", (ev) => applyCharSpacing(ev.target));
      byId("pages-insp-face")?.addEventListener("change", (ev) => void applyFontStyle(ev.target));
      byId("pages-insp-lineamount")?.addEventListener("change", (ev) => applyLineSpacing(byId("pages-insp-linekind").value, ev.target.value));
      for (const [inspId, srcId] of [
        ["pages-insp-style", "doc-style-select"],
        ["pages-insp-font", "doc-font-select"],
      ]) {
        byId(inspId)?.addEventListener("change", () => {
          const inspEl = byId(inspId);
          const srcEl = byId(srcId);
          if (!inspEl || !srcEl) return;
          srcEl.value = inspEl.value;
          dispatchChange(srcEl);
          syncInspectorValues();
        });
      }
      const inspSize = byId("pages-insp-size");
      inspSize?.addEventListener("change", () => {
        const srcSize = byId("doc-font-size-input");
        if (!srcSize || !inspSize) return;
        srcSize.value = inspSize.value;
        dispatchChange(srcSize);
      });
      for (const btn of doc.querySelectorAll("[data-pages-style-btn]")) {
        btn.addEventListener("click", () => {
          byId("btn-stylebar-" + btn.dataset.pagesStyleBtn)?.click?.();
          syncInspectorValues();
        });
      }
      for (const btn of doc.querySelectorAll("[data-pages-align-btn]")) {
        btn.addEventListener("click", () => {
          byId("btn-align-" + btn.dataset.pagesAlignBtn)?.click?.();
          syncInspectorValues();
        });
      }
      byId("btn-pages-insp-setup")?.addEventListener("click", () => triggerCmd("layout-paper"));
      byId("btn-pages-insp-header")?.addEventListener("click", () => triggerCmd("mod-header"));
      byId("btn-pages-insp-footer")?.addEventListener("click", () => triggerCmd("mod-footer"));
      byId("pages-insp-fill-mode")?.addEventListener("change", (ev) => {
        const mode = ev.target.value;
        syncFillRows(mode);
        if (mode === "solid" || mode === "gradient") applyTextFillMode(mode);
      });
      for (const id of ["pages-insp-grad-start", "pages-insp-grad-end", "pages-insp-grad-angle"]) {
        byId(id)?.addEventListener("change", () => {
          if (byId("pages-insp-fill-mode")?.value === "gradient") applyTextFillMode("gradient");
        });
      }
      byId("btn-pages-insp-imgfill")?.addEventListener("click", () => byId("pages-insp-imgfill-file")?.click?.());
      byId("btn-pages-insp-imgfill-clear")?.addEventListener("click", () => {
        const sel = byId("pages-insp-fill-mode");
        if (sel) {
          sel.value = "solid";
          host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(sel);
        }
        applyTextFillMode("solid");
      });
      byId("pages-insp-imgfill-file")?.addEventListener("change", (ev) => {
        const file = ev.target.files?.[0];
        ev.target.value = "";
        if (!file) return;
        if (file.size > MAX_IMG_FILL_BYTES || !/^image\/(png|jpeg|webp)$/i.test(file.type || "")) {
          const fb = byId("status-command-feedback");
          if (fb) fb.textContent = "지원하지 않거나 너무 큰 이미지입니다";
          return;
        }
        if (typeof host.FileReader === "function") {
          const reader = new host.FileReader();
          reader.onload = () => {
            if (typeof reader.result === "string") applyTextFillMode("image", reader.result);
          };
          reader.readAsDataURL(file);
        }
      });
      const applyColumnsFromSidebar = () => {
        const editor = byId("doc-editor");
        const runs = deps.getDocRuns?.();
        const colsMod = host.__EASYOFFICE_DOC_WORD_COLUMNS__;
        if (!editor || !runs || !colsMod?.setColumns) return;
        const count = Math.max(1, Math.min(12, Math.round(Number(byId("pages-insp-cols")?.value) || 1)));
        const gapMm = Math.max(0, Math.min(88, Number(byId("pages-insp-col-gap")?.value) || 0));
        const gap = Math.round(gapMm * TWIPS_PER_MM);
        const cur = colsMod.columnsOf(editor);
        colsMod.setColumns({ document: doc, editor, runs }, { count, gap, sep: count > 1 ? cur.sep : false, narrow: count === 2 ? cur.narrow : "none" });
        syncInspectorValues();
      };
      byId("pages-insp-cols")?.addEventListener("change", applyColumnsFromSidebar);
      byId("pages-insp-col-gap")?.addEventListener("change", applyColumnsFromSidebar);
      byId("btn-pages-insp-cols-dialog")?.addEventListener("click", () => {
        const editor = byId("doc-editor");
        const runs = deps.getDocRuns?.();
        if (editor && runs) host.__EASYOFFICE_DOC_WORD_COLUMNS__?.open?.({ document: doc, editor, runs });
      });
      byId("btn-pages-insp-tab-add")?.addEventListener("click", () => {
        const editor = byId("doc-editor");
        const runs = deps.getDocRuns?.();
        const blocksMod = host.__EASYOFFICE_DOC_WORD_BLOCKS__;
        const targets = selectedBlocks().filter((b) => /^(P|H[1-6])$/.test(b.tagName));
        if (!editor || !runs || !blocksMod || targets.length === 0) return;
        const pos = Math.round(Number(byId("pages-insp-tab-pos")?.value) * TWIPS_PER_MM);
        if (!(pos >= 0 && pos <= 31680)) return;
        runs.withUndo?.(() => {
          for (const p of targets) {
            const cur = blocksMod.decodeTabs(p.dataset.eoTabs || "");
            if (cur.length >= 64 && !cur.some((s) => s.pos === pos)) continue;
            const next = [...cur.filter((s) => s.pos !== pos), { pos, align: "left", leader: "none" }];
            p.dataset.eoTabs = blocksMod.encodeTabs(next);
          }
          host.__EASYOFFICE_DOC_WORD_TABS__?.refresh?.(editor, targets);
          return { changed: true };
        });
        syncInspectorValues();
      });
      byId("btn-pages-insp-tab-dialog")?.addEventListener("click", () => {
        const editor = byId("doc-editor");
        const runs = deps.getDocRuns?.();
        if (editor && runs) host.__EASYOFFICE_DOC_WORD_COMMANDS__?.run?.("para-tabs", { module: "DOC", document: doc, editor, runs });
      });
      byId("pages-insp-caps")?.addEventListener("change", (ev) => {
        const fx = host.__EASYOFFICE_DOC_TEXT_FX__;
        const runs = deps.getDocRuns?.();
        if (!fx || !runs) return;
        const v = ev.target.value;
        const spec = v === "all" ? { allCaps: true } : v === "small" ? { smallCaps: true } : {};
        runs.applyPatch?.({ textfx: { mask: fx.maskOf(["smallcaps", "allcaps"]), value: fx.pack(spec) } });
        syncInspectorValues();
      });
      byId("pages-insp-ligatures")?.addEventListener("change", (ev) => {
        const runs = deps.getDocRuns?.();
        const val = Number(ev.target.value);
        if (runs && Number.isInteger(val) && val >= 0 && val <= 15) {
          runs.applyPatch?.({ opentype: { mask: 15, value: val } });
          syncInspectorValues();
        }
      });
      byId("pages-insp-baseline")?.addEventListener("change", (ev) => {
        const runs = deps.getDocRuns?.();
        const pt = Number(ev.target.value);
        if (!runs || !Number.isFinite(pt)) {
          syncMorePane();
          return;
        }
        const clamped = Math.max(-50, Math.min(50, Math.round(pt * 2) / 2));
        ev.target.value = String(clamped);
        runs.applyPatch?.({ position: Math.round(clamped * 2) });
        syncInspectorValues();
      });
      const applyDropCapFromSidebar = () => {
        const editor = byId("doc-editor");
        const runs = deps.getDocRuns?.();
        const dcMod = host.__EASYOFFICE_DOC_DROP_CAP__;
        if (!editor || !runs || !dcMod?.setCap) return;
        const on = Boolean(byId("pages-insp-dropcap")?.checked);
        const lines = Math.max(2, Math.min(10, Math.round(Number(byId("pages-insp-dropcap-lines")?.value) || 3)));
        dcMod.setCap({ document: doc, editor, runs }, on ? "drop" : "none", lines);
        syncInspectorValues();
      };
      byId("pages-insp-dropcap")?.addEventListener("change", applyDropCapFromSidebar);
      byId("pages-insp-dropcap-lines")?.addEventListener("change", () => {
        if (byId("pages-insp-dropcap")?.checked) applyDropCapFromSidebar();
      });
      const applyOutlineFromSidebar = () => {
        const runs = deps.getDocRuns?.();
        if (!runs) return;
        const on = Boolean(byId("pages-insp-outline")?.checked);
        const m = SAFE_HEX_RE.exec(byId("pages-insp-outline-color")?.value || "#000000");
        const hex = m ? m[1].toUpperCase() : "000000";
        runs.applyPatch?.({ toutline: on ? hex : null, toutlinew: on ? 4 : null });
        syncInspectorValues();
      };
      byId("pages-insp-outline")?.addEventListener("change", applyOutlineFromSidebar);
      byId("pages-insp-outline-color")?.addEventListener("change", () => {
        if (byId("pages-insp-outline")?.checked) applyOutlineFromSidebar();
      });
      byId("pages-insp-shadow")?.addEventListener("change", (ev) => {
        deps.getDocRuns?.()?.applyPatch?.({ tshadow: ev.target.checked ? true : null });
        syncInspectorValues();
      });
      byId("pages-doc-paper")?.addEventListener("change", (ev) => {
        const name = ev.target.value;
        applyDocSidebarPage((next, core) => {
          const preset = core.PRESETS.find(([n]) => n === name);
          if (!preset) return;
          const w = Math.round(preset[1] / HWPUNIT_PER_TWIP);
          const h = Math.round(preset[2] / HWPUNIT_PER_TWIP);
          const landscape = next.width > next.height;
          next.width = landscape ? h : w;
          next.height = landscape ? w : h;
        });
      });
      for (const btn of doc.querySelectorAll("[data-pages-orient]")) {
        btn.addEventListener("click", () => {
          const wantLandscape = btn.dataset.pagesOrient === "landscape";
          applyDocSidebarPage((next) => {
            const isLand = next.width > next.height;
            if (isLand !== wantLandscape) [next.width, next.height] = [next.height, next.width];
          });
        });
      }
      for (const [id, key] of DOC_MARGIN_FIELDS) {
        byId(id)?.addEventListener("change", (ev) => {
          const valCm = Number(ev.target.value);
          if (!Number.isFinite(valCm) || valCm < 0) {
            syncMarginSummary();
            return;
          }
          applyDocSidebarPage((next) => {
            next[key] = Math.round(valCm * TWIPS_PER_CM);
          });
        });
      }
      byId("pages-doc-header-chk")?.addEventListener("change", (ev) => setHeaderFooterEnabled("header", ev.target.checked));
      byId("pages-doc-footer-chk")?.addEventListener("change", (ev) => setHeaderFooterEnabled("footer", ev.target.checked));
      doc.addEventListener("selectionchange", () => {
        if (isPagesActive()) syncInspectorValues();
      });
      doc.addEventListener("eo-doc-mutated", () => {
        if (isPagesActive()) syncInspectorValues();
      });
    }

    return { bind, sync, syncInspectorValues, applyTextFillMode, enhanceSlideLayoutPicker, setInspectorOpen: (v) => { inspectorOpen = Boolean(v); } };
  }

  host.__EASYOFFICE_CREATE_PAGES_UI__ = createPagesUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
