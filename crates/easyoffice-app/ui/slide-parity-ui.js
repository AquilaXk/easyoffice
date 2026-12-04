// Clean-room slide parity helpers (`PD-427` / `PD-428`):
// - Theme font schemes, master defaults & master canvas elements (`slideMaster1.xml`)
// - Gradient/picture element fills, per-run & per-paragraph rich text with outline levels (0..4)
// - Media playback & trim options dialog (`p:cMediaNode`/`p14:trim`)
// - Animation sound preset playback (Web Audio API synth)

(function (host) {
  "use strict";

  const FONT_PRESETS = Object.freeze([
    { name: "EasyOffice", majorLatin: "맑은 고딕", majorEa: "맑은 고딕", minorLatin: "맑은 고딕", minorEa: "맑은 고딕" },
    { name: "나눔고딕", majorLatin: "Arial", majorEa: "나눔고딕", minorLatin: "Calibri", minorEa: "나눔고딕" },
    { name: "본고딕", majorLatin: "Noto Sans", majorEa: "Noto Sans KR", minorLatin: "Noto Sans", minorEa: "Noto Sans KR" },
    { name: "바탕", majorLatin: "Georgia", majorEa: "바탕", minorLatin: "Georgia", minorEa: "바탕" },
    { name: "돋움", majorLatin: "Helvetica", majorEa: "돋움", minorLatin: "Helvetica", minorEa: "돋움" },
    { name: "고정폭", majorLatin: "Consolas", majorEa: "D2Coding", minorLatin: "Consolas", minorEa: "D2Coding" },
  ]);

  const SOUND_LABELS = Object.freeze({
    "": "소리 없음",
    chime: "차임",
    applause: "박수",
    click: "클릭",
    laser: "레이저",
    whoosh: "바람",
    drumroll: "드럼롤",
    camera: "카메라",
  });

  const MAX_MASTER_ELEMENTS = 32;
  const MAX_PARAS = 256;
  const MAX_RUNS = 128;
  const MAX_LEVEL = 4;
  const MAX_TRIM_MS = 86400000;
  const MAX_SPACING_CPT = 400000; // `spc` of `ST_TextPoint`
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const round2 = (v) => Math.round(v * 100) / 100;
  const hex6 = (raw, fb) => {
    const clean = String(raw ?? "").trim().replace(/^#/, "");
    if (/^[0-9A-Fa-f]{6}$/.test(clean)) return clean.toUpperCase();
    if (/^[0-9A-Fa-f]{3}$/.test(clean)) return (clean[0] + clean[0] + clean[1] + clean[1] + clean[2] + clean[2]).toUpperCase();
    return fb;
  };
  const cleanFace = (raw) => {
    const s = String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f<>"&]/g, "").trim();
    return s ? [...s].slice(0, 64).join("") : "";
  };

  function normalizeFontScheme(raw) {
    if (!raw || typeof raw !== "object") return null;
    const majorLatin = cleanFace(raw.majorLatin);
    const minorLatin = cleanFace(raw.minorLatin);
    if (!majorLatin || !minorLatin) return null;
    const majorEa = cleanFace(raw.majorEa) || majorLatin;
    const minorEa = cleanFace(raw.minorEa) || minorLatin;
    if (majorLatin === "맑은 고딕" && majorEa === "맑은 고딕" && minorLatin === "맑은 고딕" && minorEa === "맑은 고딕") return null;
    return { name: cleanFace(raw.name) || "EasyOffice", majorLatin, majorEa, minorLatin, minorEa };
  }

  function normalizeMasterDefaults(raw) {
    if (!raw || typeof raw !== "object") return null;
    const ts = Number.isFinite(Number(raw.titleSizePt)) ? clamp(Number(raw.titleSizePt), 6, 144) : 44;
    const bs = Number.isFinite(Number(raw.bodySizePt)) ? clamp(Number(raw.bodySizePt), 6, 144) : 28;
    const tc = raw.titleColor ? hex6(raw.titleColor, "") : "";
    const bc = raw.bodyColor ? hex6(raw.bodyColor, "") : "";
    if (Math.abs(ts - 44) < 0.01 && Math.abs(bs - 28) < 0.01 && !tc && !bc) return null;
    const out = { titleSizePt: round2(ts), bodySizePt: round2(bs) };
    if (tc) out.titleColor = tc;
    if (bc) out.bodyColor = bc;
    return out;
  }

  function normalizeFillExt(raw, picTable) {
    if (!raw || typeof raw !== "object") return null;
    if (raw.kind === "gradient") {
      const from = hex6(raw.from, "");
      const to = hex6(raw.to, "");
      if (!from || !to) return null;
      const angleDeg = ((Math.round(Number(raw.angleDeg) || 0) % 360) + 360) % 360;
      return { kind: "gradient", from, to, angleDeg };
    }
    if (raw.kind === "picture") {
      if (raw.imageId) return { kind: "picture", imageId: String(raw.imageId), mime: raw.mime === "image/jpeg" ? "image/jpeg" : "image/png" };
      if (typeof raw.imageRef === "string" && picTable?.get?.(raw.imageRef)) {
        const pic = picTable.get(raw.imageRef);
        return { kind: "picture", imageId: pic.imageId, mime: pic.mime };
      }
      const b64 = typeof raw.dataBase64 === "string" && raw.dataBase64 ? raw.dataBase64 : (typeof raw.data === "string" ? raw.data : "");
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      if (b64 && utils?.registerDocImage) {
        const mime = raw.mime === "image/jpeg" ? "image/jpeg" : "image/png";
        return { kind: "picture", imageId: utils.registerDocImage(b64, mime === "image/jpeg" ? "jpg" : "png"), mime };
      }
    }
    return null;
  }

  function wireFillExt(fill, refOf) {
    if (!fill || typeof fill !== "object") return null;
    if (fill.kind === "gradient") return { kind: "gradient", from: hex6(fill.from, "2563EB"), to: hex6(fill.to, "7C3AED"), angleDeg: ((Math.round(Number(fill.angleDeg) || 0) % 360) + 360) % 360 };
    if (fill.kind === "picture" && fill.imageId) {
      const data = host.__EASYOFFICE_SHEET_UTILS__?.getDocImage?.(fill.imageId)?.base64;
      if (!data) return null;
      const mime = fill.mime === "image/jpeg" ? "image/jpeg" : "image/png";
      return refOf ? { kind: "picture", imageRef: refOf(fill.imageId, mime, data) } : { kind: "picture", mime, dataBase64: data };
    }
    return null;
  }

  function fillExtCss(fill) {
    if (!fill) return "";
    if (fill.kind === "gradient") return `linear-gradient(${(fill.angleDeg + 90) % 360}deg, #${fill.from}, #${fill.to})`;
    if (fill.kind === "picture" && fill.imageId) {
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      const url = utils?.docImageUrl?.(fill.imageId) || (utils?.getDocImage?.(fill.imageId)?.base64 ? `data:${fill.mime || "image/png"};base64,${utils.getDocImage(fill.imageId).base64}` : "");
      return url ? `url("${url}") center / 100% 100% no-repeat` : "";
    }
    return "";
  }

  function normalizeParagraphs(raw) {
    if (!Array.isArray(raw) || raw.length === 0) return null;
    const out = [];
    for (const p of raw.slice(0, MAX_PARAS)) {
      if (!p || typeof p !== "object" || !Array.isArray(p.runs)) continue;
      const level = Number.isInteger(p.level) ? clamp(p.level, 0, MAX_LEVEL) : 0;
      const runs = [];
      for (const r of p.runs.slice(0, MAX_RUNS)) {
        if (!r || typeof r !== "object") continue;
        const run = { text: String(r.text ?? "").slice(0, 16384) };
        if (typeof r.bold === "boolean") run.bold = r.bold;
        if (typeof r.italic === "boolean") run.italic = r.italic;
        if (typeof r.underline === "boolean") run.underline = r.underline;
        if (r.color) { const c = hex6(r.color, ""); if (c) run.color = c; }
        if (Number.isFinite(Number(r.fontSizePt))) run.fontSizePt = round2(clamp(Number(r.fontSizePt), 6, 144));
        if (r.font) { const f = cleanFace(r.font); if (f) run.font = f; }
        if (r.eastFont) { const f = cleanFace(r.eastFont); if (f) run.eastFont = f; }
        // Strikethrough and spacing (hundredths of a point) of a run, kept even when off or zero: they say the run has none
        // where its box has some (PD-443).
        if (typeof r.strike === "boolean") run.strike = r.strike;
        if (Number.isInteger(r.spc) && Math.abs(r.spc) <= MAX_SPACING_CPT) run.spc = r.spc;
        runs.push(run);
      }
      const np = { level, runs: runs.length > 0 ? runs : [{ text: "" }] };
      if (["left", "center", "right"].includes(p.align)) np.align = p.align;
      if (p.para && typeof p.para === "object") np.para = p.para;
      out.push(np);
    }
    return out.length > 0 ? out : null;
  }

  function normalizeMediaOpts(raw) {
    if (!raw || typeof raw !== "object") return null;
    const autoPlay = raw.autoPlay === true;
    const loop = raw.loop === true;
    const volumePct = Number.isFinite(Number(raw.volumePct)) ? Math.round(clamp(Number(raw.volumePct), 0, 100)) : 80;
    const hideDuringShow = raw.hideDuringShow === true;
    const trimStartMs = Number.isFinite(Number(raw.trimStartMs)) ? Math.round(clamp(Number(raw.trimStartMs), 0, MAX_TRIM_MS)) : 0;
    let trimEndMs = raw.trimEndMs !== null && raw.trimEndMs !== undefined && raw.trimEndMs !== "" && Number.isFinite(Number(raw.trimEndMs))
      ? Math.round(clamp(Number(raw.trimEndMs), 0, MAX_TRIM_MS))
      : undefined;
    if (trimEndMs !== undefined && trimEndMs < trimStartMs) trimEndMs = trimStartMs;
    if (!autoPlay && !loop && volumePct === 80 && !hideDuringShow && trimStartMs === 0 && trimEndMs === undefined) return null;
    const out = { autoPlay, loop, volumePct, hideDuringShow, trimStartMs };
    if (trimEndMs !== undefined) out.trimEndMs = trimEndMs;
    return out;
  }

  function normalizeSound(raw) {
    const s = String(raw ?? "").replace(/[\u0000-\u001f<>"&/\\]/g, "").trim().slice(0, 64);
    return s || "";
  }

  function normalizeBulletLevels(raw) {
    if (!Array.isArray(raw) || raw.length === 0) return null;
    const lvls = raw.slice(0, 20000).map((n) => (Number.isInteger(n) ? clamp(n, 0, MAX_LEVEL) : 0));
    return lvls.some((l) => l > 0) ? lvls : null;
  }

  function elementToParagraphs(el) {
    if (Array.isArray(el.paragraphs) && el.paragraphs.length > 0) {
      return el.paragraphs.map((p) => ({
        level: p.level || 0,
        ...(p.align ? { align: p.align } : {}),
        ...(p.para ? { para: structuredClone(p.para) } : {}),
        runs: (p.runs || [{ text: "" }]).map((r) => ({ ...r })),
      }));
    }
    return String(el.text ?? "").split("\n").map((line) => ({
      level: 0,
      ...(el.align ? { align: el.align } : {}),
      ...(el.para ? { para: structuredClone(el.para) } : {}),
      runs: [{ text: line }],
    }));
  }

  function applyRunPatchToElement(el, patch, startOff, endOff) {
    const paras = elementToParagraphs(el);
    let cursor = 0;
    let applied = false;
    for (let pi = 0; pi < paras.length; pi += 1) {
      const p = paras[pi];
      const nextRuns = [];
      for (const r of p.runs) {
        const len = r.text.length;
        const rStart = cursor;
        const rEnd = cursor + len;
        cursor = rEnd;
        if (rEnd <= startOff || rStart >= endOff || len === 0) {
          nextRuns.push(r);
          continue;
        }
        applied = true;
        const lo = Math.max(0, startOff - rStart);
        const hi = Math.min(len, endOff - rStart);
        if (lo > 0) nextRuns.push({ ...r, text: r.text.slice(0, lo) });
        const mid = { ...r, text: r.text.slice(lo, hi) };
        if ("bold" in patch) mid.bold = patch.bold;
        if ("italic" in patch) mid.italic = patch.italic;
        if ("underline" in patch) mid.underline = patch.underline;
        if ("color" in patch && patch.color) mid.color = hex6(patch.color, "1F2937");
        // A size patch is a number, or a function of the size the run has now (the box's size when it has none): 글꼴 크기 크게.
        const size = typeof patch.fontSizePt === "function" ? patch.fontSizePt(mid.fontSizePt ?? el.fontSizePt ?? 18) : patch.fontSizePt;
        if ("fontSizePt" in patch && Number.isFinite(size)) mid.fontSizePt = size;
        if ("strike" in patch) mid.strike = patch.strike === true;
        if ("spc" in patch && Number.isInteger(patch.spc) && Math.abs(patch.spc) <= MAX_SPACING_CPT) mid.spc = patch.spc;
        if ("font" in patch) mid.font = patch.font || undefined;
        if ("eastFont" in patch) mid.eastFont = patch.eastFont || undefined;
        nextRuns.push(mid);
        if (hi < len) nextRuns.push({ ...r, text: r.text.slice(hi) });
      }
      p.runs = nextRuns;
      cursor += 1; // newline between paragraphs
    }
    return applied ? { paragraphs: paras, text: paras.map((p) => p.runs.map((r) => r.text).join("")).join("\n") } : null;
  }

  // The runs of `el` that overlap the text range `[startOff, endOff)`, or all its runs when `startOff` is null (a box without runs
  // has one, with the box's own values).
  function runsInRange(el, startOff, endOff) {
    const out = [];
    let cursor = 0;
    for (const p of elementToParagraphs(el)) {
      for (const r of p.runs) {
        const rStart = cursor;
        cursor += r.text.length;
        if (startOff === null || (cursor > startOff && rStart < endOff && r.text.length > 0)) out.push(r);
      }
      cursor += 1;
    }
    return out;
  }

  function applyParaPatchToElement(el, paraIndex, patch) {
    const paras = elementToParagraphs(el);
    const targets = paraIndex >= 0 && paraIndex < paras.length ? [paras[paraIndex]] : paras;
    for (const p of targets) {
      if (Number.isInteger(patch.level)) p.level = clamp(patch.level, 0, MAX_LEVEL);
      if (patch.align) p.align = patch.align === "justify" ? "left" : patch.align;
      if (patch.para) p.para = structuredClone(patch.para);
    }
    return { paragraphs: paras };
  }

  function paintRichParagraphs(document, node, el, markerFor) {
    const paras = Array.isArray(el.paragraphs) && el.paragraphs.length > 0 ? el.paragraphs : null;
    if (!paras) return false;
    const baseSize = el.fontSizePt || 18;
    const wrap = document.createElement("div");
    wrap.className = "slide-paras slide-rich-paras";
    paras.forEach((p, idx) => {
      const pf = p.para || el.para || {};
      const row = document.createElement("div");
      row.className = "slide-para" + (pf.bullet ? " has-bullet" : "");
      row.dataset.level = String(p.level || 0);
      if (p.level > 0) row.style.paddingLeft = round2(p.level * 1.2) + "em";
      if (pf.justify) row.style.textAlign = "justify";
      else if (p.align) row.style.textAlign = p.align;
      if (pf.lineSpacingPct) row.style.lineHeight = String(round2((pf.lineSpacingPct / 100) * 1.2));
      if (pf.spaceBeforePt && idx > 0) row.style.marginTop = round2(pf.spaceBeforePt / baseSize) + "em";
      if (pf.spaceAfterPt) row.style.marginBottom = round2(pf.spaceAfterPt / baseSize) + "em";
      if (pf.bullet && markerFor) {
        const mark = document.createElement("span");
        mark.className = "slide-bullet";
        mark.textContent = markerFor(pf.bullet, idx);
        row.appendChild(mark);
      }
      for (const r of p.runs || []) {
        const sp = document.createElement("span");
        sp.className = "slide-run";
        if (r.bold === true) sp.style.fontWeight = "700";
        else if (r.bold === false) sp.style.fontWeight = "400";
        if (r.italic === true) sp.style.fontStyle = "italic";
        else if (r.italic === false) sp.style.fontStyle = "normal";
        // The run's own line and strikethrough, else its box's (PD-443).
        const strike = r.strike ?? el.strike === true;
        if (r.underline === true || strike) sp.style.textDecoration = host.__EASYOFFICE_SLIDE_FX__.decorationOf(r.underline ?? el.underline, strike);
        else if (r.underline === false) sp.style.textDecoration = "none";
        const spc = r.spc ?? el.spc ?? 0;
        if (spc !== 0) sp.style.letterSpacing = round2(spc / 100 / (r.fontSizePt || baseSize)) + "em";
        if (r.color) sp.style.color = "#" + hex6(r.color, "1F2937");
        if (r.fontSizePt) sp.style.fontSize = round2((r.fontSizePt / baseSize) * 100) + "%";
        if (r.font || r.eastFont) sp.style.fontFamily = [r.font, r.eastFont].filter(Boolean).map((f) => `"${f}"`).join(", ");
        sp.textContent = r.text;
        row.appendChild(sp);
      }
      wrap.appendChild(row);
    });
    node.replaceChildren(wrap);
    return true;
  }

  function paintMasterLayer(document, stageNode, deck, stage) {
    if (!stageNode) return;
    stageNode.querySelector(":scope > .slide-master-layer")?.remove();
    const first = Array.isArray(deck) ? deck[0] : deck;
    const md = first?.masterDefaults;
    stageNode.style.setProperty("--slide-master-title-pt", md ? md.titleSizePt + "pt" : "");
    stageNode.style.setProperty("--slide-master-title-color", md?.titleColor ? "#" + md.titleColor : "");
    stageNode.style.setProperty("--slide-master-body-pt", md ? md.bodySizePt + "pt" : "");
    stageNode.style.setProperty("--slide-master-body-color", md?.bodyColor ? "#" + md.bodyColor : "");
    const fs = first?.fontScheme;
    stageNode.style.fontFamily = fs ? `"${fs.minorLatin}", "${fs.minorEa}", sans-serif` : "";
    const masterEls = Array.isArray(first?.masterElements) ? first.masterElements : [];
    if (masterEls.length === 0) return;
    const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
    if (!codec?.buildElementDom || !codec?.positionElementDom) return;
    const layer = document.createElement("div");
    layer.className = "slide-master-layer";
    layer.setAttribute("aria-hidden", "true");
    for (const el of masterEls.slice(0, MAX_MASTER_ELEMENTS)) {
      const card = codec.buildElementDom(document, el, stage, { interactive: false });
      codec.positionElementDom(card, el, stage);
      layer.appendChild(card);
    }
    stageNode.insertBefore(layer, stageNode.firstChild);
  }

  function playAnimSound(name) {
    const key = normalizeSound(name);
    if (!key) return false;
    const AudioCtx = host.AudioContext || host.webkitAudioContext;
    if (typeof AudioCtx !== "function") return true;
    try {
      const ctx = new AudioCtx();
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const map = { chime: [880, "sine", 0.22], applause: [260, "triangle", 0.25], click: [1200, "square", 0.05], laser: [1400, "sawtooth", 0.16], whoosh: [320, "sine", 0.2], drumroll: [140, "triangle", 0.25], camera: [980, "square", 0.08] };
      const [freq, type, dur] = map[key] || [660, "sine", 0.15];
      osc.type = type;
      osc.frequency.setValueAtTime(freq, ctx.currentTime);
      gain.gain.setValueAtTime(0.08, ctx.currentTime);
      gain.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + dur);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start();
      osc.stop(ctx.currentTime + dur);
      setTimeout(() => { try { ctx.close?.(); } catch {} }, Math.ceil((dur + 0.1) * 1000));
    } catch { /* audio blocked in headless contexts */ }
    return true;
  }

  function createSlideParity(deps, canvas) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => { const fb = $("status-command-feedback"); if (fb) fb.textContent = msg; };
    let mediaTargetId = null;

    let selectedMasterIdx = -1;

    function renderMasterList() {
      const list = $("slide-master-el-list");
      if (!list) return;
      const els = Array.isArray(deck[0]?.masterElements) ? deck[0].masterElements : [];
      if (selectedMasterIdx >= els.length) selectedMasterIdx = els.length - 1;
      list.replaceChildren(...els.map((el, i) => {
        const li = document.createElement("li");
        li.dataset.index = String(i);
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", String(i === selectedMasterIdx));
        li.textContent = (el.kind === "shape" ? "도형" : el.kind === "image" ? "그림" : "텍스트") + ": " + (el.text || el.alt || el.id);
        return li;
      }));
      const delBtn = $("btn-slide-master-del");
      if (delBtn) delBtn.disabled = selectedMasterIdx < 0 || selectedMasterIdx >= els.length;
    }

    function removeMasterElement() {
      const els = Array.isArray(deck[0]?.masterElements) ? deck[0].masterElements : [];
      if (selectedMasterIdx < 0 || selectedMasterIdx >= els.length) return;
      pushUndoSnapshot(false);
      const next = els.filter((_, idx) => idx !== selectedMasterIdx);
      for (const s of deck) {
        if (next.length > 0) s.masterElements = next.map((e) => structuredClone(e));
        else delete s.masterElements;
      }
      selectedMasterIdx = Math.min(selectedMasterIdx, next.length - 1);
      renderMasterList();
      getPanels().renderSlideDeck(getActiveSlideIndex());
      noteActivity();
    }

    let openedMasterFields = null;

    function parseSizeField(id, fallback) {
      const raw = String(kit.val(id) ?? "").trim();
      if (!raw) return fallback;
      const n = Number(raw);
      return Number.isFinite(n) ? n : fallback;
    }

    function readMasterDialogFields() {
      const fallbackTitle = openedMasterFields?.titleSizePt ?? 44;
      const fallbackBody = openedMasterFields?.bodySizePt ?? 28;
      return {
        titleSizePt: parseSizeField("slide-master-title-sz", fallbackTitle),
        titleColor: hex6(kit.val("slide-master-title-color"), openedMasterFields?.titleColor ?? ""),
        bodySizePt: parseSizeField("slide-master-body-sz", fallbackBody),
        bodyColor: hex6(kit.val("slide-master-body-color"), openedMasterFields?.bodyColor ?? ""),
      };
    }

    function sameMasterFields(a, b) {
      if (!a && !b) return true;
      if (!a || !b) return false;
      return a.titleSizePt === b.titleSizePt
        && (a.titleColor || "") === (b.titleColor || "")
        && a.bodySizePt === b.bodySizePt
        && (a.bodyColor || "") === (b.bodyColor || "");
    }

    function syncMasterDialogFields() {
      const md = deck[0]?.masterDefaults || { titleSizePt: 44, titleColor: "", bodySizePt: 28, bodyColor: "" };
      kit.setVal("slide-master-title-sz", String(md.titleSizePt ?? 44));
      kit.setVal("slide-master-title-color", "#" + hex6(md.titleColor, "111827").toLowerCase());
      kit.setVal("slide-master-body-sz", String(md.bodySizePt ?? 28));
      kit.setVal("slide-master-body-color", "#" + hex6(md.bodyColor, "1F2937").toLowerCase());
      openedMasterFields = null;
      openedMasterFields = readMasterDialogFields();
      renderMasterList();
    }

    function addMasterElement(kind) {
      const cur = Array.isArray(deck[0]?.masterElements) ? deck[0].masterElements : [];
      if (cur.length >= MAX_MASTER_ELEMENTS) return kit.note("slide-layout-status", "마스터 개체는 최대 32개까지 추가할 수 있습니다.");
      const label = String(kit.val("slide-master-el-text") || "").trim() || (kind === "shape" ? "마스터 도형" : "마스터 머리글");
      const el = kind === "shape"
        ? { id: "m-sh-" + (cur.length + 1), kind: "shape", x: 24, y: 492, w: 180, h: 32, shapeType: "roundRect", text: label, fill: "2563EB", stroke: "1D4ED8", strokeWidthPt: 1, color: "FFFFFF", fontSizePt: 12, bold: true, italic: false, underline: false, align: "center" }
        : { id: "m-tb-" + (cur.length + 1), kind: "textbox", x: 24, y: 12, w: 240, h: 28, text: label, fontSizePt: 12, bold: true, italic: false, underline: false, align: "left", color: "64748B", fill: "" };
      pushUndoSnapshot(false);
      const next = [...cur, el];
      for (const s of deck) s.masterElements = next.map((e) => structuredClone(e));
      selectedMasterIdx = next.length - 1;
      renderMasterList();
      getPanels().renderSlideDeck(getActiveSlideIndex());
      noteActivity();
    }

    function applyMasterDefaults(options = {}) {
      const fields = readMasterDialogFields();
      const prevOpened = openedMasterFields;
      openedMasterFields = null;
      if (prevOpened && sameMasterFields(prevOpened, fields)) return false;
      const md = normalizeMasterDefaults(fields);
      if (!deck.some((s) => !sameMasterFields(s.masterDefaults || null, md))) return false;
      if (options.recordUndo !== false) pushUndoSnapshot(false);
      for (const s of deck) {
        if (md) s.masterDefaults = structuredClone(md);
        else delete s.masterDefaults;
      }
      getPanels().renderSlideDeck(getActiveSlideIndex());
      noteActivity();
      return true;
    }

    function openMediaOpts(targetEl) {
      const el = targetEl || canvas.getSelectedElement();
      if (!el || el.kind !== "image" || !el.mediaId) return say("미디어 개체를 먼저 선택하세요");
      mediaTargetId = el.id;
      const o = el.mediaOpts || { autoPlay: false, loop: false, volumePct: 80, hideDuringShow: false, trimStartMs: 0 };
      kit.note("slide-media-opts-status", "");
      kit.setChecked("slide-media-autoplay", Boolean(o.autoPlay));
      kit.setChecked("slide-media-loop", Boolean(o.loop));
      kit.setChecked("slide-media-hide", Boolean(o.hideDuringShow));
      kit.setVal("slide-media-vol", String(o.volumePct ?? 80));
      kit.setVal("slide-media-trim-st", String(round2((o.trimStartMs || 0) / 1000)));
      kit.setVal("slide-media-trim-end", o.trimEndMs !== undefined ? String(round2(o.trimEndMs / 1000)) : "");
      kit.openDialog("slide-media-opts-dialog");
      $("btn-slide-media-opts-ok")?.focus?.();
    }

    function applyMediaOpts() {
      const id = mediaTargetId;
      mediaTargetId = null;
      const stSec = Math.max(0, Number(kit.val("slide-media-trim-st")) || 0);
      const endRaw = kit.val("slide-media-trim-end").trim();
      const endSec = endRaw === "" ? undefined : Math.max(0, Number(endRaw) || 0);
      if (endSec !== undefined && endSec < stSec) {
        mediaTargetId = id;
        return kit.note("slide-media-opts-status", "종료 시간은 시작 시간보다 크거나 같아야 합니다.");
      }
      kit.closeDialog("slide-media-opts-dialog");
      if (!id) return;
      const opts = normalizeMediaOpts({
        autoPlay: kit.checked("slide-media-autoplay"),
        loop: kit.checked("slide-media-loop"),
        hideDuringShow: kit.checked("slide-media-hide"),
        volumePct: Number(kit.val("slide-media-vol")),
        trimStartMs: Math.round(stSec * 1000),
        trimEndMs: endSec !== undefined ? Math.round(endSec * 1000) : undefined,
      });
      canvas.updateElement(id, { mediaOpts: opts || undefined });
      say("미디어 재생 옵션 적용 완료");
    }

    function editSelectedObject() {
      const el = canvas.getSelectedElement();
      if (!el) return say("개체를 먼저 선택하세요");
      const dialogs = canvas.dialogs;
      if (el.kind === "chart") dialogs?.openChartDialog?.(el);
      else if (el.kind === "shape") dialogs?.openShapeDialog?.(el);
      else if (el.kind === "table") dialogs?.openTableDialog?.(el);
      else if (el.kind === "image" && el.mediaId) openMediaOpts(el);
      else if (el.kind === "image") dialogs?.openImageDialog?.(el);
      else return host.__EASYOFFICE_SLIDE_RUN_ACT__?.("format-shape");
      return true;
    }

    function run(act) {
      if (act === "media-opts") { openMediaOpts(); return true; }
      if (act === "edit-object") { editSelectedObject(); return true; }
      return false;
    }

    function bind() {
      kit.bindColors(["slide-master-title-color", "slide-master-body-color"]);
      $("btn-slide-master-add-text")?.addEventListener("click", () => addMasterElement("textbox"));
      $("btn-slide-master-add-shape")?.addEventListener("click", () => addMasterElement("shape"));
      $("btn-slide-master-del")?.addEventListener("click", removeMasterElement);
      $("slide-master-el-list")?.addEventListener("click", (ev) => {
        const li = ev.target?.closest?.("li[data-index]");
        if (!li) return;
        selectedMasterIdx = Number(li.dataset.index);
        renderMasterList();
      });
      canvas.syncMasterDialogFields = syncMasterDialogFields;
      canvas.applyMasterDefaults = applyMasterDefaults;
      $("btn-slide-media-opts-ok")?.addEventListener("click", applyMediaOpts);
      $("slide-media-opts-dialog")?.querySelectorAll?.("[data-dialog-close]").forEach((b) => b.addEventListener("click", () => kit.closeDialog("slide-media-opts-dialog")));
    }

    return { bind, run, syncMasterDialogFields, openMediaOpts, editSelectedObject, closeAll: () => kit.closeDialog("slide-media-opts-dialog") };
  }

  function wireParityPayload(payload) {
    if (!payload || typeof payload !== "object") return payload;
    const images = Array.isArray(payload.images) ? payload.images : (payload.images = []);
    const byData = new Map(images.map((e) => [e.dataBase64, e.id]));
    const refOf = (_imageId, mime, dataBase64) => {
      if (byData.has(dataBase64)) return byData.get(dataBase64);
      const id = "img-" + (images.length + 1);
      images.push({ id, mime, dataBase64 });
      byData.set(dataBase64, id);
      return id;
    };
    const wireEl = (el) => {
      if (!el || typeof el !== "object") return;
      if (el.fillExt?.kind === "picture") {
        const w = wireFillExt(el.fillExt, refOf);
        if (w) el.fillExt = w;
        else delete el.fillExt;
      }
      if (el.wordArt?.fill?.kind === "picture") {
        const w = wireFillExt(el.wordArt.fill, refOf);
        if (w) el.wordArt.fill = w;
        else delete el.wordArt.fill;
      }
    };
    for (const s of payload.slides || []) for (const el of s?.elements || []) wireEl(el);
    if (Array.isArray(payload.masterElements)) {
      const utils = host.__EASYOFFICE_SHEET_UTILS__;
      payload.masterElements = payload.masterElements.slice(0, MAX_MASTER_ELEMENTS).map((raw) => {
        const el = structuredClone(raw);
        if (el.kind === "image" && el.imageId) {
          const data = utils?.getDocImage?.(el.imageId)?.base64;
          if (!data) return null;
          el.imageRef = refOf(el.imageId, el.mime === "image/jpeg" ? "image/jpeg" : "image/png", data);
          delete el.imageId;
          delete el.mime;
          delete el.data;
        }
        wireEl(el);
        return el;
      }).filter(Boolean);
    }
    return payload;
  }

  function hydrateParityDeck(res, slides) {
    const slideExt = host.__EASYOFFICE_SLIDE_EXT__;
    const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
    if (!slideExt || !codec) return slides;
    const picTable = slideExt.registerPictures(res?.images, codec.parseImageHeader, 32 * 1024 * 1024);
    (res?.slides || []).forEach((rawSlide, si) => {
      const slide = slides[si];
      if (!slide) return;
      for (const rawEl of Array.isArray(rawSlide?.elements) ? rawSlide.elements : []) {
        const el = (slide.elements || []).find((x) => x.id === String(rawEl?.id || "").trim().slice(0, 64));
        if (!el) continue;
        if (rawEl?.fillExt?.kind === "picture" && typeof rawEl.fillExt.imageRef === "string") {
          const f = normalizeFillExt(rawEl.fillExt, picTable);
          if (f) el.fillExt = f;
        }
        if (rawEl?.wordArt?.fill?.kind === "picture" && typeof rawEl.wordArt.fill.imageRef === "string") {
          const f = normalizeFillExt(rawEl.wordArt.fill, picTable);
          if (f) el.wordArt = { ...(el.wordArt || {}), fill: f };
        }
      }
    });
    if (Array.isArray(res?.masterElements) && res.masterElements.length > 0 && slides.length > 0) {
      const aspect = slides[0].aspect || "16:9";
      const orient = slides[0].orientation || "landscape";
      const resolved = [];
      res.masterElements.slice(0, MAX_MASTER_ELEMENTS).forEach((raw, idx) => {
        const norm = codec.normalizeSlideElement(slideExt.resolvePictureRef(raw, picTable), aspect, "m-" + (idx + 1), orient);
        if (!norm) return;
        if (raw?.fillExt?.kind === "picture" && typeof raw.fillExt.imageRef === "string") {
          const f = normalizeFillExt(raw.fillExt, picTable);
          if (f) norm.fillExt = f;
        }
        resolved.push(norm);
      });
      for (const s of slides) {
        if (resolved.length > 0) s.masterElements = resolved.map((e) => structuredClone(e));
        else delete s.masterElements;
      }
    }
    return slides;
  }

  const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  if (codec) {
    const serialize = codec.serializeDeckPayload, hydrateDeck = codec.hydrateDecodedDeck;
    codec.serializeDeckPayload = (deck, document, extractText) => wireParityPayload(serialize(deck, document, extractText));
    codec.hydrateDecodedDeck = (res, createEmpty) => hydrateParityDeck(res, hydrateDeck(res, createEmpty));
  }

  host.__EASYOFFICE_SLIDE_PARITY__ = {
    FONT_PRESETS, SOUND_LABELS, MAX_MASTER_ELEMENTS, MAX_LEVEL,
    normalizeFontScheme, normalizeMasterDefaults, normalizeFillExt, wireFillExt, fillExtCss,
    normalizeParagraphs, normalizeMediaOpts, normalizeSound, normalizeBulletLevels,
    elementToParagraphs, applyRunPatchToElement, applyParaPatchToElement, runsInRange, paintRichParagraphs, paintMasterLayer, playAnimSound,
  };
  host.__EASYOFFICE_CREATE_SLIDE_PARITY__ = createSlideParity;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
