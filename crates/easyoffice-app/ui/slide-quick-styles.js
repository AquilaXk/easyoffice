// 홈 ▸ 그리기 ▸ 빠른 스타일 (PD-467): theme-driven shape & textbox quick styles gallery.
// Computes 42 presets (7 theme palette slots x 6 style families) from the active deck's
// colorScheme (`slide-colors.js`) and applies fill, outline, text color, gradient, and shadow
// in one undo step so both PPTX and ODP roundtrip without custom extensions.

(function (host) {
  "use strict";

  const DIALOG = "slide-quick-styles-dialog";
  const STYLE_KINDS = new Set(["textbox", "shape"]);
  const SLOT_SPECS = Object.freeze([
    { slot: 0, label: "어두운 색 1" },
    { slot: 4, label: "강조 1" },
    { slot: 5, label: "강조 2" },
    { slot: 6, label: "강조 3" },
    { slot: 7, label: "강조 4" },
    { slot: 8, label: "강조 5" },
    { slot: 9, label: "강조 6" },
  ]);
  const FAMILIES = Object.freeze([
    { id: "outline", label: "색 윤곽선" },
    { id: "fill", label: "색 채우기" },
    { id: "light", label: "연한 채우기" },
    { id: "subtle", label: "미세한 효과" },
    { id: "moderate", label: "보통 효과" },
    { id: "intense", label: "강한 효과" },
  ]);

  function normalizeHex(raw, fallback) {
    const clean = String(raw ?? "").trim().replace(/^#/, "");
    return /^[0-9A-Fa-f]{6}$/.test(clean) ? clean.toUpperCase() : fallback;
  }

  // Linear sRGB blend toward white (factor 0..1) or black (shadeHex).
  function blendHex(hex, target, ratio) {
    const c = parseInt(normalizeHex(hex, "000000"), 16);
    const r = Math.round(((c >> 16) & 255) + (target - ((c >> 16) & 255)) * ratio);
    const g = Math.round(((c >> 8) & 255) + (target - ((c >> 8) & 255)) * ratio);
    const b = Math.round((c & 255) + (target - (c & 255)) * ratio);
    const pack = (Math.max(0, Math.min(255, r)) << 16) | (Math.max(0, Math.min(255, g)) << 8) | Math.max(0, Math.min(255, b));
    return pack.toString(16).toUpperCase().padStart(6, "0");
  }

  const tintHex = (hex, ratio) => blendHex(hex, 255, ratio);
  const shadeHex = (hex, ratio) => blendHex(hex, 0, ratio);

  function buildPresets(rawColors) {
    const fallback = host.__EASYOFFICE_SLIDE_COLORS_MATH__?.SCHEMES?.[0]?.colors || [
      "000000", "FFFFFF", "1C1F2E", "EEF0F6", "4F5BD5", "7A5AF8", "2E9E6B", "D98E04", "C2410C", "0E7490", "2563EB", "7C3AED",
    ];
    const colors = Array.isArray(rawColors) && rawColors.length >= 10 ? rawColors : fallback;
    const dk1 = normalizeHex(colors[0], "000000");
    const lt1 = normalizeHex(colors[1], "FFFFFF");
    const out = [];
    for (const fam of FAMILIES) {
      for (const spec of SLOT_SPECS) {
        const base = normalizeHex(colors[spec.slot], "4F5BD5");
        const dark = shadeHex(base, 0.25);
        const light = tintHex(base, 0.8);
        const midLight = tintHex(base, 0.35);
        const id = fam.id + ":" + spec.slot;
        const label = fam.label + " - " + spec.label;
        if (fam.id === "outline") {
          out.push({ id, family: fam.id, label, fill: lt1, stroke: base, strokeWidthPt: 1.5, color: base, fillExt: null, shadow: null });
        } else if (fam.id === "fill") {
          out.push({ id, family: fam.id, label, fill: base, stroke: base, strokeWidthPt: 1, color: lt1, fillExt: null, shadow: null });
        } else if (fam.id === "light") {
          out.push({ id, family: fam.id, label, fill: light, stroke: base, strokeWidthPt: 1, color: dk1, fillExt: null, shadow: null });
        } else if (fam.id === "subtle") {
          out.push({
            id, family: fam.id, label, fill: tintHex(base, 0.65), stroke: base, strokeWidthPt: 1.25, color: dk1,
            fillExt: null, shadow: { color: "000000", alphaPct: 20, blurPt: 3, distPt: 2, angleDeg: 90 },
          });
        } else if (fam.id === "moderate") {
          out.push({
            id, family: fam.id, label, fill: base, stroke: dark, strokeWidthPt: 1.5, color: lt1,
            fillExt: null, shadow: { color: "000000", alphaPct: 28, blurPt: 5, distPt: 3, angleDeg: 90 },
          });
        } else {
          out.push({
            id, family: fam.id, label, fill: base, stroke: dark, strokeWidthPt: 1.5, color: lt1,
            fillExt: { kind: "gradient", from: midLight, to: dark, angleDeg: 90 },
            shadow: { color: "000000", alphaPct: 35, blurPt: 7, distPt: 4, angleDeg: 90 },
          });
        }
      }
    }
    return out;
  }

  function applyPresetToElement(el, preset) {
    if (!el || !preset || !STYLE_KINDS.has(el.kind)) return false;
    el.fill = preset.fill;
    el.color = preset.color;
    delete el.dash;
    if (Array.isArray(el.paragraphs)) {
      for (const para of el.paragraphs) {
        if (!Array.isArray(para?.runs)) continue;
        for (const run of para.runs) {
          if (run && "color" in run) delete run.color;
        }
      }
    }
    if (el.kind === "shape") {
      el.stroke = preset.stroke;
      el.strokeWidthPt = preset.strokeWidthPt;
      delete el.outline;
    } else {
      el.outline = { color: preset.stroke, widthPt: preset.strokeWidthPt };
    }
    if (preset.fillExt) el.fillExt = { ...preset.fillExt };
    else delete el.fillExt;
    if (preset.shadow) el.shadow = { ...preset.shadow };
    else delete el.shadow;
    return true;
  }

  function createSlideQuickStyles(deps, canvas) {
    const { document, slideDeckState: deck } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const say = (msg) => { const fb = $("status-command-feedback"); if (fb) fb.textContent = msg; };
    const selectedTargets = () => canvas.getElements().filter((e) => canvas.getSelectedIds().includes(e.id) && STYLE_KINDS.has(e.kind));
    let activePresets = [];

    function renderPreview(preset) {
      const box = $("slide-qs-preview");
      if (!box) return;
      if (!preset) { box.replaceChildren(); return; }
      const chips = [
        ["채우기", preset.fillExt?.kind === "gradient" ? preset.fillExt.from : preset.fill],
        ["윤곽선", preset.stroke],
        ["글자 색", preset.color],
      ];
      box.replaceChildren(...chips.map(([title, hex]) => {
        const chip = document.createElement("span");
        chip.className = "dialog-swatch-chip";
        chip.style.setProperty("--dialog-swatch", "#" + hex);
        chip.title = title + " #" + hex;
        return chip;
      }));
      const status = $("slide-qs-status");
      if (status) status.textContent = preset.label + (preset.shadow ? " · 그림자" : "");
    }

    function refreshPresetList() {
      const cat = kit.val("slide-qs-category") || "all";
      const all = buildPresets(deck[0]?.colorScheme?.colors);
      activePresets = cat === "all" ? all : all.filter((p) => p.family === cat);
      const sel = $("slide-qs-preset");
      if (sel) {
        sel.replaceChildren(...activePresets.map((p) => {
          const opt = document.createElement("option");
          opt.value = p.id;
          opt.textContent = p.label;
          return opt;
        }));
      }
      if (activePresets.length > 0) kit.setSelect("slide-qs-preset", activePresets[0].id);
      renderPreview(activePresets[0] || null);
    }

    function open() {
      if (selectedTargets().length === 0) {
        say("도형 또는 텍스트 상자를 먼저 선택");
        return;
      }
      kit.fillOptions("slide-qs-category", [["all", "전체"], ...FAMILIES.map((f) => [f.id, f.label])]);
      kit.setSelect("slide-qs-category", "all");
      refreshPresetList();
      kit.openDialog(DIALOG);
      $("btn-slide-qs-ok")?.focus?.();
    }

    function apply() {
      const id = kit.val("slide-qs-preset");
      const preset = activePresets.find((p) => p.id === id);
      const targets = selectedTargets();
      kit.closeDialog(DIALOG);
      if (!preset || targets.length === 0) return;
      canvas.mutateWithUndo(() => {
        let changed = false;
        for (const el of targets) changed = applyPresetToElement(el, preset) || changed;
        return changed;
      });
      say("빠른 스타일: " + preset.label);
    }

    function run(act) {
      if (act !== "quick-styles") return false;
      open();
      return true;
    }

    function bind() {
      $("slide-qs-category")?.addEventListener("change", refreshPresetList);
      $("slide-qs-preset")?.addEventListener("change", () => {
        const preset = activePresets.find((p) => p.id === kit.val("slide-qs-preset"));
        renderPreview(preset || null);
      });
      $("btn-slide-qs-ok")?.addEventListener("click", apply);
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit.closeDialog(DIALOG)));
    }

    return { bind, run, closeAll: () => kit.closeDialog(DIALOG) };
  }

  host.__EASYOFFICE_SLIDE_QUICK_STYLES__ = { FAMILIES, SLOT_SPECS, tintHex, shadeHex, buildPresets, applyPresetToElement };
  host.__EASYOFFICE_CREATE_SLIDE_QUICK_STYLES__ = createSlideQuickStyles;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
