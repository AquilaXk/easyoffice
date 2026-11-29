(function (host) {
  "use strict";

  // The sparkline of a cell as the grid draws it (PD-406). The grid paints only the cells in view (`sheet-grid.js` makes their `td`s), and
  // calls `paintTd` for each of them: a cell with a sparkline gets its picture as the custom property `--spark-image` (an SVG data URI that
  // `styles.css` puts over the cell, under its text and over its data bar), a cell without one is left as it is. Nothing outside the window
  // is read or drawn. A picture is made once per group, values and size, so a scroll over cells it already drew only sets a property.
  // `invalidate` (the grid repainted from the model) forgets the bounds a group shares; `configure` gives the page's readers.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the layout store of the sheet, the cell store and the grid's sizes; (3) the geometry is `sheet-spark-svg.js`.
  const MAX_PICTURES_PER_GROUP = 2048;
  // The cells one scan of a group's data for its shared axis may read.
  const MAX_SHARED_SCAN_CELLS = 2000000;
  const store = () => host.__EASYOFFICE_SHEET_SPARK_STORE__;

  function createSparkPaint() {
    let ctx = null;
    let epoch = 0;
    const pictures = new WeakMap();
    const shared = new WeakMap();

    const numberOf = (raw) => {
      const text = String(raw ?? "").trim();
      if (text === "") return null;
      const n = Number(text.replaceAll(",", ""));
      return Number.isFinite(n) ? n : null;
    };

    // The numbers of an item's data in reading order; an empty or text cell is null; a hidden row or column is left out unless the group shows them.
    function valuesOf(sheet, group, item) {
      const box = store().boxOf(item, sheet);
      if (!box) return [];
      const { layoutApi, read } = ctx;
      const out = [];
      for (let r = box.r1; r <= box.r2; r += 1) {
        if (!group.hidden && layoutApi.rowHidden(box.sheet, r)) continue;
        for (let c = box.c1; c <= box.c2; c += 1) {
          if (!group.hidden && layoutApi.colHidden(box.sheet, c)) continue;
          out.push(numberOf(read(box.sheet, r, c)));
        }
      }
      return out;
    }

    // The cells the data of all the sparklines of a group hold (read once per group object).
    const cellTotals = new WeakMap();
    function scanCells(sheet, group) {
      let total = cellTotals.get(group);
      if (total === undefined) {
        total = group.items.reduce((n, item) => {
          const box = store().boxOf(item, sheet);
          return n + (box ? (box.r2 - box.r1 + 1) * (box.c2 - box.c1 + 1) : 0);
        }, 0);
        cellTotals.set(group, total);
      }
      return total;
    }

    // The lowest and highest number of all the sparklines of a group (the shared bounds of `["group"]`), once per `invalidate`.
    function sharedBounds(sheet, group) {
      const kept = shared.get(group);
      if (kept && kept.epoch === epoch) return kept;
      let lo = Infinity;
      let hi = -Infinity;
      // A group that holds more cells than the budget does not share its axis: each sparkline scales to its own data, and the
      // group is not read whole on a scroll (the file's reader and the dialog keep a group below the budget too).
      const over = scanCells(sheet, group) > MAX_SHARED_SCAN_CELLS;
      for (const item of over ? [] : group.items) {
        for (const v of valuesOf(sheet, group, item)) {
          if (v === null) continue;
          if (v < lo) lo = v;
          if (v > hi) hi = v;
        }
      }
      const bounds = { epoch, lo: Number.isFinite(lo) ? lo : null, hi: Number.isFinite(hi) ? hi : null };
      shared.set(group, bounds);
      return bounds;
    }

    const boundOf = (sheet, group, spec, which) => {
      if (!Array.isArray(spec)) return null;
      if (spec[0] === "custom") return Number.isFinite(spec[1]) ? spec[1] : null;
      return spec[0] === "group" ? sharedBounds(sheet, group)[which] : null;
    };

    function clear(td) {
      delete td.dataset.spark;
      td.style.setProperty("--spark-image", "");
      td._sparkKey = undefined;
    }

    function paintTd(td, sheet) {
      if (!ctx) return;
      const sp = ctx.layoutApi.sparklinesOf(sheet);
      const found = sp ? store().hit(sp, td._row, td._col) : null;
      if (!found) {
        if (td.dataset.spark !== undefined) clear(td);
        return;
      }
      const group = sp.groups[found[0]];
      const item = group.items[found[1]];
      const { w, h } = ctx.sizeOf(td._row, td._col);
      const values = valuesOf(sheet, group, item);
      const lo = boundOf(sheet, group, group.min, "lo");
      const hi = boundOf(sheet, group, group.max, "hi");
      const key = [w, h, lo, hi, values.join(",")].join("|");
      let made = pictures.get(group);
      if (!made) pictures.set(group, (made = new Map()));
      let image = made.get(key);
      if (image === undefined) {
        const svg = host.__EASYOFFICE_SHEET_SPARK_SVG__.render({
          kind: group.kind, values, width: Math.max(1, w - 2), height: Math.max(1, h - 2), weight: group.weight, empty: group.empty,
          markers: group.markers, high: group.high, low: group.low, first: group.first, last: group.last, negative: group.negative,
          xAxis: group.xAxis, rtl: group.rtl, min: lo, max: hi,
          colors: Object.fromEntries(store().COLOR_KEYS.map((name, i) => [name, group.colors?.[i]])),
        });
        image = svg === "" ? "" : 'url("data:image/svg+xml,' + encodeURIComponent(svg) + '")';
        if (made.size >= MAX_PICTURES_PER_GROUP) made.clear();
        made.set(key, image);
      }
      if (td._sparkKey === image) return;
      td._sparkKey = image;
      td.dataset.spark = "1";
      td.style.setProperty("--spark-image", image);
    }

    return {
      configure(next) {
        ctx = next;
      },
      invalidate() {
        epoch += 1;
      },
      // The cells in view draw again from the data (a number was typed, a calculation ended): only a sheet with sparklines pays for it.
      repaintView() {
        if (!ctx) return;
        const sheet = ctx.getSheetName();
        if (!ctx.layoutApi.sparklinesOf(sheet)) return;
        epoch += 1;
        ctx.forEachTd((td) => paintTd(td, sheet));
      },
      paintTd,
    };
  }

  host.__EASYOFFICE_SHEET_SPARK__ = createSparkPaint();
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
