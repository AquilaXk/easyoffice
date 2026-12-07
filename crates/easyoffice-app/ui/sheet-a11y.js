(function (host) {
  "use strict";

  // 접근성 검사 (PD-463, PD-472) of the sheet window: one pass over the workbook's sheets. The rules it can decide: 시트 탭에는
  // 적절한 이름 (`Sheet<N>` / `시트 <N>` and blank sheets in a multi-sheet workbook), 그림·도형·차트 대체 텍스트, 표 머리글
  // (tables without a header row), 표 구조 (merged cells), 음수 빨간색 전용 서식, 텍스트와 배경의 대비 (cells with a font
  // color of their own against their fill or white). The cell scan stops at `LIMITS.cells`, so a hostile workbook costs one
  // bounded pass.

  const core = () => host.__EASYOFFICE_A11Y_CORE__;
  const DEFAULT_CELL_BACKGROUND = "FFFFFF";
  const DEFAULT_SIZE_PT = 11;

  function createSheetA11y(deps, dialogs = {}) {
    const { openImageDialog, openShapeDialog, openChartDialog } = dialogs;
    const { sheetDataStore, getActiveSheetName, snapshotDomSheetCells, switchSheet, selectRange } = deps;
    const layout = host.__EASYOFFICE_SHEET_LAYOUT__;
    const refs = () => host.__EASYOFFICE_SHEET_REFS__;

    // The live cell model of the shown sheet, the stored one of the others.
    const cellsOf = (name) => (name === getActiveSheetName() && snapshotDomSheetCells ? snapshotDomSheetCells() : sheetDataStore[name]) || {};

    function contrastOf(entry) {
      const style = entry?.style;
      if (!style?.fontColor || !String(entry.value ?? "").trim()) return null;
      const bg = style.fill || DEFAULT_CELL_BACKGROUND;
      if (!core().lowContrast(style.fontColor, bg, core().cssSizePt(style.fontSize, DEFAULT_SIZE_PT), core().isBoldWeight(style.fontWeight))) return null;
      return core().contrastRatio(core().parseColor(style.fontColor), core().parseColor(bg)).toFixed(1);
    }

    function isNegativeRedOnlyCell(entry) {
      const numFmt = entry?.style?.numFmt;
      if (!numFmt) return false;
      const raw = String(entry?.value ?? "").trim();
      if (!raw) return false;
      const num = Number(raw);
      return Number.isFinite(num) && num < 0 && core().isNegativeRedOnlyFormat(numFmt);
    }

    // Returns `{ ok, hasContent, capped }`; `ok` is false when the collector is full.
    function collectCells(collector, sheet, scanned) {
      const map = cellsOf(sheet);
      let hasContent = false;
      for (const ref of Object.keys(map)) {
        if (scanned.count >= core().LIMITS.cells) return { ok: true, hasContent, capped: true };
        scanned.count += 1;
        const entry = map[ref];
        if (!hasContent && String(entry?.value ?? entry?.formula ?? "").trim() !== "") hasContent = true;
        const ratio = contrastOf(entry);
        if (ratio && !collector.add({ rule: "contrast", where: `${sheet} ${ref} (대비 ${ratio}:1)`, target: { sheet, ref } })) return { ok: false, hasContent, capped: false };
        if (isNegativeRedOnlyCell(entry) && !collector.add({ rule: "negativeRedOnly", where: `${sheet} ${ref}`, target: { sheet, ref } })) return { ok: false, hasContent, capped: false };
      }
      return { ok: true, hasContent, capped: false };
    }

    function collectObjects(collector, sheet) {
      const images = layout.imagesOf?.(sheet) ?? [];
      const shapes = layout.shapesOf?.(sheet) ?? [];
      const charts = layout.chartsOf?.(sheet) ?? [];
      const tables = layout.tablesOf?.(sheet) ?? [];
      const pivots = layout.pivotsOf?.(sheet) ?? [];
      const hasObjects = images.length > 0 || shapes.length > 0 || charts.length > 0 || tables.length > 0 || pivots.length > 0;
      for (const image of images) {
        if (core().altProblem(image.alt) && !collector.add({ rule: "altText", where: `${sheet} 그림 ${image.name}`, target: { sheet, imageId: image.id } })) return { ok: false, hasObjects };
      }
      for (const shape of shapes) {
        const label = String(shape.text || "").trim() || shape.id;
        if (core().altProblem(shape.alt) && !collector.add({ rule: "altText", where: `${sheet} 도형 ${label}`, target: { sheet, shapeId: shape.id } })) return { ok: false, hasObjects };
      }
      for (const chart of charts) {
        const label = String(chart.title || "").trim() || chart.id;
        if (core().altProblem(chart.alt) && !collector.add({ rule: "altText", where: `${sheet} 차트 ${label}`, target: { sheet, chartId: chart.id } })) return { ok: false, hasObjects };
      }
      for (const table of tables) {
        if (table.header === false && !collector.add({ rule: "tableHeader", where: `${sheet} 표 ${table.name}`, target: { sheet, ref: table.range } })) return { ok: false, hasObjects };
      }
      for (const merge of layout.get(sheet)?.merges ?? []) {
        const ref = refs().refOf(merge.r1, merge.c1);
        if (!collector.add({ rule: "simpleTable", where: `${sheet} 병합한 셀 ${ref}`, target: { sheet, ref } })) return { ok: false, hasObjects };
      }
      return { ok: true, hasObjects };
    }

    // Fills `collector` with the findings of the workbook. `target` is `{ sheet, ref | imageId | shapeId | chartId }`.
    function collect(collector) {
      const scanned = { count: 0 };
      const sheets = Object.keys(sheetDataStore);
      for (const sheet of sheets) {
        if (core().isDefaultSheetName(sheet) && !collector.add({ rule: "sheetName", where: sheet, target: { sheet } })) return;
        const obj = collectObjects(collector, sheet);
        if (!obj.ok) return;
        const cells = collectCells(collector, sheet, scanned);
        if (!cells.ok) return;
        if (sheets.length > 1 && !obj.hasObjects && !cells.hasContent && !cells.capped) {
          if (!collector.add({ rule: "emptySheet", where: `${sheet} (빈 시트)`, target: { sheet } })) return;
        }
      }
    }

    async function jump(finding) {
      const { sheet, ref } = finding.target;
      if (!(sheet in sheetDataStore)) return false;
      if (sheet !== getActiveSheetName()) await switchSheet(sheet);
      const at = ref && refs().parseRef(ref.split(":")[0]);
      if (at) selectRange({ r1: at.row, c1: at.col, r2: at.row, c2: at.col });
      return true;
    }

    function fixOf(finding) {
      if (finding.rule !== "altText") return null;
      const t = finding.target;
      if (t.imageId && openImageDialog) {
        return { label: "대체 텍스트 추가", run: async () => (await jump(finding)) && Boolean(openImageDialog(t.imageId)) };
      }
      if (t.shapeId && openShapeDialog) {
        return { label: "대체 텍스트 추가", run: async () => (await jump(finding)) && Boolean(openShapeDialog(t.shapeId)) };
      }
      if (t.chartId && openChartDialog) {
        return { label: "대체 텍스트 추가", run: async () => (await jump(finding)) && Boolean(openChartDialog(t.chartId)) };
      }
      return null;
    }

    return { collect, jump, fixOf };
  }

  host.__EASYOFFICE_CREATE_SHEET_A11Y__ = createSheetA11y;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
