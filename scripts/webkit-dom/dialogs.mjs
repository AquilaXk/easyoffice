import { analyzeDialog, measureDialog } from "./dialog-layout.mjs";
import { paste } from "./support.mjs";
import { KNOWN_DIALOG_VIOLATIONS } from "./dialog-known.mjs";

// The dialog layout steps of the WebKit suite (docs/design-system.md, "대화상자 부품 키트"): each step opens one dialog (or one
// tab of it) through the menu command a user would use, measures it (dialog-layout.mjs) and fails with the dialog, the
// element and the measured values. What a dialog already breaks is listed per step in dialog-known.mjs; that list only shrinks.
//
// A dialog that needs a selection or an object gets it in its opening steps (a pasted table, a pasted picture, a made table).
// The slide, PDF, base and board windows have their own lists, covering every `<dialog>` element in index.html.

const click = (selector) => (page) => page.evaluate((target) => document.querySelector(target).click(), selector);
const choose = (selector, value) => (page) => page.evaluate(([target, picked]) => {
  const select = document.querySelector(target);
  select.value = picked;
  select.dispatchEvent(new Event("change", { bubbles: true }));
}, [selector, value]);

/** Three numbers in A1:A3, so the sort dialog has rows to sort. */
async function typeColumn(page) {
  await page.click('#pane-sheet td[data-cell="A1"]');
  for (const value of ["3", "1", "2"]) {
    await page.keyboard.type(value);
    await page.keyboard.press("Enter");
  }
  await page.click('#pane-sheet td[data-cell="A1"]');
}

/** A formula in B1 over A1, selected, and the same with A1 at 0 so the formula is an error. */
const typeFormulaCell = (first) => async (page) => {
  await page.click('#pane-sheet td[data-cell="A1"]');
  await page.keyboard.type(first);
  await page.keyboard.press("Tab");
  await page.keyboard.type("=1/A1");
  await page.keyboard.press("Enter");
  await page.waitForFunction((text) => document.querySelector('#pane-sheet td[data-cell="B1"]').textContent === text, first === "0" ? "#DIV/0!" : "0.5");
  await page.click(first === "0" ? '#pane-sheet td[data-cell="A1"]' : '#pane-sheet td[data-cell="B1"]');
};

const wait = (selector) => (page) => page.waitForSelector(selector);
/** A line sparkline in F1 over A1:A3, selected, so the 스파크라인 bar and its 표식 색 dialog exist. */
async function makeSparkline(page) {
  await page.evaluate(() => {
    document.querySelector('[data-sheet-act="spark-line"]').click();
    document.getElementById("sheet-spark-data").value = "A1:A3";
    document.getElementById("sheet-spark-place").value = "F1";
    document.getElementById("btn-sheet-spark-ok").click();
  });
  await page.waitForSelector('#pane-sheet td[data-cell="F1"][data-spark]');
  await page.click('#pane-sheet td[data-cell="F1"]');
  await page.waitForSelector("#sheet-spark-bar:not([hidden])");
}
/** A real pointer click, for the buttons that a script `click()` does not reach (the table tab's). */
const press = (selector) => (page) => page.click(selector);
/** The filter panel of A1 (a column with a header), then its "조건 필터…" row. */
const CUSTOM_FILTER = [typeColumn, click('[data-sheet-act="filter-toggle"]'), (page) => page.keyboard.press("Alt+ArrowDown"), wait("[data-filter-act=custom]"), click("[data-filter-act=custom]")];
/** A table over A1:A3 (the create dialog confirmed), so the table tab and its slicer and style dialogs exist. */
const MAKE_TABLE = [typeColumn, click('[data-studio-menu-cmd="insert-table"]'), wait("#sheet-table-dialog[open]"), click("#btn-sheet-table-ok")];
/** A 1x1 picture in the sheet, opened for its size and alternative text. */
async function openPicture(page) {
  await page.evaluate(async () => {
    const png = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="), (c) => c.charCodeAt(0));
    const media = window.__EASYOFFICE_SHEET_MEDIA__;
    const res = await media.insertPictureFromBytes(png, "image/png");
    media.openImageDialog(res.id ?? res.image?.id ?? media.getSelectedImageId());
  });
}

/** Opens 시나리오 관리자 ▸ 추가 and fills the name and the changing cell, so the next buttons reach the values and summary dialogs. */
async function scenarioEditFilled(page) {
  await page.evaluate(() => {
    document.querySelector('[data-sheet-act="scenario-manager"]').click();
    document.getElementById("btn-sheet-scenario-add").click();
    document.getElementById("sheet-scenario-name").value = "높음";
    document.getElementById("sheet-scenario-changing").value = "A1";
  });
}

/** Shows the 해 찾기 결과 dialog as it is when a solution is found. */
async function openSolverResult(page) {
  await page.evaluate(() => {
    document.getElementById("sheet-solver-result-text").textContent = "해 찾기에서 해를 찾았습니다. 모든 제한 조건과 최적 상태가 만족되었습니다.";
    document.getElementById("sheet-solver-result-dialog").showModal();
  });
}

