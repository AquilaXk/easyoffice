(function (host) {
  "use strict";

  // 보기 > 컬러/회색조 of the slide editor (PD-449): 컬러, 회색조, 흑백. The mode only changes how the slide and its thumbnails
  // are shown (`data-color-view` on the slide pane, a CSS filter); the deck, the file and the printout keep their colors, and the
  // show is not affected. A new window starts in 컬러, as the mode is not part of the file.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the menu radio items, `run(act)` and `closeAll` of the slide tools; (3) nothing else is new.
  const MODES = Object.freeze(["color", "grayscale", "bw"]);
  const PREFIX = "view-color:";

  function createSlideViewColor(deps) {
    const { document } = deps;
    let mode = "color";

    function paint() {
      const pane = document.getElementById("pane-slide");
      if (pane) pane.dataset.colorView = mode;
      document.querySelectorAll(`[data-slide-act^="${PREFIX}"]`).forEach((item) => {
        item.setAttribute("aria-checked", item.dataset.slideAct === PREFIX + mode ? "true" : "false");
      });
    }

    // A mode that is not one of the three leaves the view as it is.
    function run(act) {
      if (typeof act !== "string" || !act.startsWith(PREFIX)) return false;
      const next = act.slice(PREFIX.length);
      if (MODES.includes(next)) {
        mode = next;
        paint();
      }
      return true;
    }

    return { run, bind: paint, closeAll: () => {}, mode: () => mode };
  }

  host.__EASYOFFICE_CREATE_SLIDE_VIEW_COLOR__ = createSlideViewColor;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
