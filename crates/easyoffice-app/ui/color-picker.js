(function (host) {
  "use strict";

  // Colour picker of the style bar (PD-098, PD-166): a palette popup with the recent colours and a
  // hidden native `<input type="color">` for "other colour", in place of the visible native input.
  //
  // Reference implementation: the reference app `apps/studio-host/src/ui/color-picker.ts` and
  // `ui/toolbar-popup.ts` (MIT, Copyright (c) 2025-2026 Edward Kim; see THIRD_PARTY_NOTICES.md): the
  // same palette rows, class names (`sb-hl-palette`, `sb-hl-swatch`; the picker-specific ones use the `eo-` prefix), recent-colour
  // list (7 entries, merged with what other windows stored) and popup behaviour (outside press and
  // focus move close it, Esc closes and returns focus to the button, ArrowDown on the button opens it
  // and focuses the first swatch). TypeScript rewritten as JavaScript. The storage key is this app's
  // own, and the stale-document guard for the native chooser is left out because one window edits
  // one document (PD-088).

  const RECENT_KEY = "easyoffice.recent-text-colors";
  const RECENT_LIMIT = 7;
  const HEX_COLOR = /^#[0-9a-f]{6}$/i;
  const GRAY_ROW = ["#000000", "#404040", "#808080", "#c0c0c0", "#e0e0e0", "#f0f0f0", "#ffffff"];
  const PALETTE_ROWS = [
    ["#ff0000", "#ff8000", "#ffff00", "#80ff00", "#00ff00", "#00ff80", "#00ffff"],
    ["#0080ff", "#0000ff", "#8000ff", "#ff00ff", "#ff0080", "#c0c0c0", "#808080"],
    ["#ff9999", "#ffcc99", "#ffff99", "#ccff99", "#99ff99", "#99ffcc", "#99ffff"],
    ["#99ccff", "#9999ff", "#cc99ff", "#ff99ff", "#ff99cc", "#e0e0e0", "#404040"],
    ["#cc0000", "#cc6600", "#cccc00", "#66cc00", "#00cc00", "#00cc66", "#00cccc"],
    ["#0066cc", "#0000cc", "#6600cc", "#cc00cc", "#cc0066", "#999999", "#000000"],
  ];

  const VIEWPORT_MARGIN = 4;
  const POPUP_GAP = 2;

  const ACTIVE_POPUP = new WeakMap();
  const OBSERVED_DOCS = new WeakSet();

  function makeButton(document, label, onClick) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.addEventListener("click", onClick);
    return button;
  }

  function makeSwatch(document, color, onSelect) {
    const swatch = makeButton(document, "", () => onSelect(color));
    swatch.className = "sb-hl-swatch";
    swatch.style.background = color;
    swatch.setAttribute("aria-label", color);
    swatch.title = color;
    return swatch;
  }

  function makeRow(document, colors, onSelect) {
    const row = document.createElement("div");
    row.className = "sb-hl-palette-row";
    for (const color of colors) row.appendChild(makeSwatch(document, color, onSelect));
    return row;
  }

  function readRecent(key) {
    try {
      const saved = JSON.parse(host.localStorage.getItem(key) || "[]");
      if (!Array.isArray(saved)) return [];
      const colors = saved.filter((c) => typeof c === "string" && HEX_COLOR.test(c)).map((c) => c.toLowerCase());
      return [...new Set(colors)].slice(0, RECENT_LIMIT);
    } catch {
      return [];
    }
  }

  // Returns the function that records a chosen colour in the list stored under `key`.
  function appendRecentColors(document, panel, onSelect, key) {
    const recent = document.createElement("div");
    recent.className = "eo-recent-colors";
    const label = document.createElement("div");
    label.textContent = "최근에 사용한 색";
    const row = document.createElement("div");
    row.className = "sb-hl-palette-row";
    recent.appendChild(label);
    recent.appendChild(row);
    panel.appendChild(recent);
    let colors = readRecent(key);
    let hasUnsaved = false;
    const render = () => {
      row.replaceChildren(...colors.map((color) => makeSwatch(document, color, onSelect)));
      if (colors.length === 0) row.textContent = "아직 없음";
    };
    render();
    return (color) => {
      // Other windows' choices merge in unless an earlier save failed and memory is ahead.
      const shared = hasUnsaved ? [] : readRecent(key);
      colors = [...new Set([color, ...shared, ...colors])].slice(0, RECENT_LIMIT);
      try {
        host.localStorage.setItem(key, JSON.stringify(colors));
        hasUnsaved = false;
      } catch {
        hasUnsaved = true;
      }
      render();
    };
  }

  function isInactivePopupHost(document, hostEl) {
    if (!hostEl || hostEl.isConnected === false) return true;
    const ownDialog = hostEl.closest?.("dialog");
    if (ownDialog && !ownDialog.open) return true;
    const openModals = Array.from(document.querySelectorAll?.("dialog") || []).filter(
      (dlg) => dlg.open && !dlg.classList?.contains?.("find-dialog")
    );
    return openModals.length > 0 && !openModals.some((dlg) => dlg.contains?.(hostEl));
  }

  function closePopupIn(container) {
    const document = container?.ownerDocument || container;
    if (!document) return;
    const active = ACTIVE_POPUP.get(document);
    if (!active) return;
    if (!container?.ownerDocument || container.contains?.(active.host) || active.host.isConnected === false) {
      active.close();
    }
  }

  // One set of document listeners tracks the single open popup.
  function observePopups(document) {
    if (OBSERVED_DOCS.has(document)) return;
    OBSERVED_DOCS.add(document);
    const closeOutside = (event) => {
      const active = ACTIVE_POPUP.get(document);
      if (active && !active.host.contains(event.target)) active.close();
    };
    document.addEventListener("mousedown", closeOutside, true);
    document.addEventListener("focusin", closeOutside);
    document.addEventListener("keydown", (event) => {
      const active = ACTIVE_POPUP.get(document);
      if (event.key !== "Escape" || !active) return;
      if (isInactivePopupHost(document, active.host)) {
        active.close();
        return;
      }
      event.stopPropagation?.();
      event.preventDefault?.();
      active.close();
      active.button.focus();
    }, true);
    document.addEventListener("close", (event) => {
      const active = ACTIVE_POPUP.get(document);
      if (active && event.target?.contains?.(active.host)) active.close();
    }, true);
  }

  // Fixed position under the button, flipped above it when the panel would pass the bottom edge and
  // clamped to the window sides. Reference: rhwp-studio `ui/toolbar.ts:505-510` (popup placed from
  // the button's `getBoundingClientRect`) and `:808-810` (clamped to `window.innerWidth/innerHeight`).
  function placePanel(anchor, size, viewport) {
    const below = anchor.bottom + POPUP_GAP;
    const flipped = below + size.height > viewport.height ? anchor.top - POPUP_GAP - size.height : below;
    const maxLeft = viewport.width - size.width - VIEWPORT_MARGIN;
    return {
      left: Math.max(VIEWPORT_MARGIN, Math.min(anchor.left, maxLeft)),
      top: Math.max(VIEWPORT_MARGIN, flipped),
    };
  }

  // A `popover` panel sits in the top layer, so a dialog's overflow cannot clip it.
  function showPanel(button, panel) {
    panel.showPopover?.();
    const screenRect = (node) => host.__EASYOFFICE_ZOOM__?.screenRect(node) ?? node.getBoundingClientRect();
    const size = screenRect(panel);
    const pos = placePanel(screenRect(button), size, { width: host.innerWidth, height: host.innerHeight });
    panel.style.left = `${pos.left}px`;
    panel.style.top = `${pos.top}px`;
  }

  function createPopup(document, hostEl, button, panel) {
    observePopups(document);
    panel.setAttribute("popover", "manual");
    let shown = false;
    const setOpen = (open) => {
      if (shown && !open) panel.hidePopover?.();
      panel.hidden = !open;
      shown = open;
      if (open) showPanel(button, panel);
      hostEl.classList.toggle("open", open);
      button.setAttribute("aria-expanded", String(open));
    };
    const close = () => {
      setOpen(false);
      if (ACTIVE_POPUP.get(document)?.host === hostEl) ACTIVE_POPUP.delete(document);
    };
    const open = () => {
      if (button.disabled) return;
      ACTIVE_POPUP.get(document)?.close();
      setOpen(true);
      ACTIVE_POPUP.set(document, { host: hostEl, button, close });
    };
    close();
    return { open, close, toggle: () => (panel.hidden ? open() : close()) };
  }

  // The palette of the style bar as the body of a menu panel (the sheet tab menu's `탭 색`): the gray row and the
  // colour rows, the button that removes the colour (`clearLabel`) and `다른 색...`, which opens `input` (a
  // `<input type="color">`) whose `change` the caller listens to. `onSelect(color)` gets "#rrggbb" or "" for the
  // removing button; `current` ("rrggbb") marks the swatch that is in use. Replaces what the panel held.
  function fillMenuPalette(panel, { onSelect, input, current = "", clearLabel = "색 없음" }) {
    const document = panel.ownerDocument;
    panel.replaceChildren();
    const mark = (row) => {
      for (const swatch of row.children) swatch.classList.toggle("selected", swatch.title.slice(1) === current);
      return row;
    };
    for (const colors of [GRAY_ROW, ...PALETTE_ROWS]) panel.appendChild(mark(makeRow(document, colors, onSelect)));
    const actions = document.createElement("div");
    actions.className = "sb-hl-palette-actions";
    actions.appendChild(makeButton(document, clearLabel, () => onSelect("")));
    actions.appendChild(makeButton(document, "다른 색…", () => input.click()));
    panel.appendChild(actions);
  }

  // `hostEl` holds the toggle button (`[data-color-toggle]`), the native input and the palette
  // panel (`.sb-hl-palette`). `onSelect(color)` gets "#rrggbb", or "" for "색 없음" (`options.clear`).
  // `options.remember` keeps the recent-colour row (stored under `options.recentKey`, the shared text-colour
  // key by default); `options.clearLabel` names the button that sends "" (default "색 없음").
  function setupColorPicker(hostEl, onSelect, options = {}) {
    const document = hostEl.ownerDocument;
    const button = hostEl.querySelector("[data-color-toggle]");
    const input = hostEl.querySelector("input");
    const panel = hostEl.querySelector(".sb-hl-palette");
    input.tabIndex = -1;
    input.classList.add("eo-color-input");
    input.setAttribute("aria-hidden", "true");
    panel.classList.add("eo-color-palette");
    panel.setAttribute("role", "group");
    panel.setAttribute("aria-label", button.title);
    button.setAttribute("aria-controls", panel.id);
    const popup = createPopup(document, hostEl, button, panel);
    let remember = null;
    const applyColor = (color) => {
      remember?.(color);
      input.value = color;
      popup.close();
      onSelect(color);
    };
    for (const colors of [GRAY_ROW, ...PALETTE_ROWS]) panel.appendChild(makeRow(document, colors, applyColor));
    if (options.remember) remember = appendRecentColors(document, panel, applyColor, options.recentKey || RECENT_KEY);
    const actions = document.createElement("div");
    actions.className = "sb-hl-palette-actions";
    if (options.clear) {
      actions.appendChild(makeButton(document, options.clearLabel || "색 없음", () => {
        popup.close();
        onSelect("");
      }));
    }
    actions.appendChild(makeButton(document, "다른 색…", () => input.click()));
    panel.appendChild(actions);
    // Keeps the editor selection: pressing the picker must not move focus out of the document.
    hostEl.addEventListener("mousedown", (event) => event.preventDefault?.());
    button.addEventListener("click", popup.toggle);
    // The native chooser can commit several times while its window stays open; each commit counts.
    input.addEventListener("change", () => applyColor(input.value));
    button.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowDown") return;
      event.preventDefault?.();
      event.stopPropagation?.();
      popup.open();
      panel.querySelector("button").focus();
    });
    return { open: popup.open, close: popup.close };
  }

  host.__EASYOFFICE_COLOR_PICKER__ = { setupColorPicker, fillMenuPalette, closePopupIn, RECENT_KEY, RECENT_LIMIT, placePanel };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
