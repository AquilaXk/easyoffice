// Selection-aware clipboard, keyboard shortcut dispatch, and platform chrome helpers.
// Split from workspace-session.js.

(function (host) {
  "use strict";

  const DOC_MODULES = ["DOC", "HWP"];
  const START_SHORTCUT_ACTIONS = new Set(["file-open", "file-new", "window-close", "app-quit", "recent-dialog", "palette", "view-theme"]);
  const DOC_READING_SHORTCUT_ACTIONS = new Set(["file-open", "file-new", "window-close", "app-quit", "recent-dialog", "print", "zoom-in", "zoom-out", "view-zoom", "view-theme"]);
  // Parts of the window that are not the editing area: the web view's own right-click menu has
  // nothing to offer there (the editing area and text fields keep it). Reference implementation (MIT, Copyright (c) 2025-2026 Edward Kim; see THIRD_PARTY_NOTICES.md),
  // `apps/studio-host/src/core/desktop-chrome.ts`: the same chrome selector and context-menu guard.
  const NON_EDITOR_CHROME_SELECTOR = "#home-screen, #menu-bar, #icon-toolbar, #doc-style-bar, #status-bar";

  function createWorkspaceSessionEdit(ctx) {
    const {
      document, shortcutBindings, getActiveModule, isDesktopShell, getWorkspacePanels,
      getDocPaste, getSheetController, getLastEditableRange, setFeedback, noteActivity,
      editableRootFor, captureSelectionRange, studioCommandApplies, shortcutComboFromEvent, isMacClient,
    } = ctx;

    let internalClipboard = "";
    let chromeGuardsInstalled = false;

    function rangeBelongsToModule(range, mod, allowReadOnly = false) {
      const node = range?.commonAncestorContainer;
      const root = editableRootFor(node) || (allowReadOnly && mod === "DOC" ? (node?.nodeType === 1 ? node : node?.parentElement) : null);
      if (!root) return false;
      const scopeId = DOC_MODULES.includes(mod) ? "doc-editor" : { SHEET: "pane-sheet", SLIDE: "pane-slide" }[mod];
      return Boolean(scopeId && ((s) => s && (s === root || s.contains(root)))(document.getElementById(scopeId)));
    }

    function resolveActiveRange(mod, allowReadOnly = false) {
      const live = captureSelectionRange();
      if (live && rangeBelongsToModule(live, mod, allowReadOnly)) return live;
      const last = getLastEditableRange();
      return last && rangeBelongsToModule(last, mod) ? last : null;
    }

    async function writeSystemClipboard(text) {
      internalClipboard = text;
      const clip = host.navigator?.clipboard;
      if (clip && typeof clip.writeText === "function") {
        try {
          await clip.writeText(text);
          return true;
        } catch {
          // Permission denied: fall through to the legacy copy command.
        }
      }
      try {
        return Boolean(document.execCommand?.("copy"));
      } catch {
        return false;
      }
    }

    async function readSystemClipboard() {
      const clip = host.navigator?.clipboard;
      if (clip && typeof clip.readText === "function") {
        try {
          return String(await clip.readText());
        } catch {
          // Permission denied: use the in-app clipboard buffer.
        }
      }
      return internalClipboard;
    }

    // Replaces the selection (or inserts at the caret) with a text node and puts the caret after it, so
    // inline runs around it keep their markup. False when the document has no selection to use.
    function insertTextAtSelection(text) {
      const range = resolveActiveRange(getActiveModule());
      if (!range) return false;
      const node = document.createTextNode(text);
      range.deleteContents();
      range.insertNode(node);
      range.setStartAfter(node);
      range.collapse(true);
      const sel = typeof host.getSelection === "function" ? host.getSelection() : null;
      sel?.removeAllRanges();
      sel?.addRange(range);
      return true;
    }

    async function runSheetClipboard(cmd) {
      const where = await getSheetController().runSheetClipboardCommand(cmd);
      const verb = { "clip-cut": "잘라내기", "clip-copy": "복사", "clip-paste": "붙여넣기" }[cmd];
      if (where) setFeedback("선택 범위 " + verb + " 완료" + (where === "internal" ? " (앱 내부 클립보드)" : ""));
      else if (cmd === "clip-paste" && where === false) setFeedback("붙일 클립보드 내용이 없습니다");
    }

    async function runDocClipboardPaste(range) {
      const pasted = await getDocPaste?.()?.pasteFromClipboard(range, readSystemClipboard);
      if (pasted) {
        getWorkspacePanels().computeSmartStats();
        noteActivity();
      }
    }

    async function runClipboardCommand(cmd, withDocStyleUndo) {
      const mod = getActiveModule();
      if (!studioCommandApplies(cmd, mod)) {
        setFeedback("지원하지 않는 명령");
        return;
      }
      if (mod === "SHEET" && typeof getSheetController === "function") return runSheetClipboard(cmd);
      if (mod === "SLIDE") return host.__EASYOFFICE_SLIDE_CLIPBOARD__?.runMenuClipboard?.(cmd, writeSystemClipboard);
      if (mod === "BOARD") return host.__EASYOFFICE_BOARD_STYLE_BAR__?.runClipboardCommand?.(cmd, writeSystemClipboard);
      if (mod === "BASE") return host.__EASYOFFICE_BASE_BOARD_HOST__?.getBaseStudio()?.runClipboardCommand?.(cmd, readSystemClipboard, writeSystemClipboard);
      const range = resolveActiveRange(mod, cmd === "clip-copy" && Boolean(document.getElementById("app")?.dataset?.docReading));
      const panels = getWorkspacePanels();
      if (cmd === "clip-paste") return runDocClipboardPaste(range);
      if (mod === "DOC" && cmd === "clip-cut" && host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(document)) return;
      const isPages = mod === "DOC" && document.getElementById("doc-editor")?.dataset?.eoDocFlavor === "pages";
      const cutVerb = mod === "HWP" ? "오려 두기" : isPages ? "오려두기" : "잘라내기";
      const cutObject = mod === "HWP" ? "오려 둘" : isPages ? "오려둘" : "잘라낼";
      const text = range && !range.collapsed ? range.toString() : "";
      if (!text) {
        setFeedback((cmd === "clip-cut" ? cutObject : "복사할") + " 텍스트를 먼저 선택하세요");
        return;
      }
      const toSystem = await writeSystemClipboard(text);
      if (cmd === "clip-cut") {
        withDocStyleUndo(() => range.deleteContents());
        panels.computeSmartStats();
        noteActivity();
      }
      const verb = cmd === "clip-cut" ? cutVerb : "복사";
      setFeedback("선택 영역 " + verb + " 완료 (" + Array.from(text).length + "자" + (toSystem ? ")" : " · 앱 내부 클립보드)"));
    }

    function isTextEntryTarget(el) {
      if (!el || el === document.body || el === document.documentElement) return false;
      const tag = String(el.tagName || "").toUpperCase();
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
      if (el.isContentEditable === true) return true;
      return Boolean(el.closest?.('[contenteditable="true"]'));
    }

    // A combination may be bound once per module (Ctrl+G: the spreadsheet's 이동 and the slide's group).
    const bindingsByKeys = new Map();
    for (const b of shortcutBindings || []) bindingsByKeys.set(b.keys, [...(bindingsByKeys.get(b.keys) || []), b]);

    // Browser-reserved combos (new/close window) are only bound inside the desktop shell; `macOnly`
    // combos only on macOS (the other systems keep the key for the editor). Of a combo's bindings the
    // one for the window's module wins, then one for every module. A `flavor: "pages"` binding is the Pages window's (PD-399).
    function bindingFor(combo) {
      const module = getActiveModule(), pages = module === "DOC" && document.getElementById("doc-editor")?.dataset?.eoDocFlavor === "pages", list = (bindingsByKeys.get(combo) || []).filter((b) => (!b.flavor || pages) && !(b.notPages && pages));
      const binding = list.find((b) => b.module === module || b.modules?.includes(module)) || list.find((b) => !b.module && !b.modules) || list[0];
      if (!binding || binding.native || binding.external) return null;
      if (binding.macOnly && !isMacClient()) return null;
      return binding.desktopOnly && !isDesktopShell() ? null : binding;
    }

    // The combos the embedded editor is asked to hand over (the frame URL's key list): the table's
    // `forwardFromEditor` entries that are bound in this window.
    function forwardedKeys() {
      return shortcutBindings.filter((b) => b.forwardFromEditor && bindingFor(b.keys) === b).map((b) => b.keys);
    }

    // The embedded HWP editor forwards a combo string, never key events or typed text; only
    // combinations the shared table marks `forwardFromEditor` are accepted.
    function runForwardedShortcut(combo, actions) {
      if (typeof combo !== "string") return false;
      const binding = bindingFor(combo);
      if (!binding?.forwardFromEditor) return false;
      const run = actions[binding.action];
      if (typeof run !== "function") return false;
      run();
      return true;
    }

    function isStartWindow() {
      return getActiveModule() === "START" || document.getElementById("app")?.dataset.windowKind === "start";
    }

    function handleShortcutKeydown(e, actions) {
      if (e.isComposing) return false;
      const combo = shortcutComboFromEvent(e);
      if (!combo) return false;
      const binding = bindingFor(combo);
      if (!binding) return false;
      if (isStartWindow() && !START_SHORTCUT_ACTIONS.has(binding.action)) return false;
      if (document.getElementById("app")?.dataset?.docReading && !DOC_READING_SHORTCUT_ACTIONS.has(binding.action)) return false;
      if (binding.macControl && isMacClient() && !e.ctrlKey) return false;
      if (binding.notMac && isMacClient()) return false;
      if (binding.module && getActiveModule() !== binding.module) return false;
      if (binding.modules && !binding.modules.includes(getActiveModule())) return false;
      if (binding.notInField && /^(INPUT|TEXTAREA|SELECT)$/.test(String(document.activeElement?.tagName || "").toUpperCase())) return false;
      if (binding.bareKey && isTextEntryTarget(document.activeElement)) return false;
      if (binding.scope && !document.activeElement?.closest?.(binding.scope)) return false;
      const run = binding.ribbon ? () => actions.ribbon(binding.action) : actions[binding.action];
      if (typeof run !== "function") return false;
      e.preventDefault();
      host.__EASYOFFICE_CLOSE_MENUS__?.(document);
      run();
      return true;
    }

    // Writes the menu shortcut labels and toolbar tooltips in the platform's notation (the markup holds the "Ctrl+X" form).
    function normalizeMenuShortcuts(modifier) {
      const { formatPlatformShortcut } = host.__EASYOFFICE_RIBBON_CATALOG__;
      for (const label of document.querySelectorAll(".md-shortcut")) {
        // `data-shortcut-mac` is the macOS key of an item whose key differs there (the slide group).
        const raw = modifier === "⌘" && label.dataset.shortcutMac ? label.dataset.shortcutMac : label.textContent.trim();
        label.textContent = formatPlatformShortcut(raw, modifier);
      }
      for (const el of document.querySelectorAll("[title]")) {
        const title = el.getAttribute("title") || "";
        const next = title.replace(/(?:(?:Ctrl|Cmd|Option|Alt|Shift)\+)+[^+\s)]+/g, (m) => formatPlatformShortcut(m, modifier));
        if (next !== title) el.setAttribute("title", next);
      }
    }

    // One-time window chrome: no web view context menu outside the editing area. The page's own menu
    // row is always drawn, beside the native bar on macOS (the reference app does the same, PD-121).
    function installChromeGuards() {
      if (chromeGuardsInstalled) return;
      chromeGuardsInstalled = true;
      // One listener on the body: the start screen is mounted after this runs.
      document.body.addEventListener("contextmenu", (ev) => {
        if (ev.target?.closest?.(NON_EDITOR_CHROME_SELECTOR) && !isTextEntryTarget(ev.target)) ev.preventDefault();
      });
    }

    // Palette hint and quick-access tooltips; returns the active modifier glyph.
    function applyPlatformChrome(info) {
      const modifier = info?.shortcutModifier || "⌘";
      const hint = document.getElementById("shortcut-hint");
      if (hint) hint.textContent = modifier === "⌘" ? "⌘/" : modifier + "+/";
      normalizeMenuShortcuts(modifier);
      installChromeGuards();
      return modifier;
    }

    return {
      writeSystemClipboard, insertTextAtSelection, runClipboardCommand,
      handleShortcutKeydown, runForwardedShortcut, forwardedKeys, applyPlatformChrome,
    };
  }

  host.__EASYOFFICE_CREATE_WORKSPACE_SESSION_EDIT__ = createWorkspaceSessionEdit;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
