(function (host) {
  "use strict";

  // 보기 > 페이지 썸네일 of the Pages window: a column at the left of the page with one card per page of the layout (its number
  // and the first words of its text on a paper-shaped box), the page the caret is on marked, and a click that scrolls to the page.
  // The pages come from the layout pass the editor already runs (`doc-pages.js`: `blockPages`, `pageCount`, `currentPage`), read
  // in one pass over the blocks. At most `MAX_THUMBS` cards are drawn, and the note under them says when pages are left out.
  // Reuse (구현 원칙 3단계): (1) no library has a thumbnail list for this DOM; (2) the page layout, the review pane's head and the
  // thumbnail list look of the slide window (`slide-thumb`) are used as they are; (3) nothing new but the card.

  const MAX_THUMBS = 500;
  const SNIPPET_CHARS = 160;
  const REFRESH_MS = 150;
  const feedback = (document, text) => {
    const el = document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // Per page (index = page - 1): the first block that is on it (a block that runs over several pages is on each) and the text that starts on it.
  function readPages(pages) {
    const count = Math.min(pages.pageCount(), MAX_THUMBS);
    const out = Array.from({ length: count }, () => ({ first: null, text: "" }));
    for (const { el, page, endPage } of pages.blockPages()) {
      for (let k = page; k <= Math.min(endPage, count); k += 1) out[k - 1].first ??= el;
      const slot = out[page - 1];
      if (slot && slot.text.length < SNIPPET_CHARS) slot.text += (slot.text ? " " : "") + String(el.textContent ?? "").slice(0, SNIPPET_CHARS);
    }
    return out;
  }

  function createCard(document, number, text, ratio) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = "pages-thumb";
    card.dataset.page = String(number);
    card.setAttribute("role", "listitem");
    card.setAttribute("aria-label", number + "쪽");
    const paper = document.createElement("span");
    paper.className = "pages-thumb-paper";
    paper.style.aspectRatio = String(ratio);
    paper.textContent = text.slice(0, SNIPPET_CHARS);
    const num = document.createElement("span");
    num.className = "pages-thumb-num";
    num.textContent = String(number);
    card.appendChild(paper);
    card.appendChild(num);
    return card;
  }

  function bind(document) {
    const pane = document.getElementById("pages-thumbs");
    const list = document.getElementById("pages-thumbs-list");
    const note = document.getElementById("pages-thumbs-note");
    if (!pane || !list || !note) return null;
    let slots = [];
    let signature = "";
    let timer = null;

    const markCurrent = (current) => {
      for (const card of list.children) {
        if (Number(card.dataset.page) === current) card.setAttribute("aria-current", "page");
        else card.removeAttribute("aria-current");
      }
    };

    function refresh() {
      timer = null;
      const pages = host.__EASYOFFICE_DOC_PAGES__;
      if (pane.hidden || !pages) return;
      slots = readPages(pages);
      const total = pages.pageCount();
      const geo = pages.geometry();
      const ratio = geo ? geo.width / geo.height : 0.7;
      const next = ratio + "|" + total + "|" + slots.map((slot) => slot.text).join("\u0001");
      if (next !== signature) {
        signature = next;
        list.replaceChildren(...slots.map((slot, i) => createCard(document, i + 1, slot.text, ratio)));
        note.textContent = total > slots.length ? "처음 " + slots.length + "쪽만 표시합니다 (전체 " + total + "쪽)" : "";
        note.hidden = total <= slots.length;
      }
      markCurrent(pages.currentPage());
    }

    const schedule = () => {
      if (timer === null && !pane.hidden) timer = host.setTimeout(refresh, REFRESH_MS);
    };

    list.addEventListener("click", (ev) => {
      const card = ev.target?.closest?.(".pages-thumb");
      const slot = card ? slots[Number(card.dataset.page) - 1] : null;
      slot?.first?.scrollIntoView?.({ block: "start" });
    });
    document.getElementById("btn-pages-thumbs-close")?.addEventListener("click", () => {
      pane.hidden = true;
    });
    host.__EASYOFFICE_DOC_PAGES__?.onChange(schedule);
    return {
      toggle() {
        pane.hidden = !pane.hidden;
        if (!pane.hidden) {
          host.__EASYOFFICE_DOC_PAGES__?.layoutNow?.();
          signature = "";
          refresh();
        }
        return !pane.hidden;
      },
    };
  }

  let view = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("view-page-thumbnails", (env) => {
    view ??= bind(env.document);
    if (!view) return feedback(env.document, "페이지 썸네일을 쓸 수 없습니다");
    feedback(env.document, view.toggle() ? "페이지 썸네일 보기" : "페이지 썸네일을 닫았습니다");
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