/** Seeds a sample pivot entry on Sheet1 and opens the 피벗 차트 dialog. */
async function openPivotChart(page) {
  await page.evaluate(() => {
    window.__EASYOFFICE_SHEET_LAYOUT__?.setPivots?.("Sheet1", [
      {
        name: "PivotTable1",
        cacheId: 1,
        sourceSheet: "Sheet1",
        sourceRange: "A1:B3",
        hasHeader: true,
        location: "D1:E3",
        fieldNames: ["항목", "매출"],
        rowFields: [0],
        colFields: [],
        filterFields: [],
        valueFields: [{ col: 1, agg: "sum", label: "합계: 매출" }],
        filters: [],
        slicers: [],
      },
    ]);
    document.querySelector('[data-sheet-act="insert-pivot-chart"]').click();
  });
}

/** Sets up A1=10, B1==A1*2 and solves Goal Seek (B1 -> 20 by changing A1) to open the result dialog. */
async function openGoalSeekResult(page) {
  await page.click('#pane-sheet td[data-cell="A1"]');
  await page.keyboard.type("10");
  await page.keyboard.press("Tab");
  await page.keyboard.type("=A1*2");
  await page.keyboard.press("Enter");
  await page.evaluate(() => {
    document.querySelector('[data-sheet-act="goal-seek"]').click();
    document.getElementById("sheet-goalseek-formula").value = "B1";
    document.getElementById("sheet-goalseek-goal").value = "20";
    document.getElementById("sheet-goalseek-changing").value = "A1";
    document.getElementById("btn-sheet-goalseek-ok").click();
  });
}

/** Defines a named range then opens the 이름 붙여넣기 dialog. */
async function defineAndPasteName(page) {
  await page.evaluate(() => {
    document.querySelector('[data-sheet-act="name-define"]').click();
    document.getElementById("sheet-name-edit-name").value = "매출";
    document.getElementById("sheet-name-edit-refers").value = "=Sheet1!$A$1";
    document.getElementById("btn-sheet-name-edit-apply").click();
    document.querySelector('[data-sheet-act="name-paste"]').click();
  });
}

/** Defines a named range, opens 이름 관리자, selects it and opens the 삭제 확인 alert dialog. */
async function openNameDelete(page) {
  await page.evaluate(() => {
    document.querySelector('[data-sheet-act="name-define"]').click();
    document.getElementById("sheet-name-edit-name").value = "매출";
    document.getElementById("sheet-name-edit-refers").value = "=Sheet1!$A$1";
    document.getElementById("btn-sheet-name-edit-apply").click();
    document.querySelector('[data-sheet-act="name-manage"]').click();
  });
  await page.waitForSelector("#sheet-names-list li");
  await page.click("#sheet-names-list li");
  await page.click("#btn-sheet-names-delete");
}

/** Adds a whole-number validation rule on A1 and enters an invalid value to open the alert dialog. */
async function openDvAlert(page) {
  await page.click('#pane-sheet td[data-cell="A1"]');
  await page.evaluate(() => document.querySelector('[data-studio-menu-cmd="data-validation"]').click());
  await page.waitForSelector("#sheet-dv-dialog[open]");
  await page.evaluate(() => {
    document.getElementById("sheet-dv-range").value = "A1";
    document.getElementById("sheet-dv-a").value = "10";
    document.getElementById("sheet-dv-b").value = "20";
    document.getElementById("btn-sheet-dv-apply").click();
  });
  await page.waitForSelector("#sheet-dv-dialog[open]", { state: "hidden" });
  await page.click('#pane-sheet td[data-cell="A1"]');
  await page.keyboard.type("1");
  await page.keyboard.press("Enter");
}

/** Protects the sheet without a password and attempts a locked-cell edit to open the alert dialog. */
async function openProtectAlert(page) {
  await page.evaluate(() => {
    document.querySelector('[data-sheet-act="sheet-protect"]').click();
    document.getElementById("btn-sheet-protect-apply").click();
  });
  await page.waitForSelector("#sheet-protect-dialog[open]", { state: "hidden" });
  await page.click('#pane-sheet td[data-cell="A1"]');
  await page.keyboard.type("x");
}

/** Protects the sheet with a password and triggers unprotect to open the password prompt dialog. */
async function openProtectPassword(page) {
  await page.evaluate(() => document.querySelector('[data-sheet-act="sheet-protect"]').click());
  await page.waitForSelector("#sheet-protect-dialog[open]");
  await page.evaluate(() => {
    const usePw = document.getElementById("sheet-protect-use-password");
    usePw.checked = true;
    usePw.dispatchEvent(new Event("change", { bubbles: true }));
    document.getElementById("sheet-protect-password").value = "1234";
    document.getElementById("sheet-protect-confirm").value = "1234";
    document.getElementById("btn-sheet-protect-apply").click();
  });
  await page.waitForSelector("#sheet-protect-dialog[open]", { state: "hidden" });
  await page.evaluate(() => document.querySelector('[data-sheet-act="sheet-protect"]').click());
}

const CELL_FORMAT = click('[data-sheet-numfmt="dialog"]');
const PAGE_SETUP = click('[data-sheet-act="page-setup"]');

