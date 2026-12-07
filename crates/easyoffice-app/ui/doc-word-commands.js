(function (host) {
  "use strict";

  // The studio commands that only the word processor window (the Word program's menus) has: 서식 > 단락…, the format
  // painter and 서식 지우기, the date and time, bookmarks and cross references, section breaks, and the others in
  // `doc-*` files that call `register`. The command dispatcher (`workspace-tools.js`) asks `run` before it falls back to
  // the shared commands; `run` answers true when it handled the command. The Hangul window never reaches it, and the Pages
  // window reaches only the ones in `PAGES_COMMANDS` (PD-399): the commands its menus name, each one the reference app's.

  const handlers = new Map();

  const PAGES_COMMANDS = new Set([
    "insert-datetime", "insert-bookmark", "insert-textbox", "layout-watermark", "home-highlight", "text-case-none", "text-case-all", "text-case-small", "text-case-title",
    "text-case-upper", "text-case-lower",
    "image-wrap-inline", "image-wrap-square", "image-wrap-topBottom", "image-wrap-top-bottom", "image-wrap-behind", "image-wrap-front",
    "image-crop", "image-rotate-right", "image-rotate-left", "image-mask-edit", "image-mask-remove", "image-original-size",
    "image-mask-shape", "image-mask-selection",
    "doc-obj-front", "doc-obj-forward", "doc-obj-backward", "doc-obj-back", "doc-obj-select-pane",
    "doc-obj-align-left", "doc-obj-align-center", "doc-obj-align-right", "doc-obj-align-top", "doc-obj-align-middle", "doc-obj-align-bottom",
    "doc-obj-dist-h", "doc-obj-dist-v", "doc-obj-group", "doc-obj-ungroup", "doc-obj-regroup", "doc-obj-lock",
    "pages-layout-view",
    "section-break-next-page", "view-page-thumbnails", "pages-template-save",
    "para-tabs", "layout-columns-dialog", "insert-dropcap-none", "insert-dropcap-drop", "insert-dropcap-margin", "insert-dropcap-options",
  ]);
  const ALLOW_WHEN_RESTRICTED = new Set([
    "doc-restrict-editing", "doc-review-pane-toggle", "doc-review-pane-horizontal",
    "doc-markup-all", "doc-markup-simple", "doc-markup-none", "doc-markup-original",
    "doc-obj-select-pane", "pages-layout-view", "view-reading", "view-page-thumbnails",
    "doc-options", "doc-properties", "doc-compare", "doc-encrypt",
  ]);
  const isPagesWindow = (env) => env.module === "DOC" && env.editor?.dataset?.eoDocFlavor === "pages";
  const isWordWindow = (env) => env.module === "DOC" && env.editor?.dataset?.eoDocFlavor !== "pages";

  function register(cmd, handler) {
    handlers.set(cmd, handler);
  }

  function run(cmd, env) {
    if (cmd === "doc-properties" && (env?.module === "SHEET" || env?.module === "SLIDE")) {
      return Boolean(host.__EASYOFFICE_OFFICE_PROPS__?.openForModule(env));
    }
    if (cmd === "doc-encrypt" && (env?.module === "DOC" || env?.module === "SHEET" || env?.module === "SLIDE" || env?.module === "PDF")) {
      return Boolean(host.__EASYOFFICE_OFFICE_PASSWORD__?.openEncryptDialog(env));
    }
    const handler = handlers.get(cmd);
    if (!handler) return false;
    if (isWordWindow(env) || (isPagesWindow(env) && PAGES_COMMANDS.has(cmd))) {
      if (host.__EASYOFFICE_DOC_REVIEW_PANE__?.isEditingBlocked?.(env?.editor) && !ALLOW_WHEN_RESTRICTED.has(cmd)) {
        const fb = env?.document?.getElementById?.("status-command-feedback");
        if (fb) fb.textContent = "편집 제한이 적용된 문서입니다";
        return true;
      }
      handler(env);
    }
    return true;
  }

  register("para-dialog", (env) => host.__EASYOFFICE_DOC_LINE_SPACING__.openParagraphDialog(env.document, env.runs));

  host.__EASYOFFICE_DOC_WORD_COMMANDS__ = { register, run, has: (cmd) => handlers.has(cmd), get: (cmd) => handlers.get(cmd) };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
