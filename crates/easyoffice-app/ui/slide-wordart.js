// Clean-room DrawingML text effects and preset warp styling (`ECMA-376-1` §§20.1.8, 21.1.2,
// `presetTextWarpDefinitions.xml`, `PD-408` / `PD-415`): text outline width, shadow, glow and reflection.

(function (host) {
  "use strict";

  // WordArt of the slide editor (PD-408): 삽입 > WordArt (a gallery of styles that makes a text box), and 서식 > 텍스트 효과 (the
  // warp, the outline, the shadow, the reflection and the glow of the text of a text box or shape). The effects sit on the element as
  // `wordArt`, the name of the wire form; the text fill is the element's text color. The text is drawn by this module: the outline,
  // shadow, glow and reflection with the text properties of the page (`-webkit-text-stroke`, `text-shadow`, `-webkit-box-reflect`) and
  // a warp as an SVG of the text set along the curves of the preset (`slide-textwarp.js`, kept above the real text, which stays in
  // the box so the text can still be edited). The gallery styles, validated limits (`TextEffects::validate`), and DOM decorators follow
  // DrawingML effect rules and `tokens.css` theme accents.
  const MAX_ADJ = 21600000;
  const MAX_OUTLINE_PT = 24;
  const MAX_SHADOW_PT = 100;
  const MAX_GLOW_PT = 150;
  const MAX_REFLECTION_DIST_PT = 100;
  const DIALOG = "slide-wa-dialog";
  const GALLERY = "slide-wa-gallery";
  const TEXT_KINDS = new Set(["textbox", "shape"]);
  const PLAIN = "textPlain";
  const SAMPLE_TEXT = "여기에 텍스트 입력";
  const GLOW_LAYERS = 3;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const round2 = (v) => Math.round(v * 100) / 100;
  const finite = (v, fallback) => (v !== null && v !== "" && Number.isFinite(Number(v)) ? Number(v) : fallback);

  // The names of the warp presets as the dialog lists them, in the order of the gallery.
  const WARP_LABELS = Object.freeze({
    textPlain: "변환 없음", textStop: "정지", textTriangle: "삼각형", textTriangleInverted: "역삼각형", textChevron: "갈매기형 수장",
    textChevronInverted: "역갈매기형 수장", textRingInside: "링: 안쪽", textRingOutside: "링: 바깥쪽", textArchUp: "아치: 위로",
    textArchDown: "아치: 아래로", textCircle: "원", textButton: "단추", textArchUpPour: "아치 위로: 채우기", textArchDownPour: "아치 아래로: 채우기",
    textCirclePour: "원: 채우기", textButtonPour: "단추: 채우기", textCurveUp: "곡선: 위로", textCurveDown: "곡선: 아래로",
    textCanUp: "원통: 위로", textCanDown: "원통: 아래로", textWave1: "물결 1", textWave2: "물결 2", textDoubleWave1: "이중 물결 1",
    textWave4: "물결 4", textInflate: "부풀리기", textDeflate: "수축", textInflateBottom: "아래쪽 부풀리기", textDeflateBottom: "아래쪽 수축",
    textInflateTop: "위쪽 부풀리기", textDeflateTop: "위쪽 수축", textDeflateInflate: "수축 후 부풀리기",
    textDeflateInflateDeflate: "수축 부풀리기 수축", textFadeRight: "오른쪽으로 페이드", textFadeLeft: "왼쪽으로 페이드",
    textFadeUp: "위로 페이드", textFadeDown: "아래로 페이드", textSlantUp: "위로 기울이기", textSlantDown: "아래로 기울이기",
    textCascadeUp: "위로 계단", textCascadeDown: "아래로 계단",
  });

  // The styles of the gallery: the text color and the effects each sets (`fill` is the element's text color).
  const SHADOW = { color: "000000", alphaPct: 40, blurPt: 4, distPt: 3, angleDeg: 45 };
  const STYLES = Object.freeze([
    { name: "채우기: 검정, 그림자", fill: "000000", shadow: SHADOW },
    { name: "채우기: 파랑, 그림자", fill: "4472C4", shadow: SHADOW },
    { name: "채우기: 주황, 그림자", fill: "ED7D31", shadow: SHADOW },
    { name: "채우기: 금색, 그림자", fill: "FFC000", shadow: SHADOW },
    { name: "채우기: 녹색, 그림자", fill: "70AD47", shadow: SHADOW },
    { name: "채우기: 흰색, 윤곽선: 파랑", fill: "FFFFFF", outline: { color: "4472C4", widthPt: 1.5 } },
    { name: "채우기: 흰색, 윤곽선: 주황", fill: "FFFFFF", outline: { color: "ED7D31", widthPt: 1.5 } },
    { name: "채우기: 파랑, 윤곽선: 흰색", fill: "4472C4", outline: { color: "FFFFFF", widthPt: 1 }, shadow: SHADOW },
    { name: "채우기: 검정, 윤곽선: 검정", fill: "000000", outline: { color: "000000", widthPt: 0.75 } },
    { name: "채우기 없음: 파랑 윤곽선", fill: "FFFFFF", outline: { color: "4472C4", widthPt: 2 } },
    { name: "채우기: 파랑, 반사", fill: "4472C4", reflection: { alphaPct: 50, sizePct: 55, distPt: 0 } },
    { name: "채우기: 검정, 반사", fill: "000000", reflection: { alphaPct: 50, sizePct: 55, distPt: 0 } },
    { name: "채우기: 금색, 네온", fill: "FFC000", glow: { color: "FFC000", radiusPt: 8, alphaPct: 60 } },
    { name: "채우기: 파랑, 네온", fill: "4472C4", glow: { color: "5B9BD5", radiusPt: 8, alphaPct: 60 } },
    { name: "채우기: 흰색, 네온: 파랑", fill: "FFFFFF", glow: { color: "2563EB", radiusPt: 10, alphaPct: 70 } },
  ]);

  const hex6 = (raw, fallback) => host.__EASYOFFICE_SLIDE_FX__.hex6(raw, fallback);

  // The wire form of `raw.wordArt`: a known warp with its adjust values inside the bound, an outline, a shadow, a reflection and a
  // glow within their limits. Null when nothing is left (a text without effects has no `wordArt`).
  function normalize(raw) {
    if (!raw || typeof raw !== "object") return null;
    const out = {};
    const preset = raw.warp?.preset;
    if (typeof preset === "string" && Object.hasOwn(WARP_LABELS, preset) && preset !== PLAIN) {
      const adj = {};
      for (const key of ["adj", "adj1", "adj2"]) {
        const v = raw.warp.adj?.[key];
        if (Number.isInteger(v) && Math.abs(v) <= MAX_ADJ) adj[key] = v;
      }
      out.warp = { preset, adj };
    }
    if (raw.outline && typeof raw.outline === "object") {
      out.outline = { color: hex6(raw.outline.color, "000000"), widthPt: round2(clamp(finite(raw.outline.widthPt, 0.75), 0, MAX_OUTLINE_PT)) };
    }
    if (raw.shadow && typeof raw.shadow === "object") {
      out.shadow = {
        color: hex6(raw.shadow.color, "000000"), alphaPct: Math.round(clamp(finite(raw.shadow.alphaPct, 40), 0, 100)),
        blurPt: round2(clamp(finite(raw.shadow.blurPt, 4), 0, MAX_SHADOW_PT)), distPt: round2(clamp(finite(raw.shadow.distPt, 3), 0, MAX_SHADOW_PT)),
        angleDeg: round2(((finite(raw.shadow.angleDeg, 45) % 360) + 360) % 360),
      };
    }
    if (raw.reflection && typeof raw.reflection === "object") {
      out.reflection = {
        alphaPct: Math.round(clamp(finite(raw.reflection.alphaPct, 50), 0, 100)), sizePct: Math.round(clamp(finite(raw.reflection.sizePct, 55), 0, 100)),
        distPt: round2(clamp(finite(raw.reflection.distPt, 0), 0, MAX_REFLECTION_DIST_PT)),
      };
    }
    if (raw.glow && typeof raw.glow === "object") {
      out.glow = { color: hex6(raw.glow.color, "000000"), radiusPt: round2(clamp(finite(raw.glow.radiusPt, 8), 0, MAX_GLOW_PT)), alphaPct: Math.round(clamp(finite(raw.glow.alphaPct, 60), 0, 100)) };
    }
    const fill = host.__EASYOFFICE_SLIDE_PARITY__?.normalizeFillExt?.(raw.fill);
    if (fill) out.fill = fill;
    const extPt = finite(raw.extrusionPt, 0);
    if (extPt > 0) out.extrusionPt = round2(clamp(extPt, 0, 144));
    return Object.keys(out).length > 0 ? out : null;
  }

  const rgba = (hex, alphaPct) => `rgba(${parseInt(hex.slice(0, 2), 16)}, ${parseInt(hex.slice(2, 4), 16)}, ${parseInt(hex.slice(4, 6), 16)}, ${alphaPct / 100})`;

  // The effects of `art` as CSS: the lengths are container units of the stage, as the shadow of the card's own (`slide-fx.js`).
  function cssOf(art, stage) {
    const unit = (pt) => round2((pt / stage.w) * 100) + "cqw";
    const css = {};
    if (art.outline) css.stroke = `${unit(art.outline.widthPt)} #${art.outline.color}`;
    const layers = [];
    if (art.shadow) {
      const rad = (art.shadow.angleDeg * Math.PI) / 180;
      layers.push(`${unit(art.shadow.distPt * Math.cos(rad))} ${unit(art.shadow.distPt * Math.sin(rad))} ${unit(art.shadow.blurPt)} ${rgba(art.shadow.color, art.shadow.alphaPct)}`);
    }
    if (art.glow) for (let i = 0; i < GLOW_LAYERS; i += 1) layers.push(`0 0 ${unit(art.glow.radiusPt)} ${rgba(art.glow.color, art.glow.alphaPct)}`);
    css.shadow = layers.join(", ");
    if (art.reflection) css.reflect = `below ${unit(art.reflection.distPt)} linear-gradient(transparent ${100 - art.reflection.sizePct}%, rgba(255, 255, 255, ${art.reflection.alphaPct / 100}))`;
    return css;
  }

  // Draws the effects of `el.wordArt` onto its card (the card is built by `slide-canvas.js`; `slide-fx.js` calls this last).
  function decorate(document, card, el, stage) {
    const art = el?.wordArt;
    const node = art && TEXT_KINDS.has(el.kind) ? card.querySelector(".slide-el-textbox, .slide-el-shape-text") : null;
    if (!node) return;
    const css = cssOf(art, stage);
    const warp = art.warp ? host.__EASYOFFICE_SLIDE_TEXTWARP__?.build(document, {
      preset: art.warp.preset, adj: art.warp.adj, w: el.w, h: el.h, text: el.text, fontPt: el.fontSizePt || 18, fill: art.fill,
    }) : null;
    // The reflection is of the whole box: it falls outside the box, under the text.
    if (css.reflect) card.style.webkitBoxReflect = css.reflect;
    if (!warp) {
      if (css.stroke) node.style.webkitTextStroke = css.stroke;
      const shadows = css.shadow ? [css.shadow] : [];
      if (art.extrusionPt > 0) {
        const layers = Math.min(8, Math.max(2, Math.round(art.extrusionPt / 2)));
        for (let k = 1; k <= layers; k += 1) shadows.push(`${k}px ${k}px 0 rgba(15, 23, 42, 0.35)`);
      }
      if (shadows.length > 0) node.style.textShadow = shadows.join(", ");
      if (art.fill) {
        const bg = host.__EASYOFFICE_SLIDE_PARITY__?.fillExtCss?.(art.fill);
        if (bg) {
          node.style.background = bg;
          node.style.webkitBackgroundClip = "text";
          node.style.webkitTextFillColor = "transparent";
        }
      }
      return;
    }
    const layer = document.createElement("div");
    layer.className = "slide-warp-layer";
    layer.style.color = node.style.color || "";
    layer.style.fontFamily = "inherit";
    layer.style.fontWeight = el.bold ? "700" : "";
    layer.style.fontStyle = el.italic ? "italic" : "";
    if (art.outline) {
      warp.setAttribute("stroke", "#" + art.outline.color);
      warp.setAttribute("stroke-width", String(art.outline.widthPt));
      warp.setAttribute("paint-order", "stroke fill");
    }
    const filters = [];
    if (art.shadow) {
      const rad = (art.shadow.angleDeg * Math.PI) / 180, unit = (pt) => round2((pt / stage.w) * 100) + "cqw";
      filters.push(`drop-shadow(${unit(art.shadow.distPt * Math.cos(rad))} ${unit(art.shadow.distPt * Math.sin(rad))} ${unit(art.shadow.blurPt)} ${rgba(art.shadow.color, art.shadow.alphaPct)})`);
    }
    if (art.glow) for (let i = 0; i < GLOW_LAYERS; i += 1) filters.push(`drop-shadow(0 0 ${round2((art.glow.radiusPt / stage.w) * 100)}cqw ${rgba(art.glow.color, art.glow.alphaPct)})`);
    if (art.extrusionPt > 0) {
      const layers = Math.min(6, Math.max(2, Math.round(art.extrusionPt / 3)));
      for (let k = 1; k <= layers; k += 1) filters.push(`drop-shadow(${round2((k / stage.w) * 100)}cqw ${round2((k / stage.w) * 100)}cqw 0 rgba(15, 23, 42, 0.3))`);
    }
    layer.style.filter = filters.join(" ");
    layer.appendChild(warp);
    // The real text stays in the box for editing, hidden while the warped drawing is shown (see `content.css`).
    node.style.setProperty("--slide-warp-text-color", node.style.color || "inherit");
    card.classList.add("is-warped");
    card.appendChild(layer);
  }

  const sampleStyle = (style) => ({
    wordArt: normalize({ outline: style.outline, shadow: style.shadow, reflection: style.reflection, glow: style.glow }),
    color: style.fill,
  });

  function createSlideWordArt(deps, canvas) {
    const { document, pushUndoSnapshot } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => {
      const fb = $("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const num = (id, fallback) => (kit.val(id) !== "" && Number.isFinite(Number(kit.val(id))) ? Number(kit.val(id)) : fallback);
    const hex = (id, fallback) => hex6(kit.val(id), fallback);
    const target = () => {
      const el = canvas.getSelectedElement();
      return el && TEXT_KINDS.has(el.kind) ? el : null;
    };

    // ---- 삽입 > WordArt -----------------------------------------------------------------------------

    function paintGallery() {
      const grid = $("slide-wa-grid");
      if (!grid || grid.children.length > 0) return;
      const stage = { w: 960, h: 540 };
      STYLES.forEach((style, i) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "slide-wa-style";
        button.dataset.style = String(i);
        button.title = style.name;
        button.setAttribute("aria-label", style.name);
        const sample = document.createElement("span");
        sample.className = "slide-wa-sample";
        sample.textContent = "가나다";
        sample.style.color = "#" + style.fill;
        const css = cssOf(sampleStyle(style).wordArt || {}, { w: stage.w * 6 });
        if (css.stroke) sample.style.webkitTextStroke = css.stroke;
        if (css.shadow) sample.style.textShadow = css.shadow;
        button.appendChild(sample);
        grid.appendChild(button);
      });
    }

    function insertStyled(index) {
      const style = STYLES[index];
      if (!style) return;
      kit.closeDialog(GALLERY);
      const stagger = (canvas.getElements().length % 4) * 18;
      canvas.addElement({
        kind: "textbox", x: 100 + stagger, y: 130 + stagger, w: 520, h: 100, text: SAMPLE_TEXT, fontSizePt: 40, bold: true,
        align: "center", color: style.fill, wordArt: sampleStyle(style).wordArt,
      });
      say("WordArt 삽입 완료");
    }

    // ---- 서식 > 텍스트 효과 -------------------------------------------------------------------------

    function fillWarpList() {
      const select = $("slide-wa-warp");
      if (!select || (select.options?.length ?? select.children?.length ?? 0) > 0) return;
      for (const [value, label] of Object.entries(WARP_LABELS)) {
        const option = document.createElement("option");
        option.value = value;
        option.textContent = label;
        select.appendChild(option);
      }
    }

    function open() {
      const el = target();
      if (!el) return say("텍스트 상자나 도형을 먼저 선택하세요");
      const art = el.wordArt || {};
      fillWarpList();
      kit.note("slide-wa-status", "");
      kit.setSelect("slide-wa-warp", art.warp?.preset || PLAIN);
      kit.setChecked("slide-wa-outline", Boolean(art.outline));
      kit.setVal("slide-wa-outline-color", "#" + hex6(art.outline?.color, "000000").toLowerCase());
      kit.setVal("slide-wa-outline-w", String(art.outline?.widthPt ?? 0.75));
      kit.setChecked("slide-wa-shadow", Boolean(art.shadow));
      kit.setVal("slide-wa-shadow-color", "#" + hex6(art.shadow?.color, "000000").toLowerCase());
      kit.setVal("slide-wa-shadow-alpha", String(art.shadow?.alphaPct ?? 40));
      kit.setVal("slide-wa-shadow-blur", String(art.shadow?.blurPt ?? 4));
      kit.setVal("slide-wa-shadow-angle", String(art.shadow?.angleDeg ?? 45));
      kit.setVal("slide-wa-shadow-dist", String(art.shadow?.distPt ?? 3));
      kit.setChecked("slide-wa-reflect", Boolean(art.reflection));
      kit.setVal("slide-wa-reflect-alpha", String(art.reflection?.alphaPct ?? 50));
      kit.setVal("slide-wa-reflect-size", String(art.reflection?.sizePct ?? 55));
      kit.setVal("slide-wa-reflect-dist", String(art.reflection?.distPt ?? 0));
      kit.setChecked("slide-wa-glow", Boolean(art.glow));
      kit.setVal("slide-wa-glow-color", "#" + hex6(art.glow?.color, "FFC000").toLowerCase());
      kit.setVal("slide-wa-glow-radius", String(art.glow?.radiusPt ?? 8));
      kit.setVal("slide-wa-glow-alpha", String(art.glow?.alphaPct ?? 60));
      kit.setSelect("slide-wa-fill-mode", art.fill?.kind || "solid");
      kit.setVal("slide-wa-grad-from", "#" + hex6(art.fill?.from, "2563EB").toLowerCase());
      kit.setVal("slide-wa-grad-to", "#" + hex6(art.fill?.to, "7C3AED").toLowerCase());
      kit.setVal("slide-wa-grad-angle", String(art.fill?.angleDeg ?? 90));
      kit.setVal("slide-wa-extrusion", String(art.extrusionPt ?? 0));
      kit.openDialog(DIALOG);
      $("btn-slide-wa-ok")?.focus?.();
    }

    function patchOf() {
      const preset = kit.val("slide-wa-warp");
      const fillMode = kit.val("slide-wa-fill-mode");
      const fill = fillMode === "gradient"
        ? { kind: "gradient", from: hex("slide-wa-grad-from", "2563EB"), to: hex("slide-wa-grad-to", "7C3AED"), angleDeg: num("slide-wa-grad-angle", 90) }
        : undefined;
      const raw = {
        warp: preset && preset !== PLAIN ? { preset, adj: {} } : undefined,
        outline: kit.checked("slide-wa-outline") ? { color: hex("slide-wa-outline-color", "000000"), widthPt: num("slide-wa-outline-w", 0.75) } : undefined,
        shadow: kit.checked("slide-wa-shadow") ? {
          color: hex("slide-wa-shadow-color", "000000"), alphaPct: num("slide-wa-shadow-alpha", 40), blurPt: num("slide-wa-shadow-blur", 4),
          angleDeg: num("slide-wa-shadow-angle", 45), distPt: num("slide-wa-shadow-dist", 3),
        } : undefined,
        reflection: kit.checked("slide-wa-reflect") ? { alphaPct: num("slide-wa-reflect-alpha", 50), sizePct: num("slide-wa-reflect-size", 55), distPt: num("slide-wa-reflect-dist", 0) } : undefined,
        glow: kit.checked("slide-wa-glow") ? { color: hex("slide-wa-glow-color", "FFC000"), radiusPt: num("slide-wa-glow-radius", 8), alphaPct: num("slide-wa-glow-alpha", 60) } : undefined,
        fill,
        extrusionPt: num("slide-wa-extrusion", 0),
      };
      return normalize(raw) ?? undefined;
    }

    function apply() {
      const el = target();
      kit.closeDialog(DIALOG);
      if (!el) return;
      const wordArt = patchOf();
      // The adjust values of the warp the element already has stay while its preset stays.
      if (wordArt?.warp && el.wordArt?.warp?.preset === wordArt.warp.preset) wordArt.warp.adj = { ...el.wordArt.warp.adj };
      canvas.updateElement(el.id, { wordArt });
      say("텍스트 효과 적용 완료");
    }

    const ACTS = { "insert-wordart": () => { paintGallery(); kit.openDialog(GALLERY); $("slide-wa-grid")?.firstElementChild?.focus?.(); }, "text-effects": open };

    function run(act) {
      if (!Object.hasOwn(ACTS, act)) return false;
      ACTS[act]();
      return true;
    }

    function bind() {
      kit.bindColors(["slide-wa-outline-color", "slide-wa-shadow-color", "slide-wa-glow-color", "slide-wa-grad-from", "slide-wa-grad-to"]);
      $("btn-slide-wa-ok")?.addEventListener("click", apply);
      $("slide-wa-grid")?.addEventListener("click", (ev) => {
        const button = ev.target?.closest?.(".slide-wa-style");
        if (button) insertStyled(Number(button.dataset.style));
      });
      for (const id of [DIALOG, GALLERY]) $(id)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit.closeDialog(id)));
    }

    return { bind, run, closeAll: () => [DIALOG, GALLERY].forEach((id) => kit.closeDialog(id)) };
  }

  host.__EASYOFFICE_SLIDE_WORDART__ = { normalize, decorate, cssOf, STYLES, WARP_LABELS };
  host.__EASYOFFICE_CREATE_SLIDE_WORDART__ = createSlideWordArt;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