/** `[step name, dialog id, ways to open it]`. */
const SHEET_DIALOGS = [
  ["셀 서식 표시 형식", "sheet-numfmt-dialog", [CELL_FORMAT]],
  ["셀 서식 맞춤", "sheet-numfmt-dialog", [CELL_FORMAT, click('[data-fmt-tab="align"]')]],
  ["셀 서식 글꼴", "sheet-numfmt-dialog", [CELL_FORMAT, click('[data-fmt-tab="font"]')]],
  ["셀 서식 테두리", "sheet-numfmt-dialog", [CELL_FORMAT, click('[data-fmt-tab="border"]')]],
  ["셀 서식 채우기", "sheet-numfmt-dialog", [CELL_FORMAT, click('[data-fmt-tab="fill"]')]],
  ["셀 서식 보호", "sheet-numfmt-dialog", [CELL_FORMAT, click('[data-fmt-tab="protect"]')]],
  ["데이터 유효성 검사 설정", "sheet-dv-dialog", [click('[data-studio-menu-cmd="data-validation"]')]],
  ["데이터 유효성 검사 설명 메시지", "sheet-dv-dialog", [click('[data-studio-menu-cmd="data-validation"]'), click('[data-dv-tab="prompt"]')]],
  ["데이터 유효성 검사 오류 메시지", "sheet-dv-dialog", [click('[data-studio-menu-cmd="data-validation"]'), click('[data-dv-tab="error"]')]],
  ["조건부 서식", "sheet-cf-dialog", [click('[data-studio-menu-cmd="sheet-mod-condfmt"]')]],
  ["페이지 설정 페이지", "sheet-page-dialog", [PAGE_SETUP]],
  ["페이지 설정 여백", "sheet-page-dialog", [PAGE_SETUP, click('[data-sp-tab="margin"]')]],
  ["페이지 설정 시트", "sheet-page-dialog", [PAGE_SETUP, click('[data-sp-tab="sheet"]')]],
  ["찾기 및 바꾸기", "find-dialog", [click('[data-studio-menu-cmd="replace"]')]],
  ["행 높이", "sheet-size-dialog", [click('[data-sheet-act="row-height"]')]],
  ["열 너비", "sheet-size-dialog", [click('[data-sheet-act="col-width"]')]],
  ["시트 보호", "sheet-protect-dialog", [click('[data-sheet-act="sheet-protect"]')]],
  ["통합 문서 보호", "sheet-wb-protect-dialog", [click('[data-sheet-act="workbook-protect"]')]],
  ["정렬", "sheet-sort-dialog", [typeColumn, click('[data-sheet-act="sort-dialog"]')]],
  ["선택하여 붙여넣기", "sheet-paste-dialog", [click('[data-sheet-paste="special"]')]],
  ["계열", "sheet-series-dialog", [click('[data-sheet-act="fill-series"]')]],
  ["이름 관리자", "sheet-names-dialog", [click('[data-sheet-act="name-manage"]')]],
  ["이동", "sheet-goto-dialog", [click('[data-sheet-act="goto"]')]],
  ["이동 옵션", "sheet-special-dialog", [click('[data-sheet-act="goto"]'), click("#btn-sheet-goto-special")]],
  ["부분합", "sheet-subtotal-dialog", [typeColumn, click('[data-sheet-act="subtotal"]')]],
  ["중복된 항목 제거", "sheet-table-dedupe-dialog", [typeColumn, click('[data-sheet-act="dedupe-dialog"]')]],
  ["텍스트 나누기", "sheet-text-columns-dialog", [typeColumn, click('[data-sheet-act="text-to-columns"]')]],
  ["통합", "sheet-consolidate-dialog", [typeColumn, click('[data-sheet-act="consolidate"]')]],
  ["스파크라인 만들기", "sheet-spark-dialog", [typeColumn, click('[data-sheet-act="spark-line"]')]],
  ["스파크라인 표식 색", "sheet-spark-markers-dialog", [typeColumn, makeSparkline, click('[data-spark-act="marker-colors"]')]],
  ["스파크라인 축·표시 옵션", "sheet-spark-opts-dialog", [typeColumn, makeSparkline, click('[data-spark-act="axis-opts"]')]],
  ["고급 필터", "sheet-advfilter-dialog", [typeColumn, click('[data-sheet-act="adv-filter"]')]],
  ["셀 스타일", "sheet-cellstyle-dialog", [click('[data-sheet-act="cell-styles"]')]],
  ["새 셀 스타일", "sheet-newcellstyle-dialog", [click('[data-sheet-act="cell-styles"]'), click("#btn-sheet-cellstyle-new")]],
  ["스타일 병합", "sheet-cellstyle-merge-dialog", [click('[data-sheet-act="cell-styles"]'), click("#btn-sheet-cellstyle-merge")]],
  ["목표값 찾기", "sheet-goalseek-dialog", [typeColumn, click('[data-sheet-act="goal-seek"]')]],
  ["목표값 찾기 상태", "sheet-goalseek-result-dialog", [openGoalSeekResult]],
  ["데이터 테이블", "sheet-datatable-dialog", [typeColumn, click('[data-sheet-act="data-table"]')]],
  ["시나리오 관리자", "sheet-scenario-dialog", [click('[data-sheet-act="scenario-manager"]')]],
  ["시나리오 편집", "sheet-scenario-edit-dialog", [click('[data-sheet-act="scenario-manager"]'), click("#btn-sheet-scenario-add")]],
  ["시나리오 병합", "sheet-scenario-merge-dialog", [click('[data-sheet-act="scenario-manager"]'), click("#btn-sheet-scenario-merge")]],
  ["시나리오 값", "sheet-scenario-values-dialog", [typeColumn, scenarioEditFilled, click("#btn-sheet-scenario-edit-ok")]],
  ["시나리오 요약", "sheet-scenario-summary-dialog", [typeColumn, scenarioEditFilled, click("#btn-sheet-scenario-edit-ok"), click("#btn-sheet-scenario-values-ok"), click("#btn-sheet-scenario-summary")]],
  ["해 찾기 매개 변수", "sheet-solver-dialog", [typeColumn, click('[data-sheet-act="solver"]')]],
  ["해 찾기 옵션", "sheet-solver-options-dialog", [typeColumn, click('[data-sheet-act="solver"]'), click("#btn-sheet-solver-options")]],
  ["해 찾기 결과", "sheet-solver-result-dialog", [openSolverResult]],
  ["수식 계산", "sheet-evalformula-dialog", [typeFormulaCell("2"), click('[data-sheet-act="formula-eval"]')]],
  ["오류 검사", "sheet-errcheck-dialog", [typeFormulaCell("0"), click('[data-sheet-act="error-check"]')]],
  ["조사식 창", "sheet-watch-dialog", [click('[data-sheet-act="watch-window"]')]],
  ["조사식 추가", "sheet-watch-add-dialog", [click('[data-sheet-act="watch-window"]'), click("#btn-sheet-watch-add")]],
  ["범위 편집 허용", "sheet-ranges-dialog", [click('[data-sheet-act="range-allow"]')]],
  ["새 범위 편집 허용", "sheet-range-edit-dialog", [click('[data-sheet-act="range-allow"]'), click("#btn-sheet-ranges-new")]],
  ["셀 삽입", "sheet-cell-shift-dialog", [click('[data-sheet-ctx="cell-insert"]')]],
  ["그룹", "sheet-group-dialog", [click('[data-sheet-act="group"]')]],
  ["시트 숨기기 취소", "sheet-tab-unhide-dialog", [click('[data-sheet-act="tab-insert"]'), click('[data-sheet-act="tab-hide"]'), click('[data-sheet-act="tab-unhide"]')]],
  ["이름 붙여넣기", "sheet-name-paste-dialog", [defineAndPasteName]],
  ["피벗 테이블", "sheet-pivot-dialog", [typeColumn, click('[data-studio-menu-cmd="sheet-mod-pivot"]')]],
  ["차트", "sheet-chart-dialog", [typeColumn, click('[data-studio-menu-cmd="insert-chart"]')]],
  ["하이퍼링크", "sheet-link-dialog", [click('[data-studio-menu-cmd="insert-link"]')]],
  ["메모", "sheet-note-dialog", [click('[data-sheet-act="note-insert"]')]],
  ["이름 정의", "sheet-name-edit-dialog", [click('[data-sheet-act="name-define"]')]],
  ["선택 영역에서 이름 만들기", "sheet-name-create-dialog", [typeColumn, (page) => page.click('#pane-sheet td[data-cell="A3"]', { modifiers: ["Shift"] }), click('[data-sheet-act="name-create"]')]],
  ["시트 이동/복사", "sheet-tab-move-dialog", [click('[data-sheet-act="tab-move-copy"]')]],
  ["조건 필터", "sheet-filter-dialog", CUSTOM_FILTER],
  ["표 만들기", "sheet-table-dialog", [typeColumn, click('[data-studio-menu-cmd="insert-table"]')]],
  ["슬라이서", "sheet-slicer-dialog", [...MAKE_TABLE, press('[data-table-act="slicer"]')]],
  ["새 표 스타일", "sheet-table-style-dialog", [...MAKE_TABLE, press("#btn-table-style"), press("[data-table-style-new]")]],
  ["그림", "sheet-image-dialog", [openPicture]],
  ["도형 삽입", "sheet-shape-dialog", [click('[data-studio-menu-cmd="insert-shape"]')]],
  ["시트 선택 창", "sheet-select-dialog", [click('[data-sheet-act="select-pane"]')]],
  ["빠른 조건부 서식", "sheet-cfq-dialog", [typeColumn, click('[data-sheet-cf="quick-greater"]')]],
  ["데이터 유효성 오류 알림", "sheet-dv-alert-dialog", [openDvAlert]],
  ["시트 삭제 확인", "sheet-tab-delete-dialog", [typeColumn, click('[data-sheet-act="tab-insert"]'), click('.sheet-tab-btn[data-sheet-tab="Sheet1"]'), click('[data-sheet-act="tab-delete"]')]],
  ["이름 삭제 확인", "sheet-name-delete-dialog", [openNameDelete]],
  ["시트 보호 알림", "sheet-protect-alert-dialog", [openProtectAlert]],
  ["시트 보호 해제 암호", "sheet-password-dialog", [openProtectPassword]],
  ["문서 속성", "doc-properties-dialog", [click('[data-studio-menu-cmd="doc-properties"]')]],
  ["문서 암호화", "office-password-dialog", [click('[data-studio-menu-cmd="doc-encrypt"]')]],
  ["시트 배경", "sheet-bg-dialog", [click('[data-sheet-act="page-background"]')]],
  ["시트 테마", "sheet-theme-dialog", [click('[data-sheet-act="sheet-theme"]')]],
  ["피벗 차트", "sheet-pivot-chart-dialog", [openPivotChart]],
  ["예측 시트", "sheet-forecast-dialog", [typeColumn, click('[data-sheet-act="forecast-sheet"]')]],
  ["데이터 분석", "sheet-analysis-dialog", [typeColumn, click('[data-sheet-act="data-analysis"]')]],
];

