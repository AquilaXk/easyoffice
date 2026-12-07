(function (host) {
  "use strict";

  function syncDatasetFlag(el, key, val) {
    if (!el || typeof val !== "string") return;
    if (val) el.dataset[key] = val;
    else delete el.dataset[key];
  }

  function captureDocLayoutStyle(editor) {
    if (!editor) {
      return {
        columnCount: "",
        maxWidth: "",
        padding: "",
        minHeight: "",
        fontFamily: "",
        fontSize: "",
        lineHeight: "",
        textAlign: "",
        paperSize: "",
        eoPage: "",
        eoFirstPage: "",
        eoEvenOdd: "",
        eoTrackChanges: "",
        eoDefaults: "",
        eoWordMeta: "",
        eoWatermarkText: "",
        eoDocFlavor: "",
        styleRole: "",
        showCtrlMarks: "",
        showParaMarks: "true",
        manuscriptGrid: false,
      };
    }
    return {
      columnCount: editor.style.columnCount || "",
      maxWidth: editor.style.maxWidth || "",
      padding: editor.style.padding || "",
      minHeight: editor.style.minHeight || "",
      fontFamily: editor.style.fontFamily || "",
      fontSize: editor.style.fontSize || "",
      lineHeight: editor.style.lineHeight || "",
      textAlign: editor.style.textAlign || "",
      paperSize: editor.dataset.paperSize || "",
      eoPage: editor.dataset.eoPage || "",
      eoFirstPage: editor.dataset.eoFirstPage || "",
      eoEvenOdd: editor.dataset.eoEvenOdd || "",
      eoTrackChanges: editor.dataset.eoTrackChanges || "",
      eoDefaults: editor.dataset.eoDefaults || "",
      eoWordMeta: editor.dataset.eoWordMeta || "",
      eoWatermarkText: editor.dataset.eoWatermarkText || "",
      eoDocFlavor: editor.dataset.eoDocFlavor || "",
      styleRole: editor.dataset.styleRole || "",
      showCtrlMarks: editor.dataset.showCtrlMarks || "",
      showParaMarks: editor.dataset.showParaMarks || "",
      manuscriptGrid: editor.classList.contains("manuscript-grid"),
    };
  }

  function applyDocLayoutStyle(editor, layoutStyle) {
    if (!editor) return;
    const ls = layoutStyle || {};
    editor.style.columnCount = ls.columnCount || "";
    editor.style.maxWidth = ls.maxWidth || "";
    editor.style.padding = ls.padding || "";
    editor.style.minHeight = ls.minHeight || "";
    editor.style.fontFamily = ls.fontFamily || "";
    editor.style.fontSize = ls.fontSize || "";
    editor.style.lineHeight = ls.lineHeight || "";
    editor.style.textAlign = ls.textAlign || "";
    ["paperSize", "eoPage", "eoFirstPage", "eoEvenOdd", "eoTrackChanges", "eoDefaults", "eoWordMeta", "eoWatermarkText", "eoDocFlavor", "styleRole", "showCtrlMarks", "showParaMarks"].forEach((k) => {
      if (ls[k]) {
        editor.dataset[k] = ls[k];
      } else {
        delete editor.dataset[k];
      }
    });
    editor.classList.toggle("manuscript-grid", Boolean(ls.manuscriptGrid));
    host.__EASYOFFICE_DOC_WORD_COLUMNS__?.sync(editor);
    host.__EASYOFFICE_DOC_HYPHENATION__?.sync(editor);
    host.__EASYOFFICE_DOC_PAGE_LOOK__?.syncColor(editor);
    const wm = host.__EASYOFFICE_SAVE_DOC_META__?.readWordMeta?.(editor.dataset.eoWordMeta);
    if (wm?.docTheme) host.__EASYOFFICE_DOC_DESIGN__?.applyThemeVisualToEditor?.(editor, wm.docTheme);
    host.__EASYOFFICE_DOC_REVIEW_PANE__?.applyProtectionToEditor?.(editor.ownerDocument || host.document, editor, wm?.docProtection || null);
  }

  const { serializeDomChildren, restoreDomChildren, releaseDocImageUrls } = host.__EASYOFFICE_SHEET_UTILS__;

  function insertBeforePageLayer(docEditor, el) {
    const layer = docEditor.querySelector(":scope > footer.doc-page-layer");
    if (layer) {
      layer.before(el);
    } else {
      docEditor.appendChild(el);
    }
  }

  // Picking an entry closes the dialog first, so the focus the action sets is not undone by the
  // dialog handing focus back to its opener.
  function activateOutlineItem(outlineList, li, item) {
    for (const el of outlineList.querySelectorAll(".outline-item")) {
      el.classList.remove("active");
      el.setAttribute("aria-selected", "false");
      el.tabIndex = -1;
    }
    li.classList.add("active");
    li.setAttribute("aria-selected", "true");
    li.tabIndex = 0;
    const dialog = outlineList.closest?.("dialog");
    if (dialog?.open) dialog.close();
    if (typeof item.action === "function") item.action();
  }

  const OUTLINE_KEY_STEP = { ArrowDown: 1, ArrowUp: -1 };

  // Arrow keys move between entries (roving tabindex), Home/End jump, Enter/Space pick.
  function onOutlineKeydown(event, outlineList) {
    const rows = Array.from(outlineList.querySelectorAll(".outline-item"));
    const at = rows.indexOf(event.target);
    if (at < 0) return;
    let next = null;
    if (OUTLINE_KEY_STEP[event.key]) next = rows[Math.max(0, Math.min(rows.length - 1, at + OUTLINE_KEY_STEP[event.key]))];
    else if (event.key === "Home") next = rows[0];
    else if (event.key === "End") next = rows[rows.length - 1];
    else if (event.key === "Enter" || event.key === " ") return void (event.preventDefault(), event.target.click());
    else return;
    event.preventDefault();
    for (const row of rows) row.tabIndex = row === next ? 0 : -1;
    next.focus();
  }

  function createWorkspacePanels(deps) {
    const {
      document,
      docTabStore,
      sheetDataStore,
      slideDeckState,
      defaultHwpEditorNodes,
      isExcludedDocChromeElement,
      sheetController,
      getActiveModule,
      getActiveSheetName,
      getActiveSlideIndex,
      setActiveSlideIndex,
      getPdfRotationDeg,
      getWindowBridge,
      parseCellRefParts,
      extractEditableDocumentText,
      onSlideRendered,
    } = deps;

    let activeDocBlockEl = null;

    function syncDocStyleBarFromTarget(targetEl) {
      // With a live selection the character state (run model) wins over the block fallback below.
      if (deps.getDocRuns?.()?.syncToolbar()) return;
      const docEditor = document.getElementById("doc-editor");
      const boldBtn = document.getElementById("btn-stylebar-bold");
      const italicBtn = document.getElementById("btn-stylebar-italic");
      const underBtn = document.getElementById("btn-stylebar-underline");
      const sizeBadge = document.getElementById("doc-style-size-badge");
      const sizeInput = document.getElementById("doc-font-size-input");
      const fw = targetEl?.style?.fontWeight || "";
      const isBold = fw === "600" || fw === "700" || fw === "bold" || Number(fw) >= 600;
      if (boldBtn) boldBtn.setAttribute("aria-pressed", isBold ? "true" : "false");
      if (italicBtn) italicBtn.setAttribute("aria-pressed", targetEl?.style?.fontStyle === "italic" ? "true" : "false");
      if (underBtn) underBtn.setAttribute("aria-pressed", targetEl?.style?.textDecoration === "underline" ? "true" : "false");
      const rawSize = targetEl?.style?.fontSize || docEditor?.style?.fontSize || "10.0pt";
      const parsedNum = Number.parseFloat(rawSize);
      const formattedNum = Number.isFinite(parsedNum) ? parsedNum.toFixed(1) : "10.0";
      if (sizeInput) sizeInput.value = formattedNum;
      if (sizeBadge) {
        sizeBadge.textContent = rawSize.endsWith("px") ? rawSize : formattedNum + " pt";
      }
    }

    function setActiveDocBlock(el) {
      activeDocBlockEl = el;
      syncDocStyleBarFromTarget(el);
    }

    const captureEditorTab = (editor) => ({ editorNodes: serializeDomChildren(editor), layoutStyle: captureDocLayoutStyle(editor) });

    // Typing only marks the copy stale; the next read of `docTabStore[mod]` serializes the editor once, not per keystroke.
    const staleDocTabs = new Set();
    for (const mod of ["DOC", "HWP"]) {
      let stored = docTabStore[mod];
      Object.defineProperty(docTabStore, mod, {
        enumerable: true, configurable: true,
        get() {
          const editor = staleDocTabs.delete(mod) && document.getElementById("doc-editor");
          if (editor) stored = captureEditorTab(editor);
          return stored;
        },
        set(next) { staleDocTabs.delete(mod); stored = next; },
      });
    }

    function saveDocTabStateForModule(mod) {
      const editor = (mod === "DOC" || mod === "HWP") && document.getElementById("doc-editor");
      if (editor) docTabStore[mod] = captureEditorTab(editor);
      const stage = document.querySelector(".canvas-stage");
      if (stage?.dataset?.splitView === "true") syncSplitComparePane(stage);
    }
    const saveActiveDocTabState = () => saveDocTabStateForModule(getActiveModule());
    const markActiveDocTabStale = () => { if (["DOC", "HWP"].includes(getActiveModule())) staleDocTabs.add(getActiveModule()); };

    function ensureDefaultDocTabStore() {
      const editor = document.getElementById("doc-editor");
      if (!docTabStore.DOC && editor) docTabStore.DOC = captureEditorTab(editor);
      if (!docTabStore.HWP) {
        docTabStore.HWP = { editorNodes: structuredClone(defaultHwpEditorNodes || []), layoutStyle: captureDocLayoutStyle(null) };
      }
    }

    function computeDocTableSummary() {
      const numCells = document.querySelectorAll(
        "#doc-table-body tr:not(#doc-table-sum-row) [data-doc-num]"
      );
      let total = 0;
      let count = 0;
      numCells.forEach((cell) => {
        const textCandidate = (cell.textContent || "").trim();
        const raw = (textCandidate || cell.dataset.docNum || "0").replaceAll(",", "");
        const val = Number.parseFloat(raw);
        if (!Number.isNaN(val)) {
          cell.dataset.docNum = String(val);
          total += val;
          count += 1;
        } else if (textCandidate !== "") {
          cell.dataset.docNum = "0";
        }
      });
      const avg = count > 0 ? Math.round((total / count) * 100) / 100 : 0;
      const sumCell = document.getElementById("doc-table-sum-cell");
      if (sumCell) {
        sumCell.textContent = String(total);
        sumCell.dataset.docNum = String(total);
        sumCell.dataset.docAvg = String(avg);
        sumCell.dataset.docCount = String(count);
      }
      const statusEl =
        document.getElementById("doc-table-summary") ||
        document.getElementById("status-message") ||
        document.getElementById("status-command-feedback");
      if (statusEl) {
        statusEl.textContent =
          "표 =SUM(ABOVE) 합계: " +
          total +
          "백만원 · 평균(AVERAGE): " +
          avg +
          "백만원 · 개수(COUNT): " +
          count +
          "건";
      }
    }

    function syncActiveSlideDomStylesToDeck() {
      const idx = getActiveSlideIndex();
      const slide = slideDeckState[idx];
      if (!slide) return;
      const titleZone = document.getElementById("slide-title-zone");
      const lowerZone = document.getElementById("slide-lower-zone");
      const stageBox = document.getElementById("slide-stage-box");
      if (titleZone) {
        slide.titleStyle = {
          fontWeight: titleZone.style.fontWeight || "",
          fontStyle: titleZone.style.fontStyle || "",
          textDecoration: titleZone.style.textDecoration || "",
          color: titleZone.style.color || "",
          fontSize: titleZone.style.fontSize || "",
        };
      }
      if (lowerZone) {
        slide.lowerColumnCount = lowerZone.style.columnCount || "";
        const extraHolder = document.createElement("div");
        const bodyParts = [];
        Array.from(lowerZone.childNodes || []).forEach((node) => {
          if (node.nodeType === 1 && node.dataset?.slideObject) {
            extraHolder.appendChild(node.cloneNode(true));
          } else {
            const txt = node.textContent || "";
            if (node.nodeType === 3 ? txt.trim() : txt) bodyParts.push(txt);
          }
        });
        slide.lower = bodyParts.join("\n");
        slide.insertedNodes = serializeDomChildren(extraHolder);
      }
      if (stageBox) {
        slide.stagePadding = stageBox.style.padding || "";
        slide.presenterMode = stageBox.dataset.presenterMode || "";
        slide.layout = stageBox.dataset.layout || slide.layout || "titleAndContent";
        slide.orientation = stageBox.dataset.orientation === "portrait" ? "portrait" : (slide.orientation === "portrait" ? "portrait" : "landscape");
      }
    }

    function applySlideDomStyles(slide) {
      const titleZone = document.getElementById("slide-title-zone");
      const lowerZone = document.getElementById("slide-lower-zone");
      const stageBox = document.getElementById("slide-stage-box");
      const ts = slide?.titleStyle || {};
      if (titleZone) {
        titleZone.style.fontWeight = ts.fontWeight || "";
        titleZone.style.fontStyle = ts.fontStyle || "";
        titleZone.style.textDecoration = ts.textDecoration || "";
        titleZone.style.color = ts.color || "";
        titleZone.style.fontSize = ts.fontSize || "";
      }
      if (lowerZone) {
        lowerZone.style.columnCount = slide?.lowerColumnCount || "";
      }
      if (stageBox) {
        stageBox.style.padding = slide?.stagePadding || "";
        stageBox.dataset.layout = slide?.layout || "titleAndContent";
        stageBox.dataset.orientation = slide?.orientation === "portrait" ? "portrait" : "landscape";
        if (slide?.presenterMode) {
          stageBox.dataset.presenterMode = slide.presenterMode;
        } else {
          delete stageBox.dataset.presenterMode;
        }
      }
    }

    function switchToSlideIndex(idx) {
      syncActiveSlideDomStylesToDeck();
      renderSlideDeck(idx);
    }

    function renderSlideDeck(requestedIdx) {
      const idx = Math.max(0, Math.min(Number(requestedIdx) || 0, slideDeckState.length - 1));
      setActiveSlideIndex(idx);
      const slide = slideDeckState[idx] || slideDeckState[0];
      const titleZone = document.getElementById("slide-title-zone");
      const lowerZone = document.getElementById("slide-lower-zone");
      const notesInput = document.getElementById("slide-presenter-notes");
      const transSelect = document.getElementById("slide-transition-select");
      const metaStatus = document.getElementById("slide-meta-status");

      if (titleZone) {
        const h2 = document.createElement("h2");
        h2.textContent = slide.title || "";
        titleZone.replaceChildren(h2);
      }
      if (lowerZone) {
        const p = document.createElement("p");
        p.textContent = slide.lower || "";
        lowerZone.replaceChildren(p);
        if (Array.isArray(slide.insertedNodes) && slide.insertedNodes.length > 0) {
          const extraHolder = document.createElement("div");
          restoreDomChildren(extraHolder, slide.insertedNodes, document);
          Array.from(extraHolder.childNodes).forEach((node) => {
            lowerZone.appendChild(node);
          });
        }
      }
      applySlideDomStyles(slide);
      if (notesInput) notesInput.value = slide.notes;
      if (transSelect) transSelect.value = slide.transition;
      if (metaStatus) {
        const transitionLabel = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__.TRANSITION_LABELS[slide.transition] || slide.transition;
        metaStatus.textContent =
          "슬라이드 " + (idx + 1) + " / " + slideDeckState.length + " · 전환: " + transitionLabel;
      }

      onSlideRendered?.(idx);
      host.__EASYOFFICE_SLIDE_HANDOUT__?.setHandoutHeaderFooter?.(slideDeckState[0]?.handoutFooter ?? null);
      if (getActiveModule() === "SLIDE") {
        renderModuleOutline("SLIDE");
      }
      const stage = document.querySelector(".canvas-stage");
      if (stage?.dataset?.splitView === "true") syncSplitComparePane(stage);
    }

    let pdfOutlines = [];
    let pdfExtractedFields = [];
    let pdfPages = [];
    let pdfCurrentPage = 1;

    function goToPdfPage(pageNum) {
      const total = Math.max(1, pdfPages.length);
      const next = Math.max(1, Math.min(total, Math.trunc(Number(pageNum) || 1)));
      pdfCurrentPage = next;
      const badge = document.getElementById("pdf-page-indicator");
      if (badge) { badge.textContent = "쪽 " + next + " / " + total; badge.hidden = pdfPages.length === 0; }
      const card = document.getElementById("pdf-page-card"); if (card) card.dataset.activePage = String(next);
      return next;
    }

    function normalizePdfExtractedFields(fields) {
      if (!Array.isArray(fields)) return [];
      return fields
        .filter((f) => f && typeof f.name === "string" && f.name.trim())
        .map((f) => ({ name: f.name.trim(), value: f.value == null ? "" : String(f.value) }));
    }

    function renderPdfExtractedFields(fields) {
      const box = document.getElementById("pdf-form-extracted");
      if (!box) return;
      box.replaceChildren();
      if (!fields || fields.length === 0) {
        box.hidden = true;
        return;
      }
      for (const field of fields) {
        const chip = document.createElement("span");
        chip.className = "pdf-form-extracted-chip";
        chip.textContent = field.name + ": " + (field.value || "(입력 없음)");
        box.appendChild(chip);
      }
      box.hidden = false;
    }

    function capturePdfStudioState() {
      const bodyParagraphs = Array.from(
        document.querySelectorAll("#pdf-page-card p:not(#pdf-form-status)")
      );
      const headingEl = document.querySelector("#pdf-page-card h3");
      const card = document.getElementById("pdf-page-card");
      return {
        stampValue: document.getElementById("pdf-stamp-select")?.value ?? "승인필",
        stampBadge: document.getElementById("pdf-stamp-badge")?.textContent ?? "승인필",
        watermarkInput: document.getElementById("pdf-watermark-input")?.value ?? "",
        watermarkLayer: document.getElementById("pdf-watermark-layer")?.textContent ?? "",
        applicant: document.getElementById("pdf-form-applicant")?.value ?? "",
        dept: document.getElementById("pdf-form-dept")?.value ?? "",
        formFields: pdfExtractedFields.map((f) => ({ name: f.name, value: f.value })),
        formVisible: !document.getElementById("pdf-acroform-grid")?.hidden,
        highlightInput: document.getElementById("pdf-highlight-input")?.value ?? "",
        highlightKind: document.getElementById("pdf-highlight-kind")?.value,
        highlightColor: document.getElementById("pdf-highlight-color")?.value,
        cardHeadingNodes: headingEl ? serializeDomChildren(headingEl) : [],
        cardBodyParagraphsNodes: bodyParagraphs.map((p) => serializeDomChildren(p)),
        formStatus: document.getElementById("pdf-form-status")?.textContent ?? "",
        highlightText: card?.querySelector(".pdf-highlight-badge")?.textContent ?? "",
        splitMergeText: card?.querySelector(".pdf-splitmerge-badge")?.textContent ?? "",
        outlines: pdfOutlines.slice(),
        pages: pdfPages.slice(),
        currentPage: pdfCurrentPage,
      };
    }

    // [element id, property on that element, key in the saved pdfStudio state]
    const PDF_STUDIO_FIELD_RESTORES = [
      ["pdf-stamp-select", "value", "stampValue"],
      ["pdf-stamp-badge", "textContent", "stampBadge"],
      ["pdf-watermark-input", "value", "watermarkInput"],
      ["pdf-watermark-layer", "textContent", "watermarkLayer"],
      ["pdf-form-applicant", "value", "applicant"],
      ["pdf-form-dept", "value", "dept"],
      ["pdf-highlight-input", "value", "highlightInput"],
      ["pdf-highlight-kind", "value", "highlightKind"],
      ["pdf-highlight-color", "value", "highlightColor"],
    ];

    function restorePdfCardHeading(pdfStudio) {
      const cardHeading = document.querySelector("#pdf-page-card h3");
      if (!cardHeading) return;
      if (Array.isArray(pdfStudio.cardHeadingNodes)) {
        restoreDomChildren(cardHeading, pdfStudio.cardHeadingNodes, document);
      } else if (pdfStudio.cardHeading !== undefined) {
        cardHeading.textContent = pdfStudio.cardHeading;
      }
    }

    function restorePdfCardParagraphs(card, nodesPerParagraph) {
      const formStatus = document.getElementById("pdf-form-status");
      const existingPs = Array.from(card.querySelectorAll("p:not(#pdf-form-status)"));
      while (existingPs.length > nodesPerParagraph.length) {
        existingPs.pop().remove();
      }
      while (existingPs.length < nodesPerParagraph.length) {
        const newP = document.createElement("p");
        if (formStatus && formStatus.parentElement === card) formStatus.before(newP);
        else card.appendChild(newP);
        existingPs.push(newP);
      }
      nodesPerParagraph.forEach((nodes, idx) => restoreDomChildren(existingPs[idx], nodes, document));
    }

    function restorePdfCardBody(pdfStudio, card) {
      if (Array.isArray(pdfStudio.cardBodyParagraphsNodes) && card) {
        restorePdfCardParagraphs(card, pdfStudio.cardBodyParagraphsNodes);
      } else if (pdfStudio.cardBody !== undefined) {
        const firstBody = document.querySelector("#pdf-page-card p:not(#pdf-form-status)");
        if (firstBody) firstBody.textContent = pdfStudio.cardBody;
      }
    }

    // Adds, updates or removes an annotation badge so the card matches the saved text.
    function syncPdfCardBadge(card, spec, text) {
      const existing = card.querySelector("." + spec.cls);
      if (!text) {
        existing?.remove();
        return;
      }
      const badge = existing || document.createElement("span");
      badge.className = spec.cls;
      badge.dataset[spec.dataKey] = "true";
      badge.textContent = text;
      if (!existing) card.appendChild(badge);
    }

    function setPdfFormVisibility(visible) {
      const grid = document.getElementById("pdf-acroform-grid");
      if (grid) grid.hidden = !visible;
      const btn = document.getElementById("btn-pdf-form-toggle");
      if (btn) btn.setAttribute("aria-pressed", visible ? "true" : "false");
    }

    function togglePdfFormPanel() {
      const grid = document.getElementById("pdf-acroform-grid");
      if (!grid) return;
      const nextVisible = Boolean(grid.hidden);
      setPdfFormVisibility(nextVisible);
      if (nextVisible) document.getElementById("pdf-form-applicant")?.focus?.();
    }

    function restorePdfStudioState(pdfStudio) {
      if (!pdfStudio) return;
      pdfOutlines = Array.isArray(pdfStudio.outlines) ? pdfStudio.outlines.slice() : [];
      pdfPages = Array.isArray(pdfStudio.pages) ? pdfStudio.pages.slice() : [];
      goToPdfPage(pdfStudio.currentPage || 1);
      pdfExtractedFields = normalizePdfExtractedFields(pdfStudio.formFields);
      renderPdfExtractedFields(pdfExtractedFields);
      for (const [id, prop, key] of PDF_STUDIO_FIELD_RESTORES) {
        const el = document.getElementById(id);
        if (el && pdfStudio[key] !== undefined) el[prop] = pdfStudio[key];
      }
      const hasFormValues =
        String(pdfStudio.applicant || "").trim() !== "" ||
        String(pdfStudio.dept || "").trim() !== "" ||
        pdfExtractedFields.length > 0;
      setPdfFormVisibility(pdfStudio.formVisible !== undefined ? Boolean(pdfStudio.formVisible) : hasFormValues);
      restorePdfCardHeading(pdfStudio);
      const card = document.getElementById("pdf-page-card");
      restorePdfCardBody(pdfStudio, card);
      if (card) {
        syncPdfCardBadge(card, { cls: "pdf-highlight-badge", dataKey: "pdfHighlight" }, pdfStudio.highlightText);
        syncPdfCardBadge(card, { cls: "pdf-splitmerge-badge", dataKey: "pdfSplitmerge" }, pdfStudio.splitMergeText);
      }
      const formStatus = document.getElementById("pdf-form-status");
      if (formStatus && pdfStudio.formStatus !== undefined) formStatus.textContent = pdfStudio.formStatus;
      syncPdfEmptyState();
    }

    // The toolbar controls that act on an opened file (rhwp-studio disables its tools without a document).
    const PDF_FILE_CONTROL_IDS = ["btn-pdf-rotate", "pdf-stamp-select", "pdf-watermark-input", "btn-pdf-form-toggle", "btn-pdf-apply"];

    // Without an opened file the pane shows only the home screen's empty hint, no paper card.
    function syncPdfEmptyState() {
      const pane = document.getElementById("pane-pdf");
      const text = document.querySelectorAll("#pdf-page-card h3, #pdf-page-card p:not(#pdf-form-status)");
      if (!pane) return;
      const empty = Array.from(text).every((el) => !el.textContent.trim());
      pane.dataset.empty = String(empty);
      const card = document.getElementById("pdf-page-card");
      if (card) card.hidden = empty;
      for (const id of PDF_FILE_CONTROL_IDS) {
        const control = document.getElementById(id);
        if (control) control.disabled = empty;
      }
    }

    // The highlight annotation lives in three hidden state fields (so snapshots, the PII scrub and the
    // save payload read one place); the dialog edits a copy and the command applies it.
    function openPdfHighlightDialog() {
      const field = (id) => document.getElementById(id);
      const sync = host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect;
      field("pdf-highlight-text").value = field("pdf-highlight-input")?.value ?? "";
      for (const [pick, state] of [["pdf-highlight-kind-select", "pdf-highlight-kind"], ["pdf-highlight-color-select", "pdf-highlight-color"]]) {
        const select = field(pick);
        if (!select) continue;
        select.value = field(state)?.value || select.querySelector("option")?.value || "";
        sync?.(select);
      }
      tools.openToolDialog("pdf-highlight-dialog");
      field("pdf-highlight-text").focus?.();
    }

    // Stores the confirmed phrase, kind and color (an empty phrase clears them) and shows the card badge.
    function applyPdfHighlight(highlight) {
      const text = String(highlight?.text ?? "").trim();
      const set = (id, value) => {
        const el = document.getElementById(id);
        if (el) el.value = value;
      };
      set("pdf-highlight-input", text);
      if (text) {
        set("pdf-highlight-kind", highlight.kind === "underline" ? "underline" : "highlight");
        set("pdf-highlight-color", highlight.color || "#FFFF00");
      }
      const card = document.getElementById("pdf-page-card");
      const kind = document.getElementById("pdf-highlight-kind")?.value;
      if (card) syncPdfCardBadge(card, { cls: "pdf-highlight-badge", dataKey: "pdfHighlight" }, text ? tools.describePdfHighlight(text, kind) : "");
    }

    function applyPdfStudioFormState() {
      const stampSel = document.getElementById("pdf-stamp-select");
      const wmInput = document.getElementById("pdf-watermark-input");
      const appInput = document.getElementById("pdf-form-applicant");
      const deptInput = document.getElementById("pdf-form-dept");
      const stampBadge = document.getElementById("pdf-stamp-badge");
      const wmLayer = document.getElementById("pdf-watermark-layer");
      const formStatus = document.getElementById("pdf-form-status");

      if (stampBadge && stampSel) stampBadge.textContent = stampSel.value;
      if (wmLayer && wmInput) wmLayer.textContent = wmInput.value;
      const appVal = (appInput?.value || "").trim();
      const deptVal = (deptInput?.value || "").trim();
      const hasFormValues = appVal !== "" || deptVal !== "";
      const gridVisible = !document.getElementById("pdf-acroform-grid")?.hidden;
      if (hasFormValues && !gridVisible) setPdfFormVisibility(true);
      if (formStatus && appInput && deptInput) {
        if (hasFormValues || gridVisible) {
          formStatus.textContent =
            "양식 반영 완료 · 신청인: " + appInput.value + " / 부서: " + deptInput.value + " / 회전: " + getPdfRotationDeg() + "°";
        } else {
          formStatus.textContent = "적용 완료 · 회전: " + getPdfRotationDeg() + "°";
        }
      }
    }

    function syncSplitComparePane(stage) {
      host.__EASYOFFICE_SPLIT_COMPARE__?.syncSplitComparePane?.(document, stage, {
        getActiveModule, getActiveSheetName, getWindowBridge,
        sheetDataStore, parseCellRefParts, slideDeckState,
        extractEditableDocumentText, isNonParagraphStudioContainer,
      });
    }

    function captureWorkspaceViewState() {
      const stage = document.querySelector(".canvas-stage");
      return {
        canvasZoom: stage?.style?.zoom || "",
        canvasSplit: stage?.dataset?.splitView || "",
      };
    }

    function restoreWorkspaceViewState(viewState) {
      if (!viewState) return;
      const stage = document.querySelector(".canvas-stage");
      if (stage) {
        stage.style.zoom = viewState.canvasZoom || "";
        syncDatasetFlag(stage, "splitView", viewState.canvasSplit || "");
        syncSplitComparePane(stage);
      }
      const zoomText = viewState.canvasZoom || "100%";
      const zoomLabel = document.getElementById("status-zoom-label");
      if (zoomLabel) zoomLabel.textContent = zoomText;
      const zoomSlider = document.getElementById("status-zoom-slider");
      host.__EASYOFFICE_ZOOM_RANGE__.syncSlider(zoomSlider, getActiveModule());
      if (zoomSlider) zoomSlider.value = String(Number.parseInt(zoomText, 10) || 100);
    }

    function focusOutlineItem(label, targetId, active) {
      return { label, action: () => document.getElementById(targetId)?.focus(), active };
    }

    function docOutlineItems() {
      const headings = document.querySelectorAll("#doc-editor h1, #doc-editor h2, #doc-editor h3, #doc-editor h4, #doc-editor h5, #doc-editor h6");
      const items = [];
      for (const h of headings) {
        const text = (h.textContent || "").trim();
        if (!text) continue;
        const level = Number(String(h.tagName || "H1")[1]) || 1;
        const indent = level > 1 ? "  ".repeat(level - 1) : "";
        items.push({
          label: indent + text,
          action: () => h.scrollIntoView({ behavior: "smooth", block: "nearest" }),
          active: items.length === 0,
        });
      }
      return items;
    }

    function switchSheetTabQuietly(sName) {
      void sheetController.switchSheetTab(sName).catch(() => {});
    }

    function sheetOutlineItems() {
      const curSheet = getActiveSheetName();
      const tabLabels = new Map();
      for (const btn of document.querySelectorAll("#sheet-tab-bar .sheet-tab-btn[data-sheet-tab]")) {
        tabLabels.set(btn.dataset.sheetTab, (btn.textContent || "").trim());
      }
      const allKeys = Object.keys(sheetDataStore);
      const visibleKeys = host.__EASYOFFICE_SHEET_TAB_STRIP__?.visibleOf?.(allKeys) || allKeys;
      const items = visibleKeys.map((sName, idx) => ({
        label: idx + 1 + ". " + (tabLabels.get(sName) || sName),
        action: () => switchSheetTabQuietly(sName),
        active: curSheet === sName,
      }));
      const names = host.__EASYOFFICE_SHEET_NAMES__?.getAll?.() || [];
      names.forEach((def) => {
        if (!def?.name || !def?.refersTo) return;
        items.push({
          label: "이름: " + def.name + " (" + def.refersTo + ")",
          action: () => sheetController.updateSheetSelectionAndAggregates(String(def.refersTo).replace(/^=?([^!]+!)?/, "") || "A1"),
          active: false,
        });
      });
      const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
      visibleKeys.forEach((sName) => {
        (layoutApi?.tablesOf?.(sName) || []).forEach((tbl) => {
          items.push({
            label: "표: " + (tbl.name || tbl.ref || sName),
            action: () => switchSheetTabQuietly(sName),
            active: false,
          });
        });
      });
      return items;
    }

    function slideOutlineItems() {
      const curSlideIdx = getActiveSlideIndex();
      return slideDeckState.map((s, idx) => ({
        label: idx + 1 + ". " + s.title,
        action: () => switchToSlideIndex(idx),
        active: idx === curSlideIdx,
      }));
    }

    function buildOutlineItems(mod) {
      const ext = host.__EASYOFFICE_BASE_BOARD_HOST__?.outlineItems?.(mod);
      if (ext) return ext;
      if (mod === "DOC" || mod === "HWP") return docOutlineItems();
      if (mod === "SHEET") return sheetOutlineItems();
      if (mod === "SLIDE") return slideOutlineItems();
      if (mod === "PDF") {
        return pdfOutlines.map((node, idx) => ({
          label: "  ".repeat(Math.max(0, Number(node.level || 1) - 1)) + String(node.title || ""),
          action: () => document.getElementById("pdf-page-card")?.focus?.(),
          active: idx === 0,
        }));
      }
      return [];
    }

    function renderModuleOutline(mod) {
      const outlineList = document.getElementById("outline-list");
      if (!outlineList) return;
      const items = buildOutlineItems(mod);
      outlineList.replaceChildren();
      outlineList.setAttribute("role", "listbox");
      if (!outlineList.dataset.keysBound) {
        outlineList.dataset.keysBound = "true";
        outlineList.addEventListener("keydown", (event) => onOutlineKeydown(event, outlineList));
      }
      const tabStop = Math.max(0, items.findIndex((item) => item.active));
      for (const [index, item] of items.entries()) {
        const li = document.createElement("li");
        li.className = "outline-item" + (item.active ? " active" : "");
        li.textContent = item.label;
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", item.active ? "true" : "false");
        li.tabIndex = index === tabStop ? 0 : -1;
        li.addEventListener("click", () => activateOutlineItem(outlineList, li, item));
        outlineList.appendChild(li);
      }
    }

    const tools = host.__EASYOFFICE_CREATE_WORKSPACE_TOOLS__(deps, {
      saveActiveDocTabState,
      ensureDefaultDocTabStore,
      getFocusedDocBlock,
      computeDocTableSummary,
      syncActiveSlideDomStylesToDeck,
      renderSlideDeck,
      applyPdfStudioFormState,
      renderModuleOutline,
    });
    host.__EASYOFFICE_MODULE_FIND_HOOKS__ = {
      getSlideDeck: () => slideDeckState,
      getSlideIndex: deps.getActiveSlideIndex,
      switchSlide: switchToSlideIndex,
      renderSlideDeck,
      getPdfPages: () => pdfPages,
      getPdfCurrentPage: () => pdfCurrentPage,
      goToPdfPage,
    };

    function syncBtnPressed(id, on) {
      const btn = document.getElementById(id);
      if (!btn) return;
      btn.classList.toggle("active", on);
      btn.setAttribute("aria-pressed", on ? "true" : "false");
    }

    function setElField(id, prop, val) {
      const el = document.getElementById(id);
      if (el) el[prop] = val;
    }

    function restoreDocTabState(mod) {
      if (mod !== "DOC" && mod !== "HWP") return;
      ensureDefaultDocTabStore();
      const saved = docTabStore[mod];
      if (!saved) return;
      const editor = document.getElementById("doc-editor");
      if (editor) {
        restoreDomChildren(editor, saved.editorNodes || [], document);
        releaseDocImageUrls(editor);
        applyDocLayoutStyle(editor, saved.layoutStyle);
      }
      const flavor = mod === "DOC" && editor?.dataset?.eoDocFlavor === "pages" ? "pages" : "";
      deps.getDocRuns?.()?.syncStyleOptions?.(mod, flavor);
      const defaultRole = mod === "HWP" ? "바탕글" : flavor === "pages" ? "본문" : "표준";
      const roleVal = editor?.dataset?.styleRole && (mod === "HWP" ? editor.dataset.styleRole === "바탕글" : flavor === "pages" ? editor.dataset.styleRole === "본문" : editor.dataset.styleRole === "표준") ? editor.dataset.styleRole : defaultRole;
      setElField("doc-style-role-badge", "textContent", roleVal);
      setElField("doc-style-select", "value", roleVal);
      host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(document.getElementById("doc-style-select"));
      const fontVal = editor?.style?.fontFamily || (mod === "HWP" ? "함초롬바탕" : "맑은 고딕");
      setElField("doc-font-select", "value", fontVal);
      setElField("doc-style-font-badge", "textContent", fontVal);
      // Without a selection the controls show the document-level values; a selection shows its paragraph (doc-runs-ui).
      const alignMode = editor?.style?.textAlign || (mod === "HWP" ? "justify" : "left");
      ["left", "center", "right", "justify", "distribute", "divide"].forEach((m) =>
        syncBtnPressed("btn-align-" + m, m === alignMode)
      );
      const rootLine = Math.round(Number.parseFloat(editor?.style?.lineHeight || "") * 100);
      deps.getDocRuns?.()?.showLineSpacing(rootLine > 0 ? rootLine : (mod === "HWP" ? 160 : 108));
      [
        ["btn-toggle-ctrl-marks", "showCtrlMarks"],
        ["btn-toggle-para-marks", "showParaMarks"],
      ].forEach(([id, key]) => syncBtnPressed(id, editor?.dataset?.[key] === "true"));
      const isGrid = Boolean(editor?.classList?.contains("manuscript-grid"));
      syncBtnPressed("btn-toggle-doc-grid", isGrid);
      document.getElementById("hwp-manuscript-preview")?.classList.toggle("manuscript-grid", isGrid);
      activeDocBlockEl = null;
      syncDocStyleBarFromTarget(editor ? getFocusedDocBlock(editor) : null);
      computeDocTableSummary();
      tools.computeSmartStats();
      host.__EASYOFFICE_DOC_NOTES_API__?.syncAll?.();
    }

    const STUDIO_CONTAINER_CLASSES = [
      "eo-hwp-header",
      "eo-doc-toc",
      "eo-doc-notes",
      "eo-doc-footnote",
      "eo-process-flow",
      "eo-criteria-panel",
    ];

    function isNonParagraphStudioContainer(el) {
      if (el?.nodeType !== 1) return false;
      if (isExcludedDocChromeElement(el)) return true;
      if (el.dataset?.eoNotes !== undefined || el.dataset?.eoComments !== undefined) return true;
      const tag = (el.tagName || "").toUpperCase();
      if (tag === "HEADER" || tag === "NAV" || tag === "ASIDE") return true;
      return STUDIO_CONTAINER_CLASSES.some((cls) => el.classList?.contains(cls));
    }

    function findEditableDocBlock(node, docEditor) {
      if (!node || !docEditor) return null;
      let cur = node.nodeType === 1 ? node : node.parentElement;
      let candidateLi = null;
      while (cur && cur !== docEditor) {
        if (!candidateLi && (cur.tagName || "").toUpperCase() === "LI") {
          candidateLi = cur;
        }
        if (cur.parentElement === docEditor) {
          if (cur.classList?.contains("eo-criteria-panel")) return candidateLi;
          return isNonParagraphStudioContainer(cur) ? null : candidateLi || cur;
        }
        cur = cur.parentElement;
      }
      return null;
    }

    function getFocusedDocBlock(docEditor) {
      if (!docEditor) return null;
      const sel = host.getSelection ? host.getSelection() : null;
      if (sel?.anchorNode) {
        const block = findEditableDocBlock(sel.anchorNode, docEditor);
        if (block) {
          activeDocBlockEl = block;
          return block;
        }
      }
      if (
        activeDocBlockEl &&
        docEditor.contains(activeDocBlockEl) &&
        !isNonParagraphStudioContainer(activeDocBlockEl)
      ) {
        return activeDocBlockEl;
      }
      const children = Array.from(docEditor.children || []);
      const firstBlock = children.find((el) => !isNonParagraphStudioContainer(el));
      return firstBlock || docEditor;
    }

    function appendDocTableRow() {
      const tbody = document.getElementById("doc-table-body");
      if (!tbody) return;
      const tr = document.createElement("tr");
      const tdDept = document.createElement("td");
      tdDept.textContent = "신규 사업부";
      const tdOwner = document.createElement("td");
      tdOwner.textContent = "담당 연구원";
      const tdAmount = document.createElement("td");
      tdAmount.dataset.docNum = "150";
      tdAmount.textContent = "150";
      tr.appendChild(tdDept);
      tr.appendChild(tdOwner);
      tr.appendChild(tdAmount);
      const sumRow = document.getElementById("doc-table-sum-row");
      if (sumRow) {
        sumRow.before(tr);
      } else {
        tbody.appendChild(tr);
      }
      computeDocTableSummary();
      tools.computeSmartStats();
    }

    function docEffectMailMerge(docEditor, _summary, options) {
      const values = options?.mailMergeValues;
      if (values && typeof values === "object") tools.mergeTokensInDom(docEditor, values);
    }

    function docEffectHwpHeader(docEditor, summary) {
      const hdr = docEditor.querySelector(".eo-hwp-header") || document.createElement("header");
      hdr.className = "eo-hwp-header";
      hdr.dataset.hwpHeader = "true";
      const titleP = document.createElement("p");
      titleP.textContent = "행정기관 공문서 표제부 및 결재선 (" + summary + ")";
      const lineP = document.createElement("p");
      lineP.textContent = "[결재: 담당 / 팀장 / 과장 / 실장]";
      hdr.replaceChildren(titleP, lineP);
      if (hdr.parentElement) return;
      const firstChild = docEditor.childNodes?.[0];
      if (firstChild && typeof firstChild.before === "function") firstChild.before(hdr);
      else docEditor.appendChild(hdr);
    }

    function docEffectHwpField(docEditor, summary) {
      const rowP = document.createElement("p");
      rowP.className = "eo-hwp-field-row";
      const span = document.createElement("span");
      span.className = "eo-hwp-field";
      span.dataset.hwpField = "true";
      span.textContent = "[누름틀 입력: {{성명}} / {{기관명}}]";
      rowP.appendChild(span);
      rowP.appendChild(document.createTextNode(" (" + summary + ")"));
      insertBeforePageLayer(docEditor, rowP);
    }

    const DOC_MODULE_EFFECTS = {
      "doc-mod-mailmerge": docEffectMailMerge,
      "hwp-mod-header": docEffectHwpHeader,
      "hwp-mod-field": docEffectHwpField,
    };

    function applyDocModuleSpecificDomEffect(cmdId, docEditor, execRes, options) {
      if (!docEditor) return false;
      if (!Object.hasOwn(DOC_MODULE_EFFECTS, cmdId)) return false;
      DOC_MODULE_EFFECTS[cmdId](docEditor, execRes?.summary || cmdId, options);
      return true;
    }

    return {
      setActiveDocBlock,
      syncDocStyleBarFromTarget,
      saveDocTabStateForModule,
      saveActiveDocTabState,
      markActiveDocTabStale,
      ensureDefaultDocTabStore,
      restoreDocTabState,
      findEditableDocBlock,
      getFocusedDocBlock,
      computeDocTableSummary,
      appendDocTableRow,
      applyDocModuleSpecificDomEffect,
      syncActiveSlideDomStylesToDeck,
      applySlideDomStyles,
      renderSlideDeck,
      switchToSlideIndex,
      capturePdfStudioState,
      restorePdfStudioState,
      applyPdfStudioFormState,
      togglePdfFormPanel,
      openPdfHighlightDialog,
      applyPdfHighlight,
      syncSplitComparePane,
      captureWorkspaceViewState,
      restoreWorkspaceViewState,
      renderModuleOutline,
      ...tools,
    };
  }

  host.__EASYOFFICE_CREATE_WORKSPACE_PANELS__ = createWorkspacePanels;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);

