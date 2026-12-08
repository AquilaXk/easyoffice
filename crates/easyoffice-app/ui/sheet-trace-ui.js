(function (host) {
  "use strict";

  // 수식 > 수식 분석 > 참조되는 셀 추적, 참조하는 셀 추적 and 연결선 제거 (PD-448, PD-476): the arrows of the trace are drawn
  // over the cells in `#sheet-trace-layer`, one set per sheet, and live only in the window (they are not saved, not undone
  // and not sent to the engine). Supports same-sheet arrows, cross-sheet dashed arrows with a sheet icon, red arrows for
  // error cells, and automatic re-tracing after edits.
  const SVG_NS = "http://www.w3.org/2000/svg";
  const MARKER_ID = "sheet-trace-arrowhead";
  const MARKER_ERR_ID = "sheet-trace-arrowhead-error";
  const MARKER_EXT_ID = "sheet-trace-arrowhead-external";
  const REFUSALS = { scan: "수식이 너무 많아 추적할 수 없음", arrows: "연결선이 너무 많음" };

  function createSheetTraceUi(deps) {
    const {
      document,
      grid,
      sheetDataStore,
      getActiveSheetName,
      getActiveModule,
      getSelection,
      commitIfEditing,
      snapshotDomSheetCells,
      getExtent,
    } = deps;
    const traceApi = host.__EASYOFFICE_SHEET_TRACE__;
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    // The trace of each sheet: `{ at, direction, levels, arrows }`, one direction at a time as in the spreadsheet program.
    const bySheet = new Map();
    let bound = false;

    function say(text) {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = text;
    }

    const svgEl = (tag, attrs) => {
      const el = document.createElementNS(SVG_NS, tag);
      for (const [key, value] of Object.entries(attrs)) el.setAttribute(key, String(value));
      return el;
    };

    function centerOf(row, col) {
      const vp = document.getElementById("sheet-viewport");
      return {
        x: grid.ROW_HEAD_W + (grid.colLeft(col) + grid.colWidth(col) / 2) - (vp?.scrollLeft || 0),
        y: grid.HEAD_H + (grid.rowTop(row) + (grid.rowTop(row + 1) - grid.rowTop(row)) / 2) - (vp?.scrollTop || 0),
      };
    }

    function makeMarker(id, cls) {
      const marker = svgEl("marker", { id, viewBox: "0 0 10 10", refX: 9, refY: 5, markerWidth: 7, markerHeight: 7, orient: "auto-start-reverse" });
      marker.appendChild(svgEl("path", { d: "M0 0L10 5L0 10z", class: cls }));
      return marker;
    }

    function arrowHeadDefs() {
      const defs = svgEl("defs", {});
      defs.appendChild(makeMarker(MARKER_ID, "sheet-trace-head"));
      defs.appendChild(makeMarker(MARKER_ERR_ID, "sheet-trace-head sheet-trace-error"));
      defs.appendChild(makeMarker(MARKER_EXT_ID, "sheet-trace-head sheet-trace-external-head"));
      return defs;
    }

    // The box on the screen of the layer: its left, top, width and height.
    function rectOf(box) {
      const vp = document.getElementById("sheet-viewport");
      return {
        x: grid.ROW_HEAD_W + grid.colLeft(box.c1) - (vp?.scrollLeft || 0),
        y: grid.HEAD_H + grid.rowTop(box.r1) - (vp?.scrollTop || 0),
        width: grid.colLeft(box.c2 + 1) - grid.colLeft(box.c1),
        height: grid.rowTop(box.r2 + 1) - grid.rowTop(box.r1),
      };
    }

    function drawSheetIcon(svg, x, y, arrow) {
      const g = svgEl("g", {
        class: "sheet-trace-sheet-icon" + (arrow.isError ? " sheet-trace-error" : ""),
        transform: `translate(${x - 8},${y - 7})`,
        "data-external-refs": arrow.refs.map((r) => r.sheet + "!" + r.ref).join(", "),
      });
      g.appendChild(svgEl("rect", { class: "sheet-trace-icon-bg", x: 0, y: 0, width: 16, height: 14, rx: 1.5 }));
      g.appendChild(svgEl("line", { class: "sheet-trace-icon-grid", x1: 0, y1: 5, x2: 16, y2: 5 }));
      g.appendChild(svgEl("line", { class: "sheet-trace-icon-grid", x1: 0, y1: 9.5, x2: 16, y2: 9.5 }));
      g.appendChild(svgEl("line", { class: "sheet-trace-icon-grid", x1: 6, y1: 5, x2: 6, y2: 14 }));
      g.appendChild(svgEl("line", { class: "sheet-trace-icon-grid", x1: 11, y1: 5, x2: 11, y2: 14 }));
      const title = svgEl("title", {});
      title.textContent = arrow.refs.map((r) => r.sheet + "!" + r.ref).join(", ");
      g.appendChild(title);
      svg.appendChild(g);
    }

    // Cross-sheet reference: dashed line connected to a miniature sheet icon near the anchor cell.
    function drawExternalArrow(svg, arrow) {
      const anchor = centerOf(arrow.anchor.row, arrow.anchor.col);
      const isPrec = arrow.direction === "precedents";
      const iconPos = {
        x: Math.max(grid.ROW_HEAD_W + 12, anchor.x + (isPrec ? -36 : 36)),
        y: Math.max(grid.HEAD_H + 10, anchor.y + (isPrec ? -22 : 22)),
      };
      const start = isPrec ? iconPos : anchor;
      const end = isPrec ? anchor : iconPos;
      const cls = "sheet-trace-line sheet-trace-external" + (arrow.isError ? " sheet-trace-error" : "");
      const marker = arrow.isError ? MARKER_ERR_ID : MARKER_EXT_ID;
      svg.appendChild(svgEl("line", {
        class: cls,
        x1: start.x,
        y1: start.y,
        x2: end.x,
        y2: end.y,
        "marker-end": `url(#${marker})`,
        "data-external-refs": arrow.refs.map((r) => r.sheet + "!" + r.ref).join(", "),
      }));
      drawSheetIcon(svg, iconPos.x, iconPos.y, arrow);
    }

    // The line leaves the middle of the cells it reads (the range is outlined) and ends with the arrowhead on the formula.
    function drawArrow(svg, arrow) {
      if (arrow.kind === "external") {
        drawExternalArrow(svg, arrow);
        return;
      }
      const { from, to, isError } = arrow;
      const errCls = isError ? " sheet-trace-error" : "";
      const marker = isError ? MARKER_ERR_ID : MARKER_ID;
      const area = rectOf(from);
      const start = { x: area.x + area.width / 2, y: area.y + area.height / 2 };
      const end = centerOf(to.row, to.col);
      if (from.r1 !== from.r2 || from.c1 !== from.c2) {
        svg.appendChild(svgEl("rect", { class: "sheet-trace-range" + errCls, ...area }));
      }
      svg.appendChild(svgEl("line", {
        class: "sheet-trace-line" + errCls,
        x1: start.x,
        y1: start.y,
        x2: end.x,
        y2: end.y,
        "marker-end": `url(#${marker})`,
      }));
      svg.appendChild(svgEl("circle", { class: "sheet-trace-dot" + errCls, cx: start.x, cy: start.y, r: 3 }));
    }

    function render() {
      const layer = document.getElementById("sheet-trace-layer");
      if (!layer) return;
      const trace = bySheet.get(getActiveSheetName());
      layer.textContent = "";
      layer.hidden = getActiveModule() !== "SHEET" || !trace || trace.arrows.length === 0;
      if (layer.hidden) return;
      const svg = svgEl("svg", { class: "sheet-trace-svg", "aria-hidden": "true" });
      svg.appendChild(arrowHeadDefs());
      for (const arrow of trace.arrows) drawArrow(svg, arrow);
      layer.appendChild(svg);
    }

    function computeTrace(sheet, at, direction, levels) {
      const activeMap = snapshotDomSheetCells();
      const sheets = sheetDataStore ? { ...sheetDataStore, [sheet]: activeMap } : { [sheet]: activeMap };
      return traceApi.trace({
        map: activeMap,
        sheets,
        sheetName: sheet,
        at,
        direction,
        levels,
        extent: getExtent(),
        parseRef: grid.parseRef,
        refOf: grid.refOf,
      });
    }

    // Recomputes active sheet's existing trace arrows after cell edits, recalculation, or layout changes (PD-476).
    function refresh() {
      if (getActiveModule() !== "SHEET") return;
      const sheet = getActiveSheetName();
      const saved = bySheet.get(sheet);
      if (!saved) {
        render();
        return;
      }
      const result = computeTrace(sheet, saved.at, saved.direction, saved.levels);
      if (result.refused || result.arrows.length === 0) {
        bySheet.delete(sheet);
      } else {
        bySheet.set(sheet, { ...saved, arrows: result.arrows });
      }
      render();
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      document.getElementById("sheet-viewport")?.addEventListener("scroll", render);
      layoutApi?.onChange(() => refresh());
    }

    // One click: the first on a cell shows the direct links, each next one on the same cell and direction follows one step more.
    function run(direction) {
      ensureBound();
      commitIfEditing();
      const sheet = getActiveSheetName();
      const sel = getSelection();
      const at = { row: sel.ar, col: sel.ac };
      const last = bySheet.get(sheet);
      const again = last && last.direction === direction && last.at.row === at.row && last.at.col === at.col;
      const levels = again ? last.levels + 1 : 1;
      const result = computeTrace(sheet, at, direction, levels);
      if (result.refused) {
        say(REFUSALS[result.refused]);
        return Promise.resolve(false);
      }
      if (result.arrows.length === 0 || (again && result.arrows.length === last.arrows.length)) {
        say(direction === "precedents" ? "추적할 참조되는 셀이 없음" : "추적할 참조하는 셀이 없음");
        return Promise.resolve(false);
      }
      bySheet.set(sheet, { at, direction, levels, arrows: result.arrows });
      render();
      say(result.arrows.length + "개 연결선");
      return Promise.resolve(true);
    }

    function clear() {
      ensureBound();
      bySheet.delete(getActiveSheetName());
      render();
      say("연결선 제거");
      return Promise.resolve(true);
    }

    return {
      actions: { "trace-precedents": () => run("precedents"), "trace-dependents": () => run("dependents"), "trace-clear": clear },
      syncLayer: render,
      refresh,
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_TRACE_UI__ = createSheetTraceUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
