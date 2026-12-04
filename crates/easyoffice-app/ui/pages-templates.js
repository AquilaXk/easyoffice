(function (host) {
  "use strict";

  // 파일 > 템플릿으로 별도 저장 of the Pages window: 템플릿 선택 화면에 추가 keeps the document's headings, paragraphs and tables
  // as a template of the gallery of `doc-templates.js` (category 나의 템플릿), and 저장 runs the save-as of the window. A template
  // is the same list of blocks the built-in ones are (text of headings, paragraphs and table cells; no run formats and no
  // pictures). The store is the browser storage of the app: a per-user convenience that can come back empty, so every read and
  // write is guarded, and what is read back is untrusted and checked block by block before the gallery takes it.
  // Reuse (구현 원칙 3단계): (1) no library keeps document templates in this DOM; (2) the template gallery, the dialog kit and the
  // save-as command are used as they are; (3) the block extraction and the store are new.

  const STORE_KEY = "easyoffice.pages.templates.v1";
  const MAX_TEMPLATES = 20;
  const MAX_NAME_CHARS = 64;
  const MAX_BLOCKS = 300;
  const MAX_TEXT_CHARS = 4000;
  const MAX_ROWS = 60;
  const MAX_CELLS = 16;
  const MAX_CELL_CHARS = 500;
  const MAX_STORE_CHARS = 512 * 1024;
  const TEXT_TAGS = new Set(["h1", "h2", "h3", "p"]);
  const CATEGORY = "나의 템플릿";

  const isText = (value, max) => typeof value === "string" && value.length <= max;

  function validBlock(blk) {
    if (!blk || typeof blk !== "object") return false;
    if (blk.tag === "table") {
      return Array.isArray(blk.rows) && blk.rows.length > 0 && blk.rows.length <= MAX_ROWS &&
        blk.rows.every((row) => Array.isArray(row) && row.length > 0 && row.length <= MAX_CELLS && row.every((cell) => isText(cell, MAX_CELL_CHARS)));
    }
    return TEXT_TAGS.has(blk.tag) && isText(blk.text, MAX_TEXT_CHARS);
  }

  const validTemplate = (tpl) =>
    Boolean(tpl) && isText(tpl.id, 32) && isText(tpl.name, MAX_NAME_CHARS) && tpl.name.trim() !== "" &&
    Array.isArray(tpl.blocks) && tpl.blocks.length > 0 && tpl.blocks.length <= MAX_BLOCKS && tpl.blocks.every(validBlock);

  function readStore() {
    try {
      const raw = host.localStorage?.getItem(STORE_KEY);
      const parsed = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed.filter(validTemplate).slice(0, MAX_TEMPLATES) : [];
    } catch {
      return [];
    }
  }

  function writeStore(templates) {
    const text = JSON.stringify(templates);
    if (text.length > MAX_STORE_CHARS) return false;
    try {
      host.localStorage.setItem(STORE_KEY, text);
      return true;
    } catch {
      return false;
    }
  }

  // The gallery's entries: the same shape as its built-in templates.
  const list = () => readStore().map((tpl) => ({ id: "user:" + tpl.id, name: tpl.name, category: CATEGORY, blocks: tpl.blocks }));

  // The blocks of the editor body, or an error when the document is past what a template holds (nothing is cut off silently).
  function extractBlocks(editor) {
    const isMeta = host.__EASYOFFICE_DOC_PAGE_META__?.isTrailingMetaNode ?? (() => false);
    const blocks = [];
    for (const el of editor.children) {
      if (isMeta(el)) continue;
      const tag = String(el.tagName || "").toLowerCase();
      if (tag === "table") {
        const rows = Array.from(el.querySelectorAll("tr"), (tr) => Array.from(tr.querySelectorAll("td, th"), (cell) => String(cell.textContent ?? "")));
        const block = { tag: "table", rows };
        if (!validBlock(block)) return { error: "표가 템플릿에 담을 수 있는 크기(" + MAX_ROWS + "행, " + MAX_CELLS + "열)를 넘습니다" };
        blocks.push(block);
        continue;
      }
      const text = String(el.textContent ?? "");
      const heading = /^h[1-6]$/.test(tag) ? "h" + Math.min(3, Number(tag[1])) : "p";
      if (!validBlock({ tag: heading, text })) return { error: "문단 하나가 템플릿에 담을 수 있는 길이(" + MAX_TEXT_CHARS + "자)를 넘습니다" };
      blocks.push({ tag: heading, text });
    }
    if (blocks.length === 0 || blocks.length > MAX_BLOCKS) return { error: "템플릿에 담을 수 있는 블록은 1개 이상 " + MAX_BLOCKS + "개 이하입니다" };
    return { blocks };
  }

  function addTemplate(name, editor) {
    const title = String(name ?? "").trim();
    if (title === "" || title.length > MAX_NAME_CHARS) return { error: "템플릿 이름은 1자 이상 " + MAX_NAME_CHARS + "자 이하로 입력하세요" };
    const stored = readStore();
    if (stored.length >= MAX_TEMPLATES) return { error: "템플릿은 " + MAX_TEMPLATES + "개까지 둘 수 있습니다" };
    if (stored.some((tpl) => tpl.name === title)) return { error: "같은 이름의 템플릿이 있습니다" };
    const extracted = extractBlocks(editor);
    if (extracted.error) return extracted;
    const id = Date.now().toString(36) + stored.length;
    if (!writeStore([...stored, { id, name: title, blocks: extracted.blocks }])) return { error: "템플릿을 저장하지 못했습니다" };
    return { ok: true };
  }

  function bind(env) {
    const doc = env.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    const status = (text) => {
      const el = doc.getElementById("pages-template-status");
      if (el) el.textContent = text;
    };
    doc.getElementById("btn-pages-template-add")?.addEventListener("click", () => {
      const done = addTemplate(doc.getElementById("pages-template-name")?.value, env.editor);
      if (done.error) return status(done.error);
      kit.closeDialog("pages-template-dialog");
      const fb = doc.getElementById("status-command-feedback");
      if (fb) fb.textContent = "템플릿 선택 화면에 추가 완료 (글과 표 글자만 담김)";
    });
    doc.getElementById("btn-pages-template-file")?.addEventListener("click", () => {
      kit.closeDialog("pages-template-dialog");
      doc.querySelector('[data-studio-menu-cmd="studio-save-as"]')?.click?.();
    });
    doc.getElementById("pages-template-dialog")?.querySelectorAll("[data-dialog-close]")?.forEach((b) =>
      b.addEventListener("click", () => kit.closeDialog("pages-template-dialog"))
    );
    return kit;
  }

  let kit = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("pages-template-save", (env) => {
    kit ??= bind(env);
    const name = env.document.getElementById("pages-template-name");
    if (name) name.value = "";
    const el = env.document.getElementById("pages-template-status");
    if (el) el.textContent = "";
    kit.openDialog("pages-template-dialog");
    name?.focus?.();
  });

  host.__EASYOFFICE_PAGES_TEMPLATES__ = { list, addTemplate, extractBlocks, validTemplate, STORE_KEY, MAX_TEMPLATES };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
