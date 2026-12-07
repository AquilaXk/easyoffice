(function (host) {
  "use strict";

  // Worksheet floating vector shapes and text boxes (ECMA-376 §20.5.2.29 <xdr:sp>, PD-425).
  // Mirrors `sheet-media-ui.js` anchoring, drag/resize, protection guard, and 1-step sheetHistory undo/redo.
  const SVG_NS = "http://www.w3.org/2000/svg";
  // A distance the pointer moved on the screen, in the px of the zoomed sheet (PD-456).
  const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;
  const MIN_DRAG_PX = 24;
  const MAX_SIZE_PX = 4096;
  const MAX_POS_PX = 50000000;
  const DEFAULT_W_PX = 180;
  const DEFAULT_H_PX = 96;

  const SHAPE_LABELS = Object.freeze({
    rect: "직사각형",
    roundRect: "둥근 직사각형",
    ellipse: "타원",
    triangle: "삼각형",
    diamond: "마름모",
    rightArrow: "오른쪽 화살표",
    callout: "말풍선",
    textBox: "텍스트 상자",
  });

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const svgEl = (doc, tag) => doc.createElementNS(SVG_NS, tag);

  function buildShapeGeometry(doc, kind, w, h) {
    const pad = 2;
    const iw = Math.max(4, w - pad * 2);
    const ih = Math.max(4, h - pad * 2);
    if (kind === "ellipse") {
      const el = svgEl(doc, "ellipse");
      el.setAttribute("cx", String(w / 2));
      el.setAttribute("cy", String(h / 2));
      el.setAttribute("rx", String(iw / 2));
      el.setAttribute("ry", String(ih / 2));
      return el;
    }
    if (kind === "triangle") {
      const el = svgEl(doc, "polygon");
      el.setAttribute("points", `${w / 2},${pad} ${w - pad},${h - pad} ${pad},${h - pad}`);
      return el;
    }
    if (kind === "diamond") {
      const el = svgEl(doc, "polygon");
      el.setAttribute("points", `${w / 2},${pad} ${w - pad},${h / 2} ${w / 2},${h - pad} ${pad},${h / 2}`);
      return el;
    }
    if (kind === "rightArrow") {
      const el = svgEl(doc, "polygon");
      const sx = pad + iw * 0.62;
      const y1 = pad + ih * 0.25;
      const y2 = pad + ih * 0.75;
      el.setAttribute("points", `${pad},${y1} ${sx},${y1} ${sx},${pad} ${w - pad},${h / 2} ${sx},${h - pad} ${sx},${y2} ${pad},${y2}`);
      return el;
    }
    if (kind === "callout") {
      const el = svgEl(doc, "polygon");
      const by = pad + ih * 0.78;
      el.setAttribute(
        "points",
        `${pad},${pad} ${w - pad},${pad} ${w - pad},${by} ${pad + iw * 0.36},${by} ${pad + iw * 0.18},${h - pad} ${pad + iw * 0.22},${by} ${pad},${by}`
      );
      return el;
    }
    const el = svgEl(doc, "rect");
    el.setAttribute("x", String(pad));
    el.setAttribute("y", String(pad));
    el.setAttribute("width", String(iw));
    el.setAttribute("height", String(ih));
    if (kind === "roundRect") {
      const r = String(Math.min(14, Math.floor(Math.min(iw, ih) * 0.22)));
      el.setAttribute("rx", r);
      el.setAttribute("ry", r);
    }
    return el;
  }

  function createSheetShapeUi(deps) {
    const {
      document,
      grid,
      getActiveSheetName,
      getActiveModule,
      getSelection,
      getRange,
      commitIfEditing,
      focusAnchor,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
    } = deps;

    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const arrangeApi = () => host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let selectedShapeId = null;
    let editingShapeId = null;
    let activeDrag = null;

    function say(text) {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = text;
    }

    function setDialogStatus(msg) {
      const el = $("sheet-shape-status");
      if (el) el.textContent = msg || "";
    }

    function isProtected(sheet, notifyUser) {
      const protectApi = host.__EASYOFFICE_SHEET_PROTECT__;
      if (!protectApi?.isOn(sheet)) return false;
      const p = layoutApi.protectOf(sheet);
      if (Array.isArray(p?.deny) && !p.deny.includes("objects")) return false;
      if (notifyUser) {
        protectApi.alertBlocked?.();
        say("보호된 시트에서는 개체를 편집할 수 없습니다.");
      }
      return true;
    }

    function contentRectOf(anchor) {
      return grid.contentRectOf(anchor, {
        left: anchor.leftPx,
        top: anchor.topPx,
        width: anchor.widthPx,
        height: anchor.heightPx,
      });
    }

    function screenPosOf(gx, gy) {
      const vp = $("sheet-viewport");
      return {
        left: grid.ROW_HEAD_W + gx - (vp?.scrollLeft || 0),
        top: grid.HEAD_H + gy - (vp?.scrollTop || 0),
      };
    }

    function anchorFromContentRect(gxRaw, gyRaw, wRaw, hRaw, editAs = "twoCell") {
      const gx = clamp(Math.round(Number(gxRaw) || 0), 0, MAX_POS_PX);
      const gy = clamp(Math.round(Number(gyRaw) || 0), 0, MAX_POS_PX);
      const widthPx = clamp(Math.round(Number(wRaw) || DEFAULT_W_PX), MIN_DRAG_PX, MAX_SIZE_PX);
      const heightPx = clamp(Math.round(Number(hRaw) || DEFAULT_H_PX), MIN_DRAG_PX, MAX_SIZE_PX);
      return { ...grid.anchorAt(gx, gy, widthPx, heightPx), leftPx: gx, topPx: gy, widthPx, heightPx, editAs };
    }

    function workbookShapeTotal() {
      const all = layoutApi.getAll();
      let count = 0;
      for (const sh of Object.keys(all)) count += (all[sh]?.shapes || []).length;
      return count;
    }

    function nextShapeSeq(existing) {
      let n = existing.length + 1;
      const taken = new Set(existing.map((s) => s.id));
      while (taken.has("shape-" + n)) n += 1;
      return n;
    }

    function commitShapesMutation(sheet, nextShapes, nextArrange) {
      return enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        if (nextArrange !== undefined) {
          layoutApi.setFloatingObjects(sheet, { shapes: nextShapes, objectArrange: nextArrange });
        } else {
          layoutApi.setShapes(sheet, nextShapes);
        }
        sheetHistory.commit(step);
      });
    }

    async function insertShape(spec) {
      ensureBound();
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return { ok: false, error: "보호된 시트에서는 도형을 삽입할 수 없습니다." };
      const current = layoutApi.shapesOf(sheet);
      if (current.length >= layoutApi.MAX_SHAPES_PER_SHEET) {
        const error = "시트당 도형 수 한도(" + layoutApi.MAX_SHAPES_PER_SHEET + "개)를 초과했습니다.";
        say(error);
        return { ok: false, error };
      }
      if (workbookShapeTotal() >= layoutApi.MAX_SHAPES_WORKBOOK) {
        const error = "통합 문서 도형 수 한도(" + layoutApi.MAX_SHAPES_WORKBOOK + "개)를 초과했습니다.";
        say(error);
        return { ok: false, error };
      }
      const kind = SHAPE_LABELS[spec?.kind] ? spec.kind : "rect";
      const isTb = kind === "textBox";
      const sel = getSelection?.() || getRange?.() || { ar: 1, ac: 1, r1: 1, c1: 1 };
      const stagger = (current.length % 4) * 16;
      const gx = grid.colLeft(sel.ac || sel.c1 || 1) + stagger;
      const gy = grid.rowTop(sel.ar || sel.r1 || 1) + stagger;
      const w = clamp(Math.round(Number(spec?.widthPx) || (isTb ? 200 : DEFAULT_W_PX)), MIN_DRAG_PX, MAX_SIZE_PX);
      const h = clamp(Math.round(Number(spec?.heightPx) || (isTb ? 76 : DEFAULT_H_PX)), MIN_DRAG_PX, MAX_SIZE_PX);
      const seq = nextShapeSeq(current);
      const created = {
        id: "shape-" + seq,
        name: (isTb ? "텍스트 상자 " : "도형 ") + seq,
        kind,
        text: layoutApi.trimUtf8(spec?.text ?? (isTb ? "텍스트" : ""), layoutApi.MAX_SHAPE_TEXT_BYTES),
        fill: spec?.fill !== undefined ? spec.fill : isTb ? "#FFFFFF" : "#D9E1F2",
        stroke: spec?.stroke !== undefined ? spec.stroke : "#4472C4",
        strokeWidthPt: Number.isFinite(Number(spec?.strokeWidthPt))
          ? Number(spec.strokeWidthPt)
          : host.__EASYOFFICE_SHEET_THEME__?.getEffect?.()?.strokeWidthPt ?? 1.25,
        textColor: spec?.textColor || "#1F2937",
        fontSizePt: clamp(Math.round(Number(spec?.fontSizePt) || 11), 6, 144),
        bold: spec?.bold === true,
        italic: spec?.italic === true,
        anchor: anchorFromContentRect(gx, gy, w, h),
      };
      if (spec?.gradient) created.gradient = spec.gradient;
      if (typeof spec?.alt === "string" && spec.alt.trim()) {
        const clean = spec.alt.replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim();
        if (clean) created.alt = layoutApi.trimUtf8(clean, 1024);
      }
      if (spec?.rot) created.rot = ((Math.round(Number(spec.rot)) % 360) + 360) % 360;
      if (spec?.flipH === true) created.flipH = true;
      if (spec?.flipV === true) created.flipV = true;
      if (typeof spec?.mathOmml === "string" && spec.mathOmml.trim()) {
        created.mathOmml = spec.mathOmml.trim();
        if (spec?.name) created.name = layoutApi.trimUtf8(spec.name, 256);
      }
      selectedShapeId = created.id;
      await commitShapesMutation(sheet, [...current, created]);
      arrangeApi()?.setSelectedIds([created.id]);
      say(created.mathOmml ? "수식 삽입" : isTb ? "텍스트 상자 삽입" : "도형 삽입");
      return { ok: true, shape: created };
    }

    async function deleteShapeById(shapeId) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const current = layoutApi.shapesOf(sheet);
      const next = current.filter((s) => s.id !== shapeId);
      if (next.length === current.length) return false;
      if (selectedShapeId === shapeId) selectedShapeId = null;
      const arr = arrangeApi();
      const nextArrange = arr ? arr.pruneArrangeWithout(sheet, shapeId) : undefined;
      await commitShapesMutation(sheet, next, nextArrange);
      focusAnchor?.();
      say("도형 삭제");
      return true;
    }

    function openShapeDialog(shapeId, presetKind) {
      ensureBound();
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const existing = shapeId ? layoutApi.shapesOf(sheet).find((s) => s.id === shapeId) : null;
      editingShapeId = existing ? existing.id : null;
      if (existing) selectedShapeId = existing.id;
      const titleEl = $("sheet-shape-dialog-title");
      if (titleEl) titleEl.textContent = existing ? "도형 서식" : presetKind === "textBox" ? "텍스트 상자" : "도형 삽입";
      const kind = existing?.kind || (SHAPE_LABELS[presetKind] ? presetKind : "rect");
      const isTb = kind === "textBox";
      const rect = existing ? contentRectOf(existing.anchor) : { w: isTb ? 200 : DEFAULT_W_PX, h: isTb ? 76 : DEFAULT_H_PX };
      kit.setSelect("sheet-shape-kind", kind);
      kit.setVal("sheet-shape-text", existing ? existing.text : isTb ? "텍스트" : "");
      kit.setChecked("sheet-shape-fill-none", existing ? existing.fill === "none" : false);
      kit.setVal("sheet-shape-fill", existing && existing.fill !== "none" ? existing.fill : isTb ? "#ffffff" : "#d9e1f2");
      kit.setChecked("sheet-shape-grad-on", Boolean(existing?.gradient));
      kit.setVal("sheet-shape-grad-from", existing?.gradient?.from || "#4472c4");
      kit.setVal("sheet-shape-grad-to", existing?.gradient?.to || "#d9e1f2");
      kit.setVal("sheet-shape-grad-angle", String(existing?.gradient?.angleDeg ?? 90));
      kit.setChecked("sheet-shape-stroke-none", existing ? existing.stroke === "none" : false);
      kit.setVal("sheet-shape-stroke", existing && existing.stroke !== "none" ? existing.stroke : "#4472c4");
      kit.setVal("sheet-shape-stroke-width", String(existing ? existing.strokeWidthPt : 1.25));
      kit.setVal("sheet-shape-text-color", existing ? existing.textColor : "#1f2937");
      kit.setVal("sheet-shape-font-size", String(existing ? existing.fontSizePt : 11));
      kit.setChecked("sheet-shape-bold", existing?.bold === true);
      kit.setChecked("sheet-shape-italic", existing?.italic === true);
      kit.setVal("sheet-shape-width", String(Math.round(rect.w)));
      kit.setVal("sheet-shape-height", String(Math.round(rect.h)));
      const curTf = existing ? arrangeApi()?.transformOf(sheet, existing.id) : null;
      kit.setVal("sheet-shape-rot", String(existing?.rot ?? curTf?.rot ?? 0));
      kit.setChecked("sheet-shape-flip-h", existing?.flipH === true || curTf?.flipH === true);
      kit.setChecked("sheet-shape-flip-v", existing?.flipV === true || curTf?.flipV === true);
      kit.setVal("sheet-shape-alt", existing?.alt || "");
      const delBtn = $("btn-sheet-shape-delete");
      if (delBtn) delBtn.hidden = !existing;
      setDialogStatus("");
      if (!kit.openDialog("sheet-shape-dialog")) return false;
      $("sheet-shape-text")?.focus?.();
      return true;
    }

    async function applyShapeDialog() {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      const kind = SHAPE_LABELS[kit.val("sheet-shape-kind")] ? kit.val("sheet-shape-kind") : "rect";
      const text = kit.val("sheet-shape-text");
      const fill = kit.checked("sheet-shape-fill-none") ? "none" : (kit.val("sheet-shape-fill") || "#D9E1F2").toUpperCase();
      const gradOn = kit.checked("sheet-shape-grad-on") && fill !== "none";
      const gradAngleRaw = Number.parseFloat(kit.val("sheet-shape-grad-angle"));
      const gradAngle = Number.isFinite(gradAngleRaw) ? ((Math.round(gradAngleRaw) % 360) + 360) % 360 : 90;
      const gradient = gradOn
        ? {
            from: (kit.val("sheet-shape-grad-from") || "#4472C4").toUpperCase(),
            to: (kit.val("sheet-shape-grad-to") || "#D9E1F2").toUpperCase(),
            angleDeg: gradAngle,
          }
        : null;
      const rotRaw = Number.parseFloat(kit.val("sheet-shape-rot"));
      const rot = Number.isFinite(rotRaw) ? ((Math.round(rotRaw) % 360) + 360) % 360 : 0;
      const flipH = kit.checked("sheet-shape-flip-h");
      const flipV = kit.checked("sheet-shape-flip-v");
      const stroke = kit.checked("sheet-shape-stroke-none") ? "none" : (kit.val("sheet-shape-stroke") || "#4472C4").toUpperCase();
      const strokeWidthPt = clamp(Number.parseFloat(kit.val("sheet-shape-stroke-width")) || 0, 0, 100);
      const textColor = (kit.val("sheet-shape-text-color") || "#1F2937").toUpperCase();
      const fontSizePt = clamp(Math.round(Number.parseFloat(kit.val("sheet-shape-font-size")) || 11), 6, 144);
      const bold = kit.checked("sheet-shape-bold");
      const italic = kit.checked("sheet-shape-italic");
      const alt = layoutApi.trimUtf8(kit.val("sheet-shape-alt").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim(), 1024);
      const w = Math.round(Number(kit.val("sheet-shape-width")));
      const h = Math.round(Number(kit.val("sheet-shape-height")));
      if (!Number.isFinite(w) || w < MIN_DRAG_PX || w > MAX_SIZE_PX || !Number.isFinite(h) || h < MIN_DRAG_PX || h > MAX_SIZE_PX) {
        setDialogStatus("크기는 24~4096 px 사이로 입력하세요.");
        return;
      }
      if (!editingShapeId) {
        const res = await insertShape({ kind, text, alt, fill, gradient, stroke, strokeWidthPt, textColor, fontSizePt, bold, italic, rot, flipH, flipV, widthPx: w, heightPx: h });
        if (res.ok) kit.closeDialog("sheet-shape-dialog");
        else setDialogStatus(res.error || "");
        return;
      }
      const current = layoutApi.shapesOf(sheet);
      const idx = current.findIndex((s) => s.id === editingShapeId);
      if (idx < 0) {
        kit.closeDialog("sheet-shape-dialog");
        return;
      }
      const cur = current[idx];
      const rect = contentRectOf(cur.anchor);
      const next = current.slice();
      const updated = {
        ...cur,
        kind,
        text: layoutApi.trimUtf8(text, layoutApi.MAX_SHAPE_TEXT_BYTES),
        fill,
        stroke,
        strokeWidthPt,
        textColor,
        fontSizePt,
        bold,
        italic,
        anchor: anchorFromContentRect(rect.gx, rect.gy, w, h, cur.anchor.editAs),
      };
      if (alt) updated.alt = alt;
      else delete updated.alt;
      if (gradient) updated.gradient = gradient;
      else delete updated.gradient;
      if (rot !== 0) updated.rot = rot;
      else delete updated.rot;
      if (flipH) updated.flipH = true;
      else delete updated.flipH;
      if (flipV) updated.flipV = true;
      else delete updated.flipV;
      next[idx] = updated;
      const arr = arrangeApi();
      const nextArrange = arr
        ? arr.syncArrangeTransform(layoutApi.objectArrangeOf(sheet), updated.id, rot, flipH, flipV)
        : undefined;
      await commitShapesMutation(sheet, next, nextArrange);
      kit.closeDialog("sheet-shape-dialog");
      say("도형 서식 변경");
    }

    function beginDrag(mode, shape, card, ev) {
      if (ev.button !== undefined && ev.button !== 0) return;
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      ev.preventDefault();
      ev.stopPropagation();
      selectedShapeId = shape.id;
      const arr = arrangeApi();
      if (arr) {
        if (ev.shiftKey) arr.selectObject(shape.id, { additive: true });
        else if (!arr.isSelected(shape.id)) arr.selectObject(shape.id, { additive: false });
      } else {
        markSelectedCard(shape.id);
      }
      const rect = contentRectOf(shape.anchor);
      activeDrag = {
        mode,
        sheet,
        shapeId: shape.id,
        card,
        shiftKey: Boolean(ev.shiftKey),
        startX: Number(ev.clientX) || 0,
        startY: Number(ev.clientY) || 0,
        origGx: rect.gx,
        origGy: rect.gy,
        origW: rect.w,
        origH: rect.h,
        curGx: rect.gx,
        curGy: rect.gy,
        curW: rect.w,
        curH: rect.h,
        moved: false,
      };
    }

    function handlePointerMove(ev) {
      if (!activeDrag) return;
      const dx = layoutPx((Number(ev.clientX) || 0) - activeDrag.startX);
      const dy = layoutPx((Number(ev.clientY) || 0) - activeDrag.startY);
      if (dx !== 0 || dy !== 0) activeDrag.moved = true;
      if (activeDrag.mode === "move") {
        activeDrag.curGx = clamp(Math.round(activeDrag.origGx + dx), 0, MAX_POS_PX);
        activeDrag.curGy = clamp(Math.round(activeDrag.origGy + dy), 0, MAX_POS_PX);
      } else {
        activeDrag.curW = clamp(Math.round(activeDrag.origW + dx), MIN_DRAG_PX, MAX_SIZE_PX);
        activeDrag.curH = clamp(Math.round(activeDrag.origH + dy), MIN_DRAG_PX, MAX_SIZE_PX);
      }
      const pos = screenPosOf(activeDrag.curGx, activeDrag.curGy);
      activeDrag.card.style.left = pos.left + "px";
      activeDrag.card.style.top = pos.top + "px";
      activeDrag.card.style.width = activeDrag.curW + "px";
      activeDrag.card.style.height = activeDrag.curH + "px";
    }

    function handlePointerUp() {
      if (!activeDrag) return;
      const drag = activeDrag;
      activeDrag = null;
      const arr = arrangeApi();
      if (!drag.moved) {
        if (!drag.shiftKey && arr && arr.getSelectedIds().length > 1) {
          arr.selectObject(drag.shapeId, { additive: false });
        }
        return;
      }
      if (drag.mode === "move" && arr && arr.getSelectedIds().length > 1 && arr.isSelected(drag.shapeId)) {
        const dx = drag.curGx - drag.origGx;
        const dy = drag.curGy - drag.origGy;
        void arr.moveSelectedBy(drag.sheet, dx, dy);
        return;
      }
      const current = layoutApi.shapesOf(drag.sheet);
      const idx = current.findIndex((s) => s.id === drag.shapeId);
      if (idx < 0) return;
      const next = current.slice();
      next[idx] = {
        ...current[idx],
        anchor: anchorFromContentRect(drag.curGx, drag.curGy, drag.curW, drag.curH, current[idx].anchor.editAs),
      };
      void commitShapesMutation(drag.sheet, next);
      say(drag.mode === "move" ? "도형 이동" : "도형 크기 변경");
    }

    function markSelectedCard(shapeId) {
      const layer = $("sheet-shape-layer");
      if (!layer) return;
      for (const node of layer.querySelectorAll(".sheet-shape-card")) {
        node.classList.toggle("selected", Boolean(shapeId && node.dataset.shapeId === shapeId));
      }
    }

    function buildShapeCard(sheet, shape, shapeIdx) {
      const rect = contentRectOf(shape.anchor);
      const pos = screenPosOf(rect.gx, rect.gy);
      const arr = arrangeApi();
      const isSel = arr ? arr.isSelected(shape.id) : selectedShapeId === shape.id;
      const card = document.createElement("div");
      card.className = "sheet-shape-card" + (isSel ? " selected" : "");
      card.dataset.shapeId = shape.id;
      card.dataset.shapeKind = shape.kind;
      card.setAttribute("role", "region");
      card.setAttribute("aria-label", shape.name || SHAPE_LABELS[shape.kind] || "도형");
      card.tabIndex = 0;
      card.style.left = pos.left + "px";
      card.style.top = pos.top + "px";
      card.style.width = rect.w + "px";
      card.style.height = rect.h + "px";
      card.style.zIndex = String(arr ? arr.zIndexOf(sheet, shape.id) : 10);
      const tfCss = arr ? arr.cssTransformOf(arr.transformOf(sheet, shape.id)) : "";
      if (tfCss) card.style.transform = tfCss;

      const svg = svgEl(document, "svg");
      svg.setAttribute("class", "sheet-shape-svg");
      svg.setAttribute("viewBox", `0 0 ${rect.w} ${rect.h}`);
      svg.setAttribute("preserveAspectRatio", "none");
      const geom = buildShapeGeometry(document, shape.kind, rect.w, rect.h);
      if (shape.gradient && shape.fill !== "none") {
        const gradId = "eo-sg-" + shapeIdx + "-" + String(shape.id).replace(/[^a-zA-Z0-9_-]/g, "_");
        const defs = svgEl(document, "defs");
        const lg = svgEl(document, "linearGradient");
        lg.setAttribute("id", gradId);
        const rad = ((Number(shape.gradient.angleDeg) || 0) * Math.PI) / 180;
        const x2 = 50 + Math.cos(rad) * 50;
        const y2 = 50 + Math.sin(rad) * 50;
        lg.setAttribute("x1", String(Math.round(100 - x2)) + "%");
        lg.setAttribute("y1", String(Math.round(100 - y2)) + "%");
        lg.setAttribute("x2", String(Math.round(x2)) + "%");
        lg.setAttribute("y2", String(Math.round(y2)) + "%");
        const s0 = svgEl(document, "stop");
        s0.setAttribute("offset", "0%");
        s0.setAttribute("stop-color", shape.gradient.from);
        const s1 = svgEl(document, "stop");
        s1.setAttribute("offset", "100%");
        s1.setAttribute("stop-color", shape.gradient.to);
        lg.appendChild(s0);
        lg.appendChild(s1);
        defs.appendChild(lg);
        svg.appendChild(defs);
        geom.setAttribute("fill", `url(#${gradId})`);
      } else {
        geom.setAttribute("fill", shape.fill === "none" ? "none" : shape.fill);
      }
      geom.setAttribute("stroke", shape.stroke === "none" ? "none" : shape.stroke);
      geom.setAttribute("stroke-width", String(shape.stroke === "none" ? 0 : shape.strokeWidthPt));
      svg.appendChild(geom);
      card.appendChild(svg);

      const label = document.createElement("div");
      label.className = "sheet-shape-label";
      if (shape.mathOmml) {
        card.dataset.shapeMath = "1";
        label.classList.add("sheet-shape-math");
        const mathNode = host.__EASYOFFICE_DOC_WORD_MATH__?.toMathML?.(document, shape.mathOmml);
        if (mathNode) label.replaceChildren(mathNode);
        else label.textContent = shape.text || "";
      } else {
        label.textContent = shape.text || "";
      }
      label.style.color = shape.textColor || "#1F2937";
      label.style.fontSize = (shape.fontSizePt || 11) + "pt";
      label.style.fontWeight = shape.bold ? "700" : "400";
      label.style.fontStyle = shape.italic ? "italic" : "normal";
      card.appendChild(label);

      const openEditor = () => {
        if (shape.mathOmml && host.__EASYOFFICE_SHEET_EQUATION__?.editShape) {
          host.__EASYOFFICE_SHEET_EQUATION__.editShape(shape.id);
        } else {
          openShapeDialog(shape.id);
        }
      };

      const actions = document.createElement("div");
      actions.className = "sheet-shape-actions";
      const editBtn = document.createElement("button");
      editBtn.type = "button";
      editBtn.className = "sheet-image-btn";
      editBtn.dataset.shapeAct = "edit";
      editBtn.textContent = shape.mathOmml ? "편집" : "서식";
      editBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        openEditor();
      });
      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "sheet-image-btn";
      delBtn.dataset.shapeAct = "delete";
      delBtn.textContent = "삭제";
      delBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        void deleteShapeById(shape.id);
      });
      actions.appendChild(editBtn);
      actions.appendChild(delBtn);
      card.appendChild(actions);

      const handle = document.createElement("div");
      handle.className = "sheet-image-resize-handle";
      handle.dataset.shapeResize = "se";
      handle.addEventListener("mousedown", (ev) => beginDrag("resize", shape, card, ev));
      card.appendChild(handle);

      card.addEventListener("mousedown", (ev) => {
        if (ev.target?.closest?.(".sheet-shape-actions, .sheet-image-resize-handle")) return;
        beginDrag("move", shape, card, ev);
      });
      card.addEventListener("dblclick", (ev) => {
        if (ev.target?.closest?.(".sheet-shape-actions, .sheet-image-resize-handle")) return;
        ev.stopPropagation();
        openEditor();
      });
      card.addEventListener("keydown", (ev) => {
        if (ev.key === "Delete" || ev.key === "Backspace") {
          ev.preventDefault();
          void deleteShapeById(shape.id);
        } else if (ev.key === "Enter") {
          ev.preventDefault();
          openEditor();
        }
      });
      return card;
    }

    function syncPositions() {
      const layer = $("sheet-shape-layer");
      if (!layer || layer.hidden) return;
      const byId = new Map(layoutApi.shapesOf(getActiveSheetName()).map((s) => [s.id, s]));
      for (const card of layer.querySelectorAll(".sheet-shape-card")) {
        const sh = byId.get(card.dataset.shapeId);
        if (!sh) continue;
        const rect = contentRectOf(sh.anchor);
        const pos = screenPosOf(rect.gx, rect.gy);
        card.style.left = pos.left + "px";
        card.style.top = pos.top + "px";
        card.style.width = rect.w + "px";
        card.style.height = rect.h + "px";
      }
    }

    function syncLayer() {
      ensureBound();
      const layer = $("sheet-shape-layer");
      if (!layer) return;
      if (getActiveModule() !== "SHEET") {
        layer.hidden = true;
        return;
      }
      const sheet = getActiveSheetName();
      const arr = arrangeApi();
      const shapes = layoutApi.shapesOf(sheet).filter((s) => !(arr ? arr.isHidden(sheet, s.id) : s.hidden));
      layer.textContent = "";
      if (shapes.length === 0) {
        selectedShapeId = null;
        layer.hidden = true;
        return;
      }
      if (selectedShapeId && !shapes.some((s) => s.id === selectedShapeId)) selectedShapeId = null;
      layer.hidden = false;
      shapes.forEach((sh, i) => layer.appendChild(buildShapeCard(sheet, sh, i)));
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      document.addEventListener("mousemove", handlePointerMove);
      document.addEventListener("mouseup", handlePointerUp);
      $("sheet-viewport")?.addEventListener("scroll", syncPositions);
      document.addEventListener("mousedown", (ev) => {
        if (ev.target?.closest?.("#sheet-shape-layer .sheet-shape-card, #sheet-image-layer .sheet-image-card, #sheet-chart-layer .sheet-chart-card, #sheet-shape-dialog, #sheet-image-dialog, #sheet-chart-dialog, #sheet-select-dialog, .studio-menubar, .menu-dropdown")) return;
        if (selectedShapeId) {
          selectedShapeId = null;
          markSelectedCard(null);
        }
        arrangeApi()?.setSelectedIds([]);
      });
      $("btn-sheet-shape-apply")?.addEventListener("click", () => void applyShapeDialog());
      $("btn-sheet-shape-delete")?.addEventListener("click", () => {
        const target = editingShapeId;
        kit.closeDialog("sheet-shape-dialog");
        if (target) void deleteShapeById(target);
      });
      $("sheet-shape-dialog")?.querySelectorAll("[data-dialog-close]")?.forEach((btn) =>
        btn.addEventListener("click", () => kit.closeDialog("sheet-shape-dialog"))
      );
      layoutApi.onChange(syncLayer);
    }

    const actions = {
      "insert-shape": () => openShapeDialog(null, "rect"),
      "insert-textbox": () => openShapeDialog(null, "textBox"),
    };

    const api = {
      bind: ensureBound,
      actions,
      insertShape,
      deleteShapeById,
      openShapeDialog,
      syncLayer,
      syncPositions,
      getSelectedShapeId: () => selectedShapeId,
    };
    host.__EASYOFFICE_SHEET_SHAPES__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_SHAPE_UI__ = createSheetShapeUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
