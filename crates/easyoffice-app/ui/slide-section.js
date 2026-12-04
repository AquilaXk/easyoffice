(function (host) {
  "use strict";

  // 홈 > 슬라이드 > 구역 of the slide editor (PD-445): 구역 추가, 구역 이름 바꾸기, 구역 제거, 모두 축소, 모두 확장. A section is a run of
  // slides in the thumbnail list under a header row (a toggle that folds the run, the name, the count). It starts at the slide that
  // carries its marker (`slide.section`, `slide-deck-lists.js`), so dragging that slide drags the start of the section along. The
  // sections are saved to PPTX (`p14:sectionLst`); ODF has no place for them, so an ODP keeps none and the editor says so.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the thumbnail list, its buttons and its drag are the studio's (`buildThumb`, `fillThumb`
  // are handed in), the name is typed in place with the sheet tab's field, the chevrons are the shell's icons; (3) only the header row is new.
  const LIST = "slide-thumb-list";
  const lists = () => host.__EASYOFFICE_SLIDE_LISTS__;

  // A header row, written only when its section, count or fold changed.
  function fillHead(head, range, key) {
    const text = range.name + "\u0000" + (range.end - range.start) + "\u0000" + range.collapsed + "\u0000" + range.start;
    if (head.headKey === text) return;
    head.headKey = text;
    head.dataset.start = String(range.start);
    head.querySelector(".slide-section-name").textContent = range.name;
    head.querySelector(".slide-section-count").textContent = "(" + (range.end - range.start) + ")";
    const toggle = head.querySelector(".slide-section-toggle");
    toggle.setAttribute("aria-expanded", String(!range.collapsed));
    toggle.setAttribute("aria-label", range.name + (range.collapsed ? " 구역 펼치기" : " 구역 접기"));
    host.__EASYOFFICE_ICONS__?.setIcon(head.ownerDocument, toggle, range.collapsed ? "chevron-right" : "chevron-down");
    head.dataset.key = String(key);
  }

  function makeHead(document) {
    const head = document.createElement("div");
    head.className = "slide-section-head";
    head.setAttribute("role", "group");
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.className = "slide-section-toggle";
    const name = document.createElement("span");
    name.className = "slide-section-name";
    const count = document.createElement("span");
    count.className = "slide-section-count";
    head.appendChild(toggle);
    head.appendChild(name);
    head.appendChild(count);
    return head;
  }

  // Draws the thumbnail list of a deck that has sections: the header rows between the slides' buttons, the buttons of a folded section
  // hidden. The buttons and headers that are there are reused, so a refresh while typing leaves focus where it is. False (nothing
  // done) when the deck has no sections and the list shows no header.
  function renderThumbs(list, deck, activeIdx, buildThumb, fillThumb) {
    const ranges = lists().sectionRanges(deck);
    if (ranges.length === 0 && !list.querySelector(":scope > .slide-section-head")) return false;
    const thumbs = [...list.querySelectorAll(":scope > .slide-thumb")];
    const heads = [...list.querySelectorAll(":scope > .slide-section-head")];
    const thumbAt = (i) => {
      const btn = thumbs[i] ?? buildThumb(deck[i], i, i === activeIdx);
      fillThumb(btn, deck[i], i, i === activeIdx);
      return btn;
    };
    const nodes = [];
    if (ranges.length === 0) deck.forEach((_, i) => { const b = thumbAt(i); b.hidden = false; nodes.push(b); });
    ranges.forEach((range, k) => {
      const head = heads[k] ?? makeHead(list.ownerDocument);
      fillHead(head, range, k);
      nodes.push(head);
      for (let i = range.start; i < range.end; i += 1) {
        const btn = thumbAt(i);
        btn.hidden = range.collapsed;
        nodes.push(btn);
      }
    });
    if (nodes.length !== list.children.length || nodes.some((n, i) => list.children[i] !== n)) list.replaceChildren(...nodes);
    return true;
  }

  // The slide the arrow keys reach from `from` going `dir` (1 or -1): folded sections are skipped. `from` when there is none.
  function stepVisible(deck, from, dir) {
    const folded = new Set();
    for (const r of lists().sectionRanges(deck)) if (r.collapsed) for (let i = r.start; i < r.end; i += 1) folded.add(i);
    for (let i = from + dir; i >= 0 && i < deck.length; i += dir) if (!folded.has(i)) return i;
    return from;
  }

  function createSlideSection(deps, canvas, ops) {
    const { document, slideDeckState: deck, getActiveSlideIndex, pushUndoSnapshot, noteActivity } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const list = () => document.getElementById(LIST);
    let editing = false;

    const activeRange = () => lists().sectionRanges(deck).find((r) => getActiveSlideIndex() >= r.start && getActiveSlideIndex() < r.end) ?? null;

    // The name typed in place of the header's name: Enter or leaving the field keeps it, Esc drops it.
    function startRename(start) {
      const head = [...(list()?.querySelectorAll(".slide-section-head") ?? [])].find((h) => h.dataset.start === String(start));
      const marker = deck[start]?.section;
      if (!head || !marker || editing) return;
      const span = head.querySelector(".slide-section-name");
      const input = document.createElement("input");
      input.type = "text";
      input.className = "sheet-tab-edit slide-section-edit";
      input.value = marker.name;
      input.maxLength = 64;
      input.setAttribute("aria-label", "구역 이름");
      span.hidden = true;
      span.before(input);
      editing = true;
      let done = false;
      const finish = (commit) => {
        if (done) return;
        done = true;
        editing = false;
        const name = host.__EASYOFFICE_SLIDE_FX__.cleanObjectName(input.value) || lists().DEFAULT_SECTION;
        input.remove();
        span.hidden = false;
        if (commit && deck[start]?.section && name !== deck[start].section.name) {
          pushUndoSnapshot(false);
          deck[start].section.name = name;
          noteActivity?.();
          say("구역 이름을 바꿨습니다");
        }
        ops.renderThumbs();
      };
      input.addEventListener("keydown", (ev) => {
        ev.stopPropagation?.();
        if (ev.key === "Enter") {
          ev.preventDefault();
          finish(true);
        } else if (ev.key === "Escape") {
          ev.preventDefault();
          finish(false);
        }
      });
      input.addEventListener("blur", () => finish(true));
      input.focus();
      input.select?.();
    }

    function add() {
      const at = getActiveSlideIndex();
      if (!deck[at]) return;
      if (deck[at].section) return say("이 슬라이드에서 이미 구역이 시작됩니다");
      if (lists().sectionRanges(deck).length >= lists().MAX_SECTIONS) return say("구역은 " + lists().MAX_SECTIONS + "개까지 만들 수 있습니다");
      pushUndoSnapshot(false);
      deck[at].section = { name: lists().DEFAULT_SECTION };
      lists().normalizeSections(deck);
      noteActivity?.();
      ops.renderThumbs();
      say("구역 추가 완료");
      return startRename(at);
    }

    function rename() {
      const range = activeRange();
      if (!range) return say("이름을 바꿀 구역이 없습니다");
      return startRename(range.start);
    }

    // The slides of a removed section join the one before it (the first section joins the one after it).
    function remove() {
      const range = activeRange();
      if (!range) return say("제거할 구역이 없습니다");
      pushUndoSnapshot(false);
      if (range.start > 0) delete deck[range.start].section;
      else if (range.end < deck.length) {
        deck[0].section = { ...deck[range.end].section };
        delete deck[range.end].section;
      } else delete deck[0].section;
      noteActivity?.();
      ops.renderThumbs();
      return say("구역 제거 완료");
    }

    function foldAll(collapsed) {
      const ranges = lists().sectionRanges(deck);
      if (ranges.length === 0) return say("구역이 없습니다");
      for (const r of ranges) {
        if (collapsed) deck[r.start].section.collapsed = true;
        else delete deck[r.start].section.collapsed;
      }
      ops.renderThumbs();
      return say(collapsed ? "모든 구역을 접었습니다" : "모든 구역을 펼쳤습니다");
    }

    function toggleHead(start) {
      const marker = deck[start]?.section;
      if (!marker) return;
      if (marker.collapsed) delete marker.collapsed;
      else marker.collapsed = true;
      ops.renderThumbs();
    }

    const ACTS = { "section-add": add, "section-rename": rename, "section-remove": remove, "section-collapse": () => foldAll(true), "section-expand": () => foldAll(false) };

    function run(act) {
      if (!Object.hasOwn(ACTS, act)) return false;
      ACTS[act]();
      return true;
    }

    function bind() {
      const el = list();
      el?.addEventListener("click", (ev) => {
        const head = ev.target?.closest?.(".slide-section-head");
        if (head && ev.target?.closest?.(".slide-section-toggle")) toggleHead(Number(head.dataset.start));
      });
      el?.addEventListener("dblclick", (ev) => {
        const head = ev.target?.closest?.(".slide-section-head");
        if (head && ev.target?.closest?.(".slide-section-name")) startRename(Number(head.dataset.start));
      });
    }

    return { run, bind, closeAll() {} };
  }

  host.__EASYOFFICE_SLIDE_SECTION__ = { renderThumbs, stepVisible };
  host.__EASYOFFICE_CREATE_SLIDE_SECTION__ = createSlideSection;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
