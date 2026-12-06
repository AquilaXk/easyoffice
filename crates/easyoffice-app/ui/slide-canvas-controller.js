// Interactive slide canvas controller (selection, drag/resize/rotate, inline edit, undo).
// Split from slide-canvas.js, which provides __EASYOFFICE_SLIDE_CANVAS_CODEC__ and __EASYOFFICE_SLIDE_CANVAS_INTERNAL__.

(function (host) {
  "use strict";

  const fx = host.__EASYOFFICE_SLIDE_FX__;
  const slideExt = host.__EASYOFFICE_SLIDE_EXT__;
  const groups = host.__EASYOFFICE_SLIDE_GROUP__;
  const { isKnownAspect, stageSizeOf } = host.__EASYOFFICE_SLIDE_STAGE_SIZE__;
  const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  const internal = host.__EASYOFFICE_SLIDE_CANVAS_INTERNAL__;

  const {
    LAYOUT_LABELS, normalizeLayout, normalizeTransition, normalizeSlideElement,
    buildElementDom, positionElementDom, parseImageHeader: parseImageHeaderFallback,
  } = codec;
  const {
    SNAP_TOLERANCE_PT, MIN_EL_W, MIN_EL_H, MAX_ELEMENTS_PER_SLIDE,
    MAX_SINGLE_IMAGE_BYTES, MAX_TOTAL_IMAGE_BYTES, MAX_TEXT_CHARS,
    clamp, round2, altFromHint,
  } = internal;

  const { computeSmartSnap } = host.__EASYOFFICE_CREATE_SLIDE_SNAP__({ clamp, round2, SNAP_TOLERANCE_PT, MIN_EL_W, MIN_EL_H });

  function createSlideCanvas(deps, hooks = {}) {
    const {
      document, slideDeckState: deck, getActiveSlideIndex, getActiveModule,
      getPanels, pushUndoSnapshot, captureWorkspaceSnapshot, pushRawUndoSnapshot, noteActivity,
    } = deps;
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const $ = (id) => document.getElementById(id);

    let selectedId = null, selectedIds = new Set(), snapEnabled = true, activeDrag = null, editingSessionKey = "", onElementDblClick = null;

    const say = (msg) => { const fb = $("status-command-feedback"); if (fb) fb.textContent = msg; };
    const currentAspect = () => (isKnownAspect(deck[0]?.aspect) ? deck[0].aspect : "16:9");
    const currentOrientation = () => (deck[0]?.orientation === "portrait" ? "portrait" : "landscape");
    const currentSlide = () => deck[getActiveSlideIndex()] || deck[0] || null;
    function ensureElements(slide = currentSlide()) {
      if (!slide) return [];
      if (!Array.isArray(slide.elements)) slide.elements = [];
      return slide.elements;
    }
    function nextElementId(elements) {
      const used = new Set(elements.map((e) => String(e.id || "")));
      let n = elements.length + 1;
      while (used.has("el-" + n)) n += 1;
      return "el-" + n;
    }
    function hideSnapGuides() {
      const snapLayer = $("slide-snap-layer");
      if (!snapLayer) return;
      snapLayer.replaceChildren();
      snapLayer.hidden = true;
    }
    function renderSnapGuides(vLine, hLine, stage) {
      const snapLayer = $("slide-snap-layer");
      if (!snapLayer) return;
      snapLayer.replaceChildren();
      if (vLine === null && hLine === null) { snapLayer.hidden = true; return; }
      if (vLine !== null) {
        const line = document.createElement("div");
        line.className = "slide-snap-line slide-snap-line-v";
        line.style.left = round2((vLine / stage.w) * 100) + "%";
        snapLayer.appendChild(line);
      }
      if (hLine !== null) {
        const line = document.createElement("div");
        line.className = "slide-snap-line slide-snap-line-h";
        line.style.top = round2((hLine / stage.h) * 100) + "%";
        snapLayer.appendChild(line);
      }
      snapLayer.hidden = false;
    }
    function beginInlineUndoOnce(key) {
      if (editingSessionKey === key) return;
      const pre = captureWorkspaceSnapshot(false);
      pre.slides = structuredClone(deck);
      pushRawUndoSnapshot(pre);
      editingSessionKey = key;
    }

    function bindEditableNode(node, key, onCommit) {
      editingSessionKey = "";
      node.setAttribute("contenteditable", "plaintext-only");
      node.focus?.();
      const onInput = () => { beginInlineUndoOnce(key); onCommit(String(node.textContent || "")); noteActivity?.(); };
      const onBlur = () => {
        node.removeAttribute("contenteditable");
        node.removeEventListener("input", onInput);
        node.removeEventListener("blur", onBlur);
        editingSessionKey = "";
      };
      node.addEventListener("input", onInput);
      node.addEventListener("blur", onBlur);
    }

    function attachInteractiveHandlers(card, el) {
      card.addEventListener("mousedown", (ev) => {
        if (ev.button !== 0) return;
        const handle = ev.target?.closest?.(".slide-el-handle");
        if (handle) {
          ev.preventDefault?.();
          ev.stopPropagation?.();
          startPointerDrag("resize", handle.dataset.dir || "se", ev, el, card);
          return;
        }
        if (ev.target?.closest?.(".slide-el-rotate")) {
          ev.preventDefault?.();
          ev.stopPropagation?.();
          startRotate(ev, el, card);
          return;
        }
        if (ev.target?.isContentEditable || ev.target?.getAttribute?.("contenteditable") === "plaintext-only") {
          selectElement(el.id);
          return;
        }
        ev.stopPropagation?.();
        const toggledOff = ev.shiftKey && selectedIds.has(el.id);
        selectElement(el.id, { additive: Boolean(ev.shiftKey) });
        card.focus?.();
        if (!toggledOff) startPointerDrag("move", "", ev, el, card);
      });
      card.addEventListener("dblclick", (ev) => {
        ev.stopPropagation?.();
        selectElement(el.id);
        if (el.kind === "textbox" && !el.math) {
          const box = card.querySelector(".slide-el-textbox");
          if (box) {
            fx.beginTextEdit(box, el, render);
            bindEditableNode(box, "tb:" + el.id, (txt) => { el.text = txt.slice(0, MAX_TEXT_CHARS); });
          }
          return;
        }
        if (el.kind === "table") {
          const cell = ev.target?.closest?.("td, th");
          if (cell && card.contains(cell)) {
            const r = Number(cell.dataset.rowIdx), c = Number(cell.dataset.colIdx);
            bindEditableNode(cell, "tbl:" + el.id + ":" + r + ":" + c, (txt) => {
              if (Array.isArray(el.rows?.[r])) el.rows[r][c] = txt.slice(0, 4096);
            });
            return;
          }
        }
        onElementDblClick?.(el);
      });
    }

    function render() {
      const layer = $("slide-canvas-layer");
      if (!layer) return;
      const els = ensureElements(currentSlide());
      const validIds = new Set(els.map((e) => e.id));
      selectedIds.forEach((id) => { if (!validIds.has(id)) selectedIds.delete(id); });
      if (selectedId && !validIds.has(selectedId)) selectedId = Array.from(selectedIds).at(-1) || null;
      if (selectedId && !selectedIds.has(selectedId)) selectedIds.add(selectedId);
      const stage = stageSizeOf(currentAspect(), currentOrientation());
      const hadLayerFocus = layer.contains(document.activeElement);
      layer.replaceChildren(...els.map((el) => { const c = buildElementDom(document, el, stage, { interactive: true, selected: selectedIds.has(el.id) }); attachInteractiveHandlers(c, el); return c; }));
      if (hadLayerFocus) (selectedId && Array.from(layer.children).find((n) => n.dataset?.elementId === selectedId) || $("slide-stage-box"))?.focus?.();
      hideSnapGuides();
    }

    function syncSelectedClasses() {
      $("slide-canvas-layer")?.querySelectorAll(".slide-el").forEach((node) => {
        node.classList.toggle("is-selected", selectedIds.has(node.dataset.elementId));
      });
    }

    function selectElement(id, options = {}) {
      const els = ensureElements();
      const exists = Boolean(id && els.some((e) => e.id === id));
      if (options.additive && exists) {
        if (selectedIds.has(id)) selectedIds.delete(id);
        else selectedIds.add(id);
        selectedId = selectedIds.has(id) ? id : (Array.from(selectedIds).at(-1) || null);
      } else {
        selectedId = exists ? id : null;
        selectedIds = selectedId ? new Set(groups.expand(currentSlide(), selectedId)) : new Set();
      }
      syncSelectedClasses();
      return selectedId;
    }
    const setSelectedIds = (ids) => {
      const valid = new Set(ensureElements().map((e) => e.id));
      const kept = (Array.isArray(ids) ? ids : []).filter((id) => valid.has(id));
      selectedIds = new Set(kept);
      selectedId = kept.at(-1) || null;
      syncSelectedClasses();
      return kept;
    };
    const getSelectedIds = () => ensureElements().filter((e) => selectedIds.has(e.id)).map((e) => e.id);
    const clearSelection = () => selectElement(null);
    const getSelectedElement = () => (selectedId ? ensureElements().find((e) => e.id === selectedId) || null : null);

    function startPointerDrag(mode, dir, ev, el, card) {
      const stageBox = $("slide-stage-box");
      if (!stageBox) return;
      const rect = host.__EASYOFFICE_ZOOM__?.screenRect(stageBox) ?? stageBox.getBoundingClientRect(), stage = stageSizeOf(currentAspect(), currentOrientation());
      const preSnap = captureWorkspaceSnapshot(false);
      preSnap.slides = structuredClone(deck);
      const layer = $("slide-canvas-layer");
      // The rest of the selection (the other members of a group) travels with a moved element.
      const others = mode !== "move" ? [] : ensureElements().filter((e) => e.id !== el.id && selectedIds.has(e.id)).map((e) => ({
        el: e, x: e.x, y: e.y, card: layer?.querySelector(groups.cardSelector(e.id)),
      }));
      activeDrag = {
        mode, dir, el, card, stage, others,
        scaleX: stage.w / Math.max(1, rect.width || 640),
        scaleY: stage.h / Math.max(1, rect.height || 360),
        startClientX: ev.clientX || 0, startClientY: ev.clientY || 0,
        orig: { x: el.x, y: el.y, w: el.w, h: el.h },
        siblings: ensureElements().filter((item) => item.id !== el.id && !others.some((o) => o.el === item)),
        preSnap, moved: false,
      };
    }

    // Turns the selection about its center while the pointer circles it; the start state is kept so each
    // move is computed from it. Shift snaps to 15 degrees.
    function startRotate(ev, el, card) {
      const members = ensureElements().filter((e) => selectedIds.has(e.id));
      if (members.length === 0) return;
      const gesture = beginGesture();
      let moved = false;
      const snaps = groups.snapshot(members), center = groups.centerOf(members);
      const stageBox = $("slide-stage-box"), stageRect = host.__EASYOFFICE_ZOOM__?.screenRect(stageBox) ?? stageBox.getBoundingClientRect(), stage = stageSizeOf(currentAspect(), currentOrientation());
      const origin = { x: stageRect.left + (center.x / stage.w) * stageRect.width, y: stageRect.top + (center.y / stage.h) * stageRect.height };
      const angleAt = (e) => (Math.atan2((e.clientY || 0) - origin.y, (e.clientX || 0) - origin.x) * 180) / Math.PI;
      const start = angleAt(ev);
      const onMove = (e) => {
        let delta = angleAt(e) - start;
        if (e.shiftKey) delta = Math.round(delta / 15) * 15;
        moved = moved || delta !== 0;
        groups.transformAbout(snaps, center, { angle: delta });
        members.forEach((m) => {
          const c = $("slide-canvas-layer")?.querySelector(groups.cardSelector(m.id));
          if (c) { positionElementDom(c, m, stage); c.style.transform = m.rot ? `rotate(${m.rot}deg)` : ""; }
        });
      };
      const onUp = () => {
        document.removeEventListener("mousemove", onMove);
        document.removeEventListener("mouseup", onUp);
        if (moved) gesture.commit();
        render();
      };
      document.addEventListener("mousemove", onMove);
      document.addEventListener("mouseup", onUp);
    }

    function beginGesture() {
      const pre = captureWorkspaceSnapshot(false);
      pre.slides = structuredClone(deck);
      return { commit: () => { pushRawUndoSnapshot(pre); noteActivity?.(); } };
    }

    function onDocMouseMove(ev) {
      if (!activeDrag) return;
      const d = activeDrag;
      const dxPt = ((ev.clientX || 0) - d.startClientX) * d.scaleX;
      const dyPt = ((ev.clientY || 0) - d.startClientY) * d.scaleY;
      const next = { ...d.orig };
      if (d.mode === "move") {
        next.x = clamp(d.orig.x + dxPt, 0, Math.max(0, d.stage.w - d.orig.w));
        next.y = clamp(d.orig.y + dyPt, 0, Math.max(0, d.stage.h - d.orig.h));
      } else {
        if (d.dir.includes("e")) next.w = clamp(d.orig.w + dxPt, MIN_EL_W, d.stage.w - d.orig.x);
        if (d.dir.includes("s")) next.h = clamp(d.orig.h + dyPt, MIN_EL_H, d.stage.h - d.orig.y);
        if (d.dir.includes("w")) { const r = d.orig.x + d.orig.w; next.x = clamp(d.orig.x + dxPt, 0, r - MIN_EL_W); next.w = r - next.x; }
        if (d.dir.includes("n")) { const b = d.orig.y + d.orig.h; next.y = clamp(d.orig.y + dyPt, 0, b - MIN_EL_H); next.h = b - next.y; }
      }
      const snapped = computeSmartSnap(next, d.siblings, d.stage, snapEnabled, d.mode, d.dir, host.__EASYOFFICE_SLIDE_GUIDES__?.targets());
      d.el.x = snapped.x; d.el.y = snapped.y; d.el.w = snapped.w; d.el.h = snapped.h;
      d.moved = d.moved || snapped.x !== d.orig.x || snapped.y !== d.orig.y || snapped.w !== d.orig.w || snapped.h !== d.orig.h;
      positionElementDom(d.card, d.el, d.stage);
      for (const o of d.others) {
        o.el.x = round2(o.x + snapped.x - d.orig.x);
        o.el.y = round2(o.y + snapped.y - d.orig.y);
        if (o.card) positionElementDom(o.card, o.el, d.stage);
      }
      renderSnapGuides(snapped.vLine, snapped.hLine, d.stage);
    }

    function onDocMouseUp() {
      if (!activeDrag) return;
      const d = activeDrag;
      activeDrag = null;
      hideSnapGuides();
      if (d.moved) {
        pushRawUndoSnapshot(d.preSnap);
        if (d.el.kind === "shape" || d.el.kind === "chart") render();
        noteActivity?.();
      }
    }

    function addElement(spec, options = {}) {
      const slide = currentSlide();
      if (!slide) return null;
      const els = ensureElements(slide);
      if (els.length >= MAX_ELEMENTS_PER_SLIDE) { say("슬라이드당 개체 수 한도(256개)를 초과했습니다."); return null; }
      const norm = normalizeSlideElement(spec, currentAspect(), nextElementId(els), currentOrientation());
      if (!norm) return null;
      if (options.recordUndo !== false) pushUndoSnapshot(false);
      if (options.clearStubKind) {
        const stub = $("slide-lower-zone")?.querySelector?.(`[data-slide-object="${options.clearStubKind}"]`);
        if (stub) { stub.remove(); getPanels()?.syncActiveSlideDomStylesToDeck?.(); }
      }
      els.push(norm);
      selectedId = norm.id;
      selectedIds = new Set([norm.id]);
      render();
      noteActivity?.();
      return norm;
    }

    function updateElement(id, patch, options = {}) {
      const els = ensureElements();
      const idx = els.findIndex((e) => e.id === id);
      if (idx < 0) return null;
      const merged = normalizeSlideElement({ ...els[idx], ...patch, id: els[idx].id, kind: els[idx].kind }, currentAspect(), els[idx].id, currentOrientation());
      if (!merged) return null;
      if (options.recordUndo !== false) pushUndoSnapshot(false);
      fx.clear(els[idx]);
      Object.assign(els[idx], merged);
      selectedId = merged.id;
      render();
      noteActivity?.();
      return els[idx];
    }

    function deleteElement(id, options = {}) {
      const result = removeElements(id, options);
      if (result) slideExt.prune(currentSlide());
      return result;
    }

    function removeElements(id, options) {
      const els = ensureElements(), targets = id != null ? new Set([id]) : (selectedIds.size > 0 ? new Set(selectedIds) : (selectedId ? new Set([selectedId]) : new Set()));
      if (targets.size === 0 || !els.some((e) => targets.has(e.id))) return false;
      if (options.recordUndo !== false) pushUndoSnapshot(false);
      let removed = 0;
      for (let i = els.length - 1; i >= 0; i -= 1) if (targets.has(els[i].id)) { els.splice(i, 1); removed += 1; }
      targets.forEach((t) => selectedIds.delete(t));
      if (selectedId && targets.has(selectedId)) selectedId = Array.from(selectedIds).at(-1) || null;
      render();
      if (!selectedId) $("slide-stage-box")?.focus?.();
      noteActivity?.();
      say(removed > 1 ? `개체 ${removed}개 지우기 완료` : "개체 지우기 완료");
      return true;
    }

    function moveOrder(id, targetFn, label) {
      const els = ensureElements(), idx = els.findIndex((e) => e.id === id);
      const target = idx >= 0 ? targetFn(idx, els.length) : -1;
      if (idx < 0 || target < 0 || target >= els.length || target === idx) return false;
      pushUndoSnapshot(false);
      const [picked] = els.splice(idx, 1);
      els.splice(target, 0, picked);
      selectedId = picked.id;
      selectedIds = new Set([picked.id]);
      render();
      noteActivity?.();
      say(label);
      return true;
    }

    function mutateWithUndo(fn) {
      const els = ensureElements();
      const preSnap = captureWorkspaceSnapshot(false);
      preSnap.slides = structuredClone(deck);
      if (fn(els) === false) return false;
      pushRawUndoSnapshot(preSnap);
      render();
      noteActivity?.();
      return true;
    }

    function totalDeckImageBytes() {
      let bytes = 0;
      for (const s of deck) {
        for (const el of s.elements || []) {
          if (el.kind === "image" && el.imageId) bytes += utils?.getDocImage?.(el.imageId)?.bytesLen || 0;
        }
      }
      return bytes;
    }

    async function insertPictureFromBytes(bytes, nameOrMime = "", options = {}) {
      const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes || []);
      const fail = (error) => { say(error); return { ok: false, error }; };
      if (u8.length === 0) return fail("그림을 넣지 못했습니다: 빈 파일입니다.");
      if (u8.length > MAX_SINGLE_IMAGE_BYTES) return fail("그림을 넣지 못했습니다: 최대 32 MiB까지 넣을 수 있습니다.");
      const header = parseImageHeaderFallback(u8);
      if (!header) return fail("그림을 넣지 못했습니다: 지원하지 않거나 손상된 그림 파일입니다.");
      if (utils?.imageAreaProblem(header)) return fail("그림을 넣지 못했습니다: " + utils.imageAreaProblem(header) + ".");
      if (totalDeckImageBytes() + u8.length > MAX_TOTAL_IMAGE_BYTES) return fail("전체 그림 용량 한도(128 MiB)를 초과했습니다.");
      if (ensureElements().length >= MAX_ELEMENTS_PER_SLIDE) return fail("슬라이드당 개체 수 한도(256개)를 초과했습니다.");

      const stage = stageSizeOf(currentAspect(), currentOrientation());
      let w = Math.max(MIN_EL_W, header.widthPx), h = Math.max(MIN_EL_H, header.heightPx);
      if (header.widthPx < MIN_EL_W || header.heightPx < MIN_EL_H) {
        const up = Math.max(120 / header.widthPx, 90 / header.heightPx);
        w = round2(header.widthPx * up); h = round2(header.heightPx * up);
      }
      const maxW = stage.w * 0.45, maxH = stage.h * 0.5;
      if (w > maxW || h > maxH) {
        const scale = Math.min(maxW / w, maxH / h);
        w = round2(Math.max(MIN_EL_W, w * scale)); h = round2(Math.max(MIN_EL_H, h * scale));
      }
      const imageId = utils.registerDocImage(utils.bytesToBase64(u8), header.format);
      const element = addElement({
        kind: "image", x: round2((stage.w - w) / 2), y: round2((stage.h - h) / 2), w, h,
        mime: header.format === "jpg" ? "image/jpeg" : "image/png", imageId,
        alt: altFromHint(nameOrMime), naturalWidthPx: header.widthPx, naturalHeightPx: header.heightPx,
      }, options);
      say("그림 삽입");
      return { ok: true, element };
    }

    function applyFormatting(cmdId) {
      const el = getSelectedElement();
      if (!el || (el.kind !== "textbox" && el.kind !== "shape")) return false;
      if (cmdId === "slide-home-bold") el.bold = !el.bold;
      else if (cmdId === "slide-home-italic") el.italic = !el.italic;
      else if (cmdId === "slide-home-underline") el.underline = !el.underline;
      else if (cmdId === "slide-home-style") {
        const sizes = [16, 20, 24, 14];
        el.fontSizePt = sizes[(sizes.indexOf(el.fontSizePt) + 1) % sizes.length];
      } else return false;
      render();
      noteActivity?.();
      return true;
    }

    function toggleSnap() {
      snapEnabled = !snapEnabled;
      hideSnapGuides();
      say(snapEnabled ? "스마트 가이드: 켬" : "스마트 가이드: 끔");
      return snapEnabled;
    }

    function setSlideLayout(layoutKey, options = {}) {
      const slide = currentSlide(), next = normalizeLayout(layoutKey);
      if (!slide || (slide.layout === next && $("slide-stage-box")?.dataset.layout === next)) return false;
      if (options.recordUndo !== false) pushUndoSnapshot(false);
      slide.layout = next;
      const stageBox = $("slide-stage-box");
      if (stageBox) stageBox.dataset.layout = next;
      const sel = $("slide-layout-select");
      if (sel && sel.value !== next) sel.value = next;
      noteActivity?.();
      say("레이아웃: " + LAYOUT_LABELS[next]);
      return true;
    }

    function isEditableTarget(target) {
      if (!target || target.nodeType !== 1) return false;
      const tag = String(target.tagName || "").toUpperCase();
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable) return true;
      const ce = target.getAttribute?.("contenteditable");
      if (ce === "true" || ce === "plaintext-only") return true;
      return Boolean(target.closest?.('#slide-title-zone, #slide-lower-zone, [contenteditable="plaintext-only"]'));
    }

    function handleKeydown(e) {
      if (getActiveModule() !== "SLIDE" || !selectedId || document.querySelector("dialog[open]")) return false;
      const target = e.target || document.activeElement;
      if (isEditableTarget(target) || $("slide-thumb-list")?.contains?.(target) || e.ctrlKey || e.metaKey || e.altKey) return false;
      if (e.key === "Escape") { e.preventDefault(); clearSelection(); return true; }
      if (e.key === "Delete" || e.key === "Backspace") { e.preventDefault(); return deleteElement(); }
      const step = e.shiftKey ? 10 : 2;
      let dx = 0, dy = 0;
      if (e.key === "ArrowLeft") dx = -step;
      else if (e.key === "ArrowRight") dx = step;
      else if (e.key === "ArrowUp") dy = -step;
      else if (e.key === "ArrowDown") dy = step;
      else return false;
      const el = getSelectedElement();
      if (!el) return false;
      e.preventDefault();
      const stage = stageSizeOf(currentAspect(), currentOrientation());
      updateElement(el.id, { x: clamp(el.x + dx, 0, Math.max(0, stage.w - el.w)), y: clamp(el.y + dy, 0, Math.max(0, stage.h - el.h)) });
      $("slide-canvas-layer")?.querySelector?.(`.slide-el${groups.cardSelector(el.id)}`)?.focus?.();
      return true;
    }

    function bind() {
      const sb = $("slide-stage-box");
      if (sb) { sb.tabIndex = -1; sb.addEventListener("mousedown", (ev) => { if (ev.button === 0 && !ev.target?.closest?.(".slide-el")) { clearSelection(); if (!ev.target?.closest?.("#slide-title-zone, #slide-lower-zone")) sb.focus?.(); } }); }
      document.addEventListener("mousemove", onDocMouseMove);
      document.addEventListener("mouseup", onDocMouseUp);
      const layoutSel = $("slide-layout-select");
      layoutSel?.addEventListener("change", () => setSlideLayout(layoutSel.value));
      const transSel = $("slide-transition-select");
      transSel?.addEventListener("change", () => {
        const slide = currentSlide(), next = normalizeTransition(transSel.value);
        if (!slide || slide.transition === next) return;
        pushUndoSnapshot(false);
        slide.transition = next;
        getPanels()?.renderSlideDeck?.(getActiveSlideIndex());
        noteActivity?.();
      });
    }

    return {
      bind, render, getElements: () => ensureElements(), getSelectedElement, getSelectedIds, setSelectedIds, selectElement, clearSelection,
      addElement, updateElement, deleteElement, mutateWithUndo, currentSlide, beginGesture,
      bringToFront: (id = selectedId) => moveOrder(id, (_i, len) => len - 1, "맨 앞으로 가져오기"),
      sendToBack: (id = selectedId) => moveOrder(id, () => 0, "맨 뒤로 보내기"),
      bringForward: (id = selectedId) => moveOrder(id, (i) => i + 1, "앞으로 가져오기"),
      sendBackward: (id = selectedId) => moveOrder(id, (i) => i - 1, "뒤로 보내기"),
      insertPictureFromBytes, applyFormatting, toggleSnap, isSnapEnabled: () => snapEnabled,
      setSlideLayout, currentAspect, currentOrientation, stageSize: () => stageSizeOf(currentAspect(), currentOrientation()), handleKeydown,
      setDoubleClickHandler: (fn) => { onElementDblClick = fn; },
      startPresenterShow: () => hooks.startShow?.(true, { presenter: true }),
      onLeaveModule: () => { activeDrag = null; hideSnapGuides(); clearSelection(); const m = $("slide-context-menu"); if (m) { m.hidden = true; delete m.dataset.mode; } hooks.onLeave?.(); },
    };
  }

  host.__EASYOFFICE_CREATE_SLIDE_CANVAS__ = createSlideCanvas;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