/** Some text with a selection in the document, so the font dialog opens on a run. */
async function selectDocText(page) {
  await page.click("#doc-editor p");
  await page.keyboard.type("가나다라 AaBb");
  await page.keyboard.press("Shift+Home");
}

/** A clipboard with HTML, text and a picture, for the paste dialogs (the page cannot read the system's in a test run). */
async function stubClipboard(page) {
  await page.evaluate(() => {
    const png = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg=="), (c) => c.charCodeAt(0));
    const blobs = { "text/html": new Blob(["<p><b>굵게</b> 글</p>"], { type: "text/html" }), "text/plain": new Blob(["굵게 글"], { type: "text/plain" }), "image/png": new Blob([png], { type: "image/png" }) };
    const item = { types: Object.keys(blobs), getType: async (type) => blobs[type] };
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { read: async () => [item], readText: async () => "굵게 글" } });
  });
}

const FONT_DIALOG = click('[data-studio-menu-cmd="font-dialog"]');
const DOC_MENU = (cmd) => click(`[data-studio-menu-cmd="${cmd}"]`);

/** The document window as the Pages window (the flavor of an opened `.pages` file), for the commands only that window has. */
const asPagesWindow = (page) => page.evaluate(() => {
  document.getElementById("doc-editor").dataset.eoDocFlavor = "pages";
  window.__EASYOFFICE_ACTIVATE_MODULE__("DOC");
});

