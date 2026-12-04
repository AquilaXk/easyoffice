(function (host) {
  "use strict";

  // 슬라이드 쇼 > 사용자 지정 슬라이드 쇼 of the slide editor (PD-445): the list of custom shows (새로 만들기, 편집, 복사, 제거, 쇼 보기) and
  // the editor of one show (its name, and the slides it plays in order, a slide as often as it is added). A custom show is saved as
  // `p:custShowLst` in PPTX and `presentation:show` in ODP and plays the slides it lists, in its order, hidden ones included.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the show itself is the studio's (`startShow` with a slide sequence), the lists the deck
  // keeps are `slide-deck-lists.js`, the dialog, the list and the buttons are the animation pane's; (3) only the two-list editor is new.
  const DIALOG = "slide-shows-dialog";
  const MSG_NO_SLIDES = "쇼에 넣을 슬라이드를 고르세요";

  const lists = () => host.__EASYOFFICE_SLIDE_LISTS__;

  // `{ name, uids }` for the show copy: `이름 (2)`, the first name no other show has.
  function copyOf(show, shows) {
    const taken = new Set(shows.map((s) => s.name));
    const base = [...show.name].slice(0, 56).join("");
    let n = 2;
    while (taken.has(base + " (" + n + ")")) n += 1;
    return { name: base + " (" + n + ")", uids: [...show.uids] };
  }

  // The deck places of a show's slides, in play order; a slide the deck no longer has is left out.
  function sequenceOf(show, deck) {
    const place = new Map(deck.map((s, i) => [s.uid, i]));
    return show.uids.flatMap((u) => (place.has(u) ? [place.get(u)] : []));
  }

  function createSlideShows(deps, canvas, ops) {
    const { document, slideDeckState: deck, pushUndoSnapshot, noteActivity } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    let shows = [];
    let current = -1; // the selected show of the list
    let draft = null; // { index (-1: new), name, uids, source, member }

    const say = (msg) => kit.note("slide-shows-status", msg);
    const titleOf = (slide) => String(slide?.title || "").trim() || "(제목 없음)";
    const label = (uid) => {
      const i = deck.findIndex((s) => s.uid === uid);
      return i < 0 ? "(없는 슬라이드)" : i + 1 + ". " + titleOf(deck[i]) + (deck[i].hidden ? " (숨김)" : "");
    };

    function fillList(id, rows, selected, fmt) {
      const ul = $(id);
      if (!ul) return;
      ul.replaceChildren(...rows.map((row, i) => {
        const li = document.createElement("li");
        li.dataset.index = String(i);
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", String(i === selected));
        li.textContent = fmt(row, i);
        return li;
      }));
    }

    function showMode(editing) {
      for (const [id, off] of [["slide-shows-list-pane", editing], ["slide-shows-edit-pane", !editing], ["btn-slide-shows-close", editing], ["btn-slide-shows-ok", !editing], ["btn-slide-shows-cancel", !editing]]) {
        const el = $(id);
        if (el) el.hidden = off;
      }
    }

    function renderList() {
      shows = lists().showsOf(deck);
      current = Math.min(current, shows.length - 1);
      fillList("slide-shows-list", shows, current, (s) => s.name + " (" + s.uids.length + ")");
      for (const id of ["btn-slide-shows-edit", "btn-slide-shows-copy", "btn-slide-shows-remove", "btn-slide-shows-play"]) {
        const el = $(id);
        if (el) el.disabled = current < 0;
      }
      const add = $("btn-slide-shows-new");
      if (add) add.disabled = shows.length >= lists().MAX_SHOWS;
    }

    function renderDraft() {
      fillList("slide-shows-source", deck, draft.source, (s, i) => i + 1 + ". " + titleOf(s) + (s.hidden ? " (숨김)" : ""));
      fillList("slide-shows-members", draft.uids, draft.member, (uid, i) => i + 1 + ") " + label(uid));
      const full = draft.uids.length >= lists().MAX_SHOW_SLIDES;
      const add = $("btn-slide-shows-add");
      if (add) add.disabled = draft.source < 0 || full;
      for (const id of ["btn-slide-shows-up", "btn-slide-shows-down", "btn-slide-shows-drop"]) {
        const el = $(id);
        if (el) el.disabled = draft.member < 0;
      }
    }

    function openDraft(index) {
      const base = index >= 0 ? shows[index] : { name: "쇼 " + (shows.length + 1), uids: [] };
      draft = { index, name: base.name, uids: [...base.uids], source: Math.min(0, deck.length - 1), member: -1 };
      kit.setVal("slide-shows-name", draft.name);
      say("");
      showMode(true);
      renderDraft();
      $("slide-shows-name")?.focus?.();
    }

    function commitList(next, text) {
      pushUndoSnapshot(false);
      lists().setShows(deck, next);
      noteActivity?.();
      renderList();
      say(text);
    }

    function commitDraft() {
      const name = host.__EASYOFFICE_SLIDE_FX__.cleanObjectName(kit.val("slide-shows-name"));
      if (name === "") return say("쇼 이름을 입력하세요");
      if (shows.some((s, i) => i !== draft.index && s.name === name)) return say("이미 있는 쇼 이름입니다");
      if (draft.uids.length === 0) return say(MSG_NO_SLIDES);
      const entry = { name, uids: draft.uids };
      const next = draft.index >= 0 ? shows.map((s, i) => (i === draft.index ? entry : s)) : [...shows, entry];
      draft = null;
      showMode(false);
      current = next.findIndex((s) => s.name === name);
      return commitList(next, "사용자 지정 쇼를 저장했습니다");
    }

    function open() {
      draft = null;
      current = -1;
      showMode(false);
      renderList();
      say("");
      kit.openDialog(DIALOG);
    }

    function play(show) {
      const sequence = sequenceOf(show, deck);
      if (sequence.length === 0) return say("쇼에 슬라이드가 없습니다");
      kit.closeDialog(DIALOG);
      return ops.startShow(false, { sequence, name: show.name });
    }

    // The row of a list that was clicked: written to `draft[key]`, or to `current` for the list of shows.
    function pick(ev, key, then) {
      const li = ev.target?.closest?.("li[data-index]");
      if (!li) return;
      if (key === "" || !draft) current = Number(li.dataset.index);
      else draft[key] = Number(li.dataset.index);
      then();
    }

    function bind() {
      $("slide-shows-list")?.addEventListener("click", (ev) => pick(ev, "", renderList));
      $("slide-shows-list")?.addEventListener("dblclick", () => current >= 0 && openDraft(current));
      $("slide-shows-source")?.addEventListener("click", (ev) => pick(ev, "source", renderDraft));
      $("slide-shows-source")?.addEventListener("dblclick", () => $("btn-slide-shows-add")?.click());
      $("slide-shows-members")?.addEventListener("click", (ev) => pick(ev, "member", renderDraft));
      $("btn-slide-shows-new")?.addEventListener("click", () => openDraft(-1));
      $("btn-slide-shows-edit")?.addEventListener("click", () => current >= 0 && openDraft(current));
      $("btn-slide-shows-copy")?.addEventListener("click", () => {
        if (current < 0 || shows.length >= lists().MAX_SHOWS) return;
        const source = shows[current];
        current = shows.length;
        commitList([...shows, copyOf(source, shows)], "사용자 지정 쇼를 복사했습니다");
      });
      $("btn-slide-shows-remove")?.addEventListener("click", () => {
        if (current < 0) return;
        const next = shows.filter((_, i) => i !== current);
        commitList(next, "사용자 지정 쇼를 제거했습니다");
      });
      $("btn-slide-shows-play")?.addEventListener("click", () => current >= 0 && play(shows[current]));
      $("btn-slide-shows-add")?.addEventListener("click", () => {
        if (!draft || draft.source < 0 || !deck[draft.source] || draft.uids.length >= lists().MAX_SHOW_SLIDES) return;
        draft.uids.push(deck[draft.source].uid);
        draft.member = draft.uids.length - 1;
        renderDraft();
      });
      $("btn-slide-shows-drop")?.addEventListener("click", () => {
        if (!draft || draft.member < 0) return;
        draft.uids.splice(draft.member, 1);
        draft.member = Math.min(draft.member, draft.uids.length - 1);
        renderDraft();
      });
      for (const [id, by] of [["btn-slide-shows-up", -1], ["btn-slide-shows-down", 1]]) {
        $(id)?.addEventListener("click", () => {
          const to = draft ? draft.member + by : -1;
          if (!draft || draft.member < 0 || to < 0 || to >= draft.uids.length) return;
          [draft.uids[draft.member], draft.uids[to]] = [draft.uids[to], draft.uids[draft.member]];
          draft.member = to;
          renderDraft();
        });
      }
      $("btn-slide-shows-ok")?.addEventListener("click", commitDraft);
      $("btn-slide-shows-cancel")?.addEventListener("click", () => {
        draft = null;
        showMode(false);
        renderList();
      });
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((b) => b.addEventListener("click", () => kit.closeDialog(DIALOG)));
    }

    function run(act) {
      if (act !== "custom-shows") return false;
      open();
      return true;
    }

    return { run, bind, open, closeAll: () => kit.closeDialog(DIALOG) };
  }

  host.__EASYOFFICE_SLIDE_SHOWS_RULES__ = { copyOf, sequenceOf };
  host.__EASYOFFICE_CREATE_SLIDE_SHOWS__ = createSlideShows;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
