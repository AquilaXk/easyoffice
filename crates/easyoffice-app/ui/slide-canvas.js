// 참조 구현 (reference implementation): rhwp-studio `src/i18n/locales/ko.ts` lines 132, 135, 188, 202, 335, 1274, 1300
// (MIT, Copyright (c) 2025-2026 Edward Kim; see `THIRD_PARTY_NOTICES.md`) for Korean object, shape, chart, and alignment labels.

(function (host) {
  "use strict";

  const fx = host.__EASYOFFICE_SLIDE_FX__;
  const slideExt = host.__EASYOFFICE_SLIDE_EXT__;
  const groups = host.__EASYOFFICE_SLIDE_GROUP__;
  const { STAGE_SIZES, isKnownAspect, stageSizeOf, applyStageSize } = host.__EASYOFFICE_SLIDE_STAGE_SIZE__;
  const tableSpan = host.__EASYOFFICE_SLIDE_TABLE_SPAN__;
  const LAYOUT_LABELS = Object.freeze({
    titleSlide: "제목 슬라이드", titleAndContent: "제목 및 내용", sectionHeader: "구역 머리글", twoColumn: "콘텐츠 2개", comparison: "비교",
    titleOnly: "제목만", blank: "빈 화면", contentWithCaption: "캡션 있는 콘텐츠", pictureWithCaption: "캡션 있는 그림",
  });
  const SHAPE_LABELS = Object.freeze({
    rect: "직사각형", roundRect: "모서리가 둥근 직사각형", ellipse: "타원",
    rightArrow: "오른쪽 화살표", callout: "설명선", diamond: "마름모",
  });
  const CHART_LABELS = Object.freeze({
    column: "묶은 세로 막대형", bar: "묶은 가로 막대형", line: "꺾은선형", pie: "원형", scatter: "분산형",
    doughnut: "도넛형", radar: "방사형", bubble: "거품형", stock: "주식형", combo: "콤보",
  });
  // The slide transitions by their file name, with the names of the Korean presentation program's 화면 전환 list.
  const TRANSITION_LABELS = Object.freeze({
    none: "없음", fade: "페이드", push: "밀기", wipe: "닦아내기", split: "분할", cover: "덮기", pull: "벗기기", zoom: "확대/축소", randomBar: "무작위 선",
    cube: "상자", rotate: "회전", flip: "뒤집기", gallery: "갤러리", doors: "문", window: "창", vortex: "소용돌이", ripple: "물결", honeycomb: "벌집", flash: "밝기 변화",
  });
  const TRANSITIONS = new Set(Object.keys(TRANSITION_LABELS));
  const ELEMENT_KINDS = new Set(["textbox", "shape", "image", "table", "chart"]);
  const ALIGNMENTS = new Set(["left", "center", "right", "justify"]);
  const CHART_LEGENDS = new Set(["right", "bottom", "top", "left", "none"]);
  const RESIZE_DIRS = Object.freeze(["nw", "n", "ne", "e", "se", "s", "sw", "w"]);

  const SNAP_TOLERANCE_PT = 6;
  const MIN_EL_W = 24;
  const MIN_EL_H = 20;
  const MAX_SLIDES = 512;
  const MAX_ELEMENTS_PER_SLIDE = 256;
  const MAX_SINGLE_IMAGE_BYTES = 32 * 1024 * 1024;
  const MAX_TOTAL_IMAGE_BYTES = 128 * 1024 * 1024;
  const MAX_DIMENSION_PX = 65535;
  const MAX_TABLE_ROWS = 64;
  const MAX_TABLE_COLS = 32;
  const MAX_CHART_POINTS = 128;
  const MAX_CHART_SERIES = 16;
  const MAX_TEXT_CHARS = 16384;
  const PNG_MAGIC = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  const IHDR_SIG = [0x49, 0x48, 0x44, 0x52];

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const round2 = (v) => Math.round(v * 100) / 100;
  const readU32BE = (u8, at) => (((u8[at] << 24) >>> 0) + (u8[at + 1] << 16) + (u8[at + 2] << 8) + u8[at + 3]) >>> 0;
  const normalizeLayout = (raw) => (Object.hasOwn(LAYOUT_LABELS, raw) ? raw : "titleAndContent");
  const normalizeTransition = (raw) => (TRANSITIONS.has(raw) ? raw : "none");

  function normalizeHex6(raw, fallback) {
    if (raw === null || raw === undefined || raw === "") return fallback;
    const clean = String(raw).trim().replace(/^#/, "");
    if (/^[0-9A-Fa-f]{6}$/.test(clean)) return clean.toUpperCase();
    if (/^[0-9A-Fa-f]{3}$/.test(clean)) return (clean[0] + clean[0] + clean[1] + clean[1] + clean[2] + clean[2]).toUpperCase();
    return fallback;
  }

  function parseImageHeaderFallback(u8) {
    if (!(u8 instanceof Uint8Array) || u8.length < 4) return null;
    const extParser = host.__EASYOFFICE_SHEET_LAYOUT__?.parseImageHeader || host.__EASYOFFICE_DOC_IMAGE_API__?.parseImageHeader;
    if (typeof extParser === "function") return extParser(u8);
    if (u8.length >= 24 && readU32BE(u8, 8) === 13) {
      if (PNG_MAGIC.every((b, i) => u8[i] === b) && IHDR_SIG.every((b, i) => u8[12 + i] === b)) {
        const widthPx = readU32BE(u8, 16), heightPx = readU32BE(u8, 20);
        if (widthPx >= 1 && heightPx >= 1 && widthPx <= MAX_DIMENSION_PX && heightPx <= MAX_DIMENSION_PX) {
          return { format: "png", widthPx, heightPx };
        }
      }
    }
    if (u8[0] === 0xff && u8[1] === 0xd8 && u8[2] === 0xff) {
      let pos = 2;
      while (pos < u8.length) {
        while (pos < u8.length && u8[pos] === 0xff) pos += 1;
        if (pos >= u8.length) return null;
        const marker = u8[pos++];
        if (marker === 0xd9 || marker === 0xda) return null;
        if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) continue;
        if (pos + 2 > u8.length) return null;
        const segLen = (u8[pos] << 8) | u8[pos + 1];
        if (segLen < 2 || pos + segLen > u8.length) return null;
        if (marker === 0xc0 || marker === 0xc1 || marker === 0xc2) {
          if (segLen < 7) return null;
          const heightPx = (u8[pos + 3] << 8) | u8[pos + 4], widthPx = (u8[pos + 5] << 8) | u8[pos + 6];
          return widthPx >= 1 && heightPx >= 1 ? { format: "jpg", widthPx, heightPx } : null;
        }
        pos += segLen;
      }
    }
    return null;
  }

  function altFromHint(nameOrMime) {
    const raw = String(nameOrMime || "").trim();
    if (!raw || raw.includes("/")) return "";
    return raw.split(/[\\/]/).pop().trim().replace(/\.(?:png|jpe?g)$/i, "").slice(0, 512);
  }

  function sanitizeRows(rawRows) {
    if (!Array.isArray(rawRows) || rawRows.length === 0) return [["구분", "목표", "실적"], ["1분기", "100", "115"]];
    const rCount = Math.min(MAX_TABLE_ROWS, rawRows.length);
    let cCount = 1;
    for (let r = 0; r < rCount; r += 1) {
      if (Array.isArray(rawRows[r])) cCount = Math.max(cCount, Math.min(MAX_TABLE_COLS, rawRows[r].length));
    }
    const out = [];
    for (let r = 0; r < rCount; r += 1) {
      const srcRow = Array.isArray(rawRows[r]) ? rawRows[r] : [];
      const row = [];
      for (let c = 0; c < cCount; c += 1) row.push(String(srcRow[c] ?? "").slice(0, 4096));
      out.push(row);
    }
    return out;
  }

  function sanitizeChartSeries(rawCategories, rawSeries) {
    const categories = Array.isArray(rawCategories) && rawCategories.length > 0
      ? rawCategories.slice(0, MAX_CHART_POINTS).map((c) => String(c ?? "").slice(0, 256))
      : ["1분기", "2분기", "3분기"];
    const srcSeries = Array.isArray(rawSeries) && rawSeries.length > 0
      ? rawSeries.slice(0, MAX_CHART_SERIES)
      : [{ name: "매출", values: [120, 165, 210] }];
    const series = srcSeries.map((s, idx) => {
      const vals = Array.isArray(s?.values) ? s.values.slice(0, MAX_CHART_POINTS) : [];
      return {
        name: String(s?.name || "계열 " + (idx + 1)).slice(0, 128),
        values: categories.map((_, i) => (Number.isFinite(Number(vals[i])) ? Number(vals[i]) : 0)),
      };
    });
    return { categories, series };
  }

  const normalizeSlideElement = (raw, aspect, fallbackId, orientation) => fx.withFx(normalizeBase(raw, aspect, fallbackId, orientation), raw);

  function normalizeBase(raw, aspect = "16:9", fallbackId = "el-1", orientation = "landscape") {
    if (!raw || typeof raw !== "object") return null;
    const rawKind = String(raw.kind || "").trim();
    const kind = rawKind === "textBox" ? "textbox" : rawKind;
    if (!ELEMENT_KINDS.has(kind)) return null;
    const stage = stageSizeOf(aspect, orientation);
    const id = String(raw.id || fallbackId).trim().slice(0, 64) || fallbackId;
    const defW = kind === "chart" ? 380 : kind === "table" ? 360 : kind === "image" ? 240 : kind === "shape" ? 200 : 320;
    const defH = kind === "chart" ? 200 : kind === "table" ? 150 : kind === "image" ? 160 : kind === "shape" ? 100 : 80;
    const w = round2(clamp(Number.isFinite(Number(raw.w)) ? Number(raw.w) : defW, MIN_EL_W, stage.w));
    const h = round2(clamp(Number.isFinite(Number(raw.h)) ? Number(raw.h) : defH, MIN_EL_H, stage.h));
    const x = round2(clamp(Number.isFinite(Number(raw.x)) ? Number(raw.x) : (stage.w - w) / 2, 0, Math.max(0, stage.w - MIN_EL_W)));
    const y = round2(clamp(Number.isFinite(Number(raw.y)) ? Number(raw.y) : (stage.h - h) / 2, 0, Math.max(0, stage.h - MIN_EL_H)));

    if (kind === "textbox") {
      return {
        id, kind, x, y, w, h,
        text: String(raw.text ?? "글상자").slice(0, MAX_TEXT_CHARS),
        fontSizePt: clamp(Number(raw.fontSizePt) || 18, 8, 96),
        bold: Boolean(raw.bold), italic: Boolean(raw.italic), underline: Boolean(raw.underline),
        align: ALIGNMENTS.has(raw.align) ? raw.align : "left",
        color: normalizeHex6(raw.color, "1F2937"),
        fill: raw.fill === null || raw.fill === "" ? "" : normalizeHex6(raw.fill, ""),
        role: raw.role ? String(raw.role).slice(0, 32) : null,
      };
    }
    if (kind === "shape") {
      return {
        id, kind, x, y, w, h,
        shapeType: Object.hasOwn(SHAPE_LABELS, raw.shapeType) ? raw.shapeType : "rect",
        text: String(raw.text ?? "").slice(0, MAX_TEXT_CHARS),
        fill: raw.fill === "" || raw.fill === null ? "" : normalizeHex6(raw.fill, "2563EB"),
        stroke: raw.stroke === "" || raw.stroke === null ? "" : normalizeHex6(raw.stroke, "1D4ED8"),
        strokeWidthPt: clamp(Number(raw.strokeWidthPt) >= 0 ? Number(raw.strokeWidthPt) : 2, 0, 24),
        color: normalizeHex6(raw.color, "FFFFFF"), fontSizePt: clamp(Number(raw.fontSizePt) || 16, 8, 96),
        bold: raw.bold !== undefined ? Boolean(raw.bold) : true,
        italic: Boolean(raw.italic), underline: Boolean(raw.underline),
        align: ALIGNMENTS.has(raw.align) ? raw.align : "center",
      };
    }
    if (kind === "image") {
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      let imageId = raw.imageId ? String(raw.imageId) : "";
      let mime = raw.mime === "image/jpeg" ? "image/jpeg" : "image/png";
      let naturalWidthPx = Number(raw.naturalWidthPx) || 0, naturalHeightPx = Number(raw.naturalHeightPx) || 0;
      const rawB64 = typeof raw.data === "string" && raw.data.length > 0
        ? raw.data
        : (typeof raw.dataBase64 === "string" ? raw.dataBase64 : "");
      if (!imageId && rawB64.length > 0 && utils) {
        let bytes = null;
        try { bytes = utils.base64ToBytes(rawB64); } catch { bytes = null; }
        if (!bytes || bytes.length === 0 || bytes.length > MAX_SINGLE_IMAGE_BYTES) return null;
        const header = parseImageHeaderFallback(bytes);
        if (!header || utils.imageAreaProblem(header)) return null;
        imageId = utils.registerDocImage(rawB64, header.format);
        mime = header.format === "jpg" ? "image/jpeg" : "image/png";
        naturalWidthPx = header.widthPx;
        naturalHeightPx = header.heightPx;
      }
      if (!imageId) return null;
      return {
        id, kind, x, y, w, h, mime, imageId,
        alt: String(raw.alt ?? "").slice(0, 1024),
        naturalWidthPx: naturalWidthPx || Math.round(w), naturalHeightPx: naturalHeightPx || Math.round(h),
      };
    }
    if (kind === "table") {
      const rows = sanitizeRows(raw.rows);
      return {
        id, kind, x, y, w, h,
        headerRow: raw.headerRow !== undefined ? Boolean(raw.headerRow) : true,
        fill: normalizeHex6(raw.fill, "DBEAFE"), rows, merges: tableSpan.normalizeMerges(raw.merges, rows.length, rows[0]?.length ?? 0),
      };
    }
    const { categories, series } = sanitizeChartSeries(raw.categories, raw.series);
    return {
      id, kind: "chart", x, y, w, h,
      chartType: Object.hasOwn(CHART_LABELS, raw.chartType) ? raw.chartType : "column",
      title: String(raw.title ?? "").slice(0, 160),
      legend: CHART_LEGENDS.has(raw.legend) ? raw.legend : "right",
      categories, series,
    };
  }

  const serializeElementForWire = (el) => {
    const wire = serializeBase(el);
    return wire && Object.assign(wire, fx.normalize(el, el.kind));
  };

  function serializeBase(el) {
    if (!el || !ELEMENT_KINDS.has(el.kind)) return null;
    const base = { id: el.id, kind: el.kind, x: round2(el.x), y: round2(el.y), w: round2(el.w), h: round2(el.h) };
    if (el.kind === "textbox") {
      return {
        ...base, text: String(el.text ?? ""), fontSizePt: el.fontSizePt || 18,
        bold: Boolean(el.bold), italic: Boolean(el.italic), underline: Boolean(el.underline),
        align: el.align || "left", color: normalizeHex6(el.color, "1F2937"),
        fill: el.fill ? normalizeHex6(el.fill, "") : "", role: el.role ?? null,
      };
    }
    if (el.kind === "shape") {
      return {
        ...base, shapeType: Object.hasOwn(SHAPE_LABELS, el.shapeType) ? el.shapeType : "rect",
        text: String(el.text ?? ""), fill: el.fill ? normalizeHex6(el.fill, "") : "",
        stroke: el.stroke ? normalizeHex6(el.stroke, "") : "", strokeWidthPt: Number(el.strokeWidthPt ?? 2),
        color: normalizeHex6(el.color, "FFFFFF"), fontSizePt: el.fontSizePt || 16,
        bold: Boolean(el.bold), italic: Boolean(el.italic), underline: Boolean(el.underline), align: el.align || "center",
      };
    }
    if (el.kind === "image") {
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      const data = (el.imageId && utils?.getDocImage?.(el.imageId)?.base64) || el.data || "";
      if (!data) return null;
      return { ...base, mime: el.mime === "image/jpeg" ? "image/jpeg" : "image/png", data, alt: String(el.alt ?? "") };
    }
    if (el.kind === "table") {
      const rows = sanitizeRows(el.rows);
      return { ...base, headerRow: Boolean(el.headerRow), fill: normalizeHex6(el.fill, "DBEAFE"), rows, merges: tableSpan.normalizeMerges(el.merges, rows.length, rows[0]?.length ?? 0) };
    }
    const { categories, series } = sanitizeChartSeries(el.categories, el.series);
    return {
      ...base, chartType: Object.hasOwn(CHART_LABELS, el.chartType) ? el.chartType : "column",
      title: String(el.title ?? ""), legend: CHART_LEGENDS.has(el.legend) ? el.legend : "right",
      categories, series,
    };
  }

  function serializeDeckPayload(slideDeckState, document, extractEditableDocumentText) {
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const rawAspect = slideDeckState[0]?.aspect;
    const aspect = isKnownAspect(rawAspect) ? rawAspect : "16:9";
    const orientation = slideDeckState[0]?.orientation === "portrait" ? "portrait" : "landscape";
    const pictures = slideExt.pictureTable();
    const slides = slideDeckState.map((s) => {
      let extraText = "";
      if (Array.isArray(s.insertedNodes) && s.insertedNodes.length > 0 && utils?.restoreDomChildren) {
        const extraDiv = document.createElement("div");
        extraDiv.className = "sheet-table";
        utils.restoreDomChildren(extraDiv, s.insertedNodes, document);
        extraText = typeof extractEditableDocumentText === "function" ? extractEditableDocumentText(extraDiv) : (extraDiv.textContent || "");
      }
      const bullets = [s.lower || "", extraText].join("\n").split(/\n+/).map((t) => t.trim()).filter(Boolean);
      const elements = (Array.isArray(s.elements) ? s.elements : []).map((el) => {
        const wire = serializeElementForWire(el);
        if (wire?.kind === "image" && el.imageId) {
          wire.imageRef = pictures.ref(el.imageId, wire.mime, wire.data);
          delete wire.mime;
          delete wire.data;
        }
        return wire;
      }).filter(Boolean);
      return {
        title: (s.title || "").trim(), bullets, notes: (s.notes || "").trim(),
        layout: normalizeLayout(s.layout), transition: normalizeTransition(s.transition), elements,
        ...slideExt.wire(s, elements, pictures.ref),
      };
    });
    return { aspect, orientation, ...slideExt.deckWire(slideDeckState[0]), images: pictures.list(), slides };
  }


  function hydrateDecodedDeck(res, createEmptySlideStyleFields) {
    const aspect = isKnownAspect(res?.aspect) ? res.aspect : "16:9";
    const deckOrientation = res?.orientation === "portrait" ? "portrait" : "landscape";
    const srcSlides = Array.isArray(res?.slides) && res.slides.length > 0
      ? res.slides.slice(0, MAX_SLIDES)
      : [{ title: "", bullets: [], notes: "" }];
    const pictures = slideExt.registerPictures(res?.images, parseImageHeaderFallback, MAX_SINGLE_IMAGE_BYTES);
    return srcSlides.map((slide) => {
      const s = slideExt.resolveBackgroundRef(slide, pictures);
      const orientation = s?.orientation === "portrait" ? "portrait" : deckOrientation;
      const rawEls = Array.isArray(s?.elements) ? s.elements.slice(0, MAX_ELEMENTS_PER_SLIDE) : [];
      const elements = [];
      for (let i = 0; i < rawEls.length; i += 1) {
        const norm = normalizeSlideElement(slideExt.resolvePictureRef(rawEls[i], pictures), aspect, "el-" + (i + 1), orientation);
        if (norm) elements.push(norm);
      }
      return {
        title: String(s?.title || ""), lower: Array.isArray(s?.bullets) ? s.bullets.join("\n") : String(s?.lower || ""),
        notes: String(s?.notes || ""), transition: normalizeTransition(s?.transition),
        ...createEmptySlideStyleFields(), aspect, orientation, layout: normalizeLayout(s?.layout), elements,
        ...slideExt.hydrate(s, elements), ...slideExt.deckFields(res),
      };
    });
  }

  const { buildShapeSvg } = host.__EASYOFFICE_CREATE_SLIDE_SVG__({ clamp, round2, normalizeHex6 });

  function buildSlideChartSvg(document, el, forPrint) {
    const svgApi = host.__EASYOFFICE_SHEET_CHART_SVG__, utils = host.__EASYOFFICE_SHEET_UTILS__;
    if (!svgApi?.renderChartSvg || !utils?.colIndexToLetters) return null;
    const { categories, series } = sanitizeChartSeries(el.categories, el.series);
    const map = Object.create(null);
    map.A1 = { value: "", t: "s" };
    const isScatter = el.chartType === "scatter" || el.chartType === "bubble";
    for (let r = 0; r < categories.length; r += 1) {
      const cat = String(categories[r] ?? ""), asNum = Number(cat);
      map["A" + (r + 2)] = isScatter && cat !== "" && Number.isFinite(asNum) ? { value: String(asNum) } : { value: cat, t: "s" };
    }
    for (let s = 0; s < series.length; s += 1) {
      const col = utils.colIndexToLetters(s + 1);
      map[col + "1"] = { value: String(series[s].name || "계열 " + (s + 1)), t: "s" };
      for (let r = 0; r < categories.length; r += 1) {
        const v = series[s].values[r];
        map[col + (r + 2)] = { value: Number.isFinite(v) ? String(v) : "0" };
      }
    }
    const dataRange = "A1:" + utils.colIndexToLetters(series.length) + (categories.length + 1);
    const svg = svgApi.renderChartSvg({
      document,
      chart: { chartType: el.chartType || "column", title: el.title || "", legend: el.legend || "right", dataRange },
      sheetName: "SlideChart", sheetDataStore: { SlideChart: map },
      width: Math.max(160, Math.round(el.w || 380)), height: Math.max(110, Math.round(el.h || 200)),
      forPrint: Boolean(forPrint),
    });
    if (svg) { svg.style.width = "100%"; svg.style.height = "100%"; }
    return svg;
  }

  function applyTextStyles(node, el) {
    node.style.fontSize = (el.fontSizePt || 18) + "pt";
    node.style.fontWeight = el.bold ? "700" : "";
    node.style.fontStyle = el.italic ? "italic" : "";
    node.style.textDecoration = el.underline ? "underline" : "";
    node.style.textAlign = el.align || "left";
    if (el.color) node.style.color = "#" + normalizeHex6(el.color, "1F2937");
  }

  function positionElementDom(card, el, stage) {
    card.style.left = round2((el.x / stage.w) * 100) + "%";
    card.style.top = round2((el.y / stage.h) * 100) + "%";
    card.style.width = round2((el.w / stage.w) * 100) + "%";
    card.style.height = round2((el.h / stage.h) * 100) + "%";
  }

  function buildElementDom(document, el, stage, options = {}) {
    const { interactive = false, selected = false, forPrint = false } = options;
    const card = document.createElement("div");
    card.className = "slide-el slide-el--" + el.kind + (selected ? " is-selected" : "");
    card.dataset.elementId = el.id;
    card.dataset.kind = el.kind;
    if (interactive) card.tabIndex = 0;
    positionElementDom(card, el, stage);

    if (el.kind === "textbox") {
      const box = document.createElement("div");
      box.className = "slide-el-textbox";
      applyTextStyles(box, el);
      fx.paintText(document, box, el);
      if (el.fill) card.style.backgroundColor = "#" + normalizeHex6(el.fill, "F3F4F6");
      card.appendChild(box);
    } else if (el.kind === "shape") {
      card.dataset.shapeType = el.shapeType || "rect";
      card.appendChild(buildShapeSvg(document, el));
      const label = document.createElement("div");
      label.className = "slide-el-shape-text";
      applyTextStyles(label, { ...el, align: el.align || "center", color: el.color || "FFFFFF" });
      fx.paintText(document, label, el);
      card.appendChild(label);
    } else if (el.kind === "image") {
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      const img = document.createElement("img");
      img.className = "slide-el-image";
      const url = el.imageId ? utils?.docImageUrl?.(el.imageId) : "";
      if (url) img.setAttribute("src", url);
      else {
        const entry = el.imageId ? utils?.getDocImage?.(el.imageId) : null;
        if (entry?.base64) img.setAttribute("src", "data:" + (el.mime || "image/png") + ";base64," + entry.base64);
      }
      img.setAttribute("alt", el.alt || "");
      img.setAttribute("draggable", "false");
      if (el.imageId) img.dataset.eoImageId = el.imageId;
      if (el.crop) {
        // A cropped picture sits in a frame that cuts the rest away.
        const frame = document.createElement("div");
        frame.className = "slide-el-crop";
        fx.cropImage(img, el.crop);
        frame.appendChild(img);
        card.appendChild(frame);
      } else card.appendChild(img);
    } else if (el.kind === "table") {
      const tbl = document.createElement("table");
      tbl.className = "slide-el-table";
      const rows = sanitizeRows(el.rows);
      const headFill = el.fill ? "#" + normalizeHex6(el.fill, "DBEAFE") : "";
      let bodyStart = 0;
      // A merge is one cell with `colSpan`/`rowSpan`; the cells it covers are not drawn.
      const cover = tableSpan.coverMap(el.merges, rows.length, rows[0]?.length ?? 0);
      const spanOf = (cellEl, r, c) => {
        const m = cover[r]?.[c]?.origin;
        if (m?.colSpan > 1) cellEl.colSpan = m.colSpan;
        if (m?.rowSpan > 1) cellEl.rowSpan = m.rowSpan;
      };
      if (el.headerRow && rows.length > 0) {
        const thead = document.createElement("thead"), tr = document.createElement("tr");
        rows[0].forEach((cellText, cIdx) => {
          if (cover[0]?.[cIdx]?.covered) return;
          const th = document.createElement("th");
          spanOf(th, 0, cIdx);
          th.textContent = cellText;
          th.dataset.rowIdx = "0";
          th.dataset.colIdx = String(cIdx);
          if (headFill) th.style.backgroundColor = headFill;
          tr.appendChild(th);
        });
        thead.appendChild(tr);
        tbl.appendChild(thead);
        bodyStart = 1;
      }
      const tbody = document.createElement("tbody");
      for (let r = bodyStart; r < rows.length; r += 1) {
        const tr = document.createElement("tr");
        rows[r].forEach((cellText, cIdx) => {
          if (cover[r]?.[cIdx]?.covered) return;
          const td = document.createElement("td");
          spanOf(td, r, cIdx);
          td.textContent = cellText;
          td.dataset.rowIdx = String(r);
          td.dataset.colIdx = String(cIdx);
          tr.appendChild(td);
        });
        tbody.appendChild(tr);
      }
      tbl.appendChild(tbody);
      card.appendChild(tbl);
    } else if (el.kind === "chart") {
      const svg = buildSlideChartSvg(document, el, forPrint);
      if (svg) card.appendChild(svg);
    }
    if (interactive) {
      for (const dir of RESIZE_DIRS) {
        const handle = document.createElement("span");
        handle.className = "slide-el-handle";
        handle.dataset.dir = dir;
        handle.setAttribute("aria-hidden", "true");
        card.appendChild(handle);
      }
    }
    fx.applyDom(document, card, el, stage, interactive);
    host.__EASYOFFICE_SLIDE_MEDIA__?.decorate(document, card, el, options);
    return card;
  }

  function renderStaticElementsLayer(document, slide, aspect = "16:9", options = {}) {
    const els = Array.isArray(slide?.elements) ? slide.elements : [];
    const layer = document.createElement("div");
    layer.className = "slide-canvas-layer slide-canvas-layer--static";
    const orientation = slide?.orientation === "portrait" ? "portrait" : (options.orientation || "landscape");
    const stage = stageSizeOf(aspect, orientation);
    for (let i = 0; i < els.length; i += 1) {
      const norm = normalizeSlideElement(els[i], aspect, "el-" + (i + 1), orientation);
      if (norm) layer.appendChild(buildElementDom(document, norm, stage, { interactive: false, forPrint: Boolean(options.forPrint) }));
    }
    return layer;
  }

  host.__EASYOFFICE_SLIDE_CANVAS_CODEC__ = {
    STAGE_SIZES, LAYOUT_LABELS, SHAPE_LABELS, CHART_LABELS, TRANSITION_LABELS,
    stageSizeOf, applyStageSize, normalizeLayout, normalizeTransition, normalizeHex6,
    normalizeSlideElement, serializeDeckPayload, hydrateDecodedDeck, renderStaticElementsLayer,
    buildElementDom, positionElementDom, parseImageHeader: parseImageHeaderFallback,
  };
  host.__EASYOFFICE_SLIDE_CANVAS_INTERNAL__ = {
    SNAP_TOLERANCE_PT, MIN_EL_W, MIN_EL_H, MAX_ELEMENTS_PER_SLIDE,
    MAX_SINGLE_IMAGE_BYTES, MAX_TOTAL_IMAGE_BYTES, MAX_TEXT_CHARS,
    clamp, round2, altFromHint,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
