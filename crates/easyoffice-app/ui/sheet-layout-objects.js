(function (host) {
  "use strict";

  // Floating object & note normalizers shared by `sheet-layout.js` (charts, pictures, notes).
  const MAX_CHARTS_PER_SHEET = 64;
  const MAX_CHART_SERIES = 32;
  const MAX_IMAGES_PER_SHEET = 64;
  const MAX_IMAGES_WORKBOOK = 256;
  const MAX_SHAPES_PER_SHEET = 64;
  const MAX_SHAPES_WORKBOOK = 256;
  const MAX_SHAPE_TEXT_BYTES = 8192;
  const MAX_SHAPE_OMML_BYTES = 32768;
  const MAX_OBJECT_ARRANGE_ENTRIES = 256;
  const MAX_OBJECT_GROUPS_PER_SHEET = 64;
  const MAX_OBJECT_GROUP_MEMBERS = 64;
  const MAX_OBJECT_GROUP_DEPTH = 8;
  const MAX_OBJECT_ID_BYTES = 256;
  const SHAPE_KINDS = Object.freeze(["rect", "roundRect", "ellipse", "triangle", "diamond", "rightArrow", "callout", "textBox"]);
  const SHAPE_KIND_SET = new Set(SHAPE_KINDS);
  const MAX_SINGLE_IMAGE_BYTES = 32 * 1024 * 1024;
  const MAX_TOTAL_IMAGE_BYTES = 128 * 1024 * 1024;
  const MAX_NOTES_PER_SHEET = 4096;
  const MAX_NOTES_WORKBOOK = 16384;
  const MAX_NOTE_AUTHOR_BYTES = 256;
  const MAX_NOTE_TEXT_BYTES = 32768;
  const EMU_PER_PX = 9525;
  const DEFAULT_COL_PX = 72;

  const CHART_TYPES = Object.freeze(["column", "bar", "line", "pie", "scatter", "doughnut", "radar", "bubble", "stock", "combo"]);
  const CHART_LEGENDS = Object.freeze(["right", "bottom", "top", "none", "left"]);
  const CHART_TYPE_SET = new Set(CHART_TYPES);
  const CHART_LEGEND_SET = new Set(CHART_LEGENDS);

  function refOf(r, c) {
    return host.__EASYOFFICE_SHEET_GRID_UTILS__.refOf(r, c);
  }

  function parseRef1(refText) {
    const gridParse = host.__EASYOFFICE_SHEET_GRID_UTILS__?.parseRef;
    if (gridParse) return gridParse(refText);
    const p = host.__EASYOFFICE_SHEET_RULES__?.parseCell(refText);
    return p ? { row: p.row + 1, col: p.col + 1 } : null;
  }

  // What an anchor does when the rows and columns under it change: `twoCell` (moves and sizes with them, the default),
  // `oneCell` (moves, keeps its size) or `absolute` (stays). Any other value is `twoCell`.
  const editAsOf = (v) => (v === "oneCell" || v === "absolute" ? v : "twoCell");

  // The offsets of the two corners inside their cells, in EMU.
  function emuOffsets(a) {
    const emu = (v) => Math.max(0, Math.min(0x7fffffff, Math.round(Number(v) || 0)));
    return { colOffEmu: emu(a.colOffEmu), rowOffEmu: emu(a.rowOffEmu), toColOffEmu: emu(a.toColOffEmu), toRowOffEmu: emu(a.toRowOffEmu) };
  }

  function trimUtf8(str, maxBytes) {
    const s = String(str ?? "");
    if (s.length * 3 <= maxBytes) return s;
    const enc = new TextEncoder();
    if (enc.encode(s).length <= maxBytes) return s;
    let out = "";
    let used = 0;
    for (const ch of s) {
      const b = enc.encode(ch).length;
      if (used + b > maxBytes) break;
      out += ch;
      used += b;
    }
    return out;
  }

  // The 22 px row and 72 px column fallbacks of the anchor readers below only stand in for a value a malformed anchor lacks (PD-299).
  function normalizeChartAnchor(raw) {
    const a = raw && typeof raw === "object" ? raw : {};
    const fcNum = Number(a.fromCol);
    const frNum = Number(a.fromRow);
    const fromCol = Math.max(0, Math.min(16383, Number.isFinite(fcNum) ? Math.trunc(fcNum) : 4));
    const fromRow = Math.max(0, Math.min(1048575, Number.isFinite(frNum) ? Math.trunc(frNum) : 1));
    const tcNum = Number(a.toCol);
    const trNum = Number(a.toRow);
    const toCol = Math.max(fromCol, Math.min(16383, Number.isFinite(tcNum) ? Math.trunc(tcNum) : fromCol + 6));
    const toRow = Math.max(fromRow, Math.min(1048575, Number.isFinite(trNum) ? Math.trunc(trNum) : fromRow + 11));
    const leftNum = Number(a.left);
    const topNum = Number(a.top);
    const left = Math.max(0, Math.min(50000000, Math.round(Number.isFinite(leftNum) ? leftNum : fromCol * DEFAULT_COL_PX)));
    const top = Math.max(0, Math.min(50000000, Math.round(Number.isFinite(topNum) ? topNum : fromRow * 22)));
    // A size from the engine is kept as it is: the lower limits of a chart a user drags apply to the drag only.
    const width = Math.max(1, Math.min(8192, Math.round(Number(a.width) || 420)));
    const height = Math.max(1, Math.min(8192, Math.round(Number(a.height) || 260)));
    return { fromCol, fromRow, ...emuOffsets(a), toCol, toRow, left, top, width, height, editAs: editAsOf(a.editAs) };
  }

  function chartsFromJson(rawList) {
    if (rawList === undefined || rawList === null) return [];
    if (!Array.isArray(rawList)) throw new Error("차트 목록 형식이 올바르지 않습니다.");
    if (rawList.length > MAX_CHARTS_PER_SHEET) {
      throw new Error("시트당 차트 수 한도(" + MAX_CHARTS_PER_SHEET + "개)를 초과했습니다.");
    }
    return rawList.map((item, idx) => {
      if (!item || typeof item !== "object") throw new Error("차트 항목이 올바르지 않습니다.");
      const chartType = String(item.chartType || "");
      if (!CHART_TYPE_SET.has(chartType)) {
        throw new Error("지원하지 않는 차트 종류입니다: " + chartType);
      }
      let series;
      if (item.series !== undefined && item.series !== null) {
        if (!Array.isArray(item.series)) throw new Error("차트 계열 형식이 올바르지 않습니다.");
        if (item.series.length > MAX_CHART_SERIES) {
          throw new Error("차트 계열 수 한도(" + MAX_CHART_SERIES + "개)를 초과했습니다.");
        }
        series = item.series.map((s) => {
          if (!s || typeof s !== "object") throw new Error("차트 계열 항목이 올바르지 않습니다.");
          const out = {};
          if (typeof s.name === "string") out.name = trimUtf8(s.name, 512);
          if (typeof s.nameRef === "string" && s.nameRef.trim()) out.nameRef = trimUtf8(s.nameRef.trim(), 512);
          if (typeof s.categoriesRef === "string" && s.categoriesRef.trim()) out.categoriesRef = trimUtf8(s.categoriesRef.trim(), 512);
          if (typeof s.valuesRef === "string" && s.valuesRef.trim()) out.valuesRef = trimUtf8(s.valuesRef.trim(), 512);
          return out;
        });
      }
      const out = {
        id: trimUtf8(item.id || "chart-" + (idx + 1), 128),
        chartType,
        title: trimUtf8(item.title ?? "", 512),
        dataRange: trimUtf8(String(item.dataRange ?? "").trim(), 512),
        switchRowCol: item.switchRowCol === true,
        legend: CHART_LEGEND_SET.has(item.legend) ? item.legend : "right",
        anchor: normalizeChartAnchor(item.anchor),
      };
      if (typeof item.pivotSource === "string" && item.pivotSource.trim()) {
        out.pivotSource = trimUtf8(item.pivotSource.trim(), 512);
      }
      if (typeof item.alt === "string" && item.alt.trim()) {
        const clean = item.alt.replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim();
        if (clean) out.alt = trimUtf8(clean, 1024);
      }
      if (series && series.length > 0) out.series = series;
      return host.__EASYOFFICE_SHEET_CHART_FORMAT__ ? host.__EASYOFFICE_SHEET_CHART_FORMAT__.copyFormat(item, out, { strict: false }) : out;
    });
  }

  const PNG_SIG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52];
  const u32be = (u8, at) => (((u8[at] << 24) >>> 0) + (u8[at + 1] << 16) + (u8[at + 2] << 8) + u8[at + 3]) >>> 0;

  function parseImageHeader(u8) {
    if (u8.length >= 24 && PNG_SIG.every((b, i) => u8[i] === b)) {
      const widthPx = u32be(u8, 16), heightPx = u32be(u8, 20);
      return widthPx >= 1 && widthPx <= 65535 && heightPx >= 1 && heightPx <= 65535 ? { format: "png", widthPx, heightPx } : null;
    }
    if (u8.length < 4 || u8[0] !== 0xff || u8[1] !== 0xd8 || u8[2] !== 0xff) return null;
    for (let pos = 2; pos < u8.length;) {
      while (pos < u8.length && u8[pos] === 0xff) pos += 1;
      if (pos >= u8.length) return null;
      const m = u8[pos++];
      if (m === 0xd9 || m === 0xda) return null;
      if (m === 0x01 || (m >= 0xd0 && m <= 0xd8)) continue;
      if (pos + 2 > u8.length) return null;
      const len = (u8[pos] << 8) | u8[pos + 1];
      if (len < 2 || pos + len > u8.length) return null;
      if (m === 0xc0 || m === 0xc1 || m === 0xc2) {
        if (len < 7) return null;
        const heightPx = (u8[pos + 3] << 8) | u8[pos + 4], widthPx = (u8[pos + 5] << 8) | u8[pos + 6];
        return widthPx >= 1 && heightPx >= 1 ? { format: "jpg", widthPx, heightPx } : null;
      }
      pos += len;
    }
    return null;
  }

  function normalizeImageAnchor(raw, fallbackW, fallbackH) {
    const a = raw && typeof raw === "object" ? raw : {};
    const fromCol = Math.max(0, Math.min(16383, Number.isFinite(Number(a.fromCol)) ? Math.trunc(Number(a.fromCol)) : 0));
    const fromRow = Math.max(0, Math.min(1048575, Number.isFinite(Number(a.fromRow)) ? Math.trunc(Number(a.fromRow)) : 0));
    const colOffEmu = Math.max(0, Math.min(0x7fffffff, Math.round(Number(a.colOffEmu) || 0)));
    const rowOffEmu = Math.max(0, Math.min(0x7fffffff, Math.round(Number(a.rowOffEmu) || 0)));
    const widthPx = Math.max(1, Math.min(4096, Math.round(Number(a.widthPx ?? a.width) || fallbackW || 240)));
    const heightPx = Math.max(1, Math.min(4096, Math.round(Number(a.heightPx ?? a.height) || fallbackH || 160)));
    const leftRaw = a.leftPx !== undefined ? Number(a.leftPx) : Number(a.left);
    const topRaw = a.topPx !== undefined ? Number(a.topPx) : Number(a.top);
    const leftPx = Math.max(0, Math.min(50000000, Math.round(Number.isFinite(leftRaw) ? leftRaw : fromCol * DEFAULT_COL_PX + Math.round(colOffEmu / EMU_PER_PX))));
    const topPx = Math.max(0, Math.min(50000000, Math.round(Number.isFinite(topRaw) ? topRaw : fromRow * 22 + Math.round(rowOffEmu / EMU_PER_PX))));
    const toCol = Math.max(fromCol, Math.min(16383, Number.isFinite(Number(a.toCol)) ? Math.trunc(Number(a.toCol)) : Math.min(16383, Math.floor((leftPx + widthPx) / DEFAULT_COL_PX))));
    const toRow = Math.max(fromRow, Math.min(1048575, Number.isFinite(Number(a.toRow)) ? Math.trunc(Number(a.toRow)) : Math.min(1048575, Math.floor((topPx + heightPx) / 22))));
    const toColOffEmu = Math.max(0, Math.min(0x7fffffff, Math.round(Number(a.toColOffEmu) || 0)));
    const toRowOffEmu = Math.max(0, Math.min(0x7fffffff, Math.round(Number(a.toRowOffEmu) || 0)));
    return { fromCol, fromRow, colOffEmu, rowOffEmu, toCol, toRow, toColOffEmu, toRowOffEmu, leftPx, topPx, widthPx, heightPx, editAs: editAsOf(a.editAs) };
  }

  function imagesFromJson(rawList) {
    if (rawList === undefined || rawList === null) return [];
    if (!Array.isArray(rawList)) throw new Error("그림 목록 형식이 올바르지 않습니다.");
    if (rawList.length > MAX_IMAGES_PER_SHEET) throw new Error("시트당 그림 수 한도(" + MAX_IMAGES_PER_SHEET + "개)를 초과했습니다.");
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    return rawList.map((item, idx) => {
      if (!item || typeof item !== "object") throw new Error("그림 항목이 올바르지 않습니다.");
      let mime = item.mime === "image/jpeg" || item.mime === "image/jpg" ? "image/jpeg" : item.mime === "image/png" || (!item.mime && item.imageId) ? "image/png" : null;
      if (!mime) throw new Error("지원하지 않는 그림 형식입니다: " + String(item.mime || ""));
      let imageId = typeof item.imageId === "string" && item.imageId ? item.imageId : "";
      let naturalWidthPx = Math.max(1, Math.round(Number(item.naturalWidthPx) || 0));
      let naturalHeightPx = Math.max(1, Math.round(Number(item.naturalHeightPx) || 0));
      if (typeof item.data === "string" && item.data.length > 0) {
        const u8 = utils.base64ToBytes(item.data);
        if (u8.length === 0 || u8.length > MAX_SINGLE_IMAGE_BYTES) throw new Error("그림 크기가 허용 범위를 벗어났습니다.");
        const hdr = parseImageHeader(u8);
        if (!hdr) throw new Error("손상되었거나 지원하지 않는 그림 데이터입니다.");
        mime = hdr.format === "jpg" ? "image/jpeg" : "image/png";
        imageId = utils.registerDocImage(item.data, hdr.format);
        naturalWidthPx = hdr.widthPx;
        naturalHeightPx = hdr.heightPx;
      } else if (!imageId) {
        throw new Error("그림 데이터가 비어 있습니다.");
      } else {
        if (!Number(item.naturalWidthPx)) naturalWidthPx = Math.max(1, Math.round(Number(item.anchor?.widthPx) || 240));
        if (!Number(item.naturalHeightPx)) naturalHeightPx = Math.max(1, Math.round(Number(item.anchor?.heightPx) || 160));
      }
      return {
        id: trimUtf8(item.id || "pic-" + (idx + 1), 128),
        name: trimUtf8(item.name || "그림 " + (idx + 1), 256),
        alt: trimUtf8(item.alt ?? "", 1024),
        mime,
        imageId,
        naturalWidthPx,
        naturalHeightPx,
        anchor: normalizeImageAnchor(item.anchor, naturalWidthPx, naturalHeightPx),
      };
    });
  }

  function notesFromJson(rawList) {
    if (rawList === undefined || rawList === null) return [];
    if (!Array.isArray(rawList)) throw new Error("셀 메모 목록 형식이 올바르지 않습니다.");
    if (rawList.length > MAX_NOTES_PER_SHEET) throw new Error("시트당 셀 메모 수 한도(" + MAX_NOTES_PER_SHEET + "개)를 초과했습니다.");
    const enc = new TextEncoder();
    const byRef = new Map();
    for (const item of rawList) {
      if (!item || typeof item !== "object") throw new Error("셀 메모 항목이 올바르지 않습니다.");
      const p = parseRef1(String(item.ref ?? "").trim());
      if (!p) throw new Error("유효하지 않은 셀 메모 참조입니다: " + String(item.ref ?? ""));
      const author = String(item.author ?? "");
      const text = String(item.text ?? "");
      if (enc.encode(author).length > MAX_NOTE_AUTHOR_BYTES) throw new Error("메모 작성자 길이가 256바이트 한도를 초과했습니다.");
      if (enc.encode(text).length > MAX_NOTE_TEXT_BYTES) throw new Error("메모 본문 길이가 32768바이트 한도를 초과했습니다.");
      const normRef = refOf(p.row, p.col);
      byRef.set(normRef, { ref: normRef, author, text, visible: item.visible === true });
    }
    return [...byRef.values()];
  }

  function normalizeShapeColor(val, fallback) {
    if (val === "none" || val === null) return "none";
    const s = String(val ?? "").trim();
    if (!s) return fallback;
    if (s.toLowerCase() === "none") return "none";
    return /^#[0-9a-f]{6}$/i.test(s) ? s.toUpperCase() : fallback;
  }

  function normalizeDeg360(raw) {
    const n = Number(raw);
    if (!Number.isFinite(n)) return 0;
    const deg = Math.round(n) % 360;
    return deg < 0 ? deg + 360 : deg;
  }

  function normalizeGradient(raw) {
    if (!raw || typeof raw !== "object") return null;
    const from = normalizeShapeColor(raw.from, "");
    const to = normalizeShapeColor(raw.to, "");
    if (!from || from === "none" || !to || to === "none") return null;
    return { from, to, angleDeg: normalizeDeg360(raw.angleDeg) };
  }

  function shapesFromJson(rawList) {
    if (rawList === undefined || rawList === null) return [];
    if (!Array.isArray(rawList)) throw new Error("도형 목록 형식이 올바르지 않습니다.");
    if (rawList.length > MAX_SHAPES_PER_SHEET) {
      throw new Error("시트당 도형 수 한도(" + MAX_SHAPES_PER_SHEET + "개)를 초과했습니다.");
    }
    return rawList.map((item, idx) => {
      if (!item || typeof item !== "object") throw new Error("도형 항목이 올바르지 않습니다.");
      const kind = SHAPE_KIND_SET.has(item.kind) ? item.kind : "rect";
      const isTb = kind === "textBox";
      const fill = normalizeShapeColor(item.fill, isTb ? "#FFFFFF" : "#D9E1F2");
      const gradient = normalizeGradient(item.gradient);
      const stroke = normalizeShapeColor(item.stroke, "#4472C4");
      const swNum = Number(item.strokeWidthPt);
      const strokeWidthPt = Number.isFinite(swNum) && swNum >= 0 ? Math.min(100, Math.round(swNum * 100) / 100) : stroke === "none" ? 0 : 1.25;
      const textColor = normalizeShapeColor(item.textColor, "#1F2937");
      const fsNum = Number(item.fontSizePt);
      const fontSizePt = Number.isFinite(fsNum) ? Math.max(6, Math.min(144, Math.round(fsNum))) : 11;
      const out = {
        id: trimUtf8(item.id || "shape-" + (idx + 1), 128),
        name: trimUtf8(item.name || (isTb ? "텍스트 상자 " : "도형 ") + (idx + 1), 256),
        kind,
        text: trimUtf8(item.text ?? "", MAX_SHAPE_TEXT_BYTES),
        fill,
        stroke,
        strokeWidthPt,
        textColor: textColor === "none" ? "#1F2937" : textColor,
        fontSizePt,
        bold: item.bold === true,
        italic: item.italic === true,
        anchor: normalizeImageAnchor(item.anchor, isTb ? 200 : 180, isTb ? 76 : 96),
      };
      if (typeof item.alt === "string" && item.alt.trim()) {
        const clean = item.alt.replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim();
        if (clean) out.alt = trimUtf8(clean, 1024);
      }
      if (gradient) out.gradient = gradient;
      const rot = normalizeDeg360(item.rot);
      if (rot !== 0) out.rot = rot;
      if (item.flipH === true) out.flipH = true;
      if (item.flipV === true) out.flipV = true;
      if (item.hidden === true) out.hidden = true;
      if (typeof item.groupId === "string" && item.groupId.trim()) {
        out.groupId = trimUtf8(item.groupId.trim(), MAX_OBJECT_ID_BYTES);
      }
      if (item.mathOmml !== undefined && item.mathOmml !== null && item.mathOmml !== "") {
        const omml = validateMathOmml(item.mathOmml);
        out.mathOmml = omml;
      }
      return out;
    });
  }

  function validateMathOmml(raw) {
    if (typeof raw !== "string") throw new Error("수식 OMML 형식이 올바르지 않습니다.");
    const trimmed = raw.trim();
    const byteLen = new TextEncoder().encode(trimmed).length;
    if (!trimmed.startsWith("<m:oMath") || byteLen > MAX_SHAPE_OMML_BYTES) {
      throw new Error("수식 OMML 크기가 허용 상한을 초과했거나 형식이 올바르지 않습니다.");
    }
    const conv = host.__EASYOFFICE_DOC_MATH_CONVERT__;
    if (conv && !conv.withinBounds(trimmed)) {
      throw new Error("수식 OMML 구조가 허용 상한을 초과했습니다.");
    }
    return trimmed;
  }

  function backgroundFromJson(raw) {
    if (raw === undefined || raw === null) return null;
    if (typeof raw !== "object" || Array.isArray(raw)) throw new Error("페이지 배경 형식이 올바르지 않습니다.");
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    let mime = raw.mime === "image/jpeg" || raw.mime === "image/jpg" ? "image/jpeg" : raw.mime === "image/png" || (!raw.mime && raw.imageId) ? "image/png" : null;
    if (!mime) throw new Error("지원하지 않는 배경 그림 형식입니다: " + String(raw.mime || ""));
    let imageId = typeof raw.imageId === "string" && raw.imageId ? raw.imageId : "";
    let widthPx = Math.max(1, Math.round(Number(raw.widthPx) || 0));
    let heightPx = Math.max(1, Math.round(Number(raw.heightPx) || 0));
    if (typeof raw.data === "string" && raw.data.length > 0) {
      const cleanB64 = raw.data.replace(/\s+/g, "");
      if (!cleanB64 || !/^[A-Za-z0-9+/]*={0,2}$/.test(cleanB64)) {
        throw new Error("배경 그림 Base64 데이터가 올바르지 않습니다.");
      }
      const u8 = utils.base64ToBytes(cleanB64);
      if (u8.length === 0 || u8.length > MAX_SINGLE_IMAGE_BYTES) throw new Error("배경 그림 크기가 허용 범위를 벗어났습니다.");
      const hdr = parseImageHeader(u8);
      if (!hdr) throw new Error("손상되었거나 지원하지 않는 배경 그림 데이터입니다.");
      const areaErr = utils.imageAreaProblem?.(hdr);
      if (areaErr) throw new Error(areaErr);
      mime = hdr.format === "jpg" ? "image/jpeg" : "image/png";
      imageId = utils.registerDocImage(cleanB64, hdr.format);
      widthPx = hdr.widthPx;
      heightPx = hdr.heightPx;
    } else if (!imageId) {
      throw new Error("배경 그림 데이터가 비어 있습니다.");
    }
    return { mime, imageId, widthPx: widthPx || 1, heightPx: heightPx || 1 };
  }

  function objectArrangeFromJson(raw) {
    if (raw === undefined || raw === null) return null;
    if (typeof raw !== "object" || Array.isArray(raw)) throw new Error("개체 정렬 메타데이터 형식이 올바르지 않습니다.");
    const normIds = (list, label, cap) => {
      if (list === undefined || list === null) return [];
      if (!Array.isArray(list)) throw new Error(label + " 목록이 배열이어야 합니다.");
      if (list.length > cap) throw new Error(label + " 수가 허용 상한(" + cap + ")을 초과했습니다.");
      const seen = new Set();
      const out = [];
      for (const item of list) {
        if (typeof item !== "string" || !item.trim()) throw new Error(label + " 항목이 비어 있습니다.");
        const id = trimUtf8(item.trim(), MAX_OBJECT_ID_BYTES);
        if (!seen.has(id)) {
          seen.add(id);
          out.push(id);
        }
      }
      return out;
    };
    const order = normIds(raw.order, "개체 순서", MAX_OBJECT_ARRANGE_ENTRIES);
    const hiddenIds = normIds(raw.hiddenIds, "숨김 개체", MAX_OBJECT_ARRANGE_ENTRIES);
    const transforms = Object.create(null);
    if (raw.transforms !== undefined && raw.transforms !== null) {
      if (typeof raw.transforms !== "object" || Array.isArray(raw.transforms)) {
        throw new Error("개체 변형 형식이 올바르지 않습니다.");
      }
      const keys = Object.keys(raw.transforms);
      if (keys.length > MAX_OBJECT_ARRANGE_ENTRIES) {
        throw new Error("개체 변형 수가 허용 상한(" + MAX_OBJECT_ARRANGE_ENTRIES + ")을 초과했습니다.");
      }
      for (const k of keys) {
        const trimmedKey = k.trim();
        if (!trimmedKey) throw new Error("개체 변형 id가 비어 있습니다.");
        const tf = Object.prototype.hasOwnProperty.call(raw.transforms, k) ? raw.transforms[k] : null;
        if (!tf || typeof tf !== "object") throw new Error("개체 변형 항목이 올바르지 않습니다.");
        const rot = normalizeDeg360(tf.rot);
        const flipH = tf.flipH === true;
        const flipV = tf.flipV === true;
        if (rot !== 0 || flipH || flipV) {
          transforms[trimUtf8(trimmedKey, MAX_OBJECT_ID_BYTES)] = { rot, flipH, flipV };
        }
      }
    }
    const groups = [];
    if (raw.groups !== undefined && raw.groups !== null) {
      if (!Array.isArray(raw.groups)) throw new Error("개체 그룹 형식이 올바르지 않습니다.");
      if (raw.groups.length > MAX_OBJECT_GROUPS_PER_SHEET) {
        throw new Error("개체 그룹 수가 허용 상한(" + MAX_OBJECT_GROUPS_PER_SHEET + ")을 초과했습니다.");
      }
      const byId = new Map();
      for (const g of raw.groups) {
        if (!g || typeof g !== "object" || typeof g.id !== "string" || !g.id.trim()) {
          throw new Error("개체 그룹 항목이 올바르지 않습니다.");
        }
        const id = trimUtf8(g.id.trim(), MAX_OBJECT_ID_BYTES);
        if (byId.has(id)) throw new Error("중복된 개체 그룹 id입니다: " + id);
        const members = normIds(g.members, "개체 그룹 구성원", MAX_OBJECT_GROUP_MEMBERS);
        byId.set(id, members);
        groups.push({ id, members });
      }
      const checkDepth = (gid, visiting, depth) => {
        if (depth > MAX_OBJECT_GROUP_DEPTH) throw new Error("개체 그룹 중첩 깊이 한도(" + MAX_OBJECT_GROUP_DEPTH + ")를 초과했습니다.");
        if (visiting.has(gid)) throw new Error("개체 그룹에 순환 참조가 있습니다: " + gid);
        visiting.add(gid);
        for (const m of byId.get(gid) || []) {
          if (byId.has(m)) checkDepth(m, visiting, depth + 1);
        }
        visiting.delete(gid);
      };
      for (const g of groups) checkDepth(g.id, new Set(), 1);
    }
    if (!order.length && !hiddenIds.length && Object.keys(transforms).length === 0 && !groups.length) return null;
    const out = {};
    if (order.length) out.order = order;
    if (hiddenIds.length) out.hiddenIds = hiddenIds;
    if (Object.keys(transforms).length > 0) out.transforms = transforms;
    if (groups.length) out.groups = groups;
    return out;
  }

  host.__EASYOFFICE_SHEET_LAYOUT_OBJECTS__ = {
    MAX_CHARTS_PER_SHEET, MAX_CHART_SERIES, MAX_IMAGES_PER_SHEET, MAX_IMAGES_WORKBOOK,
    MAX_SHAPES_PER_SHEET, MAX_SHAPES_WORKBOOK, MAX_SHAPE_TEXT_BYTES, MAX_SHAPE_OMML_BYTES, SHAPE_KINDS,
    MAX_OBJECT_ARRANGE_ENTRIES, MAX_OBJECT_GROUPS_PER_SHEET, MAX_OBJECT_GROUP_MEMBERS, MAX_OBJECT_GROUP_DEPTH,
    MAX_SINGLE_IMAGE_BYTES, MAX_TOTAL_IMAGE_BYTES, MAX_NOTES_PER_SHEET, MAX_NOTES_WORKBOOK,
    MAX_NOTE_AUTHOR_BYTES, MAX_NOTE_TEXT_BYTES, EMU_PER_PX, DEFAULT_COL_PX,
    CHART_TYPES, CHART_LEGENDS, editAsOf, emuOffsets, trimUtf8, parseRef1, normalizeDeg360, normalizeGradient,
    normalizeChartAnchor, chartsFromJson, parseImageHeader, normalizeImageAnchor, imagesFromJson, shapesFromJson, validateMathOmml, backgroundFromJson, objectArrangeFromJson, notesFromJson,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
