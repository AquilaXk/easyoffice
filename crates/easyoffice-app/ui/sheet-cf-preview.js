// Conditional formatting rule swatch renderer (ECMA-376 §18.3.1.10 / §18.3.1.16):
// builds declarative preview descriptors and DOM swatches for data bars, linear color scales,
// icon sets, and formatted sample text ("123") using CSS custom properties.
(function (host) {
  "use strict";

  const SAMPLES = 5;
  const SAMPLE_TEXT = "123";
  const HEX_LUT = "0123456789abcdef";

  function hexToRgbInt(hex) {
    return parseInt(hex.slice(1, 7), 16);
  }

  function lerpHex(fromInt, toInt, ratio) {
    const r0 = (fromInt >> 16) & 0xff;
    const g0 = (fromInt >> 8) & 0xff;
    const b0 = fromInt & 0xff;
    const r = Math.round(r0 + (((toInt >> 16) & 0xff) - r0) * ratio);
    const g = Math.round(g0 + (((toInt >> 8) & 0xff) - g0) * ratio);
    const b = Math.round(b0 + ((toInt & 0xff) - b0) * ratio);
    return (
      "#" +
      HEX_LUT[r >> 4] + HEX_LUT[r & 15] +
      HEX_LUT[g >> 4] + HEX_LUT[g & 15] +
      HEX_LUT[b >> 4] + HEX_LUT[b & 15]
    );
  }

  function colorAt(colors, t) {
    if (colors.length === 1) return colors[0];
    const at = Math.min(Math.max(t, 0), 1) * (colors.length - 1);
    const lo = Math.min(Math.floor(at), colors.length - 2);
    return lerpHex(hexToRgbInt(colors[lo]), hexToRgbInt(colors[lo + 1]), at - lo);
  }

  const isValidColor = (c) => /^#[0-9a-f]{6}$/i.test(c || "");

  function previewOf(rule, iconSets) {
    switch (rule?.t) {
      case "bar":
        return { kind: "bar", neg: rule.neg ?? "#ff0000", pos: rule.pos || "#638ec6", gradient: rule.grad !== false };
      case "scale": {
        const stops = (rule.stops || []).map((s) => s.c).filter(isValidColor);
        if (stops.length === 0) return null;
        const colors = new Array(SAMPLES);
        for (let i = 0; i < SAMPLES; i += 1) {
          colors[i] = colorAt(stops, i / (SAMPLES - 1));
        }
        return { kind: "scale", colors };
      }
      case "icons": {
        const icons = iconSets[rule.set];
        return icons ? { kind: "icons", icons: icons.slice().reverse() } : null;
      }
      case undefined:
        return null;
      default:
        return { kind: "style", text: SAMPLE_TEXT, bg: rule.bg || "", fg: rule.fg || "", flags: rule.fl || 0, ...(rule.bd ? { bd: rule.bd } : {}) };
    }
  }

  function span(document, className) {
    const el = document.createElement("span");
    el.className = className;
    return el;
  }

  function half(document, color, gradient, towardEnd, borderColor) {
    const el = span(document, "cfp-seg");
    el.style.setProperty("--cfp-color", color);
    if (gradient) el.dataset.gradient = towardEnd ? "end" : "start";
    if (borderColor) {
      el.dataset.barBorder = "true";
      el.style.setProperty("--cfp-border", borderColor);
    }
    return el;
  }

  function paintEdges(el, border) {
    const look = host.__EASYOFFICE_SHEET_LOOK__;
    for (const [side] of [["t"], ["r"], ["b"], ["l"]]) {
      const css = look?.edgeCss(border?.[side]);
      if (!css) continue;
      const color = css.color === "#000000" ? "var(--color-text)" : css.color;
      el.style.setProperty("--cfp-b" + side, `${css.width} ${css.style} ${color}`);
    }
  }

  function paint(el, rule, iconSets, maskOf) {
    const document = el.ownerDocument;
    el.replaceChildren();
    delete el.dataset.rtl;
    const look = previewOf(rule, iconSets);
    el.dataset.kind = look?.kind || "";
    if (!look) return;
    if (look.kind === "bar") {
      const rtl = rule?.dir === "rightToLeft";
      const hasBorder = Boolean(rule?.bdOn);
      const bpos = hasBorder ? rule.bpos || look.pos : "";
      const bneg = hasBorder ? rule.bneg || look.neg : "";
      if (rtl) el.dataset.rtl = "true";
      if (look.neg !== "") el.appendChild(half(document, look.neg, look.gradient, rtl, bneg));
      el.appendChild(half(document, look.pos, look.gradient, !rtl, bpos));
    } else if (look.kind === "scale") {
      for (const color of look.colors) {
        const seg = span(document, "cfp-seg");
        seg.style.setProperty("--cfp-color", color);
        el.appendChild(seg);
      }
    } else if (look.kind === "icons") {
      for (const [shape, color] of look.icons) {
        const icon = span(document, "cfp-icon");
        icon.style.setProperty("--cfp-icon-mask", maskOf(shape));
        icon.style.setProperty("--cfp-color", color);
        el.appendChild(icon);
      }
    } else {
      const text = span(document, "cfp-text");
      text.textContent = look.text;
      if (look.bg) text.style.setProperty("--cfp-bg", look.bg);
      if (look.fg) text.style.setProperty("--cfp-fg", look.fg);
      paintEdges(text, look.bd);
      for (const [name, bit] of [["bold", 1], ["italic", 2], ["underline", 4], ["strike", 8]]) {
        if (look.flags & bit) text.classList.add("cfp-" + name);
      }
      el.appendChild(text);
    }
  }

  host.__EASYOFFICE_SHEET_CF_PREVIEW__ = { previewOf, paint };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
