(function (host) {
  "use strict";

  // 홈 > 편집 > 선택 of the slide editor (PD-465): 모두 선택 (Ctrl+A) selects every object shown on the slide, 개체 선택 turns the
  // pointer into a rubber band that selects the objects it encloses whole (it stays on until Esc or the item again), and 선택 창…
  // is the selection pane the shape menu already opens (`slide-select-pane.js`).
  // Reuse (구현 원칙 3단계): (1) no library; (2) the selection is the canvas's (`setSelectedIds`, which also keeps the shift-click
  // multi-selection), the menu items and `run(act)` are the slide tools', the rubber band follows the guide layer's overlay style;
  // (3) only the enclosure test is new.
  const MODE = "objects";
  const MSG_EMPTY = "선택할 개체가 없습니다";

  const sorted = (a, b) => [Math.min(a, b), Math.max(a, b)];

  // The ids of `items` (`{ id, rect }` with `left/top/right/bottom`) whose rectangle lies whole inside `band`, edges included.
  // A band that is not finite or has no area (a click) takes none, and a band drawn backwards is the same band.
  function enclosed(items, band) {
    const [left, right] = sorted(band.left, band.right);
    const [top, bottom] = sorted(band.top, band.bottom);
    if (![left, right, top, bottom].every(Number.isFinite) || right === left || bottom === top) return [];
    return items.filter(({ rect }) => rect.left >= left && rect.right <= right && rect.top >= top && rect.bottom <= bottom).map((i) => i.id);
  }

  function createSlideSelectObjects(deps, canvas) {
    const { document, getActiveModule } = deps;
    const $ = (id) => document.getElementById(id);
    const say = (msg) => {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const shown = () => canvas.getElements().filter((e) => !e.hidden);
    let band = null;

    const stage = () => $("slide-stage-box");
    const modeOn = () => stage()?.dataset.selectMode === MODE;

    function cancelBand() {
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseup", onUp);
      if (!band) return;
      band.node.remove();
      band = null;
    }

    function setMode(on) {
      if (!on) cancelBand();
      const box = stage();
      if (!box) return;
      if (on) box.dataset.selectMode = MODE;
      else delete box.dataset.selectMode;
      document.querySelectorAll('[data-slide-act="select-objects"]').forEach((item) => item.setAttribute("aria-checked", String(on)));
    }

    function selectAll() {
      const ids = shown().map((e) => e.id);
      if (ids.length === 0) return say(MSG_EMPTY);
      canvas.setSelectedIds(ids);
      say(`개체 ${ids.length}개를 선택했습니다`);
    }

    // ---- 개체 선택: the rubber band -------------------------------------------------------------

    const screenRect = (node) => host.__EASYOFFICE_ZOOM__?.screenRect(node) ?? node.getBoundingClientRect();
    const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;

    function drawBand(box) {
      const origin = screenRect(box);
      const { x0, y0, x1, y1 } = band;
      Object.assign(band.node.style, {
        left: layoutPx(Math.min(x0, x1) - origin.left) + "px", top: layoutPx(Math.min(y0, y1) - origin.top) + "px",
        width: layoutPx(Math.abs(x1 - x0)) + "px", height: layoutPx(Math.abs(y1 - y0)) + "px",
      });
    }

    function onDown(ev) {
      const box = stage();
      if (!modeOn() || ev.button !== 0 || !box) return;
      cancelBand();
      ev.preventDefault();
      ev.stopImmediatePropagation();
      const node = document.createElement("div");
      node.className = "slide-marquee";
      node.setAttribute("aria-hidden", "true");
      box.appendChild(node);
      band = { node, x0: ev.clientX, y0: ev.clientY, x1: ev.clientX, y1: ev.clientY };
      drawBand(box);
      document.addEventListener("mousemove", onMove);
      document.addEventListener("mouseup", onUp);
    }

    function onMove(ev) {
      if (!band) return;
      band.x1 = ev.clientX;
      band.y1 = ev.clientY;
      drawBand(stage());
    }

    function onUp(ev) {
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseup", onUp);
      if (!band) return;
      onMove(ev);
      const { node, x0, y0, x1, y1 } = band;
      band = null;
      node.remove();
      const items = shown().flatMap((e) => {
        const card = stage().querySelector(`.slide-el[data-element-id="${host.CSS?.escape ? host.CSS.escape(e.id) : e.id}"]`);
        return card ? [{ id: e.id, rect: screenRect(card) }] : [];
      });
      const ids = enclosed(items, { left: x0, top: y0, right: x1, bottom: y1 });
      canvas.setSelectedIds(ids);
      if (ids.length > 0) say(`개체 ${ids.length}개를 선택했습니다`);
    }

    // ---- keys and menu --------------------------------------------------------------------------

    const isTextTarget = (t) => Boolean(t?.isContentEditable) || ["INPUT", "TEXTAREA", "SELECT"].includes(t?.tagName);

    function handleKeydown(e) {
      if (getActiveModule() !== "SLIDE" || document.querySelector("dialog[open]")) return false;
      if (e.key === "Escape" && modeOn()) {
        e.preventDefault();
        setMode(false);
        return true;
      }
      const target = e.target || document.activeElement;
      const isSelectAll = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "a";
      if (!isSelectAll || isTextTarget(target) || $("slide-thumb-list")?.contains?.(target)) return false;
      e.preventDefault();
      selectAll();
      return true;
    }

    function run(act) {
      if (act === "select-all") selectAll();
      else if (act === "select-objects") setMode(!modeOn());
      else return false;
      return true;
    }

    function bind() {
      stage()?.addEventListener("mousedown", onDown, true);
      host.addEventListener?.("blur", cancelBand);
    }

    return { run, bind, handleKeydown, onRender: cancelBand, closeAll: () => setMode(false) };
  }

  host.__EASYOFFICE_SLIDE_SELECT_OBJECTS_RULES__ = { enclosed };
  host.__EASYOFFICE_CREATE_SLIDE_SELECT_OBJECTS__ = createSlideSelectObjects;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
