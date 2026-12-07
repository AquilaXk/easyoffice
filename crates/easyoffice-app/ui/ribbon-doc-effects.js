(function (host) {
  "use strict";

  const DOC_RUN_COMMANDS = [
    ["-home-bold", "bold"],
    ["-home-italic", "italic"],
    ["-home-underline", "underline"],
  ];
  const MAX_DOC_COLUMNS = 3;
  const DEFAULT_ZOOM_PERCENT = 100;

  function cyclePreset(presets, current) {
    const curIdx = presets.indexOf(current);
    return presets[curIdx >= 0 ? (curIdx + 1) % presets.length : 1];
  }

  function docEffectTrack() {
    return host.__EASYOFFICE_DOC_NOTES_API__?.toggleTrackChanges?.(undefined, { undo: false, feedback: false });
  }

  function viewEffectTheme() {
    host.__EASYOFFICE_THEME__.toggle();
  }

  function commandSuffixOf(cmdId) {
    const idx = cmdId.indexOf("-");
    return idx >= 0 ? cmdId.slice(idx) : "";
  }

  function createRibbonDocEffects(deps) {
    const {
      document, localRibbonState, invokeIpc, extractEditableDocumentText,
      getSheetController, getWorkspacePanels, getDocRuns, getDocToc,
      getDocPageSetup, getDocTable, getActiveModule,
    } = deps;

    function syncDocStyleBarFromTarget(targetEl) {
      getWorkspacePanels().syncDocStyleBarFromTarget(targetEl);
    }

    function docEffectHomeStyle({ docEditor, targetEl }) {
      const select = document.getElementById("doc-style-select");
      const styles = select ? Array.from(select.options || []).map((o) => o.value).filter(Boolean) : [];
      if (styles.length === 0) return;
      const runs = getDocRuns();
      if (!runs.currentRange() && targetEl && docEditor.contains(targetEl)) {
        const anchor = targetEl.firstChild || targetEl;
        runs.setLastRange({ startContainer: anchor, startOffset: 0, endContainer: anchor, endOffset: 0, collapsed: true });
      }
      const curStyle = runs.styleNameOf?.(targetEl) || select.value || styles[0];
      const nextStyle = cyclePreset(styles, curStyle);
      runs.setStyle(nextStyle, { undo: false });
      syncDocStyleBarFromTarget(getWorkspacePanels().getFocusedDocBlock(docEditor));
    }

    function docEffectColumns({ docEditor, cmdId = "" }) {
      if (cmdId.startsWith("document-") && docEditor.dataset.eoDocFlavor !== "pages" && host.__EASYOFFICE_DOC_WORD_COLUMNS__) {
        host.__EASYOFFICE_DOC_WORD_COLUMNS__.open({ document, editor: docEditor, runs: getDocRuns() });
        return;
      }
      const curCols = Number(docEditor.style.columnCount || "1");
      const cols = curCols >= MAX_DOC_COLUMNS ? 1 : curCols + 1;
      docEditor.style.columnCount = cols > 1 ? String(cols) : "";
      for (const el of docEditor.querySelectorAll("[data-eo-cols]")) delete el.dataset.eoCols;
    }

    function docEffectPaper() { getDocPageSetup().open(); }
    function docEffectOrientation() { getDocPageSetup().turn(); }
    function docEffectMargins() { getDocPageSetup().nextMargins(); }

    function docEffectBorder({ docEditor }) {
      const range = getDocRuns().currentRange();
      const tableEl = range ? host.__EASYOFFICE_DOC_TABLE_GRID__.tableAt(docEditor, range.startContainer) : null;
      if (!tableEl) return;
      tableEl.style.borderStyle = tableEl.style.borderStyle !== "double" ? "double" : "";
    }

    function docEffectModuleSpecific({ docEditor, cmdId, execRes, options }) {
      const workspacePanels = getWorkspacePanels();
      workspacePanels.applyDocModuleSpecificDomEffect(cmdId, docEditor, execRes, options);
      workspacePanels.computeSmartStats();
      workspacePanels.renderModuleOutline(getActiveModule());
    }

    function docEffectToc({ options }) {
      const workspacePanels = getWorkspacePanels();
      getDocToc().applyOptions(options.toc);
      workspacePanels.computeSmartStats();
      workspacePanels.renderModuleOutline(getActiveModule());
    }

    function docEffectInsertTable({ docEditor }) {
      const { firstCell } = host.__EASYOFFICE_DOC_TABLE__.insertTable(docEditor, getDocRuns().currentRange());
      const range = document.createRange?.();
      const sel = host.getSelection?.();
      if (range && sel) {
        range.setStart(firstCell, 0);
        range.collapse(true);
        sel.removeAllRanges();
        sel.addRange(range);
      }
      getWorkspacePanels().computeSmartStats();
    }

    function docEffectSort({ execRes }) {
      return getDocTable().sortTableAt(Boolean(execRes?.sortAscending), { undo: false });
    }

    const DOC_EXACT_EFFECTS = {
      "hwp-mod-border": docEffectBorder,
      "doc-mod-toc": docEffectToc,
      "doc-mod-footnote": () => {
        host.__EASYOFFICE_DOC_NOTES_API__?.insertNote?.("footnote", undefined, { undo: false, feedback: false });
        getWorkspacePanels().computeSmartStats();
      },
      "doc-mod-mailmerge": docEffectModuleSpecific,
      "hwp-mod-header": docEffectModuleSpecific,
      "hwp-mod-field": docEffectModuleSpecific,
      "doc-mod-tableformula": () => getDocTable().recalculate(),
    };
    const DOC_SUFFIX_EFFECTS = {
      "-home-style": docEffectHomeStyle,
      "-review-track": docEffectTrack,
      "-layout-columns": docEffectColumns,
      "-layout-orientation": docEffectOrientation,
      "-layout-margins": docEffectMargins,
      "-layout-paper": docEffectPaper,
      "-insert-table": docEffectInsertTable,
      "-data-autosum": () => getDocTable().autoSum(),
      "-data-sort": docEffectSort,
    };

    function applyDocEditorRibbonEffect(docEditor, cmdId, execRes, options) {
      if (!docEditor) return false;
      const targetEl = getWorkspacePanels().getFocusedDocBlock(docEditor);
      const runProp = DOC_RUN_COMMANDS.find(([suffix]) => cmdId.endsWith(suffix));
      if (runProp) {
        getDocRuns().toggle(runProp[1], { undo: false });
        return true;
      }
      const runEffect = DOC_EXACT_EFFECTS[cmdId] || DOC_SUFFIX_EFFECTS[commandSuffixOf(cmdId)] || null;
      if (!runEffect) return false;
      const effectRes = runEffect({ docEditor, targetEl, cmdId, execRes, options });
      if (effectRes && effectRes.changed === false && options) options.skipFeedback = true;
      return true;
    }

    async function prepareRibbonAsyncEffect(cmdId, effectiveModule) {
      const sheetController = getSheetController();
      const workspacePanels = getWorkspacePanels();
      if (cmdId.endsWith("-review-verify")) {
        await workspacePanels.runModuleSecurityAudit(effectiveModule);
        return { kind: "securityAudit", auditOutcome: { ok: true, errorMessage: "" } };
      }
      if (cmdId.endsWith("-review-stats")) {
        const smartRes = await invokeIpc("run_smart_assistant", extractEditableDocumentText());
        return { kind: "smartStats", smartRes };
      }
      if (
        (cmdId === "sheet-data-autosum" || cmdId === "sheet-data-fn-browser") &&
        effectiveModule !== "DOC" &&
        effectiveModule !== "HWP"
      ) {
        const formulaPrep = await sheetController.prepareFormulaBarEvaluation({
          autoSum: cmdId === "sheet-data-autosum",
        });
        return { kind: "sheetFormula", formulaPrep };
      }
      return null;
    }

    function viewEffectZoom(_cmdId, execRes) {
      const zoom = Number(execRes?.zoomPercent || DEFAULT_ZOOM_PERCENT);
      if (host.__EASYOFFICE_ZOOM__?.apply) {
        host.__EASYOFFICE_ZOOM__.apply(zoom);
        return;
      }
      localRibbonState.zoomPercent = zoom;
      const stage = document.querySelector(".canvas-stage");
      if (stage) stage.style.zoom = zoom + "%";
      const zoomLabel = document.getElementById("status-zoom-label");
      if (zoomLabel) zoomLabel.textContent = zoom + "%";
      const slider = document.getElementById("status-zoom-slider");
      if (slider) slider.value = String(zoom);
    }

    function viewEffectRibbon(_cmdId, execRes) {
      localRibbonState.ribbonCollapsed =
        execRes?.ribbonCollapsed !== undefined ? Boolean(execRes.ribbonCollapsed) : !localRibbonState.ribbonCollapsed;
    }

    function viewEffectSplit(_cmdId, execRes) {
      const stage = document.querySelector(".canvas-stage");
      if (!stage) return;
      const nextSplit =
        execRes?.splitViewEnabled !== undefined ? Boolean(execRes.splitViewEnabled) : stage.dataset.splitView !== "true";
      stage.dataset.splitView = nextSplit ? "true" : "false";
      getWorkspacePanels().syncSplitComparePane(stage);
    }

    function viewEffectManuscript() {
      const docEditorEl = document.getElementById("doc-editor");
      const gridOn = docEditorEl ? !docEditorEl.classList.contains("manuscript-grid") : false;
      localRibbonState.manuscriptGridEnabled = gridOn;
      if (docEditorEl) docEditorEl.classList.toggle("manuscript-grid", gridOn);
      const gridBtn = document.getElementById("btn-toggle-doc-grid");
      if (gridBtn) {
        gridBtn.classList.toggle("active", gridOn);
        gridBtn.setAttribute("aria-pressed", gridOn ? "true" : "false");
      }
      const hwpNotice = document.getElementById("hwp-manuscript-preview");
      if (hwpNotice) {
        hwpNotice.classList.toggle("manuscript-grid", gridOn);
        hwpNotice.hidden = getActiveModule() !== "HWP" || !gridOn;
      }
      getWorkspacePanels().saveActiveDocTabState();
    }

    const applyAuditFromPrepared = (_id, _res, prepared, options) => {
      getWorkspacePanels().applySecurityAuditDom(prepared?.auditOutcome);
      if (options) options.skipFeedback = true;
    };
    const applyStatsFromPrepared = (_id, _res, prepared) => {
      const workspacePanels = getWorkspacePanels();
      workspacePanels.applySmartDiagnoseDom(prepared?.smartRes, false);
      workspacePanels.openStatsDialog(prepared?.smartRes);
    };

    const VIEW_SUFFIX_EFFECTS = {
      "-view-theme": viewEffectTheme,
      "-view-zoom": viewEffectZoom,
      "-view-ribbon": viewEffectRibbon,
      "-view-split": viewEffectSplit,
      "-review-verify": applyAuditFromPrepared,
      "-data-validation": (id) => {
        if (id.startsWith("sheet-")) getSheetController().openDataValidationDialog();
      },
      "-review-stats": applyStatsFromPrepared,
      "-manuscript": viewEffectManuscript,
      "-mod-manuscript": viewEffectManuscript,
    };

    function viewRibbonEffectFor(cmdId) {
      return VIEW_SUFFIX_EFFECTS[commandSuffixOf(cmdId)] || (cmdId.endsWith("-manuscript") ? viewEffectManuscript : null);
    }

    function applyDocumentPaneEffect(cmdId, execRes, options) {
      const curMod = getActiveModule();
      const docEditor = document.getElementById("doc-editor");
      const workspacePanels = getWorkspacePanels();
      const isConvDocCommand = cmdId.startsWith("document-") || cmdId.startsWith("doc-mod-");
      if (curMod === "CONV" && isConvDocCommand) {
        workspacePanels.restoreDocTabState("DOC");
        if (applyDocEditorRibbonEffect(docEditor, cmdId, execRes, options)) {
          workspacePanels.saveDocTabStateForModule("DOC");
          return true;
        }
      }
      if ((curMod === "DOC" || curMod === "HWP") && applyDocEditorRibbonEffect(docEditor, cmdId, execRes, options)) {
        workspacePanels.saveActiveDocTabState();
        return true;
      }
      return false;
    }

    return { prepareRibbonAsyncEffect, viewRibbonEffectFor, applyDocumentPaneEffect };
  }

  host.__EASYOFFICE_CREATE_RIBBON_DOC_EFFECTS__ = createRibbonDocEffects;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
