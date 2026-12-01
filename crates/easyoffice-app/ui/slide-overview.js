// Clean-room slide overview grid controller (`W3C CSS Grid`, `PD-398` / `PD-415`):
// lays out slide thumbnails in a responsive grid sized by `max(vmin / 5, 150)` px with 16 px gutters,
// supports 2D arrow-key / Home / End navigation, drag reorder, double-click exit, and zero-stringify structural hashing.

(function (host) {
  "use strict";

  const MIN_THUMB_PX = 150;
  const THUMB_VMIN_DIVISOR = 5;
  const GAP_PX = 16;
  const MAX_SIG_DEPTH = 12;

  // Responsive overview cell width: 20% of the smaller viewport dimension, floored at 150 px.
  function thumbWidth(vmin) {
    return Math.max(vmin / THUMB_VMIN_DIVISOR, MIN_THUMB_PX);
  }

  // Maximum columns fitting inside `width` px with `GAP_PX` spacing (at least 1).
  function columnsFor(width, cell) {
    return Math.max(1, Math.floor((width + GAP_PX) / (cell + GAP_PX)));
  }

  // Target index on a `cols`-column grid for keyboard navigation (`null` when unhandled).
  function stepTarget(key, from, cols, count) {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[key];
    if (step === undefined) return key === "Home" ? 0 : key === "End" ? count - 1 : null;
    return Math.max(0, Math.min(count - 1, from + step));
  }

  // Dual 32-bit FNV-1a / Murmur-style hash with exact IEEE-754 double serialization (zero `JSON.stringify` allocations).
  const F64_BUF = new ArrayBuffer(8);
  const F64_VIEW = new Float64Array(F64_BUF);
  const U32_VIEW = new Uint32Array(F64_BUF);

  function mixStep(h, code) {
    h[0] = Math.imul((h[0] ^ code) >>> 0, 0x01000193) >>> 0;
    h[1] = Math.imul((h[1] ^ (code + 0x9e3779b9)) >>> 0, 0x85ebca6b) >>> 0;
  }

  function hashValue(val, h, depth) {
    if (depth > MAX_SIG_DEPTH) return mixStep(h, 0x99);
    if (val === undefined) return mixStep(h, 0x11);
    if (val === null) return mixStep(h, 0x22);
    const t = typeof val;
    if (t === "boolean") return mixStep(h, val ? 0x33 : 0x44);
    if (t === "number") {
      if (!Number.isFinite(val)) return mixStep(h, 0x22);
      F64_VIEW[0] = val === 0 ? 0 : val;
      mixStep(h, 0x55);
      mixStep(h, U32_VIEW[0]);
      return mixStep(h, U32_VIEW[1]);
    }
    if (t === "string") {
      mixStep(h, 0x66);
      mixStep(h, val.length);
      for (let i = 0; i < val.length; i += 1) mixStep(h, val.charCodeAt(i));
      return;
    }
    if (Array.isArray(val)) {
      mixStep(h, 0x77);
      mixStep(h, val.length);
      for (let i = 0; i < val.length; i += 1) hashValue(val[i], h, depth + 1);
      return;
    }
    if (t === "object") {
      mixStep(h, 0x88);
      const keys = Object.keys(val);
      for (let i = 0; i < keys.length; i += 1) {
        const k = keys[i];
        if (val[k] === undefined) continue;
        hashValue(k, h, depth + 1);
        hashValue(val[k], h, depth + 1);
      }
      mixStep(h, 0x89);
    }
  }

  function sigOf(s, idx) {
    const h = [0x811c9dc5, 0x9e3779b9];
    hashValue(s.title, h, 0);
    hashValue(s.lower, h, 0);
    hashValue(s.hidden, h, 0);
    hashValue(s.layout, h, 0);
    hashValue(s.elements, h, 0);
    hashValue(s.background, h, 0);
    hashValue(s.footer, h, 0);
    hashValue(s.insertedNodes, h, 0);
    hashValue(s.titleStyle, h, 0);
    hashValue(s.footer?.number ? idx : 0, h, 0);
    return h[0].toString(36) + ":" + h[1].toString(36);
  }

  function createSlideOverview(deps, canvas, ops) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels } = deps;
    const env = host;
    const $ = (id) => document.getElementById(id);
    let dragFrom = -1;
    let cols = 1;

    const isActive = () => $("slide-sorter") !== null && !$("slide-sorter").hidden;

    let entries = [];
    let selectionOnly = false;

    function buildCell(slide, idx) {
      const cell = document.createElement("button");
      cell.type = "button";
      cell.draggable = true;
      const thumb = document.createElement("span");
      thumb.className = "slide-sorter-thumb";
      host.__EASYOFFICE_SLIDE_STAGE_SIZE__.applyStageSize(thumb, ops.deckAspect(), ops.deckOrientation());
      thumb.appendChild(ops.buildFrame(slide, idx));
      const num = document.createElement("span");
      num.className = "slide-sorter-num";
      cell.appendChild(thumb);
      cell.appendChild(num);
      return cell;
    }

    function mark({ slide, cell }, idx, active) {
      cell.className = "slide-sorter-cell" + (active ? " active" : "") + (slide.hidden ? " is-hidden-slide" : "");
      cell.dataset.slideIdx = String(idx);
      cell.setAttribute(
        "aria-label",
        idx + 1 + "번 슬라이드" + (slide.hidden ? "(숨김)" : "") + ": " + (String(slide.title || "").trim() || "(제목 없음)"),
      );
      if (active) cell.setAttribute("aria-current", "true");
      else cell.removeAttribute("aria-current");
      const num = cell.querySelector(".slide-sorter-num");
      if (num) num.textContent = String(idx + 1);
    }

    function render(full = true) {
      const sorter = $("slide-sorter");
      if (!sorter) return;
      const active = getActiveSlideIndex();
      if (full) {
        const vmin = Math.min(env.innerWidth || 1280, env.innerHeight || 800);
        const width = Math.round(thumbWidth(vmin));
        sorter.style.setProperty("--slide-sorter-cell", width + "px");
        cols = columnsFor(sorter.clientWidth || env.innerWidth || 1280, width);
        const before = new Map(entries.map((e) => [e.slide, e]));
        entries = deck.map((s, i) => {
          const sig = sigOf(s, i);
          const kept = before.get(s);
          return kept && kept.sig === sig ? kept : { slide: s, sig, cell: buildCell(s, i) };
        });
        if (entries.length !== sorter.children.length || entries.some((e, i) => sorter.children[i] !== e.cell)) {
          sorter.replaceChildren(...entries.map((e) => e.cell));
        }
      }
      for (let i = 0; i < entries.length; i += 1) mark(entries[i], i, i === active);
    }

    function focusCell(idx) {
      $("slide-sorter")?.querySelector('[data-slide-idx="' + idx + '"]')?.focus?.();
    }

    function select(idx) {
      if (!deck[idx]) return;
      selectionOnly = true;
      getPanels().switchToSlideIndex(idx);
      selectionOnly = false;
      focusCell(idx);
    }

    function open() {
      if (isActive()) return;
      getPanels().syncActiveSlideDomStylesToDeck();
      $("slide-sorter").hidden = false;
      $("slide-workspace").hidden = true;
      render();
      focusCell(getActiveSlideIndex());
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = "슬라이드 정렬 보기";
    }

    function close() {
      if (!isActive()) return;
      $("slide-sorter").hidden = true;
      $("slide-workspace").hidden = false;
      $("slide-sorter").replaceChildren();
      entries = [];
    }

    function cellOf(ev) {
      const cell = ev.target?.closest?.(".slide-sorter-cell");
      return cell ? Number(cell.dataset.slideIdx) : -1;
    }

    function onKey(ev) {
      if (!isActive() || ev.ctrlKey || ev.metaKey || ev.altKey) return;
      const hit = cellOf(ev);
      const from = hit >= 0 ? hit : getActiveSlideIndex();
      if (ev.key === "Escape") {
        ev.preventDefault();
        close();
      } else if (ev.key === "Enter") {
        ev.preventDefault();
        select(from);
        close();
      } else {
        const to = stepTarget(ev.key, from, cols, deck.length);
        if (to === null) return;
        ev.preventDefault();
        select(to);
      }
    }

    function bind() {
      const sorter = $("slide-sorter");
      if (!sorter) return;
      sorter.addEventListener("keydown", onKey);
      sorter.addEventListener("click", (ev) => {
        const idx = cellOf(ev);
        if (idx >= 0) select(idx);
      });
      sorter.addEventListener("dblclick", (ev) => {
        const idx = cellOf(ev);
        if (idx < 0) return;
        select(idx);
        close();
      });
      sorter.addEventListener("dragstart", (ev) => {
        dragFrom = cellOf(ev);
        if (dragFrom < 0) return;
        if (ev.dataTransfer) {
          ev.dataTransfer.effectAllowed = "move";
          ev.dataTransfer.setData("text/plain", String(dragFrom));
        }
      });
      sorter.addEventListener("dragover", (ev) => {
        if (dragFrom >= 0 && cellOf(ev) >= 0) ev.preventDefault();
      });
      sorter.addEventListener("drop", (ev) => {
        const to = cellOf(ev);
        const from = dragFrom;
        dragFrom = -1;
        if (from < 0 || to < 0) return;
        ev.preventDefault();
        ops.moveSlide(from, to);
        focusCell(to);
      });
      sorter.addEventListener("dragend", () => {
        dragFrom = -1;
      });
      env.addEventListener?.("resize", () => {
        if (isActive()) render();
      });
    }

    const ACTS = { "view-sorter": open, "view-normal": close };
    function run(act) {
      if (!Object.hasOwn(ACTS, act)) return false;
      ACTS[act]();
      return true;
    }

    return { bind, run, closeAll: close, isActive, render, onRender: () => { if (isActive()) render(!selectionOnly); } };
  }

  host.__EASYOFFICE_SLIDE_OVERVIEW_MATH__ = { thumbWidth, columnsFor, stepTarget };
  host.__EASYOFFICE_CREATE_SLIDE_OVERVIEW__ = createSlideOverview;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
