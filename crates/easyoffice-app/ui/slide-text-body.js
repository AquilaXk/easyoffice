(function (host) {
  "use strict";

  // 홈 > 단락 > 텍스트 방향 (가로, 모든 텍스트를 90° 회전, 모든 텍스트를 270° 회전, 스택형) and 텍스트 맞춤 (위쪽, 중간, 아래쪽) of the
  // slide editor (PD-449). They set `textDir` and `textAnchor` of the selected text boxes and shapes (PPTX `a:bodyPr` `vert` and
  // `anchor`, drawn by `slide-fx.js`); 가로 takes the direction off. One menu choice is one undo step for every object selected.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the selection, the element update and the undo step are the canvas's, the menu radio
  // items and `run(act)` are the slide tools'; (3) nothing else is new.
  const TEXT_KINDS = new Set(["textbox", "shape"]);
  const DIR_PREFIX = "text-dir:";
  const ANCHOR_PREFIX = "text-anchor:";
  const DIRS = Object.freeze(["horz", "rotate90", "rotate270", "stacked"]);
  const ANCHORS = Object.freeze(["top", "middle", "bottom"]);
  const MSG_SELECT = "텍스트 상자나 도형을 먼저 선택하세요";

  function createSlideTextBody(deps, canvas) {
    const { document, pushUndoSnapshot } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const selected = () => {
      const ids = canvas.getSelectedIds();
      return canvas.getElements().filter((e) => ids.includes(e.id) && TEXT_KINDS.has(e.kind));
    };

    // The menu radio items follow the first selected object: its direction (horizontal when it has none) and its place.
    function syncMenu() {
      const el = selected()[0];
      const dir = el?.textDir ?? "horz";
      const anchor = el?.textAnchor ?? (el?.kind === "shape" ? "middle" : "top");
      for (const [prefix, current] of [[DIR_PREFIX, dir], [ANCHOR_PREFIX, anchor]]) {
        document.querySelectorAll(`[data-slide-act^="${prefix}"]`).forEach((item) => {
          item.setAttribute("aria-checked", item.dataset.slideAct === prefix + current ? "true" : "false");
        });
      }
    }

    function apply(patch) {
      const els = selected();
      if (els.length === 0) return say(MSG_SELECT);
      pushUndoSnapshot(false);
      for (const el of els) canvas.updateElement(el.id, patch, { recordUndo: false });
      syncMenu();
      return true;
    }

    // A value outside the lists changes nothing.
    function run(act) {
      if (typeof act !== "string") return false;
      if (act.startsWith(DIR_PREFIX)) {
        const dir = act.slice(DIR_PREFIX.length);
        if (DIRS.includes(dir)) apply({ textDir: dir === "horz" ? null : dir });
        return true;
      }
      if (act.startsWith(ANCHOR_PREFIX)) {
        const anchor = act.slice(ANCHOR_PREFIX.length);
        if (ANCHORS.includes(anchor)) apply({ textAnchor: anchor });
        return true;
      }
      return false;
    }

    return { run, bind: syncMenu, closeAll: () => {}, onRender: syncMenu };
  }

  host.__EASYOFFICE_CREATE_SLIDE_TEXT_BODY__ = createSlideTextBody;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
