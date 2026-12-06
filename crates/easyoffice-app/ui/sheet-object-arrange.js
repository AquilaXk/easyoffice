// 참조 구현 (reference implementation): EasyOffice `slide-select-pane.js` (PD-445),
// `slide-select-objects.js` (PD-465), `slide-group.js` (PD-394), and `slide-context-menu.js`
// (same-repo permissive modules) adapted for worksheet floating objects (charts, pictures, shapes; PD-468).

(function (host) {
  "use strict";

  const DIALOG = "sheet-select-dialog";
  const MODE = "objects";
  const MIME = "text/plain";
  const MAX_POS_PX = 50000000;
  const MAX_NAME_LEN = 128;
  const Z_BASE = 10;

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const screenRect = (el) => host.__EASYOFFICE_ZOOM__?.screenRect(el) ?? el.getBoundingClientRect();
  const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;

  function cssTransformOf(tf) {
    if (!tf) return "";
    const parts = [];
    const rot = Number(tf.rot) || 0;
    if (rot % 360 !== 0) parts.push(`rotate(${rot}deg)`);
    if (tf.flipH) parts.push("scaleX(-1)");
    if (tf.flipV) parts.push("scaleY(-1)");
    return parts.join(" ");
  }

  function cleanName(raw) {
    return String(raw ?? "").replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, MAX_NAME_LEN);
  }

  function createSheetObjectArrange(deps) {
    const {
      document,
      grid,
      getActiveSheetName,
      getActiveModule,
      commitIfEditing,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
    } = deps;

    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const grpApi = host.__EASYOFFICE_SLIDE_GROUP__;
    const paneRules = host.__EASYOFFICE_SLIDE_SELECT_PANE_RULES__;
    const selectRules = host.__EASYOFFICE_SLIDE_SELECT_OBJECTS_RULES__;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const icons = host.__EASYOFFICE_ICONS__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let selectedIds = [];
    let activeSheet = null;
    let dragId = null;
    let editing = false;
    let band = null;
    const lastDissolved = new Map();

    function say(msg) {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
    }

    function paneNote(msg) {
      kit.note("sheet-select-status", msg);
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

    function contentRectFor(kind, anchor) {
      if (kind === "chart") {
        const r = grid.contentRectOf(anchor, anchor);
        return { x: r.gx, y: r.gy, w: r.w, h: r.h };
      }
      const r = grid.contentRectOf(anchor, {
        left: anchor.leftPx,
        top: anchor.topPx,
        width: anchor.widthPx,
        height: anchor.heightPx,
      });
      return { x: r.gx, y: r.gy, w: r.w, h: r.h };
    }

    function anchorFor(kind, xRaw, yRaw, wRaw, hRaw, editAs) {
      const x = clamp(Math.round(Number(xRaw) || 0), 0, MAX_POS_PX);
      const y = clamp(Math.round(Number(yRaw) || 0), 0, MAX_POS_PX);
      const w = Math.max(1, Math.round(Number(wRaw) || 120));
      const h = Math.max(1, Math.round(Number(hRaw) || 80));
      const base = grid.anchorAt(x, y, w, h);
      if (kind === "chart") return { ...base, left: x, top: y, width: w, height: h, editAs: editAs || "twoCell" };
      return { ...base, leftPx: x, topPx: y, widthPx: w, heightPx: h, editAs: editAs || "twoCell" };
    }

    function buildSnapshot(sheet) {
      const charts = structuredClone(layoutApi.chartsOf(sheet));
      const images = structuredClone(layoutApi.imagesOf(sheet));
      const shapes = structuredClone(layoutApi.shapesOf(sheet));
      const arrange = structuredClone(layoutApi.objectArrangeOf(sheet) || {});
      const hiddenSet = new Set(arrange.hiddenIds || []);
      const transforms = arrange.transforms || {};
      const byId = new Map();

      for (const c of charts) {
        const r = contentRectFor("chart", c.anchor);
        const tf = transforms[c.id] || {};
        byId.set(c.id, {
          id: c.id,
          kind: "chart",
          name: c.title || "차트 " + c.id,
          x: r.x,
          y: r.y,
          w: r.w,
          h: r.h,
          hidden: hiddenSet.has(c.id),
          rot: Number(tf.rot) || 0,
          flipH: tf.flipH === true,
          flipV: tf.flipV === true,
          raw: c,
        });
      }
      for (const im of images) {
        const r = contentRectFor("image", im.anchor);
        const tf = transforms[im.id] || {};
        byId.set(im.id, {
          id: im.id,
          kind: "image",
          name: im.name || im.alt || "그림 " + im.id,
          x: r.x,
          y: r.y,
          w: r.w,
          h: r.h,
          hidden: hiddenSet.has(im.id),
          rot: Number(tf.rot) || 0,
          flipH: tf.flipH === true,
          flipV: tf.flipV === true,
          raw: im,
        });
      }
      for (const sh of shapes) {
        const r = contentRectFor("shape", sh.anchor);
        const tf = transforms[sh.id] || {};
        const rot = Number(sh.rot ?? tf.rot) || 0;
        const flipH = sh.flipH === true || tf.flipH === true;
        const flipV = sh.flipV === true || tf.flipV === true;
        byId.set(sh.id, {
          id: sh.id,
          kind: "shape",
          name: sh.name || (sh.kind === "textBox" ? "텍스트 상자" : "도형"),
          x: r.x,
          y: r.y,
          w: r.w,
          h: r.h,
          hidden: sh.hidden === true || hiddenSet.has(sh.id),
          rot,
          flipH,
          flipV,
          raw: sh,
        });
      }

      const elements = [];
      const placed = new Set();
      for (const id of arrange.order || []) {
        const el = byId.get(id);
        if (el && !placed.has(id)) {
          placed.add(id);
          elements.push(el);
        }
      }
      for (const el of byId.values()) {
        if (!placed.has(el.id)) {
          placed.add(el.id);
          elements.push(el);
        }
      }

      const validIds = new Set(byId.keys());
      const rawGroups = Array.isArray(arrange.groups) ? arrange.groups : [];
      const groupIds = new Set(rawGroups.map((g) => g.id));
      const groups = rawGroups
        .map((g) => ({ id: g.id, members: g.members.filter((m) => validIds.has(m) || groupIds.has(m)) }))
        .filter((g) => g.members.length >= 2);

      return { charts, images, shapes, elements, groups, byId };
    }

    function snapshotToPatch(snap) {
      const order = snap.elements.map((e) => e.id);
      const hiddenIds = [];
      const transforms = {};
      const parentOf = new Map();
      for (const g of snap.groups) {
        for (const m of g.members) parentOf.set(m, g.id);
      }
      for (const el of snap.elements) {
        const rot = grpApi ? Math.round(grpApi.norm360(el.rot || 0)) % 360 : ((Math.round(el.rot || 0) % 360) + 360) % 360;
        const flipH = el.flipH === true;
        const flipV = el.flipV === true;
        if (el.hidden) hiddenIds.push(el.id);
        if (rot !== 0 || flipH || flipV) transforms[el.id] = { rot, flipH, flipV };
        if (el.kind === "chart") {
          el.raw.anchor = anchorFor("chart", el.x, el.y, el.w, el.h, el.raw.anchor?.editAs);
        } else if (el.kind === "image") {
          el.raw.anchor = anchorFor("image", el.x, el.y, el.w, el.h, el.raw.anchor?.editAs);
        } else if (el.kind === "shape") {
          el.raw.anchor = anchorFor("shape", el.x, el.y, el.w, el.h, el.raw.anchor?.editAs);
          if (rot !== 0) el.raw.rot = rot;
          else delete el.raw.rot;
          if (flipH) el.raw.flipH = true;
          else delete el.raw.flipH;
          if (flipV) el.raw.flipV = true;
          else delete el.raw.flipV;
          if (el.hidden) el.raw.hidden = true;
          else delete el.raw.hidden;
          const gid = parentOf.get(el.id);
          if (gid) el.raw.groupId = gid;
          else delete el.raw.groupId;
        }
      }
      const hasArrange =
        order.length > 0 || hiddenIds.length > 0 || Object.keys(transforms).length > 0 || snap.groups.length > 0;
      const objectArrange = hasArrange ? { order, hiddenIds, transforms, groups: snap.groups } : null;
      return { charts: snap.charts, images: snap.images, shapes: snap.shapes, objectArrange };
    }

    function commitSnapshot(sheet, snap) {
      const patch = snapshotToPatch(snap);
      return enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setFloatingObjects(sheet, patch);
        sheetHistory.commit(step);
      });
    }

    function zIndexOf(sheet, id) {
      const order = layoutApi.objectArrangeOf(sheet)?.order;
      if (!Array.isArray(order) || order.length === 0) return Z_BASE;
      const idx = order.indexOf(id);
      return idx >= 0 ? Z_BASE + idx : Z_BASE + order.length;
    }

    function isHidden(sheet, id) {
      const hiddenIds = layoutApi.objectArrangeOf(sheet)?.hiddenIds;
      if (Array.isArray(hiddenIds) && hiddenIds.includes(id)) return true;
      const sh = layoutApi.shapesOf(sheet).find((s) => s.id === id);
      return sh?.hidden === true;
    }

    function transformOf(sheet, id) {
      const sh = layoutApi.shapesOf(sheet).find((s) => s.id === id);
      if (sh && (sh.rot || sh.flipH || sh.flipV)) {
        return { rot: Number(sh.rot) || 0, flipH: sh.flipH === true, flipV: sh.flipV === true };
      }
      const tf = layoutApi.objectArrangeOf(sheet)?.transforms?.[id];
      return tf ? { rot: Number(tf.rot) || 0, flipH: tf.flipH === true, flipV: tf.flipV === true } : null;
    }

    function syncSelectedDom() {
      const set = new Set(selectedIds);
      for (const card of document.querySelectorAll("#sheet-shape-layer .sheet-shape-card")) {
        card.classList.toggle("selected", set.has(card.dataset.shapeId));
      }
      for (const card of document.querySelectorAll("#sheet-image-layer .sheet-image-card")) {
        card.classList.toggle("selected", set.has(card.dataset.imageId));
      }
      for (const card of document.querySelectorAll("#sheet-chart-layer .sheet-chart-card")) {
        card.classList.toggle("is-selected", set.has(card.dataset.chartId));
      }
      if ($(DIALOG)?.open) renderPane();
    }

    function reconcileSelection(sheet) {
      if (activeSheet !== sheet) {
        activeSheet = sheet;
        selectedIds = [];
      }
      if (selectedIds.length === 0) return;
      const snap = buildSnapshot(sheet);
      const next = selectedIds.filter((id) => snap.byId.has(id));
      if (next.length !== selectedIds.length) selectedIds = next;
    }

    function setSelectedIds(ids) {
      const sheet = getActiveSheetName();
      activeSheet = sheet;
      const snap = buildSnapshot(sheet);
      const unique = [];
      const seen = new Set();
      for (const id of ids || []) {
        if (snap.byId.has(id) && !seen.has(id)) {
          seen.add(id);
          unique.push(id);
        }
      }
      selectedIds = unique;
      syncSelectedDom();
    }

    function selectObject(id, opts = {}) {
      const sheet = getActiveSheetName();
      activeSheet = sheet;
      const snap = buildSnapshot(sheet);
      if (!id || !snap.byId.has(id)) {
        if (!opts.additive) setSelectedIds([]);
        return;
      }
      const expanded = grpApi && !opts.raw ? grpApi.expand(snap, id).filter((x) => snap.byId.has(x)) : [id];
      const members = expanded.length ? expanded : [id];
      if (opts.additive) {
        const cur = new Set(selectedIds);
        const allIn = members.every((m) => cur.has(m));
        if (allIn) members.forEach((m) => cur.delete(m));
        else members.forEach((m) => cur.add(m));
        setSelectedIds([...cur]);
      } else {
        setSelectedIds(members);
      }
    }

    function selectedUnits(snap) {
      const ids = selectedIds.filter((id) => snap.byId.has(id));
      if (ids.length === 0) return [];
      const seen = new Set();
      const units = [];
      for (const id of ids) {
        const top = grpApi ? grpApi.topOf(snap, id) : id;
        if (seen.has(top)) continue;
        seen.add(top);
        const leafIds = grpApi ? grpApi.leavesOf(snap, top).filter((x) => snap.byId.has(x)) : [id];
        const els = leafIds.map((x) => snap.byId.get(x)).filter(Boolean);
        if (els.length === 0) continue;
        const box = grpApi ? grpApi.unionBounds(els) : { x: els[0].x, y: els[0].y, w: els[0].w, h: els[0].h };
        units.push({ top, els, box });
      }
      return units;
    }

    async function moveSelectedBy(sheet, dx, dy) {
      if (!dx && !dy) return false;
      if (isProtected(sheet, true)) return false;
      const snap = buildSnapshot(sheet);
      const ids = selectedIds.filter((id) => snap.byId.has(id));
      if (ids.length === 0) return false;
      for (const id of ids) {
        const el = snap.byId.get(id);
        el.x = clamp(Math.round(el.x + dx), 0, MAX_POS_PX);
        el.y = clamp(Math.round(el.y + dy), 0, MAX_POS_PX);
      }
      await commitSnapshot(sheet, snap);
      say("개체 이동");
      return true;
    }

    // ---- Z-order -------------------------------------------------------------------------------

    async function reorderZ(dir) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const snap = buildSnapshot(sheet);
      const selSet = new Set(selectedIds.filter((id) => snap.byId.has(id)));
      if (selSet.size === 0 || snap.elements.length < 2) {
        say("정렬할 개체를 먼저 선택하세요.");
        return false;
      }
      const els = snap.elements;
      let next;
      if (dir === "front") {
        next = [...els.filter((e) => !selSet.has(e.id)), ...els.filter((e) => selSet.has(e.id))];
      } else if (dir === "back") {
        next = [...els.filter((e) => selSet.has(e.id)), ...els.filter((e) => !selSet.has(e.id))];
      } else if (dir === "forward") {
        next = els.slice();
        for (let i = next.length - 2; i >= 0; i -= 1) {
          if (selSet.has(next[i].id) && !selSet.has(next[i + 1].id)) {
            [next[i], next[i + 1]] = [next[i + 1], next[i]];
          }
        }
      } else {
        next = els.slice();
        for (let i = 1; i < next.length; i += 1) {
          if (selSet.has(next[i].id) && !selSet.has(next[i - 1].id)) {
            [next[i - 1], next[i]] = [next[i], next[i - 1]];
          }
        }
      }
      const changed = next.some((e, i) => e.id !== els[i].id);
      if (!changed) return false;
      snap.elements = next;
      await commitSnapshot(sheet, snap);
      say("개체 순서를 변경했습니다.");
      return true;
    }

    // ---- Align & Distribute --------------------------------------------------------------------

    async function align(kind) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      const snap = buildSnapshot(sheet);
      const units = selectedUnits(snap);
      const isDist = kind === "distribute-h" || kind === "distribute-v";
      if (isDist && units.length < 3) {
        say("간격을 동일하게 맞추려면 개체 3개 이상을 선택하세요.");
        return false;
      }
      if (!isDist && units.length < 2) {
        say("맞춤을 적용하려면 개체 2개 이상을 선택하세요.");
        return false;
      }
      if (isDist) {
        const horiz = kind === "distribute-h";
        const sorted = units.slice().sort((a, b) => (horiz ? a.box.x - b.box.x : a.box.y - b.box.y));
        const first = sorted[0].box;
        const last = sorted.at(-1).box;
        const totalSpan = horiz ? last.x + last.w - first.x : last.y + last.h - first.y;
        const sizesSum = sorted.reduce((acc, u) => acc + (horiz ? u.box.w : u.box.h), 0);
        const gap = (totalSpan - sizesSum) / (sorted.length - 1);
        let cursor = horiz ? first.x + first.w + gap : first.y + first.h + gap;
        for (let i = 1; i < sorted.length - 1; i += 1) {
          const u = sorted[i];
          const dx = horiz ? Math.round(cursor - u.box.x) : 0;
          const dy = horiz ? 0 : Math.round(cursor - u.box.y);
          for (const el of u.els) {
            el.x = clamp(Math.round(el.x + dx), 0, MAX_POS_PX);
            el.y = clamp(Math.round(el.y + dy), 0, MAX_POS_PX);
          }
          cursor += (horiz ? u.box.w : u.box.h) + gap;
        }
      } else {
        const minX = Math.min(...units.map((u) => u.box.x));
        const maxX = Math.max(...units.map((u) => u.box.x + u.box.w));
        const minY = Math.min(...units.map((u) => u.box.y));
        const maxY = Math.max(...units.map((u) => u.box.y + u.box.h));
        const midX = (minX + maxX) / 2;
        const midY = (minY + maxY) / 2;
        for (const u of units) {
          let dx = 0;
          let dy = 0;
          if (kind === "left") dx = minX - u.box.x;
          else if (kind === "right") dx = maxX - (u.box.x + u.box.w);
          else if (kind === "center") dx = midX - (u.box.x + u.box.w / 2);
          else if (kind === "top") dy = minY - u.box.y;
          else if (kind === "bottom") dy = maxY - (u.box.y + u.box.h);
          else if (kind === "middle") dy = midY - (u.box.y + u.box.h / 2);
          for (const el of u.els) {
            el.x = clamp(Math.round(el.x + dx), 0, MAX_POS_PX);
            el.y = clamp(Math.round(el.y + dy), 0, MAX_POS_PX);
          }
        }
      }
      await commitSnapshot(sheet, snap);
      say("개체 맞춤을 적용했습니다.");
      return true;
    }

    // ---- Group / Ungroup / Regroup -------------------------------------------------------------

    async function groupSelected() {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true) || !grpApi) return false;
      const snap = buildSnapshot(sheet);
      const ids = selectedIds.filter((id) => snap.byId.has(id));
      const gid = grpApi.group(snap, ids);
      if (!gid) {
        say("그룹화하려면 개체 2개 이상을 선택하세요.");
        return false;
      }
      selectedIds = grpApi.leavesOf(snap, gid).filter((id) => snap.byId.has(id));
      await commitSnapshot(sheet, snap);
      say("개체를 그룹화했습니다.");
      return true;
    }

    async function ungroupSelected() {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true) || !grpApi) return false;
      const snap = buildSnapshot(sheet);
      const ids = selectedIds.filter((id) => snap.byId.has(id));
      const dissolved = grpApi.dissolvable(snap, ids);
      const freed = grpApi.ungroup(snap, ids);
      if (freed.length === 0) {
        say("그룹 해제할 그룹을 선택하세요.");
        return false;
      }
      if (dissolved.length > 0) lastDissolved.set(sheet, dissolved);
      selectedIds = freed.filter((id) => snap.byId.has(id));
      await commitSnapshot(sheet, snap);
      say("그룹을 해제했습니다.");
      return true;
    }

    async function regroupSelected() {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true) || !grpApi) return false;
      const saved = lastDissolved.get(sheet);
      if (!saved || saved.length === 0) {
        say("다시 그룹화할 이전 그룹이 없습니다.");
        return false;
      }
      const snap = buildSnapshot(sheet);
      const ids = [];
      for (const units of saved) {
        const gid = grpApi.regroup(snap, units);
        if (gid) ids.push(...grpApi.leavesOf(snap, gid));
      }
      if (ids.length === 0) {
        say("다시 그룹화할 수 없습니다.");
        return false;
      }
      lastDissolved.delete(sheet);
      selectedIds = [...new Set(ids)].filter((id) => snap.byId.has(id));
      await commitSnapshot(sheet, snap);
      say("다시 그룹화했습니다.");
      return true;
    }

    // ---- Rotate / Flip -------------------------------------------------------------------------

    async function rotateSelected(change) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true) || !grpApi) return false;
      const snap = buildSnapshot(sheet);
      const els = selectedIds.map((id) => snap.byId.get(id)).filter(Boolean);
      if (els.length === 0) {
        say("회전할 개체를 먼저 선택하세요.");
        return false;
      }
      grpApi.transform(els, change);
      for (const el of els) {
        el.x = clamp(Math.round(el.x), 0, MAX_POS_PX);
        el.y = clamp(Math.round(el.y), 0, MAX_POS_PX);
      }
      await commitSnapshot(sheet, snap);
      say("개체를 회전했습니다.");
      return true;
    }

    // ---- 개체 선택 (rubber-band marquee) --------------------------------------------------------

    const viewport = () => $("sheet-viewport");
    const modeOn = () => viewport()?.dataset.selectMode === MODE;

    function cancelBand() {
      document.removeEventListener("mousemove", onBandMove);
      document.removeEventListener("mouseup", onBandUp);
      if (!band) return;
      band.node.remove();
      band = null;
    }

    function setSelectObjectsMode(on) {
      if (!on) cancelBand();
      const vp = viewport();
      if (!vp) return;
      if (on) vp.dataset.selectMode = MODE;
      else delete vp.dataset.selectMode;
      document
        .querySelectorAll('[data-sheet-act="select-objects"]')
        .forEach((item) => item.setAttribute("aria-checked", String(on)));
      say(on ? "개체 선택 모드" : "개체 선택 해제");
    }

    function drawBand(vp) {
      const origin = screenRect(vp);
      const { x0, y0, x1, y1 } = band;
      Object.assign(band.node.style, {
        left: layoutPx(Math.min(x0, x1) - origin.left) + (vp.scrollLeft || 0) + "px",
        top: layoutPx(Math.min(y0, y1) - origin.top) + (vp.scrollTop || 0) + "px",
        width: layoutPx(Math.abs(x1 - x0)) + "px",
        height: layoutPx(Math.abs(y1 - y0)) + "px",
      });
    }

    function onBandDown(ev) {
      const vp = viewport();
      if (!modeOn() || ev.button !== 0 || !vp) return;
      cancelBand();
      ev.preventDefault();
      ev.stopImmediatePropagation?.();
      const node = document.createElement("div");
      node.className = "slide-marquee sheet-marquee";
      node.setAttribute("aria-hidden", "true");
      vp.appendChild(node);
      band = { node, x0: ev.clientX, y0: ev.clientY, x1: ev.clientX, y1: ev.clientY };
      drawBand(vp);
      document.addEventListener("mousemove", onBandMove);
      document.addEventListener("mouseup", onBandUp);
    }

    function onBandMove(ev) {
      if (!band) return;
      band.x1 = ev.clientX;
      band.y1 = ev.clientY;
      drawBand(viewport());
    }

    function onBandUp(ev) {
      document.removeEventListener("mousemove", onBandMove);
      document.removeEventListener("mouseup", onBandUp);
      if (!band) return;
      onBandMove(ev);
      const { node, x0, y0, x1, y1 } = band;
      band = null;
      node.remove();
      const sheet = getActiveSheetName();
      const snap = buildSnapshot(sheet);
      const items = [];
      for (const el of snap.elements) {
        if (el.hidden) continue;
        const esc = typeof host.CSS?.escape === "function" ? host.CSS.escape(el.id) : el.id.replace(/["\\]/g, "\\$&");
        const sel =
          el.kind === "shape"
            ? `#sheet-shape-layer [data-shape-id="${esc}"]`
            : el.kind === "image"
              ? `#sheet-image-layer [data-image-id="${esc}"]`
              : `#sheet-chart-layer [data-chart-id="${esc}"]`;
        const card = document.querySelector(sel);
        if (card) items.push({ id: el.id, rect: screenRect(card) });
      }
      const enclosed = selectRules
        ? selectRules.enclosed(items, { left: x0, top: y0, right: x1, bottom: y1 })
        : [];
      const expanded = new Set();
      for (const id of enclosed) {
        (grpApi ? grpApi.expand(snap, id) : [id]).forEach((leaf) => expanded.add(leaf));
      }
      setSelectedIds([...expanded]);
      if (expanded.size > 0) say(`개체 ${expanded.size}개를 선택했습니다.`);
    }

    // ---- 선택 창 (#sheet-select-dialog) ---------------------------------------------------------

    function buildPaneRow(el) {
      const li = document.createElement("li");
      li.dataset.id = el.id;
      li.draggable = true;
      li.setAttribute("role", "option");
      li.setAttribute("aria-selected", String(selectedIds.includes(el.id)));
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

    function renderPane() {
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
      renderPane();
      paneNote(el.name + (el.hidden ? ": 숨김" : ": 표시"));
    }

    async function setAllVisible(hidden) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      const snap = buildSnapshot(sheet);
      if (!snap.elements.some((e) => e.hidden !== hidden)) return;
      for (const el of snap.elements) el.hidden = hidden;
      await commitSnapshot(sheet, snap);
      renderPane();
      paneNote(hidden ? "모든 개체를 숨겼습니다." : "모든 개체를 표시했습니다.");
    }

    async function moveOrderTo(nextOrder) {
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return;
      const snap = buildSnapshot(sheet);
      const byId = snap.byId;
      snap.elements = nextOrder.map((id) => byId.get(id)).filter(Boolean);
      await commitSnapshot(sheet, snap);
      renderPane();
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
              renderPane();
              paneNote("이름을 바꿨습니다.");
            });
            return;
          }
        }
        renderPane();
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

    function openSelectPane() {
      ensureBound();
      const sheet = getActiveSheetName();
      reconcileSelection(sheet);
      const snap = buildSnapshot(sheet);
      paneNote(snap.elements.length === 0 ? "이 시트에는 개체가 없습니다." : "");
      renderPane();
      kit.openDialog(DIALOG);
    }

    function onGlobalKeydown(ev) {
      if (getActiveModule() !== "SHEET") return;
      if (ev.key === "Escape" && modeOn() && !document.querySelector("dialog[open]")) {
        ev.preventDefault();
        setSelectObjectsMode(false);
        return;
      }
      if (ev.altKey && !ev.ctrlKey && !ev.metaKey && !ev.shiftKey && ev.key === "F10") {
        if (document.querySelector("dialog[open]")) return;
        ev.preventDefault();
        openSelectPane();
      }
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      viewport()?.addEventListener("mousedown", onBandDown, true);
      document.addEventListener("keydown", onGlobalKeydown);
      host.addEventListener?.("blur", cancelBand);

      const list = $("sheet-select-list");
      list?.addEventListener("click", (ev) => {
        const eye = ev.target?.closest?.("[data-eye]");
        if (eye) return void toggleVisible(eye.dataset.eye);
        const li = ev.target?.closest?.("li[data-id]");
        if (!li || ev.target?.closest?.("input")) return;
        selectObject(li.dataset.id, { additive: Boolean(ev.shiftKey || ev.ctrlKey || ev.metaKey), raw: true });
        renderPane();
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

      const picked = () => selectedIds.at(-1) || null;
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
      layoutApi.onChange(() => {
        reconcileSelection(getActiveSheetName());
        if ($(DIALOG)?.open) renderPane();
      });
    }

    const actions = {
      "select-objects": () => setSelectObjectsMode(!modeOn()),
      "select-pane": () => openSelectPane(),
      "arrange-select-pane": () => openSelectPane(),
      "obj-bring-front": () => reorderZ("front"),
      "obj-bring-forward": () => reorderZ("forward"),
      "obj-send-backward": () => reorderZ("backward"),
      "obj-send-back": () => reorderZ("back"),
      "obj-align-left": () => align("left"),
      "obj-align-center": () => align("center"),
      "obj-align-right": () => align("right"),
      "obj-align-top": () => align("top"),
      "obj-align-middle": () => align("middle"),
      "obj-align-bottom": () => align("bottom"),
      "obj-distribute-h": () => align("distribute-h"),
      "obj-distribute-v": () => align("distribute-v"),
      "obj-group": () => groupSelected(),
      "obj-ungroup": () => ungroupSelected(),
      "obj-regroup": () => regroupSelected(),
      "obj-rotate-right": () => rotateSelected({ angle: 90 }),
      "obj-rotate-left": () => rotateSelected({ angle: -90 }),
      "obj-flip-h": () => rotateSelected({ flipH: true }),
      "obj-flip-v": () => rotateSelected({ flipV: true }),
    };

    const api = {
      bind: ensureBound,
      actions,
      zIndexOf,
      isHidden,
      transformOf,
      cssTransformOf,
      selectObject,
      setSelectedIds,
      getSelectedIds: () => selectedIds.slice(),
      isSelected: (id) => selectedIds.includes(id),
      moveSelectedBy,
      openSelectPane,
      setSelectObjectsMode,
      isSelectObjectsMode: modeOn,
      syncLayer: () => {
        reconcileSelection(getActiveSheetName());
        syncSelectedDom();
      },
    };
    host.__EASYOFFICE_SHEET_OBJECT_ARRANGE__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_OBJECT_ARRANGE__ = createSheetObjectArrange;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
