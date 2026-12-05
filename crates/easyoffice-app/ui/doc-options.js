(function (host) {
  "use strict";

  // 파일 ▸ 옵션 ▸ 표시 of the document window (PD-462), the official word processor's `Word 옵션(표시)` structure:
  // 페이지 표시 옵션, 항상 화면에 이러한 서식 표시, 인쇄 옵션. Only the checkboxes that do something are here.
  //   - 항상 화면에 이러한 서식 표시: 단락 표시 and 모든 서식 표시 are the document's own switches (`편집 기호`, `서식 기호`
  //     buttons: `editor.dataset.showParaMarks` / `showCtrlMarks`), so the dialog presses those buttons and the toolbar,
  //     the menu and the dialog always agree. 탭 문자 is an application option (`html[data-eo-show-tab-marks]`, `content.css`).
  //   - 인쇄 옵션 ▸ 배경색 및 이미지 인쇄 (off by default): the page color goes onto the printed pages
  //     (`doc-page-overlays.js`) and into the saved PDF (`pdf.printBackground`, `workspace-tools.js`). There are no images.
  // Not here (no behavior behind them): 인쇄 레이아웃 보기에서 페이지 사이에 공백 표시, 형광펜 표시, 가리키기에서 문서 도구
  // 설명 표시, 공간, 숨겨진 텍스트, 선택적 하이픈, 개체 앵커, 선택적 나누기, and the other 인쇄 옵션.
  // The application options are kept in this app's own localStorage key, as the theme and the toolbar labels are.
  // Reuse (구현 원칙 3단계): (1) the dialog kit, tabs and checkbox rows of the other dialogs, the studio command table;
  // (2) no library; (3) plain DOM work.

  const STORAGE_KEY = "easyoffice.doc-options";
  const TAB_MARKS_ATTR = "eoShowTabMarks";
  const MARK_SWITCHES = [
    ["doc-opt-para-marks", "btn-toggle-para-marks", "showParaMarks"],
    ["doc-opt-ctrl-marks", "btn-toggle-ctrl-marks", "showCtrlMarks"],
  ];

  let options = { tabMarks: false, printBackground: false };

  function load() {
    try {
      const raw = JSON.parse(host.localStorage?.getItem(STORAGE_KEY) ?? "null");
      options = { tabMarks: raw?.tabMarks === true, printBackground: raw?.printBackground === true };
    } catch {
      options = { tabMarks: false, printBackground: false };
    }
  }

  function save() {
    try {
      host.localStorage?.setItem(STORAGE_KEY, JSON.stringify(options));
    } catch {
      // A blocked store keeps the choice for this session only.
    }
  }

  function applyTabMarks() {
    const root = host.document?.documentElement;
    if (root) root.dataset[TAB_MARKS_ATTR] = String(options.tabMarks);
  }

  function install(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;
    document.getElementById("btn-doc-opt-ok")?.addEventListener("click", () => {
      for (const [checkId, buttonId, key] of MARK_SWITCHES) {
        if (kit.checked(checkId) !== (env.editor?.dataset?.[key] === "true")) document.getElementById(buttonId)?.click();
      }
      options = { tabMarks: kit.checked("doc-opt-tab-marks"), printBackground: kit.checked("doc-opt-print-background") };
      save();
      applyTabMarks();
      kit.closeDialog("doc-options-dialog");
    });
    return (e) => {
      env = e;
      for (const [checkId, , key] of MARK_SWITCHES) kit.setChecked(checkId, e.editor?.dataset?.[key] === "true");
      kit.setChecked("doc-opt-tab-marks", options.tabMarks);
      kit.setChecked("doc-opt-print-background", options.printBackground);
      kit.openDialog("doc-options-dialog");
    };
  }

  load();
  applyTabMarks();

  let open = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("doc-options", (env) => {
    open ??= install(env);
    open(env);
  });

  host.__EASYOFFICE_DOC_OPTIONS__ = {
    printBackground: () => options.printBackground,
    // The `pdf` field of a document save: only a PDF target reads it.
    savePdfField: () => (options.printBackground ? { pdf: { printBackground: true } } : {}),
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
