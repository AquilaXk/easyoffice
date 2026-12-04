(function (host) {
  "use strict";

  // 홈 ▸ 클립보드 ▸ 붙여넣기 ▸ 선택하여 붙여넣기 of the word processor window (PD-446): a list of the formats the clipboard holds
  // (HTML 형식, 서식 없는 텍스트, 그림) and the paste of the one that is picked. Reuse (구현 원칙 3단계): (1) the dialog kit and the
  // dialog markup of the sheet's 선택하여 붙여넣기 (`sheet-dialog-kit.js`, `#sheet-paste-dialog`), and every paste path of
  // `doc-paste.js` (clean-up, inert parser, limits); (2) no library holds a clipboard dialog; (3) the rest is plain DOM work.
  // Ctrl+Alt+V (⌥⌘V) opens it from the editor, as the sheet window does.

  const FORMATS = [
    { id: "html", label: "HTML 형식", kind: "keep" },
    { id: "text", label: "서식 없는 텍스트", kind: "text" },
    { id: "picture", label: "그림", kind: "picture" },
  ];
  const MSG_NO_CONTENT = "붙일 클립보드 내용이 없습니다";

  // The formats `found` (`readClipboardFormats`) holds that a paste can use.
  function availableFormats(found, api) {
    const html = api.htmlUsable(found);
    // A picture of the HTML is one the model takes: a PNG or JPEG `data:` address, or one that is filled in from the RTF or converted.
    const inHtml = html && (/<img\b[^>]*\bsrc\s*=\s*["']?\s*data:image\//i.test(found.html) || host.__EASYOFFICE_DOC_CLIPBOARD_IMAGES__.needsAsyncImagePrep(found.html, found.rtf));
    const has = { html, text: Boolean(found.text), picture: Boolean(found.image) || Boolean(inHtml) };
    return FORMATS.filter((format) => has[format.id]);
  }

  let state = null;

  function bindDialog(document) {
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    document.getElementById("btn-doc-ps-ok")?.addEventListener("click", () => {
      const job = state;
      const format = FORMATS.find((f) => f.id === kit.val("doc-ps-format"));
      if (!job || !format) return;
      state = null;
      kit.closeDialog("doc-paste-special-dialog");
      void job.api.pasteFormats(job.found, format.kind, job.range);
    });
    return kit;
  }

  let kitOf = null;

  async function open(api) {
    const document = host.document;
    const setFeedback = (text) => {
      const el = document.getElementById("status-command-feedback");
      if (el) el.textContent = text;
    };
    const range = api.rangeForLater();
    const found = await api.readClipboardFormats(null);
    const formats = availableFormats(found, api);
    if (formats.length === 0) {
      setFeedback(found.textTooLarge || found.htmlTooLarge ? "붙여넣을 내용이 너무 큽니다" : MSG_NO_CONTENT);
      return false;
    }
    kitOf ??= bindDialog(document);
    const select = document.getElementById("doc-ps-format");
    select.replaceChildren(
      ...formats.map((format) => {
        const option = document.createElement("option");
        option.value = format.id;
        option.textContent = format.label;
        return option;
      }),
    );
    kitOf.setSelect("doc-ps-format", formats[0].id);
    kitOf.note("doc-ps-status", found.htmlTooLarge ? "HTML이 너무 커서 목록에서 뺐습니다" : "");
    state = { api, found, range };
    kitOf.openDialog("doc-paste-special-dialog");
    return true;
  }

  // Ctrl+Alt+V (⌥⌘V) runs the menu item of the same command, so the word processor window (where the item is shown) is the
  // only place it acts.
  function onShortcut(ev) {
    if (!(ev.ctrlKey || ev.metaKey) || !ev.altKey || ev.shiftKey) return;
    const document = host.document;
    if (String(ev.code ?? "") !== "KeyV" && String(ev.key ?? "").toLowerCase() !== "v") return;
    if (!document?.getElementById("doc-editor")?.contains?.(ev.target)) return;
    const item = document.querySelector('.md-item[data-studio-menu-cmd="paste-special"]');
    if (!item || item.hidden || item.closest?.("[hidden]")) return;
    ev.preventDefault?.();
    item.click();
  }
  host.document?.addEventListener?.("keydown", onShortcut);

  host.__EASYOFFICE_DOC_PASTE_SPECIAL__ = { open, availableFormats, FORMATS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
