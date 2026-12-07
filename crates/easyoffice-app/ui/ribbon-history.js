(function (host) {
  "use strict";

  const MAX_DOC_COLUMNS = 3;

  // Per-page-load client id so the backend keeps ribbon state/undo stacks per browser window.
  function createRibbonSessionId() {
    const cryptoApi = host.crypto || globalThis.crypto;
    if (cryptoApi && typeof cryptoApi.getRandomValues === "function") {
      const bytes = cryptoApi.getRandomValues(new Uint8Array(16));
      return "eo-" + Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
    }
    return "eo-" + Date.now().toString(36);
  }

  function cloneSheets(sheets) {
    const fast = host.__EASYOFFICE_SHEET_GRID_UTILS__?.cloneSheetStore;
    return typeof fast === "function" ? fast(sheets) : structuredClone(sheets);
  }

  function normalizeRibbonStyleKey(rawStyle) {
    return String(rawStyle || "").toLowerCase().includes("hangul") ? "hangul" : "standard";
  }

  // Next preset after the current one (or the second preset when the current value is not a preset).
  function cyclePreset(presets, current) {
    const curIdx = presets.indexOf(current);
    return presets[curIdx >= 0 ? (curIdx + 1) % presets.length : 1];
  }

  // What a sheet ribbon command may change: the selection (formats, a sum written into the active cell), or the
  // whole sheet for the sort, which takes the data range of its own, and the row count (a row added).
  function ribbonSheetScope(cmdId, sheetController) {
    const full = { r1: 1, c1: 1, r2: Infinity, c2: Infinity };
    return { range: cmdId === "sheet-data-sort" ? full : sheetController.getSelectionRange(), parts: ["sheetRowCounts"] };
  }

  function createRibbonHistory(deps) {
    const {
      document,
      invokeIpc,
      docTabStore,
      sheetDataStore,
      sheetRowCounts,
      slideDeckState,
      localRibbonState,
      ribbonCatalog,
      sheetStoreHelpers,
      extractEditableDocumentText,
      getSheetController,
      getWorkspacePanels,
      getDocRuns,
      getDocLink,
      getDocToc,
      getDocPageSetup,
      getDocTable,
      getDocPages,
      getSlideStudio,
      getActiveModule,
      getHwpHost,
      setActiveModule,
      getActiveSheetName,
      setActiveSheetName,
      getActiveSheetCellRef,
      getActiveSlideIndex,
      getPdfRotationDeg,
      setPdfRotationDeg,
      getPdfEdit,
      enqueueWorkspaceHistoryOp,
      onModuleApplied,
      getWindowBridge,
    } = deps;

    const { syncLocalRibbonStateFromBackend } = ribbonCatalog;

    const ribbonSessionId = createRibbonSessionId();
    const ribbonIpcPayload = (fields) => JSON.stringify({ ...fields, sessionId: ribbonSessionId });
    let workspaceHistory = null;
    let nonBoardZoom = null;
    const sheetHistory = host.__EASYOFFICE_CREATE_SHEET_HISTORY__({
      sheetDataStore,
      sheetRowCounts,
      getActiveModule,
      getActiveSheetName,
      getActiveSheetCellRef,
      getController: getSheetController,
      push: (record) => workspaceHistory.pushRecord(record),
      retract: (record) => workspaceHistory.retractRecord(record),
    });
    sheetHistory.runtime = { getController: getSheetController, getActiveModule, getActiveSheetCellRef };

    const getHistoryMutationEpoch = () => workspaceHistory.getEpoch();
    const pushRawUndoSnapshot = (snap) => workspaceHistory.pushRecord(snap);
    const commitDeferredUndoSnapshot = pushRawUndoSnapshot;

    // Document names (opened or saved file names) are part of the undoable workspace state; the
    // window bridge owns them because they also feed the window title.
    function readTabTitles() {
      return getWindowBridge ? getWindowBridge().getTitles() : {};
    }
    function applyTabTitles(titles) {
      if (getWindowBridge) getWindowBridge().applyTitles(titles);
    }

    // `layoutOnly` leaves the cells out: a change that touches no cell (the auto filter's) does not
    // pay for copying them, and its undo keeps the cells as they are then.
    function captureWorkspaceSnapshot(isRibbon = false, layoutOnly = false) {
      const sheetController = getSheetController();
      const workspacePanels = getWorkspacePanels();
      workspacePanels.saveActiveDocTabState();
      workspacePanels.syncActiveSlideDomStylesToDeck();
      const curSheet = getActiveSheetName();
      sheetDataStore[curSheet] = sheetController.snapshotDomSheetCells();
      if (!sheetRowCounts[curSheet]) {
        sheetRowCounts[curSheet] = sheetController.getSheetRowCount(curSheet);
      }
      const sheetColumnWidths =
        typeof sheetController.getColumnWidths === "function" ? sheetController.getColumnWidths() : {};
      return {
        isRibbon: Boolean(isRibbon),
        activeModule: getActiveModule(),
        activeSheetName: curSheet,
        activeSheetCellRef: getActiveSheetCellRef(),
        activeSlideIndex: getActiveSlideIndex(),
        pdfRotationDeg: getPdfRotationDeg(),
        pdfStudio: workspacePanels.capturePdfStudioState(),
        viewState: workspacePanels.captureWorkspaceViewState(),
        theme: host.__EASYOFFICE_THEME__.getMode(),
        docTabs: structuredClone(docTabStore),
        layoutOnly,
        sheets: layoutOnly ? undefined : cloneSheets(sheetDataStore),
        sheetRowCounts: structuredClone(sheetRowCounts),
        sheetColumnWidths,
        sheetRules: typeof sheetController.getSheetRules === "function" ? sheetController.getSheetRules() : {},
        sheetLayout: host.__EASYOFFICE_SHEET_LAYOUT__.getAll(),
        workbookTheme: host.__EASYOFFICE_SHEET_TABLE_STYLE__?.getTheme() ?? null,
        date1904: host.__EASYOFFICE_SHEET_UTILS__?.getDate1904?.() === true,
        defaultFont: host.__EASYOFFICE_SHEET_DEFAULT_FONT__?.get() ?? null,
        calcOptions: host.__EASYOFFICE_SHEET_CALC_OPTIONS__?.get() ?? null,
        workbookProps: host.__EASYOFFICE_OFFICE_PROPS__?.getSheet() ?? null,
        customTableStyles: host.__EASYOFFICE_SHEET_TABLE_STYLE__?.getCustomStyles() ?? {}, cellStyles: host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__?.payloadField()?.cellStyles ?? [],
        definedNames: host.__EASYOFFICE_SHEET_NAMES__.getAll(),
        sheetOrder: host.__EASYOFFICE_SHEET_TAB_STRIP__.reconcile(Object.keys(sheetDataStore)),
        slides: structuredClone(slideDeckState),
        ribbonState: structuredClone(localRibbonState),
        tabTitles: readTabTitles(),
        ...(host.__EASYOFFICE_BASE_BOARD_HOST__?.captureSnapshotFields?.() || {}),
      };
    }

    function pushUndoSnapshot(isRibbon = false) {
      pushRawUndoSnapshot(captureWorkspaceSnapshot(isRibbon));
    }

    function applyModuleAccent(mod) {
      setActiveModule(mod);
      localRibbonState.activeModule = mod;
      const shell = document.getElementById("app") || document.querySelector(".app-shell");
      if (shell) shell.dataset.module = mod;

      const hwpNotice = document.getElementById("hwp-manuscript-preview");
      const docEditorEl = document.getElementById("doc-editor");
      if (hwpNotice) {
        hwpNotice.hidden =
          mod !== "HWP" || !docEditorEl?.classList.contains("manuscript-grid");
      }
      if (typeof onModuleApplied === "function") onModuleApplied(mod);
    }

    async function activatePaneInternal(mod, skipTabBufferSync) {
      workspaceHistory.bumpEpoch();
      const sheetController = getSheetController();
      const workspacePanels = getWorkspacePanels();
      const curMod = getActiveModule();
      if (curMod === "DOC" && mod !== "DOC") host.__EASYOFFICE_DOC_READING_MODE__?.close?.(true);
      if (!skipTabBufferSync && curMod === "SHEET" && mod !== "SHEET") {
        await sheetController.flushFocusedSheetCellBeforeSwitch();
        sheetController.saveActiveSheetCellsToWorkbook();
      }
      if (!skipTabBufferSync && curMod === "SLIDE" && mod !== "SLIDE") {
        workspacePanels.syncActiveSlideDomStylesToDeck();
        host.__EASYOFFICE_SLIDE_CANVAS__?.onLeaveModule?.();
      }
      if (!skipTabBufferSync && (curMod === "DOC" || curMod === "HWP") && mod !== curMod) workspacePanels.saveActiveDocTabState();
      applyModuleAccent(mod);
      const panes = {
        DOC: document.getElementById("pane-doc"),
        HWP: getHwpHost?.()?.paneForModule() || document.getElementById("pane-doc"),
        SHEET: document.getElementById("pane-sheet"),
        SLIDE: document.getElementById("pane-slide"),
        BASE: document.getElementById("pane-base"),
        BOARD: document.getElementById("pane-board"),
        PDF: document.getElementById("pane-pdf"),
        CONV: document.getElementById("pane-converter"),
      };
      Object.values(panes).forEach((el) => {
        if (el) el.hidden = true;
      });
      const target = panes[mod] || panes.DOC;
      if (target) target.hidden = false;

      getWindowBridge?.()?.refresh();
      if (mod === "BOARD") {
        if (curMod !== "BOARD") nonBoardZoom = Number(localRibbonState.zoomPercent || 100);
        const stage = document.querySelector(".canvas-stage");
        if (stage) {
          stage.style.zoom = "";
          delete stage.dataset.zoomFit;
        }
        const bZoom = host.__EASYOFFICE_BASE_BOARD_HOST__?.getBoardStudio?.()?.getState?.().viewport?.zoom ?? 100;
        host.__EASYOFFICE_ZOOM__?.syncExternal?.(bZoom);
      } else if (curMod === "BOARD") {
        const restoreZoom = skipTabBufferSync ? Number(localRibbonState.zoomPercent || 100) : (nonBoardZoom ?? 100);
        nonBoardZoom = null;
        if (host.__EASYOFFICE_ZOOM__?.apply) {
          host.__EASYOFFICE_ZOOM__.apply(restoreZoom);
        } else {
          const stage = document.querySelector(".canvas-stage");
          if (stage) stage.style.zoom = restoreZoom + "%";
        }
      }
      if (!skipTabBufferSync && (mod === "DOC" || mod === "HWP") && mod !== curMod) {
        workspacePanels.restoreDocTabState(mod);
        if (typeof onModuleApplied === "function") onModuleApplied(mod);
      }
      const splitStage = document.querySelector(".canvas-stage");
      if (splitStage?.dataset?.splitView === "true") workspacePanels.syncSplitComparePane(splitStage);
      workspacePanels.renderModuleOutline(mod);
      getSheetController()?.syncSheetFormatToolbar?.();
      getSheetController()?.syncChartLayer?.();
      host.__EASYOFFICE_SHEET_PIVOT__?.syncBar?.();
      host.__EASYOFFICE_DOC_NOTES_API__?.syncAll?.();
      void getHwpHost?.()?.onModuleActivated(mod);
    }

    function activatePane(mod, skipTabBufferSync) {
      return enqueueWorkspaceHistoryOp(() => activatePaneInternal(mod, skipTabBufferSync));
    }

    function applyPdfRotationDom(nextRot) {
      setPdfRotationDeg(nextRot);
      const badge = document.getElementById("pdf-rotation-badge");
      const card = document.getElementById("pdf-page-card");
      if (badge) badge.textContent = "회전: " + nextRot + "°";
      if (card) {
        card.style.transform = "rotate(" + nextRot + "deg)";
        card.dataset.rotatedQuarter = nextRot % 180 !== 0 ? "true" : "false";
      }
    }

    // Draws the tabs again: sheets that are gone lose theirs, new ones get one, hidden ones none.
    function syncSheetTabBar(activeSheetName) {
      host.__EASYOFFICE_SHEET_TAB_STRIP__.render({ document, keys: Object.keys(sheetDataStore), active: activeSheetName });
    }

    // `keepProtections`: an undo or a redo (a step recorded before cannot lift a protection); a restore of the
    // autosave or of an opened file applies the protection the snapshot has.
    function restoreSnapshotStores(snap, sheetController, keepProtections, adopt) {
      const currentSheets = Object.keys(sheetDataStore);
      if (snap.docTabs) {
        const reviewPane = host.__EASYOFFICE_DOC_REVIEW_PANE__;
        const curDocProt = keepProtections ? reviewPane?.readActiveDocProtection?.(document, docTabStore, getActiveModule()) : undefined;
        const lockDocContent = Boolean(keepProtections && curDocProt?.enforcement && (curDocProt.edit === "readOnly" || curDocProt.edit === "comments" || curDocProt.edit === "forms"));
        if (!lockDocContent || !docTabStore.DOC) {
          docTabStore.DOC = snap.docTabs.DOC ? structuredClone(snap.docTabs.DOC) : null;
        }
        if (keepProtections && docTabStore.DOC && curDocProt !== undefined) {
          reviewPane?.applyProtectionToDocTab?.(docTabStore.DOC, curDocProt);
        }
        docTabStore.HWP = snap.docTabs.HWP ? structuredClone(snap.docTabs.HWP) : null;
      }
      if (snap.sheets) {
        const clonedRowCounts = snap.sheetRowCounts ? structuredClone(snap.sheetRowCounts) : null;
        sheetController.replaceLiveSheetDataStore(adopt ? snap.sheets : cloneSheets(snap.sheets), clonedRowCounts);
      }
      if (snap.sheetColumnWidths && typeof sheetController.replaceColumnWidths === "function") {
        sheetController.replaceColumnWidths(structuredClone(snap.sheetColumnWidths));
      }
      if (snap.sheetRules) host.__EASYOFFICE_SHEET_RULES__.replaceAll(structuredClone(snap.sheetRules), true);
      if (snap.sheetLayout) {
        const layout = keepProtections ? host.__EASYOFFICE_SHEET_PROTECT__.keepProtection(snap, currentSheets) : snap.sheetLayout;
        host.__EASYOFFICE_SHEET_LAYOUT__.replaceAll(layout);
      }
      if ("workbookTheme" in snap) {
        host.__EASYOFFICE_SHEET_TABLE_STYLE__?.setTheme(snap.workbookTheme ?? null);
        host.__EASYOFFICE_SHEET_CHART_UI__?.syncLayer?.();
      }
      if ("date1904" in snap) host.__EASYOFFICE_SHEET_UTILS__?.setDate1904?.(snap.date1904);
      if ("defaultFont" in snap) host.__EASYOFFICE_SHEET_DEFAULT_FONT__?.restore(snap.defaultFont, document);
      else if (snap.scope !== "sheet") host.__EASYOFFICE_SHEET_DEFAULT_FONT__?.restore(null, document);
      if ("calcOptions" in snap) host.__EASYOFFICE_SHEET_CALC_OPTIONS__?.restore(snap.calcOptions, document);
      if ("workbookProps" in snap) host.__EASYOFFICE_OFFICE_PROPS__?.restoreSheet(snap.workbookProps);
      if ("customTableStyles" in snap) host.__EASYOFFICE_SHEET_TABLE_STYLE__?.setCustomStyles(snap.customTableStyles || {});
      if ("cellStyles" in snap) host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__?.hydrate({ cellStyles: snap.cellStyles });
      if (snap.definedNames) host.__EASYOFFICE_SHEET_NAMES__.replaceAll(structuredClone(snap.definedNames), true);
      if (Array.isArray(snap.sheetOrder)) host.__EASYOFFICE_SHEET_TAB_STRIP__.replaceOrder(snap.sheetOrder);
      if (Array.isArray(snap.slides)) {
        slideDeckState.splice(0, slideDeckState.length, ...structuredClone(snap.slides));
      }
      host.__EASYOFFICE_BASE_BOARD_HOST__?.restoreSnapshotFields?.(snap);
    }

    // The pdf, view, theme and document-name parts of a whole snapshot.
    function restoreWorkspaceWideState(snap) {
      const workspacePanels = getWorkspacePanels();
      applyPdfRotationDom(typeof snap.pdfRotationDeg === "number" ? snap.pdfRotationDeg : 0);
      workspacePanels.restorePdfStudioState(snap.pdfStudio);
      workspacePanels.restoreWorkspaceViewState(snap.viewState);
      if (snap.theme) host.__EASYOFFICE_THEME__.setMode(snap.theme);
      localRibbonState.darkThemeEnabled = host.__EASYOFFICE_THEME__.getEffective() === "dark";
      applyTabTitles(snap.tabTitles);
    }

    // `adopt`: the snapshot's per-sheet maps become the model's own (the caller built them and keeps no copy).
    async function restoreWorkspaceSnapshot(snap, backendSyncRes, { keepProtections = false, adopt = false } = {}) {
      if (!snap) return;
      host.__EASYOFFICE_DOC_READING_MODE__?.close?.(true);
      const sheetController = getSheetController();
      const workspacePanels = getWorkspacePanels();
      sheetController.bumpSnapshotEpoch();
      restoreSnapshotStores(snap, sheetController, keepProtections, adopt);
      if (snap.ribbonState) {
        Object.assign(localRibbonState, structuredClone(snap.ribbonState));
      }
      if (backendSyncRes) {
        syncLocalRibbonStateFromBackend(localRibbonState, backendSyncRes);
      }
      // A sheet step carries the sheet's own state only (`sheet-history.js`); the rest of the workspace stays as it is.
      const wholeWorkspace = snap.scope !== "sheet";
      if (wholeWorkspace) restoreWorkspaceWideState(snap);
      const targetMod = snap.activeModule || getActiveModule();
      if (wholeWorkspace) {
        if (targetMod === "DOC" || targetMod === "HWP") {
          workspacePanels.restoreDocTabState(targetMod);
        } else if (docTabStore.DOC) {
          workspacePanels.restoreDocTabState("DOC");
        }
      }
      if (snap.activeSheetName) {
        setActiveSheetName(snap.activeSheetName);
        syncSheetTabBar(snap.activeSheetName);
        sheetController.restoreDomSheetCells(snap.activeSheetName, { keepExtent: !wholeWorkspace });
        sheetController.updateSheetSelectionAndAggregates(snap.activeSheetCellRef || "A1");
        // The rules are evaluated on the restored cells, not on the page's cells of before.
        if (snap.sheetRules) host.__EASYOFFICE_SHEET_RULES__.notify();
      }
      if (typeof snap.activeSlideIndex === "number" && slideDeckState.length > 0) {
        workspacePanels.renderSlideDeck(Math.min(snap.activeSlideIndex, slideDeckState.length - 1));
      }
      await activatePaneInternal(targetMod, true);
      sheetController.refreshFocusedSheetCellPendingSnapshot();
    }

    workspaceHistory = host.__EASYOFFICE_CREATE_WORKSPACE_HISTORY__({
      document,
      invokeIpc,
      docTabStore,
      sheetDataStore,
      sheetStoreHelpers,
      ribbonIpcPayload,
      sheetHistory,
      getSheetController,
      getActiveSheetName,
      captureWorkspaceSnapshot,
      restoreWorkspaceSnapshot,
      activatePane: (mod) => activatePaneInternal(mod, true),
      enqueueWorkspaceHistoryOp,
    });

    const { prepareRibbonAsyncEffect, viewRibbonEffectFor, applyDocumentPaneEffect } = host.__EASYOFFICE_CREATE_RIBBON_DOC_EFFECTS__({
      document, localRibbonState, invokeIpc, extractEditableDocumentText,
      getSheetController, getWorkspacePanels, getDocRuns, getDocToc,
      getDocPageSetup, getDocTable, getActiveModule,
    });

    function setSheetSummary(execRes) {
      const out = document.getElementById("sheet-eval-result");
      if (out && execRes?.summary) out.textContent = execRes.summary;
    }

    function applySheetRibbonEffect(cmdId, execRes, preparedEffect) {
      const sheetController = getSheetController();
      // Cell formatting (bold/italic/underline/strike/size) applies to the whole selected range.
      if (sheetController.applySheetFormatCommand(cmdId)) return;
      switch (cmdId) {
        case "sheet-data-autosum":
        case "sheet-data-fn-browser":
          sheetController.commitPreparedFormulaBarEvaluation(preparedEffect?.formulaPrep, null);
          break;
        case "sheet-data-sort":
          void sheetController.sortActiveSheetRange();
          setSheetSummary(execRes);
          break;
        case "sheet-insert-table":
          void sheetController.runSheetStructure("table-create");
          break;
        case "sheet-mod-pivot":
          sheetController.openPivotDialog();
          break;
        case "sheet-mod-chart":
        case "sheet-insert-chart":
          sheetController.applySheetChartSummary(execRes);
          sheetController.openChartDialog?.();
          break;
        case "sheet-mod-condfmt":
          sheetController.openConditionalFormatDialog();
          break;
        case "sheet-insert-link":
          sheetController.openHyperlinkDialog();
          break;
        case "sheet-mod-freeze":
          void sheetController.runSheetStructure("freeze-selection");
          break;
        case "sheet-review-comment":
          void sheetController.runSheetStructure("note-insert");
          break;
        default:
          setSheetSummary(execRes);
      }
    }

    const SLIDE_TITLE_TOGGLES = {
      "slide-home-bold": ["fontWeight", "700"],
      "slide-home-italic": ["fontStyle", "italic"],
      "slide-home-underline": ["textDecoration", "underline"],
    };
    const SLIDE_TITLE_SIZES = ["20px", "22px", "24px", "18px"];
    const SLIDE_TITLE_COLORS = ["", "var(--accent-strong)", "var(--accent-light)", ""];
    const SLIDE_PADDINGS = ["20px", "12px", "28px"];
    const SLIDE_TRANSITIONS = ["none", "fade", "push", "zoom"];

    function slideTitleEffect(cmdId, ctx) {
      if (host.__EASYOFFICE_SLIDE_CANVAS__?.applyFormatting?.(cmdId)) return true;
      const { titleZone } = ctx;
      if (!titleZone) return false;
      const toggle = SLIDE_TITLE_TOGGLES[cmdId];
      if (toggle) {
        const [prop, value] = toggle;
        titleZone.style[prop] = titleZone.style[prop] !== value ? value : "";
      } else if (cmdId === "slide-home-style") {
        const presetIdx = SLIDE_TITLE_SIZES.indexOf(cyclePreset(SLIDE_TITLE_SIZES, titleZone.style.fontSize));
        titleZone.style.fontSize = SLIDE_TITLE_SIZES[presetIdx];
        titleZone.style.color = SLIDE_TITLE_COLORS[presetIdx];
      } else {
        return false;
      }
      getWorkspacePanels().syncActiveSlideDomStylesToDeck();
      return true;
    }

    function slideSortLower(execRes, ctx) {
      const { curSlide, curIdx } = ctx;
      const asc = Boolean(execRes?.sortAscending);
      const parts = curSlide.lower
        .split("·")
        .map((s) => s.trim())
        .filter(Boolean);
      parts.sort((a, b) => (asc ? a.localeCompare(b, "ko") : b.localeCompare(a, "ko")));
      curSlide.lower = parts.join(" · ");
      getWorkspacePanels().renderSlideDeck(curIdx);
    }

    function slidePresenterMode(ctx) {
      const { stageBox } = ctx;
      if (stageBox) {
        stageBox.dataset.presenterMode = stageBox.dataset.presenterMode !== "true" ? "true" : "false";
        getWorkspacePanels().syncActiveSlideDomStylesToDeck();
      }
      if (document.getElementById("slide-laser-dot")?.hidden) document.getElementById("btn-slide-laser")?.click();
      host.__EASYOFFICE_SLIDE_CANVAS__?.startPresenterShow?.();
    }

    function slideCycleTransition(ctx) {
      const sel = document.getElementById("slide-transition-select");
      const { curSlide, curIdx } = ctx;
      if (!sel || !curSlide) return;
      sel.value = SLIDE_TRANSITIONS[(SLIDE_TRANSITIONS.indexOf(sel.value) + 1) % SLIDE_TRANSITIONS.length];
      curSlide.transition = sel.value;
      getWorkspacePanels().renderSlideDeck(curIdx);
    }

    const SLIDE_CONTENT_HANDLERS = {
      "slide-data-sort": (_cmdId, execRes, ctx) => {
        if (!ctx.curSlide?.lower) return false;
        slideSortLower(execRes, ctx);
        return true;
      },
      "slide-mod-presenter": (_cmdId, _execRes, ctx) => {
        slidePresenterMode(ctx);
        return true;
      },
      "slide-mod-transition": (_cmdId, _execRes, ctx) => {
        slideCycleTransition(ctx);
        return true;
      },
    };

    function slideContentEffect(cmdId, execRes, ctx) {
      const handler = SLIDE_CONTENT_HANDLERS[cmdId];
      return typeof handler === "function" ? handler(cmdId, execRes, ctx) : false;
    }

    const SLIDE_STAGE_HANDLERS = {
      "slide-layout-paper": () => getSlideStudio?.()?.cycleDeckAspect?.({ recordUndo: false }),
      "slide-layout-orientation": () => getSlideStudio?.()?.toggleDeckOrientation?.({ recordUndo: false }),
      "slide-layout-columns": ({ stageBox, lowerZone }, cmdId, execRes) => {
        if (!lowerZone) {
          stageBox.dataset.layoutState = execRes?.summary || cmdId;
          return;
        }
        const curCols = Number(lowerZone.style.columnCount || "1");
        const cols = curCols >= MAX_DOC_COLUMNS ? 1 : curCols + 1;
        lowerZone.style.columnCount = cols > 1 ? String(cols) : "";
      },
      "slide-layout-margins": ({ stageBox }) => {
        stageBox.style.padding = cyclePreset(SLIDE_PADDINGS, stageBox.style.padding);
      },
      "slide-mod-master": () => host.__EASYOFFICE_SLIDE_CANVAS__?.dialogs?.openForRibbonCommand?.("slide-mod-master"),
      "slide-mod-snap": () => host.__EASYOFFICE_SLIDE_CANVAS__?.toggleSnap?.(),
    };

    const UNSUPPORTED_SLIDE_STAGE_CMDS = new Set(["slide-data-validation", "slide-review-track"]);

    function slideStageEffect(cmdId, execRes, ctx) {
      if (UNSUPPORTED_SLIDE_STAGE_CMDS.has(cmdId)) return;
      const handler = SLIDE_STAGE_HANDLERS[cmdId];
      if (typeof handler === "function") handler(ctx, cmdId, execRes);
      else ctx.stageBox.dataset.layoutState = execRes?.summary || cmdId;
      getWorkspacePanels().syncActiveSlideDomStylesToDeck();
    }

    function applySlideRibbonEffect(cmdId, execRes) {
      const curIdx = getActiveSlideIndex();
      const ctx = {
        lowerZone: document.getElementById("slide-lower-zone"),
        stageBox: document.getElementById("slide-stage-box"),
        titleZone: document.getElementById("slide-title-zone"),
        curIdx,
        curSlide: slideDeckState[curIdx],
      };
      const handled = slideTitleEffect(cmdId, ctx) || slideContentEffect(cmdId, execRes, ctx);
      if (!handled && ctx.stageBox) slideStageEffect(cmdId, execRes, ctx);
      const metaStatus = document.getElementById("slide-meta-status");
      if (metaStatus && execRes?.summary && cmdId !== "slide-mod-transition" && cmdId !== "slide-mod-master") {
        metaStatus.textContent =
          "슬라이드 " + (getActiveSlideIndex() + 1) + " / " + slideDeckState.length + " · " + execRes.summary;
      }
    }

    const PDF_BADGE_EFFECTS = {
      "pdf-mod-splitmerge": { cls: "pdf-splitmerge-badge", dataKey: "pdfSplitmerge", fallback: "페이지 분할·병합 준비 완료" },
    };

    function applyPdfBadge(spec, execRes) {
      const card = document.getElementById("pdf-page-card");
      if (!card) return;
      const existing = card.querySelector("." + spec.cls);
      const badge = existing || document.createElement("span");
      badge.className = spec.cls;
      badge.dataset[spec.dataKey] = "true";
      badge.textContent = execRes?.summary || spec.fallback;
      if (!existing) card.appendChild(badge);
    }

    async function applyRibbonDomSideEffects(cmdId, execRes, preparedEffect, options = {}) {
      const viewEffect = viewRibbonEffectFor(cmdId);
      if (viewEffect) {
        viewEffect(cmdId, execRes, preparedEffect, options);
        return;
      }
      if (applyDocumentPaneEffect(cmdId, execRes, options)) return;
      if (cmdId.startsWith("sheet-")) {
        applySheetRibbonEffect(cmdId, execRes, preparedEffect);
        return;
      }
      if (cmdId.startsWith("slide-")) {
        applySlideRibbonEffect(cmdId, execRes);
        return;
      }
      if (cmdId === "pdf-mod-rotate") {
        const rotated = typeof execRes?.pdfRotationDegrees === "number" ? execRes.pdfRotationDegrees : (getPdfRotationDeg() + 90) % 360;
        applyPdfRotationDom(rotated);
        getWorkspacePanels().applyPdfStudioFormState();
        return;
      }
      if (cmdId === "pdf-mod-tooffice") {
        await activatePaneInternal("CONV", false);
        return;
      }
      if (cmdId === "pdf-mod-highlight") getWorkspacePanels().applyPdfHighlight(options.highlight);
      if (cmdId === "pdf-mod-splitmerge" && getPdfEdit?.()?.isActive()) {
        // On the opened file the shell asks and does it; the badge tells what happened.
        applyPdfBadge(PDF_BADGE_EFFECTS[cmdId], { summary: await getPdfEdit().splitMerge() });
        return;
      }
      if (PDF_BADGE_EFFECTS[cmdId]) applyPdfBadge(PDF_BADGE_EFFECTS[cmdId], execRes);
      if (cmdId.startsWith("pdf-")) getWorkspacePanels().applyPdfStudioFormState();
    }

    // HWP ribbon commands edit the text-only fallback editor; the embedded editor has its own toolbar.
    function isHwpEmbedCommandBlocked(cmdId, mod) {
      const hwpHost = getHwpHost?.();
      if (mod !== "HWP" || !hwpHost?.isEmbedActive() || cmdId.endsWith("-view-theme")) return false;
      return true;
    }

    // 대화상자를 여는 명령은 상태 줄을 바꾸지 않는다.
    const SHEET_PAGE_COMMANDS = new Set(["sheet-layout-paper", "sheet-layout-orientation", "sheet-layout-margins"]);
    const DIALOG_COMMANDS = new Set(["sheet-insert-table", "sheet-mod-pivot", "sheet-mod-condfmt", "sheet-insert-link", "sheet-mod-freeze", "sheet-review-comment", "pdf-mod-highlight", "doc-mod-toc", "document-review-comment", "slide-mod-master"]);

    function isDocRestrictedRibbonBlocked(cmdId, mod) {
      if (mod !== "DOC") return false;
      if (!cmdId.startsWith("document-") && !cmdId.startsWith("doc-mod-")) return false;
      if (cmdId === "document-review-comment") return false;
      if (cmdId.includes("-view-") || cmdId.endsWith("-review-verify") || cmdId.endsWith("-review-stats") || cmdId.endsWith("-manuscript")) return false;
      const review = host.__EASYOFFICE_DOC_REVIEW_PANE__;
      const ed = document.getElementById("doc-editor");
      if (cmdId === "document-review-track" && review?.isTrackChangesLocked?.(ed) && ed?.dataset?.eoTrackChanges === "true") {
        const fb = document.getElementById("status-command-feedback");
        if (fb) fb.textContent = "편집 제한이 적용된 문서입니다";
        return true;
      }
      return Boolean(review?.guardEditing?.(document, ed));
    }

    function executeTrackedRibbonCommand(cmdId, options = {}) {
      if (isDocRestrictedRibbonBlocked(cmdId, options.targetModule || getActiveModule())) {
        return Promise.resolve(null);
      }
      // The highlight command asks for its phrase, kind and color first; the dialog's 확인 runs it again with them.
      if (cmdId === "pdf-mod-highlight" && !options.highlight) {
        getWorkspacePanels().openPdfHighlightDialog();
        return Promise.resolve(null);
      }
      // The table of contents asks for its levels first and the dialog's 확인 runs the command with them; the update only rebuilds the page's block.
      if (cmdId === "doc-mod-toc" && !options.toc) return Promise.resolve(getDocToc().open());
      if (cmdId === "doc-mod-toc-update") return Promise.resolve(getDocToc().update());
      // The Hangul window's edit-paper item is the embedded editor's own command (`page:setup`, F7).
      if (cmdId === "hwp-layout-paper" && getHwpHost?.()?.isEmbedActive()) {
        return Promise.resolve(getHwpHost().call("automation.execute", { id: "page:setup", allowDialog: true }).catch(() => {}));
      }
      // The sheet's paper, orientation and margin commands are the page setup dialog (`sheet-page.js`).
      if (SHEET_PAGE_COMMANDS.has(cmdId)) return Promise.resolve(getSheetController().runSheetStructure("page-setup"));
      // The page break splits the block at the caret in the page, like Ctrl+Enter in the editor.
      if (cmdId === "doc-mod-page-break") return Promise.resolve(getDocPages().insertPageBreak());
      // Dialog-based commands open cleanly without recording an empty undo step or stub nodes.
      if (cmdId === "document-insert-link" || cmdId === "hwp-insert-link" || cmdId === "slide-insert-link") {
        getDocLink().open();
        return Promise.resolve(null);
      }
      if (cmdId === "document-review-comment" || cmdId === "hwp-review-comment" || cmdId === "slide-review-comment") {
        host.__EASYOFFICE_DOC_NOTES_API__?.openNewCommentDialog?.();
        return Promise.resolve(null);
      }
      if (cmdId === "doc-mod-mailmerge" && !options.mailMergeValues) {
        getWorkspacePanels().openDocMailMergeDialog((values) =>
          executeTrackedRibbonCommand("doc-mod-mailmerge", { ...options, mailMergeValues: values })
        );
        return Promise.resolve(null);
      }
      if (cmdId === "document-insert-shape" || cmdId === "hwp-insert-shape") {
        getWorkspacePanels().openDocShapeDialog();
        return Promise.resolve(null);
      }
      if (cmdId === "sheet-insert-shape") { host.__EASYOFFICE_SHEET_SHAPES__?.openShapeDialog(null, "rect"); return Promise.resolve(null); }
      if (cmdId === "document-insert-chart" || cmdId === "hwp-insert-chart") {
        getWorkspacePanels().openDocChartDialog();
        return Promise.resolve(null);
      }
      if (cmdId === "document-data-fn-browser" || cmdId === "hwp-data-fn-browser") {
        getWorkspacePanels().openDocFnDialog();
        return Promise.resolve(null);
      }
      if (cmdId === "slide-insert-table" || cmdId === "slide-insert-chart" || cmdId === "slide-insert-shape") {
        host.__EASYOFFICE_SLIDE_CANVAS__?.dialogs?.openForRibbonCommand?.(cmdId);
        return Promise.resolve(null);
      }
      if (cmdId.endsWith("-review-verify") && !options.skipSecurityDialog && !isHwpEmbedCommandBlocked(cmdId, options.targetModule || getActiveModule())) {
        getWorkspacePanels().openToolDialog("security-dialog");
      }
      return enqueueWorkspaceHistoryOp(async () => {
        const sheetController = getSheetController();
        await sheetController.commitPendingFocusedSheetCell(true);
        const effectiveModule = options.targetModule || getActiveModule();
        // A sheet command changes cells of the sheet only: its step keeps those, not the workspace.
        const sheetStep = effectiveModule === "SHEET" && cmdId.startsWith("sheet-");
        const preSnapshot = sheetStep ? sheetHistory.begin(ribbonSheetScope(cmdId, sheetController)) : captureWorkspaceSnapshot(true);
        if (isHwpEmbedCommandBlocked(cmdId, effectiveModule)) return null;
        const preparedEffect = await prepareRibbonAsyncEffect(cmdId, effectiveModule);
        const currentStyle = normalizeRibbonStyleKey(localRibbonState.ribbonStyle);
        const execRes = await invokeIpc(
          "execute_ribbon_command",
          ribbonIpcPayload({ commandId: cmdId })
        );
        const ribbonModule = execRes?.activeModule || effectiveModule;
        if (!sheetStep) preSnapshot.ribbonModule = ribbonModule;
        syncLocalRibbonStateFromBackend(localRibbonState, execRes);
        localRibbonState.ribbonStyle = currentStyle;
        localRibbonState.darkThemeEnabled = host.__EASYOFFICE_THEME__.getEffective() === "dark";
        if (options.targetModule && options.targetModule !== getActiveModule()) {
          await activatePaneInternal(options.targetModule, false);
        } else {
          localRibbonState.activeModule = getActiveModule();
        }
        await applyRibbonDomSideEffects(cmdId, execRes, preparedEffect, options);
        // The sort runs on after the command returns: the step keeps the cells as they were, changed or not.
        // The 표 만들기 and 새 메모 dialogs make their own step when confirmed: opening them records none.
        if (cmdId === "sheet-insert-table" || cmdId === "document-review-comment" || cmdId === "sheet-review-comment" || cmdId === "slide-mod-master") {
          // nothing to keep
        } else if (sheetStep) sheetHistory.commit(preSnapshot, { compact: false, ribbonModule });
        else commitDeferredUndoSnapshot(preSnapshot);
        sheetController.refreshFocusedSheetCellPendingSnapshot();
        const fb = document.getElementById("status-command-feedback");
        if (fb && execRes && !options.skipFeedback && !DIALOG_COMMANDS.has(cmdId)) {
          const fallbackMsg = options.fallbackTitle ? "명령 실행: " + options.fallbackTitle : "";
          fb.textContent = execRes.summary || fallbackMsg;
        }
        return execRes;
      });
    }

    // 형광펜·밑줄 주석 대화상자: 확인은 입력을 명령에 실어 실행하고(실행 취소 한 단계), 빈 문구는 주석을 지웁니다.
    function bindPdfHighlightDialog() {
      const dialog = document.getElementById("pdf-highlight-dialog");
      const apply = () => {
        const value = (id) => document.getElementById(id)?.value ?? "";
        const highlight = {
          text: value("pdf-highlight-text").trim(),
          kind: value("pdf-highlight-kind-select"),
          color: value("pdf-highlight-color-select"),
        };
        dialog?.close?.();
        void executeTrackedRibbonCommand("pdf-mod-highlight", { highlight }).catch(() => {});
      };
      document.getElementById("btn-pdf-highlight-apply")?.addEventListener("click", apply);
    }

    return {
      enqueueWorkspaceHistoryOp,
      getHistoryMutationEpoch,
      beginHistoryGroup: () => workspaceHistory.beginGroup(),
      endHistoryGroup: () => workspaceHistory.endGroup(),
      sheetHistory,
      pushRawUndoSnapshot,
      commitDeferredUndoSnapshot,
      captureWorkspaceSnapshot,
      pushUndoSnapshot,
      pushRibbonUndoSnapshot: pushUndoSnapshot,
      restoreWorkspaceSnapshot,
      performWorkspaceUndo: () => workspaceHistory.undo(),
      performWorkspaceRedo: () => workspaceHistory.redo(),
      applyModuleAccent,
      activatePaneInternal,
      activatePane,
      executeTrackedRibbonCommand,
      bindPdfHighlightDialog,
    };
  }

  host.__EASYOFFICE_CREATE_RIBBON_HISTORY__ = createRibbonHistory;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
