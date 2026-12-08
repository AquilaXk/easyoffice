(function (host) {
  "use strict";

  // 홈 > 그리기 > 정렬 > 선택 창 of the slide editor (PD-445): the objects of the slide in front-to-back order, each with a
  // show/hide switch (the eye), a name that can be changed and a place in the order that can be dragged. A hidden object is in
  // the slide but not drawn on the stage, in the show, in a thumbnail, in print or in the PDF. The name is `p:cNvPr@name` and the
  // switch `p:cNvPr@hidden` in PPTX, `draw:name` and `draw:display="none"` in ODP.
  // Reuse (구현 원칙 3단계): (1) no library; (2) the dialog, the list and the in-place name field are the shell's (the animation pane's
  // `dialog-list`, the sheet tab's `sheet-tab-edit` field and its Enter/Esc handling), the order is the canvas's own array and its
  // undo step (`mutateWithUndo`), the drag follows the thumbnail list's; (3) the visibility icons (`eye`, `eye-off`) come from `ui/icons.js`.
  const DIALOG = "slide-select-dialog";
  const KIND_LABELS = Object.freeze({ textbox: "텍스트 상자", shape: "도형", image: "그림", table: "표", chart: "차트" });
  const AUTO_ID = /^el-(\d+)$/;
  const MIME = "text/plain";

  // The name the pane shows: the one the object was given, else its kind and number (`텍스트 상자 3`) or the id a file named it by.
  function displayName(el) {
    if (el.name) return el.name;
    const auto = AUTO_ID.exec(el.id);
    return auto ? (KIND_LABELS[el.kind] || "개체") + " " + auto[1] : el.id;
  }

  // The front-to-back list of `els`: the last element of the slide is the front one and comes first.
  const frontFirst = (els) => [...els].reverse();

  // The back-to-front `order` with `id` put next to `targetId`: behind it when `behind` is true, else in front of it. Null when the
  // order does not change.
  function reorder(order, id, targetId, behind) {
    const from = order.indexOf(id);
    const to = order.indexOf(targetId);
    if (from < 0 || to < 0 || from === to) return null;
    const next = order.filter((x) => x !== id);
    next.splice(next.indexOf(targetId) + (behind ? 0 : 1), 0, id);
    return next.every((x, i) => x === order[i]) ? null : next;
  }

  function createSlideSelectPane(deps, canvas) {
    const { document } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const icons = host.__EASYOFFICE_ICONS__;
    const $ = (id) => document.getElementById(id);
    let dragId = null;
    let editing = false;

    const say = (msg) => kit.note("slide-select-status", msg);
    const els = () => canvas.getElements();
    const byId = (id) => els().find((e) => e.id === id);

    function row(el) {
      const li = document.createElement("li");
      li.dataset.id = el.id;
      li.draggable = true;
      li.setAttribute("role", "option");
      li.setAttribute("aria-selected", String(canvas.getSelectedIds().includes(el.id)));
      li.className = "slide-select-row" + (el.hidden ? " is-hidden" : "");
      const eye = document.createElement("button");
      eye.type = "button";
      eye.className = "slide-select-eye";
      eye.dataset.eye = el.id;
      eye.setAttribute("aria-pressed", String(!el.hidden));
      eye.setAttribute("aria-label", displayName(el) + (el.hidden ? " 표시" : " 숨기기"));
      eye.title = el.hidden ? "표시" : "숨기기";
      icons?.setIcon(document, eye, el.hidden ? "eye-off" : "eye");
      const name = document.createElement("span");
      name.className = "slide-select-name";
      name.textContent = displayName(el);
      li.appendChild(eye);
      li.appendChild(name);
      return li;
    }

    function render() {
      const list = $("slide-select-list");
      if (!list) return;
      list.replaceChildren(...frontFirst(els()).map(row));
      const all = els();
      for (const id of ["btn-slide-select-show-all", "btn-slide-select-hide-all"]) {
        const btn = $(id);
        if (btn) btn.disabled = all.length === 0;
      }
    }

    function toggle(id) {
      const el = byId(id);
      if (!el) return;
      canvas.updateElement(id, { hidden: !el.hidden });
      render();
      say(displayName(byId(id)) + (el.hidden ? ": 표시" : ": 숨김"));
    }

    // 모두 표시 and 모두 숨기기 are one undo step.
    function setAll(hidden) {
      const changed = els().filter((e) => Boolean(e.hidden) !== hidden);
      if (changed.length === 0) return;
      canvas.mutateWithUndo((all) => {
        for (const el of all) {
          if (hidden) el.hidden = true;
          else delete el.hidden;
        }
      });
      render();
      say(hidden ? "모든 개체를 숨겼습니다" : "모든 개체를 표시했습니다");
    }

    function moveTo(id, next) {
      canvas.mutateWithUndo((all) => {
        const byOrder = new Map(all.map((e) => [e.id, e]));
        all.splice(0, all.length, ...next.map((x) => byOrder.get(x)));
      });
      render();
      say("순서를 바꿨습니다");
    }

    function shift(id, by) {
      const order = els().map((e) => e.id);
      const i = order.indexOf(id);
      const j = i + by;
      if (i < 0 || j < 0 || j >= order.length) return;
      const next = [...order];
      [next[i], next[j]] = [next[j], next[i]];
      moveTo(id, next);
    }

    // The name typed in place of the row's name, as the sheet tab's: Enter or leaving the field keeps it, Esc drops it.
    function startRename(id) {
      const li = [...($("slide-select-list")?.children ?? [])].find((row) => row.dataset.id === id);
      const el = byId(id);
      if (!li || !el || editing) return;
      const span = li.querySelector(".slide-select-name");
      const input = document.createElement("input");
      input.type = "text";
      input.className = "sheet-tab-edit slide-select-edit";
      input.value = displayName(el);
      input.maxLength = 64;
      input.setAttribute("aria-label", "개체 이름");
      span.hidden = true;
      span.before(input);
      editing = true;
      let done = false;
      const finish = (commit) => {
        if (done) return;
        done = true;
        editing = false;
        const text = host.__EASYOFFICE_SLIDE_FX__.cleanObjectName(input.value);
        input.remove();
        if (commit && text !== displayName(el)) {
          // An empty name gives the object the name it has anyway (`텍스트 상자 3`).
          canvas.updateElement(id, { name: text });
          say(text === "" ? "이름을 되돌렸습니다" : "이름을 바꿨습니다");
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

    function open() {
      if (canvas.getElements().length === 0) say("이 슬라이드에는 개체가 없습니다");
      else say("");
      render();
      kit.openDialog(DIALOG);
    }

    function bind() {
      const list = $("slide-select-list");
      list?.addEventListener("click", (ev) => {
        const eye = ev.target?.closest?.("[data-eye]");
        if (eye) return toggle(eye.dataset.eye);
        const li = ev.target?.closest?.("li[data-id]");
        if (!li || ev.target?.closest?.("input")) return;
        canvas.setSelectedIds([li.dataset.id]);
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
        if (!id || !target) return;
        ev.preventDefault();
        // The list is front-first, so a row dropped on another takes that row's place: in front of it when it came from behind.
        const order = els().map((e) => e.id);
        const next = reorder(order, id, target.dataset.id, order.indexOf(id) > order.indexOf(target.dataset.id));
        if (next) moveTo(id, next);
      });
      list?.addEventListener("dragend", () => { dragId = null; });
      const selected = () => canvas.getSelectedIds().at(-1) || null;
      $("btn-slide-select-front")?.addEventListener("click", () => { const id = selected(); if (id) shift(id, 1); });
      $("btn-slide-select-back")?.addEventListener("click", () => { const id = selected(); if (id) shift(id, -1); });
      $("btn-slide-select-rename")?.addEventListener("click", () => { const id = selected(); if (id) startRename(id); else say("이름을 바꿀 개체를 먼저 고르세요"); });
      $("btn-slide-select-show-all")?.addEventListener("click", () => setAll(false));
      $("btn-slide-select-hide-all")?.addEventListener("click", () => setAll(true));
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((b) => b.addEventListener("click", () => kit.closeDialog(DIALOG)));
    }

    function run(act) {
      if (act !== "select-pane") return false;
      open();
      return true;
    }

    return { run, bind, open, render, closeAll: () => kit.closeDialog(DIALOG) };
  }

  host.__EASYOFFICE_SLIDE_SELECT_PANE_RULES__ = { displayName, frontFirst, reorder };
  host.__EASYOFFICE_CREATE_SLIDE_SELECT_PANE__ = createSlideSelectPane;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
