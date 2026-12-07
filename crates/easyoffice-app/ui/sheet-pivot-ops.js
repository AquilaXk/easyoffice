(function (host) {
  "use strict";

  // Pivot table lifecycle and mutation operations (refresh, delete, rename, slicer linking)
  // extracted from `sheet-pivot-ui.js`.

  const rules = host.__EASYOFFICE_SHEET_RULES__;
  const model = host.__EASYOFFICE_SHEET_PIVOT_MODEL__;

  function refsInBox1(box) {
    const out = [];
    if (!box || box.r2 < box.r1 || box.c2 < box.c1) return out;
    for (let r = box.r1; r <= box.r2; r += 1) {
      for (let c = box.c1; c <= box.c2; c += 1) {
        out.push(rules.refOf(r - 1, c - 1));
      }
    }
    return out;
  }

  function unionRefs(boxA, boxB) {
    const set = new Set(refsInBox1(boxA));
    for (const ref of refsInBox1(boxB)) set.add(ref);
    return [...set];
  }

  function boxesOverlap1(a, b) {
    return a.r2 >= a.r1 && b.r2 >= b.r1 && a.r1 <= b.r2 && a.r2 >= b.r1 && a.c1 <= b.c2 && a.c2 >= b.c1;
  }

  function createSheetPivotOps(ctx) {
    const {
      sheetDataStore,
      sheetRowCounts,
      getActiveSheetName,
      sheetStoreHelpers,
      enqueueWorkspaceHistoryOp,
      sheetHistory,
      flushFocusedSheetCellBeforeSwitch,
      layoutApi,
      say,
      everyPivotEntry,
      pivotAtActive,
      findTableAcrossSheets,
      extractFieldNames,
      workbookPayload,
      syncBar,
    } = ctx;

    function clearCellsInBox(sheet, box1) {
      const map = sheetDataStore[sheet];
      if (!map || !box1 || box1.r2 < box1.r1) return;
      for (let r = box1.r1; r <= box1.r2; r += 1) {
        for (let c = box1.c1; c <= box1.c2; c += 1) {
          const ref = rules.refOf(r - 1, c - 1);
          const cur = map[ref];
          if (!cur) continue;
          if (!cur.style && !cur.link) delete map[ref];
          else map[ref] = { ...cur, value: "", formula: "" };
        }
      }
    }

    function writePivotCellsIntoSheet(sheet, cellsMap) {
      const map = sheetDataStore[sheet] || (sheetDataStore[sheet] = {});
      for (const [ref, entry] of Object.entries(cellsMap)) {
        const prev = map[ref];
        map[ref] = prev ? { ...prev, value: entry.value, formula: "" } : { value: entry.value, formula: "" };
      }
    }

    async function repaintActiveSheet() {
      const controller = sheetHistory?.runtime?.getController?.();
      if (controller) {
        const active = getActiveSheetName();
        controller.restoreDomSheetCells(active);
        await controller.recalculateActiveSheetFormulas({ updateFocusedDisplay: true });
        const curRef = sheetHistory?.runtime?.getActiveSheetCellRef?.() || "A1";
        controller.updateSheetSelectionAndAggregates(curRef);
      }
      syncBar();
      host.__EASYOFFICE_SHEET_SLICER__?.syncLayer?.();
    }

    function syncPivotLiveSource(working) {
      if (working.sourceTable) {
        const tblHit = findTableAcrossSheets(working.sourceTable, working.sourceSheet);
        if (tblHit) {
          const b = layoutApi.tableBox(tblHit.table);
          const r2 = b.r2 - (tblHit.table.totals === true ? 1 : 0);
          if (r2 >= b.r1) {
            const box = { row0: b.r1 - 1, col0: b.c1 - 1, row1: r2 - 1, col1: b.c2 - 1 };
            working.sourceSheet = tblHit.sheet;
            working.sourceRange = rules.formatRanges([box]);
            working.hasHeader = tblHit.table.header !== false;
            working.fieldNames = extractFieldNames(tblHit.sheet, box, working.hasHeader, tblHit.table);
          }
        }
      } else {
        const box = model.parseSingleBox0(working.sourceRange);
        if (box) {
          working.fieldNames = extractFieldNames(working.sourceSheet, box, working.hasHeader !== false, null);
        }
      }
      const maxCol = working.fieldNames.length;
      if (maxCol > 0) {
        working.valueFields = working.valueFields
          .filter((vf) => vf.col < maxCol)
          .map((vf) => ({ ...vf, name: model.defaultValueFieldName(vf.agg, working.fieldNames[vf.col]) }));
        working.filters = (working.filters || []).filter((f) => f.col < maxCol);
        working.slicers = (working.slicers || [])
          .filter((s) => s.col < maxCol)
          .map((s) => ({ ...s, caption: working.fieldNames[s.col] || s.caption }));
      }
      return working;
    }

    async function refreshPivotTargets(targets, statusText) {
      if (!targets || targets.length === 0) return false;
      return enqueueWorkspaceHistoryOp(async () => {
        await flushFocusedSheetCellBeforeSwitch();
        const controller = sheetHistory?.runtime?.getController?.();
        if (controller) sheetDataStore[getActiveSheetName()] = controller.snapshotDomSheetCells();
        const protectApi = host.__EASYOFFICE_SHEET_PROTECT__;
        const touchedSheets = new Set(targets.map((t) => t.sheet));
        for (const sh of touchedSheets) {
          if (protectApi && !protectApi.guardAction(sh, "pivotTables")) return false;
        }
        const wbPayload = workbookPayload();
        const plans = [];
        for (const t of targets) {
          const held = layoutApi.pivotsOf(t.sheet).find((p) => p.name === t.name);
          if (!held) continue;
          let working = structuredClone(held);
          if (t.mutate) working = t.mutate(working);
          syncPivotLiveSource(working);
          const req = model.buildPivotRequest(wbPayload, working.sourceSheet, working.sourceRange, working);
          let result;
          try {
            result = await sheetStoreHelpers.callSheetAction(req);
          } catch (err) {
            say("피벗 새로 고침 실패: " + (err?.message || err));
            return false;
          }
          if (!result || !Array.isArray(result.rowKeys)) return false;
          const oldBox = layoutApi.pivotBox(held);
          const built = model.buildPivotSheetCells(
            result,
            working,
            Math.max(0, oldBox.r1 - 1),
            Math.max(0, oldBox.c1 - 1)
          );
          const newBox = layoutApi.pivotBox({ location: built.location });
          working.location = built.location;
          plans.push({ sheet: t.sheet, oldName: held.name, oldBox, newBox, built, working });
        }
        if (plans.length === 0) return false;
        const blocked = model.refreshBlockedBy(plans, layoutApi);
        if (blocked) {
          say(blocked);
          return false;
        }
        if (plans.some((plan) => model.coversOtherData(plan, sheetDataStore[plan.sheet], rules.refOf))) {
          const replace = await host.__EASYOFFICE_DESKTOP_BRIDGE__.confirm("replace-pivot-cells");
          if (!replace) {
            say("피벗 새로 고침 취소");
            return false;
          }
        }

        const bySheet = {};
        for (const plan of plans) {
          const prev = bySheet[plan.sheet] || [];
          bySheet[plan.sheet] = [...new Set([...prev, ...unionRefs(plan.oldBox, plan.newBox)])];
        }
        const change = sheetHistory.begin({ bySheet, parts: ["sheetLayout", "sheetRowCounts"] });
        const nextPivotsBySheet = new Map();
        for (const sh of touchedSheets) {
          nextPivotsBySheet.set(sh, [...layoutApi.pivotsOf(sh)]);
        }
        for (const plan of plans) {
          clearCellsInBox(plan.sheet, plan.oldBox);
        }
        for (const plan of plans) {
          writePivotCellsIntoSheet(plan.sheet, plan.built.cells);
          sheetRowCounts[plan.sheet] = Math.max(sheetRowCounts[plan.sheet] || 12, plan.built.rows);
          const list = nextPivotsBySheet.get(plan.sheet) || [];
          const idx = list.findIndex((p) => p.name === plan.oldName);
          if (idx >= 0) list[idx] = plan.working;
        }
        for (const [sh, list] of nextPivotsBySheet.entries()) {
          layoutApi.setPivots(sh, list);
        }
        sheetHistory.commit(change);
        await repaintActiveSheet();
        if (statusText) say(statusText);
        return true;
      });
    }

    function refreshPivot(targetPivot) {
      const p = targetPivot || pivotAtActive();
      if (!p) return Promise.resolve(false);
      return refreshPivotTargets([{ sheet: getActiveSheetName(), name: p.name }], "피벗 테이블 새로 고침");
    }

    function refreshAllPivots() {
      const targets = everyPivotEntry().map((e) => ({ sheet: e.sheet, name: e.pivot.name }));
      if (targets.length === 0) return Promise.resolve(false);
      return refreshPivotTargets(targets, "모든 피벗 테이블 새로 고침");
    }

    function deletePivot(targetPivot) {
      const p = targetPivot || pivotAtActive();
      if (!p) return Promise.resolve(false);
      const sheet = getActiveSheetName();
      return enqueueWorkspaceHistoryOp(async () => {
        await flushFocusedSheetCellBeforeSwitch();
        if (host.__EASYOFFICE_SHEET_PROTECT__?.guardAction(sheet, "pivotTables") === false) return false;
        const controller = sheetHistory?.runtime?.getController?.();
        if (controller) sheetDataStore[sheet] = controller.snapshotDomSheetCells();
        const held = layoutApi.pivotsOf(sheet).find((x) => x.name === p.name);
        if (!held) return false;
        const oldBox = layoutApi.pivotBox(held);
        const change = sheetHistory.begin({
          bySheet: { [sheet]: refsInBox1(oldBox) },
          parts: ["sheetLayout"],
        });
        clearCellsInBox(sheet, oldBox);
        layoutApi.setPivots(
          sheet,
          layoutApi.pivotsOf(sheet).filter((x) => x.name !== held.name)
        );
        host.__EASYOFFICE_SHEET_PIVOT_CHART__?.onPivotDeleted?.(held.name);
        sheetHistory.commit(change);
        await repaintActiveSheet();
        say("피벗 테이블 삭제");
        return true;
      });
    }

    function renamePivot(targetPivot, toRaw) {
      const to = String(toRaw || "").trim();
      const sheet = getActiveSheetName();
      if (!targetPivot || to === targetPivot.name) return Promise.resolve(false);
      if (!to) {
        say("피벗 테이블 이름을 입력");
        return Promise.resolve(false);
      }
      if (Array.from(to).length > 255) {
        say("이름은 255자까지");
        return Promise.resolve(false);
      }
      const dup = everyPivotEntry().some((e) => e.pivot !== targetPivot && e.pivot.name.toLowerCase() === to.toLowerCase());
      if (dup) {
        say("이미 있는 이름");
        return Promise.resolve(false);
      }
      return enqueueWorkspaceHistoryOp(async () => {
        await flushFocusedSheetCellBeforeSwitch();
        if (host.__EASYOFFICE_SHEET_PROTECT__?.guardAction(sheet, "pivotTables") === false) return false;
        const held = layoutApi.pivotsOf(sheet).find((x) => x.name === targetPivot.name);
        if (!held) return false;
        const change = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setPivots(
          sheet,
          layoutApi.pivotsOf(sheet).map((x) => (x === held ? { ...held, name: to } : x))
        );
        host.__EASYOFFICE_SHEET_PIVOT_CHART__?.onPivotRenamed?.(held.name, to);
        sheetHistory.commit(change);
        syncBar();
        host.__EASYOFFICE_SHEET_SLICER__?.syncLayer?.();
        say("피벗 테이블 이름: " + to);
        return true;
      });
    }

    function mutatePivotLayoutOnly(sheet, pivotName, mutator, statusText) {
      return enqueueWorkspaceHistoryOp(async () => {
        await flushFocusedSheetCellBeforeSwitch();
        if (host.__EASYOFFICE_SHEET_PROTECT__?.guardAction(sheet, "pivotTables") === false) return false;
        const held = layoutApi.pivotsOf(sheet).find((x) => x.name === pivotName);
        if (!held) return false;
        const nextPivot = mutator(structuredClone(held));
        if (!nextPivot) return false;
        const change = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setPivots(
          sheet,
          layoutApi.pivotsOf(sheet).map((x) => (x.name === pivotName ? nextPivot : x))
        );
        sheetHistory.commit(change);
        syncBar();
        host.__EASYOFFICE_SHEET_SLICER__?.syncLayer?.();
        if (statusText) say(statusText);
        return true;
      });
    }

    function insertPivotSlicers(sheet, pivotName, addedSlicers) {
      return mutatePivotLayoutOnly(
        sheet,
        pivotName,
        (held) => ({ ...held, slicers: [...(held.slicers || []), ...addedSlicers] }),
        "슬라이서 삽입"
      );
    }

    function updatePivotSlicerMeta(sheet, pivotName, slicerIdx, patch, statusText) {
      return mutatePivotLayoutOnly(
        sheet,
        pivotName,
        (held) => {
          if (!Array.isArray(held.slicers) || !held.slicers[slicerIdx]) return null;
          const slicers = held.slicers.map((s, idx) => (idx === slicerIdx ? { ...s, ...patch } : s));
          return { ...held, slicers };
        },
        statusText
      );
    }

    function removePivotSlicer(sheet, pivotName, slicerIdx) {
      return mutatePivotLayoutOnly(
        sheet,
        pivotName,
        (held) => {
          if (!Array.isArray(held.slicers) || !held.slicers[slicerIdx]) return null;
          return { ...held, slicers: held.slicers.filter((_, idx) => idx !== slicerIdx) };
        },
        "슬라이서 삭제"
      );
    }

    function applySlicerFilter(sheet, pivotName, fieldCol, criteria) {
      const origin = layoutApi.pivotsOf(sheet).find((p) => p.name === pivotName);
      if (!origin) return Promise.resolve(false);
      const cacheId = origin.cacheId;
      const linked = everyPivotEntry().filter(
        (e) => e.pivot === origin || (Number.isInteger(cacheId) && cacheId > 0 && e.pivot.cacheId === cacheId)
      );
      const applyFilterPatch = (working) => {
        const rest = (working.filters || []).filter((f) => f.col !== fieldCol);
        if (criteria !== null && criteria !== undefined) {
          rest.push({
            col: fieldCol,
            values: [...(criteria.values || [])],
            blank: Boolean(criteria.blank),
          });
        }
        working.filters = rest;
        return working;
      };
      const targets = linked.map((e) => ({
        sheet: e.sheet,
        name: e.pivot.name,
        mutate: applyFilterPatch,
      }));
      return refreshPivotTargets(targets, criteria ? "피벗 슬라이서 필터 적용" : "피벗 슬라이서 필터 해제");
    }

    return {
      clearCellsInBox,
      writePivotCellsIntoSheet,
      repaintActiveSheet,
      refreshPivot,
      refreshAllPivots,
      deletePivot,
      renamePivot,
      insertPivotSlicers,
      updatePivotSlicerMeta,
      removePivotSlicer,
      applySlicerFilter,
    };
  }

  host.__EASYOFFICE_SHEET_PIVOT_OPS__ = {
    refsInBox1,
    unionRefs,
    boxesOverlap1,
    createSheetPivotOps,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
