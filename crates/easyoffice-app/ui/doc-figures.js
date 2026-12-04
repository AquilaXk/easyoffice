(function (host) {
  "use strict";

  // 그림 목차 삽입 and 표 업데이트 of the word processor window: the captions of one label (`doc-word-fields.js` makes them,
  // a paragraph `data-eo-caption` with a `SEQ <label>` field) as a list of entries with their pages, saved as the field
  // `TOC \h \z \c "<label>"` (ECMA-376-1 17.16.5.68; the engine's `RichTocSource::Captions`). Reuse (구현 원칙): (1) no library
  // does this on the editor's DOM; (2) the block, the page layer and the dialog kit are the table of contents' (`doc-toc.js`,
  // `doc-gen-list.js`, `doc-pages.js`); (3) the rest is plain DOM work. Every caption of a list is a link target
  // (`eo-h-<number>`, the engine's `_Toc<number>` bookmark) with a number from `CAPTION_ID_BASE` up, apart from the headings'.

  const G = () => host.__EASYOFFICE_DOC_GEN_LIST__;
  const DEFAULT_LABELS = ["그림", "표", "수식"];
  const CAPTION_ID_BASE = 1000000;
  const CAPTION_ID_RE = /^eo-h-(\d{7,10})$/;
  const MAX_ID = 4294967295;
  const MAX_TEXT_CHARS = 500;
  const LABEL_RE = /^[^"\p{Cc}]{1,40}$/u;
  const MSG_NO_CAPTIONS = "캡션 없음";
  const MSG_TOO_MANY = "캡션 수 초과";
  const MSG_TEXT_LONG = "캡션 길이 초과";
  const MSG_NO_LIST = "그림 목차 없음";
  const SEQ_SELECTOR = '[data-eo-field-code^="SEQ"]';

  const textOf = (el) => String(el.textContent || "").replaceAll(/\s+/g, " ").trim();
  const inBody = (el) => !el.closest("[data-eo-notes], [data-eo-comments], [data-eo-hf]");
  const labelOf = (p) => String(p.querySelector(SEQ_SELECTOR)?.dataset.eoFieldCode ?? "").trim().split(/\s+/)[1] ?? "";

  // The caption paragraphs of the body, in document order, as `{ p, label }`.
  const captionParagraphs = (root) =>
    Array.from(root.querySelectorAll("p[data-eo-caption]")).filter((p) => inBody(p) && p.querySelector(SEQ_SELECTOR)).map((p) => ({ p, label: labelOf(p) }));

  // The captions of `label` as `{ p, text }`, or `{ error }` (fail-closed: a document over a bound keeps its lists as they were).
  function collectCaptions(root, label) {
    const found = [];
    for (const c of captionParagraphs(root)) {
      if (c.label !== label) continue;
      const text = textOf(c.p);
      if (found.length >= G().MAX_ENTRIES) return { error: MSG_TOO_MANY };
      if (text.length > MAX_TEXT_CHARS) return { error: MSG_TEXT_LONG };
      found.push({ p: c.p, text });
    }
    return found.length === 0 ? { error: MSG_NO_CAPTIONS } : { captions: found };
  }

  // A link target for every caption that has none: the numbers go up from the biggest one of the document.
  function assignIds(root, captions) {
    let top = CAPTION_ID_BASE;
    for (const { p } of captionParagraphs(root)) {
      const n = Number(CAPTION_ID_RE.exec(p.id)?.[1]);
      if (n > top) top = n;
    }
    for (const c of captions) {
      if (!CAPTION_ID_RE.test(c.p.id) && top < MAX_ID) {
        top += 1;
        c.p.setAttribute("id", "eo-h-" + top);
      }
      c.id = c.p.id;
    }
  }

  function setEntryPage(p, page, dots) {
    if (page === undefined) {
      delete p.dataset.eoTocPage;
      delete p.dataset.eoTocDots;
      return;
    }
    p.dataset.eoTocPage = String(page);
    p.dataset.eoTocDots = String(dots);
  }

  function buildList(document, label, captions, options, old) {
    const nav = G().createBlock(document, G().encodeCaptions(label), old);
    nav.dataset.tocPages = String(options.pages);
    nav.dataset.tocDots = String(options.dots);
    for (const c of captions) {
      const p = document.createElement("p");
      p.dataset.eoToc = "1";
      const a = document.createElement("a");
      a.setAttribute("href", "#" + c.id);
      a.textContent = c.text;
      p.appendChild(a);
      nav.appendChild(p);
    }
    return nav;
  }

  // The page options of a list: the ones it was made with, else what its entries show (a file opened from disk keeps no setting).
  function optionsOf(nav) {
    const shown = nav.querySelector("p[data-eo-toc-page]");
    const pages = nav.dataset.tocPages === undefined ? Boolean(shown) : nav.dataset.tocPages === "true";
    const dots = nav.dataset.tocDots === undefined ? shown?.dataset.eoTocDots !== "false" : nav.dataset.tocDots === "true";
    return { pages, dots };
  }

  // Puts the list for `label` in place of `old`, or before the block the caret is in. `{ count, nav }` or `{ error }`.
  function applyList(root, label, options, { old = null, range = null } = {}) {
    if (!LABEL_RE.test(label)) return { error: MSG_NO_CAPTIONS };
    const collected = collectCaptions(root, label);
    if (collected.error) return { error: collected.error };
    assignIds(root, collected.captions);
    const nav = buildList(root.ownerDocument, label, collected.captions, options, old);
    G().place(root, nav, old, range);
    if (options.pages) {
      const entries = Array.from(nav.querySelectorAll("p[data-eo-toc]"));
      G().settle(
        () => collected.captions.map((c) => G().pageOf(c.p)),
        (pages) => entries.forEach((p, i) => setEntryPage(p, pages[i], options.dots))
      );
    }
    return { count: collected.captions.length, nav };
  }

  // 표 업데이트: every list of the document is made again with its own label and options; `{ count, error }`.
  function updateLists(root) {
    const lists = G().blocksOf(root, "captions");
    let count = 0;
    let error = lists.length === 0 ? MSG_NO_LIST : "";
    for (const old of lists) {
      const label = G().sourceOf(old.dataset.eoTocSource)?.label ?? "";
      const result = applyList(root, label, optionsOf(old), { old });
      if (result.error) error = result.error;
      else count += 1;
    }
    return { count, error };
  }

  const feedback = (env, text) => {
    const el = env.document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  function install(env0) {
    let env = env0;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env0.document);
    const status = (text) => kit.note("doc-fig-status", text);

    const labelOptions = (root) => [...new Set([...DEFAULT_LABELS, ...captionParagraphs(root).map((c) => c.label)])].filter((l) => LABEL_RE.test(l));

    // 확인: a label the document has no captions of keeps the dialog open with the reason.
    function apply() {
      const root = env.editor;
      const label = kit.val("doc-fig-label");
      const options = { pages: kit.checked("doc-fig-pages"), dots: kit.val("doc-fig-fill") === "dot" };
      const old = G().blocksOf(root, "captions").find((nav) => G().sourceOf(nav.dataset.eoTocSource)?.label === label) ?? null;
      const range = env.runs.currentRange();
      let result = null;
      env.runs.withUndo(() => {
        result = applyList(root, label, options, { old, range });
        return { changed: !result.error };
      });
      if (result.error) return status(result.error);
      kit.closeDialog("doc-figures-dialog");
      feedback(env, "그림 목차 " + result.count + "항목");
    }

    function open(e) {
      env = e;
      const els = labelOptions(e.editor).map((label) => Object.assign(e.document.createElement("option"), { value: label, textContent: label }));
      e.document.getElementById("doc-fig-label").replaceChildren(...els);
      const first = G().blocksOf(e.editor, "captions")[0];
      const shown = first ? optionsOf(first) : { pages: true, dots: true };
      kit.setSelect("doc-fig-label", G().sourceOf(first?.dataset.eoTocSource)?.label ?? DEFAULT_LABELS[0]);
      kit.setChecked("doc-fig-pages", shown.pages);
      kit.setSelect("doc-fig-fill", shown.dots ? "dot" : "none");
      kit.note("doc-fig-status", "");
      kit.openDialog("doc-figures-dialog");
    }

    function update(e) {
      env = e;
      let result = null;
      env.runs.withUndo(() => {
        result = updateLists(env.editor);
        return { changed: result.count > 0 };
      });
      feedback(env, result.error || "그림 목차 " + result.count + "개 업데이트 완료");
    }

    env0.document.getElementById("btn-doc-fig-ok")?.addEventListener("click", apply);
    env0.document.getElementById("doc-fig-pages")?.addEventListener("change", () => {
      env0.document.getElementById("doc-fig-fill").disabled = !kit.checked("doc-fig-pages");
    });
    const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
    commands.register("insert-figures", open);
    commands.register("update-figures", update);
  }

  // The dialog binds on the first use of one of the commands (the editor window is then there).
  let installed = false;
  for (const cmd of ["insert-figures", "update-figures"]) {
    host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register(cmd, (env) => {
      if (!installed) {
        installed = true;
        install(env);
      }
      host.__EASYOFFICE_DOC_WORD_COMMANDS__.run(cmd, env);
    });
  }

  host.__EASYOFFICE_DOC_FIGURES__ = { captionParagraphs, collectCaptions, applyList, updateLists, optionsOf };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
