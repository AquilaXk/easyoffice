(function (host) {
  "use strict";

  // 보기 > 프레젠테이션 보기 > 읽기용 보기 of the slide editor (PD-465): the slide show plays inside the window, below the title and
  // menu bar and above the status bar, instead of the whole screen. The status bar carries 이전, the slide number, 다음 and 메뉴
  // (다음, 이전, 끝내기); Esc, a click on the slide and the arrow keys are the show's own.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the whole playback, the slide frame, the animations, the keys and the end of the show
  // are `slide-studio.js`'s show (`startShow` with `inWindow`), the status bar buttons are the zoom buttons' style, the menu is the
  // menu bar's panel; (3) nothing else is new.
  const SHOW_LABEL = "슬라이드 쇼";
  const READING_LABEL = "읽기용 보기";

  function createSlideReadingView(deps, canvas, ops) {
    const { document } = deps;
    const $ = (id) => document.getElementById(id);
    const bar = () => $("status-reading-view");
    const menu = () => $("status-reading-menu");
    let active = false;

    function closeMenu() {
      const panel = menu();
      if (panel) panel.hidden = true;
      $("btn-status-reading-menu")?.setAttribute("aria-expanded", "false");
    }

    function setActive(on) {
      active = on;
      if (bar()) bar().hidden = !on;
      $("slide-show-overlay")?.setAttribute("aria-label", on ? READING_LABEL : SHOW_LABEL);
      if (!on) closeMenu();
    }

    // The slide number and the ends: the buttons stop where the view stops.
    function paint() {
      const { index, count, atFirst, atLast } = ops.showPlace();
      $("status-reading-counter").textContent = `${index + 1} / ${count}`;
      $("btn-status-reading-prev").disabled = atFirst;
      $("btn-status-reading-next").disabled = atLast;
    }

    function start() {
      if (active) return;
      ops.startShow(true, { inWindow: true, onStart: () => setActive(true) });
    }

    function toggleMenu() {
      const panel = menu();
      panel.hidden = !panel.hidden;
      $("btn-status-reading-menu").setAttribute("aria-expanded", String(!panel.hidden));
    }

    const ACTS = Object.freeze({ next: () => ops.stepShow(true), prev: () => ops.stepShow(false), exit: () => ops.endShow() });

    function bind() {
      $("btn-status-reading-prev")?.addEventListener("click", () => ops.stepShow(false));
      $("btn-status-reading-next")?.addEventListener("click", () => ops.stepShow(true));
      $("btn-status-reading-menu")?.addEventListener("click", toggleMenu);
      menu()?.querySelectorAll("[data-reading-act]").forEach((item) =>
        item.addEventListener("click", () => {
          closeMenu();
          ACTS[item.dataset.readingAct]?.();
        }));
    }

    // The show tells the tools where it is: a slide was drawn, or the show ended.
    function onShow(kind) {
      if (!active) return;
      if (kind === "end") setActive(false);
      else if (kind === "slide") paint();
    }

    return { run: (act) => (act === "view-reading" ? (start(), true) : false), bind, onShow, closeAll: () => setActive(false) };
  }

  host.__EASYOFFICE_CREATE_SLIDE_READING_VIEW__ = createSlideReadingView;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
