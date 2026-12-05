(function (host) {
  "use strict";

  // 보기 > 페이지 썸네일 of the Pages window: a column at the left of the page with the real render of every page of the layout,
  // shrunk (`transform: scale()` into a box of the thumbnail's size), the page the caret is on marked, and a click that scrolls to the page. The pages are the ones the print
  // preview draws (`office-print.js` `buildPreview`: the paper, the units on the page at the tops the layout gave them, the header
  // and footer and the page number), so a thumbnail is what the printed page looks like. A page node is made inert (no caret, no
  // link, no control). At most `MAX_THUMBS` pages are drawn, and the note under them says when pages are left out.
  // Reuse (구현 원칙 3단계): (1) no library renders this DOM; (2) the print preview's page build, its stylesheet (`.print-preview-pane`
  // is the class the page nodes are styled under) and its zoom are used as they are; (3) nothing new but the column.

  const MAX_THUMBS = 500;
  const REFRESH_MS = 400;
  const THUMB_WIDTH_PX = 112;
  const PX_PER_MM = 96 / 25.4;
  const feedback = (document, text) => {
    const el = document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // The first block that is on each page (index = page - 1); a block that runs over several pages is on each.
  function firstBlocks(pages, count) {
    const out = new Array(count).fill(null);
    for (const { el, page, endPage } of pages.blockPages()) {
      for (let k = page; k <= Math.min(endPage, count); k += 1) out[k - 1] ??= el;
    }
    return out;
  }

  function createCard(document, number, pageNode, sizeMm) {
    const card = document.createElement("div");
    card.className = "pages-thumb";
    card.dataset.page = String(number);
    card.setAttribute("role", "listitem");
    card.setAttribute("tabindex", "0");
    card.setAttribute("aria-label", number + "쪽");
    const sheet = document.createElement("div");
    sheet.className = "pages-thumb-sheet";
    // The box is the size of the thumbnail; the page, at the size of the paper, is scaled into it from its top left corner
    // (`transform`: a CSS `zoom` is drawn alike by every engine, but `getBoundingClientRect` of a zoomed element differs between
    // them, which a measurement of the thumbnail cannot allow).
    const width = Math.round(sizeMm.width * PX_PER_MM);
    const height = Math.round(sizeMm.height * PX_PER_MM);
    const scale = THUMB_WIDTH_PX / width;
    sheet.style.width = THUMB_WIDTH_PX + "px";
    sheet.style.height = Math.round(height * scale) + "px";
    const paper = document.createElement("div");
    paper.className = "pages-thumb-page";
    paper.style.width = width + "px";
    paper.style.height = height + "px";
    paper.style.transform = "scale(" + scale + ")";
    pageNode.setAttribute("inert", "");
    pageNode.setAttribute("aria-hidden", "true");
    paper.appendChild(pageNode);
    sheet.appendChild(paper);
    const num = document.createElement("span");
    num.className = "pages-thumb-num";
    num.textContent = String(number);
    card.appendChild(sheet);
    card.appendChild(num);
    return card;
  }

  function bind(document) {
    const pane = document.getElementById("pages-thumbs");
    const list = document.getElementById("pages-thumbs-list");
    const note = document.getElementById("pages-thumbs-note");
    if (!pane || !list || !note) return null;
    let firsts = [];
    let shownTotal = 0;
    let timer = null;
    let seq = 0;

    const markCurrent = (current) => {
      for (const card of Array.from(list.children)) {
        if (Number(card.dataset.page) === current) card.setAttribute("aria-current", "page");
        else card.removeAttribute("aria-current");
      }
    };

    const showNote = (text) => {
      note.textContent = text;
      note.hidden = text === "";
    };

    async function refresh() {
      timer = null;
      const layout = host.__EASYOFFICE_DOC_PAGES__;
      const print = host.__EASYOFFICE_OFFICE_PRINT__;
      if (pane.hidden || !layout || !print?.buildPreview) return;
      const mine = ++seq;
      let built;
      try {
        built = await print.buildPreview();
      } catch (err) {
        if (mine !== seq) return;
        list.replaceChildren();
        showNote(err?.message || "페이지 썸네일을 만들 수 없습니다");
        return;
      }
      if (mine !== seq || pane.hidden) return;
      const total = built.pages.length;
      shownTotal = total;
      const shown = Math.min(total, MAX_THUMBS);
      firsts = firstBlocks(layout, shown);
      list.replaceChildren(...built.pages.slice(0, shown).map((page, i) => createCard(document, i + 1, page, built.pageSizesMm[i] ?? built.paperMm)));
      showNote(total > shown ? "처음 " + shown + "쪽만 표시합니다 (전체 " + total + "쪽)" : "");
      markCurrent(layout.currentPage());
    }

    // Every call starts the wait again, so the pages are drawn once, `REFRESH_MS` after the last edit.
    const schedule = () => {
      if (pane.hidden) return;
      if (timer !== null) host.clearTimeout(timer);
      timer = host.setTimeout(refresh, REFRESH_MS);
    };

    const goTo = (card) => firsts[Number(card?.dataset.page) - 1]?.scrollIntoView?.({ block: "start" });
    list.addEventListener("click", (ev) => goTo(ev.target?.closest?.(".pages-thumb")));
    list.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" || ev.key === " ") {
        ev.preventDefault?.();
        goTo(ev.target?.closest?.(".pages-thumb"));
      }
    });
    document.getElementById("btn-pages-thumbs-close")?.addEventListener("click", () => {
      pane.hidden = true;
      seq += 1;
      list.replaceChildren();
    });
    // A new page count or an edit redraws the pages (debounced); a move of the caret to another page only moves the mark.
    host.__EASYOFFICE_DOC_PAGES__?.onChange((state) => {
      if (list.children.length === 0 || state.pageCount !== shownTotal) schedule();
      else markCurrent(state.currentPage);
    });
    document.getElementById("doc-editor")?.addEventListener("input", schedule);
    return {
      async toggle() {
        pane.hidden = !pane.hidden;
        if (pane.hidden) {
          seq += 1;
          list.replaceChildren();
        } else {
          await refresh();
        }
        return !pane.hidden;
      },
    };
  }

  let view = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("view-page-thumbnails", async (env) => {
    // The command search reaches every command of the document window; the column is the Pages window's (no page nodes are built elsewhere).
    if (env.editor?.dataset?.eoDocFlavor !== "pages") return feedback(env.document, "페이지 썸네일은 이 창에서 쓸 수 없습니다");
    view ??= bind(env.document);
    if (!view) return feedback(env.document, "페이지 썸네일을 쓸 수 없습니다");
    feedback(env.document, (await view.toggle()) ? "페이지 썸네일 보기" : "페이지 썸네일을 닫았습니다");
  });

  host.__EASYOFFICE_PAGES_THUMBS__ = { MAX_THUMBS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
