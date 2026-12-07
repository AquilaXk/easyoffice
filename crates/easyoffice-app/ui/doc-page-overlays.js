(function (host) {
  "use strict";

  // Screen and print page overlays for watermarks and margin line numbers (`PD-421`).
  // Renders one watermark and margin line-number rail on every `.doc-page-sheet` in paged mode
  // and on every `.eo-print-doc-page` during print so multi-page documents show both consistently.

  const MAX_LINE_NUMBERS = 20000;
  const MAX_WATERMARK_CHARS = 64;
  const TWIPS_PER_PX = 15;
  const DEFAULT_LINE_GAP_PX = 18;
  const DEFAULT_LINE_HEIGHT_PX = 20;
  const NON_TEXT_TAGS = new Set(["HR", "IMG", "FIGURE", "SVG", "CANVAS", "VIDEO", "FOOTER"]);
  const WM_CLASS = "eo-page-watermark";
  const LN_RAIL_CLASS = "eo-page-linenums";
  const LN_ITEM_CLASS = "eo-line-num";
  // The page border's box (`doc-page-look.js`).
  const BORDER_CLASS = "eo-page-border";

  const meta = () => host.__EASYOFFICE_SAVE_DOC_META__;
  const px = (value) => Math.round(value * 100) / 100 + "px";

  function clearOverlays(container) {
    if (!container) return;
    for (const child of Array.from(container.children || [])) {
      if (child.classList?.contains(WM_CLASS) || child.classList?.contains(LN_RAIL_CLASS) || child.classList?.contains(BORDER_CLASS)) {
        child.remove();
      }
    }
  }

  function tableRowCount(el) {
    const rows = el?.querySelectorAll ? el.querySelectorAll("tr").length : 1;
    return Math.max(1, rows);
  }

  function unitLineCount(el, sliceH, lh, isFirstSlice) {
    if (sliceH > 0) return Math.max(1, Math.round(sliceH / lh));
    return isFirstSlice ? 1 : 0;
  }

  // Computes margin line numbers per page in document order, honoring start, countBy, and restart mode.
  function computeLineNumbers(plan, ln) {
    if (!plan || !ln || !plan.geo || !Array.isArray(plan.units)) return null;
    const count = Math.max(0, Number(plan.pageCount) || 0);
    if (count === 0) return null;
    const byPage = Array.from({ length: count }, () => []);
    const { geo } = plan;
    const start = Number.isInteger(ln.start) ? ln.start : 1;
    const step = Number.isInteger(ln.countBy) && ln.countBy >= 1 ? ln.countBy : 1;
    const restart = ln.restart || "newPage";
    let lineNo = start;
    let lastPage = -1;
    let sectionResetPending = false;
    let emitted = 0;

    for (const unit of plan.units) {
      if (emitted >= MAX_LINE_NUMBERS) break;
      const el = unit.el;
      if (!el || el.dataset?.eoHf !== undefined) continue;
      if (NON_TEXT_TAGS.has(el.tagName)) {
        if (el.dataset?.eoSectionBreak) sectionResetPending = true;
        continue;
      }
      const unitHeight = Math.max(0, Number(unit.height) || 0);
      const lh = Math.max(12, Number(unit.lh) || DEFAULT_LINE_HEIGHT_PX);
      const startPage = Math.max(0, Math.min(count - 1, Number(unit.page) || 0));
      const endPage = Math.max(startPage, Math.min(count - 1, Number(unit.endPage ?? startPage)));
      const isTable = el.tagName === "TABLE";
      const totalTableRows = isTable ? tableRowCount(el) : 0;
      let remainingTableRows = totalTableRows;

      for (let k = startPage; k <= endPage && emitted < MAX_LINE_NUMBERS; k += 1) {
        if (restart === "newPage" && k !== lastPage) {
          lineNo = start;
        }
        if (restart === "newSection" && sectionResetPending) {
          lineNo = start;
          sectionResetPending = false;
        }
        lastPage = k;
        const winTop = k * geo.pitch + geo.contentTop;
        const winBottom = winTop + geo.contentHeight;
        const sliceTop = Math.max(unit.top, winTop);
        const sliceBottom = unitHeight > 0 ? Math.min(unit.top + unitHeight, winBottom) : sliceTop + lh;
        const sliceH = Math.max(0, sliceBottom - sliceTop);
        let lines;
        if (isTable) {
          if (k === endPage) {
            lines = Math.max(0, remainingTableRows);
          } else {
            const pagesLeft = endPage - k;
            const share = unitHeight > 0 ? Math.round(totalTableRows * (sliceH / unitHeight)) : Math.ceil(remainingTableRows / (pagesLeft + 1));
            lines = remainingTableRows > pagesLeft ? Math.max(1, Math.min(remainingTableRows - pagesLeft, share)) : Math.min(1, remainingTableRows);
          }
          remainingTableRows = Math.max(0, remainingTableRows - lines);
        } else {
          lines = unitLineCount(el, sliceH, lh, k === startPage);
        }
        const stepY = isTable && lines > 0 && sliceH > 0 ? sliceH / lines : lh;
        const baseY = sliceTop - k * geo.pitch;

        for (let j = 0; j < lines && emitted < MAX_LINE_NUMBERS; j += 1) {
          const show = step === 1 || (lineNo > 0 && lineNo % step === 0) || (lineNo === 0 && start === 0);
          if (show) {
            byPage[k].push({ y: baseY + j * stepY, text: String(lineNo) });
            emitted += 1;
          }
          lineNo += 1;
        }
      }
      if (el.dataset?.eoSectionBreak) {
        sectionResetPending = true;
      }
    }
    return byPage;
  }

  function appendOverlaysToPage(document, pageEl, watermark, items, gapPx, border, geo) {
    host.__EASYOFFICE_DOC_PAGE_LOOK__?.showOn(document, pageEl, border, geo);
    if (watermark) {
      const wm = document.createElement("div");
      wm.className = WM_CLASS;
      wm.setAttribute("aria-hidden", "true");
      const wmText = document.createElement("span");
      wmText.className = "eo-page-watermark-text";
      wmText.textContent = watermark;
      wm.appendChild(wmText);
      pageEl.appendChild(wm);
    }
    if (items && items.length > 0) {
      const rail = document.createElement("div");
      rail.className = LN_RAIL_CLASS;
      rail.setAttribute("aria-hidden", "true");
      rail.style.setProperty("--pg-ln-gap", px(gapPx));
      for (const item of items) {
        const span = document.createElement("span");
        span.className = LN_ITEM_CLASS;
        span.style.top = px(item.y);
        span.textContent = item.text;
        rail.appendChild(span);
      }
      pageEl.appendChild(rail);
    }
  }

  function overlaySettings(editor) {
    const read = meta()?.readWordMeta;
    const settings = typeof read === "function" ? read(editor?.dataset?.eoWordMeta) : {};
    const watermark = String(editor?.dataset?.eoWatermarkText || settings.watermark || "").trim().slice(0, MAX_WATERMARK_CHARS);
    const lineNumbers = settings.lineNumbers || null;
    const gapPx = lineNumbers && lineNumbers.distance > 0
      ? Math.round((lineNumbers.distance / TWIPS_PER_PX) * 100) / 100
      : DEFAULT_LINE_GAP_PX;
    return { watermark, lineNumbers, gapPx, pageBorder: settings.pageBorder || null, sectionSetups: settings.sectionSetups || null, pageColor: settings.pageColor || "" };
  }

  function sectionIndicesByPage(plan, pageCount) {
    const out = new Array(pageCount).fill(0);
    if (!plan || !Array.isArray(plan.units) || pageCount === 0) return out;
    const assigned = new Array(pageCount).fill(false);
    let sec = 0;
    for (const unit of plan.units) {
      const el = unit.el;
      if (!el || el.dataset?.eoHf !== undefined) continue;
      const p0 = Math.max(0, Math.min(pageCount - 1, Number(unit.page) || 0));
      const p1 = Math.max(p0, Math.min(pageCount - 1, Number(unit.endPage ?? p0)));
      for (let k = p0; k <= p1; k += 1) {
        if (!assigned[k]) {
          out[k] = sec;
          assigned[k] = true;
        }
      }
      if (el.dataset?.eoSectionBreak) sec += 1;
    }
    for (let k = 1; k < pageCount; k += 1) {
      if (!assigned[k]) out[k] = out[k - 1];
    }
    return out;
  }

  function borderForPage(pageBorder, sectionSetups, secIdx) {
    const entry = sectionSetups?.[secIdx];
    if (entry && Object.hasOwn(entry, "pageBorder")) return entry.pageBorder || null;
    return pageBorder || null;
  }

  function renderSheetOverlays(editor, layer, plan) {
    if (!editor || !layer) return;
    const document = editor.ownerDocument || host.document;
    if (!document) return;
    const { watermark, lineNumbers, gapPx, pageBorder, sectionSetups } = overlaySettings(editor);
    const lnByPage = lineNumbers && plan ? computeLineNumbers(plan, lineNumbers) : null;
    const sheets = Array.from(layer.children || []);
    const pageSecs = sectionSetups ? sectionIndicesByPage(plan, sheets.length) : null;
    for (let k = 0; k < sheets.length; k += 1) {
      const sheet = sheets[k];
      clearOverlays(sheet);
      const border = pageSecs ? borderForPage(pageBorder, sectionSetups, pageSecs[k]) : pageBorder;
      appendOverlaysToPage(document, sheet, watermark, lnByPage?.[k] || null, gapPx, border, plan?.geo);
    }
  }

  function renderPrintOverlays(document, editor, plan, pages) {
    if (!document || !editor || !Array.isArray(pages)) return;
    const { watermark, lineNumbers, gapPx, pageBorder, sectionSetups } = overlaySettings(editor);
    const lnByPage = lineNumbers && plan ? computeLineNumbers(plan, lineNumbers) : null;
    const pageSecs = sectionSetups ? sectionIndicesByPage(plan, pages.length) : null;
    const hyp = editor.dataset?.eoHyphenation || "";
    const hypLimit = editor.style?.getPropertyValue?.("hyphenate-limit-lines") || "";
    // 옵션 ▸ 표시 ▸ 인쇄 옵션 ▸ 배경색 및 이미지 인쇄: the printed page is a box outside the editor, so it gets the color itself.
    const pageColor = host.__EASYOFFICE_DOC_OPTIONS__?.printBackground() ? overlaySettings(editor).pageColor : "";
    for (let k = 0; k < pages.length; k += 1) {
      const page = pages[k];
      if (pageColor) page.style.backgroundColor = "#" + pageColor;
      if (hyp) {
        page.dataset.eoHyphenation = hyp;
        if (hypLimit) {
          page.style.setProperty("-webkit-hyphenate-limit-lines", hypLimit);
          page.style.setProperty("hyphenate-limit-lines", hypLimit);
        }
      }
      clearOverlays(page);
      const border = pageSecs ? borderForPage(pageBorder, sectionSetups, pageSecs[k]) : pageBorder;
      appendOverlaysToPage(document, page, watermark, lnByPage?.[k] || null, gapPx, border, plan?.geo);
    }
  }

  host.__EASYOFFICE_DOC_PAGE_OVERLAYS__ = {
    computeLineNumbers,
    renderSheetOverlays,
    renderPrintOverlays,
    WM_CLASS,
    LN_RAIL_CLASS,
    LN_ITEM_CLASS,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
