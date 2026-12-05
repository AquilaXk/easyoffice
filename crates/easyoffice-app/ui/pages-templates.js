(function (host) {
  "use strict";

  // 파일 > 템플릿으로 별도 저장 of the Pages window: the whole document is saved as a template file (`.dotx`, a WordprocessingML
  // template), with every run format, table and picture the DOCX writer keeps. The name is asked first; the file dialog and the
  // overwrite protection are those of the export (`export-dialog.js` `exportAsFormat`, which cleans the name: no path, no reserved
  // device name, at most 120 characters). The saved file opens again through `서식 파일로 새로 만들기… ▸ .dotx 파일 열기…`
  // (`doc-templates.js`, PD-426). `템플릿 선택 화면에 추가` (a template kept in the app's data folder and listed in that gallery)
  // is not here: the shell has no command that keeps a file there yet (TODO.md).
  // Reuse (구현 원칙 3단계): (1) no library; (2) the export of the document window, the `.dotx` packer of the engine
  // (`docx_bytes_to_dotx`), the dialog kit are used as they are; (3) nothing new but the name dialog.

  const MAX_NAME_CHARS = 64;
  const feedback = (document, text) => {
    const el = document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // The name the user typed, or an error line: 1 to `MAX_NAME_CHARS` characters (the export cleans the rest).
  function checkName(raw) {
    const name = String(raw ?? "").trim();
    if (name === "" || Array.from(name).length > MAX_NAME_CHARS) return { error: "템플릿 이름은 1자 이상 " + MAX_NAME_CHARS + "자 이하로 입력하세요" };
    return { name };
  }

  function bind(document) {
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const status = (text) => {
      const el = document.getElementById("pages-template-status");
      if (el) el.textContent = text;
    };
    document.getElementById("btn-pages-template-file")?.addEventListener("click", async () => {
      const checked = checkName(document.getElementById("pages-template-name")?.value);
      if (checked.error) return status(checked.error);
      const exportAs = host.__EASYOFFICE_EXPORT_AS__;
      if (typeof exportAs !== "function") return status("템플릿으로 저장할 수 없습니다");
      kit.closeDialog("pages-template-dialog");
      await exportAs("dotx", checked.name);
    });
    document.getElementById("pages-template-dialog")?.querySelectorAll("[data-dialog-close]")?.forEach((b) =>
      b.addEventListener("click", () => kit.closeDialog("pages-template-dialog"))
    );
    return kit;
  }

  let kit = null;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("pages-template-save", (env) => {
    const document = env.document;
    // The document window has its own save as a template (`파일 ▸ 서식 파일로 저장`); this one is the Pages window's.
    if (env.editor?.dataset?.eoDocFlavor !== "pages") return feedback(document, "템플릿으로 별도 저장은 이 창에서 쓸 수 없습니다");
    kit ??= bind(document);
    const name = document.getElementById("pages-template-name");
    if (name) name.value = "";
    const el = document.getElementById("pages-template-status");
    if (el) el.textContent = "";
    kit.openDialog("pages-template-dialog");
    name?.focus?.();
    feedback(document, "템플릿으로 별도 저장: 이름을 입력하세요");
  });

  host.__EASYOFFICE_PAGES_TEMPLATES__ = { checkName, MAX_NAME_CHARS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
