(function (host) {
  "use strict";

  // 수식 > 수식 분석 > 조사식 창 (PD-454): a window that stays open beside the sheet with the cells the person watches: the
  // workbook, sheet, name, cell, value and formula of each, with 조사식 추가… and 조사식 삭제. The list lives in the window only
  // (it is not saved and not undone). Every limit is fixed: `MAX_WATCHES` cells, and the values are read from the store of
  // the sheets by one lookup per cell, so a refresh costs a number of lookups no larger than the list.

  const MAX_WATCHES = 256;
  const REFRESH_MS = 500;
  const MESSAGES = {
    badRef: "참조가 올바르지 않습니다",
    limit: "조사식은 " + MAX_WATCHES + "개까지 둘 수 있습니다",
    sheet: "시트를 찾을 수 없습니다",
  };

  const keyOf = (sheet, ref) => sheet.toLowerCase() + "!" + ref;

  // The cells `{ sheet, ref }` of the box `rg` on `sheet` that are not in `known` (a Set of keys), or null when the box
  // holds more cells than `room` allows (the count is made before any cell is built).
  function expand(sheet, rg, known, room, refOf) {
    if ((rg.r2 - rg.r1 + 1) * (rg.c2 - rg.c1 + 1) > room) return null;
    const out = [];
    for (let row = rg.r1; row <= rg.r2; row += 1) {
      for (let col = rg.c1; col <= rg.c2; col += 1) {
        const ref = refOf(row, col);
        if (!known.has(keyOf(sheet, ref))) out.push({ sheet, ref, row, col });
      }
    }
    return out.length > room ? null : out;
  }

  function createSheetWatch(deps) {
    const { document, kit, say, grid, sheetDataStore, getActiveSheetName, getSelection, selectRange, switchSheet, snapshotDomSheetCells, getWorkbookName } = deps;
    const names = host.__EASYOFFICE_SHEET_NAMES__;
    const $ = (id) => document.getElementById(id);
    let items = [];
    let picked = new Set();
    let timer = null;
    let shown = "";
    let bound = false;

    const sheetKey = (name) => Object.keys(sheetDataStore).find((key) => key.toLowerCase() === name.toLowerCase()) ?? null;

    function cellsOf(text) {
      const raw = String(text ?? "").trim();
      const def = names.find(raw, getActiveSheetName());
      const at = def ? names.parseRange(def.refersTo) : raw.includes("!") ? names.parseRange(raw) : names.parseAddress(raw);
      if (!at) return { error: "badRef" };
      const sheet = at.sheet ? sheetKey(at.sheet) : getActiveSheetName();
      if (!sheet) return { error: "sheet" };
      const known = new Set(items.map((item) => keyOf(item.sheet, item.ref)));
      const cells = expand(sheet, at, known, MAX_WATCHES - items.length, grid.refOf);
      return cells ? { cells } : { error: "limit" };
    }

    // The rows of the list as text, read from the stores (the shown sheet from its cells on the screen).
    function rowsOf() {
      const live = items.some((item) => item.sheet === getActiveSheetName()) ? snapshotDomSheetCells() : null;
      const book = getWorkbookName?.() ?? "";
      return items.map((item) => {
        const map = item.sheet === getActiveSheetName() ? live : sheetDataStore[item.sheet];
        const entry = map?.[item.ref];
        const name = names.nameOfRange(item.sheet, { r1: item.row, c1: item.col, r2: item.row, c2: item.col });
        return [book, item.sheet, name, item.ref, String(entry?.value ?? ""), String(entry?.formula ?? "")];
      });
    }

    function render(force) {
      const list = $("sheet-watch-list");
      if (!list) return;
      const rows = rowsOf();
      const signature = JSON.stringify([rows, [...picked]]);
      if (!force && signature === shown) return;
      shown = signature;
      list.replaceChildren(
        ...rows.map((row, index) => {
          const li = document.createElement("li");
          li.setAttribute("role", "option");
          li.setAttribute("aria-selected", picked.has(index) ? "true" : "false");
          li.dataset.index = String(index);
          for (const text of row) {
            const span = document.createElement("span");
            span.textContent = text;
            span.title = text;
            li.appendChild(span);
          }
          return li;
        })
      );
    }

    function add(text) {
      const found = cellsOf(text);
      if (found.error) {
        kit.note("sheet-watch-add-status", MESSAGES[found.error]);
        return false;
      }
      items = items.concat(found.cells);
      render(true);
      return true;
    }

    function remove() {
      if (picked.size === 0) return;
      items = items.filter((_, index) => !picked.has(index));
      picked = new Set();
      render(true);
    }

    async function goTo(index) {
      const item = items[index];
      if (!item) return;
      const key = sheetKey(item.sheet);
      if (!key) return;
      if (key !== getActiveSheetName()) await switchSheet(key);
      selectRange({ r1: item.row, c1: item.col, r2: item.row, c2: item.col });
    }

    function pick(ev) {
      const li = ev.target.closest?.("li[data-index]");
      if (!li) return null;
      const index = Number(li.dataset.index);
      if (ev.ctrlKey || ev.metaKey) {
        if (!picked.delete(index)) picked.add(index);
      } else picked = new Set([index]);
      render(true);
      return index;
    }

    function openAdd() {
      if (items.length >= MAX_WATCHES) {
        say(MESSAGES.limit);
        return;
      }
      const sel = getSelection();
      kit.setVal("sheet-watch-add-ref", getActiveSheetName() + "!" + grid.refOf(sel.ar, sel.ac));
      kit.note("sheet-watch-add-status", "");
      kit.openDialog("sheet-watch-add-dialog");
    }

    function bind() {
      $("btn-sheet-watch-add")?.addEventListener("click", openAdd);
      $("btn-sheet-watch-add-ok")?.addEventListener("click", () => {
        if (add(kit.val("sheet-watch-add-ref"))) kit.closeDialog("sheet-watch-add-dialog");
      });
      $("btn-sheet-watch-delete")?.addEventListener("click", remove);
      $("sheet-watch-list")?.addEventListener("click", pick);
      $("sheet-watch-list")?.addEventListener("dblclick", (ev) => {
        const index = pick(ev);
        if (index !== null) void goTo(index);
      });
      $("sheet-watch-dialog")?.addEventListener("close", () => {
        host.clearTimeout(timer);
        timer = null;
      });
      return true;
    }

    // One refresh after another while the window is open (a timer that fires again only after the refresh is done).
    function tick() {
      render(false);
      timer = host.setTimeout(tick, REFRESH_MS);
    }

    // The window is not modal: the sheet stays usable and the values follow it.
    function open() {
      const dialog = $("sheet-watch-dialog");
      if (!dialog) return false;
      bound ||= bind();
      host.__EASYOFFICE_CLOSE_MENUS__?.(document);
      render(true);
      if (!dialog.open) dialog.show();
      if (timer === null) timer = host.setTimeout(tick, REFRESH_MS);
      return true;
    }

    return { open, actions: { "watch-window": () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_SHEET_WATCH__ = { MAX_WATCHES, REFRESH_MS, MESSAGES, expand };
  host.__EASYOFFICE_CREATE_SHEET_WATCH__ = createSheetWatch;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
