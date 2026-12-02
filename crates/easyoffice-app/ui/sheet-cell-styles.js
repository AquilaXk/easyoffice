// Clean-room built-in cell style gallery (`ECMA-376-1` §§18.8.3, 18.8.7–18.8.9, Part 4 Annex G.2, `PD-400` / `PD-404` / `PD-415`):
// defines the 47 standard Annex G.2 built-in styles (number formats, theme accents with §18.8.3 tint blending, fills,
// fonts, borders) paired with `sheet-cell-style-list.js` workbook `cellStyles` / `cellStyleXfs` state.
(function (host) {
  "use strict";

  // 서식 > 셀 스타일 of the sheet window (PD-400, PD-404): standard built-in and workbook-scoped named styles.
  const ACCENTS = ["4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47"];
  const hexByte = (n) => (n < 16 ? "0" : "") + n.toString(16);
  const clampByte = (v) => Math.max(0, Math.min(255, Math.round(v)));
  function mix(rgb, tint) {
    const num = parseInt(rgb, 16);
    const r = clampByte(((num >> 16) & 255) + (255 - ((num >> 16) & 255)) * tint);
    const g = clampByte(((num >> 8) & 255) + (255 - ((num >> 8) & 255)) * tint);
    const b = clampByte((num & 255) + (255 - (num & 255)) * tint);
    return hexByte(r) + hexByte(g) + hexByte(b);
  }
  const TEXT2 = "44546A";
  const edge = (line, color) => line + ":" + color.toLowerCase();
  const all = (line, color) => ({ t: edge(line, color), r: edge(line, color), b: edge(line, color), l: edge(line, color) });

  // `name`, `id` (builtinId), then the parts: `num` (format code), `bold`, `italic`, `pt` (font size), `color`, `fill`, `border`.
  const NORMAL = { name: "표준", id: 0 };
  const GOOD_BAD = [
    { name: "좋음", id: 26, color: "006100", fill: "C6EFCE" },
    { name: "나쁨", id: 27, color: "9C0006", fill: "FFC7CE" },
    { name: "보통", id: 28, color: "9C6500", fill: "FFEB9C" },
  ];
  const DATA = [
    { name: "계산", id: 22, bold: true, color: "FA7D00", fill: "F2F2F2", border: all("thin", "7F7F7F") },
    { name: "메모", id: 10, fill: "FFFFCC", border: all("thin", "B2B2B2") },
    { name: "설명 텍스트", id: 53, italic: true, color: "7F7F7F" },
    { name: "연결된 셀", id: 24, color: "FA7D00", border: { b: edge("double", "FF8001") } },
    { name: "입력", id: 20, color: "3F3F76", fill: "FFCC99", border: all("thin", "7F7F7F") },
    { name: "출력", id: 21, bold: true, color: "3F3F3F", fill: "F2F2F2", border: all("thin", "3F3F3F") },
    { name: "확인 셀", id: 23, bold: true, color: "FFFFFF", fill: "A5A5A5", border: all("double", "3F3F3F") },
    { name: "경고 텍스트", id: 11, color: "FF0000" },
  ];
  const HEADINGS = [
    { name: "제목", id: 15, bold: true, pt: 18, color: TEXT2 },
    { name: "제목 1", id: 16, bold: true, pt: 15, color: TEXT2, border: { b: edge("thick", ACCENTS[0]) } },
    { name: "제목 2", id: 17, bold: true, pt: 13, color: TEXT2, border: { b: edge("thick", mix(ACCENTS[0], 0.5)) } },
    { name: "제목 3", id: 18, bold: true, pt: 11, color: TEXT2, border: { b: edge("thick", mix(ACCENTS[0], 0.4)) } },
    { name: "제목 4", id: 19, bold: true, pt: 11, color: TEXT2 },
    { name: "요약", id: 25, bold: true, border: { t: edge("thin", ACCENTS[0]), b: edge("double", ACCENTS[0]) } },
  ];
  // The accent styles: the solid accent with white text, and the 60%, 40% and 20% tints (the first id of an accent is 29 + 4 n).
  const THEMED = ACCENTS.flatMap((accent, n) => [
    { name: "20% - 강조색" + (n + 1), id: 30 + 4 * n, fill: mix(accent, 0.8) },
    { name: "40% - 강조색" + (n + 1), id: 31 + 4 * n, fill: mix(accent, 0.6) },
    { name: "60% - 강조색" + (n + 1), id: 32 + 4 * n, fill: mix(accent, 0.4), color: "FFFFFF" },
    { name: "강조색" + (n + 1), id: 29 + 4 * n, fill: accent, color: "FFFFFF" },
  ]);
  const NUMBERS = [
    { name: "백분율", id: 5, num: "0%" },
    { name: "쉼표", id: 3, num: '_-* #,##0.00_-;\\-* #,##0.00_-;_-* "-"??_-;_-@_-' },
    { name: "쉼표 [0]", id: 6, num: '_-* #,##0_-;\\-* #,##0_-;_-* "-"_-;_-@_-' },
    { name: "통화", id: 4, num: '_-"₩"* #,##0.00_-;\\-"₩"* #,##0.00_-;_-"₩"* "-"??_-;_-@_-' },
    { name: "통화 [0]", id: 7, num: '_-"₩"* #,##0_-;\\-"₩"* #,##0_-;_-"₩"* "-"_-;_-@_-' },
  ];
  // The groups of the gallery, as the program names them.
  const GROUPS = Object.freeze([
    { title: "좋음, 나쁨 및 중립", styles: [NORMAL, ...GOOD_BAD] },
    { title: "데이터 및 모델", styles: DATA },
    { title: "제목 및 표제", styles: HEADINGS },
    { title: "주제 셀 스타일", styles: THEMED },
    { title: "숫자 서식", styles: NUMBERS },
  ]);
  const CUSTOM_TITLE = "사용자 지정";
  const BY_NAME = new Map(GROUPS.flatMap((group) => group.styles).map((style) => [style.name, style]));
  const BY_NAME_LOWER = new Set(Array.from(BY_NAME.keys(), (name) => name.toLowerCase()));
  const PT_PER_PX = 0.75;
  const MAX_CELLS = 500000;
  const DEFAULT_NAME = "스타일 ";

  // The style keys of a cell style: what `format.editStyles` writes over a cell (`null` clears the key).
  function keysOf(style) {
    if (style === NORMAL) return null;
    const keys = {};
    if (style.num) keys.numFmt = style.num;
    if (style.bold) keys.fontWeight = "600";
    if (style.italic) keys.fontStyle = "italic";
    if (style.pt) keys.fontSize = Math.round((style.pt / PT_PER_PX) * 100) / 100 + "px";
    if (style.color) keys.fontColor = style.color.toLowerCase();
    if (style.fill) keys.fill = style.fill.toLowerCase();
    if (style.border) keys.border = Object.freeze({ t: "", r: "", b: "", l: "", ...style.border });
    return keys;
  }

  // The list rows show each style in its own look: the text color, the fill and the weight.
  function preview(row, style) {
    if (style.color) row.style.color = "#" + style.color.toLowerCase();
    if (style.fill) row.style.backgroundColor = "#" + style.fill.toLowerCase();
    if (style.bold) row.style.fontWeight = "600";
    if (style.italic) row.style.fontStyle = "italic";
  }

  const CLEARED = ["fontWeight", "fontStyle", "textDecoration", "fontSize", "numFmt", "fill", "fontColor", "border", "cellStyle"];
  const PART_BOXES = ["number", "alignment", "font", "border", "fill", "protection"];

  function createSheetCellStyles(deps) {
    const {
      document,
      kit,
      say,
      format,
      gridUtils,
      getActiveSheetName,
      sheetDataStore,
      getSelection,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      snapshotDomSheetCells,
      refreshWindowFromModel,
      saveActiveSheetCellsToWorkbook,
    } = deps;
    const styles = host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__;
    const styleCodec = host.__EASYOFFICE_SHEET_STYLE_CODEC__;
    const $ = (id) => document.getElementById(id);
    let bound = false;
    let chosen = null;
    // The style being made or changed in the 스타일 dialog: its name, its format as an editor style object and the groups it carries.
    let draft = null;

    const isBuiltinName = (name) => BY_NAME.has(name);
    // The custom styles of the workbook: the entries of the list that are not the gallery's own.
    const customEntries = () => {
      const entries = [];
      for (const name of styles.names()) {
        if (!isBuiltinName(name)) entries.push(styles.get(name));
      }
      return entries;
    };

    function render() {
      const list = $("sheet-cellstyle-list");
      list.replaceChildren();
      const heading = (title) => {
        const li = document.createElement("li");
        li.className = "dialog-label";
        li.setAttribute("role", "presentation");
        li.textContent = title;
        list.appendChild(li);
      };
      const row = (name, look) => {
        const li = document.createElement("li");
        li.setAttribute("role", "option");
        li.dataset.cellStyle = name;
        li.setAttribute("aria-selected", "false");
        li.textContent = name;
        preview(li, look);
        list.appendChild(li);
      };
      const custom = customEntries();
      if (custom.length > 0) {
        heading(CUSTOM_TITLE);
        for (const entry of custom) {
          const st = styles.fromWire(entry.style);
          row(entry.name, { color: st.fontColor, fill: st.fill, bold: st.fontWeight === "600", italic: st.fontStyle === "italic" });
        }
      }
      for (const group of GROUPS) {
        heading(group.title);
        for (const style of group.styles) row(style.name, style);
      }
    }

    function choose(name) {
      chosen = name;
      for (const row of $("sheet-cellstyle-list").querySelectorAll("[data-cell-style]")) {
        row.setAttribute("aria-selected", row.dataset.cellStyle === name ? "true" : "false");
      }
    }

    function open() {
      bound ||= bind();
      render();
      choose(null);
      kit.note("sheet-cellstyle-status", "");
      kit.openDialog("sheet-cellstyle-dialog");
      return true;
    }

    // The editor style object of the cell the selection starts at (a blank one when the cell has none).
    function activeCellStyle() {
      const sel = getSelection();
      const entry = sheetDataStore?.[getActiveSheetName()]?.[gridUtils.refOf(sel.ar, sel.ac)];
      const { cellStyle: _name, ...style } = entry?.style || {};
      return style;
    }

    // What the dialog keeps of a style: the editor style object limited to the groups it carries.
    function limitToParts(style, parts) {
      const kept = {};
      for (const [part, bit] of Object.entries(styles.PARTS)) {
        if ((parts & bit) !== 0) for (const key of styles.PART_KEYS[part]) if (style[key]) kept[key] = style[key];
      }
      return kept;
    }

    // 새 셀 스타일 and 수정 (the 스타일 dialog): the name, 서식… (the 셀 서식 dialog, whose format the style then takes from the cell it formats)
    // and the groups the style carries.
    function openEditor(entry) {
      const used = new Set(BY_NAME_LOWER);
      for (const n of styles.names()) used.add(n.toLowerCase());
      let name = entry?.name;
      for (let n = 1; !name; n += 1) if (!used.has((DEFAULT_NAME + n).toLowerCase())) name = DEFAULT_NAME + n;
      draft = { editing: entry ? entry.name : "", builtin: entry?.builtin, style: entry ? styles.fromWire(entry.style) : activeCellStyle() };
      kit.setVal("sheet-newcellstyle-name", name);
      const parts = entry ? entry.parts : styles.ALL_PARTS;
      PART_BOXES.forEach((part) => kit.setChecked("sheet-newcellstyle-part-" + part, (parts & styles.PARTS[part]) !== 0));
      kit.note("sheet-newcellstyle-status", "");
      kit.openDialog("sheet-newcellstyle-dialog");
      $("sheet-newcellstyle-name")?.focus?.();
    }

    function readParts() {
      return PART_BOXES.reduce((bits, part) => (kit.checked("sheet-newcellstyle-part-" + part) ? bits | styles.PARTS[part] : bits), 0);
    }

    // Patches matching cells on every non-active sheet in `sheetDataStore` (PD-428 cross-sheet propagation).
    function patchOtherSheets(matchName, mutate) {
      if (!styleCodec?.patchCell || !sheetDataStore) return 0;
      const cur = getActiveSheetName();
      let count = 0;
      for (const sheet of Object.keys(sheetDataStore)) {
        if (sheet === cur) continue;
        const map = sheetDataStore[sheet];
        if (!map) continue;
        for (const ref of Object.keys(map)) {
          if (map[ref]?.style?.cellStyle !== matchName) continue;
          styleCodec.patchCell(map, ref, mutate);
          count += 1;
        }
      }
      return count;
    }

    // 확인 of the 스타일 dialog: the style is defined (or changed) and applied to the selection; a name that is taken refuses it.
    async function applyEditor() {
      const name = kit.val("sheet-newcellstyle-name");
      const nameLower = name.toLowerCase();
      if (!styles.cleanName(name)) return kit.note("sheet-newcellstyle-status", "스타일 이름이 올바르지 않습니다. 앞뒤 공백과 제어 문자는 쓸 수 없습니다.");
      const renaming = !draft.editing || draft.editing.toLowerCase() !== nameLower;
      if (renaming && (BY_NAME_LOWER.has(nameLower) || styles.names().some((n) => n.toLowerCase() === nameLower))) {
        return kit.note("sheet-newcellstyle-status", "같은 이름의 스타일이 이미 있습니다.");
      }
      const parts = readParts();
      const style = limitToParts(draft.style, parts);
      const old = draft.editing;
      const entrySpec = { name, builtin: old && !renaming ? draft.builtin : undefined, parts, style: styles.toWire(style) };
      kit.closeDialog("sheet-newcellstyle-dialog");
      kit.closeDialog("sheet-cellstyle-dialog");
      draft = null;
      if (old && sheetHistory && enqueueWorkspaceHistoryOp) {
        return enqueueWorkspaceHistoryOp(async () => {
          await drainInFlightSheetWork?.();
          const step = sheetHistory.begin({ sheets: "all", parts: ["sheetLayout", "cellStyles"] });
          const made = styles.define(entrySpec);
          if (!made.ok) {
            sheetHistory.retract?.(step);
            return false;
          }
          if (renaming) styles.remove(old);
          const keys = styles.keysOf(styles.get(name));
          const target = (st) => {
            for (const [k, v] of Object.entries(keys)) st[k] = v;
            st.cellStyle = name;
          };
          const curSheet = getActiveSheetName();
          const map = snapshotDomSheetCells ? snapshotDomSheetCells() : sheetDataStore[curSheet] || {};
          sheetDataStore[curSheet] = map;
          let count = 0;
          for (const ref of Object.keys(map)) {
            if (map[ref]?.style?.cellStyle !== old) continue;
            styleCodec.patchCell(map, ref, target);
            count += 1;
          }
          count += patchOtherSheets(old, target);
          sheetHistory.commit(step);
          refreshWindowFromModel?.();
          saveActiveSheetCellsToWorkbook?.();
          say("셀 스타일 수정: " + name + " (" + count + "칸)");
          return true;
        });
      }
      if (styles.names().length >= styles.MAX_STYLES && !styles.get(name)) {
        return kit.note("sheet-newcellstyle-status", "셀 스타일은 " + styles.MAX_STYLES + "개까지 만들 수 있습니다.");
      }
      // A new style defines its entry inside `format.editStyles` so undo removes it cleanly too.
      return apply(name, { defineEntry: entrySpec });
    }

    function bind() {
      $("sheet-cellstyle-list").addEventListener("click", (ev) => {
        const row = ev.target?.closest?.("[data-cell-style]");
        if (row) choose(row.dataset.cellStyle);
      });
      $("sheet-cellstyle-list").addEventListener("dblclick", (ev) => {
        const row = ev.target?.closest?.("[data-cell-style]");
        if (row) void apply(row.dataset.cellStyle);
      });
      $("btn-sheet-cellstyle-ok").addEventListener("click", () => void apply(chosen));
      $("btn-sheet-cellstyle-new").addEventListener("click", () => openEditor(null));
      $("btn-sheet-cellstyle-edit").addEventListener("click", () => {
        const entry = chosen && styles.get(chosen);
        if (entry) openEditor(entry);
        else kit.note("sheet-cellstyle-status", chosen ? "수정은 사용 중인 스타일만 할 수 있습니다. 먼저 적용하세요" : "수정할 스타일을 고르세요");
      });
      $("btn-sheet-cellstyle-delete").addEventListener("click", () => void remove(chosen));
      $("btn-sheet-newcellstyle-ok").addEventListener("click", () => void applyEditor());
      // 서식…: opens 셀 서식 without permanently mutating the active cell; restores the cell's prior style once closed.
      $("btn-sheet-newcellstyle-format").addEventListener("click", () => {
        const dialog = $("sheet-numfmt-dialog");
        const sheet = getActiveSheetName();
        const sel = getSelection();
        const ref = gridUtils.refOf(sel.ar, sel.ac);
        const origStyle = sheetDataStore?.[sheet]?.[ref]?.style ? { ...sheetDataStore[sheet][ref].style } : null;
        dialog?.addEventListener("close", () => {
          if (!draft) return;
          draft.style = activeCellStyle();
          if (styleCodec?.patchCell && sheetDataStore?.[sheet]) {
            styleCodec.patchCell(sheetDataStore[sheet], ref, (st) => {
              for (const k of Object.keys(st)) delete st[k];
              if (origStyle) Object.assign(st, origStyle);
            });
            refreshWindowFromModel?.();
          }
        }, { once: true });
        document.querySelector('[data-sheet-numfmt="dialog"]')?.click();
      });
      return true;
    }

    // 삭제: removes the style from the workbook list and clears its name across ALL sheets in one undoable step.
    async function remove(name) {
      if (!name || !styles.get(name)) return kit.note("sheet-cellstyle-status", name ? "삭제할 수 있는 스타일은 사용자 지정 스타일입니다" : "삭제할 스타일을 고르세요");
      if (sheetHistory && enqueueWorkspaceHistoryOp && styleCodec?.patchCell) {
        await enqueueWorkspaceHistoryOp(async () => {
          await drainInFlightSheetWork?.();
          const step = sheetHistory.begin({ sheets: "all", parts: ["sheetLayout", "cellStyles"] });
          styles.remove(name);
          const curSheet = getActiveSheetName();
          const map = snapshotDomSheetCells ? snapshotDomSheetCells() : sheetDataStore[curSheet] || {};
          sheetDataStore[curSheet] = map;
          const clearName = (st) => { st.cellStyle = ""; };
          for (const ref of Object.keys(map)) {
            if (map[ref]?.style?.cellStyle === name) styleCodec.patchCell(map, ref, clearName);
          }
          patchOtherSheets(name, clearName);
          sheetHistory.commit(step);
          refreshWindowFromModel?.();
          saveActiveSheetCellsToWorkbook?.();
        });
      } else {
        styles.remove(name);
        await format.editStyles("셀 스타일 삭제", (ctx) => {
          let cells = 0;
          for (const ref of Object.keys(ctx.map)) {
            if (ctx.map[ref]?.style?.cellStyle !== name) continue;
            ctx.patch(ref, (st) => { st.cellStyle = ""; });
            cells += 1;
          }
          return cells;
        });
      }
      render();
      choose(null);
      say("셀 스타일 삭제: " + name);
      return true;
    }

    // 스타일 병합: merges external named cell styles into this workbook in one undoable step.
    async function mergeStyles(entries, options = {}) {
      if (!Array.isArray(entries) || entries.length === 0) return 0;
      if (sheetHistory && enqueueWorkspaceHistoryOp) {
        return enqueueWorkspaceHistoryOp(async () => {
          await drainInFlightSheetWork?.();
          const step = sheetHistory.begin({ parts: ["cellStyles"] });
          const added = styles.mergeEntries(entries, options);
          if (added > 0) sheetHistory.commit(step);
          else sheetHistory.retract?.(step);
          if (added > 0) {
            render();
            say("셀 스타일 병합: " + added + "개");
          }
          return added;
        });
      }
      const added = styles.mergeEntries(entries, options);
      if (added > 0) render();
      return added;
    }

    // The keys a style writes over a cell and the entry the workbook keeps for it: a custom style's are its groups, a gallery style's
    // are the parts it has (which the workbook lists, with its `builtinId`, from the first time it is used).
    function plan(name) {
      const entry = styles.get(name);
      if (entry) return { keys: styles.keysOf(entry) };
      const style = BY_NAME.get(name);
      if (!style) return null;
      if (style === NORMAL) return { keys: null };
      const keys = keysOf(style);
      return { keys: styles.keysOf({ parts: styles.partsOfKeys(keys), style: styles.toWire(keys) }), define: { name, builtin: style.id, parts: styles.partsOfKeys(keys), style: styles.toWire(keys) } };
    }

    // One undo step over the selection: the parts of the style replace those of each cell; 표준 takes the format off.
    async function apply(name, options = {}) {
      const todo = options.defineEntry
        ? { keys: styles.keysOf(options.defineEntry), define: options.defineEntry }
        : name ? plan(name) : null;
      if (!todo) {
        kit.note("sheet-cellstyle-status", "적용할 스타일을 고르세요");
        return false;
      }
      if (todo.define && !styles.get(todo.define.name) && styles.names().length >= styles.MAX_STYLES) {
        kit.note("sheet-cellstyle-status", "셀 스타일을 더 늘릴 수 없습니다");
        return false;
      }
      const { keys } = todo;
      kit.closeDialog("sheet-cellstyle-dialog");
      const done = await format.editStyles("셀 스타일", (ctx) => {
        if (todo.define && !styles.define(todo.define).ok) return "셀 스타일을 더 늘릴 수 없습니다";
        let cells = 0;
        const target = (st) => {
          if (keys === null) {
            for (const key of CLEARED) if (key in st) st[key] = key === "border" ? null : "";
            return;
          }
          for (const [key, value] of Object.entries(keys)) st[key] = value;
          st.cellStyle = name;
        };
        if (options.restyle) {
          for (const ref of Object.keys(ctx.map)) {
            if (ctx.map[ref]?.style?.cellStyle !== options.restyle) continue;
            ctx.patch(ref, target);
            cells += 1;
          }
          return cells;
        }
        for (const rg of ctx.ranges || [ctx.rg]) cells += (rg.r2 - rg.r1 + 1) * (rg.c2 - rg.c1 + 1);
        if (cells > MAX_CELLS) return "선택 범위가 너무 큼";
        for (const rg of ctx.ranges || [ctx.rg]) {
          for (let r = rg.r1; r <= rg.r2; r += 1) {
            for (let c = rg.c1; c <= rg.c2; c += 1) ctx.patch(gridUtils.refOf(r, c), target);
          }
        }
        return cells;
      });
      if (done) say("셀 스타일: " + name + " (" + getActiveSheetName() + ")");
      return Boolean(done);
    }

    return { open, apply, openEditor, applyEditor, remove, mergeStyles, actions: { "cell-styles": () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_SHEET_CELL_STYLES__ = Object.freeze({ GROUPS, BY_NAME, keysOf, mix });
  host.__EASYOFFICE_CREATE_SHEET_CELL_STYLES__ = createSheetCellStyles;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
