(function (host) {
  "use strict";

  // What a document carries beside its blocks in the structured save payload (moved out of `save-payload.js`): the
  // defaults of an opened file (PD-363), the footnotes, endnotes and comments (PD-252), and the Word-style document
  // settings of PD-395 (properties, line numbers, watermark). They ride on the editor root as data: `eoDefaults` and
  // `eoTrackChanges` since PD-363, `eoWordMeta` (one JSON string) since PD-395.

  const MAX_ANNOTATION_ITEMS = 2048;

  // The document defaults of an opened DOCX, ODT or RTF (PD-363) ride on the editor root as one JSON string (`eoDefaults`)
  // from open to save. Both ends keep only the known keys: integers, and names of at most 256 characters.
  const DEFAULT_INTEGERS = ["sizeHalfPoints", "spaceBeforeTwips", "spaceAfterTwips", "line240ths", "tabStopTwips"];
  function packDocDefaults(raw) {
    if (!raw || typeof raw !== "object" || !DEFAULT_INTEGERS.every((k) => Number.isSafeInteger(raw[k]))) return "";
    const out = Object.fromEntries(DEFAULT_INTEGERS.map((k) => [k, raw[k]]));
    for (const k of ["font", "eastAsianFont", "alignment"]) if (typeof raw[k] === "string" && raw[k].length <= 256) out[k] = raw[k];
    return JSON.stringify(out);
  }
  function unpackDocDefaults(text) {
    try {
      const packed = packDocDefaults(JSON.parse(text));
      return packed ? JSON.parse(packed) : null;
    } catch {
      return null;
    }
  }

  // ---- the Word-style document settings (PD-395)

  const PROPERTY_KEYS = ["title", "author", "subject", "keywords", "comments"];
  const MAX_PROPERTY_CHARS = 1024;
  const MAX_WATERMARK_CHARS = 64;
  const MAX_LINE_NUMBER_VALUE = 31680;
  const MAX_HYPHEN_ZONE_TWIPS = 14400;
  const MAX_HYPHEN_LIMIT = 32767;
  const LINE_RESTARTS = ["newPage", "newSection", "continuous"];
  // PD-446: the page color and the page border. A side is `{ style, eighths, color, space }` as a paragraph border's (width
  // 2 to 96 eighths of a point, distance 0 to 31 pt, `color` "" for the automatic one); the engine checks them again.
  const BORDER_SIDES = ["top", "right", "bottom", "left"];
  const PAGE_BORDER_EFFECTS = ["none", "shadow", "threeD"];
  const HEX_COLOR = /^[0-9A-Fa-f]{6}$/;
  const STYLE_SETS = ["default", "simple", "modern", "formal", "shaded"];
  const PARA_SPACINGS = ["none", "compact", "tight", "open", "relaxed", "double"];
  const THEME_EFFECTS = ["office", "subtle", "moderate", "intense"];
  const EDIT_RESTRICTIONS = ["readOnly", "comments", "trackedChanges", "forms"];
  const SAFE_TOKEN_RE = /^[A-Za-z0-9+/=_-]+$/;
  const MAX_SECTION_SETUPS = 1001;
  const MAX_TWIPS = 31680;
  const BINDING_KINDS = ["single", "duplex", "top", "bookfold"];
  const cleanPageColor = (value) => (typeof value === "string" && HEX_COLOR.test(value) ? value.toUpperCase() : "");
  function cleanSectionSetups(raw) {
    if (!Array.isArray(raw) || raw.length === 0) return null;
    const out = [];
    const twip = (v, min) => Number.isInteger(v) && v >= min && v <= MAX_TWIPS;
    for (const item of raw.slice(0, MAX_SECTION_SETUPS)) {
      const sec = {};
      if (item && typeof item === "object") {
        if (item.paper && twip(item.paper.width, 1) && twip(item.paper.height, 1)) {
          sec.paper = { width: item.paper.width, height: item.paper.height };
        }
        const m = item.margins;
        if (m && twip(m.top, 0) && twip(m.bottom, 0) && twip(m.header, 0) && twip(m.footer, 0) && twip(m.left, 0) && twip(m.right, 0) && m.header <= m.top && m.footer <= m.bottom) {
          sec.margins = { top: m.top, bottom: m.bottom, header: m.header, footer: m.footer, left: m.left, right: m.right };
        }
        if (item.binding && BINDING_KINDS.includes(item.binding.kind) && twip(item.binding.gutter ?? 0, 0)) {
          sec.binding = { kind: item.binding.kind, gutter: item.binding.gutter ?? 0 };
        }
        if (Object.hasOwn(item, "pageBorder")) {
          if (item.pageBorder === null) sec.pageBorder = null;
          else {
            const b = cleanPageBorder(item.pageBorder);
            if (b) sec.pageBorder = b;
          }
        }
      }
      out.push(sec);
    }
    return out.some((s) => Object.keys(s).length > 0) ? out : null;
  }
  function sectionSetupsPayload(setups) {
    return setups.map((s) => {
      const entry = {};
      if (s.paper) entry.paper = s.paper;
      if (s.margins) entry.margins = s.margins;
      if (s.binding && (s.binding.kind !== "single" || s.binding.gutter > 0)) entry.binding = s.binding;
      if (Object.hasOwn(s, "pageBorder")) entry.pageBorder = s.pageBorder ? pageBorderPayload(s.pageBorder) : null;
      return entry;
    });
  }
  function sectionCountOf(editor) {
    if (!editor) return 1;
    let count = 1;
    for (const child of Array.from(editor.children || [])) {
      if (child.dataset?.eoSectionBreak) count += 1;
    }
    return count;
  }
  function sectionIndexOfCaret(editor) {
    if (!editor) return 0;
    const sel = editor.ownerDocument?.defaultView?.getSelection?.() ?? host.getSelection?.();
    let node = sel?.rangeCount > 0 ? sel.getRangeAt(0).startContainer : null;
    if (!node || !editor.contains(node)) return 0;
    while (node && node.parentNode !== editor) node = node.parentNode;
    if (!node) return 0;
    let idx = 0;
    for (const child of Array.from(editor.children || [])) {
      if (child === node) break;
      if (child.dataset?.eoSectionBreak) idx += 1;
    }
    return idx;
  }
  function cleanDocTheme(raw) {
    if (!raw || typeof raw !== "object") return null;
    const name = noControls(raw.name, false).trim().slice(0, 64);
    const majorFont = noControls(raw.majorFont, false).trim().slice(0, 128);
    const minorFont = noControls(raw.minorFont, false).trim().slice(0, 128);
    if (!name || !majorFont || !minorFont || !Array.isArray(raw.colors) || raw.colors.length !== 12) return null;
    const colors = [];
    for (const c of raw.colors) {
      const hex = cleanPageColor(String(c ?? "").replace(/^#/, ""));
      if (!hex) return null;
      colors.push(hex);
    }
    const out = { name, colors, majorFont, minorFont };
    if (STYLE_SETS.includes(raw.styleSet)) out.styleSet = raw.styleSet;
    if (PARA_SPACINGS.includes(raw.paraSpacing)) out.paraSpacing = raw.paraSpacing;
    if (THEME_EFFECTS.includes(raw.effect)) out.effect = raw.effect;
    return out;
  }
  function cleanDocProtection(raw) {
    if (!raw || typeof raw !== "object" || !EDIT_RESTRICTIONS.includes(raw.edit)) return null;
    const out = { edit: raw.edit, enforcement: raw.enforcement === true };
    if (typeof raw.passwordHash === "string" && raw.passwordHash.length > 0 && raw.passwordHash.length <= 128 && SAFE_TOKEN_RE.test(raw.passwordHash)) {
      out.passwordHash = raw.passwordHash;
      if (typeof raw.salt === "string" && raw.salt.length > 0 && raw.salt.length <= 64 && SAFE_TOKEN_RE.test(raw.salt)) out.salt = raw.salt;
    }
    return out;
  }
  function cleanPageBorder(raw) {
    if (!raw || typeof raw !== "object") return null;
    const styles = host.__EASYOFFICE_DOC_WORD_BLOCKS__?.BORDER_STYLES ?? ["single", "double", "dotted", "dashed"];
    const out = {};
    let any = false;
    for (const side of BORDER_SIDES) {
      const line = raw[side];
      if (!line || typeof line !== "object") continue;
      const color = line.color ? cleanPageColor(line.color) : "";
      const ok = styles.includes(line.style) && Number.isInteger(line.eighths) && line.eighths >= 2 && line.eighths <= 96
        && Number.isInteger(line.space) && line.space >= 0 && line.space <= 31 && (!line.color || color);
      if (!ok) continue;
      out[side] = { style: line.style, eighths: line.eighths, color, space: line.space };
      any = true;
    }
    if (!any) return null;
    out.fromText = raw.fromText === true;
    out.effect = PAGE_BORDER_EFFECTS.includes(raw.effect) ? raw.effect : "none";
    return out;
  }
  // The payload form of a clean border: the engine reads a missing `color` as the automatic one.
  function pageBorderPayload(border) {
    const out = { fromText: border.fromText, effect: border.effect };
    for (const side of BORDER_SIDES) {
      if (!border[side]) continue;
      const { style, eighths, color, space } = border[side];
      out[side] = color ? { style, eighths, color, space } : { style, eighths, space };
    }
    return out;
  }
  const noControls = (text, newline) => Array.from(String(text ?? "")).filter((c) => (c >= " " && c !== "\u007f") || (newline && c === "\n")).join("");

  // The settings of the editor root (`{ props, lineNumbers, watermark }`) as the editor keeps them, cleaned and bounded; the
  // engine checks them again.
  function readWordMeta(text) {
    let raw;
    try {
      raw = text ? JSON.parse(text) : null;
    } catch {
      raw = null;
    }
    const meta = {};
    if (!raw || typeof raw !== "object") return meta;
    const props = {};
    for (const key of PROPERTY_KEYS) {
      const value = noControls(raw.props?.[key], key === "comments").slice(0, MAX_PROPERTY_CHARS);
      if (value) props[key] = value;
    }
    if (Object.keys(props).length > 0) meta.props = props;
    const ln = raw.lineNumbers;
    const inRange = (v, min) => Number.isInteger(v) && v >= min && v <= MAX_LINE_NUMBER_VALUE;
    if (ln && inRange(ln.start, 0) && inRange(ln.countBy, 1) && inRange(ln.distance, 0) && LINE_RESTARTS.includes(ln.restart)) {
      meta.lineNumbers = { start: ln.start, countBy: ln.countBy, distance: ln.distance, restart: ln.restart };
    }
    const watermark = noControls(raw.watermark, false).trim().slice(0, MAX_WATERMARK_CHARS);
    if (watermark) meta.watermark = watermark;
    const hy = raw.hyphenation;
    if (hy && hy.auto === true) {
      const cleanHy = { auto: true, caps: hy.caps !== false };
      if (Number.isInteger(hy.zoneTwips) && hy.zoneTwips >= 1 && hy.zoneTwips <= MAX_HYPHEN_ZONE_TWIPS) {
        cleanHy.zoneTwips = hy.zoneTwips;
      }
      if (Number.isInteger(hy.limit) && hy.limit >= 1 && hy.limit <= MAX_HYPHEN_LIMIT) {
        cleanHy.limit = hy.limit;
      }
      meta.hyphenation = cleanHy;
    }
    const pageColor = cleanPageColor(raw.pageColor);
    if (pageColor) meta.pageColor = pageColor;
    const pageBorder = cleanPageBorder(raw.pageBorder);
    if (pageBorder) meta.pageBorder = pageBorder;
    // PD-401: the styles of the user and the look of the document's columns (`doc-word-blocks.js` checks them).
    const blocks = host.__EASYOFFICE_DOC_WORD_BLOCKS__;
    const styles = blocks?.cleanStyles(raw.styles) ?? [];
    if (styles.length > 0) meta.styles = styles;
    const cols = blocks?.cleanColumns(raw.columns);
    if (cols) meta.columns = cols;
    // PD-457: the sources of the citations and the style of the bibliography (`doc-cite-model.js` checks them).
    const bibliography = host.__EASYOFFICE_DOC_CITE_MODEL__?.clean(raw.bibliography);
    if (bibliography) meta.bibliography = bibliography;
    // PD-471: document theme (`word/theme/theme1.xml`) and edit restriction (`w:documentProtection`).
    const docTheme = cleanDocTheme(raw.docTheme);
    if (docTheme) meta.docTheme = docTheme;
    const docProtection = cleanDocProtection(raw.docProtection);
    if (docProtection) meta.docProtection = docProtection;
    const sectionSetups = cleanSectionSetups(raw.sectionSetups);
    if (sectionSetups) meta.sectionSetups = sectionSetups;
    return meta;
  }

  // The payload keys of the settings: `properties`, `lineNumbers`, `watermark`, `styles` and the look of the columns.
  function wordMetaPayload(text) {
    const meta = readWordMeta(text);
    const out = {};
    if (meta.props) out.properties = meta.props;
    if (meta.lineNumbers) out.lineNumbers = meta.lineNumbers;
    if (meta.watermark) out.watermark = meta.watermark;
    if (meta.hyphenation) out.hyphenation = meta.hyphenation;
    if (meta.pageColor) out.pageColor = meta.pageColor;
    if (meta.pageBorder) out.pageBorder = pageBorderPayload(meta.pageBorder);
    if (meta.sectionSetups) out.sectionSetups = sectionSetupsPayload(meta.sectionSetups);
    if (meta.styles) out.styles = meta.styles;
    if (meta.bibliography) out.bibliography = meta.bibliography;
    if (meta.docTheme) out.docTheme = meta.docTheme;
    if (meta.docProtection) out.docProtection = meta.docProtection;
    if (meta.columns) {
      out.docColumnGap = meta.columns.gap;
      if (meta.columns.sep) out.docColumnSeparator = true;
      if (meta.columns.narrow !== "none") out.docColumnNarrow = meta.columns.narrow;
    }
    return out;
  }

  // The settings the editor root keeps, as the one string `eoWordMeta` holds (empty when there is none).
  function packWordMeta(meta) {
    const packed = readWordMeta(JSON.stringify(meta ?? {}));
    return Object.keys(packed).length > 0 ? JSON.stringify(packed) : "";
  }

  // The settings of an opened file: the open answer's `properties`, `lineNumbers` and `watermark`. The title is a property of its own
  // only when it is not the file's name (a file is titled by its name unless its title says otherwise).
  function wordMetaOfOpen(res, fileName) {
    const stem = String(fileName ?? "").replace(/\.[^.\\/]+$/, "").trim();
    const title = String(res?.title ?? "").trim();
    const own = title && title !== stem && title !== "문서" ? { title } : {};
    const first = (res?.blocks ?? []).find((b) => b.type === "paragraph" && b.columns?.count >= 2);
    const columns = first && { gap: first.columns.gapTwips, sep: first.columnLook?.separator === true, narrow: first.columnLook?.narrow ?? "none" };
    return packWordMeta({ props: { ...res?.properties, ...own }, lineNumbers: res?.lineNumbers, watermark: res?.watermark, hyphenation: res?.hyphenation, pageColor: res?.pageColor, pageBorder: res?.pageBorder, sectionSetups: res?.sectionSetups, styles: res?.styles, columns, bibliography: res?.bibliography, docTheme: res?.docTheme, docProtection: res?.docProtection });
  }

  function collectDocAnnotations(root) {
    const out = {};
    if (!root) return out;
    if (root.dataset?.eoTrackChanges === "true") out.trackChanges = true;
    const defaults = unpackDocDefaults(root.dataset?.eoDefaults);
    if (defaults) out.docDefaults = defaults;
    Object.assign(out, wordMetaPayload(root.dataset?.eoWordMeta));
    const refKeys = new Set();
    const commentIds = new Set();
    const scanBody = (node) => {
      for (const child of node.childNodes || []) {
        if (child.nodeType !== 1) continue;
        const tag = (child.tagName || "").toUpperCase();
        const ds = child.dataset;
        if (tag === "FOOTER" || child.id === "hwp-manuscript-preview" || (ds && (ds.eoNotes !== undefined || ds.eoComments !== undefined || ds.eoHf !== undefined))) continue;
        if (tag === "SUP" && (ds?.eoNoteKind === "footnote" || ds?.eoNoteKind === "endnote")) {
          const id = Number(ds.eoNoteId);
          if (Number.isInteger(id) && id >= 1) refKeys.add(ds.eoNoteKind + ":" + id);
          continue;
        }
        if (ds?.eoCommentId !== undefined) {
          const cid = Number(ds.eoCommentId);
          if (Number.isInteger(cid) && cid >= 1) commentIds.add(cid);
        }
        scanBody(child);
      }
    };
    scanBody(root);
    const notes = [];
    for (const kind of ["footnote", "endnote"]) {
      for (const sec of Array.from(root.children || [])) {
        if (sec.dataset?.eoNotes !== kind) continue;
        for (const item of Array.from(sec.children || [])) {
          if (notes.length >= MAX_ANNOTATION_ITEMS) break;
          if (!item.classList?.contains("eo-doc-note-item")) continue;
          const id = Number(item.dataset?.eoNoteId);
          if (!Number.isInteger(id) || id < 1 || !refKeys.has(kind + ":" + id)) continue;
          const bodies = item.querySelectorAll ? Array.from(item.querySelectorAll(".eo-doc-note-body")) : [];
          const text = (bodies.length > 0 ? bodies.map((b) => String(b.textContent || "")).join("\n") : String(item.textContent || "")).slice(0, 65536);
          notes.push({ id, kind, text });
        }
      }
    }
    if (notes.length > 0) out.notes = notes;
    const comments = [];
    for (const sec of Array.from(root.children || [])) {
      if (sec.dataset?.eoComments === undefined) continue;
      for (const art of Array.from(sec.children || [])) {
        if (comments.length >= MAX_ANNOTATION_ITEMS) break;
        const id = Number(art.dataset?.eoCommentId);
        if (!Number.isInteger(id) || id < 1 || !commentIds.has(id)) continue;
        comments.push({
          id,
          author: String(art.dataset?.eoAuthor || "작성자").slice(0, 128),
          date: String(art.dataset?.eoDate || "").slice(0, 64),
          text: String(art.textContent || "").slice(0, 65536),
        });
      }
    }
    if (comments.length > 0) out.comments = comments;
    return out;
  }

  host.__EASYOFFICE_SAVE_DOC_META__ = {
    PROPERTY_KEYS, LINE_RESTARTS, packDocDefaults, unpackDocDefaults, collectDocAnnotations, readWordMeta, packWordMeta, wordMetaPayload, wordMetaOfOpen, sectionCountOf, sectionIndexOfCaret,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
