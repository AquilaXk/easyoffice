(function (host) {
  "use strict";

  const NEW_DOCUMENT_LABELS = Object.freeze({
    DOC: "문서 (DOCX)", HWP: "한글 문서 (HWP)", SHEET: "스프레드시트 (XLSX)",
    SLIDE: "프레젠테이션 (PPTX)", BASE: "데이터베이스 (BASE)", BOARD: "보드 (BOARD)", PDF: "PDF 스튜디오", CONV: "포맷 변환기",
  });

  const EXCLUDED_PALETTE_SUFFIX = Object.freeze({
    DOC: new Set(["data-validation"]),
    HWP: new Set(["layout-orientation", "layout-margins", "data-validation"]),
    SHEET: new Set(["layout-paper", "layout-orientation", "layout-columns", "layout-margins", "mod-chart", "review-stats"]),
    SLIDE: new Set(["layout-columns", "layout-margins", "data-autosum", "data-fn-browser", "data-sort", "data-validation", "review-track"]),
    PDF: new Set(["home-bold", "home-italic", "home-underline", "home-style", "insert-table", "insert-chart", "insert-shape", "insert-link", "layout-paper", "layout-orientation", "layout-columns", "layout-margins", "data-autosum", "data-fn-browser", "data-sort", "data-validation", "review-track"]),
  });

  const WORKSPACE_BUTTON_PALETTE = Object.freeze({
    BASE: [["btn-base-add-record", "새 레코드"], ["btn-base-add-field", "필드 추가"], ["btn-base-filter", "필터"], ["btn-base-sort", "정렬"], ["btn-base-add-table", "새 테이블"], ["btn-base-import", "가져오기…"], ["btn-base-export-xlsx", "XLSX로 내보내기"], ["btn-base-export-csv", "CSV로 내보내기"], ["btn-base-export-tsv", "TSV로 내보내기"]],
    BOARD: [["btn-board-select", "선택 도구"], ["btn-board-add-shape", "도형 추가"], ["btn-board-add-text", "텍스트 추가"], ["btn-board-add-image", "그림 추가"], ["btn-board-add-chart", "차트 추가"], ["btn-board-connect-ortho", "직각 연결선"], ["btn-board-connect-curved", "곡선 연결선"], ["btn-board-front", "맨 앞으로 가져오기"], ["btn-board-back", "맨 뒤로 보내기"], ["btn-board-delete", "개체 지우기"], ["btn-board-analyze", "요소 분석"], ["btn-board-export-pdf", "PDF로 내보내기"], ["btn-board-fit-all", "전체 맞춤"]],
  });

  function createAppPalette(deps) {
    const {
      document, ribbonCatalog, getActiveModule, getActiveShortcutModifier,
      saveWorkspaceDocument, ribbonHistory, fileOpen, windowBridge,
      setStatusFeedback, runNativeMenu, isDocImeComposing, handleWorkspaceShortcutKeydown,
    } = deps;
    const { RIBBON_CATEGORY_TOOLS, MODULE_SHORT_BADGES, formatPlatformShortcut } = ribbonCatalog;

    let paletteSelectedIdx = 0;
    let paletteFilteredItems = [];

    function executePaletteItem(item) {
      if (!item) return;
      const modal = document.getElementById("cmd-palette-modal");
      if (modal && typeof modal.close === "function") modal.close();
      if (item.run) { item.run(); return; }
      const done = item.id === "studio-save" ? saveWorkspaceDocument()
        : item.id === "studio-save-as" ? saveWorkspaceDocument({ saveAs: true })
        : item.id === "studio-undo" ? ribbonHistory.performWorkspaceUndo()
        : item.id === "studio-redo" ? ribbonHistory.performWorkspaceRedo()
        : item.id === "file-open" ? (fileOpen.openFilePicker(), Promise.resolve())
        : item.id.startsWith("window-new-") ? windowBridge.newDocument(item.id.slice("window-new-".length)).catch((err) => setStatusFeedback(err?.message || String(err)))
        : ribbonHistory.executeTrackedRibbonCommand(item.id, { targetModule: item.module });
      if (item.id.endsWith("-review-verify")) void Promise.resolve(done).then(() => host.__EASYOFFICE_LAYOUT_LINT__?.appendLintFeedbackAfterVerify?.()).catch(() => {});
      else void Promise.resolve(done).catch(() => {});
    }

    function collectCommandPaletteItems() {
      const activeModule = getActiveModule();
      const mod = getActiveShortcutModifier();
      const fmt = (sc) => (typeof formatPlatformShortcut === "function" ? formatPlatformShortcut(sc, mod) : sc);
      const isHwp = activeModule === "HWP", isPages = activeModule === "DOC" && document.getElementById("doc-editor")?.dataset?.eoDocFlavor === "pages";
      const undoLabel = isHwp ? "되돌리기" : "실행 취소";
      const items = [
        { id: "studio-save", module: activeModule, title: "저장", shortcut: fmt("⌘S"), searchKey: "파일 저장 save " + fmt("⌘S") },
        { id: "studio-save-as", module: activeModule, title: "다른 이름으로 저장…", shortcut: fmt("⇧⌘S"), searchKey: "파일 다른 이름으로 저장 save as " + fmt("⇧⌘S") },
        { id: "studio-undo", module: activeModule, title: undoLabel, shortcut: fmt("⌘Z"), searchKey: "편집 " + undoLabel + " 실행 취소 되돌리기 undo " + fmt("⌘Z") },
        { id: "studio-redo", module: activeModule, title: "다시 실행", shortcut: fmt("⇧⌘Z"), searchKey: "편집 다시 실행 redo " + fmt("⇧⌘Z") },
      ];
      for (const [kind, label] of Object.entries(NEW_DOCUMENT_LABELS)) items.push({ id: "window-new-" + kind, module: activeModule, title: "새 문서 · " + label, shortcut: "", searchKey: "새 문서 창 열기 new " + label.toLowerCase() });
      items.push({ id: "file-open", module: activeModule, title: "열기…", shortcut: fmt("⌘O"), searchKey: "파일 열기 open " + fmt("⌘O") });
      const cats = RIBBON_CATEGORY_TOOLS[activeModule];
      if (cats) {
        const excluded = EXCLUDED_PALETTE_SUFFIX[activeModule], koBadge = MODULE_SHORT_BADGES[activeModule] || activeModule;
        for (const cat of Object.keys(cats)) {
          for (const c of cats[cat]) {
            const suffix = c.id.replace(/^[a-z]+-/, "");
            if (c.id.endsWith("-view-ribbon") || excluded?.has(suffix)) continue;
            if (isPages && ["layout-columns", "mod-symbol", "para-numbering", "para-bullet", "doc-mod-mailmerge"].includes(suffix)) continue;
            const pages = isPages ? host.__EASYOFFICE_PAGES_COMMANDS__ : null, label = pages?.PALETTE_TITLES[suffix] ?? c.title;
            const dispShortcut = fmt(pages?.PALETTE_KEYS[suffix] ?? ribbonCatalog.resolveRibbonShortcutLabel(c.id, c.shortcut));
            const extraKeys = c.id.endsWith("-insert-link") ? " 책갈피 링크 hyperlink" : "";
            items.push({ id: c.id, module: activeModule, title: label, shortcut: dispShortcut, searchKey: (koBadge + " " + label + extraKeys + " " + dispShortcut + " " + c.id + " " + activeModule).toLowerCase() });
          }
        }
      }
      if (activeModule === "DOC" && !isPages) items.push({ id: "doc-mod-toc-update", module: "DOC", title: "목차 업데이트", shortcut: "", searchKey: "입력 문서 목차 업데이트 toc" }, { id: "doc-mod-page-break", module: "DOC", title: "페이지 나누기", shortcut: fmt("⌘Enter"), searchKey: "레이아웃 문서 페이지 나누기 page break " + fmt("⌘Enter") });
      if (isPages) items.push({ id: "doc-mod-toc-update", module: "DOC", title: "목차 업데이트", shortcut: "", searchKey: "삽입 문서 목차 업데이트 toc" }, ...host.__EASYOFFICE_PAGES_COMMANDS__.paletteItems(fmt, runNativeMenu));
      if (activeModule === "DOC" || isHwp || activeModule === "SHEET") items.push({ id: "studio-cmd:find", module: activeModule, title: "찾기", shortcut: fmt("⌘F"), searchKey: "편집 찾기 find " + fmt("⌘F"), run: () => runNativeMenu("edit:find") }, { id: "studio-cmd:replace", module: activeModule, title: isHwp ? "찾아 바꾸기" : isPages ? "찾기 및 대치" : "찾기 및 바꾸기", shortcut: fmt(isHwp ? "⌘F2" : "⌃H"), searchKey: "편집 " + (isPages ? "찾기 및 대치" : "찾기 및 바꾸기 찾아 바꾸기") + " replace " + fmt(isHwp ? "⌘F2" : "⌃H"), run: () => runNativeMenu("edit:replace") });
      if (activeModule === "DOC" || isHwp) {
        const hfItems = isHwp || isPages ? [["mod-header", "머리말", "header", isHwp ? "page:header" : "page:doc-header"], ["mod-footer", "꼬리말", "footer", isHwp ? "page:footer" : "page:doc-footer"]] : [["mod-header", "머리글", "header", "page:doc-header"], ["mod-footer", "바닥글", "footer", "page:doc-footer"]];
        for (const [cmd, title, english, menuId] of [...hfItems, ["para-checklist", "체크리스트", "checklist", "format:para-checklist"], ...(activeModule === "DOC" ? [["insert-image", isPages ? "이미지" : "그림", "image picture", "insert:image"], ["mod-endnote", "미주", "endnote", "insert:endnote"], ["review-accept-all", "모든 변경 내용 수락", "accept all changes", "tool:review-accept-all"], ["review-reject-all", "모든 변경 내용 거부", "reject all changes", "tool:review-reject-all"], ["table-border-bg", "테두리 및 음영", "cell border background", "table:border-bg"], ["table-cell-props", "표 속성", "table cell properties", "table:cell-props"], ["table-col-equal", isPages ? "같은 너비로 열 조절" : "열 너비를 같게", "equal column width", "table:col-equal"]] : [])]) {
          items.push({ id: "studio-cmd:" + cmd, module: activeModule, title, shortcut: "", searchKey: "쪽 " + title + " " + english, run: () => runNativeMenu(menuId) });
        }
      }
      if (activeModule === "SHEET") items.push(...host.__EASYOFFICE_NATIVE_MENU_TABLE__.sheetMenuPaletteItems(document));
      if (activeModule === "BASE" || activeModule === "BOARD") {
        const ws = [["zoom-in", "확대", "⌘=", "view:zoom-in"], ["zoom-out", "축소", "⌘-", "view:zoom-out"], ["view-zoom", "100%", "⌘0", "view:zoom-100"], ["view-theme", "밝게/어둡게 전환", "⌃⌥D", "view:theme-toggle"], ["copilot-toggle", "코파일럿", "⇧⌘K", "tool:copilot"], ["print", "인쇄…", "⌘P", "file:print"], ["find", "찾기", "⌘F", "edit:find"], ...(activeModule === "BASE" ? [["replace", "찾기 및 바꾸기", "⌘F2", "edit:replace"]] : [])];
        for (const [id, title, sc, menuId] of ws) items.push({ id: "ws-" + id, module: activeModule, title, shortcut: fmt(sc), searchKey: title + " " + id + " " + fmt(sc), run: () => runNativeMenu(menuId) });
        for (const [btnId, title] of WORKSPACE_BUTTON_PALETTE[activeModule]) items.push({ id: "btn:" + btnId, module: activeModule, title, shortcut: "", searchKey: activeModule.toLowerCase() + " " + title, run: () => document.getElementById(btnId)?.click?.() });
      }
      if (host.__EASYOFFICE_EXTRA_PALETTE_ITEMS__) items.push(...host.__EASYOFFICE_EXTRA_PALETTE_ITEMS__(activeModule, fmt, runNativeMenu));
      items.push({ id: "view:toolbar-labels", module: activeModule, title: "도구 상자 라벨 표시", shortcut: "", searchKey: "보기 도구 상자 라벨 표시 toolbar labels", run: () => runNativeMenu("view:toolbar-labels") });
      return items;
    }

    function renderCommandPaletteList(filterText) {
      const listEl = document.getElementById("cmd-palette-list");
      if (!listEl) return;
      const q = String(filterText || "").trim().toLowerCase();
      const all = collectCommandPaletteItems();
      paletteFilteredItems = !q ? all.slice(0, 80) : all
        .map((item, idx) => ({ item, idx, score: item.title.toLowerCase() === q ? 0 : item.title.toLowerCase().startsWith(q) ? 1 : item.title.toLowerCase().includes(q) ? 2 : item.searchKey.toLowerCase().includes(q) ? 3 : 9 }))
        .filter((x) => x.score < 9).sort((a, b) => a.score - b.score || a.idx - b.idx).slice(0, 80).map((x) => x.item);
      if (paletteSelectedIdx >= paletteFilteredItems.length) paletteSelectedIdx = 0;
      listEl.textContent = "";
      const searchInput = document.getElementById("cmd-search-input");
      searchInput?.removeAttribute("aria-activedescendant");
      if (paletteFilteredItems.length === 0) {
        const emptyLi = document.createElement("li");
        emptyLi.className = "cp-empty";
        emptyLi.setAttribute("role", "option");
        emptyLi.setAttribute("aria-disabled", "true");
        emptyLi.textContent = "검색 결과 없음";
        listEl.appendChild(emptyLi);
        return;
      }
      paletteFilteredItems.forEach((item, idx) => {
        const li = document.createElement("li");
        const selected = idx === paletteSelectedIdx;
        li.className = selected ? "cp-item cp-item--selected" : "cp-item";
        li.id = "cp-option-" + idx;
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", selected ? "true" : "false");
        if (selected) searchInput?.setAttribute("aria-activedescendant", li.id);
        const labelSpan = document.createElement("span");
        labelSpan.className = "cp-item-label";
        labelSpan.textContent = item.title;
        li.appendChild(labelSpan);
        if (item.shortcut) {
          const scSpan = document.createElement("span");
          scSpan.className = "cp-item-shortcut";
          scSpan.textContent = item.shortcut;
          li.appendChild(scSpan);
        }
        li.addEventListener("click", () => executePaletteItem(item));
        listEl.appendChild(li);
        if (idx === paletteSelectedIdx) li.scrollIntoView?.({ block: "nearest" });
      });
    }

    function togglePaletteModal(modal, cmdSearchInput) {
      if (!modal) return;
      if (modal.open && typeof modal.close === "function") return void modal.close();
      if (typeof modal.showModal === "function") {
        paletteSelectedIdx = 0;
        renderCommandPaletteList(cmdSearchInput ? cmdSearchInput.value : "");
        modal.showModal();
        if (cmdSearchInput) cmdSearchInput.focus();
      }
    }

    function handleOpenPaletteKeydown(e, modal, cmdSearchInput) {
      if (e.key === "Escape") return void modal.close?.();
      if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key === "/") {
        e.preventDefault();
        return void modal.close?.();
      }
      const focusKey = host.__EASYOFFICE_WORKSPACE_SESSION_UTILS__?.latinKeyOf?.(e) ?? (e.code === "KeyF" && (e.key === "Process" || e.key === "Unidentified" || (e.key?.length === 1 && e.key.charCodeAt(0) > 0x7f)) ? "F" : e.key?.toUpperCase?.());
      if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && !e.isComposing && focusKey === "F") {
        e.preventDefault();
        return void cmdSearchInput?.focus();
      }
      const step = { ArrowDown: 1, ArrowUp: -1 }[e.key] || 0;
      if (step !== 0 && paletteFilteredItems.length > 0) {
        e.preventDefault();
        const prevIdx = paletteSelectedIdx;
        paletteSelectedIdx = Math.max(0, Math.min(paletteFilteredItems.length - 1, prevIdx + step));
        const listEl = document.getElementById("cmd-palette-list");
        if (listEl && listEl.children.length === paletteFilteredItems.length) {
          const prevLi = listEl.children[prevIdx];
          const nextLi = listEl.children[paletteSelectedIdx];
          if (prevLi && prevIdx !== paletteSelectedIdx) {
            prevLi.className = "cp-item";
            prevLi.setAttribute("aria-selected", "false");
          }
          if (nextLi) {
            nextLi.className = "cp-item cp-item--selected";
            nextLi.setAttribute("aria-selected", "true");
            cmdSearchInput?.setAttribute("aria-activedescendant", nextLi.id);
            nextLi.scrollIntoView?.({ block: "nearest" });
          }
          return;
        }
        renderCommandPaletteList(cmdSearchInput ? cmdSearchInput.value : "");
        return;
      }
      if (e.key === "Enter" && paletteFilteredItems[paletteSelectedIdx]) {
        e.preventDefault();
        executePaletteItem(paletteFilteredItems[paletteSelectedIdx]);
      }
    }

    function setupCommandPaletteHandlers() {
      const modal = document.getElementById("cmd-palette-modal");
      const openPaletteBtn = document.getElementById("btn-command-palette");
      const cmdSearchInput = document.getElementById("cmd-search-input");
      if (openPaletteBtn && modal) {
        openPaletteBtn.addEventListener("click", () => togglePaletteModal(modal, cmdSearchInput));
      }
      if (cmdSearchInput) {
        cmdSearchInput.addEventListener("input", () => {
          paletteSelectedIdx = 0;
          renderCommandPaletteList(cmdSearchInput.value);
        });
      }
      modal?.addEventListener?.("click", (ev) => {
        if (ev.target === modal && typeof modal.close === "function") modal.close();
      });
      host.addEventListener("keydown", (e) => {
        if (e.defaultPrevented || e.isComposing || isDocImeComposing()) return;
        if (modal?.open) {
          handleOpenPaletteKeydown(e, modal, cmdSearchInput);
          return;
        }
        if (document.querySelector("dialog.tool-dialog[open]:not(.find-dialog)")) return;
        handleWorkspaceShortcutKeydown(e, modal, cmdSearchInput);
      });
    }

    return { togglePaletteModal, setupCommandPaletteHandlers };
  }

  host.__EASYOFFICE_CREATE_APP_PALETTE__ = createAppPalette;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
