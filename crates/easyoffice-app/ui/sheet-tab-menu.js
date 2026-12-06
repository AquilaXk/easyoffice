(function (host) {
  "use strict";

  // The right-click menu of a sheet tab (PD-208, PD-209): the commands of `sheet-tabs.js` on the
  // tab that was pressed. Shift+F10 and the menu key open it at the focused tab. A
  // command that cannot run now (the last shown sheet cannot go) is
  // greyed out and skipped by the arrow keys.

  // The box of an element in the screen px of the pointer (PD-456).
  const screenRect = (el) => host.__EASYOFFICE_ZOOM__?.screenRect(el) ?? el.getBoundingClientRect();
  const MENU_MARGIN = 2;

  function createSheetTabMenu({ document, getTabs, ui }) {
    const $ = (id) => document.getElementById(id);
    const menu = () => $("sheet-tab-menu");
    const tabOf = (name) => Array.from(document.querySelectorAll("#sheet-tab-bar .sheet-tab-btn[data-sheet-tab]")).find((t) => t.dataset.sheetTab === name) || null;
    const items = () => Array.from(menu().querySelectorAll(":scope > .md-item, :scope > .md-sub")).filter((el) => !el.hidden && el.getAttribute("aria-disabled") !== "true");
    const sub = () => menu().querySelector(".md-sub");
    const subPanel = () => $("sheet-tab-color-panel");
    const subItems = () => Array.from(subPanel().querySelectorAll("button"));
    let menuSheet = null;

    // Which command each item runs on the sheet that was pressed.
    const COMMANDS = {
      insert: (tabs, sheet) => tabs.insert(sheet),
      delete: (tabs, sheet) => tabs.remove(sheet),
      rename: (tabs, sheet) => ui.startRename(sheet),
      "move-copy": (tabs, sheet) => tabs.movePlace(sheet),
      hide: (tabs, sheet) => tabs.hide(sheet),
      unhide: (tabs) => tabs.unhide(),
      "select-all": (tabs, sheet) => tabs.selectAll(sheet),
      ungroup: (tabs) => tabs.ungroup(),
    };

    // The states of `tabs.can` that grey an item out.
    const ENABLED_BY = {
      insert: "insert",
      delete: "delete",
      rename: "rename",
      "move-copy": "moveCopy",
      hide: "hide",
      unhide: "unhide",
      "select-all": "selectAll",
      ungroup: "ungroup",
    };

    // The `탭 색` palette: the colours of the style bar, 색 없음 and 다른 색..., for the tab that was pressed.
    function fillColors(sheet) {
      const input = $("sheet-tab-color-input");
      const apply = (color) => {
        closeMenu();
        void Promise.resolve(getTabs().setTabColor(sheet, color === "" ? null : color.slice(1))).catch(() => {});
      };
      host.__EASYOFFICE_COLOR_PICKER__.fillMenuPalette(subPanel(), {
        onSelect: apply,
        input,
        current: host.__EASYOFFICE_SHEET_LAYOUT__.tabColorOf(sheet) || "",
      });
      input.onchange = () => apply(input.value);
    }

    // A key opens the panel (`open` shows it; the pointer shows it by hovering).
    function openSub() {
      sub().classList.add("open");
      placeSub();
    }

    // The panel opens beside the item; a window edge that would cut it moves it up.
    function placeSub() {
      const panel = subPanel();
      panel.style.top = "";
      const bottom = screenRect(panel).bottom;
      const room = (host.innerHeight || document.documentElement.clientHeight) - MENU_MARGIN;
      if (bottom > room) panel.style.top = -4 - (bottom - room) + "px";
    }

    function closeMenu() {
      const el = menu();
      sub()?.classList.remove("open");
      if (el && !el.hidden) el.hidden = true;
    }

    function openMenu(tab, x, y) {
      const el = menu();
      if (!el) return;
      menuSheet = tab.dataset.sheetTab;
      const can = getTabs().can(menuSheet);
      if (!can.tabColor) sub().setAttribute("aria-disabled", "true");
      else sub().removeAttribute("aria-disabled");
      fillColors(menuSheet);
      for (const item of el.querySelectorAll("[data-tab-act]")) {
        const key = ENABLED_BY[item.dataset.tabAct];
        const off = key !== undefined && !can[key];
        if (off) item.setAttribute("aria-disabled", "true");
        else item.removeAttribute("aria-disabled");
      }
      el.hidden = false;
      el.style.left = "0px";
      el.style.top = "0px";
      const vw = host.innerWidth || document.documentElement.clientWidth;
      const vh = host.innerHeight || document.documentElement.clientHeight;
      // The strip sits at the bottom of the window: the menu opens upward from the top of the tab.
      el.style.left = Math.max(0, Math.min(x, vw - el.offsetWidth - MENU_MARGIN)) + "px";
      el.style.top = Math.max(0, Math.min(y - el.offsetHeight, vh - el.offsetHeight - MENU_MARGIN)) + "px";
      items()[0]?.focus();
    }

    function onMenuKeydown(ev) {
      const inSub = subPanel().contains(document.activeElement);
      if (inSub) return onSubKeydown(ev);
      sub().classList.remove("open");
      const list = items();
      const at = list.indexOf(document.activeElement);
      if ((ev.key === "ArrowRight" || ev.key === "Enter" || ev.key === " ") && document.activeElement === sub()) {
        ev.preventDefault();
        openSub();
        subItems()[0]?.focus();
      } else if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
        ev.preventDefault();
        list[(at + (ev.key === "ArrowDown" ? 1 : -1) + list.length) % list.length]?.focus();
      } else if (ev.key === "Home" || ev.key === "End") {
        ev.preventDefault();
        list[ev.key === "Home" ? 0 : list.length - 1]?.focus();
      } else if (ev.key === "Escape" || ev.key === "Tab") {
        ev.preventDefault();
        closeMenu();
        tabOf(menuSheet)?.focus();
      } else if (ev.key === "Enter" || ev.key === " ") {
        ev.preventDefault();
        document.activeElement?.click?.();
      }
    }

    // Inside the palette the arrows move between its swatches and buttons, Left and Escape go back to the item.
    function onSubKeydown(ev) {
      const list = subItems();
      const at = list.indexOf(document.activeElement);
      if (ev.key === "Escape" || ev.key === "ArrowLeft") {
        ev.preventDefault();
        ev.stopPropagation();
        sub().focus();
        sub().classList.remove("open");
      } else if (ev.key === "ArrowDown" || ev.key === "ArrowUp" || ev.key === "ArrowRight") {
        ev.preventDefault();
        const step = ev.key === "ArrowUp" ? -1 : 1;
        list[(at + step + list.length) % list.length]?.focus();
      } else if (ev.key === "Home" || ev.key === "End") {
        ev.preventDefault();
        list[ev.key === "Home" ? 0 : list.length - 1]?.focus();
      }
    }

    function bind() {
      const bar = $("sheet-tab-bar");
      bar?.addEventListener("contextmenu", (ev) => {
        const tab = ev.target?.closest?.(".sheet-tab-btn[data-sheet-tab]");
        if (!tab) return;
        ev.preventDefault();
        openMenu(tab, ev.clientX, screenRect(tab).top);
      });
      bar?.addEventListener("keydown", (ev) => {
        const tab = ev.target?.closest?.(".sheet-tab-btn[data-sheet-tab]");
        if (!tab || !(ev.key === "ContextMenu" || (ev.key === "F10" && ev.shiftKey))) return;
        ev.preventDefault();
        const box = screenRect(tab);
        openMenu(tab, box.left, box.top);
      });
      const el = menu();
      el?.addEventListener("keydown", onMenuKeydown);
      sub()?.addEventListener("mouseenter", placeSub);
      el?.addEventListener("contextmenu", (ev) => ev.preventDefault());
      for (const item of el?.querySelectorAll("[data-tab-act]") || []) {
        item.addEventListener("click", () => {
          if (item.getAttribute("aria-disabled") === "true") return;
          const run = COMMANDS[item.dataset.tabAct];
          const sheet = menuSheet;
          closeMenu();
          if (run && sheet) void Promise.resolve(run(getTabs(), sheet)).catch(() => {});
        });
      }
      document.addEventListener("mousedown", (ev) => {
        if (el && !el.hidden && !el.contains(ev.target)) closeMenu();
      });
      host.addEventListener?.("resize", closeMenu);
      host.addEventListener?.("blur", closeMenu);
    }

    // 서식 > 시트 > 탭 색: the palette of the tab menu, opened at the tab of `sheet`.
    function openColor(sheet) {
      const tab = tabOf(sheet);
      if (!tab || !getTabs().can(sheet).tabColor) return false;
      const box = screenRect(tab);
      openMenu(tab, box.left, box.top);
      openSub();
      subItems()[0]?.focus();
      return true;
    }

    return { bind, closeMenu, openColor };
  }

  host.__EASYOFFICE_CREATE_SHEET_TAB_MENU__ = createSheetTabMenu;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
