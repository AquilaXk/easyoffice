(function (host) {
  "use strict";

  // 보기 > 보기 > 읽기 모드 of the word processor window (PD-465), after the reference app's help page on reading documents: the editing
  // tools are hidden, the text runs in columns that fit the window width and is turned a window at a time (the arrow keys, PageUp and
  // PageDown, Space, or the arrows at the two sides), the document cannot be changed, and Esc or 보기 > 문서 편집 goes back. The view's
  // own 보기 menu has 문서 편집, 열 너비 (좁게, 넓게), 페이지 색 (없음, 세피아, 반전) and 레이아웃 (열 레이아웃, 용지 레이아웃). The
  // paper layout shows the pages as the print layout does, and width and color are grayed out there.
  // Not here: 탐색 창 and 메모 표시 of that menu (the window has neither pane yet), the reading toolbar's 도구 menu.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the document is the editor itself, restyled by `shell.css` (`#app[data-doc-reading]`), so
  // its fonts, tables, fields and page layout are exactly the editing ones; the menu is the menu bar's panel markup; the command is
  // registered like 여러 페이지 (`doc-view-pages.js`); (3) only the page arithmetic of the columns is new.
  const LAYOUTS = Object.freeze(["columns", "paper"]);
  const WIDTHS = Object.freeze(["narrow", "wide"]);
  const COLORS = Object.freeze(["none", "sepia", "inverse"]);
  // Space between the columns, in px; `shell.css` reads it as `--reading-gap`.
  const GAP_PX = 48;
  const MAX_PAGES = 100000;
  const TURN_KEYS = Object.freeze({ ArrowRight: 1, PageDown: 1, " ": 1, ArrowLeft: -1, PageUp: -1, Home: -MAX_PAGES, End: MAX_PAGES });
  // The keys with Ctrl, Cmd or Alt the view leaves alone: copy, select all and the zoom keys.
  const FREE_MODIFIED_KEYS = new Set(["c", "a", "=", "+", "-", "0"]);

  // The number of windows the columns fill: the scrolled width plus one gap, in turns of a window plus one gap.
  function pageCount({ scrollWidth, clientWidth, gap }) {
    const turn = clientWidth + gap;
    if (!Number.isFinite(scrollWidth) || !Number.isFinite(turn) || turn <= 0) return 1;
    return Math.min(MAX_PAGES, Math.max(1, Math.ceil((scrollWidth + gap) / turn - 1e-9)));
  }

  // The window the scroll position is nearest to, from 0.
  function pageIndex({ scrollLeft, clientWidth, gap }) {
    const turn = clientWidth + gap;
    return Number.isFinite(scrollLeft) && Number.isFinite(turn) && turn > 0 ? Math.max(0, Math.round(scrollLeft / turn)) : 0;
  }

  // The window after a turn of `delta` windows from `index`, kept within `0..pages - 1`.
  function turnTo({ index, delta, pages }) {
    const last = Math.max(0, pages - 1);
    const from = Number.isFinite(index) ? Math.min(Math.max(0, index), last) : 0;
    return Math.min(Math.max(0, from + (Number.isFinite(delta) ? delta : 0)), last);
  }

  function createDocReadingMode(env) {
    const { document } = env;
    const $ = (id) => document.getElementById(id);
    const state = { open: false, layout: "columns", width: "wide", color: "none", editable: null };

    const feedback = (text) => {
      const el = $("status-command-feedback");
      if (el) el.textContent = text;
    };
    const app = () => $("app");
    const editor = () => $("doc-editor");

    const metrics = (ed) => ({ scrollWidth: ed.scrollWidth, clientWidth: ed.clientWidth, scrollLeft: ed.scrollLeft, gap: GAP_PX });

    // The datasets of the app shell are what `shell.css` styles by; the paper layout shows the paper as it is, so the color is none there.
    function apply() {
      const shell = app();
      shell.dataset.docReading = state.layout;
      shell.dataset.docReadingWidth = state.width;
      shell.dataset.docReadingColor = state.layout === "columns" ? state.color : "none";
      const grayed = String(state.layout === "paper");
      for (const item of document.querySelectorAll("[data-doc-reading-act]")) {
        const [group, value] = item.dataset.docReadingAct.split(":");
        if (value === undefined) continue;
        item.setAttribute("aria-checked", String(state[group] === value));
        if (group !== "layout") item.setAttribute("aria-disabled", grayed);
      }
      paintPages();
    }

    function paintPages() {
      const ed = editor();
      const columns = state.layout === "columns";
      const m = metrics(ed);
      const pages = columns ? pageCount(m) : 1;
      const index = columns ? Math.min(pageIndex(m), pages - 1) : 0;
      $("doc-reading-counter").textContent = `${index + 1} / ${pages}`;
      $("btn-doc-reading-prev").disabled = index === 0;
      $("btn-doc-reading-next").disabled = index >= pages - 1;
    }

    function turn(delta) {
      const ed = editor();
      if (!state.open || state.layout !== "columns") return;
      const m = metrics(ed);
      const index = pageIndex(m);
      const to = turnTo({ index, delta, pages: pageCount(m) });
      if (to === index) return;
      const left = to * (m.clientWidth + GAP_PX);
      if (typeof ed.scrollTo === "function") ed.scrollTo({ left, behavior: "auto" });
      else ed.scrollLeft = left;
      paintPages();
    }

    function setMenu(on) {
      $("doc-reading-view-menu")?.classList.toggle("open", on);
      $("btn-doc-reading-menu")?.setAttribute("aria-expanded", String(on));
    }

    function open() {
      const ed = editor();
      if (state.open || !app() || !ed) return;
      if (app().dataset.module && app().dataset.module !== "DOC") return;
      if ($("find-dialog")?.open) $("find-dialog").close?.();
      host.__EASYOFFICE_PRINT_PREVIEW__?.close?.();
      host.__EASYOFFICE_DOC_PAGE_FRAME__?.endEdit?.();
      state.open = true;
      state.editable = ed.getAttribute("contenteditable");
      ed.setAttribute("contenteditable", "false");
      ed.setAttribute("aria-readonly", "true");
      app().style.setProperty("--reading-gap", GAP_PX + "px");
      $("doc-reading-bar").hidden = false;
      host.getSelection?.()?.removeAllRanges?.();
      ed.scrollLeft = 0;
      apply();
      host.__EASYOFFICE_PUSH_MENU_STATE__?.();
      feedback("읽기 모드");
    }

    function close(silent = false) {
      const ed = editor();
      if (!state.open) return;
      state.open = false;
      setMenu(false);
      if (state.editable === null) ed.removeAttribute("contenteditable");
      else ed.setAttribute("contenteditable", state.editable);
      ed.removeAttribute("aria-readonly");
      ed.scrollLeft = 0;
      $("doc-reading-bar").hidden = true;
      for (const name of ["docReading", "docReadingWidth", "docReadingColor"]) delete app().dataset[name];
      host.__EASYOFFICE_PUSH_MENU_STATE__?.();
      if (!silent) feedback("읽기 모드를 닫았습니다");
    }

    // A name of the menu: `group:value` from the lists, or `edit`. A name outside the lists changes nothing.
    function run(name) {
      const lists = { layout: LAYOUTS, width: WIDTHS, color: COLORS };
      if (name === "edit") return close();
      const [group, value] = String(name).split(":");
      if (!Object.hasOwn(lists, group) || !lists[group].includes(value)) return;
      // Width and color are grayed out under the paper layout.
      if (group !== "layout" && state.layout === "paper") return;
      state[group] = value;
      apply();
    }

    const consume = (e) => {
      e.preventDefault?.();
      e.stopImmediatePropagation?.();
    };

    const isEditableOutsideBar = (rawTarget) => {
      const target = rawTarget?.nodeType === 3 ? rawTarget.parentElement : rawTarget;
      if (!target || target.closest?.("#doc-reading-bar")) return false;
      if (/^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName ?? "")) return true;
      if (target.isContentEditable) return true;
      const ce = target.closest?.("[contenteditable]")?.getAttribute?.("contenteditable");
      return ce === "" || ce === "true" || ce === "plaintext-only";
    };

    const hasOpenDialog = () =>
      Boolean(document.querySelector?.("dialog[open]")) ||
      Array.from(document.querySelectorAll?.("dialog") || []).some((dlg) => dlg.open);

    const isFreeModifiedKey = (e) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return false;
      const k = String(e.key).toLowerCase();
      return e.shiftKey ? k === "+" : FREE_MODIFIED_KEYS.has(k);
    };

    // Runs before the editor's own keys (the window's capture phase): the view only turns pages, copies and leaves.
    function onKeydown(e) {
      if (!state.open) return;
      if (hasOpenDialog() || isEditableOutsideBar(e.target)) return;
      const modified = e.ctrlKey || e.metaKey || e.altKey;
      if (e.key === "Escape") {
        consume(e);
        return $("doc-reading-view-menu")?.classList.contains("open") ? setMenu(false) : close();
      }
      if (modified) {
        if (!isFreeModifiedKey(e)) consume(e);
        return;
      }
      if (e.key === "/" || (e.shiftKey && e.key === "F3")) return consume(e);
      const delta = Object.hasOwn(TURN_KEYS, e.key) ? TURN_KEYS[e.key] : undefined;
      const inBar = e.target?.closest?.("#doc-reading-bar");
      if (delta === undefined || state.layout !== "columns" || (inBar && e.key === " ")) return;
      consume(e);
      turn(delta);
    }

    function bind() {
      host.addEventListener("keydown", onKeydown, true);
      host.addEventListener("resize", () => state.open && state.layout === "columns" && paintPages());
      $("btn-doc-reading-prev")?.addEventListener("click", () => turn(-1));
      $("btn-doc-reading-next")?.addEventListener("click", () => turn(1));
      $("btn-doc-reading-menu")?.addEventListener("click", () => setMenu(!$("doc-reading-view-menu").classList.contains("open")));
      document.querySelectorAll("[data-doc-reading-act]").forEach((item) =>
        item.addEventListener("click", () => {
          setMenu(false);
          run(item.dataset.docReadingAct);
        }));
      document.addEventListener("click", (e) => {
        if (state.open && !e.target?.closest?.("#doc-reading-view-menu")) setMenu(false);
      });
    }

    return { open, close, run, bind, isOpen: () => state.open, sync: () => state.open && state.layout === "columns" && paintPages() };
  }

  const mode = host.document ? createDocReadingMode({ document: host.document }) : null;
  mode?.bind();
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("view-reading", () => (mode.isOpen() ? mode.close() : mode.open()));
  host.__EASYOFFICE_DOC_READING_MODE__ = { close: (silent) => mode?.close(silent), isOpen: () => Boolean(mode?.isOpen()), sync: () => mode?.sync() };
  host.__EASYOFFICE_DOC_READING_RULES__ = { pageCount, pageIndex, turnTo, gapPx: () => GAP_PX, run: (name) => mode?.run(name), close: (silent) => mode?.close(silent) };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
