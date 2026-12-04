(function (host) {
  "use strict";

  // 애니메이션 > 고급 애니메이션 > 애니메이션 복사 of the slide editor (PD-445): takes the animations of the selected object and puts
  // them on the next object that is clicked (the objects' own animations are replaced). One click on the button copies for one object;
  // a double click keeps it until Esc or another click on the button, as the format painter does in the other windows.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the pattern is `slide-painter.js` (the layer click that follows the selection and Esc
  // from the tool handler), the animation list and the group lookup (`topOf`) are `slide-anim.js`'s and `slide-group.js`'s; (3) nothing new.
  const MSG_NOTHING = "애니메이션을 복사할 개체를 먼저 선택하세요";
  const MSG_NONE = "복사할 애니메이션이 없습니다";
  const MSG_ARMED = "애니메이션을 적용할 개체를 클릭하세요";
  const BUTTON = "btn-slide-anim-painter";

  // The animations of `source` as they go on `target`: the same effects in the same order, trigger as it was.
  function copiesFor(anims, source, target) {
    return anims.filter((a) => a.target === source).map((a) => ({ ...structuredClone(a), target }));
  }

  // `anims` with the ones of the targets replaced by the copies; the copies go at the end in the order of the targets.
  function applyCopies(anims, source, targets) {
    const gone = new Set(targets);
    return [...anims.filter((a) => !gone.has(a.target)), ...targets.flatMap((t) => copiesFor(anims, source, t))];
  }

  function createSlideAnimCopy(deps, canvas) {
    const { document, slideDeckState: deck, getActiveSlideIndex, pushUndoSnapshot, noteActivity } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const layer = () => document.getElementById("slide-canvas-layer");
    const button = () => document.getElementById(BUTTON);
    const groupApi = () => host.__EASYOFFICE_SLIDE_GROUP__;
    const slide = () => deck[getActiveSlideIndex()];
    let source = null; // id of the object (or group) the animations come from
    let locked = false;

    const topIds = (ids) => [...new Set(ids.map((id) => groupApi().topOf(slide(), id)))];

    function disarm() {
      if (source === null) return;
      source = null;
      locked = false;
      layer()?.removeEventListener("click", onClick);
      button()?.setAttribute("aria-pressed", "false");
    }

    function paste() {
      const sl = slide();
      const targets = topIds(canvas.getSelectedIds()).filter((id) => id !== source);
      if (!sl || source === null || targets.length === 0) return;
      pushUndoSnapshot(false);
      sl.anims = applyCopies(sl.anims || [], source, targets);
      noteActivity?.();
      say("애니메이션 복사 적용 완료");
    }

    // The click selects the object first (the canvas handles the press); the animations go on whatever is selected afterwards.
    function onClick() {
      if (source === null) return;
      if (topIds(canvas.getSelectedIds()).some((id) => id !== source)) {
        paste();
        if (!locked) disarm();
      }
    }

    function arm(keep) {
      const sl = slide();
      const ids = sl ? topIds(canvas.getSelectedIds()) : [];
      if (ids.length === 0) return say(MSG_NOTHING);
      if (!(sl.anims || []).some((a) => a.target === ids[0])) return say(MSG_NONE);
      source = ids[0];
      locked = keep;
      layer()?.addEventListener("click", onClick);
      button()?.setAttribute("aria-pressed", "true");
      return say(keep ? MSG_ARMED + " (Esc: 끝내기)" : MSG_ARMED);
    }

    // 애니메이션 복사: arms for one object; used again while armed it drops the copy.
    function painter() {
      if (source !== null) {
        disarm();
        return say("애니메이션 복사를 취소했습니다");
      }
      return arm(false);
    }

    // Esc drops the copied animations (the studio hands every key to the tools first).
    function handleKeydown(ev) {
      if (source === null || ev.key !== "Escape") return false;
      ev.preventDefault?.();
      disarm();
      say("애니메이션 복사를 취소했습니다");
      return true;
    }

    function run(act) {
      if (act !== "anim-copy") return false;
      painter();
      return true;
    }

    function bind() {
      // One click arms for one object, the second click of a double click keeps the copy until Esc.
      button()?.addEventListener("click", (ev) => {
        if ((ev.detail || 1) >= 2) {
          if (source !== null) {
            locked = true;
            say(MSG_ARMED + " (Esc: 끝내기)");
          }
          return;
        }
        painter();
      });
    }

    return { run, bind, handleKeydown, closeAll: disarm, isArmed: () => source !== null, isLocked: () => locked };
  }

  host.__EASYOFFICE_SLIDE_ANIM_COPY_RULES__ = { copiesFor, applyCopies };
  host.__EASYOFFICE_CREATE_SLIDE_ANIM_COPY__ = createSlideAnimCopy;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
