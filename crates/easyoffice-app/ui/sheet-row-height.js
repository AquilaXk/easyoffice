// User-specified worksheet row heights (PD-278, PD-286) conforming to ECMA-376 Part 1
// §18.3.1.73 (`row@ht`, `row@customHeight`) and §18.3.1.81 (`sheetFormatPr@defaultRowHeight`),
// bounded by 409 pt maximum height and 100,000 explicit height entries per sheet.
(function (host) {
  "use strict";

  const PX_PER_PT = 4 / 3;
  const MAX_PT = 409;
  const MAX_ROW = 1048576;
  const MAX_ROW_HEIGHTS = 100000;
  const MIN_PX = 4;

  const ptToPx = (pt) => Math.round(pt * PX_PER_PT);
  const pxToPt = (px) => Math.round(px * 75) / 100;
  const clampPx = (px) => Math.max(MIN_PX, Math.min(ptToPx(MAX_PT), Math.round(px)));
  const validPt = (pt) => typeof pt === "number" && Number.isFinite(pt) && pt > 0 && pt <= MAX_PT;

  function fromJson(list) {
    const map = new Map();
    if (!Array.isArray(list)) return map;
    for (const item of list) {
      if (map.size >= MAX_ROW_HEIGHTS) break;
      if (!Array.isArray(item) || item[2] === 0) continue;
      const [row, pt] = item;
      if (Number.isInteger(row) && row >= 1 && row <= MAX_ROW && validPt(pt)) map.set(row, pt);
    }
    return map;
  }

  const toJson = (map) => [...map].sort((a, b) => a[0] - b[0]).map(([row, pt]) => [row, pt]);
  const defaultFromJson = (item) => (Array.isArray(item) && item.length >= 1 && item.length <= 2 && item[1] !== 0 && validPt(item[0]) ? item[0] : null);
  const defaultToJson = (pt) => (validPt(pt) ? [pt] : null);
  const baseOf = (pt, gridPx) => (validPt(pt) ? ptToPx(pt) : gridPx);
  const defaultPtOf = (px) => {
    const clamped = clampPx(px);
    return clamped >= ptToPx(MAX_PT) ? MAX_PT : pxToPt(clamped);
  };
  const coversAllRows = (selection) => Boolean(selection) && (selection.whole === true || (selection.axis === "row" && selection.r1 <= 1 && selection.r2 >= MAX_ROW));
  const pxEntries = (map) => [...map].sort((a, b) => a[0] - b[0]).map(([row, pt]) => [row, ptToPx(pt)]);

  function withHeight(map, first, last, px) {
    if (first > last) return new Map(map);
    let existing = 0;
    for (const r of map.keys()) {
      if (r >= first && r <= last) existing += 1;
    }
    const fresh = last - first + 1 - existing;
    if (map.size + fresh > MAX_ROW_HEIGHTS) return null;
    const next = new Map(map);
    const clamped = clampPx(px);
    const pt = clamped >= ptToPx(MAX_PT) ? MAX_PT : pxToPt(clamped);
    for (let r = first; r <= last; r += 1) next.set(r, pt);
    return next;
  }

  function withoutRows(map, first, last) {
    const next = new Map(map);
    for (const r of map.keys()) {
      if (r >= first && r <= last) next.delete(r);
    }
    return next;
  }

  function rowsToSet(pressed, selection) {
    return selection?.axis === "row" && pressed >= selection.r1 && pressed <= selection.r2
      ? [selection.r1, selection.r2]
      : [pressed, pressed];
  }

  host.__EASYOFFICE_SHEET_ROW_HEIGHT__ = Object.freeze({
    fromJson, toJson, pxEntries, withHeight, withoutRows, rowsToSet, ptToPx, pxToPt, clampPx, MIN_PX, MAX_ROW_HEIGHTS,
    defaultFromJson, defaultToJson, baseOf, defaultPtOf, coversAllRows, MAX_ROW,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
