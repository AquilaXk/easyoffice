(function (host) {
  "use strict";

  // How the Word-style features of PD-395 are kept in the editor, and the two directions between that and the engine's
  // document JSON (`convert_structured_word.rs`):
  //  - a field (date, time, cross reference, caption number) is an inline `span.eo-field-code[data-eo-field-code]` that the
  //    caret cannot enter; its text is the result the file shows;
  //  - a bookmark is a pair of empty inline markers `span[data-eo-bookmark-start]` and `span[data-eo-bookmark-end]`
  //    (the editor shows them as brackets when the format marks are on), so a bookmark may cross blocks and overlap another;
  //  - a caption paragraph has `data-eo-caption`, a paragraph that ends a section has `data-eo-section-break`;
  //  - a table's `data-eo-header-rows` is the number of rows from the top that repeat on every page.
  // Open side: `runSpecs` (wraps the runs that are fields or bookmarks), `paragraph`, `table`. Save side: `carry`,
  // `sameMarks`, `applyMarks`, `bookmarkRun`, `paragraphFlags`, `tableFlags`.

  const FIELD_CLASS = "eo-field-code";
  const SECTION_BREAKS = ["nextPage", "continuous", "evenPage", "oddPage"];
  // The same names as `safe_bookmark_name` in the engine (Rust `char::is_alphabetic` and `is_alphanumeric`: the Alphabetic
  // property, which holds the combining marks that are part of a letter, and the numbers), so a name the page accepts is saved.
  const NAME_RE = /^[\p{Alphabetic}_][\p{Alphabetic}\p{N}_]{0,39}$/u;
  // The engine keeps an instruction of at most 256 bytes (`MAX_FIELD_CODE_BYTES`), so the page counts bytes too.
  const MAX_FIELD_CODE = 256;
  const utf8Bytes = (text) => new TextEncoder().encode(text).length;

  const el = (tag, attrs, data, children) => ({ t: "el", tag, attrs: attrs || {}, data: data || {}, style: {}, children: children || [] });

  const isBookmarkName = (name) => NAME_RE.test(String(name ?? "")) && !String(name).startsWith("_Toc") && name !== "_GoBack";
  // A citation (`CITATION tag \l 1042`, PD-457) names a source by its tag: a word of 1 to 40 letters, digits, underscores and hyphens.
  const CITATION_TAG_RE = /^[\p{L}\p{N}_-]{1,40}$/u;
  const isFieldCode = (code) =>
    typeof code === "string" && code.length > 0 && code.length <= MAX_FIELD_CODE && utf8Bytes(code) <= MAX_FIELD_CODE && /^(DATE|TIME|REF|SEQ|PAGEREF|XE|CITATION)\b/i.test(code.trim())
    && (!/^PAGEREF\b/i.test(code.trim()) || isBookmarkName(code.trim().split(/\s+/)[1]))
    && (!/^CITATION\b/i.test(code.trim()) || CITATION_TAG_RE.test(code.trim().split(/\s+/)[1] ?? ""));

  // ---- open: the decoded document to editor specs

  const fieldSpec = (code, children) => el("span", { class: FIELD_CLASS, contenteditable: "false" }, { eoFieldCode: code }, children);
  const markerSpec = (kind, name) => el("span", { class: "eo-bookmark-" + kind, contenteditable: "false" }, kind === "start" ? { eoBookmarkStart: name } : { eoBookmarkEnd: name });

  // The specs of `runs`: the runs that are fields or open or close a bookmark are made one at a time and wrapped; the others go
  // to `base` together, as before (revision and comment wrappers span runs).
  function runSpecs(runs, noteSeq, base) {
    const isMath = (run) => typeof run?.math === "string" && run.math.startsWith("<m:oMath");
    const isForm = (run) => Boolean(run?.formControl && typeof run.formControl === "object");
    const special = (run) => isFieldCode(run?.fieldCode) || isBookmarkName(run?.bookmarkStart) || isBookmarkName(run?.bookmarkEnd) || isMath(run) || isForm(run);
    if (!Array.isArray(runs) || !runs.some(special)) return base(runs, noteSeq);
    const out = [];
    let plain = [];
    const flush = () => {
      if (plain.length > 0) out.push(...base(plain, noteSeq));
      plain = [];
    };
    for (const run of runs) {
      if (!special(run)) {
        plain.push(run);
        continue;
      }
      flush();
      if (isMath(run)) {
        out.push(host.__EASYOFFICE_DOC_WORD_BLOCKS__.mathSpec(run));
        continue;
      }
      if (isForm(run)) {
        const fcSpec = host.__EASYOFFICE_DOC_FORM_CONTROLS__?.formControlSpec(run);
        if (fcSpec) { out.push(fcSpec); continue; }
      }
      if (isBookmarkName(run.bookmarkStart)) out.push(markerSpec("start", run.bookmarkStart));
      const pieces = base([{ ...run, fieldCode: undefined, bookmarkStart: undefined, bookmarkEnd: undefined }], noteSeq);
      out.push(...(isFieldCode(run.fieldCode) ? [fieldSpec(run.fieldCode.trim(), pieces)] : pieces));
      if (isBookmarkName(run.bookmarkEnd)) out.push(markerSpec("end", run.bookmarkEnd));
    }
    flush();
    return out;
  }

  // The caption and the section break of a decoded paragraph.
  function paragraph(spec, block, buildNodes) {
    if (block.caption === true) {
      spec.attrs.class = [spec.attrs.class, "eo-caption"].filter(Boolean).join(" ");
      spec.data.eoCaption = "1";
      // The link target a table of figures points at (`doc-figures.js`).
      if (Number.isInteger(block.bookmark) && block.bookmark > 0) spec.attrs.id = "eo-h-" + block.bookmark;
    }
    if (SECTION_BREAKS.includes(block.sectionBreak)) spec.data.eoSectionBreak = block.sectionBreak;
    return host.__EASYOFFICE_DOC_WORD_BLOCKS__.paragraph(spec, block, buildNodes);
  }

  const table = (spec, block) => {
    if (Number.isInteger(block.headerRows) && block.headerRows > 0) spec.data.eoHeaderRows = String(block.headerRows);
    return spec;
  };

  // ---- save: the editor to the payload

  // The field and the bookmark an element sets on the runs inside it (the innermost wins).
  function carry(node, outer, next) {
    const code = node.dataset?.eoFieldCode;
    next.fieldCode = typeof code === "string" && isFieldCode(code) ? code.trim() : outer.fieldCode;
  }

  const sameMarks = (a, b) => a.fieldCode === b.fieldCode;

  function applyMarks(run, fmt) {
    if (fmt.fieldCode) run.fieldCode = fmt.fieldCode;
  }

  // The empty run a bookmark marker stands for: `{ text: "", bookmarkStart }` or `{ text: "", bookmarkEnd }`.
  function bookmarkRun(node) {
    const start = node.dataset?.eoBookmarkStart;
    const end = node.dataset?.eoBookmarkEnd;
    if (isBookmarkName(start)) return { text: "", bookmarkStart: start, _keepEmpty: true };
    if (isBookmarkName(end)) return { text: "", bookmarkEnd: end, _keepEmpty: true };
    return null;
  }

  // `caption` and `sectionBreak` of a paragraph element.
  function paragraphFlags(node, collect) {
    const kind = node.dataset?.eoSectionBreak;
    return {
      caption: node.dataset?.eoCaption === "1",
      sectionBreak: SECTION_BREAKS.includes(kind) ? kind : undefined,
      blocks: host.__EASYOFFICE_DOC_WORD_BLOCKS__.paragraphKeys(node, collect),
    };
  }

  const tableFlags = (node) => {
    const rows = Number(node.dataset?.eoHeaderRows);
    return Number.isInteger(rows) && rows > 0 ? { headerRows: rows } : {};
  };

  // ---- pictures: wrap, crop and rotation (the data of `img.doc-inline-image`; the engine keeps the same three)

  const IMAGE_WRAPS = ["inline", "square", "topBottom", "behind", "front"];
  const MASK_SHAPES = ["ellipse", "roundRect", "triangle", "diamond", "star5", "hexagon", "rtTriangle"];
  const MASK_CLIP_PATHS = Object.freeze({
    ellipse: "ellipse(50% 50% at 50% 50%)",
    roundRect: "inset(0% round 14%)",
    triangle: "polygon(50% 0%, 100% 100%, 0% 100%)",
    diamond: "polygon(50% 0%, 100% 50%, 50% 100%, 0% 50%)",
    star5: "polygon(50% 0%, 61% 35%, 98% 35%, 68% 57%, 79% 91%, 50% 70%, 21% 91%, 32% 57%, 2% 35%, 39% 35%)",
    hexagon: "polygon(25% 0%, 75% 0%, 100% 50%, 75% 100%, 25% 100%, 0% 50%)",
    rtTriangle: "polygon(0% 0%, 100% 100%, 0% 100%)",
  });
  const MAX_CROP_SIDE = 99000;
  const MAX_POS_EMU = 20000000;
  const MAX_Z_INDEX = 10000;
  const MAX_GROUP_ID = 256;
  const EMU_PER_PX = 9525;
  const isCropSide = (v) => Number.isInteger(v) && v >= 0 && v <= MAX_CROP_SIDE;
  const parsePosEmu = (raw) => {
    if (raw === undefined || raw === null || raw === "") return undefined;
    const n = Number(raw);
    return Number.isInteger(n) && n >= -MAX_POS_EMU && n <= MAX_POS_EMU ? n : undefined;
  };
  const parseZIndex = (raw) => {
    if (raw === undefined || raw === null || raw === "") return undefined;
    const n = Number(raw);
    return Number.isInteger(n) && n !== 0 && n >= -MAX_Z_INDEX && n <= MAX_Z_INDEX ? n : undefined;
  };
  const parseGroupId = (raw) => {
    if (raw === undefined || raw === null || raw === "") return undefined;
    const n = Number(raw);
    return Number.isInteger(n) && n >= 1 && n <= MAX_GROUP_ID ? n : undefined;
  };

  // The layout a picture element holds, each part checked; a part that is not valid reads as its default.
  function imageLayoutOf(node) {
    const data = node.dataset || {};
    const wrap = IMAGE_WRAPS.includes(data.eoImageWrap) ? data.eoImageWrap : "inline";
    const sides = String(data.eoImageCrop ?? "").split(",").map(Number);
    const [left, top, right, bottom] = sides;
    const valid = sides.length === 4 && sides.every(isCropSide) && left + right <= MAX_CROP_SIDE && top + bottom <= MAX_CROP_SIDE;
    const rotation = Number(data.eoImageRotation);
    const posXEmu = wrap === "inline" ? undefined : parsePosEmu(data.eoImagePosX);
    const posYEmu = wrap === "inline" ? undefined : parsePosEmu(data.eoImagePosY);
    const maskShape = MASK_SHAPES.includes(data.eoImageMask) ? data.eoImageMask : undefined;
    const zIndex = parseZIndex(data.eoObjZ);
    const locked = data.eoObjLocked === "1";
    const hidden = data.eoObjHidden === "1";
    const groupId = parseGroupId(data.eoObjGroup);
    return {
      wrap,
      crop: valid ? { left, top, right, bottom } : { left: 0, top: 0, right: 0, bottom: 0 },
      rotation: Number.isInteger(rotation) && rotation > 0 && rotation < 360 ? rotation : 0,
      ...(posXEmu !== undefined ? { posXEmu } : {}),
      ...(posYEmu !== undefined ? { posYEmu } : {}),
      ...(maskShape ? { maskShape } : {}),
      ...(zIndex !== undefined ? { zIndex } : {}),
      ...(locked ? { locked: true } : {}),
      ...(hidden ? { hidden: true } : {}),
      ...(groupId !== undefined ? { groupId } : {}),
    };
  }

  // The payload keys of a picture (`wrap`, `crop`, `rotation`, `posXEmu`, `posYEmu`, arrange): only what differs from default.
  function imageFlags(node) {
    const { wrap, crop, rotation, posXEmu, posYEmu, maskShape, zIndex, locked, hidden, groupId } = imageLayoutOf(node);
    const out = {};
    if (wrap !== "inline") out.wrap = wrap;
    if (crop.left || crop.top || crop.right || crop.bottom) out.crop = crop;
    if (rotation) out.rotation = rotation;
    if (posXEmu !== undefined) out.posXEmu = posXEmu;
    if (posYEmu !== undefined) out.posYEmu = posYEmu;
    if (maskShape) out.maskShape = maskShape;
    if (zIndex !== undefined) out.zIndex = zIndex;
    if (locked) out.locked = true;
    if (hidden) out.hidden = true;
    if (groupId !== undefined) out.groupId = groupId;
    return out;
  }

  const permille = (v) => String(Math.round(v) / 1000) + "%";

  // How a layout looks in the editor: wrap class, crop/mask clipPath, rotation transform, zIndex, visibility, lock, and floating offset.
  function imageVisual(layout) {
    const { wrap, crop, rotation, posXEmu, posYEmu, maskShape, zIndex, locked, hidden } = layout;
    const cut = crop.left || crop.top || crop.right || crop.bottom;
    const clipPath = maskShape
      ? MASK_CLIP_PATHS[maskShape] || ""
      : cut
        ? "inset(" + [crop.top, crop.right, crop.bottom, crop.left].map(permille).join(" ") + ")"
        : "";
    return {
      className:
        "doc-inline-image"
        + (wrap === "inline" ? "" : " eo-wrap-" + wrap)
        + (hidden ? " eo-doc-obj-hidden" : "")
        + (locked ? " eo-doc-obj-locked" : ""),
      transform: rotation ? "rotate(" + rotation + "deg)" : "",
      clipPath,
      marginLeft: wrap !== "inline" && posXEmu !== undefined ? Math.round(posXEmu / EMU_PER_PX) + "px" : "",
      marginTop: wrap !== "inline" && posYEmu !== undefined ? Math.round(posYEmu / EMU_PER_PX) + "px" : "",
      zIndex: zIndex !== undefined ? String(zIndex) : "",
    };
  }

  // The data of a layout on a picture element or a spec (`target.dataset` / `spec.data`); the defaults leave no data.
  function imageData(layout) {
    const data = {};
    const { wrap, crop, rotation, posXEmu, posYEmu, maskShape, zIndex, locked, hidden, groupId } = layout;
    if (wrap !== "inline") data.eoImageWrap = wrap;
    if (crop.left || crop.top || crop.right || crop.bottom) data.eoImageCrop = [crop.left, crop.top, crop.right, crop.bottom].join(",");
    if (rotation) data.eoImageRotation = String(rotation);
    if (wrap !== "inline" && posXEmu !== undefined) data.eoImagePosX = String(posXEmu);
    if (wrap !== "inline" && posYEmu !== undefined) data.eoImagePosY = String(posYEmu);
    if (maskShape) data.eoImageMask = maskShape;
    if (zIndex !== undefined) data.eoObjZ = String(zIndex);
    if (locked) data.eoObjLocked = "1";
    if (hidden) data.eoObjHidden = "1";
    if (groupId !== undefined) data.eoObjGroup = String(groupId);
    return data;
  }

  // The layout of a decoded picture block on its spec.
  function image(spec, block) {
    const crop = block.crop && typeof block.crop === "object" ? block.crop : {};
    const holder = {
      dataset: {
        eoImageWrap: block.wrap,
        eoImageCrop: [crop.left ?? 0, crop.top ?? 0, crop.right ?? 0, crop.bottom ?? 0].join(","),
        eoImageRotation: String(block.rotation ?? 0),
        ...(block.posXEmu !== undefined ? { eoImagePosX: String(block.posXEmu) } : {}),
        ...(block.posYEmu !== undefined ? { eoImagePosY: String(block.posYEmu) } : {}),
        ...(block.maskShape ? { eoImageMask: String(block.maskShape) } : {}),
        ...(block.zIndex !== undefined ? { eoObjZ: String(block.zIndex) } : {}),
        ...(block.locked ? { eoObjLocked: "1" } : {}),
        ...(block.hidden ? { eoObjHidden: "1" } : {}),
        ...(block.groupId !== undefined ? { eoObjGroup: String(block.groupId) } : {}),
      },
    };
    const layout = imageLayoutOf(holder);
    Object.assign(spec.data, imageData(layout));
    const visual = imageVisual(layout);
    spec.attrs.class = visual.className;
    if (visual.transform) spec.style.transform = visual.transform;
    if (visual.clipPath) spec.style.clipPath = visual.clipPath;
    if (visual.marginLeft) spec.style.marginLeft = visual.marginLeft;
    if (visual.marginTop) spec.style.marginTop = visual.marginTop;
    if (visual.zIndex) spec.style.zIndex = visual.zIndex;
    return spec;
  }

  function chartSpec(block) {
    const chartType = String(block.chartType || "column");
    const title = String(block.title || "차트");
    const legend = String(block.legend || "right");
    const categories = Array.isArray(block.categories) ? block.categories.map((c) => String(c ?? "")) : [];
    const series = Array.isArray(block.series)
      ? block.series.map((s) => ({
          name: String(s?.name ?? "계열"),
          values: Array.isArray(s?.values) ? s.values.map((v) => (Number.isFinite(Number(v)) ? Number(v) : 0)) : [],
        }))
      : [];
    const rawCats = categories.join(", ");
    const rawSeries = series.map((s) => s.name + ": " + categories.map((_, i) => String(s.values[i] ?? 0)).join(", ")).join("\n");
    const data = {
      eoChart: chartType,
      eoChartTitle: title,
      eoChartLegend: legend,
      eoChartCats: rawCats,
      eoChartSeries: rawSeries,
      eoChartJson: JSON.stringify({ categories, series }),
    };
    const attrs = { class: "eo-doc-chart" };
    if (block.alt) {
      data.eoAlt = String(block.alt);
      attrs["aria-label"] = String(block.alt);
    }
    if (Number.isInteger(block.widthEmu) && block.widthEmu > 0) data.eoChartWEmu = String(block.widthEmu);
    if (Number.isInteger(block.heightEmu) && block.heightEmu > 0) data.eoChartHEmu = String(block.heightEmu);
    const textCell = (txt) => ({ t: "el", tag: "td", attrs: {}, style: {}, data: {}, children: [{ t: "text", text: String(txt) }] });
    const hdrRow = { t: "el", tag: "tr", attrs: {}, style: {}, data: {}, children: [textCell("항목"), ...series.map((s) => textCell(s.name))] };
    const dataRows = categories.map((cat, rIdx) => ({
      t: "el", tag: "tr", attrs: {}, style: {}, data: {},
      children: [textCell(cat), ...series.map((s) => textCell(s.values[rIdx] ?? 0))],
    }));
    return {
      t: "el",
      tag: "figure",
      attrs,
      style: {},
      data,
      children: [
        {
          t: "el", tag: "figcaption", attrs: {}, style: {}, data: {},
          children: [{ t: "el", tag: "p", attrs: { class: "eo-doc-chart-title" }, style: {}, data: {}, children: [{ t: "text", text: title }] }],
        },
        {
          t: "el", tag: "table", attrs: { class: "doc-inline-table eo-doc-chart-data" }, style: {}, data: {},
          children: [{ t: "el", tag: "tbody", attrs: {}, style: {}, data: {}, children: [hdrRow, ...dataRows] }],
        },
      ],
    };
  }

  host.__EASYOFFICE_DOC_WORD_MODEL__ = {
    FIELD_CLASS, SECTION_BREAKS, IMAGE_WRAPS, MASK_SHAPES, MASK_CLIP_PATHS, MAX_CROP_SIDE, MAX_POS_EMU, MAX_Z_INDEX, MAX_GROUP_ID,
    isBookmarkName, isFieldCode, runSpecs, paragraph, table, carry, sameMarks, applyMarks, bookmarkRun, paragraphFlags, tableFlags,
    imageLayoutOf, imageFlags, imageVisual, imageData, image, chartSpec,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
