// Spreadsheet floating chart card positioning (`sheet-slicer.js`) and chart data editing modal (`차트 데이터 편집`).

(function (host) {
  "use strict";

  // A distance the pointer moved on the screen, in the px of the zoomed sheet (PD-456).
  const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;

  const MIN_WIDTH = 180;
  const MAX_WIDTH = 1600;
  const MIN_HEIGHT = 140;
  const MAX_HEIGHT = 1200;
  const MAX_SIZE = 8192;
  const MAX_POS = 50000000;
  const DIALOG_LEGENDS = new Set(["right", "bottom", "top", "none"]);

  function createSheetChartUi(deps) {
    const {
      document,
      grid,
      sheetDataStore,
      getActiveSheetName,
      getActiveModule,
      getSelectionRange,
      getExtent,
      snapshotDomSheetCells,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      focusAnchor,
    } = deps;

    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const arrangeApi = () => host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__;
    const svgApi = host.__EASYOFFICE_SHEET_CHART_SVG__;
    const refs = host.__EASYOFFICE_SHEET_REFS__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let scrollBound = false;
    let editingChartId = null;
    let selectedChartId = null;
    let activeDrag = null;

    function isProtected(sheet, notifyUser) {
      const protectApi = host.__EASYOFFICE_SHEET_PROTECT__;
      if (!protectApi?.isOn(sheet)) return false;
      if (notifyUser) protectApi.alertBlocked?.();
      return true;
    }

    function setStatus(msg) {
      const el = $("sheet-chart-status");
      if (el) el.textContent = msg || "";
    }

    // The anchor of a rectangle of the content of the grid, `left` and `top` in px from the top left of the first cell (a chart sits on
    // its cells like a picture, PD-299). `editAs`: the kind of the anchor it replaces, two-cell for a new chart.
    function anchorFromRect(rawLeft, rawTop, rawWidth, rawHeight, editAs = "twoCell") {
      const left = Math.max(0, Math.min(MAX_POS, Math.round(Number(rawLeft) || 0)));
      const top = Math.max(0, Math.min(MAX_POS, Math.round(Number(rawTop) || 0)));
      // The size is the engine's limit only: the 180x140 to 1600x1200 of a chart a user drags to is for the resize drag, so a chart
      // that is moved keeps the size it has.
      const width = Math.max(1, Math.min(MAX_SIZE, Math.round(Number(rawWidth) || 420)));
      const height = Math.max(1, Math.min(MAX_SIZE, Math.round(Number(rawHeight) || 260)));
      return { ...grid.anchorAt(left, top, width, height), left, top, width, height, editAs };
    }

    // Where the chart is in the content of the grid and how large it is: as large as its cells for a two-cell anchor, so it
    // grows and shrinks with the rows and columns.
    function rectOf(anchor) {
      return grid.contentRectOf(anchor, anchor);
    }

    function screenPosOf(gx, gy) {
      const vp = $("sheet-viewport");
      return { left: grid.ROW_HEAD_W + gx - (vp?.scrollLeft || 0), top: grid.HEAD_H + gy - (vp?.scrollTop || 0) };
    }

    function formatRangeBox(box) {
      const a = refs.refOf(box.r1, box.c1);
      const b = refs.refOf(box.r2, box.c2);
      return a === b ? a : a + ":" + b;
    }

    function detectDefaultRange(sheet) {
      snapshotDomSheetCells?.();
      const rawSel = getSelectionRange?.() || { r1: 1, c1: 1, r2: 1, c2: 1 };
      const sel = {
        r1: Math.min(rawSel.r1, rawSel.r2),
        c1: Math.min(rawSel.c1, rawSel.c2),
        r2: Math.max(rawSel.r1, rawSel.r2),
        c2: Math.max(rawSel.c1, rawSel.c2),
      };
      if (sel.r2 > sel.r1 || sel.c2 > sel.c1) return formatRangeBox(sel);
      const map = sheetDataStore[sheet] || {};
      const has = (r, c) => {
        const entry = map[refs.refOf(r, c)];
        return Boolean(entry && String(entry.value ?? entry.formula ?? "").trim() !== "");
      };
      const ext = getExtent?.() || { rows: 60, cols: 26 };
      const filterCore = host.__EASYOFFICE_SHEET_FILTER_CORE__;
      const expanded = filterCore?.regionFrom ? filterCore.regionFrom(sel, has, ext) : sel;
      if (expanded && (expanded.r2 > expanded.r1 || expanded.c2 > expanded.c1)) {
        return formatRangeBox(expanded);
      }
      if (has(sel.r1, sel.c1)) return refs.refOf(sel.r1, sel.c1);
      return refs.refOf(sel.r1, sel.c1) + ":" + refs.refOf(Math.min(grid.MAX_ROWS, sel.r1 + 4), Math.min(grid.MAX_COLS, sel.c1 + 2));
    }

    function commitChartsMutation(sheet, nextCharts, nextArrange) {
      return enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        if (nextArrange !== undefined) {
          layoutApi.setFloatingObjects(sheet, { charts: nextCharts, objectArrange: nextArrange });
        } else {
          layoutApi.setCharts(sheet, nextCharts);
        }
        sheetHistory.commit(step);
      });
    }

    function openChartDialog(chartId = null) {
      ensureBound();
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const charts = layoutApi.chartsOf(sheet);
      const existing = chartId ? charts.find((c) => c.id === chartId) || null : null;
      editingChartId = existing ? existing.id : null;

      const titleEl = $("sheet-chart-title");
      if (titleEl) titleEl.textContent = existing ? "차트 데이터 편집" : "차트 삽입";
      const deleteBtn = $("btn-sheet-chart-delete");
      if (deleteBtn) deleteBtn.hidden = !existing;

      kit.setSelect("sheet-chart-type", existing ? existing.chartType : "column");
      kit.setVal("sheet-chart-range", existing ? existing.dataRange : detectDefaultRange(sheet));
      kit.setVal("sheet-chart-heading", existing ? existing.title : "");
      const legendVal = existing && DIALOG_LEGENDS.has(existing.legend) ? existing.legend : "right";
      kit.setSelect("sheet-chart-legend", legendVal);
      kit.setChecked("sheet-chart-switch", Boolean(existing?.switchRowCol));
      kit.setVal("sheet-chart-alt", existing?.alt || "");
      host.__EASYOFFICE_SHEET_CHART_FORMAT__?.fillDialog(kit, existing);
      renderComboRows(existing?.comboSeries);
      setStatus("");

      if (!kit.openDialog("sheet-chart-dialog")) return false;
      $("btn-sheet-chart-ok")?.focus?.();
      return true;
    }

    const COMBO_KIND_OPTIONS = [["column", "세로 막대형"], ["line", "꺾은선형"], ["area", "영역형"]];

    function readComboRows() {
      const list = $("sheet-chart-combo-list");
      if (!list || $("sheet-chart-combo-wrap")?.hidden) return null;
      const selects = list.querySelectorAll("select[data-combo-kind]");
      if (selects.length === 0) return null;
      const specs = [];
      selects.forEach((sel, i) => {
        const sec = $("sheet-chart-combo-sec-" + i);
        specs.push({ kind: sel.value || (i === 0 ? "column" : "line"), secondaryAxis: Boolean(sec?.checked) });
      });
      return specs;
    }

    function renderComboRows(savedSpecs) {
      const wrap = $("sheet-chart-combo-wrap");
      const list = $("sheet-chart-combo-list");
      if (!wrap || !list) return;
      const isCombo = (kit.val("sheet-chart-type") || "column") === "combo";
      wrap.hidden = !isCombo;
      if (!isCombo) {
        host.__EASYOFFICE_CUSTOM_SELECT__?.closeOpenIn?.(list);
        list.replaceChildren();
        return;
      }
      const prev = savedSpecs || readComboRows() || [];
      const sheet = getActiveSheetName();
      const dataRange = kit.val("sheet-chart-range").trim();
      const switchRowCol = kit.checked("sheet-chart-switch");
      const derived = svgApi.deriveChartSeries({ chartType: "combo", dataRange, switchRowCol }, sheet, sheetDataStore);
      const names = (derived.length > 0 ? derived.map((s, i) => s.name || "계열 " + (i + 1)) : ["계열 1", "계열 2"]).slice(0, 32);
      host.__EASYOFFICE_CUSTOM_SELECT__?.closeOpenIn?.(list);
      list.replaceChildren();
      names.forEach((name, i) => {
        const spec = prev[i] || { kind: i === 0 ? "column" : "line", secondaryAxis: false };
        const row = document.createElement("div");
        row.className = "dialog-row";
        const label = document.createElement("label");
        label.className = "dialog-label";
        label.htmlFor = "sheet-chart-combo-kind-" + i;
        label.textContent = name;
        const select = document.createElement("select");
        select.id = "sheet-chart-combo-kind-" + i;
        select.className = "sb-combo dialog-select";
        select.setAttribute("data-combo-kind", String(i));
        for (const [val, text] of COMBO_KIND_OPTIONS) {
          const opt = document.createElement("option");
          opt.value = val;
          opt.textContent = text;
          if (val === spec.kind) opt.selected = true;
          select.appendChild(opt);
        }
        select.value = spec.kind;
        const cbLabel = document.createElement("label");
        cbLabel.className = "dialog-checkbox";
        const cb = document.createElement("input");
        cb.id = "sheet-chart-combo-sec-" + i;
        cb.type = "checkbox";
        cb.setAttribute("data-combo-sec", String(i));
        cb.checked = Boolean(spec.secondaryAxis);
        cbLabel.appendChild(cb);
        cbLabel.appendChild(document.createTextNode(" 보조 축"));
        row.appendChild(label);
        row.appendChild(select);
        row.appendChild(cbLabel);
        list.appendChild(row);
      });
      host.__EASYOFFICE_CUSTOM_SELECT__?.enhanceCustomSelects?.(document, list);
    }

    async function handleSubmit() {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) {
        kit.closeDialog("sheet-chart-dialog");
        return;
      }
      snapshotDomSheetCells?.();
      const chartType = kit.val("sheet-chart-type") || "column";
      const dataRange = kit.val("sheet-chart-range").trim();
      const title = kit.val("sheet-chart-heading").trim().slice(0, 160);
      const legend = DIALOG_LEGENDS.has(kit.val("sheet-chart-legend")) ? kit.val("sheet-chart-legend") : "right";
      const switchRowCol = kit.checked("sheet-chart-switch");
      const alt = layoutApi.trimUtf8(kit.val("sheet-chart-alt").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim(), 1024);

      const parsedBox = svgApi.parseSheetRangeRef(dataRange, sheet);
      if (!parsedBox) {
        setStatus("유효한 데이터 범위를 입력하세요.");
        return;
      }
      const fmtApi = host.__EASYOFFICE_SHEET_CHART_FORMAT__;
      const fmtRead = fmtApi ? fmtApi.readDialog(kit) : { format: {} };
      if (fmtRead.error) {
        setStatus(fmtRead.error);
        return;
      }
      const comboSeries = chartType === "combo" ? readComboRows() : null;
      const mergedFormat = comboSeries ? { ...(fmtRead.format || {}), comboSeries } : (fmtRead.format || {});

      const current = layoutApi.chartsOf(sheet);
      try {
        let nextCharts;
        if (editingChartId) {
          const idx = current.findIndex((c) => c.id === editingChartId);
          if (idx < 0) {
            kit.closeDialog("sheet-chart-dialog");
            return;
          }
          const prev = current[idx];
          const series = svgApi.deriveChartSeries({ chartType, dataRange, switchRowCol }, sheet, sheetDataStore);
          const updated = {
            ...prev,
            chartType,
            title,
            dataRange,
            switchRowCol,
            legend,
          };
          if (alt) updated.alt = alt;
          else delete updated.alt;
          fmtApi?.applyFormatToChart(updated, mergedFormat);
          if (series.length > 0) updated.series = series;
          else delete updated.series;
          nextCharts = current.slice();
          nextCharts[idx] = updated;
          selectedChartId = updated.id;
        } else {
          if (current.length >= layoutApi.MAX_CHARTS_PER_SHEET) {
            setStatus("시트당 차트 수 한도(" + layoutApi.MAX_CHARTS_PER_SHEET + "개)를 초과했습니다.");
            return;
          }
          const baseLeft = grid.colLeft(Math.min(grid.MAX_COLS, parsedBox.c2 + 1)) + 16 + (current.length % 4) * 24;
          const baseTop = grid.rowTop(parsedBox.r1) + 4 + (current.length % 4) * 20;
          const created = svgApi.createChartModel({
            sheetName: sheet,
            sheetDataStore,
            existingCharts: current,
            spec: { chartType, dataRange, title, legend, switchRowCol, alt, ...mergedFormat },
            anchorFromRect: (_l, _t, w, h) => anchorFromRect(baseLeft, baseTop, w, h),
          });
          nextCharts = [...current, created];
          selectedChartId = created.id;
        }
        await commitChartsMutation(sheet, nextCharts);
        if (selectedChartId) arrangeApi()?.setSelectedIds([selectedChartId]);
        editingChartId = null;
        kit.closeDialog("sheet-chart-dialog");
        focusAnchor?.();
      } catch (err) {
        setStatus(err?.message || "차트를 저장할 수 없습니다.");
      }
    }

    async function deleteChartById(chartId) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const current = layoutApi.chartsOf(sheet);
      const next = current.filter((c) => c.id !== chartId);
      if (next.length === current.length) return false;
      if (selectedChartId === chartId) selectedChartId = null;
      const arr = arrangeApi();
      const nextArrange = arr ? arr.pruneArrangeWithout(sheet, chartId) : undefined;
      await commitChartsMutation(sheet, next, nextArrange);
      focusAnchor?.();
      return true;
    }

    function finishDrag() {
      if (!activeDrag) return;
      const drag = activeDrag;
      activeDrag = null;
      document.removeEventListener("mousemove", onDragMove);
      document.removeEventListener("mouseup", onDragEnd);
      const arr = arrangeApi();
      if (!drag.moved) {
        if (!drag.shiftKey && arr && arr.getSelectedIds().length > 1) {
          arr.selectObject(drag.chartId, { additive: false });
        }
        return;
      }
      if (isProtected(drag.sheet, false)) {
        syncLayer();
        return;
      }
      if (drag.kind === "move" && arr && arr.getSelectedIds().length > 1 && arr.isSelected(drag.chartId)) {
        const dx = drag.left - drag.origLeft;
        const dy = drag.top - drag.origTop;
        void arr.moveSelectedBy(drag.sheet, dx, dy).catch(() => {});
        return;
      }
      const current = layoutApi.chartsOf(drag.sheet);
      const idx = current.findIndex((c) => c.id === drag.chartId);
      if (idx < 0) return;
      const prev = current[idx].anchor;
      const nextAnchor = anchorFromRect(drag.left, drag.top, drag.width, drag.height, prev.editAs);
      const was = rectOf(prev);
      if (was.gx === nextAnchor.left && was.gy === nextAnchor.top && was.w === nextAnchor.width && was.h === nextAnchor.height) {
        return;
      }
      const nextCharts = current.slice();
      nextCharts[idx] = { ...current[idx], anchor: nextAnchor };
      void commitChartsMutation(drag.sheet, nextCharts).catch(() => {});
    }

    function onDragMove(ev) {
      if (!activeDrag) return;
      const dx = layoutPx((Number(ev.clientX) || 0) - activeDrag.startX);
      const dy = layoutPx((Number(ev.clientY) || 0) - activeDrag.startY);
      if (dx === 0 && dy === 0 && !activeDrag.moved) return;
      activeDrag.moved = true;
      if (activeDrag.kind === "move") {
        activeDrag.left = Math.max(0, Math.min(MAX_POS, Math.round(activeDrag.origLeft + dx)));
        activeDrag.top = Math.max(0, Math.min(MAX_POS, Math.round(activeDrag.origTop + dy)));
        const pos = screenPosOf(activeDrag.left, activeDrag.top);
        activeDrag.card.style.left = pos.left + "px";
        activeDrag.card.style.top = pos.top + "px";
      } else {
        activeDrag.width = Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, Math.round(activeDrag.origWidth + dx)));
        activeDrag.height = Math.max(MIN_HEIGHT, Math.min(MAX_HEIGHT, Math.round(activeDrag.origHeight + dy)));
        activeDrag.card.style.width = activeDrag.width + "px";
        activeDrag.card.style.height = activeDrag.height + "px";
        const body = activeDrag.card.querySelector(".sheet-chart-body");
        if (body) {
          const bodyH = Math.max(60, activeDrag.height - 28);
          body.replaceChildren(
            svgApi.renderChartSvg({
              document,
              chart: { ...activeDrag.chart, anchor: { ...activeDrag.chart.anchor, width: activeDrag.width, height: activeDrag.height } },
              sheetName: activeDrag.sheet,
              sheetDataStore,
              width: activeDrag.width - 2,
              height: bodyH,
            })
          );
        }
      }
    }

    function onDragEnd(ev) {
      if (activeDrag && ev) onDragMove(ev);
      finishDrag();
    }

    function startDrag(kind, ev, sheet, chart, card) {
      if (ev.button !== undefined && ev.button !== 0) return;
      if (isProtected(sheet, true)) return;
      ev.preventDefault?.();
      ev.stopPropagation?.();
      selectedChartId = chart.id;
      const arr = arrangeApi();
      if (arr) {
        if (ev.shiftKey) arr.selectObject(chart.id, { additive: true });
        else if (!arr.isSelected(chart.id)) arr.selectObject(chart.id, { additive: false });
      }
      const rect = rectOf(chart.anchor);
      activeDrag = {
        kind,
        sheet,
        chartId: chart.id,
        chart,
        card,
        shiftKey: Boolean(ev.shiftKey),
        startX: Number(ev.clientX) || 0,
        startY: Number(ev.clientY) || 0,
        origLeft: rect.gx,
        origTop: rect.gy,
        origWidth: rect.w,
        origHeight: rect.h,
        left: rect.gx,
        top: rect.gy,
        width: rect.w,
        height: rect.h,
        moved: false,
      };
      document.addEventListener("mousemove", onDragMove);
      document.addEventListener("mouseup", onDragEnd);
    }

    function renderCard(sheet, chart) {
      const arr = arrangeApi();
      const isSel = arr ? arr.isSelected(chart.id) : selectedChartId === chart.id;
      const card = document.createElement("div");
      card.className = "sheet-chart-card" + (isSel ? " is-selected" : "");
      card.dataset.chartId = chart.id;
      card.dataset.chartType = chart.chartType;
      card.tabIndex = 0;
      card.setAttribute("role", "region");
      const labelTitle = chart.title || svgApi.CHART_TYPE_LABELS[chart.chartType] || "차트";
      card.setAttribute("aria-label", "차트: " + labelTitle);
      const rect = rectOf(chart.anchor);
      const pos = screenPosOf(rect.gx, rect.gy);
      card.style.left = pos.left + "px";
      card.style.top = pos.top + "px";
      card.style.width = rect.w + "px";
      card.style.height = rect.h + "px";
      card.style.zIndex = String(arr ? arr.zIndexOf(sheet, chart.id) : 10);

      const head = document.createElement("div");
      head.className = "sheet-chart-head";
      const heading = document.createElement("span");
      heading.className = "sheet-chart-card-title";
      heading.textContent = labelTitle;
      head.appendChild(heading);
      if (chart.pivotSource) {
        const badge = document.createElement("span");
        badge.className = "sheet-pivot-chart-badge";
        badge.dataset.pivotSource = chart.pivotSource;
        badge.textContent = "피벗";
        head.appendChild(badge);
      }

      const actions = document.createElement("div");
      actions.className = "sheet-chart-actions";

      const editBtn = document.createElement("button");
      editBtn.type = "button";
      editBtn.className = "sheet-chart-btn";
      editBtn.dataset.chartAct = "edit";
      editBtn.title = "편집";
      editBtn.setAttribute("aria-label", "편집");
      editBtn.textContent = "편집";
      editBtn.addEventListener("click", (ev) => {
        ev.stopPropagation?.();
        openChartDialog(chart.id);
      });

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "sheet-chart-btn";
      delBtn.dataset.chartAct = "delete";
      delBtn.title = "삭제";
      delBtn.setAttribute("aria-label", "삭제");
      delBtn.textContent = "삭제";
      delBtn.addEventListener("click", (ev) => {
        ev.stopPropagation?.();
        void deleteChartById(chart.id).catch(() => {});
      });

      actions.appendChild(editBtn);
      actions.appendChild(delBtn);
      head.appendChild(actions);

      head.addEventListener("mousedown", (ev) => {
        if (ev.target?.closest?.("button")) return;
        card.focus?.();
        startDrag("move", ev, sheet, chart, card);
      });

      const body = document.createElement("div");
      body.className = "sheet-chart-body";
      const bodyH = Math.max(60, rect.h - 28);
      body.appendChild(
        svgApi.renderChartSvg({
          document,
          chart,
          sheetName: sheet,
          sheetDataStore,
          width: Math.max(120, rect.w - 2),
          height: bodyH,
        })
      );

      const resize = document.createElement("span");
      resize.className = "sheet-chart-resize";
      resize.setAttribute("aria-hidden", "true");
      resize.addEventListener("mousedown", (ev) => {
        startDrag("resize", ev, sheet, chart, card);
      });

      card.addEventListener("mousedown", (ev) => {
        selectedChartId = chart.id;
        const arr = arrangeApi();
        if (arr) {
          if (ev.shiftKey) arr.selectObject(chart.id, { additive: true });
          else if (!arr.isSelected(chart.id)) arr.selectObject(chart.id, { additive: false });
        }
      });
      card.addEventListener("dblclick", (ev) => {
        if (ev.target?.closest?.("button")) return;
        openChartDialog(chart.id);
      });
      card.addEventListener("keydown", (ev) => {
        if (ev.key === "Delete" || ev.key === "Backspace") {
          ev.preventDefault?.();
          ev.stopPropagation?.();
          void deleteChartById(chart.id).catch(() => {});
        } else if (ev.key === "Enter") {
          ev.preventDefault?.();
          openChartDialog(chart.id);
        }
      });

      card.appendChild(head);
      card.appendChild(body);
      card.appendChild(resize);
      return card;
    }

    // The cards stay on their cells when the grid scrolls.
    function syncScrollPositions() {
      const layer = $("sheet-chart-layer");
      if (!layer || layer.hidden) return;
      const byId = new Map(layoutApi.chartsOf(getActiveSheetName()).map((c) => [c.id, c]));
      for (const card of layer.querySelectorAll(".sheet-chart-card")) {
        const chart = byId.get(card.dataset.chartId);
        if (!chart || activeDrag?.chartId === chart.id) continue;
        const rect = rectOf(chart.anchor);
        const pos = screenPosOf(rect.gx, rect.gy);
        card.style.left = pos.left + "px";
        card.style.top = pos.top + "px";
      }
    }

    function syncLayer() {
      // The sparklines in the cells follow the data as the charts do (PD-406).
      host.__EASYOFFICE_SHEET_SPARK__?.repaintView();
      const layer = $("sheet-chart-layer");
      if (!layer) return;
      if (getActiveModule && getActiveModule() !== "SHEET") {
        layer.replaceChildren();
        layer.hidden = true;
        return;
      }
      const sheet = getActiveSheetName();
      const arr = arrangeApi();
      const charts = layoutApi.chartsOf(sheet).filter((c) => !(arr && arr.isHidden(sheet, c.id)));
      if (!charts.length) {
        layer.replaceChildren();
        layer.hidden = true;
        return;
      }
      const cards = charts.map((chart) => renderCard(sheet, chart));
      layer.replaceChildren(...cards);
      layer.hidden = false;
      // The grid is there once a chart is: the cards follow its scroll.
      if (!scrollBound) {
        const viewport = $("sheet-viewport");
        viewport?.addEventListener("scroll", syncScrollPositions);
        scrollBound = Boolean(viewport);
      }
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      $("btn-sheet-chart-ok")?.addEventListener("click", () => {
        void handleSubmit().catch(() => {});
      });
      $("btn-sheet-chart-delete")?.addEventListener("click", () => {
        const id = editingChartId;
        editingChartId = null;
        kit.closeDialog("sheet-chart-dialog");
        if (id) void deleteChartById(id).catch(() => {});
      });
      $("sheet-chart-type")?.addEventListener("change", () => renderComboRows());
      $("sheet-chart-range")?.addEventListener("change", () => renderComboRows());
      $("sheet-chart-switch")?.addEventListener("change", () => renderComboRows());
      const dialog = $("sheet-chart-dialog");
      dialog?.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" && (ev.target?.id === "sheet-chart-range" || ev.target?.id === "sheet-chart-heading")) {
          ev.preventDefault?.();
          void handleSubmit().catch(() => {});
        }
      });
      layoutApi.onChange(syncLayer);
    }

    ensureBound();
    const api = { openChartDialog, syncLayer, ensureBound, anchorFromRect };
    host.__EASYOFFICE_SHEET_CHART_UI__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_CHART_UI__ = createSheetChartUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
