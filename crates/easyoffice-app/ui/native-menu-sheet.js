(function (host) {
  "use strict";

  // Spreadsheet native menu actions kept outside `shell-chrome.js` so that file stays under the 1,000-line ceiling (PD-454).
  // Each id of the Rust table (`items_sheet.rs`, `items.rs`) names the page's `data-sheet-act` item that it clicks.
  const ACTIONS = Object.freeze({
    "sheet:row-insert-above": "sheet-act:row-insert-above",
    "sheet:col-insert-left": "sheet-act:col-insert-left",
    "sheet:row-delete": "sheet-act:row-delete",
    "sheet:col-delete": "sheet-act:col-delete",
    "sheet:row-hide": "sheet-act:row-hide",
    "sheet:row-unhide": "sheet-act:row-unhide",
    "sheet:col-hide": "sheet-act:col-hide",
    "sheet:col-unhide": "sheet-act:col-unhide",
    "sheet:merge": "sheet-act:merge",
    "sheet:unmerge": "sheet-act:unmerge",
    "sheet:view-formula-bar": "sheet-act:view-formula-bar",
    "sheet:view-headings": "sheet-act:view-headings",
    "sheet:view-gridlines": "sheet-act:view-gridlines",
    // 편집 > 채우기 (PD-444, `items_sheet.rs`).
    ...Object.fromEntries(["down", "right", "up", "left", "series"].map((kind) => ["sheet:fill-" + kind, "sheet-act:fill-" + kind])),
    // The spreadsheet items of PD-400 (`items_sheet.rs`).
    ...Object.fromEntries(["all", "formats", "contents", "notes", "links"].map((kind) => ["sheet:clear-" + kind, "sheet-act:clear-" + kind])),
    "sheet:format-painter": "sheet-act:format-painter",
    "sheet:format-paste": "sheet-act:format-paste",
    "sheet:view-formulas": "sheet-act:view-formulas",
    "sheet:adv-filter": "sheet-act:adv-filter",
    "sheet:goal-seek": "sheet-act:goal-seek",
    "sheet:scenario-manager": "sheet-act:scenario-manager",
    "sheet:data-table": "sheet-act:data-table",
    "sheet:solver": "sheet-act:solver",
    "sheet:flash-fill": "sheet-act:flash-fill",
    "sheet:consolidate": "sheet-act:consolidate",
    ...Object.fromEntries(["line", "column", "winloss"].map((kind) => ["sheet:spark-" + kind, "sheet-act:spark-" + kind])),
    "sheet:cell-styles": "sheet-act:cell-styles",
    // PD-448 (`items_sheet.rs`) and PD-454: 수식 분석 and the 병합하고 가운데 맞춤 gallery.
    ...Object.fromEntries(
      [
        "cell-insert", "cell-delete", "zoom-selection", "trace-precedents", "trace-dependents", "trace-clear",
        "formula-eval", "error-check", "watch-window", "merge-center", "merge-across",
      ].map((act) => ["sheet:" + act, "sheet-act:" + act])
    ),
    // PD-468: 개체 선택, 선택 창, 정렬(순서·맞춤·그룹화·회전).
    ...Object.fromEntries(
      [
        "select-objects", "select-pane",
        "obj-bring-front", "obj-bring-forward", "obj-send-backward", "obj-send-back",
        "obj-align-left", "obj-align-center", "obj-align-right",
        "obj-align-top", "obj-align-middle", "obj-align-bottom",
        "obj-distribute-h", "obj-distribute-v",
        "obj-group", "obj-ungroup", "obj-regroup",
        "obj-rotate-right", "obj-rotate-left", "obj-flip-h", "obj-flip-v",
      ].map((act) => ["sheet:" + act, "sheet-act:" + act])
    ),
    "sheet:arrange-select-pane": "sheet-act:arrange-select-pane",
    "sheet:freeze-first-row": "sheet-act:freeze-first-row",
    "sheet:freeze-first-col": "sheet-act:freeze-first-col",
    "sheet:freeze-clear": "sheet-act:freeze-clear",
    "sheet:name-define": "sheet-act:name-define",
    "sheet:name-manage": "sheet-act:name-manage",
    "sheet:calc-auto": "sheet-act:calc-auto",
    "sheet:calc-auto-no-table": "sheet-act:calc-auto-no-table",
    "sheet:calc-manual": "sheet-act:calc-manual",
    "sheet:calc-now": "sheet-act:calc-now",
    "sheet:calc-sheet": "sheet-act:calc-sheet",
    "sheet:protect": "sheet-act:sheet-protect",
    "sheet:protect-workbook": "sheet-act:workbook-protect",
    "sheet:protect-ranges": "sheet-act:range-allow",
    "sheet:name-create": "sheet-act:name-create",
    "sheet:name-paste": "sheet-act:name-paste",
    "sheet:page-setup": "sheet-act:page-setup",
    "sheet:break-insert": "sheet-act:break-insert",
    "sheet:break-remove": "sheet-act:break-remove",
    "sheet:break-reset": "sheet-act:break-reset",
    "sheet:print-area-set": "sheet-act:print-area-set",
    "sheet:print-area-clear": "sheet-act:print-area-clear",
    "sheet:tab-insert": "sheet-act:tab-insert",
    "sheet:tab-delete": "sheet-act:tab-delete",
    "sheet:tab-rename": "sheet-act:tab-rename",
    "sheet:tab-move-copy": "sheet-act:tab-move-copy",
    "sheet:tab-hide": "sheet-act:tab-hide",
    "sheet:tab-unhide": "sheet-act:tab-unhide",
    "sheet:tab-color": "sheet-act:tab-color",
    "sheet:group": "sheet-act:group",
    "sheet:ungroup": "sheet-act:ungroup",
    "sheet:hide-detail": "sheet-act:hide-detail",
    "sheet:show-detail": "sheet-act:show-detail",
    "sheet:outline-clear": "sheet-act:outline-clear",
    "sheet:subtotal": "sheet-act:subtotal",
    "sheet:sort": "sheet-act:sort-dialog",
    "sheet:filter": "sheet-act:filter-toggle",
    "sheet:filter-reapply": "sheet-act:filter-reapply",
    "sheet:filter-clear": "sheet-act:filter-clear",
    "sheet:remove-duplicates": "sheet-act:dedupe-dialog",
    "sheet:text-to-columns": "sheet-act:text-to-columns",
  });

  host.__EASYOFFICE_NATIVE_MENU_SHEET__ = Object.freeze({ ACTIONS });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