/** A two-by-two table with the caret in its first cell, so the table dialogs have a table to act on. */
async function pasteTable(page) {
  await page.click("#doc-editor p");
  await page.keyboard.type("앞");
  await paste(page, { "text/html": "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>", "text/plain": "a\tb\nc\td" });
  await page.waitForSelector("#doc-editor table td");
  await page.click("#doc-editor table tr:first-child td:first-child");
}

/** A 1x1 image in the document, opened for its size through a double click. */
async function pasteImage(page) {
  await page.click("#doc-editor p");
  await page.keyboard.type("앞");
  const gif1x1 = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
  await paste(page, { "text/html": `<p><img src="data:image/gif;base64,${gif1x1}"></p>`, "text/plain": "" });
  await page.waitForSelector("#doc-editor img.doc-inline-image");
  await page.evaluate(() => document.querySelector("#doc-editor img.doc-inline-image").dispatchEvent(new MouseEvent("dblclick", { bubbles: true })));
}

const DOC_DIALOGS = [
  ["글꼴 글꼴 탭", "doc-font-dialog", [selectDocText, FONT_DIALOG]],
  ["글꼴 고급 탭", "doc-font-dialog", [selectDocText, FONT_DIALOG, click("#doc-font-tab-advanced")]],
  ["용지 설정", "doc-page-setup-dialog", [click('[data-studio-menu-cmd="layout-paper"]')]],
  ["찾기 및 바꾸기", "find-dialog", [click('[data-studio-menu-cmd="replace"]')]],
  ["목차", "doc-toc-dialog", [click('[data-studio-menu-cmd="doc-mod-toc"]')]],
  ["문서 통계", "doc-stats-dialog", [click('[data-studio-menu-cmd="review-stats"]')]],
  ["기호", "symbol-picker-dialog", [click('[data-studio-menu-cmd="mod-symbol"]')]],
  ["단락 줄 간격", "doc-paragraph-dialog", [choose("#doc-linespacing-select", "options")]],
  ["편지 병합", "doc-mailmerge-dialog", [click('[data-studio-menu-cmd="doc-mod-mailmerge"]')]],
  ["메모", "doc-comment-dialog", [click('[data-studio-menu-cmd="review-comment"]')]],
  ["차트", "doc-chart-dialog", [click('[data-studio-menu-cmd="insert-chart"]')]],
  ["하이퍼링크", "doc-link-dialog", [selectDocText, DOC_MENU("insert-link")]],
  ["표 속성", "doc-table-props-dialog", [pasteTable, DOC_MENU("table-cell-props")]],
  ["셀 테두리", "doc-cell-border-dialog", [pasteTable, DOC_MENU("table-border-bg")]],
  ["셀 배경", "doc-cell-border-dialog", [pasteTable, DOC_MENU("table-border-bg"), click('[data-doc-cb-tab="bg"]')]],
  ["그림 크기", "doc-image-size-dialog", [pasteImage]],
  ["페이지 설정 용지 탭", "doc-page-setup-dialog", [click('[data-studio-menu-cmd="layout-paper"]'), click("#doc-ps-tab-paper")]],
  ["페이지 설정 레이아웃 탭", "doc-page-setup-dialog", [click('[data-studio-menu-cmd="layout-paper"]'), click("#doc-ps-tab-layout")]],
  ["날짜 및 시간", "doc-datetime-dialog", [selectDocText, DOC_MENU("insert-datetime")]],
  ["책갈피", "doc-bookmark-dialog", [selectDocText, DOC_MENU("insert-bookmark")]],
  ["상호 참조", "doc-xref-dialog", [selectDocText, DOC_MENU("insert-xref")]],
  ["캡션", "doc-caption-dialog", [selectDocText, DOC_MENU("insert-caption")]],
  ["그림 목차", "doc-figures-dialog", [selectDocText, DOC_MENU("insert-figures")]],
  ["색인 항목 표시", "doc-xe-dialog", [selectDocText, DOC_MENU("index-mark")]],
  ["색인", "doc-index-dialog", [DOC_MENU("index-insert")]],
  ["인용 삽입", "doc-cite-dialog", [selectDocText, DOC_MENU("insert-citation")]],
  ["원본 만들기", "doc-source-dialog", [selectDocText, DOC_MENU("insert-citation"), click("#btn-doc-cite-new")]],
  ["원본 관리자", "doc-sources-dialog", [DOC_MENU("cite-manage")]],
  ["WordArt", "doc-wa-gallery", [selectDocText, DOC_MENU("insert-wordart")]],
  ["문서 속성", "doc-properties-dialog", [DOC_MENU("doc-properties")]],
  ["줄 번호", "doc-linenumbers-dialog", [DOC_MENU("layout-linenumbers")]],
  ["인쇄된 워터마크", "doc-watermark-dialog", [DOC_MENU("layout-watermark")]],
  ["텍스트를 표로 변환", "doc-table-convert-dialog", [selectDocText, DOC_MENU("table-from-text")]],
  ["표를 텍스트로 변환", "doc-table-convert-dialog", [pasteTable, DOC_MENU("table-to-text")]],
  ["단", "doc-columns-dialog", [DOC_MENU("layout-columns")]],
  ["탭", "doc-tabs-dialog", [selectDocText, DOC_MENU("para-tabs")]],
  ["테두리 및 음영 테두리 탭", "doc-para-border-dialog", [selectDocText, DOC_MENU("format-borders")]],
  ["테두리 및 음영 음영 탭", "doc-para-border-dialog", [selectDocText, DOC_MENU("format-borders"), click('[data-pb-tab="shade"]')]],
  ["테두리 및 음영 페이지 테두리 탭", "doc-para-border-dialog", [DOC_MENU("layout-page-border")]],
  ["페이지 색", "doc-page-color-dialog", [DOC_MENU("layout-page-color")]],
  ["옵션 표시 탭", "doc-options-dialog", [DOC_MENU("doc-options")]],
  ["옵션 일반 탭", "doc-options-dialog", [DOC_MENU("doc-options"), click('[data-opt-tab="general"]')]],
  ["문서 선택 창", "doc-select-dialog", [DOC_MENU("doc-obj-select-pane")]],
  ["도형으로 마스크", "doc-mask-shape-dialog", [asPagesWindow, DOC_MENU("image-mask-shape")]],
  ["문서 디자인", "doc-design-dialog", [DOC_MENU("doc-design")]],
  ["편집 제한", "doc-restrict-dialog", [DOC_MENU("doc-restrict-editing")]],
  ["봉투 및 레이블", "doc-envelope-label-dialog", [DOC_MENU("doc-envelopes")]],
  ["주소 블록", "doc-address-block-dialog", [DOC_MENU("doc-address-block")]],
  ["인사말", "doc-greeting-dialog", [DOC_MENU("doc-greeting-line")]],
  ["병합 규칙", "doc-mail-rules-dialog", [DOC_MENU("doc-mail-rules")]],
  ["선택하여 붙여넣기", "doc-paste-special-dialog", [stubClipboard, DOC_MENU("paste-special")]],
  ["드롭 캡", "doc-dropcap-dialog", [selectDocText, DOC_MENU("insert-dropcap-options")]],
  ["스타일", "doc-styles-dialog", [selectDocText, DOC_MENU("format-styles")]],
  ["새 스타일 만들기", "doc-style-edit-dialog", [selectDocText, DOC_MENU("format-styles"), click("#btn-doc-styles-new")]],
  ["수식", "doc-math-dialog", [(page) => page.evaluate(() => { void window.__EASYOFFICE_DOC_MATH_EDIT__.openFor(document, "", () => {}); })]],
  ["잉크 수식", "doc-math-ink-dialog", [selectDocText, DOC_MENU("insert-equation-ink")]],
  ["텍스트 상자 도형 서식", "slide-fmt-dialog", [selectDocText, DOC_MENU("insert-textbox"), DOC_MENU("format-textbox")]],
  ["문서 비교", "doc-compare-dialog", [DOC_MENU("doc-compare")]],
  ["하이픈 넣기", "doc-hyphenation-dialog", [DOC_MENU("layout-hyphen-options")]],
  ["서식 파일로 새로 만들기", "doc-template-dialog", [DOC_MENU("doc-template-new")]],
  ["템플릿으로 별도 저장", "pages-template-dialog", [asPagesWindow, DOC_MENU("pages-template-save")]],
  ["양식 컨트롤", "doc-form-dialog", [selectDocText, DOC_MENU("insert-form-control")]],
  ["텍스트 효과", "doc-textfx-dialog", [selectDocText, FONT_DIALOG, click("#btn-doc-font-effects")]],
  ["글꼴 기본값 설정", "doc-font-default-dialog", [selectDocText, FONT_DIALOG, click("#btn-doc-font-default")]],
  ["도형 삽입", "doc-shape-dialog", [DOC_MENU("insert-shape")]],
  ["문서 검사", "doc-inspect-dialog", [click('[data-verify-act="doc-inspect"]')]],
  ["접근성 검사", "a11y-check-dialog", [click('[data-verify-act="a11y-check"]')]],
  ["문서 암호화", "office-password-dialog", [DOC_MENU("doc-encrypt")]],
  ["문서 암호 열기", "office-open-password-dialog", [(page) => page.evaluate(() => { void window.__EASYOFFICE_OFFICE_PASSWORD__.promptOpenPassword(document); })]],
  ["다른 형식으로 내보내기", "export-dialog", [click('[data-export-dialog="true"]')]],
  ["함수 마법사", "doc-fn-dialog", [pasteTable, DOC_MENU("data-fn-browser")]],
  ["명령 팔레트", "cmd-palette-modal", [press("#btn-command-palette")]],
  ["문장 진단 및 요약", "smart-dialog", [DOC_MENU("smart-diagnose")]],
  ["문서 엔진 성능 진단", "bench-dialog", [DOC_MENU("bench-run")]],
  ["코파일럿 모델 설정", "copilot-model-dialog", [press("#btn-copilot-toggle"), press("#btn-copilot-more"), press("#btn-copilot-settings")]],
];

