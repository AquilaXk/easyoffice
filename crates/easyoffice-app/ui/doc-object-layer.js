(function (host) {
  "use strict";

  // Unified object layer for DOC and Pages windows (`PD-471`):
  //   - Z-order (`앞으로 가져오기`, `맨 앞으로 가져오기`, `뒤로 보내기`, `맨 뒤로 보내기`),
  //   - Selection Pane (`선택 창…`, Alt+F10, `#doc-select-dialog`),
  //   - Align (6-way) and Distribute (`가로 간격 동일`, `세로 간격 동일`),
  //   - Group / Ungroup / Regroup and Lock / Unlock,
  //   - Pages `도형으로 마스크…`, `선택 항목으로 마스크`, and `레이아웃 보기`.
  // Covers pictures (`img.doc-inline-image`), text boxes (`.eo-textbox`), shapes (`figure.eo-doc-shape`),
  // and charts (`figure.eo-doc-chart`) inside `#doc-editor`.

  const OBJ_SELECTOR = "img.doc-inline-image, .eo-textbox, figure.eo-doc-shape, figure.eo-doc-chart";
  const MAX_OBJECTS = 256;
  const MAX_GROUP_ID = 256;
  const MASK_LABELS = Object.freeze([
    ["none", "없음 (사각형)"],
    ["ellipse", "타원"],
    ["roundRect", "둥근 사각형"],
    ["triangle", "삼각형"],
    ["diamond", "마름모"],
    ["star5", "별"],
    ["hexagon", "육각형"],
    ["rtTriangle", "직각 삼각형"],
  ]);
  const SHAPE_TO_MASK = Object.freeze({
    rect: "none",
    roundRect: "roundRect",
    ellipse: "ellipse",
    triangle: "triangle",
    diamond: "diamond",
    callout: "roundRect",
    rightArrow: "hexagon",
  });

  const M = () => host.__EASYOFFICE_DOC_WORD_MODEL__;
  const imgApi = () => host.__EASYOFFICE_DOC_IMAGE_API__;
  const wordImg = () => host.__EASYOFFICE_DOC_WORD_IMAGE__;
  const tbApi = () => host.__EASYOFFICE_DOC_TEXT_BOX__;

  let selectedSet = new Set();
  let lastGroupMembers = [];
  let objIdSeq = 1;
  const boundEditors = new WeakSet();

  function bindEditorSelection(editor) {
    if (!editor || boundEditors.has(editor)) return;
    boundEditors.add(editor);
    editor.addEventListener("click", (ev) => {
      const hit = ev.target?.closest?.(OBJ_SELECTOR);
      if (!hit || !editor.contains(hit)) return;
      if (ev.shiftKey || ev.ctrlKey || ev.metaKey) {
        if (selectedSet.has(hit)) selectedSet.delete(hit);
        else selectedSet.add(hit);
        setMultiSelection(Array.from(selectedSet), editor);
      } else {
        setPrimarySelection(hit);
      }
    });
  }

  const feedback = (document, text) => {
    const el = document?.getElementById?.("status-command-feedback");
    if (el) el.textContent = text;
  };
  const editingBlocked = (env) => Boolean(host.__EASYOFFICE_DOC_REVIEW_PANE__?.isEditingBlocked?.(env?.editor));
  const guardEdit = (env) => Boolean(host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(env?.document, env?.editor));

  function ensureObjId(el) {
    if (!el.dataset.eoObjId) el.dataset.eoObjId = "obj-" + String(objIdSeq++);
    return el.dataset.eoObjId;
  }

  function listObjects(editor) {
    if (!editor) return [];
    const nodes = Array.from(editor.querySelectorAll(OBJ_SELECTOR)).slice(0, MAX_OBJECTS);
    return nodes.map((el, domIdx) => {
      const id = ensureObjId(el);
      const zRaw = Number(el.dataset.eoObjZ);
      const z = Number.isInteger(zRaw) && zRaw !== 0 ? zRaw : domIdx + 1;
      return { el, id, domIdx, z };
    });
  }

  function objectLabel(el, idx) {
    if (el.tagName === "IMG") return el.getAttribute("alt")?.trim() || `그림 ${idx + 1}`;
    if (el.classList.contains("eo-textbox")) return `텍스트 상자 ${idx + 1}`;
    if (el.classList.contains("eo-doc-shape")) return `도형 ${idx + 1}`;
    if (el.classList.contains("eo-doc-chart")) return `차트 ${idx + 1}`;
    return `개체 ${idx + 1}`;
  }

  function applyZOrder(el, z) {
    const clamped = Math.max(-10000, Math.min(10000, Math.round(z)));
    const safe = clamped === 0 ? 1 : clamped;
    el.dataset.eoObjZ = String(safe);
    el.style.zIndex = String(safe);
    if (el.tagName === "IMG" && (!el.dataset.eoImageWrap || el.dataset.eoImageWrap === "inline")) {
      const layout = M()?.imageLayoutOf?.(el);
      if (layout) {
        layout.wrap = "front";
        layout.zIndex = safe;
        wordImg()?.applyLayout?.(el, layout);
      }
    }
  }

  function activeObjects(env) {
    const editor = env.editor;
    if (!editor) return [];
    bindEditorSelection(editor);
    const all = listObjects(editor).map((o) => o.el);
    const live = new Set(all);
    for (const el of Array.from(selectedSet)) {
      if (!live.has(el)) selectedSet.delete(el);
    }
    const selImg = imgApi()?.selected?.();
    if (selImg && live.has(selImg)) {
      if (selectedSet.size === 0 || (selectedSet.size === 1 && Array.from(selectedSet)[0].tagName === "IMG")) {
        selectedSet.clear();
      }
      selectedSet.add(selImg);
    }
    const tb = env.runs ? tbApi()?.boxAtCaret?.(env) : null;
    if (tb && live.has(tb) && selectedSet.size === 0) selectedSet.add(tb);
    // Expand to group peers when a grouped member is selected.
    const out = new Set(selectedSet);
    for (const el of Array.from(selectedSet)) {
      const gid = el.dataset?.eoObjGroup;
      if (!gid) continue;
      for (const peer of all) {
        if (peer.dataset?.eoObjGroup === gid) out.add(peer);
      }
    }
    return Array.from(out);
  }

  function setPrimarySelection(el) {
    selectedSet.clear();
    if (!el) return;
    selectedSet.add(el);
    if (el.tagName === "IMG") imgApi()?.selectImage?.(el);
    for (const prev of el.closest?.("#doc-editor")?.querySelectorAll?.(".eo-doc-obj-selected") || []) {
      prev.classList.remove("eo-doc-obj-selected");
    }
    el.classList.add("eo-doc-obj-selected");
  }

  function setMultiSelection(els, editor) {
    selectedSet = new Set(els);
    for (const prev of editor?.querySelectorAll?.(".eo-doc-obj-selected") || []) {
      prev.classList.remove("eo-doc-obj-selected");
    }
    for (const el of els) el.classList.add("eo-doc-obj-selected");
    const firstImg = els.find((e) => e.tagName === "IMG");
    if (firstImg) imgApi()?.selectImage?.(firstImg);
  }

  function hasLocked(els) {
    return els.some((el) => el.dataset?.eoObjLocked === "1");
  }

  function reorderObjects(env, mode) {
    if (guardEdit(env)) return false;
    const targets = activeObjects(env);
    if (targets.length === 0) return feedback(env.document, "정렬할 개체를 선택합니다");
    if (hasLocked(targets)) return feedback(env.document, "잠긴 개체는 이동할 수 없습니다");
    const items = listObjects(env.editor).sort((a, b) => (a.z !== b.z ? a.z - b.z : a.domIdx - b.domIdx));
    const targetSet = new Set(targets);
    const ordered = items.map((i) => i.el);
    let next;
    if (mode === "front") {
      next = [...ordered.filter((e) => !targetSet.has(e)), ...ordered.filter((e) => targetSet.has(e))];
    } else if (mode === "back") {
      next = [...ordered.filter((e) => targetSet.has(e)), ...ordered.filter((e) => !targetSet.has(e))];
    } else if (mode === "forward") {
      next = ordered.slice();
      for (let i = next.length - 2; i >= 0; i -= 1) {
        if (targetSet.has(next[i]) && !targetSet.has(next[i + 1])) {
          const tmp = next[i];
          next[i] = next[i + 1];
          next[i + 1] = tmp;
        }
      }
    } else {
      next = ordered.slice();
      for (let i = 1; i < next.length; i += 1) {
        if (targetSet.has(next[i]) && !targetSet.has(next[i - 1])) {
          const tmp = next[i];
          next[i] = next[i - 1];
          next[i - 1] = tmp;
        }
      }
    }
    env.runs.withUndo(() => {
      next.forEach((el, idx) => applyZOrder(el, idx + 1));
      return { changed: true };
    });
    const labels = { front: "맨 앞으로 가져오기", forward: "앞으로 가져오기", backward: "뒤로 보내기", back: "맨 뒤로 보내기" };
    feedback(env.document, labels[mode] || "순서 변경");
  }

  function alignObjects(env, dir) {
    if (guardEdit(env)) return false;
    const targets = activeObjects(env);
    if (targets.length === 0) return feedback(env.document, "맞출 개체를 선택합니다");
    if (hasLocked(targets)) return feedback(env.document, "잠긴 개체는 정렬할 수 없습니다");
    const pageW = Math.max(200, env.editor.clientWidth || 640);
    env.runs.withUndo(() => {
      for (const el of targets) {
        const w = Math.max(20, el.offsetWidth || Number.parseFloat(el.style.width) || 120);
        if (dir === "left") el.style.marginLeft = "0px";
        else if (dir === "center") el.style.marginLeft = Math.max(0, Math.round((pageW - w) / 2)) + "px";
        else if (dir === "right") el.style.marginLeft = Math.max(0, Math.round(pageW - w)) + "px";
        else if (dir === "top") el.style.marginTop = "0px";
        else if (dir === "middle") el.style.marginTop = "24px";
        else if (dir === "bottom") el.style.marginTop = "48px";
        if (el.tagName === "IMG") {
          const layout = M()?.imageLayoutOf?.(el);
          if (layout) {
            if (layout.wrap === "inline") layout.wrap = "front";
            const pxX = Number.parseFloat(el.style.marginLeft) || 0;
            const pxY = Number.parseFloat(el.style.marginTop) || 0;
            layout.posXEmu = Math.round(pxX * 9525);
            layout.posYEmu = Math.round(pxY * 9525);
            wordImg()?.applyLayout?.(el, layout);
          }
        }
      }
      return { changed: true };
    });
    const labels = { left: "왼쪽 맞춤", center: "가운데 맞춤", right: "오른쪽 맞춤", top: "위쪽 맞춤", middle: "중간 맞춤", bottom: "아래쪽 맞춤" };
    feedback(env.document, labels[dir] || "맞춤");
  }

  function distributeObjects(env, axis) {
    if (guardEdit(env)) return false;
    const targets = activeObjects(env);
    const pool = targets.length >= 3 ? targets : listObjects(env.editor).map((o) => o.el);
    if (pool.length < 3) return feedback(env.document, "간격을 배분하려면 개체 3개 이상이 필요합니다");
    if (hasLocked(pool)) return feedback(env.document, "잠긴 개체는 배분할 수 없습니다");
    const prop = axis === "h" ? "marginLeft" : "marginTop";
    const span = axis === "h" ? Math.max(240, (env.editor.clientWidth || 600) - 120) : 240;
    const step = Math.round(span / (pool.length - 1));
    env.runs.withUndo(() => {
      pool.forEach((el, idx) => {
        el.style[prop] = String(idx * step) + "px";
        if (el.tagName === "IMG") {
          const layout = M()?.imageLayoutOf?.(el);
          if (layout) {
            if (layout.wrap === "inline") layout.wrap = "front";
            if (axis === "h") layout.posXEmu = idx * step * 9525;
            else layout.posYEmu = idx * step * 9525;
            wordImg()?.applyLayout?.(el, layout);
          }
        }
      });
      return { changed: true };
    });
    feedback(env.document, axis === "h" ? "가로 간격 동일" : "세로 간격 동일");
  }

  function nextGroupId(editor) {
    const used = new Set();
    for (const o of listObjects(editor)) {
      const g = Number(o.el.dataset.eoObjGroup);
      if (Number.isInteger(g) && g >= 1) used.add(g);
    }
    for (let g = 1; g <= MAX_GROUP_ID; g += 1) {
      if (!used.has(g)) return g;
    }
    return null;
  }

  function groupObjects(env) {
    if (guardEdit(env)) return false;
    const targets = activeObjects(env);
    if (targets.length < 2) return feedback(env.document, "그룹화할 개체 2개 이상을 선택합니다");
    if (hasLocked(targets)) return feedback(env.document, "잠긴 개체는 그룹화할 수 없습니다");
    const gid = nextGroupId(env.editor);
    if (!gid) return feedback(env.document, "그룹 한도(256개)를 초과했습니다");
    env.runs.withUndo(() => {
      for (const el of targets) el.dataset.eoObjGroup = String(gid);
      return { changed: true };
    });
    lastGroupMembers = targets.slice();
    feedback(env.document, `그룹 ${gid} 생성 (${targets.length}개)`);
  }

  function ungroupObjects(env) {
    if (guardEdit(env)) return false;
    const targets = activeObjects(env).filter((el) => el.dataset?.eoObjGroup);
    if (targets.length === 0) return feedback(env.document, "그룹화된 개체가 없습니다");
    if (hasLocked(targets)) return feedback(env.document, "잠긴 개체는 그룹 해제할 수 없습니다");
    lastGroupMembers = targets.slice();
    env.runs.withUndo(() => {
      for (const el of targets) delete el.dataset.eoObjGroup;
      return { changed: true };
    });
    feedback(env.document, "그룹 해제 완료");
  }

  function regroupObjects(env) {
    if (guardEdit(env)) return false;
    const live = lastGroupMembers.filter((el) => env.editor?.contains?.(el));
    if (live.length < 2) return feedback(env.document, "다시 그룹화할 개체가 없습니다");
    setMultiSelection(live, env.editor);
    groupObjects(env);
  }

  function toggleLockObjects(env) {
    if (guardEdit(env)) return false;
    const targets = activeObjects(env);
    if (targets.length === 0) return feedback(env.document, "잠글 개체를 선택합니다");
    const nextLock = !targets.every((el) => el.dataset?.eoObjLocked === "1");
    env.runs.withUndo(() => {
      for (const el of targets) {
        if (nextLock) el.dataset.eoObjLocked = "1";
        else delete el.dataset.eoObjLocked;
        el.classList.toggle("eo-doc-obj-locked", nextLock);
      }
      return { changed: true };
    });
    feedback(env.document, nextLock ? "개체 잠금" : "개체 잠금 해제");
  }

  function toggleHiddenObject(env, el) {
    if (guardEdit(env)) return false;
    const nextHidden = el.dataset.eoObjHidden !== "1";
    env.runs.withUndo(() => {
      if (nextHidden) el.dataset.eoObjHidden = "1";
      else delete el.dataset.eoObjHidden;
      el.classList.toggle("eo-doc-obj-hidden", nextHidden);
      return { changed: true };
    });
  }

  // ---- Selection Pane (`#doc-select-dialog`)

  function renderSelectPane(env, document) {
    const list = document.getElementById("doc-select-list");
    const status = document.getElementById("doc-select-status");
    if (!list) return;
    const blocked = editingBlocked(env);
    for (const id of ["btn-doc-select-front", "btn-doc-select-back", "btn-doc-select-show-all", "btn-doc-select-hide-all"]) {
      const btn = document.getElementById(id);
      if (btn) btn.disabled = blocked;
    }
    const items = listObjects(env.editor).sort((a, b) => (b.z !== a.z ? b.z - a.z : b.domIdx - a.domIdx));
    const rows = items.map((item) => {
      const row = document.createElement("div");
      row.className = "slide-select-row";
      row.dataset.objId = item.id;
      const chk = document.createElement("input");
      chk.type = "checkbox";
      chk.checked = selectedSet.has(item.el);
      const label = objectLabel(item.el, item.domIdx);
      chk.setAttribute("aria-label", label + " 선택");
      chk.addEventListener("change", () => {
        if (chk.checked) selectedSet.add(item.el);
        else selectedSet.delete(item.el);
        setMultiSelection(Array.from(selectedSet), env.editor);
      });
      const nameBtn = document.createElement("button");
      nameBtn.type = "button";
      nameBtn.className = "dialog-btn";
      const grp = item.el.dataset.eoObjGroup ? ` [그룹 ${item.el.dataset.eoObjGroup}]` : "";
      nameBtn.textContent = label + grp;
      nameBtn.addEventListener("click", () => {
        setPrimarySelection(item.el);
        renderSelectPane(env, document);
      });
      const lockBtn = document.createElement("button");
      lockBtn.type = "button";
      lockBtn.className = "dialog-btn";
      lockBtn.disabled = blocked;
      const locked = item.el.dataset.eoObjLocked === "1";
      lockBtn.textContent = locked ? "잠금 해제" : "잠금";
      lockBtn.addEventListener("click", () => {
        if (guardEdit(env)) return;
        setPrimarySelection(item.el);
        toggleLockObjects(env);
        renderSelectPane(env, document);
      });
      const eyeBtn = document.createElement("button");
      eyeBtn.type = "button";
      eyeBtn.className = "dialog-btn";
      eyeBtn.disabled = blocked;
      const hidden = item.el.dataset.eoObjHidden === "1";
      eyeBtn.textContent = hidden ? "표시" : "숨기기";
      eyeBtn.setAttribute("aria-pressed", hidden ? "true" : "false");
      eyeBtn.addEventListener("click", () => {
        if (guardEdit(env)) return;
        toggleHiddenObject(env, item.el);
        renderSelectPane(env, document);
      });
      row.appendChild(chk);
      row.appendChild(nameBtn);
      row.appendChild(lockBtn);
      row.appendChild(eyeBtn);
      return row;
    });
    list.replaceChildren(...rows);
    if (status) status.textContent = items.length > 0 ? `개체 ${items.length}개` : "개체 없음";
  }

  function installSelectDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;
    document.getElementById("btn-doc-select-front")?.addEventListener("click", () => {
      if (guardEdit(env)) return;
      reorderObjects(env, "forward");
      renderSelectPane(env, document);
    });
    document.getElementById("btn-doc-select-back")?.addEventListener("click", () => {
      if (guardEdit(env)) return;
      reorderObjects(env, "backward");
      renderSelectPane(env, document);
    });
    document.getElementById("btn-doc-select-show-all")?.addEventListener("click", () => {
      if (guardEdit(env)) return;
      const items = listObjects(env.editor);
      if (items.length === 0) return;
      env.runs.withUndo(() => {
        for (const o of items) {
          delete o.el.dataset.eoObjHidden;
          o.el.classList.remove("eo-doc-obj-hidden");
        }
        return { changed: true };
      });
      renderSelectPane(env, document);
    });
    document.getElementById("btn-doc-select-hide-all")?.addEventListener("click", () => {
      if (guardEdit(env)) return;
      const items = listObjects(env.editor);
      if (items.length === 0) return;
      env.runs.withUndo(() => {
        for (const o of items) {
          o.el.dataset.eoObjHidden = "1";
          o.el.classList.add("eo-doc-obj-hidden");
        }
        return { changed: true };
      });
      renderSelectPane(env, document);
    });
    return (e) => {
      env = e;
      activeObjects(env);
      renderSelectPane(env, document);
      kit.openDialog("doc-select-dialog");
    };
  }

  // ---- Shape Mask (`도형으로 마스크…` / `선택 항목으로 마스크`)

  function applyMaskToPicture(env, img, maskShape) {
    if (guardEdit(env)) return false;
    if (!img) return false;
    if (img.dataset?.eoObjLocked === "1") {
      feedback(env.document, "잠긴 개체는 수정할 수 없습니다");
      return false;
    }
    const layout = M().imageLayoutOf(img);
    if (!maskShape || maskShape === "none") delete layout.maskShape;
    else layout.maskShape = maskShape;
    env.runs.withUndo(() => {
      wordImg().applyLayout(img, layout);
      return { changed: true };
    });
    imgApi()?.syncResizer?.();
    return true;
  }

  function installMaskDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;
    kit.fillOptions("doc-mask-shape-select", MASK_LABELS);
    document.getElementById("btn-doc-mask-shape-ok")?.addEventListener("click", () => {
      const img = imgApi()?.selected?.() || env.editor?.querySelector?.("img.doc-inline-image");
      if (!img) {
        kit.note("doc-mask-shape-status", "이미지를 먼저 선택합니다");
        return;
      }
      const chosen = kit.val("doc-mask-shape-select") || "none";
      if (applyMaskToPicture(env, img, chosen)) {
        kit.closeDialog("doc-mask-shape-dialog");
        const label = MASK_LABELS.find(([k]) => k === chosen)?.[1] || chosen;
        feedback(document, "도형으로 마스크: " + label);
      } else if (img.dataset?.eoObjLocked === "1") {
        kit.note("doc-mask-shape-status", "잠긴 개체는 수정할 수 없습니다");
      }
    });
    return (e) => {
      env = e;
      const img = imgApi()?.selected?.() || e.editor?.querySelector?.("img.doc-inline-image");
      kit.setSelect("doc-mask-shape-select", img?.dataset?.eoImageMask || "ellipse");
      kit.note("doc-mask-shape-status", img ? "" : "이미지를 먼저 선택합니다");
      kit.openDialog("doc-mask-shape-dialog");
    };
  }

  function maskWithSelection(env) {
    if (guardEdit(env)) return false;
    const objects = activeObjects(env);
    const img = objects.find((el) => el.tagName === "IMG") || imgApi()?.selected?.();
    const shape = objects.find((el) => el.classList?.contains?.("eo-doc-shape")) || env.editor?.querySelector?.("figure.eo-doc-shape");
    if (!img || !shape) {
      feedback(env.document, "이미지와 도형을 함께 선택합니다");
      return false;
    }
    if (img.dataset?.eoObjLocked === "1" || shape.dataset?.eoObjLocked === "1") {
      feedback(env.document, "잠긴 개체는 마스크할 수 없습니다");
      return false;
    }
    const shapeKind = shape.dataset?.eoShape || shape.dataset?.eoShapeKind || "ellipse";
    const maskShape = SHAPE_TO_MASK[shapeKind] || "ellipse";
    const layout = M().imageLayoutOf(img);
    if (maskShape === "none") delete layout.maskShape;
    else layout.maskShape = maskShape;
    env.runs.withUndo(() => {
      wordImg().applyLayout(img, layout);
      shape.remove();
      return { changed: true };
    });
    setPrimarySelection(img);
    imgApi()?.syncResizer?.();
    feedback(env.document, "선택 항목으로 마스크 완료");
    return true;
  }

  // ---- Pages Layout View (`보기 ▸ 레이아웃 보기`, ⇧⌘L)

  function toggleLayoutView(env) {
    const editor = env.editor;
    if (!editor) return;
    const next = editor.dataset.eoLayoutGuides !== "true";
    editor.dataset.eoLayoutGuides = next ? "true" : "false";
    for (const item of env.document.querySelectorAll('.md-item[data-studio-menu-cmd="pages-layout-view"]')) {
      item.setAttribute("aria-checked", next ? "true" : "false");
      const lbl = item.querySelector(".md-label");
      if (lbl) lbl.textContent = next ? "레이아웃 가리기" : "레이아웃 보기";
    }
    feedback(env.document, next ? "레이아웃 보기" : "레이아웃 가리기");
  }

  // ---- Registration & Click Selection Binding

  let openSelectPane = null;
  let openMaskDialog = null;

  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  commands?.register("doc-obj-front", (env) => reorderObjects(env, "front"));
  commands?.register("doc-obj-forward", (env) => reorderObjects(env, "forward"));
  commands?.register("doc-obj-backward", (env) => reorderObjects(env, "backward"));
  commands?.register("doc-obj-back", (env) => reorderObjects(env, "back"));
  commands?.register("doc-obj-select-pane", (env) => {
    openSelectPane ??= installSelectDialog(env);
    openSelectPane(env);
  });
  for (const dir of ["left", "center", "right", "top", "middle", "bottom"]) {
    commands?.register("doc-obj-align-" + dir, (env) => alignObjects(env, dir));
  }
  commands?.register("doc-obj-dist-h", (env) => distributeObjects(env, "h"));
  commands?.register("doc-obj-dist-v", (env) => distributeObjects(env, "v"));
  commands?.register("doc-obj-group", (env) => groupObjects(env));
  commands?.register("doc-obj-ungroup", (env) => ungroupObjects(env));
  commands?.register("doc-obj-regroup", (env) => regroupObjects(env));
  commands?.register("doc-obj-lock", (env) => toggleLockObjects(env));
  commands?.register("image-mask-shape", (env) => {
    openMaskDialog ??= installMaskDialog(env);
    openMaskDialog(env);
  });
  commands?.register("image-mask-selection", (env) => maskWithSelection(env));
  commands?.register("pages-layout-view", (env) => toggleLayoutView(env));

  bindEditorSelection(host.document?.getElementById?.("doc-editor"));

  host.__EASYOFFICE_DOC_OBJECT_LAYER__ = {
    listObjects,
    setPrimarySelection,
    setMultiSelection,
    activeObjects,
    MASK_LABELS,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
