// 참조 구현 (reference implementation): EasyOffice `slide-select-pane.js` (PD-445)
// adapted for worksheet floating objects Selection Pane (`#sheet-select-dialog`; PD-468).

(function (host) {
  "use strict";

  const DIALOG = "sheet-select-dialog";
  const MIME = "text/plain";
  const MAX_NAME_LEN = 128;

  function cleanName(raw) {
    return String(raw ?? "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, MAX_NAME_LEN);
  }

  function createSheetSelectPane(deps) {
    const {
      document,
      kit,
      getActiveSheetName,
      isProtected,
      buildSnapshot,
      commitSnapshot,
      reconcileSelection,
      getSelectedIds,
      selectObject,
    } = deps;

    const paneRules = host.__EASYOFFICE_SLIDE_SELECT_PANE_RULES__;
    const icons = host.__EASYOFFICE_ICONS__;
    const $ = (id) => document.getElementById(id);

    let dragId = null;
    let editing = false;
    let bound = false;

    function paneNote(msg) {
      kit.note("sheet-select-status", msg);
    }

    function buildPaneRow(el) {
      const selected = getSelectedIds();
      const li = document.createElement("li");
      li.dataset.id = el.id;
      li.draggable = true;
      li.setAttribute("role", "option");
      li.setAttribute("aria-selected", String(selected.includes(el.id)));
      li.className = "slide-select-row" + (el.hidden ? " is-hidden" : "");
      const eye = document.createElement("button");
      eye.type = "button";
      eye.className = "slide-select-eye";
      eye.dataset.eye = el.id;
      eye.setAttribute("aria-pressed", String(!el.hidden));
      eye.setAttribute("aria-label", el.name + (el.hidden ? " 표시" : " 숨기기"));
      eye.title = el.hidden ? "표시" : "숨기기";
      icons?.setIcon(document, eye, el.hidden ? "eye-off" : "eye");
      const name = document.createElement("span");
      name.className = "slide-select-name";
      name.textContent = el.name;
      li.appendChild(eye);
      li.appendChild(name);
      return li;
    }

    function render() {
      const list = $("sheet-select-list");
      if (!list) return;
      const sheet = getActiveSheetName();
      const snap = buildSnapshot(sheet);
      const frontList = paneRules ? paneRules.frontFirst(snap.elements) : [...snap.elements].reverse();
      list.replaceChildren(...frontList.map(buildPaneRow));
      for (const id of ["btn-sheet-select-show-all", "btn-sheet-select-hide-all"]) {
        const btn = $(id);
        if (btn) btn.disabled = snap.elements.length === 0;
      }
    }

    async function toggleVisible(id) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      const snap = buildSnapshot(sheet);
      const el = snap.byId.get(id);
      if (!el) return;
      el.hidden = !el.hidden;
      await commitSnapshot(sheet, snap);
      render();
      paneNote(el.name + (el.hidden ? ": 숨김" : ": 표시"));
    }

    async function setAllVisible(hidden) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      const snap = buildSnapshot(sheet);
      if (!snap.elements.some((e) => e.hidden !== hidden)) return;
      for (const el of snap.elements) el.hidden = hidden;
      await commitSnapshot(sheet, snap);
      render();
      paneNote(hidden ? "모든 개체를 숨겼습니다." : "모든 개체를 표시했습니다.");
    }

    async function moveOrderTo(nextOrder) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      const snap = buildSnapshot(sheet);
      const byId = snap.byId;
      snap.elements = nextOrder.map((id) => byId.get(id)).filter(Boolean);
      await commitSnapshot(sheet, snap);
      render();
      paneNote("순서를 바꿨습니다.");
    }

    async function shiftSingle(id, delta) {
      const sheet = getActiveSheetName();
      const snap = buildSnapshot(sheet);
      const order = snap.elements.map((e) => e.id);
      const i = order.indexOf(id);
      const j = i + delta;
      if (i < 0 || j < 0 || j >= order.length) return;
      [order[i], order[j]] = [order[j], order[i]];
      await moveOrderTo(order);
    }

    function startRename(id) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true) || editing) return;
      const list = $("sheet-select-list");
      const li = [...(list?.children ?? [])].find((r) => r.dataset.id === id);
      const snap = buildSnapshot(sheet);
      const el = snap.byId.get(id);
      if (!li || !el) return;
      const span = li.querySelector(".slide-select-name");
      const input = document.createElement("input");
      input.type = "text";
      input.className = "sheet-tab-edit slide-select-edit";
      input.value = el.name;
      input.maxLength = MAX_NAME_LEN;
      input.setAttribute("aria-label", "개체 이름");
      span.hidden = true;
      span.before(input);
      editing = true;
      let done = false;
      const finish = (commit) => {
        if (done) return;
        done = true;
        editing = false;
        const text = cleanName(input.value);
        input.remove();
        if (commit && text && text !== el.name) {
          const curSnap = buildSnapshot(sheet);
          const target = curSnap.byId.get(id);
          if (target) {
            if (target.kind === "chart") target.raw.title = text;
            else target.raw.name = text;
            void commitSnapshot(sheet, curSnap).then(() => {
              render();
              paneNote("이름을 바꿨습니다.");
            });
            return;
          }
        }
        render();
      };
      input.addEventListener("keydown", (ev) => {
        ev.stopPropagation?.();
        if (ev.key === "Enter") {
          ev.preventDefault();
          finish(true);
        } else if (ev.key === "Escape") {
          ev.preventDefault();
          finish(false);
        }
      });
      input.addEventListener("blur", () => finish(true));
      input.focus();
      input.select?.();
    }

    function bind() {
      if (bound) return;
      bound = true;
      const list = $("sheet-select-list");
      list?.addEventListener("click", (ev) => {
        const eye = ev.target?.closest?.("[data-eye]");
        if (eye) return void toggleVisible(eye.dataset.eye);
        const li = ev.target?.closest?.("li[data-id]");
        if (!li || ev.target?.closest?.("input")) return;
        selectObject(li.dataset.id, { additive: Boolean(ev.shiftKey || ev.ctrlKey || ev.metaKey), raw: true });
        render();
      });
      list?.addEventListener("dblclick", (ev) => {
        const li = ev.target?.closest?.("li[data-id]");
        if (li && !ev.target?.closest?.("[data-eye], input")) startRename(li.dataset.id);
      });
      list?.addEventListener("dragstart", (ev) => {
        const li = ev.target?.closest?.("li[data-id]");
        if (!li || editing) return;
        dragId = li.dataset.id;
        ev.dataTransfer?.setData?.(MIME, dragId);
        if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "move";
      });
      list?.addEventListener("dragover", (ev) => {
        if (dragId && ev.target?.closest?.("li[data-id]")) {
          ev.preventDefault();
          if (ev.dataTransfer) ev.dataTransfer.dropEffect = "move";
        }
      });
      list?.addEventListener("drop", (ev) => {
        const target = ev.target?.closest?.("li[data-id]");
        const id = dragId;
        dragId = null;
        if (!id || !target || !paneRules) return;
        ev.preventDefault();
        const order = buildSnapshot(getActiveSheetName()).elements.map((e) => e.id);
        const next = paneRules.reorder(order, id, target.dataset.id, order.indexOf(id) > order.indexOf(target.dataset.id));
        if (next) void moveOrderTo(next);
      });
      list?.addEventListener("dragend", () => { dragId = null; });

      const picked = () => getSelectedIds().at(-1) || null;
      $("btn-sheet-select-front")?.addEventListener("click", () => { const id = picked(); if (id) void shiftSingle(id, 1); });
      $("btn-sheet-select-back")?.addEventListener("click", () => { const id = picked(); if (id) void shiftSingle(id, -1); });
      $("btn-sheet-select-rename")?.addEventListener("click", () => {
        const id = picked();
        if (id) startRename(id);
        else paneNote("이름을 바꿀 개체를 먼저 고르세요.");
      });
      $("btn-sheet-select-show-all")?.addEventListener("click", () => void setAllVisible(false));
      $("btn-sheet-select-hide-all")?.addEventListener("click", () => void setAllVisible(true));
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((b) =>
        b.addEventListener("click", () => kit.closeDialog(DIALOG))
      );
    }

    function open() {
      bind();
      const sheet = getActiveSheetName();
      reconcileSelection(sheet);
      const snap = buildSnapshot(sheet);
      paneNote(snap.elements.length === 0 ? "이 시트에는 개체가 없습니다." : "");
      render();
      kit.openDialog(DIALOG);
    }

    return {
      bind,
      open,
      render,
      isOpen: () => Boolean($(DIALOG)?.open),
    };
  }

  host.__EASYOFFICE_CREATE_SHEET_SELECT_PANE__ = createSheetSelectPane;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
