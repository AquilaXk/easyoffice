(function (host) {
  "use strict";

  // What the 그림 목차 (`doc-figures.js`) and the 색인 (`doc-index.js`) share: the block a field of the file generates is a
  // `nav.eo-doc-toc` of the table of contents' container class (so the page layer, the print and the copilot treat it the
  // same) that names its source in `data-eo-toc-source` (`captions:그림` or `index:2:1`, the engine's `tocSource`), the page
  // of an element from the page layout, where a block goes, and the passes that settle the page numbers after the block has
  // pushed the text on. Reuse (구현 원칙 2단계): `doc-toc.js` holds the same steps for the headings; they work on its own
  // heading list, so the three generated blocks share this part and not that file.

  const SOURCE_ATTR = "data-eo-toc-source";
  const SOURCE_RE = /^(?:captions:([^"\p{Cc}]{1,40})|index:([1-4]):([01]))$/u;
  // Most entries one generated block holds (fail-closed: a document over it keeps its block as it was).
  const MAX_ENTRIES = 5000;
  const MAX_PAGE_PASSES = 3;
  // The text width of an A4 page with the 2 cm margins in twips: where the page numbers of an index sit (as the engine's).
  const RIGHT_TAB_TWIPS = 9026;

  // The source a block names, as the payload keeps it: `{ kind: "captions", label }`, `{ kind: "index", columns, rightAlign }`
  // or null.
  function sourceOf(attr) {
    const m = SOURCE_RE.exec(String(attr ?? ""));
    if (!m) return null;
    return m[1] === undefined ? { kind: "index", columns: Number(m[2]), rightAlign: m[3] === "1" } : { kind: "captions", label: m[1] };
  }

  const encodeCaptions = (label) => "captions:" + label;
  const encodeIndex = (columns, rightAlign) => "index:" + columns + ":" + (rightAlign ? 1 : 0);

  const blocksOf = (root, prefix) => Array.from(root.querySelectorAll("nav.eo-doc-toc[" + SOURCE_ATTR + "^='" + prefix + ":']"));

  function createBlock(document, encoded) {
    const nav = document.createElement("nav");
    nav.className = "eo-doc-toc";
    nav.dataset.docToc = "true";
    nav.dataset.eoTocSource = encoded;
    nav.setAttribute("contenteditable", "false");
    return nav;
  }

  // The page of an element from the page layout of the editor (`doc-pages.js`), measured now; undefined when the layout is
  // off (the manuscript grid) or has no pages, so an entry then shows no number.
  function pageOf(el) {
    const api = host.__EASYOFFICE_DOC_PAGES__;
    return api?.isActive?.() && api.pageCount() >= 1 ? api.pageOf(el) : undefined;
  }

  const measure = () => host.__EASYOFFICE_DOC_PAGES__?.layoutNow?.();

  // The block child of `root` that holds the range, or the first child.
  function insertionPoint(root, range) {
    let node = range?.startContainer ?? null;
    while (node && node.parentNode !== root) node = node.parentNode;
    return node ?? root.firstChild;
  }

  // Puts `block` in place of `old`, or before the block the caret is in.
  function place(root, block, old, range) {
    if (old) {
      old.parentNode.insertBefore(block, old);
      old.remove();
    } else {
      root.insertBefore(block, insertionPoint(root, range));
    }
  }

  // Runs `measureAll` and `show` again with the block in place until the numbers stop changing (at most MAX_PAGE_PASSES
  // times): the block itself can push its source to a later page.
  function settle(measureAll, show) {
    let before = null;
    for (let pass = 0; pass < MAX_PAGE_PASSES; pass += 1) {
      measure();
      const now = measureAll();
      const key = JSON.stringify(now);
      if (key === before) return;
      show(now);
      before = key;
    }
  }

  // The tab stop of the entries of an index that puts the page numbers at the right margin (`doc-word-tabs.js`).
  const rightTabStop = () => RIGHT_TAB_TWIPS + ":right:dot";

  // ---- open: the decoded blocks of a generated block as editor specs (`file-open.js`)

  const TOC_TARGET_RE = /^#_Toc([1-9]\d{0,9})$/;
  const encodeSource = (source) => (source?.kind === "captions" ? encodeCaptions(source.label) : source?.kind === "index" ? encodeIndex(source.columns, source.rightAlign) : "");

  // The block a paragraph belongs to, so a table of figures right after an index stays two blocks.
  const sourceKey = (block) => encodeSource(block.tocSource);

  // The container of an opened block; `elSpec(tag, children, style, attrs)` is the opener's own.
  function navSpec(block, elSpec) {
    const attrs = { class: "eo-doc-toc", "data-doc-toc": "true", contenteditable: "false" };
    if (sourceKey(block)) attrs["data-eo-toc-source"] = sourceKey(block);
    return elSpec("nav", [], {}, attrs);
  }

  // One paragraph of an opened block: the title or the letter line as text, an entry as a link to its target (the
  // headings' and the captions') or, in an index, as plain text with the right tab stop when its pages sit at the margin.
  function entrySpec(block, inline, elSpec) {
    const isIndex = block.tocSource?.kind === "index";
    const linked = block.toc >= 1 && block.toc <= 9 && !isIndex;
    const target = TOC_TARGET_RE.exec(block.runs?.find((r) => TOC_TARGET_RE.test(r.link))?.link ?? "")?.[1];
    const p = elSpec("p", linked ? [elSpec("a", inline, {}, { href: target ? "#eo-h-" + target : "#" })] : inline);
    p.data.eoToc = String(block.toc);
    if (Number.isInteger(block.tocPage) && block.tocPage > 0) {
      p.data.eoTocPage = String(block.tocPage);
      p.data.eoTocDots = String(block.tocDots === true);
    }
    if (isIndex && block.tocSource.rightAlign && block.toc >= 1 && block.toc <= 9) p.data.eoTabs = rightTabStop();
    return p;
  }

  // ---- save: the editor's block to the payload (`save-payload.js`)

  // The empty run an entry mark (`XE`) stands for, or null for a field that is not one.
  function markRun(node) {
    const code = node.dataset?.eoFieldCode;
    return typeof code === "string" && /^XE\s+"[^"]*"$/.test(code.trim()) && host.__EASYOFFICE_DOC_WORD_MODEL__?.isFieldCode(code) ? { text: "", fieldCode: code.trim(), _keepEmpty: true } : null;
  }

  host.__EASYOFFICE_DOC_GEN_LIST__ = {
    MAX_ENTRIES, SOURCE_ATTR, sourceOf, encodeCaptions, encodeIndex, blocksOf, createBlock, pageOf, insertionPoint, place, settle, rightTabStop,
    sourceKey, navSpec, entrySpec, markRun,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
