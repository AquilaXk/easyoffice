(function (host) {
  "use strict";

  // 검토 > 메모 of the slide editor (PD-449): 새 메모, 삭제, 이전, 다음 and 메모 표시. A comment is `{ author, text, date }` in the
  // `comments` of its slide and is saved to PPTX (`p:cmLst`, `p:cmAuthorLst`); ODP has no place for them here, so an ODP keeps none and
  // the save says so. 새 메모 adds to the active slide and selects the new comment; 이전 and 다음 step through the comments of the whole
  // deck in slide order, going to the slide a comment is on; 삭제 removes the selected comment; 메모 표시 opens the list of the comments of
  // the slide in a dialog (like the 선택 창, there is no side pane). Every change is one undo step.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the 새 메모 dialog is the word processor's (`doc-notes-ui.js`), the list and buttons are
  // the shell's dialog parts, the undo step is the studio's; (3) nothing else is new.
  const DIALOG = "slide-comments-dialog";
  const DEFAULT_AUTHOR = "작성자";
  // The limits of the file engine (`rich_slide_ext/comments.rs`).
  const MAX_SLIDE_COMMENTS = 64;
  const MAX_DECK_COMMENTS = 2048;
  const MAX_TEXT_BYTES = 4096;
  const MAX_AUTHOR_CHARS = 64;
  const DATE_SHAPE = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,3})?$/;
  const CONTROLS = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f]/g;
  const SUMMARY_CHARS = 30;

  const utf8Bytes = (text) => new TextEncoder().encode(text).length;
  // As the file engine's `clean_comment_author`: the cut at the limit is trimmed again, so the name is the same after another pass.
  const cleanAuthor = (raw) => [...String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim()].slice(0, MAX_AUTHOR_CHARS).join("").trimEnd();

  // The comments of a slide as a list the save and the engine take: one that is not well formed is left out, the list is cut at the limit.
  function normalize(raw) {
    const out = [];
    for (const c of Array.isArray(raw) ? raw : []) {
      if (out.length >= MAX_SLIDE_COMMENTS) break;
      const author = cleanAuthor(c?.author);
      const text = typeof c?.text === "string" ? c.text.replace(CONTROLS, "") : "";
      if (!author || text.trim() === "" || utf8Bytes(text) > MAX_TEXT_BYTES) continue;
      out.push({ author, text, date: typeof c.date === "string" && DATE_SHAPE.test(c.date) ? c.date : "" });
    }
    return out;
  }

  const pad = (n) => String(n).padStart(2, "0");
  const stamp = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  const summary = (c) => `${c.author}: ${[...c.text.replace(/\s+/g, " ").trim()].slice(0, SUMMARY_CHARS).join("")}`;

  function createSlideComments(deps) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const refuse = (msg) => {
      say(msg);
      return false;
    };
    // The selected comment, by identity: an undo step puts other objects in the deck, which leaves nothing selected.
    let current = null;

    const flat = () => deck.flatMap((slide, slideIdx) => (slide.comments || []).map((comment) => ({ slideIdx, comment })));
    const position = (list) => list.findIndex((e) => e.comment === current);
    const isOpen = () => Boolean($(DIALOG)?.open);

    function syncMenu() {
      document.querySelectorAll('[data-slide-act="comments-show"]').forEach((item) => item.setAttribute("aria-checked", String(isOpen())));
    }

    function renderList() {
      const list = $("slide-comments-list");
      if (!list) return;
      const here = getActiveSlideIndex();
      const rows = flat().filter((e) => e.slideIdx === here).map(({ comment }) => {
        const li = document.createElement("li");
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", String(comment === current));
        li.className = "slide-comment-row";
        const head = document.createElement("strong");
        head.textContent = comment.author + (comment.date ? " " + comment.date.replace("T", " ") : "");
        const body = document.createElement("span");
        body.className = "slide-comment-text";
        body.textContent = comment.text;
        li.appendChild(head);
        li.appendChild(body);
        li.addEventListener("click", () => {
          current = comment;
          renderList();
        });
        return li;
      });
      list.replaceChildren(...rows);
      const all = flat();
      const at = position(all);
      for (const [id, off] of [["btn-slide-comment-prev", at < 0 ? all.length === 0 : at === 0], ["btn-slide-comment-next", at < 0 ? all.length === 0 : at === all.length - 1], ["btn-slide-comment-delete", at < 0]]) {
        const btn = $(id);
        if (btn) btn.disabled = off;
      }
      kit.note("slide-comments-status", all.length === 0 ? "메모가 없습니다" : `메모 ${all.length}개`);
    }

    function refresh() {
      if (isOpen()) renderList();
      syncMenu();
    }

    // 새 메모: the text goes to the active slide as the last comment, which becomes the selected one.
    function add(text) {
      const slide = deck[getActiveSlideIndex()];
      const clean = String(text ?? "").replace(CONTROLS, "").trim();
      if (!slide || clean === "") return false;
      if (utf8Bytes(clean) > MAX_TEXT_BYTES) return refuse(`메모는 ${MAX_TEXT_BYTES}바이트까지 쓸 수 있습니다`);
      if ((slide.comments || []).length >= MAX_SLIDE_COMMENTS || flat().length >= MAX_DECK_COMMENTS) return refuse("메모가 너무 많습니다");
      pushUndoSnapshot(false);
      current = { author: DEFAULT_AUTHOR, text: clean, date: stamp(new Date()) };
      slide.comments = [...(slide.comments || []), current];
      noteActivity();
      refresh();
      say("새 메모");
      return true;
    }

    function remove() {
      const all = flat();
      const at = position(all);
      if (at < 0) return say("삭제할 메모를 먼저 선택하세요");
      const { slideIdx, comment } = all[at];
      pushUndoSnapshot(false);
      deck[slideIdx].comments = deck[slideIdx].comments.filter((c) => c !== comment);
      if (deck[slideIdx].comments.length === 0) delete deck[slideIdx].comments;
      current = null;
      noteActivity();
      refresh();
      return say("메모를 삭제했습니다");
    }

    // 이전 and 다음: from the selected comment, or from the active slide when none is selected. There is no wrap around.
    function step(dir) {
      const all = flat();
      const at = position(all);
      const here = getActiveSlideIndex();
      const target = at >= 0 ? all[at + dir]
        : dir > 0 ? all.find((e) => e.slideIdx >= here) : all.findLast((e) => e.slideIdx < here);
      if (!target) return say(dir > 0 ? "다음 메모가 없습니다" : "이전 메모가 없습니다");
      current = target.comment;
      if (target.slideIdx !== here) getPanels().renderSlideDeck(target.slideIdx);
      refresh();
      return say(`메모 ${all.indexOf(target) + 1}/${all.length} ${summary(target.comment)}`);
    }

    function toggleShow() {
      if (isOpen()) kit.closeDialog(DIALOG);
      else {
        renderList();
        kit.openDialog(DIALOG);
      }
      syncMenu();
    }

    const ACTS = { "comment-delete": remove, "comment-prev": () => step(-1), "comment-next": () => step(1), "comments-show": toggleShow };

    function run(act) {
      if (!Object.hasOwn(ACTS, act)) return false;
      ACTS[act]();
      return true;
    }

    function bind() {
      for (const [id, fn] of [["btn-slide-comment-prev", () => step(-1)], ["btn-slide-comment-next", () => step(1)], ["btn-slide-comment-delete", remove]]) {
        $(id)?.addEventListener("click", fn);
      }
      $(DIALOG)?.addEventListener("close", syncMenu);
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit.closeDialog(DIALOG)));
    }

    return { run, bind, add, closeAll: () => kit.closeDialog(DIALOG), onRender: refresh };
  }

  host.__EASYOFFICE_SLIDE_COMMENTS__ = { normalize, MAX_SLIDE_COMMENTS, MAX_DECK_COMMENTS, MAX_TEXT_BYTES };
  host.__EASYOFFICE_CREATE_SLIDE_COMMENTS__ = createSlideComments;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
