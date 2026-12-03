(function (host) {
  "use strict";

  // 보기 > 여러 페이지 and 보기 > 전체 화면 of the word processor window (PD-401, PD-405). The multi-page view is the pages of the
  // document side by side, each one whole. The view is the print preview's page layout (`print-preview.js` and
  // `doc-page-print.js`), which already breaks the pages where the screen does and draws the header, the footer and the page
  // number: the first command opens it in its two-page arrangement at the fit-page zoom, and a second use closes it. 전체 화면
  // opens the same view and gives it the whole screen with the Fullscreen API of the page (`requestFullscreen`, the call
  // `slide-studio.js` makes for a slide show); leaving the full screen (the command again, Esc) closes the view it opened, and
  // a view that was open before stays open. Reuse (구현 원칙 3단계): (1) no library has the layout; (2) the print preview and
  // the Fullscreen API call of the slide show are reused as they are; (3) nothing new but the two commands.

  const feedback = (env, text) => {
    const el = env.document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  async function openMultiPage(preview) {
    preview.setArrangement("spread");
    preview.setZoomMode("fit-page");
    return preview.open();
  }

  async function toggleMultiPage(env) {
    const preview = host.__EASYOFFICE_PRINT_PREVIEW__;
    if (!preview) return feedback(env, "여러 페이지 보기를 쓸 수 없습니다");
    if (preview.isOpen()) {
      preview.close();
      return feedback(env, "여러 페이지 보기를 닫았습니다");
    }
    if (await openMultiPage(preview)) feedback(env, "여러 페이지 보기");
  }

  // Whether the multi-page view in the full screen was opened by 전체 화면 (and so closes with it).
  let openedByFullscreen = false;
  let watching = null;

  function leaveFullscreen(document, preview) {
    if (document.fullscreenElement) Promise.resolve(document.exitFullscreen?.()).catch(() => {});
    if (openedByFullscreen && preview?.isOpen()) preview.close();
    openedByFullscreen = false;
  }

  async function toggleFullscreen(env) {
    const { document } = env;
    const preview = host.__EASYOFFICE_PRINT_PREVIEW__;
    if (!preview) return feedback(env, "전체 화면을 쓸 수 없습니다");
    if (document.fullscreenElement) {
      leaveFullscreen(document, preview);
      return feedback(env, "전체 화면을 닫았습니다");
    }
    const wasOpen = preview.isOpen();
    // The request comes first, in the turn of the click: the engine grants a full screen only to a recent user gesture, and
    // laying the pages out can take longer than that.
    const root = document.documentElement;
    let granted = null;
    try {
      granted = typeof root.requestFullscreen === "function" ? Promise.resolve(root.requestFullscreen()) : null;
    } catch {
      granted = null;
    }
    if (!wasOpen && !(await openMultiPage(preview))) {
      granted?.then(() => leaveFullscreen(document, preview), () => {});
      return;
    }
    openedByFullscreen = !wasOpen;
    const shown = granted === null ? false : await granted.then(() => true, () => false);
    if (shown) feedback(env, "전체 화면");
    else {
      openedByFullscreen = false;
      feedback(env, "전체 화면을 쓸 수 없어 여러 페이지 보기만 열었습니다");
    }
    // Esc leaves the full screen without a command: the view that 전체 화면 opened goes with it.
    if (!watching) {
      watching = () => {
        if (!document.fullscreenElement) leaveFullscreen(document, host.__EASYOFFICE_PRINT_PREVIEW__);
      };
      document.addEventListener("fullscreenchange", watching);
    }
  }

  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  commands?.register("view-multipage", toggleMultiPage);
  commands?.register("view-fullscreen", toggleFullscreen);
  host.__EASYOFFICE_DOC_VIEW_PAGES__ = { toggleMultiPage, toggleFullscreen };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