/** Violations the step may still have (`KNOWN_DIALOG_VIOLATIONS`), minus what the browser's fonts decide: a clipped box is listed but its absence is not an error. */
export function judge(stepName, found, known = KNOWN_DIALOG_VIOLATIONS[stepName] ?? []) {
  const keys = found.map((v) => v.key);
  const added = found.filter((v) => !known.includes(v.key));
  const stale = known.filter((key) => !keys.includes(key) && !key.includes(" clip "));
  const lines = [
    ...added.map((v) => `  ${v.message}`),
    ...stale.map((key) => `  fixed, remove from dialog-known.mjs: ${key}`),
  ];
  if (lines.length) throw new Error(`${stepName}: ${added.length} new, ${stale.length} fixed\n${lines.join("\n")}`);
}

function layoutStep([name, dialogId, opens]) {
  return [`dialog layout: ${name}`, async (page) => {
    for (const open of opens) await open(page);
    await page.waitForSelector(`#${dialogId}[open]`);
    judge(name, analyzeDialog(await measureDialog(page, dialogId)));
  }];
}

/** A slide dialog through the opener the double click and the ribbon use (`slide-dialogs.js`), with the element it edits. */
const slideDialog = (opener, element) => (page) => page.evaluate(([name, spec]) => {
  const canvas = window.__EASYOFFICE_SLIDE_CANVAS__;
  canvas.dialogs[name](spec ? canvas.addElement(spec) : null);
}, [opener, element]);
const PNG_1X1 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/** A slide menu act (`slide-format.js`, `slide-page.js`, `slide-anim.js`), after an optional text box was added and selected. */
const slideAct = (act, { withElement = false, before = [] } = {}) => (page) => page.evaluate(([name, add, first]) => {
  if (add) window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "textbox", x: 100, y: 100, w: 300, h: 80, text: "글상자" });
  for (const prior of first) window.__EASYOFFICE_SLIDE_RUN_ACT__(prior);
  window.__EASYOFFICE_SLIDE_RUN_ACT__(name);
}, [act, withElement, before]);

