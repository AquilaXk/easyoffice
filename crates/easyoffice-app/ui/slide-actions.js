(function (host) {
  "use strict";

  // 삽입 > 링크 > 실행 of the slide editor (PD-455): what a click on an object, or the pointer coming over it, does in the slide show. The
  // dialog `실행 설정` has the two tabs `마우스 클릭` and `마우스 위로`; each is 없음 or 하이퍼링크 to 다음 슬라이드, 이전 슬라이드, 첫째 슬라이드,
  // 마지막 슬라이드 or 슬라이드… (a number). Running a program or a macro is left out on purpose: a deck would then carry code that runs
  // on a click. The action is `actionClick` and `actionHover` of the object (the wire names of `SlideJump`, `slide-fx.js` keeps only
  // those); the show jumps when the object is clicked or the pointer comes over it.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the dialog kit and tabs of the 머리글 및 바닥글 dialog, the object update and undo step of
  // the canvas, and the show's own `goTo`; (3) nothing else is new.
  const DIALOG = "slide-action-dialog";
  const TABS = Object.freeze(["click", "hover"]);
  const PLAIN = new Set(["next", "previous", "first", "last"]);
  const MSG_SELECT = "개체를 먼저 선택하세요";

  // The place a jump takes the show from slide `from` of `count`, or -1 when there is no such slide (a next one after the last).
  function jumpTarget(wire, from, count) {
    if (typeof wire !== "string") return -1;
    const place = wire === "next" ? from + 1 : wire === "previous" ? from - 1 : wire === "first" ? 0 : wire === "last" ? count - 1 : Number(wire.slice(6)) - 1;
    return Number.isInteger(place) && place >= 0 && place < count ? place : -1;
  }

  // Whether `point` ({x, y} in the window) lies in the box of `card`.
  function overPoint(card, point) {
    if (!point || typeof card.getBoundingClientRect !== "function") return false;
    const r = card.getBoundingClientRect();
    return point.x >= r.left && point.x <= r.right && point.y >= r.top && point.y <= r.bottom;
  }

  // After the slides changed their order or number: every `slide:N` of every object names the slide it named before. `before` is the
  // slide list as it was; the slide a jump named is found in `deck` again, or the jump goes when that slide is gone (as a link to a
  // deleted slide does in the presentation program). A jump of the same wire stays as the same string, so nothing else changes.
  function remapActions(before, deck) {
    const place = new Map(deck.map((slide, i) => [slide, i]));
    for (const slide of deck) {
      for (const el of slide.elements || []) {
        for (const key of ["actionClick", "actionHover"]) {
          const wire = el[key];
          if (typeof wire !== "string" || !wire.startsWith("slide:")) continue;
          const now = place.get(before[Number(wire.slice(6)) - 1]);
          if (now === undefined) delete el[key];
          else el[key] = `slide:${now + 1}`;
        }
      }
    }
  }

  function createSlideActions(deps, canvas, ops) {
    const { document, slideDeckState: deck, pushUndoSnapshot } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    // The choice of each tab while the dialog is open: a wire name or null (없음).
    let working = { click: null, hover: null };
    // Where the pointer was last seen in the window ({x, y}), or null (see `bindShow`).
    let pointerAt = null;
    let tab = "click";

    const selected = () => canvas.getElements().filter((e) => canvas.getSelectedIds().includes(e.id));

    // The dialog controls for the wire name of the tab that is shown.
    let filling = false;

    function fillControls() {
      filling = true;
      const wire = working[tab];
      const place = wire?.startsWith("slide:") ? wire.slice(6) : "";
      kit.setSelect("slide-action-kind", wire ? "jump" : "none");
      kit.setSelect("slide-action-target", !wire ? "next" : place ? "slide" : wire);
      kit.setVal("slide-action-slide", place || "1");
      const off = !wire;
      for (const id of ["slide-action-target", "slide-action-slide"]) {
        const el = $(id);
        if (el) el.disabled = off || (id === "slide-action-slide" && !place);
      }
      for (const btn of document.querySelectorAll("#slide-action-dialog [data-sa-tab]")) {
        const active = btn.dataset.saTab === tab;
        btn.classList.toggle("active", active);
        btn.setAttribute("aria-selected", String(active));
        btn.tabIndex = active ? 0 : -1;
      }
      filling = false;
    }

    // The controls written into the choice of the tab that is shown.
    function readControls() {
      if (filling) return undefined;
      if (kit.val("slide-action-kind") === "none") {
        working[tab] = null;
        return fillControls();
      }
      const target = kit.val("slide-action-target");
      const number = Math.round(Number(kit.val("slide-action-slide")) || 1);
      const wire = target === "slide" ? `slide:${Math.min(Math.max(number, 1), deck.length)}` : PLAIN.has(target) ? target : "next";
      working[tab] = host.__EASYOFFICE_SLIDE_FX__.ACTION_WIRE.test(wire) ? wire : null;
      return fillControls();
    }

    function open() {
      const els = selected();
      if (els.length === 0) return say(MSG_SELECT);
      working = { click: els[0].actionClick ?? null, hover: els[0].actionHover ?? null };
      tab = "click";
      kit.note("slide-action-status", els.length > 1 ? `개체 ${els.length}개에 같은 동작을 둡니다` : "");
      fillControls();
      kit.openDialog(DIALOG);
      return undefined;
    }

    // 확인: the choices go to every selected object as one undo step; 없음 takes an action off.
    function commit() {
      const els = selected();
      kit.closeDialog(DIALOG);
      if (els.length === 0) return;
      pushUndoSnapshot(false);
      for (const el of els) canvas.updateElement(el.id, { actionClick: working.click ?? undefined, actionHover: working.hover ?? undefined }, { recordUndo: false });
    }

    // ---- in the show ----------------------------------------------------------------------------

    // Binds the actions of the slide shown: a click on the object, or the pointer coming over it, takes the show to the slide. The
    // object takes the click itself, so it does not also move the show on.
    function bindShow(slideIdx) {
      const slide = deck[slideIdx];
      const frame = document.getElementById("slide-show-frame");
      if (!slide || !frame) return;
      for (const el of slide.elements || []) {
        for (const [event, key] of [["click", "actionClick"], ["mouseenter", "actionHover"]]) {
          const place = jumpTarget(el[key], slideIdx, deck.length);
          const card = place >= 0 ? frame.querySelector(host.__EASYOFFICE_SLIDE_GROUP__.cardSelector(el.id)) : null;
          if (!card) continue;
          if (event === "click") card.style.cursor = "pointer";
          card.style.pointerEvents = "auto";
          const fire = (ev) => {
            // An enter comes before the move event that tells where the pointer is, so `pointerAt` is where it was before. A pointer that
            // was over the object already (the show began or jumped here with the pointer on it, and the browser reports the enter a
            // moment later) is no pointer coming over it.
            if (event === "mouseenter" && overPoint(card, pointerAt)) return;
            // The enter knows where the pointer is now, and the slide it takes the show to has its objects checked against that.
            if (Number.isFinite(ev.clientX)) pointerAt = { x: ev.clientX, y: ev.clientY };
            card.removeEventListener(event, fire);
            ev.stopPropagation?.();
            ops.goToSlide(place);
          };
          card.addEventListener(event, fire);
        }
      }
    }

    function run(act) {
      if (act !== "action-dialog") return false;
      open();
      return true;
    }

    function bind() {
      for (const type of ["mousemove", "mousedown"]) {
        document.addEventListener(type, (ev) => {
          pointerAt = { x: ev.clientX, y: ev.clientY };
        }, true);
      }
      for (const btn of document.querySelectorAll("#slide-action-dialog [data-sa-tab]")) {
        btn.addEventListener("click", () => {
          if (TABS.includes(btn.dataset.saTab)) tab = btn.dataset.saTab;
          fillControls();
        });
      }
      for (const id of ["slide-action-kind", "slide-action-target", "slide-action-slide"]) $(id)?.addEventListener("change", readControls);
      $("btn-slide-action-ok")?.addEventListener("click", commit);
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit.closeDialog(DIALOG)));
    }

    function onShow(event, index) {
      if (event === "slide") bindShow(index);
    }

    return { run, bind, onShow, closeAll: () => kit.closeDialog(DIALOG) };
  }

  host.__EASYOFFICE_SLIDE_ACTIONS__ = { jumpTarget, remapActions };
  host.__EASYOFFICE_CREATE_SLIDE_ACTIONS__ = createSlideActions;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
