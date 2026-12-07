(function (host) {
  "use strict";

  // 보기 > 수식 입력줄, 보기 > 머리글 and 보기 > 눈금선 of the sheet window (PD-391, PD-444). The formula bar (name box and formula field) is a setting
  // of the window, like the spreadsheet program's: it comes back the next time a sheet window opens. The headings (the column
  // letters and row numbers) belong to a sheet, as there: each sheet keeps its own choice for as long as the window is open.
  const FORMULA_BAR_KEY = "easyoffice.sheet.formulaBarShown";

  function readFormulaBar() {
    try {
      return host.localStorage?.getItem(FORMULA_BAR_KEY) !== "0";
    } catch {
      return true;
    }
  }

  function writeFormulaBar(shown) {
    try {
      host.localStorage?.setItem(FORMULA_BAR_KEY, shown ? "1" : "0");
    } catch {
      // A page without storage keeps the choice for this window only.
    }
  }

  function createSheetViewOptions({ document, grid, getActiveSheetName }) {
    let formulaBarShown = readFormulaBar();
    const headingsHidden = new Set();
    // 수식 > 수식 표시 (Ctrl+`, PD-400) belongs to a sheet like the headings; the cells draw it (`sheet-grid-text.js`).
    const formulasShown = new Set();
    const gridText = host.__EASYOFFICE_SHEET_GRID_TEXT__;
    // 보기 > 눈금선 (PD-444) and 보기 > 통합 문서 보기 (PD-428, PD-470) live in the sheet's view state.
    const viewState = host.__EASYOFFICE_SHEET_VIEW_STATE__;
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;

    layoutApi?.onChange?.(() => {
      const sheet = getActiveSheetName();
      if ((viewState?.viewMode ? viewState.viewMode(sheet) : "normal") === "pageLayout") {
        syncPageLayoutBar(sheet, true);
      }
    });

    function say(text) {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = text;
    }

    function setChecked(act, on) {
      for (const el of document.querySelectorAll('.md-item[data-sheet-act="' + act + '"]')) el.setAttribute("aria-checked", on ? "true" : "false");
    }

    function syncPageLayoutBar(sheet, active) {
      const bar = document.getElementById("sheet-page-layout-bar");
      if (!bar) return;
      const show = active && !document.getElementById("pane-sheet")?.hidden;
      bar.hidden = !show;
      if (!show) return;
      const page = layoutApi?.pageOf?.(sheet) || {};
      const paper = page.paper || "A4";
      const orient = page.orientation === "landscape" ? "가로" : "세로";
      const m = page.margins;
      const mm = (mil) => Math.round(mil * 0.0254 * 10) / 10;
      const marginText = m ? `여백 ${mm(m.top)}/${mm(m.bottom)}/${mm(m.left)}/${mm(m.right)} mm` : "여백 기본";
      const header = page.header?.center || page.header?.left || page.header?.right || "";
      const footer = page.footer?.center || page.footer?.left || page.footer?.right || "";
      const info = document.getElementById("sheet-page-layout-info");
      if (info) {
        const parts = [`${paper} · ${orient}`, marginText];
        if (header) parts.push("머리글: " + header.slice(0, 24));
        if (footer) parts.push("바닥글: " + footer.slice(0, 24));
        info.textContent = parts.join(" · ");
      }
    }

    // Puts the window as the settings say; runs when the window opens and after another sheet is shown.
    function refresh() {
      const bar = document.getElementById("sheet-formula-bar");
      if (bar) bar.hidden = !formulaBarShown;
      const sheet = getActiveSheetName();
      const headings = !headingsHidden.has(sheet);
      grid.setHeadersShown(headings);
      setChecked("view-formula-bar", formulaBarShown);
      setChecked("view-headings", headings);
      const gridlines = viewState ? viewState.gridShown(sheet) : true;
      setChecked("view-gridlines", gridlines);
      const table = document.getElementById("sheet-grid");
      if (table) table.dataset.gridlines = gridlines ? "on" : "off";
      const formulas = formulasShown.has(sheet);
      setChecked("view-formulas", formulas);
      const mode = viewState?.viewMode ? viewState.viewMode(sheet) : "normal";
      const breakPreview = mode === "pageBreakPreview";
      const pageLayout = mode === "pageLayout";
      setChecked("view-normal", mode === "normal");
      setChecked("view-page-break-preview", breakPreview);
      setChecked("view-page-layout", pageLayout);
      const pane = document.getElementById("pane-sheet");
      if (pane) {
        pane.dataset.pageBreakPreview = breakPreview ? "on" : "";
        pane.dataset.pageLayout = pageLayout ? "on" : "";
      }
      syncPageLayoutBar(sheet, pageLayout);
      if (gridText && gridText.showsFormulas() !== formulas) {
        gridText.setShowFormulas(formulas);
        grid.repaintFormulas();
      }
      grid.layoutChanged?.();
      host.__EASYOFFICE_PUSH_MENU_STATE__?.();
    }

    function setMode(targetMode, label) {
      const name = getActiveSheetName();
      const cur = viewState?.viewMode ? viewState.viewMode(name) : "normal";
      const next = cur === targetMode && targetMode !== "normal" ? "normal" : targetMode;
      viewState?.setViewMode?.(name, next);
      refresh();
      say(next === "normal" ? "기본 보기" : label);
      return Promise.resolve(true);
    }

    function setNormalView() {
      return setMode("normal", "기본 보기");
    }

    function togglePageBreakPreview() {
      return setMode("pageBreakPreview", "페이지 나누기 미리 보기");
    }

    function togglePageLayout() {
      return setMode("pageLayout", "페이지 레이아웃");
    }

    function toggleFormulas() {
      const name = getActiveSheetName();
      if (formulasShown.has(name)) formulasShown.delete(name);
      else formulasShown.add(name);
      refresh();
      say(formulasShown.has(name) ? "수식 표시" : "수식 표시 해제");
      return Promise.resolve(true);
    }

    function toggleFormulaBar() {
      formulaBarShown = !formulaBarShown;
      writeFormulaBar(formulaBarShown);
      refresh();
      say(formulaBarShown ? "수식 입력줄 표시" : "수식 입력줄 숨김");
      return Promise.resolve(true);
    }

    function toggleHeadings() {
      const name = getActiveSheetName();
      if (headingsHidden.has(name)) headingsHidden.delete(name);
      else headingsHidden.add(name);
      refresh();
      say(headingsHidden.has(name) ? "머리글 숨김" : "머리글 표시");
      return Promise.resolve(true);
    }

    function toggleGridlines() {
      const name = getActiveSheetName();
      const shown = !viewState.gridShown(name);
      viewState.setGridShown(name, shown);
      refresh();
      say(shown ? "눈금선 표시" : "눈금선 숨김");
      return Promise.resolve(true);
    }

    return {
      actions: {
        "view-formula-bar": toggleFormulaBar,
        "view-headings": toggleHeadings,
        "view-gridlines": toggleGridlines,
        "view-formulas": toggleFormulas,
        "view-normal": setNormalView,
        "view-page-break-preview": togglePageBreakPreview,
        "view-page-layout": togglePageLayout,
      },
      refresh,
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_VIEW_OPTIONS__ = createSheetViewOptions;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
