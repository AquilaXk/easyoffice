(function (host) {
  "use strict";

  // 보기 > 개요 보기 of the slide editor (PD-407): the titles and the body text of every slide as one indented list. A title is a row of
  // the first level and the lines of the body under it are rows of the second; Enter adds a row of the same level, Tab turns a title
  // into a line of the slide before it (the slide goes) and Shift+Tab turns a line into the title of a new slide that takes the lines
  // after it, Backspace on an empty row removes it, the arrow keys step between rows. The list is read back into the deck on every
  // change (`slide.title`, `slide.lower`), so the slide model is the one the rest of the editor uses; a slide that holds objects is
  // never removed by the list.
  // Reuse (구현 원칙 3단계): (1) a list editor library adds a model of its own next to the slide's; (2) the deck state, the undo
  // snapshots and the panels' render are the slide editor's, and the keys and the list shape are those of the word processor
  // window's lists (Enter, Tab and Shift+Tab, `doc-list-*`); (3) the row editing and the mapping of rows to slides are written here.
  const MAX_ROWS = 20000;
  const MAX_ROW_CHARS = 4096;
  const NEW = "new";

  function createSlideOutline(deps) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity } = deps;
    const $ = (id) => document.getElementById(id);
    const say = (msg) => {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    // The slides as they were when the rows were drawn, so a row finds its slide by the number it carries.
    let origin = [];
    let sessionOpen = false;

    const isActive = () => $("slide-outline") !== null && !$("slide-outline").hidden;
    const rowsOf = () => [...($("slide-outline")?.children ?? [])];

    function makeRow(level, text, src, index) {
      const row = document.createElement("div");
      row.className = "slide-outline-row";
      row.dataset.level = String(level);
      row.dataset.src = String(src);
      if (level === 0) row.dataset.no = String(index + 1);
      row.setAttribute("contenteditable", "plaintext-only");
      row.setAttribute("role", "textbox");
      row.setAttribute("aria-label", level === 0 ? "슬라이드 " + (index + 1) + " 제목" : "슬라이드 " + (index + 1) + " 내용");
      row.textContent = text;
      return row;
    }

    function render(focusAt = -1) {
      const list = $("slide-outline");
      if (!list) return;
      origin = [...deck];
      const rows = [];
      deck.forEach((slide, i) => {
        rows.push(makeRow(0, slide.title || "", i, i));
        if (slide.lower) for (const line of String(slide.lower).split("\n")) rows.push(makeRow(1, line, i, i));
      });
      list.replaceChildren(...rows.slice(0, MAX_ROWS));
      if (focusAt >= 0) rows[focusAt]?.focus();
    }

    function newSlide() {
      const base = deck[getActiveSlideIndex()] || deck[0];
      const empty = host.__EASYOFFICE_RIBBON_CATALOG__.createEmptySlideStyleFields();
      return {
        title: "", lower: "", notes: "", transition: "none", ...empty, layout: base?.layout && base.layout !== "titleSlide" ? base.layout : "titleAndContent",
        aspect: base?.aspect, orientation: base?.orientation, ...host.__EASYOFFICE_SLIDE_EXT__.deckWire(deck[0]),
      };
    }

    // The deck as the rows now say it: a first-level row starts a slide (the one it came from, or a new one), the rows under it are its body.
    function readRows() {
      const entries = [];
      for (const row of rowsOf()) {
        const text = String(row.textContent ?? "").replace(/\r?\n/g, " ").slice(0, MAX_ROW_CHARS);
        const first = row.dataset.level === "0";
        if (first || entries.length === 0) entries.push({ src: first ? row.dataset.src : NEW, row: first ? row : null, title: first ? text : "", lines: first ? [] : [text] });
        else entries.at(-1).lines.push(text);
      }
      return entries;
    }

    // Slides that would go with the rows: those no row names any more. A slide with objects must stay.
    function dropped(entries) {
      const kept = new Set(entries.map((e) => e.src));
      return origin.filter((_, i) => !kept.has(String(i)));
    }

    function commit(entries) {
      const slides = entries.map((e) => {
        const slide = e.src === NEW ? newSlide() : origin[Number(e.src)];
        slide.title = e.title;
        slide.lower = e.lines.join("\n");
        return slide;
      });
      deck.splice(0, deck.length, ...slides);
      // A row of a slide made here now names it, so the next change finds the same slide and does not make another.
      entries.forEach((e, i) => { if (e.row) e.row.dataset.src = String(i); });
      origin = [...deck];
      noteActivity();
    }

    // Starts one undo step for the typing that follows, and ends it when focus leaves the list.
    function beginSession() {
      if (sessionOpen) return;
      pushUndoSnapshot(false);
      sessionOpen = true;
    }

    // Typing changes the text of rows, never their number or order, so the slides keep their place and their rows keep their number.
    function onInput() {
      beginSession();
      commit(readRows());
    }

    // A structural change (a row added, removed or moved to another level): the rows are read, checked and drawn again, with the
    // focus on `focusRow`. A change that would remove a slide that holds objects is taken back.
    function restructure(change, focusRow) {
      const snapshot = rowsOf().map((r) => r.cloneNode(true));
      change();
      const entries = readRows();
      if (dropped(entries).some((s) => Array.isArray(s.elements) && s.elements.length > 0)) {
        $("slide-outline").replaceChildren(...snapshot);
        return say("개체가 있는 슬라이드는 개요에서 없앨 수 없습니다");
      }
      const focusAt = rowsOf().indexOf(focusRow);
      pushUndoSnapshot(false);
      sessionOpen = false;
      commit(entries);
      render(focusAt);
      return getPanels().renderSlideDeck(Math.min(getActiveSlideIndex(), deck.length - 1));
    }

    function onKey(ev) {
      const row = ev.target?.closest?.(".slide-outline-row");
      if (!row || ev.ctrlKey || ev.metaKey || ev.altKey || ev.isComposing) return;
      const rows = rowsOf(), at = rows.indexOf(row), level = row.dataset.level === "0" ? 0 : 1;
      let handled = true;
      if (ev.key === "Enter" && !ev.shiftKey) {
        if (rows.length >= MAX_ROWS) return say("개요의 줄 수 한도를 넘었습니다");
        const added = makeRow(level, "", NEW, 0);
        restructure(() => row.after(added), added);
      } else if (ev.key === "Tab") {
        const to = ev.shiftKey ? 0 : 1;
        if (level === to) handled = true;
        else if (!ev.shiftKey && at === 0) say("첫 슬라이드의 제목은 내릴 수 없습니다");
        else restructure(() => { row.dataset.level = String(to); if (to === 0) row.dataset.src = NEW; }, row);
      } else if (ev.key === "Backspace" && row.textContent === "") {
        if (rows.length > 1) restructure(() => row.remove(), rows[at - 1] ?? rows[at + 1]);
      } else if (ev.key === "ArrowUp" || ev.key === "ArrowDown") {
        const next = rows[at + (ev.key === "ArrowUp" ? -1 : 1)];
        if (next) next.focus();
      } else if (ev.key === "Escape") {
        close();
      } else handled = false;
      if (handled) {
        ev.preventDefault();
        ev.stopPropagation();
      }
    }

    function open() {
      if (isActive()) return;
      host.__EASYOFFICE_SLIDE_RUN_ACT__?.("view-normal");
      getPanels().syncActiveSlideDomStylesToDeck();
      $("slide-outline").hidden = false;
      $("slide-workspace").hidden = true;
      sessionOpen = false;
      render(0);
      say("개요 보기");
    }

    function close() {
      if (!isActive()) return;
      $("slide-outline").hidden = true;
      $("slide-workspace").hidden = false;
      $("slide-outline").replaceChildren();
      origin = [];
      sessionOpen = false;
      getPanels().renderSlideDeck(Math.min(getActiveSlideIndex(), deck.length - 1));
    }

    function bind() {
      const list = $("slide-outline");
      if (!list) return;
      list.addEventListener("input", onInput);
      list.addEventListener("keydown", onKey);
      list.addEventListener("focusout", (ev) => { if (!list.contains(ev.relatedTarget)) sessionOpen = false; });
    }

    // 기본 closes the list and 슬라이드 정렬 replaces it; both are then answered by the view that owns them.
    function run(act) {
      if (act === "view-outline") {
        open();
        return true;
      }
      if (act === "view-normal" || act === "view-sorter") close();
      return false;
    }

    // Every slide render (undo, redo, a thumbnail click) draws the list from the deck again while it is shown.
    return { bind, run, closeAll: close, isActive, onRender: () => { if (isActive() && !$("slide-outline").contains(document.activeElement)) render(); } };
  }

  host.__EASYOFFICE_CREATE_SLIDE_OUTLINE__ = createSlideOutline;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
