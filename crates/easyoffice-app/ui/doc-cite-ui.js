(function (host) {
  "use strict";

  // The dialogs of the citations (PD-457): 인용 삽입 (the sources of the document to cite, and 새 원본 추가…), 원본 만들기 (the form of one
  // source; the fields follow the source type), and 원본 관리자 (the list with 새로 만들기, 편집 and 삭제). The list and the writing of
  // the citations are `doc-cite.js`; the checks of a source are `doc-cite-model.js` (the engine's bounds), so a form that passes is a
  // list the save accepts. Reuse (구현 원칙): (2) the dialog kit of the sheet rule dialogs and the lists of the bookmark dialog's look;
  // (3) the form is plain DOM work.

  const M = () => host.__EASYOFFICE_DOC_CITE_MODEL__;
  const C = () => host.__EASYOFFICE_DOC_CITE__;
  const MSG_NO_PLACE = "본문에서 삽입할 위치를 먼저 선택하세요";
  const MSG_TAG = "태그 이름은 글자·숫자·밑줄·하이픈 40자 이하여야 합니다";
  const MSG_TAG_TAKEN = "이미 있는 태그 이름입니다";
  const MSG_EMPTY = "저자나 제목을 입력하세요";
  const MSG_LONG = "항목은 512자 이하여야 합니다";
  const MSG_FULL = "원본은 500개까지 넣을 수 있습니다";

  function paintList(document, id, items, selected, onPick) {
    document.getElementById(id).replaceChildren(
      ...items.map((item) => {
        const li = document.createElement("li");
        li.textContent = item.label;
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", item.value === selected ? "true" : "false");
        li.addEventListener("click", () => onPick(item.value));
        return li;
      })
    );
  }

  // One line of a source in a list: `김철수, 2020, 책 이름`.
  const labelOf = (source) => [M().authorsToText(source), source.fields.Year, source.fields.Title].filter(Boolean).join(", ") || source.tag;

  // `state` is what the dialogs share: the window (`env`), the picked tag, the source the form edits (`null`: a new one) and what to do
  // with the tag of a source once it is saved.
  function install(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const byId = (id) => document.getElementById(id);
    const state = { env: env0, picked: "", editing: null, afterSave: null, place: null };
    const listOf = () => C().listOf(state.env.editor);
    const sourceOfPicked = () => listOf().sources.find((s) => s.tag === state.picked) ?? null;
    const paint = (id) => {
      const items = [...listOf().sources].sort((a, b) => labelOf(a).localeCompare(labelOf(b), "ko")).map((s) => ({ label: labelOf(s), value: s.tag }));
      paintList(document, id, items, state.picked, (tag) => ((state.picked = tag), paint(id)));
    };

    // ---- 원본 만들기

    // A typed value with each run of white space (a pasted tab or line break) as one space: the engine refuses control characters.
    const typed = (id) => kit.val(id).replaceAll(/\s+/g, " ").trim();
    const typedFields = () => Object.fromEntries(M().typeOf(kit.val("doc-src-type")).fields.map((name) => [name, typed("doc-src-f-" + name)]));

    // The fields the form shows for a type, the values already typed kept.
    function paintFields(values) {
      const rows = M().typeOf(kit.val("doc-src-type")).fields.map((name) => {
        const row = document.createElement("div");
        row.className = "dialog-row";
        const label = document.createElement("label");
        label.className = "dialog-label";
        label.htmlFor = "doc-src-f-" + name;
        label.textContent = M().FIELD_LABELS[name];
        const input = document.createElement("input");
        Object.assign(input, { id: "doc-src-f-" + name, className: "dialog-text-input", type: "text", value: values[name] ?? "" });
        input.setAttribute("autocomplete", "off");
        row.appendChild(label);
        row.appendChild(input);
        return row;
      });
      byId("doc-src-fields").replaceChildren(...rows);
    }

    function openForm(source) {
      state.editing = source;
      byId("doc-src-type").replaceChildren(...M().TYPES.map((t) => Object.assign(document.createElement("option"), { value: t.id, textContent: t.label })));
      kit.setSelect("doc-src-type", source?.type ?? "Book");
      kit.setVal("doc-src-authors", source ? M().authorsToText(source) : "");
      kit.setVal("doc-src-tag", source?.tag ?? "");
      paintFields(source?.fields ?? {});
      kit.note("doc-src-status", "");
      kit.openDialog("doc-source-dialog");
    }

    // The source of the form as the model keeps it, or `{ error }` (the message keeps the form open).
    function sourceOfForm(list) {
      const fields = Object.fromEntries(Object.entries(typedFields()).filter(([, value]) => value));
      const authors = M().authorsFromText(typed("doc-src-authors"));
      if (!fields.Title && authors.length === 0) return { error: MSG_EMPTY };
      if (Object.values(fields).some((v) => Array.from(v).length > M().MAX_FIELD_CHARS)) return { error: MSG_LONG };
      const others = new Set(list.sources.filter((s) => s.tag !== state.editing?.tag).map((s) => s.tag));
      const draft = { tag: "", type: kit.val("doc-src-type"), authors, fields };
      if (authors.length === 0 && typed("doc-src-authors")) draft.corporate = typed("doc-src-authors");
      draft.tag = typed("doc-src-tag") || M().makeTag(draft, others);
      if (!M().isTag(draft.tag)) return { error: MSG_TAG };
      if (others.has(draft.tag)) return { error: MSG_TAG_TAKEN };
      if (!state.editing && list.sources.length >= M().MAX_SOURCES) return { error: MSG_FULL };
      const source = M().cleanSource(draft);
      return source ? { source } : { error: MSG_LONG };
    }

    function saveForm() {
      const list = listOf();
      const { source, error } = sourceOfForm(list);
      if (error) return kit.note("doc-src-status", error);
      const editing = state.editing;
      state.env.runs.withUndo(() => {
        const sources = editing ? list.sources.map((s) => (s.tag === editing.tag ? source : s)) : [...list.sources, source];
        C().storeAndRefresh(state.env.editor, { ...list, sources }, editing && editing.tag !== source.tag ? { from: editing.tag, to: source.tag } : null);
        return { changed: true };
      });
      state.picked = source.tag;
      kit.closeDialog("doc-source-dialog");
      const done = state.afterSave;
      state.afterSave = null;
      done?.(source.tag);
      paint("doc-sources-list");
      paint("doc-cite-list");
    }

    function removePicked() {
      const list = listOf();
      if (!sourceOfPicked()) return;
      state.env.runs.withUndo(() => {
        C().storeAndRefresh(state.env.editor, { ...list, sources: list.sources.filter((s) => s.tag !== state.picked) }, null);
        return { changed: true };
      });
      state.picked = "";
      paint("doc-sources-list");
    }

    // ---- the buttons and the commands

    const on = (id, handler) => byId(id)?.addEventListener("click", handler);
    on("btn-doc-src-ok", saveForm);
    byId("doc-src-type")?.addEventListener("change", () => paintFields(typedFields()));
    on("btn-doc-cite-new", () => {
      state.afterSave = (tag) => C().insertCitation(state.env, tag, state.place);
      kit.closeDialog("doc-cite-dialog");
      openForm(null);
    });
    on("btn-doc-cite-ok", () => {
      if (!sourceOfPicked()) return kit.note("doc-cite-status", "삽입할 원본을 선택하세요");
      if (C().insertCitation(state.env, state.picked, state.place)) kit.closeDialog("doc-cite-dialog");
    });
    on("btn-doc-sources-new", () => {
      state.afterSave = null;
      openForm(null);
    });
    on("btn-doc-sources-edit", () => {
      const source = sourceOfPicked();
      if (!source) return kit.note("doc-sources-status", "편집할 원본을 선택하세요");
      state.afterSave = null;
      openForm(source);
    });
    on("btn-doc-sources-delete", removePicked);

    const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
    commands.register("insert-citation", (e) => {
      state.env = e;
      state.picked = "";
      const range = e.runs.currentRange();
      if (!e.editor.contains(range?.endContainer ?? null)) {
        const feedback = e.document.getElementById("status-command-feedback");
        if (feedback) feedback.textContent = MSG_NO_PLACE;
        return;
      }
      // The place is kept: a closed dialog can leave the caret elsewhere (in a real window it goes back to the start of the text).
      state.place = range.cloneRange?.() ?? range;
      paint("doc-cite-list");
      kit.note("doc-cite-status", "");
      kit.openDialog("doc-cite-dialog");
    });
    commands.register("cite-manage", (e) => {
      state.env = e;
      state.picked = "";
      paint("doc-sources-list");
      kit.note("doc-sources-status", "");
      kit.openDialog("doc-sources-dialog");
    });
  }

  host.__EASYOFFICE_DOC_CITE_UI__ = { install };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