const SLIDE_DIALOGS = [
  ["도형 서식", "slide-fmt-dialog", [slideAct("format-shape", { withElement: true })]],
  ["단락", "slide-para-dialog", [slideAct("format-para", { withElement: true })]],
  ["배경 서식", "slide-bg-dialog", [slideAct("format-background")]],
  ["머리글 및 바닥글", "slide-footer-dialog", [slideAct("header-footer")]],
  ["머리글 및 바닥글 메모 및 유인물", "slide-footer-dialog", [slideAct("header-footer"), click('[data-sf-tab="handout"]')]],
  ["애니메이션 창", "slide-anim-dialog", [slideAct("anim-pane", { withElement: true, before: ["anim:entrance:fade"] })]],
  ["슬라이드 쇼 설정", "slide-show-dialog", [slideAct("show-setup")]],
  // The question after a rehearsal opens only at the end of a show, so the step fills and opens it as the end does (`slide-rehearse.js`).
  ["예행 연습", "slide-rehearse-dialog", [(page) => page.evaluate(() => {
    document.getElementById("slide-rehearse-message").textContent = "슬라이드 쇼 총 시간은 0:01:23입니다. 새 슬라이드 시간을 저장하시겠습니까?";
    window.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document).openDialog("slide-rehearse-dialog");
  })]],
  ["텍스트 효과", "slide-wa-dialog", [slideAct("text-effects", { withElement: true })]],
  ["WordArt", "slide-wa-gallery", [slideAct("insert-wordart")]],
  ["화면 전환", "slide-trans-dialog", [slideAct("transition-dialog")]],
  ["문자 간격", "slide-spacing-dialog", [slideAct("char-spacing-dialog", { withElement: true })]],
  ["선택 창", "slide-select-dialog", [slideAct("select-pane", { withElement: true })]],
  ["열", "slide-cols-dialog", [slideAct("text-cols:more", { withElement: true })]],
  ["사용자 지정 쇼", "slide-shows-dialog", [slideAct("custom-shows")]],
  ["실행 설정", "slide-action-dialog", [slideAct("action-dialog", { withElement: true })]],
  ["메모", "slide-comments-dialog", [slideAct("comments-show")]],
  ["색 구성표", "slide-colors-dialog", [slideAct("color-scheme")]],
  ["빠른 스타일", "slide-quick-styles-dialog", [slideAct("quick-styles", { withElement: true })]],
  ["테마", "slide-theme-dialog", [slideAct("theme-gallery")]],
  ["비교", "slide-compare-dialog", [slideAct("slide-compare")]],
  ["슬라이드 크기", "slide-size-dialog", [slideAct("slide-size")]],
  ["슬라이드 글꼴", "doc-font-dialog", [slideAct("font-dialog", { withElement: true })]],
  ["마스터 레이아웃", "slide-layout-dialog", [click('[data-studio-menu-cmd="slide-mod-master"]')]],
  ["도형", "slide-shape-dialog", [slideDialog("openShapeDialog")]],
  ["표", "slide-table-dialog", [slideDialog("openTableDialog")]],
  ["차트", "slide-chart-dialog", [slideDialog("openChartDialog")]],
  ["그림", "slide-image-dialog", [slideDialog("openImageDialog", { kind: "image", x: 100, y: 100, w: 240, h: 160, data: PNG_1X1, mime: "image/png" })]],
  ["미디어 재생 옵션", "slide-media-opts-dialog", [(page) => page.evaluate((png) => {
    const wav = new Uint8Array(44);
    wav.set([82, 73, 70, 70, 36, 0, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 0, 0, 1, 0, 1, 0, 68, 172, 0, 0, 136, 88, 1, 0, 2, 0, 16, 0, 100, 97, 116, 97, 0, 0, 0, 0]);
    const mediaId = window.__EASYOFFICE_SLIDE_MEDIA__.register(wav, "wav");
    window.__EASYOFFICE_SLIDE_CANVAS__.addElement({ kind: "image", x: 100, y: 100, w: 120, h: 120, data: png, mime: "image/png", mediaId });
    window.__EASYOFFICE_SLIDE_RUN_ACT__("media-opts");
  }, PNG_1X1)]],
  ["문서 속성", "doc-properties-dialog", [click('[data-studio-menu-cmd="doc-properties"]')]],
];

