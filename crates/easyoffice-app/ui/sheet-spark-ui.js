(function (host) {
  "use strict";

  // 삽입 > 스파크라인 (꺾은선형, 열, 승패) of the sheet window (PD-406): the 스파크라인 만들기 dialog (데이터 범위, 위치 범위), and the 스파크라인
  // bar that shows while the selection holds a sparkline: 데이터 편집, the 종류 and the 표시 options (높은 점, 낮은 점, 음수 점, 첫째 점, 마지막 점,
  // 표식), 스파크라인 색 and 표식 색, 그룹, 그룹 해제 and the two 지우기. A change of the bar works on every group that holds a selected
  // sparkline, as in the program. Each command is one undo step of the sheet's layout (the sparklines are part of it).
  // Reuse (구현 원칙 3단계): (1) no library; (2) the layout store, the history steps and the dialog kit of the sheet window, the reference parser
  // of 데이터 통합, the palette popup; (3) nothing ported (the drawing is `sheet-spark-svg.js`).
  const MESSAGES = {
    ref: "범위가 올바르지 않습니다",
    here: "위치 범위는 이 시트에 있어야 합니다",
    shape: "위치 범위와 데이터 범위의 모양이 맞지 않습니다",
    limit: "스파크라인이 너무 많습니다",
    protectedSheet: "보호된 시트에서는 스파크라인을 바꿀 수 없습니다",
  };
  const KIND_NAMES = { line: "꺾은선형", column: "열", winloss: "승패" };
  // The marker colour rows of 표식 색, in the program's order: the key of the group's colour and the name.
  const MARKER_ROWS = [["negative", "음수 점"], ["markers", "표식"], ["high", "높은 점"], ["low", "낮은 점"], ["first", "첫째 점"], ["last", "마지막 점"]];

  function createSheetSparkUi(deps) {
    const { document, kit, getActiveSheetName, getRange, getRanges, commitIfEditing, enqueueWorkspaceHistoryOp, drainInFlightSheetWork, sheetHistory, sheetDataStore, grid, say } = deps;
    const store = host.__EASYOFFICE_SHEET_SPARK_STORE__;
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const consolidate = host.__EASYOFFICE_SHEET_CONSOLIDATE__;
    const names = host.__EASYOFFICE_SHEET_NAMES__;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const { $, note } = kit;
    const bar = () => $("sheet-spark-bar");
    let bound = false;
    // What the 스파크라인 만들기 dialog is for: a new group of `kind`, or the data of the group `edit` (`{ sheet, group }`).
    let task = null;

    // The page's readers of the painter (`sheet-spark-paint.js`): the text of a cell and the size of a cell.
    host.__EASYOFFICE_SHEET_SPARK__?.configure({
      layoutApi,
      read: (sheet, row, col) => sheetDataStore[sheet]?.[refsApi.refOf(row, col)]?.value ?? "",
      sizeOf: (row, col) => ({ w: grid.colWidth(col), h: grid.rowHeight(row) }),
      getSheetName: getActiveSheetName,
      forEachTd: (visit) => grid.forEachMaterializedTd(visit),
    });

    function blocked() {
      const protectApi = host.__EASYOFFICE_SHEET_PROTECT__;
      const sheet = getActiveSheetName();
      if (!protectApi?.isOn(sheet)) return false;
      const deny = layoutApi.protectOf(sheet)?.deny;
      if (Array.isArray(deny) && !deny.includes("objects")) return false;
      protectApi.alertBlocked?.();
      say(MESSAGES.protectedSheet);
      return true;
    }

    // One undo step: `change(sparklines)` answers the next sparklines of the sheet, or null to refuse.
    function commit(change) {
      const sheet = getActiveSheetName();
      return enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        const made = change(layoutApi.sparklinesOf(sheet));
        if (made === null || made === undefined) return false;
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setSparklines(sheet, made);
        sheetHistory.commit(step);
        grid.refreshCells();
        sync();
        return true;
      });
    }

    const rangesOf = () => {
      const list = getRanges();
      return list.length > 0 ? list : [getRange()];
    };

    // ---- the dialog ---------------------------------------------------------------------------------------

    const textOfBox = (sheet, box) => store.dataText(sheet, box);

    function openDialog(next, dataText, placeText, title) {
      commitIfEditing?.();
      task = next;
      $("sheet-spark-title").textContent = title;
      kit.setVal("sheet-spark-data", dataText);
      kit.setVal("sheet-spark-place", placeText);
      note("sheet-spark-status", "");
      kit.openDialog("sheet-spark-dialog");
      return true;
    }

    // 삽입 > 스파크라인 > 꺾은선형 | 열 | 승패: the selection is the first data range.
    function open(kind) {
      bound ||= bind();
      if (blocked()) return false;
      const at = getRange();
      return openDialog({ kind }, textOfBox(getActiveSheetName(), at), "", "스파크라인 만들기");
    }

    function openEdit() {
      const sheet = getActiveSheetName();
      const picks = store.selected(layoutApi.sparklinesOf(sheet), rangesOf());
      if (picks.length === 0 || blocked()) return false;
      const group = layoutApi.sparklinesOf(sheet).groups[picks[0].group];
      const union = (boxes) => boxes.reduce((a, b) => ({ r1: Math.min(a.r1, b.r1), c1: Math.min(a.c1, b.c1), r2: Math.max(a.r2, b.r2), c2: Math.max(a.c2, b.c2) }));
      const data = group.items.map((item) => store.boxOf(item, sheet)).filter(Boolean);
      const place = group.items.map((item) => store.cellOf(item[1])).filter(Boolean).map((at) => ({ r1: at.row, c1: at.col, r2: at.row, c2: at.col }));
      if (data.length === 0 || place.length === 0) return false;
      return openDialog({ edit: { sheet, group: picks[0].group } }, textOfBox(data[0].sheet, union(data)), textOfBox(sheet, union(place)).replace(/^.*!/, ""), "스파크라인 데이터 편집");
    }

    function openEditSingle() {
      const sheet = getActiveSheetName();
      const picks = store.selected(layoutApi.sparklinesOf(sheet), rangesOf());
      if (picks.length === 0 || picks[0].items.length === 0 || blocked()) return false;
      const gi = picks[0].group;
      const ii = picks[0].items[0];
      const item = layoutApi.sparklinesOf(sheet).groups[gi]?.items[ii];
      if (!item) return false;
      return openDialog({ editSingle: { sheet, group: gi, item: ii } }, String(item[0] ?? ""), String(item[1] ?? ""), "단일 스파크라인 데이터 편집");
    }

    function readRange(text, home) {
      return consolidate.parseReference(text, { home, sheets: Object.keys(sheetDataStore), names, maxRows: grid.MAX_ROWS, maxCols: grid.MAX_COLS });
    }

    async function ok() {
      const sheet = getActiveSheetName();
      const data = readRange(kit.val("sheet-spark-data"), sheet);
      if (data.error) return note("sheet-spark-status", MESSAGES[data.error === "limit" ? "limit" : "ref"]);
      const place = readRange(kit.val("sheet-spark-place"), sheet);
      if (place.error) return note("sheet-spark-status", MESSAGES.ref);
      if (names.fold(place.sheet) !== names.fold(sheet)) return note("sheet-spark-status", MESSAGES.here);
      const planned = store.plan(data, place);
      if (planned.error) return note("sheet-spark-status", MESSAGES[planned.error]);
      const current = task;
      if (current?.editSingle && planned.items.length !== 1) return note("sheet-spark-status", MESSAGES.shape);
      let refused = false;
      const done = await commit((sp) => {
        if (current?.editSingle) {
          const { group: gi, item: ii } = current.editSingle;
          const orig = sp?.groups[gi];
          if (!orig || !orig.items[ii]) return null;
          const nextPair = [store.dataText(planned.items[0].data.sheet, planned.items[0].data), refsApi.refOf(planned.items[0].cell.row, planned.items[0].cell.col)];
          const items = orig.items.map((it, idx) => (idx === ii ? nextPair : it));
          return store.withGroup(sp, gi, { items });
        }
        let base = sp;
        let like = null;
        if (current?.edit) {
          like = sp?.groups[current.edit.group] ?? null;
          base = like ? store.clearGroups(sp, new Set([current.edit.group])) : sp;
        }
        const group = store.makeGroup(like?.kind ?? current.kind, planned.items, like);
        const made = store.add(base, group);
        refused = made === null;
        return made;
      });
      if (refused) return note("sheet-spark-status", MESSAGES.limit);
      if (done) kit.closeDialog("sheet-spark-dialog");
      return done;
    }

    // ---- the bar -------------------------------------------------------------------------------------------

    const selectedGroups = () => {
      const sp = layoutApi.sparklinesOf(getActiveSheetName());
      const picks = store.selected(sp, rangesOf());
      return { sp, picks, groups: picks.map((p) => p.group) };
    };

    // Shows the bar while the selection holds a sparkline and sets the controls from the first group.
    function sync() {
      const el = bar();
      if (!el) return;
      const { sp, picks } = $("pane-sheet")?.hidden ? { sp: null, picks: [] } : selectedGroups();
      el.hidden = picks.length === 0;
      if (picks.length === 0) return;
      const group = sp.groups[picks[0].group];
      for (const button of el.querySelectorAll("[data-spark-kind]")) button.setAttribute("aria-pressed", String(button.dataset.sparkKind === group.kind));
      for (const box of el.querySelectorAll("[data-spark-opt]")) box.checked = group[box.dataset.sparkOpt] === true;
      kit.setVal("sheet-spark-color", "#" + (group.colors?.[0] ?? store.DEFAULT_COLORS[0]));
    }

    const onGroups = (patchOf) => () => {
      const { picks } = selectedGroups();
      if (picks.length === 0 || blocked()) return false;
      return commit((sp) => picks.reduce((acc, p) => store.withGroup(acc, p.group, patchOf(acc.groups[p.group])), sp));
    };

    function setKind(kind) {
      return onGroups(() => ({ kind }))();
    }

    function setOption(key, on) {
      return onGroups(() => ({ [key]: on }))();
    }

    const setSeriesColor = (hex) => onGroups((g) => store.setColor(g, "series", hex.replace(/^#/, "").toLowerCase()))();

    function group() {
      const { picks, groups } = selectedGroups();
      if (picks.length === 0 || blocked()) return false;
      return commit((sp) => store.merge(sp, new Set(groups)));
    }

    function ungroup() {
      const { picks } = selectedGroups();
      if (picks.length === 0 || blocked()) return false;
      return commit((sp) => store.split(sp, picks));
    }

    function clear(wholeGroup) {
      const { sp, picks, groups } = selectedGroups();
      if (picks.length === 0 || blocked()) return false;
      if (wholeGroup) return commit((current) => store.clearGroups(current, new Set(groups)));
      const cells = new Set(picks.flatMap((p) => p.items.map((i) => sp.groups[p.group].items[i][1])));
      return commit((current) => store.clearCells(current, cells));
    }

    // ---- 표식 색 -----------------------------------------------------------------------------------------

    function openMarkerColors() {
      const { sp, picks } = selectedGroups();
      if (picks.length === 0 || blocked()) return false;
      const colors = sp.groups[picks[0].group].colors;
      for (const [key] of MARKER_ROWS) kit.setVal("sheet-spark-mc-" + key, "#" + colors[store.COLOR_KEYS.indexOf(key)]);
      kit.openDialog("sheet-spark-markers-dialog");
      return true;
    }

    function applyMarkerColors() {
      const picked = MARKER_ROWS.map(([key]) => [key, kit.val("sheet-spark-mc-" + key).replace(/^#/, "").toLowerCase()]);
      kit.closeDialog("sheet-spark-markers-dialog");
      return onGroups((g) => ({ colors: picked.reduce((colors, [key, hex]) => store.setColor({ colors }, key, hex).colors, g.colors) }))();
    }

    // ---- 축·표시 옵션 (세로 축 최솟값·최댓값, 빈 셀·숨겨진 셀, 축 표시, RTL, 날짜 축) --------------------

    function syncAxisCustomFields() {
      const minField = $("sheet-spark-min-val");
      const maxField = $("sheet-spark-max-val");
      if (minField) minField.disabled = kit.val("sheet-spark-min-mode") !== "custom";
      if (maxField) maxField.disabled = kit.val("sheet-spark-max-mode") !== "custom";
    }

    function openAxisOpts() {
      const { sp, picks } = selectedGroups();
      if (picks.length === 0 || blocked()) return false;
      const g = sp.groups[picks[0].group];
      const modeOf = (bound) => (Array.isArray(bound) && bound[0] === "group" ? "group" : Array.isArray(bound) && bound[0] === "custom" ? "custom" : "auto");
      kit.setSelect("sheet-spark-min-mode", modeOf(g.min));
      kit.setVal("sheet-spark-min-val", Array.isArray(g.min) && g.min[0] === "custom" ? String(g.min[1]) : "");
      kit.setSelect("sheet-spark-max-mode", modeOf(g.max));
      kit.setVal("sheet-spark-max-val", Array.isArray(g.max) && g.max[0] === "custom" ? String(g.max[1]) : "");
      kit.setSelect("sheet-spark-empty-mode", ["gap", "zero", "span"].includes(g.empty) ? g.empty : "zero");
      kit.setChecked("sheet-spark-show-hidden", g.hidden === true);
      kit.setChecked("sheet-spark-show-xaxis", g.xAxis === true);
      kit.setChecked("sheet-spark-rtl", g.rtl === true);
      kit.setVal("sheet-spark-date-range", typeof g.dateAxis === "string" ? g.dateAxis : "");
      syncAxisCustomFields();
      note("sheet-spark-opts-status", "");
      kit.openDialog("sheet-spark-opts-dialog");
      return true;
    }

    function applyAxisOpts() {
      const parseBound = (modeId, valId) => {
        const mode = kit.val(modeId);
        if (mode === "group") return { ok: true, value: ["group"] };
        if (mode === "custom") {
          const raw = kit.val(valId).trim();
          if (raw === "") return { ok: false };
          const n = Number(raw);
          if (!Number.isFinite(n)) return { ok: false };
          return { ok: true, value: ["custom", n] };
        }
        return { ok: true, value: undefined };
      };
      const minB = parseBound("sheet-spark-min-mode", "sheet-spark-min-val");
      const maxB = parseBound("sheet-spark-max-mode", "sheet-spark-max-val");
      if (!minB.ok || !maxB.ok) return note("sheet-spark-opts-status", "축 사용자 지정 값은 숫자여야 합니다");
      if (minB.value?.[0] === "custom" && maxB.value?.[0] === "custom" && minB.value[1] >= maxB.value[1]) {
        return note("sheet-spark-opts-status", "최솟값은 최댓값보다 작아야 합니다");
      }
      const dateRaw = kit.val("sheet-spark-date-range").trim();
      let dateAxis;
      if (dateRaw) {
        const parsed = readRange(dateRaw, getActiveSheetName());
        if (parsed.error) return note("sheet-spark-opts-status", MESSAGES.ref);
        dateAxis = store.dataText(parsed.sheet, parsed);
      }
      const empty = kit.val("sheet-spark-empty-mode") || "zero";
      const hidden = kit.checked("sheet-spark-show-hidden");
      const xAxis = kit.checked("sheet-spark-show-xaxis");
      const rtl = kit.checked("sheet-spark-rtl");
      kit.closeDialog("sheet-spark-opts-dialog");
      return onGroups(() => ({
        min: minB.value,
        max: maxB.value,
        empty,
        hidden: hidden || undefined,
        xAxis: xAxis || undefined,
        rtl: rtl || undefined,
        dateAxis,
      }))();
    }

    // ---- wiring --------------------------------------------------------------------------------------------

    function bind() {
      $("btn-sheet-spark-ok")?.addEventListener("click", () => void ok());
      $("btn-sheet-spark-markers-ok")?.addEventListener("click", () => void applyMarkerColors());
      $("btn-sheet-spark-opts-ok")?.addEventListener("click", () => void applyAxisOpts());
      $("sheet-spark-min-mode")?.addEventListener("change", syncAxisCustomFields);
      $("sheet-spark-max-mode")?.addEventListener("change", syncAxisCustomFields);
      kit.bindColors(MARKER_ROWS.map(([key]) => "sheet-spark-mc-" + key));
      const el = bar();
      el?.addEventListener("click", (event) => {
        const target = event.target?.closest?.("[data-spark-kind],[data-spark-act]");
        if (!target) return;
        if (target.dataset.sparkKind) return void setKind(target.dataset.sparkKind);
        const run = {
          edit: openEdit,
          "edit-single": openEditSingle,
          "axis-opts": openAxisOpts,
          "marker-colors": openMarkerColors,
          group,
          ungroup,
          clear: () => clear(false),
          "clear-group": () => clear(true),
        }[target.dataset.sparkAct];
        if (run) void run();
      });
      el?.addEventListener("change", (event) => {
        const box = event.target?.closest?.("[data-spark-opt]");
        if (box) void setOption(box.dataset.sparkOpt, box.checked);
      });
      host.__EASYOFFICE_COLOR_PICKER__?.setupColorPicker($("sheet-spark-color-host"), (color) => void setSeriesColor(color));
      const pane = $("pane-sheet");
      pane?.addEventListener("focusin", sync);
      pane?.addEventListener("click", sync);
      layoutApi.onChange(sync);
      return true;
    }

    host.__EASYOFFICE_SHEET_SPARK_BAR__ = { sync };

    return {
      bind: () => {
        bound ||= bind();
      },
      sync,
      kindName: (kind) => KIND_NAMES[kind],
      actions: {
        "spark-line": () => Promise.resolve(open("line")),
        "spark-column": () => Promise.resolve(open("column")),
        "spark-winloss": () => Promise.resolve(open("winloss")),
      },
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_SPARK_UI__ = createSheetSparkUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
