(function (host) {
  "use strict";

  // 텍스트 줄 바꿈, 자르기 and 회전 of the picture the word processor window has selected (PD-395): the commands of the 서식 menu and
  // the two handles of the selection frame (the round one above it turns the picture, the four on the sides cut it while 자르기 is
  // on). The three values are the picture's `data-eo-image-wrap`, `data-eo-image-crop` and `data-eo-image-rotation`
  // (`doc-word-model.js`), which the save payload sends and the engine keeps as DOCX `wp:anchor`, `a:srcRect` and `a:xfrm rot`.
  // Reuse (구현 원칙 3단계): (1) a DOCX renderer library maps the same three elements to CSS float, `object-view-box`/clip and
  // `transform: rotate`, which is what the visual below does; its code is not taken (it renders files, the editor edits a DOM);
  // (2) the selection frame, the undo wrapper and the dialog-free commands of the editor are used; (3) the handle drags are new.

  // The pointer is in screen px, the picture in the px of the zoomed page (PD-456).
  const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;
  const screenRect = (el) => host.__EASYOFFICE_ZOOM__?.screenRect(el) ?? el.getBoundingClientRect();

  const M = () => host.__EASYOFFICE_DOC_WORD_MODEL__;
  const api = () => host.__EASYOFFICE_DOC_IMAGE_API__;
  const ROTATE_SNAP_DEGREES = 15;
  const WRAP_LABELS = { inline: "줄 안", square: "정사각형", topBottom: "위/아래", behind: "텍스트 뒤", front: "텍스트 앞" };

  const feedback = (document, text) => {
    const el = document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // The picture takes `layout`: its data, its class, transform, clipPath, zIndex, and floating offsets.
  function applyLayout(img, layout) {
    const wasSelected = Boolean(img.classList?.contains?.("eo-doc-obj-selected"));
    for (const key of ["eoImageWrap", "eoImageCrop", "eoImageRotation", "eoImagePosX", "eoImagePosY", "eoImageMask", "eoObjZ", "eoObjLocked", "eoObjHidden", "eoObjGroup"]) {
      delete img.dataset[key];
    }
    Object.assign(img.dataset, M().imageData(layout));
    const visual = M().imageVisual(layout);
    img.className = visual.className + (wasSelected ? " eo-doc-obj-selected" : "");
    img.style.transform = visual.transform;
    img.style.clipPath = visual.clipPath;
    img.style.marginLeft = visual.marginLeft || "";
    img.style.marginTop = visual.marginTop || "";
    img.style.zIndex = visual.zIndex || "";
  }

  function setPosition(env, xEmu, yEmu) {
    const limit = M().MAX_POS_EMU || 20000000;
    const clampEmu = (v) => (Number.isFinite(Number(v)) ? Math.max(-limit, Math.min(limit, Math.round(Number(v)))) : undefined);
    return change(env, (layout) => {
      if (layout.wrap === "inline") layout.wrap = "front";
      const x = clampEmu(xEmu);
      const y = clampEmu(yEmu);
      if (x !== undefined) layout.posXEmu = x;
      if (y !== undefined) layout.posYEmu = y;
    }, "그림 위치 이동");
  }

  const selectedPicture = (env) => {
    const img = api()?.selected?.();
    if (img && env.editor.contains(img)) return img;
    feedback(env.document, "그림을 먼저 선택하세요");
    return null;
  };

  // One undo step: the picture's layout changes by `change(layout)` (a copy it may edit).
  function change(env, change, message) {
    const img = selectedPicture(env);
    if (!img) return false;
    if (img.dataset?.eoObjLocked === "1") {
      feedback(env.document, "잠긴 개체는 수정할 수 없습니다");
      return false;
    }
    const layout = M().imageLayoutOf(img);
    change(layout);
    env.runs.withUndo(() => {
      applyLayout(img, layout);
      return { changed: true };
    });
    api().syncResizer?.();
    feedback(env.document, message);
    return true;
  }

  const normalize = (degrees) => ((Math.round(degrees) % 360) + 360) % 360;

  // ---- the handles of the selection frame

  function dragRotation(document, img, startEvent) {
    const before = M().imageLayoutOf(img);
    const rect = img.getBoundingClientRect ? screenRect(img) : { left: 0, top: 0, width: 0, height: 0 };
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height / 2;
    let latest = before;
    const onMove = (ev) => {
      let degrees = (Math.atan2(Number(ev.clientX) - cx, cy - Number(ev.clientY)) * 180) / Math.PI;
      if (ev.shiftKey) degrees = Math.round(degrees / ROTATE_SNAP_DEGREES) * ROTATE_SNAP_DEGREES;
      latest = { ...before, rotation: normalize(degrees) };
      applyLayout(img, latest);
      api().syncResizer?.();
    };
    finishDrag(document, img, before, () => latest, onMove, startEvent, "그림 회전");
  }

  function dragCrop(document, img, dir, startEvent) {
    const before = M().imageLayoutOf(img);
    const width = Math.max(1, Number.parseFloat(img.style.width) || img.getBoundingClientRect?.().width || 1);
    const height = Math.max(1, Number.parseFloat(img.style.height) || img.getBoundingClientRect?.().height || 1);
    const x0 = Number(startEvent.clientX) || 0;
    const y0 = Number(startEvent.clientY) || 0;
    const limit = M().MAX_CROP_SIDE;
    let latest = before;
    const onMove = (ev) => {
      const dx = (layoutPx(Number(ev.clientX) - x0) / width) * 100000;
      const dy = (layoutPx(Number(ev.clientY) - y0) / height) * 100000;
      const crop = { ...before.crop };
      if (dir === "w") crop.left = before.crop.left + dx;
      if (dir === "e") crop.right = before.crop.right - dx;
      if (dir === "n") crop.top = before.crop.top + dy;
      if (dir === "s") crop.bottom = before.crop.bottom - dy;
      for (const side of ["left", "top", "right", "bottom"]) crop[side] = Math.max(0, Math.min(limit, Math.round(crop[side])));
      if (crop.left + crop.right > limit) crop.left = limit - crop.right;
      if (crop.top + crop.bottom > limit) crop.top = limit - crop.bottom;
      latest = { ...before, crop };
      applyLayout(img, latest);
    };
    finishDrag(document, img, before, () => latest, onMove, startEvent, "그림 자르기");
  }

  // Follows the pointer until it is released, then makes the whole drag one undo step (the picture goes back to what it was
  // and the final layout is applied inside the undo wrapper).
  function finishDrag(document, img, before, latest, onMove, startEvent, message) {
    startEvent.preventDefault?.();
    startEvent.stopPropagation?.();
    const onUp = () => {
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", onUp);
      const after = latest();
      if (JSON.stringify(after) === JSON.stringify(before)) return;
      applyLayout(img, before);
      api().withUndo?.(() => {
        applyLayout(img, after);
        return { changed: true };
      });
      api().syncResizer?.();
      feedback(document, message + " 완료");
    };
    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
  }

  // `doc-image.js` binds the handles of the selection frame to this (`handle` is the span that was pressed).
  function onHandleDown(document, handle, ev) {
    if (host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(document, document?.getElementById?.("doc-editor"))) return;
    const img = api()?.selected?.();
    if (!img || img.dataset?.eoObjLocked === "1") return;
    if (handle.dataset.rotateHandle !== undefined) dragRotation(document, img, ev);
    else if (document.getElementById("doc-image-resizer")?.classList.contains("is-cropping")) dragCrop(document, img, handle.dataset.cropDir, ev);
  }

  // ---- the commands

  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  for (const wrap of ["inline", "square", "topBottom", "behind", "front"]) {
    commands?.register("image-wrap-" + wrap, (env) => change(env, (layout) => (layout.wrap = wrap), "텍스트 줄 바꿈: " + WRAP_LABELS[wrap]));
  }
  commands?.register("image-rotate-right", (env) => change(env, (layout) => (layout.rotation = normalize(layout.rotation + 90)), "오른쪽으로 90도 회전"));
  commands?.register("image-rotate-left", (env) => change(env, (layout) => (layout.rotation = normalize(layout.rotation - 90)), "왼쪽으로 90도 회전"));
  // The edge handles of the selection frame cut the picture while it is `is-cropping`; 자르기 and 마스크 편집 both switch that on.
  const toggleCropFrame = (env, onText, offText) => {
    if (!selectedPicture(env)) return;
    const frame = env.document.getElementById("doc-image-resizer");
    const on = !frame?.classList.contains("is-cropping");
    frame?.classList.toggle("is-cropping", on);
    feedback(env.document, on ? onText : offText);
  };
  commands?.register("image-crop", (env) => toggleCropFrame(env, "자르기: 가장자리 핸들을 끌어 자릅니다", "자르기를 마쳤습니다"));

  // 마스크: the mask of a picture is its crop window (`a:srcRect`, bounded by `MAX_CROP_SIDE`), so 마스크 편집 is the crop handles,
  // 마스크 해제 takes the window off and 원본 크기 gives the picture the pixel size of its file.
  commands?.register("image-mask-edit", (env) => toggleCropFrame(env, "마스크 편집: 가장자리 핸들을 끌어 가립니다", "마스크 편집을 마쳤습니다"));
  commands?.register("image-mask-remove", (env) => {
    const img = selectedPicture(env);
    if (!img) return;
    const layout = M().imageLayoutOf(img);
    const { left, top, right, bottom } = layout.crop;
    if (!(left || top || right || bottom) && !layout.maskShape) return feedback(env.document, "가린 부분이 없습니다");
    env.document.getElementById("doc-image-resizer")?.classList.remove("is-cropping");
    change(env, (next) => {
      next.crop = { left: 0, top: 0, right: 0, bottom: 0 };
      delete next.maskShape;
    }, "마스크 해제");
  });
  commands?.register("image-original-size", (env) => {
    const img = selectedPicture(env);
    if (!img) return;
    // The mask is kept as the part of the picture it hides (its sides are fractions of the picture), so the picture takes the
    // pixel size of its file and the same part stays hidden; the manual does not say what 원본 크기 does to a mask (TODO).
    const { left, top, right, bottom } = M().imageLayoutOf(img).crop;
    const done = api().restoreOriginalSize(img);
    feedback(env.document, done.error ?? (left || top || right || bottom ? "원본 크기 (마스크 비율 유지)" : "원본 크기"));
  });

  host.__EASYOFFICE_DOC_WORD_IMAGE__ = { applyLayout, setPosition, onHandleDown, WRAP_LABELS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
