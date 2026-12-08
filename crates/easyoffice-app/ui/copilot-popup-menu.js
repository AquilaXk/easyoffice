// EasyOffice 코파일럿 팝업 메뉴·앵커 팝오버 제어기 (WAI-ARIA menu/menuitemradio, 뷰포트 경계 자동 배치) (PD-388, PD-475).

(function (host) {
  "use strict";

  const DEFAULT_GAP_PX = 6;
  const VIEWPORT_MARGIN_PX = 8;
  const ANCHOR_GUTTER_PX = 8;

  /**
   * 뷰포트 경계를 기준으로 선호 방향(`down`|`up`)과 가로 정렬(`start`|`center`|`end`)을 계산해 고정 좌표를 적용한다.
   */
  function placeMenu({ view, menu, box, preferred, gap = DEFAULT_GAP_PX, align }) {
    const width = menu.offsetWidth || 0;
    const height = menu.offsetHeight || 0;
    const viewportW = Number(view.innerWidth) || 0;
    const viewportH = Number(view.innerHeight) || 0;

    const belowSpace = viewportH - VIEWPORT_MARGIN_PX - (box.bottom + gap);
    const aboveSpace = box.top - gap - VIEWPORT_MARGIN_PX;
    const belowOverflow = Math.max(0, height - belowSpace);
    const aboveOverflow = Math.max(0, height - aboveSpace);

    let side = preferred === "up" ? "up" : "down";
    if (side === "down" && belowOverflow > 0 && aboveOverflow < belowOverflow) {
      side = "up";
    } else if (side === "up" && aboveOverflow > 0 && belowOverflow < aboveOverflow) {
      side = "down";
    }

    let leftPx = box.left;
    if (align === "end") leftPx = box.right - width;
    else if (align === "center") leftPx = box.left + (box.width - width) * 0.5;
    const clampedLeft = Math.max(VIEWPORT_MARGIN_PX, Math.min(leftPx, viewportW - width - VIEWPORT_MARGIN_PX));
    const topPx = side === "down" ? box.bottom + gap : Math.max(VIEWPORT_MARGIN_PX, box.top - gap - height);

    menu.style.left = `${clampedLeft}px`;
    menu.style.bottom = "auto";
    menu.style.top = `${topPx}px`;
    menu.dataset.side = side === "down" ? "bottom" : "top";
  }

  function attachDismissListeners({ document, view, menu, getAnchor, isOpen, close }) {
    menu.addEventListener("click", (ev) => {
      if (ev.target?.closest?.("button")) close(false);
    });
    document.addEventListener("mousedown", (ev) => {
      const anchor = getAnchor();
      if (isOpen() && !menu.contains(ev.target) && !anchor?.contains?.(ev.target)) {
        close(false);
      }
    });
    view.addEventListener?.("resize", () => {
      if (isOpen()) close(false);
    });
  }

  function createPopupMenu({ document, trigger, menu, placement = "down", align = "end", gap = DEFAULT_GAP_PX, onOpen }) {
    const view = document.defaultView || host;
    let opened = false;

    const visibleItems = () =>
      Array.from(menu.querySelectorAll("button")).filter((btn) => !btn.disabled && !btn.hidden);

    function close(restoreFocus = false) {
      if (!opened) return;
      opened = false;
      menu.hidden = true;
      trigger.setAttribute("aria-expanded", "false");
      if (restoreFocus) trigger.focus?.();
    }

    function open() {
      onOpen?.();
      opened = true;
      menu.hidden = false;
      trigger.setAttribute("aria-expanded", "true");
      placeMenu({ view, menu, box: trigger.getBoundingClientRect(), preferred: placement, gap, align });
      visibleItems()[0]?.focus?.();
    }

    function stepFocus(key) {
      const items = visibleItems();
      if (items.length === 0) return;
      const idx = items.indexOf(document.activeElement);
      let target = 0;
      if (key === "End") target = items.length - 1;
      else if (key === "ArrowDown") target = idx < 0 ? 0 : (idx + 1) % items.length;
      else if (key === "ArrowUp") target = idx <= 0 ? items.length - 1 : idx - 1;
      items[target].focus?.();
    }

    trigger.addEventListener("click", () => (opened ? close(false) : open()));
    menu.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        close(true);
        return;
      }
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp" || ev.key === "Home" || ev.key === "End") {
        ev.preventDefault();
        stepFocus(ev.key);
      }
    });
    attachDismissListeners({ document, view, menu, getAnchor: () => trigger, isOpen: () => opened, close });

    return { close, isOpen: () => opened };
  }

  /**
   * 동적 앵커 버튼 아래(공간이 부족하면 위) 가운데 정렬로 띄우는 팝오버 메뉴(싫어요 사유 목록).
   */
  function createAnchoredMenu({ document, menu }) {
    const view = document.defaultView || host;
    let activeAnchor = null;

    function close(restoreFocus = false) {
      if (!activeAnchor) return;
      const anchor = activeAnchor;
      activeAnchor = null;
      menu.hidden = true;
      anchor.setAttribute?.("aria-expanded", "false");
      if (restoreFocus) anchor.focus?.();
    }

    function open(anchor, items) {
      close(false);
      activeAnchor = anchor;
      menu.replaceChildren(...items);
      menu.hidden = false;
      anchor.setAttribute?.("aria-expanded", "true");
      placeMenu({ view, menu, box: anchor.getBoundingClientRect(), preferred: "down", gap: ANCHOR_GUTTER_PX, align: "center" });
      menu.querySelector("button")?.focus?.();
    }

    menu.addEventListener("keydown", (ev) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      close(true);
    });
    attachDismissListeners({ document, view, menu, getAnchor: () => activeAnchor, isOpen: () => activeAnchor !== null, close });

    return { open, close, isOpen: () => activeAnchor !== null };
  }

  host.__EASYOFFICE_COPILOT_POPUP__ = { createPopupMenu, createAnchoredMenu, placeMenu };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
