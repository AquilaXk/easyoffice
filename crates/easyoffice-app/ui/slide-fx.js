// Clean-room PresentationML/DrawingML element effects (`ECMA-376-1` §§20.1, 21.1, `PD-394` / `PD-415`):
// rotation in degrees, shadow blur/distance in pt, line spacing/paragraph gaps, and 1/1000% crop rects.

(function (host) {
  "use strict";

  // Element effects of the slide canvas (PD-394): rotation, flips, outline dash and line, shadow and
  // paragraph format. They live on the element object itself (`rot`, `flipH`, `flipV`, `dash`,
  // `outline`, `shadow`, `para`), matching the canonical wire and file model names. This module
  // normalizes them, paints them onto an element's DOM and builds the text of a formatted paragraph list.
  const DASHES = new Set(["solid", "dash", "dot"]);
  const NUMBER_STYLES = Object.freeze({
    arabicPeriod: "1.", arabicParenR: "1)", alphaUcPeriod: "A.", alphaLcPeriod: "a.", romanUcPeriod: "I.",
  });
  const BULLET_CHARS = Object.freeze(["•", "–", "■", "○", "✓"]);
  const LINE_FACTOR = 1.2;
  const MIN_LINE_PCT = 50;
  const MAX_LINE_PCT = 500;
  const MAX_SPACE_PT = 200;
  const MAX_SHADOW_PT = 100;
  const MAX_FACE_CHARS = 64;
  const MAX_NAME_CHARS = 64;
  // 텍스트 방향 (`a:bodyPr@vert`) and 텍스트 맞춤 (`@anchor`) of PD-449 by their CSS: the writing mode of the text, and where the
  // text sits in the block direction of the box (top is the start side of the lines, so it follows a vertical text too).
  const TEXT_DIR_WRITING = Object.freeze({
    rotate90: { writingMode: "vertical-rl" },
    rotate270: { writingMode: "vertical-rl", transform: "rotate(180deg)" },
    stacked: { writingMode: "vertical-rl", textOrientation: "upright" },
  });
  // The jumps of an action on the wire (`SlideJump::to_wire`): next, previous, first, last, or `slide:N` counted from 1 (up to 2,000 slides).
  const ACTION_WIRE = /^(?:next|previous|first|last|slide:(?:[1-9]\d{0,2}|1\d{3}|2000))$/;
  const TEXT_ANCHOR_ALIGN =Object.freeze({ top: "start", middle: "center", bottom: "end" });
  // 열 추가 또는 제거 (PD-465): the file engine's limits of `a:bodyPr@numCol` and `@spcCol`, the count and the gap in hundredths of a point.
  const MAX_TEXT_COLUMNS = 16;
  const MAX_COLUMN_SPACING_CPT = 20000;
  const MAX_SPACING_CPT = 400000; // `spc` of `ST_TextPoint`, hundredths of a point either way (PD-443)
  const FX_KINDS = new Set(["textbox", "shape", "image"]);
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const round2 = (v) => Math.round(v * 100) / 100;

  function hex6(raw, fallback) {
    const clean = String(raw ?? "").trim().replace(/^#/, "");
    if (/^[0-9A-Fa-f]{6}$/.test(clean)) return clean.toUpperCase();
    if (/^[0-9A-Fa-f]{3}$/.test(clean)) return (clean[0] + clean[0] + clean[1] + clean[1] + clean[2] + clean[2]).toUpperCase();
    return fallback;
  }

  const finite = (v, fallback) => (Number.isFinite(Number(v)) && v !== null && v !== "" ? Number(v) : fallback);

  function normalizeBullet(raw) {
    if (raw?.kind === "char" && typeof raw.char === "string" && [...raw.char].length === 1 && !/\s/.test(raw.char)) {
      return { kind: "char", char: raw.char };
    }
    if (raw?.kind === "number") {
      return { kind: "number", style: Object.hasOwn(NUMBER_STYLES, raw.style) ? raw.style : "arabicPeriod" };
    }
    return null;
  }

  function normalizePara(raw) {
    if (!raw || typeof raw !== "object") return null;
    const out = {};
    if (raw.justify === true) out.justify = true;
    const bullet = normalizeBullet(raw.bullet);
    if (bullet) out.bullet = bullet;
    const pct = finite(raw.lineSpacingPct, null);
    if (pct !== null && Math.round(pct) !== 100) out.lineSpacingPct = Math.round(clamp(pct, MIN_LINE_PCT, MAX_LINE_PCT));
    for (const key of ["spaceBeforePt", "spaceAfterPt"]) {
      const v = finite(raw[key], null);
      if (v !== null && v > 0) out[key] = round2(clamp(v, 0, MAX_SPACE_PT));
    }
    return Object.keys(out).length > 0 ? out : null;
  }

  function normalizeShadow(raw) {
    if (!raw || typeof raw !== "object") return null;
    return {
      color: hex6(raw.color, "000000"),
      alphaPct: Math.round(clamp(finite(raw.alphaPct, 40), 0, 100)),
      blurPt: round2(clamp(finite(raw.blurPt, 4), 0, MAX_SHADOW_PT)),
      distPt: round2(clamp(finite(raw.distPt, 3), 0, MAX_SHADOW_PT)),
      angleDeg: round2(((finite(raw.angleDeg, 45) % 360) + 360) % 360),
    };
  }

  // The effect properties of `raw` that apply to an element of `kind`; tables and charts take none.
  function normalize(raw, kind) {
    const out = {};
    if (!raw) return out;
    // The name the selection pane shows and whether the object is hidden (PD-445) belong to every kind.
    const name = cleanObjectName(raw.name);
    if (name) out.name = name;
    if (typeof raw.alt === "string") {
      const cleanAlt = host.__EASYOFFICE_A11Y_CORE__?.cleanAltText || host.__EASYOFFICE_SAVE_PAYLOAD_TABLE__?.cleanAltText;
      const alt = cleanAlt ? cleanAlt(raw.alt) : raw.alt.replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim().slice(0, 1024);
      if (alt) out.alt = alt;
    }
    if (raw.hidden === true) out.hidden = true;
    // 동작 (PD-455): what a click on the object and the pointer over it do in the show, for every kind of object.
    for (const key of ["actionClick", "actionHover"]) if (typeof raw[key] === "string" && ACTION_WIRE.test(raw[key])) out[key] = raw[key];
    if (!FX_KINDS.has(kind)) return out;
    const rot = round2(((finite(raw.rot, 0) % 360) + 360) % 360);
    if (rot > 0 && rot < 360) out.rot = rot;
    if (raw.flipH === true) out.flipH = true;
    if (raw.flipV === true) out.flipV = true;
    if (DASHES.has(raw.dash) && raw.dash !== "solid") out.dash = raw.dash;
    if (kind !== "shape" && raw.outline && typeof raw.outline === "object") {
      out.outline = { color: hex6(raw.outline.color, "000000"), widthPt: round2(clamp(finite(raw.outline.widthPt, 0.75), 0, 24)) };
    }
    const shadow = normalizeShadow(raw.shadow);
    if (shadow) out.shadow = shadow;
    const crop = kind === "image" ? normalizeCrop(raw.crop) : null;
    if (crop) out.crop = crop;
    // A picture padded by its file (a negative `a:srcRect` side) keeps that rect as it is unless it is cut in the editor.
    const pad = kind === "image" && !crop ? normalizeSrcPad(raw.srcPad) : null;
    if (pad) out.srcPad = pad;
    // The clip a picture plays (PD-404): its id in the media registry of `slide-media.js`.
    const clip = kind === "image" ? host.__EASYOFFICE_SLIDE_MEDIA__?.clipOf(raw.mediaId) : null;
    if (clip) { out.mediaId = clip.id; out.mediaKind = clip.kind; }
    const parity = host.__EASYOFFICE_SLIDE_PARITY__;
    if (kind === "image") {
      const mopts = parity?.normalizeMediaOpts?.(raw.mediaOpts);
      if (mopts) out.mediaOpts = mopts;
    }
    // WordArt of a text (PD-408) and the equation of a text box.
    const art = kind !== "image" ? host.__EASYOFFICE_SLIDE_WORDART__?.normalize(raw.wordArt) : null;
    if (art) out.wordArt = art;
    const math = kind === "textbox" ? host.__EASYOFFICE_SLIDE_MATH__?.normalize(raw.math) : null;
    if (math) out.math = math;
    if (kind !== "image") {
      const fillExt = parity?.normalizeFillExt?.(raw.fillExt);
      if (fillExt) out.fillExt = fillExt;
      const paras = parity?.normalizeParagraphs?.(raw.paragraphs);
      if (paras) out.paragraphs = paras;
      const para = normalizePara(raw.para);
      if (para) out.para = para;
      // Typefaces of the text (PD-398): the Latin face and the East Asian one, as `a:latin` and `a:ea`.
      for (const key of ["font", "eastFont"]) {
        const face = normalizeFace(raw[key]);
        if (face) out[key] = face;
      }
      // Strikethrough and character spacing of the text (PD-443): `strike="sngStrike"` and `spc` in hundredths of a point.
      if (raw.strike === true) out.strike = true;
      if (Number.isInteger(raw.spc) && raw.spc !== 0 && Math.abs(raw.spc) <= MAX_SPACING_CPT) out.spc = raw.spc;
      // The direction and the vertical place of the text (PD-449); a name outside the lists is dropped (horizontal, default place).
      if (Object.hasOwn(TEXT_DIR_WRITING, raw.textDir)) out.textDir = raw.textDir;
      if (Object.hasOwn(TEXT_ANCHOR_ALIGN, raw.textAnchor)) out.textAnchor = raw.textAnchor;
      const cols = normalizeTextCols(raw.textCols);
      if (cols) out.textCols = cols;
    }
    return out;
  }

  // The columns of the text (PD-465): two to 16, with a gap of whole hundredths of a point up to 200 pt. A value that does not fit is one column.
  function normalizeTextCols(raw) {
    if (!raw || typeof raw !== "object") return null;
    const { count, spacingCpt = 0 } = raw;
    const fits = Number.isInteger(count) && count >= 2 && count <= MAX_TEXT_COLUMNS && Number.isInteger(spacingCpt) && spacingCpt >= 0 && spacingCpt <= MAX_COLUMN_SPACING_CPT;
    return fits ? { count, spacingCpt } : null;
  }

  // A typeface name: one line of at most 64 characters, no control characters (C0 and C1, as the file engine's `clean_face`
  // drops them) and no markup characters.
  function normalizeFace(raw) {
    const face = String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f<>"&]/g, "").trim();
    const cps = [...face];
    return cps.length > 0 ? cps.slice(0, MAX_FACE_CHARS).join("") : "";
  }

  // An object name: one line of at most 64 characters, no control characters (the file engine's `clean_name`).
  function cleanObjectName(raw) {
    const text = String(raw ?? "").replace(/[\u0000-\u001f\u007f-\u009f]/g, "").trim();
    return [...text].slice(0, MAX_NAME_CHARS).join("");
  }

  const FX_KEYS = ["name", "alt", "hidden", "rot","flipH", "flipV", "dash", "outline", "shadow", "para", "font", "eastFont", "crop", "srcPad", "mediaId", "mediaKind", "mediaOpts", "wordArt", "math", "fillExt", "paragraphs", "strike", "spc", "textDir", "textAnchor", "textCols", "actionClick", "actionHover"];

  // 그림 자르기 (PD-402): the part of each side of a picture that is cut away, in whole thousandths of a percent (`a:srcRect`, the
  // unit and limits of the document window's picture crop: each side up to 99000, and at least 1% left across and down). A value
  // that does not fit is no crop.
  const MAX_CROP_SIDE = 99000;
  function normalizeCrop(raw) {
    if (!raw || typeof raw !== "object") return null;
    const crop = {};
    for (const side of ["left", "top", "right", "bottom"]) {
      const v = raw[side] === undefined ? 0 : raw[side];
      if (!Number.isInteger(v) || v < 0 || v > MAX_CROP_SIDE) return null;
      crop[side] = v;
    }
    if (crop.left + crop.right > MAX_CROP_SIDE || crop.top + crop.bottom > MAX_CROP_SIDE) return null;
    return crop.left + crop.top + crop.right + crop.bottom > 0 ? crop : null;
  }

  // `[l, t, r, b]` of a padded `a:srcRect` (some side negative, none past -1000000, the cut sides leaving 1%), or null.
  function normalizeSrcPad(raw) {
    if (!Array.isArray(raw) || raw.length !== 4 || !raw.every((v) => Number.isInteger(v) && v >= -1000000 && v <= MAX_CROP_SIDE)) return null;
    const [l, t, r, b] = raw;
    return raw.some((v) => v < 0) && l + r <= MAX_CROP_SIDE && t + b <= MAX_CROP_SIDE ? [l, t, r, b] : null;
  }

  // The picture inside its frame: drawn at the size of the whole image and shifted, the frame cuts the rest away.
  function cropImage(img, crop) {
    const kx = 1 - (crop.left + crop.right) / 100000;
    const ky = 1 - (crop.top + crop.bottom) / 100000;
    Object.assign(img.style, {
      position: "absolute", maxWidth: "none", maxHeight: "none", objectFit: "fill",
      width: round2(100 / kx) + "%", height: round2(100 / ky) + "%",
      left: round2((-crop.left / 100000 / kx) * 100) + "%", top: round2((-crop.top / 100000 / ky) * 100) + "%",
    });
  }

  // Removes the effect properties of an element, so a merge can bring back only the ones it still has.
  function clear(el) {
    for (const key of FX_KEYS) delete el[key];
  }

  // The element with only its normalized effect properties replaced.
  function withFx(el, raw) {
    if (!el) return el;
    clear(el);
    return Object.assign(el, normalize(raw, el.kind));
  }

  function markerFor(bullet, index) {
    if (bullet.kind === "char") return bullet.char;
    const n = index + 1;
    const letters = (k) => {
      let s = "";
      for (let v = k; v > 0; v = Math.floor((v - 1) / 26)) s = String.fromCharCode(97 + ((v - 1) % 26)) + s;
      return s;
    };
    const roman = (k) => {
      const table = [[1000, "M"], [900, "CM"], [500, "D"], [400, "CD"], [100, "C"], [90, "XC"], [50, "L"], [40, "XL"], [10, "X"], [9, "IX"], [5, "V"], [4, "IV"], [1, "I"]];
      let s = "", v = k;
      for (const [value, sym] of table) while (v >= value) { s += sym; v -= value; }
      return s;
    };
    switch (bullet.style) {
      case "arabicParenR": return n + ")";
      case "alphaUcPeriod": return letters(n).toUpperCase() + ".";
      case "alphaLcPeriod": return letters(n) + ".";
      case "romanUcPeriod": return roman(n) + ".";
      default: return n + ".";
    }
  }

  // Text of an element: plain, or one block per paragraph when it has a bullet, line spacing or spacing.
  function paintText(document, node, el) {
    // An equation is drawn as MathML (PD-408); one that cannot be drawn shows its linear text.
    if (el.math && host.__EASYOFFICE_SLIDE_MATH__?.paint(document, node, el)) return;
    if (Array.isArray(el.paragraphs) && el.paragraphs.length > 0 && host.__EASYOFFICE_SLIDE_PARITY__?.paintRichParagraphs?.(document, node, el, markerFor)) return;
    const para = el.para;
    const text = String(el.text ?? "");
    node.style.lineHeight = "";
    if (!para) {
      node.textContent = text;
      return;
    }
    if (para.justify) node.style.textAlign = "justify";
    if (!para.bullet && !para.lineSpacingPct && !para.spaceBeforePt && !para.spaceAfterPt) {
      node.textContent = text;
      return;
    }
    const size = el.fontSizePt || 18;
    const wrap = document.createElement("div");
    wrap.className = "slide-paras";
    if (para.lineSpacingPct) wrap.style.lineHeight = String(round2((para.lineSpacingPct / 100) * LINE_FACTOR));
    text.split("\n").forEach((line, i) => {
      const p = document.createElement("div");
      p.className = "slide-para" + (para.bullet ? " has-bullet" : "");
      if (para.spaceBeforePt && i > 0) p.style.marginTop = round2(para.spaceBeforePt / size) + "em";
      if (para.spaceAfterPt) p.style.marginBottom = round2(para.spaceAfterPt / size) + "em";
      if (para.bullet) {
        const mark = document.createElement("span");
        mark.className = "slide-bullet";
        mark.textContent = markerFor(para.bullet, i);
        p.appendChild(mark);
      }
      p.appendChild(document.createTextNode(line));
      wrap.appendChild(p);
    });
    node.replaceChildren(wrap);
  }

  // Editing works on the plain text; the formatted blocks come back when the box loses focus.
  function beginTextEdit(node, el, onDone) {
    if (!node.querySelector?.(".slide-paras")) return;
    node.textContent = String(el.text ?? "");
    node.addEventListener("blur", () => onDone?.(), { once: true });
  }

  function dropShadow(shadow, stage) {
    const rad = (shadow.angleDeg * Math.PI) / 180;
    const unit = (pt) => round2((pt / stage.w) * 100) + "cqw";
    const r = parseInt(shadow.color.slice(0, 2), 16), g = parseInt(shadow.color.slice(2, 4), 16), b = parseInt(shadow.color.slice(4, 6), 16);
    return `drop-shadow(${unit(shadow.distPt * Math.cos(rad))} ${unit(shadow.distPt * Math.sin(rad))} ${unit(shadow.blurPt)} rgba(${r}, ${g}, ${b}, ${shadow.alphaPct / 100}))`;
  }

  // The line of a text and the line-through together: what a text box or shape shows for its underline and strikethrough.
  const decorationOf = (underline, strike) => [underline ? "underline" : "", strike ? "line-through" : ""].filter(Boolean).join(" ");

  // The strikethrough and the spacing of the whole text box or shape (PD-443). A text with its own runs paints them per run
  // (`paintRichParagraphs`), since a line a box draws cannot be taken off one of its runs. The spacing is in `em` of the text size, so it
  // follows the size the stage is drawn at.
  function paintCharFormat(card, el) {
    const node = card.querySelector(".slide-el-textbox, .slide-el-shape-text");
    if (!node || (Array.isArray(el.paragraphs) && el.paragraphs.length > 0)) return;
    if (el.strike) node.style.textDecoration = decorationOf(el.underline, true);
    if (el.spc) node.style.letterSpacing = round2(el.spc / 100 / (el.fontSizePt || 18)) + "em";
  }

  // The direction and the vertical place of the text of a text box or shape (PD-449). A box that has neither keeps its own look; one
  // that has either is laid out as a grid whose rows pack at the place (`align-content`), so a text with several paragraphs moves as one.
  // A box with columns (PD-465) is a multi-column block instead: the text fills one column to the height of the box, then the next
  // (`column-fill: auto`), the gap is in `cqw` like the other stage lengths, and the place of the text in the box height is not kept.
  function paintTextBody(card, el, stage) {
    const node = card.querySelector(".slide-el-textbox, .slide-el-shape-text");
    if (!node) return;
    if (el.textCols) {
      Object.assign(node.style, {
        display: "block", columnCount: String(el.textCols.count), columnFill: "auto",
        columnGap: round2((el.textCols.spacingCpt / 100 / stage.w) * 100) + "cqw", ...TEXT_DIR_WRITING[el.textDir],
      });
      return;
    }
    if (!el.textDir && !el.textAnchor) return;
    const anchor = el.textAnchor ?? (el.kind === "shape" ? "middle" : "top");
    Object.assign(node.style, { display: "grid", gridAutoRows: "max-content", alignContent: TEXT_ANCHOR_ALIGN[anchor], ...TEXT_DIR_WRITING[el.textDir] });
  }

  // Rotation, flips, shadow and outline of a freshly built element card; an interactive card also gets
  // the rotation handle.
  function applyDom(document, card, el, stage, interactive) {
    // A hidden object (selection pane, PD-445) is in the model but not on the stage, in the show, in a thumbnail or in print.
    if (el.hidden) {
      card.hidden = true;
      card.style.display = "none";
    }
    card.style.transform = el.rot ? `rotate(${el.rot}deg)` : "";
    card.style.fontFamily = [el.font, el.eastFont].filter(Boolean).map((f) => `"${f}"`).join(", ");
    card.style.filter = el.shadow ? dropShadow(el.shadow, stage) : "";
    paintCharFormat(card, el);
    paintTextBody(card, el, stage);
    if (el.fillExt) {
      const bg = host.__EASYOFFICE_SLIDE_PARITY__?.fillExtCss?.(el.fillExt);
      if (bg) {
        const target = card.querySelector(".slide-el-textbox") || card;
        target.style.background = bg;
        const shapeSvg = card.querySelector(".slide-el-shape-svg path, .slide-el-shape-svg rect, .slide-el-shape-svg ellipse, .slide-el-shape-svg polygon");
        if (shapeSvg) shapeSvg.setAttribute("fill", "transparent");
      }
    }
    const mirror = [el.flipH ? "scaleX(-1)" : "", el.flipV ? "scaleY(-1)" : ""].filter(Boolean).join(" ");
    const body = card.querySelector(".slide-el-shape-svg, .slide-el-image");
    if (body && mirror) body.style.transform = mirror;
    if (el.outline && el.outline.widthPt > 0) {
      const ring = document.createElement("div");
      ring.className = "slide-el-outline";
      ring.style.borderWidth = round2((el.outline.widthPt / stage.w) * 100) + "cqw";
      ring.style.borderStyle = el.dash === "dash" ? "dashed" : el.dash === "dot" ? "dotted" : "solid";
      ring.style.borderColor = "#" + el.outline.color;
      card.appendChild(ring);
    }
    host.__EASYOFFICE_SLIDE_WORDART__?.decorate(document, card, el, stage);
    if (interactive) {
      const handle = document.createElement("span");
      handle.className = "slide-el-rotate";
      handle.setAttribute("aria-hidden", "true");
      card.appendChild(handle);
    }
  }

  host.__EASYOFFICE_SLIDE_FX__ = {
    BULLET_CHARS, NUMBER_STYLES, MAX_CROP_SIDE, MAX_TEXT_COLUMNS, MAX_COLUMN_SPACING_CPT, ACTION_WIRE, cleanObjectName, normalize, normalizeCrop, normalizeSrcPad, cropImage, clear, withFx, paintText, beginTextEdit, applyDom, markerFor, hex6, decorationOf,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
