(function (host) {
  "use strict";

  // 접근성 검사 (PD-463) of the sheet window: one pass over the workbook's sheets. The rules it can decide: 시트 탭에는 적절한 이름
  // (`Sheet<N>` and `시트 <N>`), 그림 대체 텍스트, 표 머리글 (tables without a header row), 표 구조 (merged cells), 텍스트와 배경의
  // 대비 (cells with a font color of their own against their fill or white). Charts and shapes have no alternative text in
  // this model. The cell scan stops at `LIMITS.cells`, so a hostile workbook costs one bounded pass.

  const core = () => host.__EASYOFFICE_A11Y_CORE__;
  const DEFAULT_CELL_BACKGROUND = "FFFFFF";
  const DEFAULT_SIZE_PT = 11;

  function createSheetA11y(deps, { openImageDialog }) {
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

    // False when the collector is full.
    function collectCells(collector, sheet, scanned) {
      const map = cellsOf(sheet);
      for (const ref of Object.keys(map)) {
        if (scanned.count >= core().LIMITS.cells) return true;
        scanned.count += 1;
        const ratio = contrastOf(map[ref]);
        if (ratio && !collector.add({ rule: "contrast", where: `${sheet} ${ref} (대비 ${ratio}:1)`, target: { sheet, ref } })) return false;
      }
      return true;
    }

    function collectObjects(collector, sheet) {
      for (const image of layout.imagesOf(sheet)) {
        if (core().altProblem(image.alt) && !collector.add({ rule: "altText", where: `${sheet} 그림 ${image.name}`, target: { sheet, imageId: image.id } })) return false;
      }
      for (const table of layout.tablesOf(sheet)) {
        if (table.header === false && !collector.add({ rule: "tableHeader", where: `${sheet} 표 ${table.name}`, target: { sheet, ref: table.range } })) return false;
      }
      for (const merge of layout.get(sheet)?.merges ?? []) {
        const ref = refs().refOf(merge.r1, merge.c1);
        if (!collector.add({ rule: "simpleTable", where: `${sheet} 병합한 셀 ${ref}`, target: { sheet, ref } })) return false;
      }
      return true;
    }

    // Fills `collector` with the findings of the workbook. `target` is `{ sheet, ref | imageId }`.
    function collect(collector) {
      const scanned = { count: 0 };
      for (const sheet of Object.keys(sheetDataStore)) {
        if (core().isDefaultSheetName(sheet) && !collector.add({ rule: "sheetName", where: sheet, target: { sheet } })) return;
        if (!collectObjects(collector, sheet) || !collectCells(collector, sheet, scanned)) return;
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
      return {
        label: "대체 텍스트 추가",
        run: async () => (await jump(finding)) && Boolean(openImageDialog(finding.target.imageId)),
      };
    }

    return { collect, jump, fixOf };
  }

  host.__EASYOFFICE_CREATE_SHEET_A11Y__ = createSheetA11y;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
