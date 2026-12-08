// EasyOffice 코파일럿 팝업 메뉴·모드 선택기(WAI-ARIA menu/menuitemradio `aria-checked`, assistant-ui 목록 스타일) (PD-388).
// 메뉴 위치 충돌 배치는 floating-ui 경계 반전/클램핑 규칙(`placeMenu`) 및 LibreChat Feedback.tsx `gutter={8}`을 따른다.

(function (host) {
  "use strict";

  const GAP_PX = 6; // assistant-ui `sideOffset={6}`(ActionBarMore·ModelSelector 메뉴)
  const EDGE_PX = 8;
  const FEEDBACK_GUTTER_PX = 8;

  /**
   * 뷰포트 경계 충돌 계산: 선호 방향(`preferred`: "down"|"up")이 뷰포트 여유 안에 들면 유지하고,
   * 넘치면 반대 방향 중 여유 공간이 더 큰 쪽을 택한다(넘친 양이 같으면 선호 방향). 가로는 뷰포트 여백 안으로 고정한다.
   */
  function placeMenu({ view, menu, box, preferred, gap = GAP_PX, align }) {
    const menuW = menu.offsetWidth || 0;
    const menuH = menu.offsetHeight || 0;
    const vw = Number(view.innerWidth) || 0;
    const vh = Number(view.innerHeight) || 0;

    const availDown = vh - EDGE_PX - (box.bottom + gap);
    const availUp = box.top - gap - EDGE_PX;
    const need = menuH;
    const overflowDown = Math.max(0, need - availDown);
    const overflowUp = Math.max(0, need - availUp);

    let side = preferred === "up" ? "up" : "down";
    if (side === "down" && overflowDown > 0 && overflowUp < overflowDown) {
      side = "up";
    } else if (side === "up" && overflowUp > 0 && overflowDown < overflowUp) {
      side = "down";
    }

    let rawLeft = box.left;
    if (align === "end") rawLeft = box.right - menuW;
    else if (align === "center") rawLeft = box.left + (box.width - menuW) * 0.5;
    const clampedLeft = Math.max(EDGE_PX, Math.min(rawLeft, vw - menuW - EDGE_PX));
    const topPx = side === "down" ? box.bottom + gap : Math.max(EDGE_PX, box.top - gap - menuH);

    menu.style.left = `${clampedLeft}px`;
    menu.style.bottom = "auto";
    menu.style.top = `${topPx}px`;
    menu.dataset.side = side === "down" ? "bottom" : "top";
  }

  function bindMenuDismiss({ document, view, menu, getTrigger, isOpen, close }) {
    menu.addEventListener("click", (ev) => {
      if (ev.target?.closest?.("button")) close(false);
    });
    document.addEventListener("mousedown", (ev) => {
      const triggerEl = getTrigger();
      if (isOpen() && !menu.contains(ev.target) && !triggerEl?.contains?.(ev.target)) close(false);
    });
    view.addEventListener?.("resize", () => {
      if (isOpen()) close(false);
    });
  }

  function createPopupMenu({ document, trigger, menu, placement = "down", align = "end", gap = GAP_PX, onOpen }) {
    const view = document.defaultView || host;
    let isOpen = false;
    const focusableButtons = () =>
      Array.from(menu.querySelectorAll("button")).filter((btn) => !btn.disabled && !btn.hidden);

    function close(restoreFocus = false) {
      if (!isOpen) return;
      isOpen = false;
      menu.hidden = true;
      trigger.setAttribute("aria-expanded", "false");
      if (restoreFocus) trigger.focus?.();
    }

    function show() {
      onOpen?.();
      isOpen = true;
      menu.hidden = false;
      trigger.setAttribute("aria-expanded", "true");
      placeMenu({ view, menu, box: trigger.getBoundingClientRect(), preferred: placement, gap, align });
      focusableButtons()[0]?.focus?.();
    }

    function moveMenuFocus(key) {
      const items = focusableButtons();
      if (items.length === 0) return;
      const cur = items.indexOf(document.activeElement);
      let nextIdx = 0;
      if (key === "End") nextIdx = items.length - 1;
      else if (key === "ArrowDown") nextIdx = cur < 0 ? 0 : (cur + 1) % items.length;
      else if (key === "ArrowUp") nextIdx = cur <= 0 ? items.length - 1 : cur - 1;
      items[nextIdx].focus?.();
    }

    trigger.addEventListener("click", () => (isOpen ? close(false) : show()));
    menu.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        close(true);
        return;
      }
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp" || ev.key === "Home" || ev.key === "End") {
        ev.preventDefault();
        moveMenuFocus(ev.key);
      }
    });
    bindMenuDismiss({ document, view, menu, getTrigger: () => trigger, isOpen: () => isOpen, close });

    return { close, isOpen: () => isOpen };
  }

  /**
   * 눌린 단추 바로 아래(위쪽 자리가 모자라면 위)에 뜨는 앵커 메뉴(싫어요 이유 목록).
   * 원본 Feedback.tsx의 `Ariakit.Popover placement="bottom" gutter={8}`(단추 아래 가운데, 8px 띄움)을 따른다.
   */
  function createAnchoredMenu({ document, menu }) {
    const view = document.defaultView || host;
    let anchorEl = null;

    function close(restoreFocus = false) {
      if (!anchorEl) return;
      const anchor = anchorEl;
      anchorEl = null;
      menu.hidden = true;
      anchor.setAttribute?.("aria-expanded", "false");
      if (restoreFocus) anchor.focus?.();
    }

    function open(anchor, items) {
      close(false);
      anchorEl = anchor;
      menu.replaceChildren(...items);
      menu.hidden = false;
      anchor.setAttribute?.("aria-expanded", "true");
      placeMenu({ view, menu, box: anchor.getBoundingClientRect(), preferred: "down", gap: FEEDBACK_GUTTER_PX, align: "center" });
      menu.querySelector("button")?.focus?.();
    }

    menu.addEventListener("keydown", (ev) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      close(true);
    });
    bindMenuDismiss({ document, view, menu, getTrigger: () => anchorEl, isOpen: () => anchorEl !== null, close });

    return { open, close, isOpen: () => anchorEl !== null };
  }

  host.__EASYOFFICE_COPILOT_POPUP__ = { createPopupMenu, createAnchoredMenu, placeMenu };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
