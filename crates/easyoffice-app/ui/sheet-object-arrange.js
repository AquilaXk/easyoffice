// 참조 구현 (reference implementation): EasyOffice `slide-select-pane.js` (PD-445),
// `slide-select-objects.js` (PD-465), `slide-group.js` (PD-394), and `slide-context-menu.js`
// (same-repo permissive modules) adapted for worksheet floating objects (charts, pictures, shapes; PD-468).

(function (host) {
  "use strict";

  const MODE = "objects";
  const MAX_POS_PX = 50000000;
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

  function pruneGroupsFixpoint(rawGroups, validIds) {
    let groups = (Array.isArray(rawGroups) ? rawGroups : []).map((g) => ({
      id: g.id,
      members: Array.isArray(g.members) ? g.members.slice() : [],
    }));
    let changed = true;
    while (changed) {
      changed = false;
      const groupIds = new Set(groups.map((g) => g.id));
      const next = [];
      for (const g of groups) {
        const kept = g.members.filter((m) => validIds.has(m) || groupIds.has(m));
        if (kept.length !== g.members.length) changed = true;
        if (kept.length >= 2) next.push({ id: g.id, members: kept });
        else changed = true;
      }
      groups = next;
    }
    return groups;
  }

  function copyNullMap(src) {
    const out = Object.create(null);
    if (src && typeof src === "object") {
      for (const k of Object.keys(src)) out[k] = src[k];
    }
    return out;
  }

  function compactArrange(arrange) {
    if (!arrange) return null;
    const order = Array.isArray(arrange.order) ? arrange.order : [];
    const hiddenIds = Array.isArray(arrange.hiddenIds) ? arrange.hiddenIds : [];
    const transforms = copyNullMap(arrange.transforms);
    const groups = Array.isArray(arrange.groups) ? arrange.groups : [];
    if (!order.length && !hiddenIds.length && Object.keys(transforms).length === 0 && !groups.length) return null;
    const out = {};
    if (order.length) out.order = order;
    if (hiddenIds.length) out.hiddenIds = hiddenIds;
    if (Object.keys(transforms).length > 0) out.transforms = transforms;
    if (groups.length) out.groups = groups;
    return out;
  }

  function syncArrangeTransform(arrange, id, rot, flipH, flipV) {
    const base = arrange ? structuredClone(arrange) : {};
    const transforms = copyNullMap(base.transforms);
    const r = ((Math.round(Number(rot) || 0) % 360) + 360) % 360;
    if (r !== 0 || flipH === true || flipV === true) {
      transforms[id] = { rot: r, flipH: flipH === true, flipV: flipV === true };
    } else {
      delete transforms[id];
    }
    return compactArrange({ ...base, transforms });
  }

  function pruneArrangeWithout(arrange, removedId, remainingIds) {
    if (!arrange) return null;
    const base = structuredClone(arrange);
    const order = (base.order || []).filter((x) => x !== removedId);
    const hiddenIds = (base.hiddenIds || []).filter((x) => x !== removedId);
    const transforms = copyNullMap(base.transforms);
    delete transforms[removedId];
    const validIds = new Set(remainingIds);
    validIds.delete(removedId);
    const groups = pruneGroupsFixpoint(base.groups, validIds);
    return compactArrange({ order, hiddenIds, transforms, groups });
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
    const selectRules = host.__EASYOFFICE_SLIDE_SELECT_OBJECTS_RULES__;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let selectedIds = [];
    let activeSheet = null;
    let band = null;
    let selectPane = null;
    const lastDissolved = new Map();

    function say(msg) {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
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
      const transforms = copyNullMap(arrange.transforms);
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
      const groups = pruneGroupsFixpoint(arrange.groups, validIds);

      return { charts, images, shapes, elements, groups, byId };
    }

    function snapshotToPatch(snap) {
      const order = snap.elements.map((e) => e.id);
      const hiddenIds = [];
      const transforms = Object.create(null);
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

    function commitMutation(sheet, mutate) {
      return enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        if (isProtected(sheet, true)) return { ok: false, blocked: true };
        const snap = buildSnapshot(sheet);
        const res = mutate(snap);
        if (!res || res === false || res.ok === false) {
          return typeof res === "object" && res ? { ok: false, ...res } : { ok: false };
        }
        const patch = snapshotToPatch(snap);
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setFloatingObjects(sheet, patch);
        sheetHistory.commit(step);
        if (typeof res === "object" && typeof res.afterCommit === "function") {
          res.afterCommit(snap);
        }
        return typeof res === "object" ? { ok: true, ...res } : { ok: true };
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
      const tmap = layoutApi.objectArrangeOf(sheet)?.transforms;
      const tf = tmap && Object.prototype.hasOwnProperty.call(tmap, id) ? tmap[id] : null;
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
      if (selectPane?.isOpen()) selectPane.render();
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

    function selectedUnits(snap, rawIds = selectedIds) {
      const ids = rawIds.filter((id) => snap.byId.has(id));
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
      const targetIds = selectedIds.slice();
      const res = await commitMutation(sheet, (snap) => {
        const ids = targetIds.filter((id) => snap.byId.has(id));
        if (ids.length === 0) return false;
        for (const id of ids) {
          const el = snap.byId.get(id);
          el.x = clamp(Math.round(el.x + dx), 0, MAX_POS_PX);
          el.y = clamp(Math.round(el.y + dy), 0, MAX_POS_PX);
        }
        return { ok: true };
      });
      if (!res.ok) return false;
      say("개체 이동");
      return true;
    }

    // ---- Z-order -------------------------------------------------------------------------------

    async function reorderZ(dir) {
      const sheet = getActiveSheetName();
      const targetIds = selectedIds.slice();
      const res = await commitMutation(sheet, (snap) => {
        const selSet = new Set(targetIds.filter((id) => snap.byId.has(id)));
        if (selSet.size === 0 || snap.elements.length < 2) {
          return { ok: false, note: "정렬할 개체를 먼저 선택하세요." };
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
        return { ok: true, note: "개체 순서를 변경했습니다." };
      });
      if (res.note) say(res.note);
      return res.ok;
    }

    // ---- Align & Distribute --------------------------------------------------------------------

    async function align(kind) {
      const sheet = getActiveSheetName();
      const targetIds = selectedIds.slice();
      const res = await commitMutation(sheet, (snap) => {
        const units = selectedUnits(snap, targetIds);
        const isDist = kind === "distribute-h" || kind === "distribute-v";
        if (isDist && units.length < 3) {
          return { ok: false, note: "간격을 동일하게 맞추려면 개체 3개 이상을 선택하세요." };
        }
        if (!isDist && units.length < 2) {
          return { ok: false, note: "맞춤을 적용하려면 개체 2개 이상을 선택하세요." };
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
        return { ok: true, note: "개체 맞춤을 적용했습니다." };
      });
      if (res.note) say(res.note);
      return res.ok;
    }

    // ---- Group / Ungroup / Regroup -------------------------------------------------------------

    async function groupSelected() {
      const sheet = getActiveSheetName();
      if (!grpApi) return false;
      const targetIds = selectedIds.slice();
      const res = await commitMutation(sheet, (snap) => {
        const ids = targetIds.filter((id) => snap.byId.has(id));
        const gid = grpApi.group(snap, ids);
        if (!gid) {
          return { ok: false, note: "그룹화하려면 개체 2개 이상을 선택하세요." };
        }
        const nextSel = grpApi.leavesOf(snap, gid).filter((id) => snap.byId.has(id));
        return {
          ok: true,
          note: "개체를 그룹화했습니다.",
          afterCommit: () => {
            if (getActiveSheetName() === sheet) {
              selectedIds = nextSel;
              syncSelectedDom();
            }
          },
        };
      });
      if (res.note) say(res.note);
      return res.ok;
    }

    async function ungroupSelected() {
      const sheet = getActiveSheetName();
      if (!grpApi) return false;
      const targetIds = selectedIds.slice();
      const res = await commitMutation(sheet, (snap) => {
        const ids = targetIds.filter((id) => snap.byId.has(id));
        const dissolved = grpApi.dissolvable(snap, ids);
        const freed = grpApi.ungroup(snap, ids);
        if (freed.length === 0) {
          return { ok: false, note: "그룹 해제할 그룹을 선택하세요." };
        }
        const nextSel = freed.filter((id) => snap.byId.has(id));
        return {
          ok: true,
          note: "그룹을 해제했습니다.",
          afterCommit: () => {
            if (dissolved.length > 0) lastDissolved.set(sheet, dissolved);
            if (getActiveSheetName() === sheet) {
              selectedIds = nextSel;
              syncSelectedDom();
            }
          },
        };
      });
      if (res.note) say(res.note);
      return res.ok;
    }

    async function regroupSelected() {
      const sheet = getActiveSheetName();
      if (!grpApi) return false;
      const res = await commitMutation(sheet, (snap) => {
        const saved = lastDissolved.get(sheet);
        if (!saved || saved.length === 0) {
          return { ok: false, note: "다시 그룹화할 이전 그룹이 없습니다." };
        }
        const ids = [];
        for (const units of saved) {
          const gid = grpApi.regroup(snap, units);
          if (gid) ids.push(...grpApi.leavesOf(snap, gid));
        }
        if (ids.length === 0) {
          return { ok: false, note: "다시 그룹화할 수 없습니다." };
        }
        const nextSel = [...new Set(ids)].filter((id) => snap.byId.has(id));
        return {
          ok: true,
          note: "다시 그룹화했습니다.",
          afterCommit: () => {
            lastDissolved.delete(sheet);
            if (getActiveSheetName() === sheet) {
              selectedIds = nextSel;
              syncSelectedDom();
            }
          },
        };
      });
      if (res.note) say(res.note);
      return res.ok;
    }

    // ---- Rotate / Flip -------------------------------------------------------------------------

    async function rotateSelected(change) {
      const sheet = getActiveSheetName();
      if (!grpApi) return false;
      const targetIds = selectedIds.slice();
      const res = await commitMutation(sheet, (snap) => {
        const selected = targetIds.map((id) => snap.byId.get(id)).filter(Boolean);
        if (selected.length === 0) {
          return { ok: false, note: "회전할 개체를 먼저 선택하세요." };
        }
        const els = selected.filter((e) => e.kind !== "chart");
        if (els.length === 0) {
          return { ok: false, note: "차트는 회전하거나 대칭할 수 없습니다." };
        }
        grpApi.transform(els, change);
        for (const el of els) {
          el.x = clamp(Math.round(el.x), 0, MAX_POS_PX);
          el.y = clamp(Math.round(el.y), 0, MAX_POS_PX);
        }
        return { ok: true, note: "개체를 회전했습니다." };
      });
      if (res.note) say(res.note);
      return res.ok;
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

    // ---- 선택 창 (#sheet-select-dialog, delegated to sheet-select-pane.js) ----------------------

    function getSelectPane() {
      if (!selectPane && typeof host.__EASYOFFICE_CREATE_SHEET_SELECT_PANE__ === "function") {
        selectPane = host.__EASYOFFICE_CREATE_SHEET_SELECT_PANE__({
          document,
          kit,
          getActiveSheetName,
          isProtected,
          buildSnapshot,
          commitMutation,
          reconcileSelection,
          getSelectedIds: () => selectedIds.slice(),
          selectObject,
        });
      }
      return selectPane;
    }

    function openSelectPane() {
      ensureBound();
      getSelectPane()?.open();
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
      getSelectPane()?.bind();
      layoutApi.onChange(() => {
        reconcileSelection(getActiveSheetName());
        if (selectPane?.isOpen()) selectPane.render();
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
      syncArrangeTransform,
      pruneArrangeWithout: (sheet, removedId) => {
        const remaining = [
          ...layoutApi.chartsOf(sheet).map((c) => c.id),
          ...layoutApi.imagesOf(sheet).map((im) => im.id),
          ...layoutApi.shapesOf(sheet).map((s) => s.id),
        ];
        return pruneArrangeWithout(layoutApi.objectArrangeOf(sheet), removedId, remaining);
      },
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
