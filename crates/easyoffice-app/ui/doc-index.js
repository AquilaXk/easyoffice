(function (host) {
  "use strict";

  // 항목 표시, 색인 삽입 and 색인 업데이트 of the word processor window: an entry mark is the inline field `XE "항목"` (a
  // `항목:하위 항목` text makes a second level) with no result; the index is the block of the marks sorted by Korean rules,
  // grouped under a letter line (the first consonant of a Korean entry, the letter of a Latin one) with the pages the marks
  // are on, saved as the field `INDEX \e "<tab>" \h "A" \c "<columns>" \z "1042"` (ECMA-376-1 17.16.5.30 and 17.16.5.76; the
  // engine's `RichTocSource::Index`). Reuse (구현 원칙): (1) `Intl.Collator` of the platform sorts; no library does the rest;
  // (2) the field insertion, the dialog kit, the block and the page layer are the word window's (`doc-word-fields.js`,
  // `doc-gen-list.js`, `doc-pages.js`); (3) the grouping and the lines are plain code. One pass reads the marks and one sort
  // orders the entries; a page is a lookup in the page layer's table.

  const G = () => host.__EASYOFFICE_DOC_GEN_LIST__;
  const F = () => host.__EASYOFFICE_DOC_WORD_FIELDS__;
  const MARK_SELECTOR = '[data-eo-field-code^="XE"]';
  const LEVEL_SEPARATOR = ":";
  // The engine keeps an instruction of at most 256 bytes: `XE ""` and the text.
  const MAX_TEXT_BYTES = 240;
  const MAX_SELECTION_CHARS = 80;
  const MAIN_ROLE = 1;
  const SUB_ROLE = 2;
  const LETTER_ROLE = 10;
  const SYMBOL_GROUP = "기호";
  const CHOSEONG = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
  const PLAIN_CONSONANT = { ㄲ: "ㄱ", ㄸ: "ㄷ", ㅃ: "ㅂ", ㅆ: "ㅅ", ㅉ: "ㅈ" };
  const HANGUL_FIRST = 0xac00;
  const HANGUL_LAST = 0xd7a3;
  const HANGUL_PER_CHOSEONG = 588;
  const MSG_NO_MARKS = "색인 항목 없음";
  const MSG_TOO_MANY = "색인 항목 수 초과";
  const MSG_NO_INDEX = "색인 없음";
  const MSG_EMPTY = "주 항목을 입력하세요";
  const MSG_LONG = "항목이 너무 깁니다";
  const MSG_COLON = "주 항목과 하위 항목에는 콜론(:)을 쓸 수 없습니다";
  const MSG_NO_PLACE = "본문에서 삽입할 위치를 먼저 선택하세요";

  const bytes = (text) => new TextEncoder().encode(text).length;
  const clean = (text) => String(text ?? "").replaceAll(/\s+/g, " ").replaceAll('"', "'").trim();
  const inBody = (el) => !el.closest("[data-eo-notes], [data-eo-comments], [data-eo-hf], nav.eo-doc-toc");

  // The text of a selection: the slice of a text node when it is inside one, else what the range reports.
  const selectedText = (range) =>
    range.startContainer === range.endContainer && range.startContainer.nodeType === 3
      ? String(range.startContainer.data).slice(range.startOffset, range.endOffset)
      : String(range.toString());

  // The group an entry stands under: the first consonant of a Korean syllable (the double ones with the plain one), the capital of
  // a Latin letter, else the symbols.
  function groupOf(term) {
    const first = term.codePointAt(0) ?? 0;
    if (first >= HANGUL_FIRST && first <= HANGUL_LAST) {
      const consonant = CHOSEONG[Math.floor((first - HANGUL_FIRST) / HANGUL_PER_CHOSEONG)];
      return PLAIN_CONSONANT[consonant] ?? consonant;
    }
    const char = String.fromCodePoint(first);
    if (PLAIN_CONSONANT[char] || CHOSEONG.includes(char)) return PLAIN_CONSONANT[char] ?? char;
    return /^[A-Za-z]$/.test(char) ? char.toUpperCase() : SYMBOL_GROUP;
  }

  // The instruction text of a mark: `main` or `main:sub`, or `{ error }` (fail-closed: what the engine would refuse is refused here).
  function markCode(main, sub) {
    const first = clean(main);
    const second = clean(sub);
    if (!first) return { error: MSG_EMPTY };
    if (first.includes(LEVEL_SEPARATOR) || second.includes(LEVEL_SEPARATOR)) return { error: MSG_COLON };
    // A backslash is the escape of the instruction (`\\` is one), so it is doubled to come back as typed.
    const text = (second ? first + LEVEL_SEPARATOR + second : first).replaceAll("\\", "\\\\");
    return bytes(text) > MAX_TEXT_BYTES ? { error: MSG_LONG } : { code: `XE "${text}"` };
  }

  // The marks of the body in document order as `{ span, main, sub }`, or `{ error }`.
  function collectMarks(root) {
    const marks = [];
    for (const span of root.querySelectorAll(MARK_SELECTOR)) {
      const text = G().markText(span.dataset.eoFieldCode);
      if (text === null || !inBody(span)) continue;
      if (marks.length >= G().MAX_ENTRIES) return { error: MSG_TOO_MANY };
      const [main, sub] = text.split(LEVEL_SEPARATOR, 2);
      if (main.trim()) marks.push({ span, main: main.trim(), sub: (sub ?? "").trim() });
    }
    return marks.length === 0 ? { error: MSG_NO_MARKS } : { marks };
  }

  // One pass over the marks: `main` to its own pages and its sub entries' (`Set`s of page numbers; a page the layer does not know is left out).
  function entriesOf(marks) {
    const entries = new Map();
    for (const { span, main, sub } of marks) {
      const page = G().pageOf(span);
      let entry = entries.get(main);
      if (!entry) entries.set(main, (entry = { pages: new Set(), subs: new Map() }));
      let pages = entry.pages;
      if (sub) {
        if (!entry.subs.has(sub)) entry.subs.set(sub, new Set());
        pages = entry.subs.get(sub);
      }
      if (page !== undefined) pages.add(page);
    }
    return entries;
  }

  const pagesText = (pages) => Array.from(pages).sort((a, b) => a - b).join(", ");

  // The lines of the index as `{ role, text }`: a letter line, then its entries (an entry and under it its sub entries).
  function linesOf(entries, rightAlign) {
    const collator = new Intl.Collator("ko");
    const line = (term, pages) => {
      const shown = pagesText(pages);
      return shown ? term + (rightAlign ? "\t" : ", ") + shown : term;
    };
    const lines = [];
    let group = "";
    for (const main of Array.from(entries.keys()).sort(collator.compare)) {
      const letter = groupOf(main);
      if (letter !== group) {
        group = letter;
        lines.push({ role: LETTER_ROLE, text: group });
      }
      const entry = entries.get(main);
      lines.push({ role: MAIN_ROLE, text: line(main, entry.pages) });
      for (const sub of Array.from(entry.subs.keys()).sort(collator.compare)) lines.push({ role: SUB_ROLE, text: line(sub, entry.subs.get(sub)) });
    }
    return lines;
  }

  function render(nav, marks, options) {
    const document = nav.ownerDocument;
    const paragraphs = linesOf(entriesOf(marks), options.rightAlign).map(({ role, text }) => {
      const p = document.createElement("p");
      p.dataset.eoToc = String(role);
      if (options.rightAlign && role !== LETTER_ROLE) p.dataset.eoTabs = G().rightTabStop();
      p.textContent = text;
      return p;
    });
    nav.replaceChildren(...paragraphs);
  }

  // Puts the index in place of `old`, or before the block the caret is in. `{ count, nav }` or `{ error }`.
  function applyIndex(root, options, { old = null, range = null } = {}) {
    const collected = collectMarks(root);
    if (collected.error) return { error: collected.error };
    const nav = G().createBlock(root.ownerDocument, G().encodeIndex(options.columns, options.rightAlign), old);
    render(nav, collected.marks, options);
    G().place(root, nav, old, range);
    G().settle(
      () => collected.marks.map((m) => G().pageOf(m.span)),
      () => render(nav, collected.marks, options)
    );
    return { count: nav.childElementCount, nav };
  }

  // 색인 업데이트: every index of the document is made again with its own columns and alignment; `{ count, error }`.
  function updateIndexes(root) {
    const indexes = G().blocksOf(root, "index");
    let count = 0;
    let error = indexes.length === 0 ? MSG_NO_INDEX : "";
    for (const old of indexes) {
      const source = G().sourceOf(old.dataset.eoTocSource);
      const result = applyIndex(root, { columns: source.columns, rightAlign: source.rightAlign }, { old });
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
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);

    function openMark(e) {
      env = e;
      const range = e.runs.currentRange();
      const selected = range && !range.collapsed ? clean(selectedText(range)).slice(0, MAX_SELECTION_CHARS) : "";
      kit.setVal("doc-xe-main", selected.includes(LEVEL_SEPARATOR) ? "" : selected);
      kit.setVal("doc-xe-sub", "");
      kit.note("doc-xe-status", "");
      kit.openDialog("doc-xe-dialog");
    }

    // 표시: the mark goes in after the selection (the field insertion of `doc-word-fields.js`).
    function mark() {
      const made = markCode(kit.val("doc-xe-main"), kit.val("doc-xe-sub"));
      if (made.error) return kit.note("doc-xe-status", made.error);
      const field = F().insertField(env, made.code, "");
      if (!field) return kit.note("doc-xe-status", MSG_NO_PLACE);
      kit.closeDialog("doc-xe-dialog");
      feedback(env, "색인 항목 표시 완료");
    }

    function openIndex(e) {
      env = e;
      const first = G().blocksOf(e.editor, "index")[0];
      const source = first ? G().sourceOf(first.dataset.eoTocSource) : { columns: 1, rightAlign: true };
      kit.setSelect("doc-idx-cols", String(source.columns));
      kit.setChecked("doc-idx-right", source.rightAlign);
      kit.note("doc-idx-status", "");
      kit.openDialog("doc-index-dialog");
    }

    // 확인: a document without marks keeps the dialog open with the reason.
    function insertIndex() {
      const options = { columns: Number(kit.val("doc-idx-cols")) || 1, rightAlign: kit.checked("doc-idx-right") };
      const old = G().blocksOf(env.editor, "index")[0] ?? null;
      const range = env.runs.currentRange();
      let result = null;
      env.runs.withUndo(() => {
        result = applyIndex(env.editor, options, { old, range });
        return { changed: !result.error };
      });
      if (result.error) return kit.note("doc-idx-status", result.error);
      kit.closeDialog("doc-index-dialog");
      feedback(env, "색인 " + result.count + "줄");
    }

    function update(e) {
      env = e;
      let result = null;
      env.runs.withUndo(() => {
        result = updateIndexes(env.editor);
        return { changed: result.count > 0 };
      });
      feedback(env, result.error || "색인 업데이트 완료");
    }

    document.getElementById("btn-doc-xe-mark")?.addEventListener("click", mark);
    document.getElementById("btn-doc-idx-ok")?.addEventListener("click", insertIndex);
    const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
    commands.register("index-mark", openMark);
    commands.register("index-insert", openIndex);
    commands.register("index-update", update);
  }

  // The dialogs bind on the first use of one of the commands (the editor window is then there).
  let installed = false;
  for (const cmd of ["index-mark", "index-insert", "index-update"]) {
    host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register(cmd, (env) => {
      if (!installed) {
        installed = true;
        install(env);
      }
      host.__EASYOFFICE_DOC_WORD_COMMANDS__.run(cmd, env);
    });
  }

  host.__EASYOFFICE_DOC_INDEX__ = { groupOf, markCode, collectMarks, entriesOf, linesOf, applyIndex, updateIndexes };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