const PDF_DIALOGS = [
  ["형광펜·밑줄 주석", "pdf-highlight-dialog", [click('[data-studio-menu-cmd="pdf-mod-highlight"]')]],
  ["페이지 분할·병합", "pdf-splitmerge-dialog", [(page) => page.evaluate(() => document.getElementById("pdf-splitmerge-dialog").showModal())]],
  ["문서 구조", "outline-dialog", [click('[data-studio-menu-cmd="view-outline"]')]],
  ["개인정보 지우기", "pii-dialog", [click('[data-studio-menu-cmd="scrub-pii"]')]],
  ["문서 보안 검사", "security-dialog", [click('[data-studio-menu-cmd="review-verify"]')]],
  ["제품 정보", "about-dialog", [click('[data-about-open="true"]')]],
];

const BASE_DIALOGS = [
  ["필드 추가", "base-field-dialog", [press("#btn-base-add-field")]],
  ["필드 설정", "base-field-dialog", [press(".base-field-edit-btn")]],
  ["표 데이터 가져오기", "base-import-dialog", [press("#btn-base-import")]],
];

const BOARD_DIALOGS = [
  ["요소 분석", "board-analysis-dialog", [press("#btn-board-analyze")]],
  ["차트 데이터 편집", "board-chart-dialog", [press("#btn-board-add-chart"), wait(".board-node--chart"), (page) => page.evaluate(() => {
    document.querySelector(".board-node--chart").dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  })]],
];

export const sheetDialogSteps = SHEET_DIALOGS.map(layoutStep);
export const docDialogSteps = DOC_DIALOGS.map(layoutStep);
export const slideDialogSteps = SLIDE_DIALOGS.map(layoutStep);
export const pdfDialogSteps = PDF_DIALOGS.map(layoutStep);
export const baseDialogSteps = BASE_DIALOGS.map(layoutStep);
export const boardDialogSteps = BOARD_DIALOGS.map(layoutStep);
