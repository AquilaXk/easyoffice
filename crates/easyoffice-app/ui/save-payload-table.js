(function (host) {
  "use strict";

  // Table block extraction and table formula evaluation for structured save payloads (`save-payload.js`).

  const TABLE_FUNCS = new Set(["SUM", "AVERAGE", "COUNT", "MAX", "MIN", "PRODUCT"]);
  const TABLE_DIRS = new Set(["ABOVE", "BELOW", "LEFT", "RIGHT"]);
  const TWIPS_PER_PX = 15; // 1 px = 3/4 pt = 15 twips
  const MAX_TABLE_COLUMNS = 1024; // the readers' padded-column cap (PD-117)
  const TABLE_NUM_RE = /^[+-]?(\d+(?:\.\d*)?|\.\d+)([eE][+-]?\d+)?$/;
  const TABLE_FORMULA_RE = /^=\s*([A-Za-z]+)\s*\(\s*([A-Za-z]+)\s*\)\s*$/;
  const CELL_TAG_RE = /^(TD|TH)$/i;
  const TABLE_SECTION_TAGS = new Set(["THEAD", "TBODY", "TFOOT"]);
  const BORDER_SIDE_NAMES = ["top", "right", "bottom", "left"];
  const BORDER_LINE_KINDS = new Set(["thin", "thick", "dashed", "dotted", "double"]);
  const CELL_HEX6_RE = /^#?([0-9a-fA-F]{6})$/;
  const utf8Encoder = new TextEncoder();

  function parseTableNumber(text) {
    const cleaned = String(text || "").replaceAll(",", "").replaceAll(/\s+/g, "");
    if (!cleaned || !TABLE_NUM_RE.test(cleaned)) return null;
    const n = Number(cleaned);
    return Number.isFinite(n) ? n : null;
  }

  function formatTableNumber(n) {
    if (Number.isInteger(n) && Math.abs(n) < 1e15) return String(n);
    return n.toFixed(10).replace(/(?<!0)0+$/, "").replace(/\.$/, "");
  }

  function parseTableFormula(text) {
    const m = TABLE_FORMULA_RE.exec(String(text || "").trim());
    if (!m) return null;
    const func = m[1].toUpperCase();
    const dir = m[2].toUpperCase();
    return TABLE_FUNCS.has(func) && TABLE_DIRS.has(dir) ? { func, dir } : null;
  }

  // Mirrors easyoffice_formats::evaluate_table_formulas: row-major, so a later formula sees the
  // computed value of an earlier one. Returns a same-shaped grid of computed values (null = none).
  function evaluateDocTableFormulas(textRows) {
    const { aggregateNumbers } = host.__EASYOFFICE_SHEET_UTILS__;
    const rows = textRows.map((r) => r.slice());
    const values = textRows.map((r) => r.map(() => null));
    rows.forEach((row, r) => {
      row.forEach((cell, c) => {
        const f = parseTableFormula(cell);
        if (!f) return;
        let operands = [];
        if (f.dir === "ABOVE") operands = rows.slice(0, r).map((rr) => rr[c]);
        else if (f.dir === "BELOW") operands = rows.slice(r + 1).map((rr) => rr[c]);
        else if (f.dir === "LEFT") operands = row.slice(0, c);
        else operands = row.slice(c + 1);
        const nums = operands.map(parseTableNumber).filter((n) => n !== null);
        const { count, sum, min, max, avg } = aggregateNumbers(nums);
        let v = 0;
        if (f.func === "SUM") v = sum;
        else if (f.func === "COUNT") v = count;
        else if (count > 0 && f.func === "AVERAGE") v = avg;
        else if (count > 0 && f.func === "MAX") v = max;
        else if (count > 0 && f.func === "MIN") v = min;
        else if (count > 0 && f.func === "PRODUCT") v = nums.reduce((a, b) => a * b, 1);
        const shown = formatTableNumber(v);
        rows[r][c] = shown;
        values[r][c] = shown;
      });
    });
    return values;
  }

  function cellText(cell) {
    return String(cell.textContent || "").replaceAll(/\s+/g, " ").trim();
  }

  function readCellContent(cell, helpers) {
    const { isSkippedElement, linkTarget } = helpers;
    const chars = [];
    let hasLink = false;
    function walkCell(node, url) {
      if (node.nodeType === 3) {
        const val = String(node.nodeValue || "");
        for (const ch of val) chars.push({ ch, url });
        return;
      }
      if (node.nodeType !== 1 || isSkippedElement(node)) return;
      const tag = (node.tagName || "").toUpperCase();
      const nextUrl = tag === "A" ? (linkTarget(node) ?? url) : url;
      if (nextUrl) hasLink = true;
      const children = node.childNodes;
      if (!children) return;
      for (let i = 0; i < children.length; i += 1) walkCell(children[i], nextUrl);
    }
    walkCell(cell, null);
    if (!hasLink) return { text: cellText(cell), links: [] };
    const norm = [];
    for (const item of chars) {
      if (/\s/.test(item.ch)) {
        if (norm.length > 0 && norm[norm.length - 1].ch !== " ") {
          norm.push({ ch: " ", url: item.url });
        }
      } else {
        norm.push(item);
      }
    }
    if (norm.length > 0 && norm[norm.length - 1].ch === " ") norm.pop();
    if (norm.length === 0) return { text: "", links: [] };
    let text = "";
    let bytePos = 0;
    const links = [];
    for (const item of norm) {
      const len = utf8Encoder.encode(item.ch).length;
      if (item.url) {
        const last = links[links.length - 1];
        if (last && last.end === bytePos && last.url === item.url) {
          last.end += len;
        } else {
          links.push({ start: bytePos, end: bytePos + len, url: item.url });
        }
      }
      text += item.ch;
      bytePos += len;
    }
    return { text, links };
  }

  function spanOf(value) {
    return Math.max(1, Math.trunc(Number(value)) || 1);
  }

  function coveredRowCount(trs, r, wanted) {
    const limit = Math.min(wanted, trs.length - r);
    const origin = Number(trs[r].dataset?.eoRow);
    if (!Number.isInteger(origin)) return limit;
    let count = 1;
    while (count < limit && Number(trs[r + count].dataset?.eoRow) < origin + wanted) count += 1;
    return count;
  }

  function freeRun(takenRow, col, wanted) {
    let count = 0;
    while (count < wanted && !takenRow[col + count]) count += 1;
    return count;
  }

  function freeRows(taken, r, col, colSpan, wanted) {
    let count = 1;
    while (count < wanted && freeRun(taken[r + count], col, colSpan) === colSpan) count += 1;
    return count;
  }

  function readCellStyleEntry(cell, row, col) {
    const data = cell.dataset || {};
    const fillMatch = CELL_HEX6_RE.exec(String(data.eoFill || "").trim());
    const fill = fillMatch ? fillMatch[1].toUpperCase() : "";
    const borders = {};
    if (data.eoBorders) {
      const slots = String(data.eoBorders).split(",");
      BORDER_SIDE_NAMES.forEach((side, idx) => {
        const raw = String(slots[idx] || "").trim();
        if (!raw || raw === "-") return;
        if (raw === "none") {
          borders[side] = "none";
          return;
        }
        const [kindRaw, colorRaw] = raw.split(":");
        const kind = String(kindRaw || "").toLowerCase();
        const cm = CELL_HEX6_RE.exec(String(colorRaw || "").trim());
        if (BORDER_LINE_KINDS.has(kind) && cm) borders[side] = kind + ":" + cm[1].toUpperCase();
      });
    }
    const hasBorders = Object.keys(borders).length > 0;
    if (!fill && !hasBorders) return null;
    const entry = { row, col };
    if (fill) entry.fill = fill;
    if (hasBorders) entry.borders = borders;
    return entry;
  }

  function readCellImagesIn(cell, row, col) {
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    if (!utils || typeof cell.querySelectorAll !== "function") return [];
    const out = [];
    for (const img of cell.querySelectorAll("img[data-eo-image-id]")) {
      const data = img.dataset || {};
      const stored = utils.getDocImage(data.eoImageId);
      if (!stored) continue;
      const entry = { row, col, format: stored.format, base64: stored.base64, alt: cleanAltText(data.eoImageAlt), ...host.__EASYOFFICE_DOC_WORD_MODEL__?.imageFlags(img) };
      const w = Number(data.eoImageWidthEmu);
      const h = Number(data.eoImageHeightEmu);
      if (w > 0 && h > 0) Object.assign(entry, { widthEmu: w, heightEmu: h });
      out.push(entry);
    }
    return out;
  }

  function readColWidthsTwips(table, colCount, pxValue) {
    if (colCount <= 0 || !table.children) return [];
    let cg = null;
    for (let i = 0; i < table.children.length; i += 1) {
      if ((table.children[i].tagName || "").toUpperCase() === "COLGROUP") {
        cg = table.children[i];
        break;
      }
    }
    if (!cg || !cg.children) return [];
    const raw = [];
    for (let i = 0; i < cg.children.length; i += 1) {
      const col = cg.children[i];
      if ((col.tagName || "").toUpperCase() !== "COL") continue;
      const stored = Math.round(Number(col.dataset?.eoColTwips) || 0);
      const fromStyle = pxValue(col.style?.width);
      const twips = stored > 0 ? stored : fromStyle !== null && fromStyle > 0 ? Math.round(fromStyle * TWIPS_PER_PX) : 0;
      if (twips > 0) raw.push(twips);
    }
    if (raw.length === 0) return [];
    const out = raw.slice(0, colCount);
    while (out.length < colCount) out.push(out.at(-1) || 2160);
    return out;
  }

  function collectTableRows(table) {
    const trs = [];
    const tableChildren = table.children;
    if (!tableChildren) return trs;
    for (let i = 0; i < tableChildren.length; i += 1) {
      const child = tableChildren[i];
      const tag = (child.tagName || "").toUpperCase();
      if (tag === "TR") {
        trs.push(child);
      } else if (TABLE_SECTION_TAGS.has(tag)) {
        const secChildren = child.children;
        if (secChildren) {
          for (let j = 0; j < secChildren.length; j += 1) {
            const row = secChildren[j];
            if ((row.tagName || "").toUpperCase() === "TR") trs.push(row);
          }
        }
      }
    }
    return trs;
  }

  function readTableGrid(table, helpers) {
    const { isSkippedElement, styleFormat, normalizeAlign, parseLineSpacingPercent, applyFmtFields, sameFormat, pxValue } = helpers;
    const trs = collectTableRows(table);
    const taken = trs.map(() => []);
    const texts = trs.map(() => []);
    const merges = [];
    const rawLinks = [];
    const rawStyles = [];
    const rawImages = [];
    const rawCellParagraphs = [];
    const docTableRuns = host.__EASYOFFICE_DOC_TABLE_RUNS__;
    const readCell = (c) => readCellContent(c, helpers);
    trs.forEach((tr, r) => {
      let col = 0;
      const cells = tr.children;
      if (!cells) return;
      for (let i = 0; i < cells.length; i += 1) {
        const cell = cells[i];
        if (!CELL_TAG_RE.test(cell.tagName || "") || isSkippedElement(cell)) continue;
        while (taken[r][col]) col += 1;
        if (col >= MAX_TABLE_COLUMNS) break;
        const colSpan = freeRun(taken[r], col, Math.min(spanOf(cell.colSpan), MAX_TABLE_COLUMNS - col));
        const rowSpan = freeRows(taken, r, col, colSpan, coveredRowCount(trs, r, spanOf(cell.rowSpan)));
        for (let dr = 0; dr < rowSpan; dr += 1) {
          for (let dc = 0; dc < colSpan; dc += 1) {
            taken[r + dr][col + dc] = true;
            texts[r + dr][col + dc] = "";
          }
        }
        const cellEntry = docTableRuns?.readCellSaveEntry
          ? docTableRuns.readCellSaveEntry(cell, { isSkippedElement, styleFormat, normalizeAlign, parseLineSpacing: parseLineSpacingPercent, applyFmtFields, sameFormat }, readCell)
          : { ...readCell(cell), paragraphs: null };
        texts[r][col] = cellEntry.text;
        cellEntry.links.forEach((l) => rawLinks.push({ row: r, col, start: l.start, end: l.end, url: l.url }));
        const styleEntry = readCellStyleEntry(cell, r, col);
        if (styleEntry) rawStyles.push(styleEntry);
        readCellImagesIn(cell, r, col).forEach((im) => rawImages.push(im));
        if (cellEntry.paragraphs) rawCellParagraphs.push({ row: r, col, paragraphs: cellEntry.paragraphs });
        if (rowSpan * colSpan > 1) merges.push({ row: r, col, rowSpan, colSpan });
        col += colSpan;
      }
    });
    const rows = texts.map((row) => Array.from(row, (text) => text ?? ""));
    const before = [0];
    rows.forEach((row) => before.push(before.at(-1) + (row.length > 0 ? 1 : 0)));
    const regions = merges
      .map((m) => ({ ...m, row: before[m.row], rowSpan: before[m.row + m.rowSpan] - before[m.row] }))
      .filter((m) => m.rowSpan * m.colSpan > 1);
    const links = rawLinks
      .filter((l) => rows[l.row]?.length > 0)
      .map((l) => ({ ...l, row: before[l.row] }));
    const cellStyles = rawStyles
      .filter((s) => rows[s.row]?.length > 0)
      .map((s) => ({ ...s, row: before[s.row] }));
    const cellImages = rawImages
      .filter((im) => rows[im.row]?.length > 0)
      .map((im) => ({ ...im, row: before[im.row] }));
    const cellParagraphs = rawCellParagraphs
      .filter((cp) => rows[cp.row]?.length > 0)
      .map((cp) => ({ ...cp, row: before[cp.row] }));
    const keptRows = rows.filter((row) => row.length > 0);
    const colCount = keptRows.reduce((m, row) => Math.max(m, row.length), 0);
    const colWidthsTwips = readColWidthsTwips(table, colCount, pxValue);
    return { texts: keptRows, merges: regions, links, colWidthsTwips, cellStyles, cellImages, cellParagraphs };
  }

  function buildTableBlock(table, helpers) {
    const { texts, merges, links, colWidthsTwips, cellStyles, cellImages, cellParagraphs } = readTableGrid(table, helpers);
    const values = evaluateDocTableFormulas(texts);
    const rows = texts.map((row, r) => row.map((text, c) => (values[r][c] === null ? { text } : { text, value: values[r][c] })));
    const keptLinks = links.filter((l) => values[l.row]?.[l.col] === null);
    const keptCellParas = cellParagraphs.filter((cp) => values[cp.row]?.[cp.col] === null);
    const block = { type: "table", rows, ...host.__EASYOFFICE_DOC_WORD_MODEL__?.tableFlags(table) };
    if (merges.length > 0) block.merges = merges;
    if (keptLinks.length > 0) block.links = keptLinks;
    if (colWidthsTwips.length > 0) block.colWidthsTwips = colWidthsTwips;
    if (cellStyles.length > 0) block.cellStyles = cellStyles;
    if (cellImages.length > 0) block.cellImages = cellImages;
    if (keptCellParas.length > 0) block.cellParagraphs = keptCellParas;
    return block;
  }

  function cleanAltText(raw, maxBytes = 1024) {
    const s = String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim();
    if (!s) return "";
    let out = "";
    let used = 0;
    for (const ch of s) {
      const cp = ch.codePointAt(0);
      const b = cp <= 0x7f ? 1 : cp <= 0x7ff ? 2 : cp <= 0xffff ? 3 : 4;
      if (used + b > maxBytes) break;
      out += ch;
      used += b;
    }
    return out;
  }

  host.__EASYOFFICE_SAVE_PAYLOAD_TABLE__ = {
    evaluateDocTableFormulas,
    buildTableBlock,
    cleanAltText,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
