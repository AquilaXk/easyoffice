// 검토 ▸ 비교 ▸ 비교·결합 (PD-467): compares the current presentation deck with another
// `.pptx`/`.ppsx`/`.odp` file decoded by the Rust engine (`convert_document_format` `decode`),
// lists slide-level changes, and merges user-selected additions, updates, or removals in one undo step.

(function (host) {
  "use strict";

  const DIALOG = "slide-compare-dialog";
  const MAX_COMPARE_FILE_BYTES = 10 * 1024 * 1024;
  const MAX_COMPARE_SLIDES = 512;
  const MAX_COMPARE_ELEMENTS = 256;
  const MAX_SINGLE_IMAGE_BYTES = 32 * 1024 * 1024;
  const MAX_TOTAL_IMAGE_BYTES = 128 * 1024 * 1024;
  const MAX_LOCAL_IMAGES = 2048;
  const MAX_MATH_IMAGE_BYTES = 16 * 1024 * 1024;
  const STRICT_POS_INT = /^[1-9]\d*$/;
  const KIND_BADGE = Object.freeze({ added: "추가", removed: "삭제", modified: "변경", unchanged: "동일" });
  const cmpStr = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  const docImageFpCache = new WeakMap();
  const clipFpCache = new WeakMap();

  function hashString64(str) {
    let h1 = 0x811c9dc5;
    let h2 = 0x9e3779b1;
    for (let i = 0; i < str.length; i += 1) {
      const ch = str.charCodeAt(i);
      h1 = Math.imul(h1 ^ ch, 0x01000193);
      h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
    }
    return str.length + ":" + (h1 >>> 0).toString(16) + ":" + (h2 >>> 0).toString(16);
  }

  function hashBytes64(bytes) {
    let h1 = 0x811c9dc5;
    let h2 = 0x9e3779b1;
    for (let i = 0; i < bytes.length; i += 1) {
      const b = bytes[i];
      h1 = Math.imul(h1 ^ b, 0x01000193);
      h2 = Math.imul(h2 ^ (b + i), 0x85ebca6b);
    }
    return bytes.length + ":" + (h1 >>> 0).toString(16) + ":" + (h2 >>> 0).toString(16);
  }

  function fingerprintBase64(base64, mime) {
    const clean = /\s/.test(base64) ? base64.replace(/\s+/g, "") : base64;
    const normMime = mime === "image/jpeg" ? "image/jpeg" : "image/png";
    return normMime + ":" + hashString64(clean);
  }

  function resolveImageFingerprint(imageId, inlineData, mime, localImages) {
    if (typeof imageId === "string" && imageId) {
      const local = localImages?.get?.(imageId);
      if (local) return local.fingerprint;
      const docEntry = host.__EASYOFFICE_SHEET_UTILS__?.getDocImage?.(imageId);
      if (docEntry?.base64) {
        let fp = docImageFpCache.get(docEntry);
        if (!fp) {
          const isJpeg = docEntry.format === "jpg" || docEntry.format === "jpeg";
          fp = fingerprintBase64(docEntry.base64, isJpeg ? "image/jpeg" : "image/png");
          docImageFpCache.set(docEntry, fp);
        }
        return fp;
      }
    }
    if (typeof inlineData === "string" && inlineData.length > 0) {
      return fingerprintBase64(inlineData, mime);
    }
    return "id:" + String(imageId || "");
  }

  function resolveMediaFingerprint(mediaId, localMedia) {
    if (typeof mediaId !== "string" || !mediaId) return "";
    const local = localMedia?.get?.(mediaId);
    if (local) return local.fingerprint;
    const clip = host.__EASYOFFICE_SLIDE_MEDIA__?.clipOf?.(mediaId);
    if (clip?.bytes) {
      let fp = clipFpCache.get(clip);
      if (!fp) {
        fp = clip.ext + ":" + hashBytes64(clip.bytes);
        clipFpCache.set(clip, fp);
      }
      return fp;
    }
    return "id:" + mediaId;
  }

  function stableSerialize(val) {
    if (val === null || val === undefined) return "";
    if (typeof val !== "object") return JSON.stringify(val);
    if (Array.isArray(val)) return "[" + val.map(stableSerialize).join(",") + "]";
    const keys = Object.keys(val).filter((k) => val[k] !== undefined).sort(cmpStr);
    return "{" + keys.map((k) => JSON.stringify(k) + ":" + stableSerialize(val[k])).join(",") + "}";
  }

  function fillExtFingerprint(fillExt, localImages) {
    if (!fillExt || typeof fillExt !== "object") return "";
    if (fillExt.kind === "picture") {
      return "picture:" + resolveImageFingerprint(fillExt.imageId, fillExt.dataBase64 || fillExt.data, fillExt.mime, localImages);
    }
    return [fillExt.kind || "", fillExt.from || "", fillExt.to || "", fillExt.angleDeg ?? ""].join(",");
  }

  function wordArtFingerprint(art, localImages) {
    if (!art || typeof art !== "object") return "";
    const copy = { ...art };
    if (copy.fill) copy.fill = fillExtFingerprint(copy.fill, localImages);
    return stableSerialize(copy);
  }

  function elementFingerprint(el, localImages, localMedia) {
    if (!el || typeof el !== "object") return "";
    const parts = [
      el.kind || "",
      el.shapeType || "",
      el.name || "",
      String(el.text ?? "").trim(),
      Math.round(el.x || 0),
      Math.round(el.y || 0),
      Math.round(el.w || 0),
      Math.round(el.h || 0),
      Math.round(el.rot || 0),
      el.flipH ? "1" : "0",
      el.flipV ? "1" : "0",
      el.hidden ? "1" : "0",
      el.fill || "",
      el.stroke || "",
      el.strokeWidthPt ?? "",
      el.color || "",
      el.dash || "",
      el.fontSizePt ?? "",
      el.bold ? "1" : "0",
      el.italic ? "1" : "0",
      el.underline ? "1" : "0",
      el.strike ? "1" : "0",
      el.spc ?? "",
      el.align || "",
      el.font || "",
      el.eastFont || "",
      el.textDir || "",
      el.textAnchor || "",
      el.textCols ? stableSerialize(el.textCols) : "",
      el.role || "",
      el.para ? stableSerialize(el.para) : "",
      Array.isArray(el.paragraphs) && el.paragraphs.length > 0 ? stableSerialize(el.paragraphs) : "",
      el.outline ? (el.outline.color || "") + ":" + (el.outline.widthPt ?? "") : "",
      el.shadow ? [el.shadow.color || "", el.shadow.alphaPct ?? "", el.shadow.blurPt ?? "", el.shadow.distPt ?? "", el.shadow.angleDeg ?? ""].join(",") : "",
      fillExtFingerprint(el.fillExt, localImages),
      wordArtFingerprint(el.wordArt, localImages),
      el.math?.omml || "",
      el.actionClick || "",
      el.actionHover || "",
    ];
    if (el.kind === "table" && Array.isArray(el.rows)) {
      const merges = Array.isArray(el.merges) && el.merges.length > 0
        ? el.merges.map((m) => [m.row, m.col, m.rowSpan, m.colSpan].join(",")).sort(cmpStr).join(";")
        : "";
      parts.push("tbl:" + (el.headerRow ? "1" : "0") + ":" + merges + ":" + el.rows.map((r) => (Array.isArray(r) ? r.map((c) => String(c ?? "")).join("\u001f") : "")).join("\u001e"));
    } else if (el.kind === "chart") {
      const cats = Array.isArray(el.categories) ? el.categories.join("\u001f") : "";
      const ser = Array.isArray(el.series) ? el.series.map((s) => (s?.name || "") + "=" + (Array.isArray(s?.values) ? s.values.join(",") : "")).join("\u001e") : "";
      parts.push("chart:" + (el.chartType || "") + ":" + (el.title || "") + ":" + (el.legend || "") + ":" + cats + ":" + ser);
    } else if (el.kind === "image") {
      const imgFp = resolveImageFingerprint(el.imageId, el.data || el.dataBase64, el.mime, localImages);
      const crop = el.crop ? [el.crop.left || 0, el.crop.top || 0, el.crop.right || 0, el.crop.bottom || 0].join(",") : "";
      const pad = Array.isArray(el.srcPad) ? el.srcPad.join(",") : "";
      const media = (el.mediaKind || "") + ":" + resolveMediaFingerprint(el.mediaId, localMedia);
      const mopts = el.mediaOpts ? stableSerialize(el.mediaOpts) : "";
      const dims = imgFp.startsWith("id:") ? (el.naturalWidthPx || 0) + "x" + (el.naturalHeightPx || 0) : "";
      parts.push(["img", el.alt || "", dims, imgFp, crop, pad, media, mopts].join("\u001f"));
    }
    return parts.join("\u0000");
  }

  function backgroundFingerprint(bg, localImages) {
    if (!bg || typeof bg !== "object") return "";
    if (bg.kind === "solid") return "solid:" + (bg.color || "");
    if (bg.kind === "gradient") return "grad:" + (bg.from || "") + ":" + (bg.to || "") + ":" + (bg.angleDeg ?? 0);
    if (bg.kind === "picture") return "pic:" + resolveImageFingerprint(bg.imageId || bg.imageRef, bg.dataBase64 || bg.data, bg.mime, localImages);
    return "";
  }

  function footerFingerprint(f) {
    if (!f || typeof f !== "object") return "";
    return [f.number ? "1" : "0", f.text || "", f.date?.kind || "", f.date?.text || ""].join(":");
  }

  function commentsFingerprint(cs) {
    if (!Array.isArray(cs) || cs.length === 0) return "";
    return cs.map((c) => [c?.author || "", c?.text || ""].join(":")).join("|");
  }

  function transitionFingerprint(slide, localMedia) {
    const snd = slide?.transitionSound;
    const sndFp = snd ? (snd.name || "") + ":" + resolveMediaFingerprint(snd.mediaId, localMedia) : "";
    return [
      String(slide?.transition || "none"),
      slide?.transitionDir || "",
      slide?.transitionMs ?? "",
      slide?.advanceAfterMs ?? "",
      slide?.noClickAdvance ? "1" : "0",
      sndFp,
    ].join(":");
  }

  function slideTextOf(slide, localImages, localMedia) {
    const title = String(slide?.title ?? "").trim();
    const lower = String(slide?.lower ?? "").trim();
    const notes = String(slide?.notes ?? "").trim();
    const elements = Array.isArray(slide?.elements) ? slide.elements : [];
    const elSummary = elements.map((el) => elementFingerprint(el, localImages, localMedia)).join("\u0001");
    return {
      title,
      lower,
      notes,
      layout: String(slide?.layout || "titleAndContent"),
      transition: transitionFingerprint(slide, localMedia),
      hidden: Boolean(slide?.hidden),
      background: backgroundFingerprint(slide?.background, localImages),
      footer: footerFingerprint(slide?.footer),
      comments: commentsFingerprint(slide?.comments),
      groups: Array.isArray(slide?.groups) && slide.groups.length > 0 ? stableSerialize(slide.groups) : "",
      anims: Array.isArray(slide?.anims) && slide.anims.length > 0 ? stableSerialize(slide.anims) : "",
      bulletLevels: Array.isArray(slide?.bulletLevels) && slide.bulletLevels.some((l) => l > 0) ? stableSerialize(slide.bulletLevels) : "",
      elCount: elements.length,
      elSummary,
    };
  }

  function slideLabel(slide, idx) {
    const t = String(slide?.title ?? "").trim();
    return (idx + 1) + "번 슬라이드" + (t ? ": " + t.slice(0, 48) : "");
  }

  function describeDiff(cur, tgt) {
    const parts = [];
    if (cur.title !== tgt.title) parts.push("제목");
    if (cur.lower !== tgt.lower || cur.bulletLevels !== tgt.bulletLevels) parts.push("본문");
    if (cur.notes !== tgt.notes) parts.push("발표자 노트");
    if (cur.layout !== tgt.layout) parts.push("레이아웃");
    if (cur.transition !== tgt.transition) parts.push("전환");
    if (cur.background !== tgt.background) parts.push("배경");
    if (cur.hidden !== tgt.hidden) parts.push("숨김");
    if (cur.footer !== tgt.footer) parts.push("바닥글");
    if (cur.comments !== tgt.comments) parts.push("메모");
    if (cur.groups !== tgt.groups) parts.push("그룹");
    if (cur.anims !== tgt.anims) parts.push("애니메이션");
    if (cur.elCount !== tgt.elCount || cur.elSummary !== tgt.elSummary) parts.push("개체(" + cur.elCount + "/" + tgt.elCount + ")");
    return parts;
  }

  function diffDecks(currentDeck, targetDeck, targetAssets = null) {
    const curList = Array.isArray(currentDeck) ? currentDeck.slice(0, MAX_COMPARE_SLIDES) : [];
    const tgtList = Array.isArray(targetDeck) ? targetDeck.slice(0, MAX_COMPARE_SLIDES) : [];
    const maxLen = Math.max(curList.length, tgtList.length);
    const entries = [];
    const counts = { added: 0, removed: 0, modified: 0, unchanged: 0 };
    const tgtImgs = targetAssets?.images || null;
    const tgtMedia = targetAssets?.media || null;

    for (let i = 0; i < maxLen; i += 1) {
      const hasCur = i < curList.length;
      const hasTgt = i < tgtList.length;
      if (hasCur && hasTgt) {
        const curInfo = slideTextOf(curList[i], null, null);
        const tgtInfo = slideTextOf(tgtList[i], tgtImgs, tgtMedia);
        const changedFields = describeDiff(curInfo, tgtInfo);
        const kind = changedFields.length > 0 ? "modified" : "unchanged";
        counts[kind] += 1;
        entries.push({
          kind,
          currentIndex: i,
          targetIndex: i,
          label: slideLabel(tgtList[i], i),
          details: changedFields.length > 0 ? changedFields.join(", ") + " 변경" : "변경 없음",
          targetSlide: tgtList[i],
        });
      } else if (hasTgt) {
        counts.added += 1;
        entries.push({
          kind: "added",
          currentIndex: -1,
          targetIndex: i,
          label: slideLabel(tgtList[i], i),
          details: "새 슬라이드",
          targetSlide: tgtList[i],
        });
      } else {
        counts.removed += 1;
        entries.push({
          kind: "removed",
          currentIndex: i,
          targetIndex: -1,
          label: slideLabel(curList[i], i),
          details: "비교 파일에 없음",
          targetSlide: null,
        });
      }
    }
    return { entries, counts };
  }

  // Hydrates a decoded comparison response into an isolated deck and asset maps without mutating
  // global `docImages`, global `clips`, or `#status-command-feedback`.
  function hydrateIsolatedDeck(res, createEmptySlideStyleFields) {
    const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
    const slideExt = host.__EASYOFFICE_SLIDE_EXT__;
    const slideMedia = host.__EASYOFFICE_SLIDE_MEDIA__;
    const slideLists = host.__EASYOFFICE_SLIDE_LISTS__;
    const stageSize = host.__EASYOFFICE_SLIDE_STAGE_SIZE__;
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const images = new Map();
    const media = new Map();
    if (!Array.isArray(res?.slides) || res.slides.length === 0) return { slides: [], assets: { images, media } };

    const parseHeader = codec?.parseImageHeader;
    const imgByRef = new Map();
    let imgSeq = 0;
    let totalImageBytes = 0;

    function registerLocalImage(base64, maxBytes) {
      if (typeof base64 !== "string" || base64.length === 0 || !utils || typeof parseHeader !== "function") return null;
      if (images.size >= MAX_LOCAL_IMAGES) return null;
      let bytes = null;
      try { bytes = utils.base64ToBytes(base64); } catch { bytes = null; }
      if (!bytes || bytes.length === 0 || bytes.length > maxBytes || totalImageBytes + bytes.length > MAX_TOTAL_IMAGE_BYTES) return null;
      const header = parseHeader(bytes);
      if (!header || utils.imageAreaProblem(header)) return null;
      const imageId = "cmp-img-" + (++imgSeq);
      const mime = header.format === "jpg" || header.format === "jpeg" ? "image/jpeg" : "image/png";
      const entry = {
        imageId, base64, format: header.format, mime, bytesLen: bytes.length,
        naturalWidthPx: header.widthPx, naturalHeightPx: header.heightPx,
        fingerprint: fingerprintBase64(base64, mime),
      };
      images.set(imageId, entry);
      totalImageBytes += bytes.length;
      return entry;
    }

    for (const e of Array.isArray(res.images) ? res.images : []) {
      if (typeof e?.id !== "string" || typeof e.dataBase64 !== "string" || imgByRef.has(e.id)) continue;
      const entry = registerLocalImage(e.dataBase64, MAX_SINGLE_IMAGE_BYTES);
      if (entry) imgByRef.set(e.id, entry);
    }

    function resolveLocalPic(raw, maxBytes) {
      if (!raw || typeof raw !== "object") return null;
      if (typeof raw.imageRef === "string") {
        const ref = imgByRef.get(raw.imageRef);
        return ref && ref.bytesLen <= maxBytes ? ref : null;
      }
      const b64 = typeof raw.data === "string" && raw.data ? raw.data : (typeof raw.dataBase64 === "string" ? raw.dataBase64 : "");
      return b64 ? registerLocalImage(b64, maxBytes) : null;
    }

    const medByRef = new Map();
    const usedMedia = new Set();
    let medSeq = 0;
    let totalMediaBytes = 0;
    const formats = slideMedia?.FORMATS;
    const maxClipBytes = slideMedia?.MAX_CLIP_BYTES || 8 * 1024 * 1024;
    const maxTotalMedia = slideMedia?.MAX_TOTAL_BYTES || 10 * 1024 * 1024;

    for (const e of Array.isArray(res.media) ? res.media : []) {
      const ref = typeof e?.id === "string" ? e.id : "";
      const ext = String(e?.ext || "").toLowerCase();
      if (!ref || medByRef.has(ref) || !formats || !Object.hasOwn(formats, ext) || !utils) continue;
      let bytes = null;
      try { bytes = utils.base64ToBytes(e?.dataBase64); } catch { bytes = null; }
      if (!bytes || bytes.length === 0 || bytes.length > maxClipBytes || totalMediaBytes + bytes.length > maxTotalMedia) continue;
      if (!slideMedia.headerMatches(ext, bytes)) continue;
      const mediaId = "cmp-med-" + (++medSeq);
      media.set(mediaId, { mediaId, ext, ...formats[ext], bytes, fingerprint: ext + ":" + hashBytes64(bytes) });
      medByRef.set(ref, mediaId);
      totalMediaBytes += bytes.length;
    }

    const aspect = stageSize?.isKnownAspect?.(res?.aspect) ? res.aspect : "16:9";
    const deckOrientation = res?.orientation === "portrait" ? "portrait" : "landscape";
    const srcSlides = res.slides.slice(0, MAX_COMPARE_SLIDES);
    const slides = srcSlides.map((rawSlide) => {
      let bg = rawSlide?.background;
      if (bg?.kind === "picture") {
        const pic = resolveLocalPic(bg, MAX_SINGLE_IMAGE_BYTES);
        bg = pic ? { kind: "picture", imageId: pic.imageId, mime: pic.mime } : null;
      }
      const slideInput = { ...rawSlide, background: bg, transitionSound: undefined };
      const orientation = slideInput?.orientation === "portrait" ? "portrait" : deckOrientation;
      const rawEls = Array.isArray(slideInput?.elements) ? slideInput.elements.slice(0, MAX_COMPARE_ELEMENTS) : [];
      const elements = [];
      for (let i = 0; i < rawEls.length; i += 1) {
        const rawEl = rawEls[i];
        if (!rawEl || typeof rawEl !== "object") continue;
        const elInput = { ...rawEl };
        delete elInput.imageId;
        delete elInput.mediaId;
        delete elInput.mediaKind;
        if (elInput.kind === "image") {
          const pic = resolveLocalPic(elInput, MAX_SINGLE_IMAGE_BYTES);
          if (!pic) continue;
          elInput.imageId = pic.imageId;
          elInput.mime = pic.mime;
          elInput.naturalWidthPx = pic.naturalWidthPx;
          elInput.naturalHeightPx = pic.naturalHeightPx;
          delete elInput.imageRef;
          delete elInput.data;
          delete elInput.dataBase64;
        }
        if (elInput.fillExt?.kind === "picture") {
          const pic = resolveLocalPic(elInput.fillExt, MAX_SINGLE_IMAGE_BYTES);
          if (pic) elInput.fillExt = { kind: "picture", imageId: pic.imageId, mime: pic.mime };
          else delete elInput.fillExt;
        }
        if (elInput.wordArt?.fill?.kind === "picture") {
          const pic = resolveLocalPic(elInput.wordArt.fill, MAX_SINGLE_IMAGE_BYTES);
          elInput.wordArt = { ...elInput.wordArt };
          if (pic) elInput.wordArt.fill = { kind: "picture", imageId: pic.imageId, mime: pic.mime };
          else delete elInput.wordArt.fill;
        }
        if (elInput.math && typeof elInput.math === "object") {
          elInput.math = { ...elInput.math };
          delete elInput.math.imageId;
          if (typeof elInput.math.imageRef === "string") {
            const pic = resolveLocalPic({ imageRef: elInput.math.imageRef }, MAX_MATH_IMAGE_BYTES);
            delete elInput.math.imageRef;
            if (pic) elInput.math.imageId = pic.imageId;
          }
        }
        const norm = codec?.normalizeSlideElement
          ? codec.normalizeSlideElement(elInput, aspect, "el-" + (i + 1), orientation)
          : elInput;
        if (!norm) continue;
        const medId = typeof rawEl.mediaRef === "string" ? medByRef.get(rawEl.mediaRef) : null;
        if (norm.kind === "image" && medId && media.has(medId)) {
          norm.mediaId = medId;
          norm.mediaKind = media.get(medId).kind;
          usedMedia.add(medId);
        }
        elements.push(norm);
      }
      const hydrated = {
        title: String(slideInput?.title || ""),
        lower: Array.isArray(slideInput?.bullets) ? slideInput.bullets.join("\n") : String(slideInput?.lower || ""),
        notes: String(slideInput?.notes || ""),
        transition: codec?.normalizeTransition ? codec.normalizeTransition(slideInput?.transition) : String(slideInput?.transition || "none"),
        ...(createEmptySlideStyleFields ? createEmptySlideStyleFields() : {}),
        aspect,
        orientation,
        layout: codec?.normalizeLayout ? codec.normalizeLayout(slideInput?.layout) : String(slideInput?.layout || "titleAndContent"),
        elements,
        ...(slideExt?.hydrate ? slideExt.hydrate(slideInput, elements) : {}),
        ...(slideExt?.deckFields ? slideExt.deckFields(res) : {}),
      };
      const sound = rawSlide?.transitionSound;
      const soundId = typeof sound?.mediaRef === "string" ? medByRef.get(sound.mediaRef) : null;
      if (soundId && media.get(soundId)?.kind === "audio") {
        const cleanName = [...String(sound?.name ?? "").replace(/[\u0000-\u001f\u007f-\u009f<>"&/\\]/g, "").trim()].slice(0, 64).join("");
        if (cleanName) {
          hydrated.transitionSound = { name: cleanName, mediaId: soundId };
          usedMedia.add(soundId);
        }
      }
      return hydrated;
    });

    for (const id of [...media.keys()]) {
      if (!usedMedia.has(id)) media.delete(id);
    }
    if (slideLists?.hydrateLists) slideLists.hydrateLists(res, slides);
    return { slides, assets: { images, media } };
  }

  function materializeCompareAssets(slides, assets) {
    if (!assets || (assets.images.size === 0 && assets.media.size === 0)) return { droppedMedia: 0 };
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const slideMedia = host.__EASYOFFICE_SLIDE_MEDIA__;
    const slideExt = host.__EASYOFFICE_SLIDE_EXT__;
    const imgMap = new Map();
    const medMap = new Map();
    const maxTotalMedia = slideMedia?.MAX_TOTAL_BYTES || 10 * 1024 * 1024;
    let totalMediaBytes = slideMedia?.deckBytes ? slideMedia.deckBytes(slides) : 0;
    let droppedMedia = 0;

    function commitImg(localId) {
      if (typeof localId !== "string" || !assets.images.has(localId)) return localId;
      if (imgMap.has(localId)) return imgMap.get(localId);
      const entry = assets.images.get(localId);
      const globalId = utils?.registerDocImage ? utils.registerDocImage(entry.base64, entry.format) : "";
      imgMap.set(localId, globalId);
      return globalId;
    }

    function commitMed(localId) {
      if (typeof localId !== "string" || !assets.media.has(localId)) return localId;
      if (medMap.has(localId)) return medMap.get(localId);
      const entry = assets.media.get(localId);
      if (!slideMedia?.register || totalMediaBytes + entry.bytes.length > maxTotalMedia) {
        medMap.set(localId, null);
        return null;
      }
      const globalId = slideMedia.register(entry.bytes, entry.ext) || null;
      if (globalId) totalMediaBytes += entry.bytes.length;
      medMap.set(localId, globalId);
      return globalId;
    }

    for (const slide of slides) {
      if (slide.background?.kind === "picture" && assets.images.has(slide.background.imageId)) {
        const id = commitImg(slide.background.imageId);
        if (id) slide.background.imageId = id;
        else slide.background = null;
      }
      let removedEl = false;
      const keptEls = [];
      for (const el of slide.elements || []) {
        if (el.kind === "image" && assets.images.has(el.imageId)) {
          const id = commitImg(el.imageId);
          if (!id) { removedEl = true; continue; }
          el.imageId = id;
        }
        if (el.fillExt?.kind === "picture" && assets.images.has(el.fillExt.imageId)) {
          const id = commitImg(el.fillExt.imageId);
          if (id) el.fillExt.imageId = id;
          else delete el.fillExt;
        }
        if (el.wordArt?.fill?.kind === "picture" && assets.images.has(el.wordArt.fill.imageId)) {
          const id = commitImg(el.wordArt.fill.imageId);
          if (id) el.wordArt.fill.imageId = id;
          else delete el.wordArt.fill;
        }
        if (el.math?.imageId && assets.images.has(el.math.imageId)) {
          const id = commitImg(el.math.imageId);
          if (id) el.math.imageId = id;
          else delete el.math.imageId;
        }
        if (el.mediaId && assets.media.has(el.mediaId)) {
          const id = commitMed(el.mediaId);
          if (id) el.mediaId = id;
          else { delete el.mediaId; delete el.mediaKind; delete el.mediaOpts; droppedMedia += 1; }
        }
        keptEls.push(el);
      }
      if (removedEl) {
        slide.elements = keptEls;
        slideExt?.prune?.(slide);
      }
      if (slide.transitionSound?.mediaId && assets.media.has(slide.transitionSound.mediaId)) {
        const id = commitMed(slide.transitionSound.mediaId);
        if (id) slide.transitionSound.mediaId = id;
        else { delete slide.transitionSound; droppedMedia += 1; }
      }
    }
    return { droppedMedia };
  }

  function remapSlideActionJumps(slide, indexMap) {
    for (const el of slide?.elements || []) {
      if (!el || typeof el !== "object") continue;
      for (const key of ["actionClick", "actionHover"]) {
        const wire = el[key];
        if (typeof wire !== "string" || !wire.startsWith("slide:")) continue;
        const suffix = wire.slice(6);
        const now = STRICT_POS_INT.test(suffix) ? indexMap.get(Number(suffix) - 1) : undefined;
        if (now === undefined) delete el[key];
        else el[key] = `slide:${now + 1}`;
      }
    }
  }

  const DECK_LEVEL_KEYS = [
    "showLoop", "manualAdvance", "colorScheme", "guides", "showGuides",
    "viewProps", "properties", "fontScheme", "masterDefaults", "masterElements", "handoutFooter",
  ];

  function applyDeckMeta(slides, baseSlide, hasShows, showsSnapshot) {
    if (!baseSlide || slides.length === 0) return;
    const aspect = baseSlide.aspect || "16:9";
    const orientation = baseSlide.orientation === "portrait" ? "portrait" : "landscape";
    const deckWire = host.__EASYOFFICE_SLIDE_EXT__?.deckWire?.(baseSlide) || {};
    for (const s of slides) {
      s.aspect = aspect;
      s.orientation = orientation;
      for (const k of DECK_LEVEL_KEYS) {
        if (Object.hasOwn(deckWire, k)) s[k] = structuredClone(deckWire[k]);
        else delete s[k];
      }
      if (hasShows) s.shows = structuredClone(showsSnapshot);
      else delete s.shows;
    }
  }

  function pruneShowsForDeck(rawShows, slides) {
    if (!Array.isArray(rawShows) || rawShows.length === 0) return [];
    const live = new Set(slides.map((s) => s?.uid).filter(Boolean));
    const lists = host.__EASYOFFICE_SLIDE_LISTS__;
    if (lists?.normalizeShows) return lists.normalizeShows(rawShows, live);
    return rawShows.flatMap((show) => {
      const uids = (Array.isArray(show?.uids) ? show.uids : []).filter((u) => live.has(u));
      return uids.length > 0 ? [{ name: String(show?.name || ""), uids }] : [];
    });
  }

  function applyMergeWithStats(currentDeck, entries, selectedIndices) {
    const src = Array.isArray(currentDeck) ? currentDeck : [];
    const baseSlide = src[0] ? structuredClone(src[0]) : null;
    const next = structuredClone(src);
    const lists = host.__EASYOFFICE_SLIDE_LISTS__;
    const rawShows = next.find((s) => Array.isArray(s?.shows) && s.shows.length > 0)?.shows || [];
    const slots = next.map((slide, i) => ({ slide, source: "current", curIndex: i, tgtIndex: -1 }));
    const usedUids = new Set(next.map((s) => s?.uid).filter(Boolean));
    const removedSet = new Set();
    const toAdd = [];
    let modified = 0;

    for (let idx = 0; idx < entries.length; idx += 1) {
      const entry = entries[idx];
      if (!entry) continue;
      if (entry.currentIndex >= 0 && entry.currentIndex < slots.length && entry.targetIndex >= 0) {
        slots[entry.currentIndex].tgtIndex = entry.targetIndex;
      }
      if (!selectedIndices.has(idx)) continue;
      if (entry.kind === "modified" && entry.currentIndex >= 0 && entry.currentIndex < slots.length && entry.targetSlide) {
        const prevUid = slots[entry.currentIndex].slide?.uid;
        const prevSection = slots[entry.currentIndex].slide?.section;
        const clone = structuredClone(entry.targetSlide);
        if (prevUid) clone.uid = prevUid;
        else if (!clone.uid || usedUids.has(clone.uid)) {
          clone.uid = lists?.newUid?.() || ("sl-" + Date.now() + "-" + idx);
        }
        usedUids.add(clone.uid);
        if (prevSection && !clone.section) clone.section = prevSection;
        slots[entry.currentIndex].slide = clone;
        slots[entry.currentIndex].source = "target";
        modified += 1;
      } else if (entry.kind === "removed" && entry.currentIndex >= 0 && entry.currentIndex < slots.length) {
        removedSet.add(entry.currentIndex);
      } else if (entry.kind === "added" && entry.targetSlide) {
        const clone = structuredClone(entry.targetSlide);
        if (!clone.uid || usedUids.has(clone.uid)) {
          clone.uid = lists?.newUid?.() || ("sl-" + Date.now() + "-" + toAdd.length);
        }
        usedUids.add(clone.uid);
        toAdd.push({ slide: clone, source: "target", curIndex: -1, tgtIndex: entry.targetIndex });
      }
    }
    // Remove in descending index order; keep at least one slide if no additions remain.
    const toRemove = [...removedSet].sort((a, b) => b - a);
    let removed = 0;
    for (const pos of toRemove) {
      if (slots.length + toAdd.length <= 1) break;
      const marker = slots[pos]?.slide?.section;
      slots.splice(pos, 1);
      const successor = slots[pos]?.slide || toAdd[0]?.slide;
      if (marker && successor && !successor.section) successor.section = marker;
      removed += 1;
    }
    let added = 0;
    for (const item of toAdd) {
      if (slots.length >= MAX_COMPARE_SLIDES) break;
      slots.push(item);
      added += 1;
    }

    const curIndexToNew = new Map();
    const tgtIndexToNew = new Map();
    slots.forEach((slot, newIdx) => {
      if (slot.curIndex >= 0) curIndexToNew.set(slot.curIndex, newIdx);
      if (slot.tgtIndex >= 0) tgtIndexToNew.set(slot.tgtIndex, newIdx);
    });
    for (const slot of slots) {
      remapSlideActionJumps(slot.slide, slot.source === "target" ? tgtIndexToNew : curIndexToNew);
    }

    const slides = slots.map((slot) => slot.slide);
    if (lists?.normalizeSections && slides.some((s) => s?.section)) lists.normalizeSections(slides);
    const prunedShows = pruneShowsForDeck(rawShows, slides);
    applyDeckMeta(slides, baseSlide, prunedShows.length > 0, prunedShows);
    return { slides, added, modified, removed, changed: added > 0 || modified > 0 || removed > 0 };
  }

  function toCompareBytes(bytes) {
    if (bytes instanceof Uint8Array) return bytes;
    if (ArrayBuffer.isView(bytes)) return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    if (bytes instanceof ArrayBuffer) return new Uint8Array(bytes);
    if (Array.isArray(bytes)) return Uint8Array.from(bytes);
    return null;
  }

  function mergeSelectedEntries(currentDeck, entries, selectedIndices) {
    return applyMergeWithStats(currentDeck, entries, selectedIndices).slides;
  }

  function createSlideCompare(deps) {
    const {
      document, invokeIpc, createEmptySlideStyleFields, slideDeckState: deck,
      getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity,
    } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => { const fb = $("status-command-feedback"); if (fb) fb.textContent = msg; };

    let lastDiff = null;
    let lastCompareAssets = null;
    let selectedIndices = new Set();
    let requestSeq = 0;

    function syncMergeButton() {
      const btn = $("btn-slide-compare-merge");
      if (!btn) return;
      const enabled = Boolean(lastDiff && selectedIndices.size > 0);
      btn.disabled = !enabled;
      btn.classList?.toggle?.("dialog-btn-primary", enabled);
    }

    function renderList() {
      const list = $("slide-compare-list");
      if (!list) return;
      list.replaceChildren();
      if (!lastDiff) { syncMergeButton(); return; }
      const onlyChanges = Boolean($("slide-compare-only-changes")?.checked);
      let shown = 0;
      lastDiff.entries.forEach((entry, idx) => {
        if (onlyChanges && entry.kind === "unchanged") return;
        const row = document.createElement("div");
        row.className = "doc-compare-line doc-compare-" + (entry.kind === "modified" ? "added" : entry.kind);
        row.dataset.diffKind = entry.kind;
        if (entry.kind !== "unchanged") {
          const label = document.createElement("label");
          label.className = "dialog-checkbox";
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = selectedIndices.has(idx);
          cb.dataset.slideMergeIdx = String(idx);
          cb.addEventListener("change", () => {
            if (cb.checked) selectedIndices.add(idx);
            else selectedIndices.delete(idx);
            syncMergeButton();
          });
          const text = document.createElement("span");
          text.textContent = "[" + KIND_BADGE[entry.kind] + "] " + entry.label + " — " + entry.details;
          label.appendChild(cb);
          label.appendChild(text);
          row.appendChild(label);
        } else {
          row.textContent = "[" + KIND_BADGE.unchanged + "] " + entry.label;
        }
        list.appendChild(row);
        shown += 1;
      });
      if (shown === 0) {
        const empty = document.createElement("div");
        empty.className = "doc-compare-line doc-compare-unchanged";
        empty.textContent = onlyChanges ? "변경된 슬라이드가 없습니다." : "비교할 슬라이드가 없습니다.";
        list.appendChild(empty);
      }
      syncMergeButton();
    }

    async function compareBytes(fileName, bytes) {
      const seq = (requestSeq += 1);
      const nameEl = $("slide-compare-filename");
      const summaryEl = $("slide-compare-summary");
      const statusEl = $("slide-compare-status");
      if (nameEl) nameEl.textContent = fileName || "선택 안 함";
      if (summaryEl) summaryEl.textContent = "";
      if (statusEl) statusEl.textContent = "";
      lastDiff = null;
      lastCompareAssets = null;
      selectedIndices = new Set();
      renderList();

      const size = Number(bytes?.byteLength ?? bytes?.length ?? 0);
      if (!Number.isFinite(size) || !(size > 0)) {
        if (statusEl) statusEl.textContent = "빈 파일은 비교할 수 없습니다.";
        return null;
      }
      if (size > MAX_COMPARE_FILE_BYTES) {
        if (statusEl) statusEl.textContent = "비교 파일 크기 한도(10 MiB)를 초과했습니다.";
        return null;
      }
      if (typeof invokeIpc !== "function") {
        if (statusEl) statusEl.textContent = "비교 기능을 사용할 수 없습니다.";
        return null;
      }
      const u8 = toCompareBytes(bytes);
      if (!u8 || u8.byteLength === 0 || u8.byteLength > MAX_COMPARE_FILE_BYTES) {
        if (statusEl) statusEl.textContent = (!u8 || u8.byteLength === 0) ? "빈 파일은 비교할 수 없습니다." : "비교 파일 크기 한도(10 MiB)를 초과했습니다.";
        return null;
      }
      try {
        const sourceBase64 = host.__EASYOFFICE_SHEET_UTILS__.bytesToBase64(u8);
        const req = { action: "decode", fileName: String(fileName || "compare.pptx"), sourceBase64 };
        const pwdApi = host.__EASYOFFICE_OFFICE_PASSWORD__;
        const dec = pwdApi?.decodeWithPassword
          ? await pwdApi.decodeWithPassword(document, invokeIpc, req)
          : { res: await invokeIpc("convert_document_format", JSON.stringify(req)) };
        if (seq !== requestSeq) return null;
        const res = dec?.res;
        if (res?.status === "CANCELLED") {
          if (statusEl) statusEl.textContent = "비교를 취소했습니다.";
          return null;
        }
        if (res?.status !== "OK" || res.module !== "SLIDE" || !Array.isArray(res.slides)) {
          if (statusEl) statusEl.textContent = "프레젠테이션 파일(.pptx·.ppsx·.odp)만 비교할 수 있습니다.";
          return null;
        }
        if (res.slides.length > MAX_COMPARE_SLIDES) {
          if (statusEl) statusEl.textContent = "슬라이드 수 한도(512장)를 초과했습니다.";
          return null;
        }
        const isolated = hydrateIsolatedDeck(res, createEmptySlideStyleFields || (() => ({})));
        getPanels()?.syncActiveSlideDomStylesToDeck?.();
        const diff = diffDecks(deck, isolated.slides, isolated.assets);
        lastDiff = diff;
        lastCompareAssets = isolated.assets;
        diff.entries.forEach((entry, idx) => {
          if (entry.kind !== "unchanged") selectedIndices.add(idx);
        });
        if (summaryEl) {
          const c = diff.counts;
          summaryEl.textContent = `추가 ${c.added} · 변경 ${c.modified} · 삭제 ${c.removed} · 동일 ${c.unchanged}`;
        }
        renderList();
        return diff;
      } catch (err) {
        if (seq !== requestSeq) return null;
        if (statusEl) statusEl.textContent = err?.message || String(err);
        return null;
      }
    }

    function resetView() {
      lastDiff = null;
      lastCompareAssets = null;
      selectedIndices = new Set();
      const nameEl = $("slide-compare-filename");
      const summaryEl = $("slide-compare-summary");
      const statusEl = $("slide-compare-status");
      const onlyEl = $("slide-compare-only-changes");
      const listEl = $("slide-compare-list");
      if (nameEl) nameEl.textContent = "선택 안 함";
      if (summaryEl) summaryEl.textContent = "";
      if (statusEl) statusEl.textContent = "";
      if (onlyEl) onlyEl.checked = false;
      if (listEl) listEl.replaceChildren();
      syncMergeButton();
    }

    function closeDialog() {
      requestSeq += 1;
      resetView();
      kit.closeDialog(DIALOG);
    }

    function applyMerge() {
      if (!lastDiff || selectedIndices.size === 0) return;
      const { slides: merged, added, modified, removed, changed } = applyMergeWithStats(deck, lastDiff.entries, selectedIndices);
      if (!changed) {
        const statusEl = $("slide-compare-status");
        if (statusEl) statusEl.textContent = "최소 1장의 슬라이드가 필요합니다.";
        say("최소 1장의 슬라이드가 필요합니다");
        return;
      }
      const { droppedMedia } = materializeCompareAssets(merged, lastCompareAssets);
      pushUndoSnapshot(false);
      deck.splice(0, deck.length, ...merged);
      const nextIdx = Math.max(0, Math.min(getActiveSlideIndex(), deck.length - 1));
      getPanels()?.renderSlideDeck?.(nextIdx);
      noteActivity?.();
      closeDialog();
      const mediaNote = droppedMedia > 0 ? ` · 용량 한도 초과 미디어 ${droppedMedia}개 제외` : "";
      say(`슬라이드 결합 완료 (추가 ${added} · 변경 ${modified} · 삭제 ${removed}${mediaNote})`);
    }

    function open() {
      requestSeq += 1;
      resetView();
      kit.openDialog(DIALOG);
      $("btn-slide-compare-pick")?.focus?.();
    }

    function run(act) {
      if (act !== "slide-compare") return false;
      open();
      return true;
    }

    function bind() {
      const dlg = $(DIALOG);
      let fileInput = $("slide-compare-file");
      if (!fileInput && dlg) {
        fileInput = document.createElement("input");
        fileInput.id = "slide-compare-file";
        fileInput.type = "file";
        fileInput.hidden = true;
        fileInput.setAttribute("accept", ".pptx,.ppsx,.odp");
        fileInput.setAttribute("aria-label", "비교할 프레젠테이션 파일 선택");
        dlg.appendChild(fileInput);
      }
      $("btn-slide-compare-pick")?.addEventListener("click", () => {
        if (fileInput) { fileInput.value = ""; fileInput.click(); }
      });
      fileInput?.addEventListener("change", async () => {
        const file = fileInput.files?.[0];
        if (!file) return;
        const size = Number(file.size ?? 0);
        if (size > MAX_COMPARE_FILE_BYTES) {
          await compareBytes(file.name, { byteLength: size });
          return;
        }
        const seq = (requestSeq += 1);
        try {
          const buf = await file.arrayBuffer();
          if (seq !== requestSeq) return;
          await compareBytes(file.name, new Uint8Array(buf));
        } catch (err) {
          if (seq !== requestSeq) return;
          const statusEl = $("slide-compare-status");
          if (statusEl) statusEl.textContent = err?.message || String(err);
        }
      });
      $("slide-compare-only-changes")?.addEventListener("change", renderList);
      $("btn-slide-compare-merge")?.addEventListener("click", applyMerge);
      dlg?.addEventListener?.("cancel", () => {
        requestSeq += 1;
        resetView();
      });
      dlg?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", closeDialog));
    }

    const api = { bind, run, compareBytes, diffDecks, mergeSelectedEntries, closeAll: closeDialog };
    host.__EASYOFFICE_SLIDE_COMPARE__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SLIDE_COMPARE__ = createSlideCompare;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
