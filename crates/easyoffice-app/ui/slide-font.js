(function (host) {
  "use strict";

  // 서식 > 글꼴 of the slide editor (PD-398): the word processor's 글꼴 dialog (`doc-font-dialog.js`, 한글 글꼴, 영어 글꼴,
  // 글꼴 스타일, 크기, 글꼴 색, 밑줄) opened on the selected text boxes and shapes. The dialog works on a "runs" object with
  // `getState()` (what the selection has, `"mixed"` where the objects differ) and `applyPatch(patch)` (only what the user
  // changed); this file is that object for slide objects. A slide text object has one run, so the font, the size, the color,
  // bold, italic and underline of the whole object are the properties (`font`, `eastFont`, `fontSizePt`, `color`, `bold`,
  // `italic`, `underline`). The effects, the 고급 tab and the underline styles other than 한 줄 stay off (`limited`).
  const TEXT_KINDS = new Set(["textbox", "shape"]);
  const MIXED = "mixed";
  const HALF_PT = 2;
  const DEFAULT_COLOR = { textbox: "1F2937", shape: "FFFFFF" };

  // The value all of `els` share for `read`, or MIXED.
  const shared = (els, read) => {
    const first = read(els[0]);
    return els.every((e) => read(e) === first) ? first : MIXED;
  };

  // What `getState()` hands the dialog for the selected objects.
  function stateOf(els, codec) {
    const color = (e) => codec.normalizeHex6(e.color, DEFAULT_COLOR[e.kind] || "1F2937");
    return {
      font: shared(els, (e) => e.font || ""),
      eastfont: shared(els, (e) => e.eastFont || ""),
      bold: shared(els, (e) => Boolean(e.bold)),
      italic: shared(els, (e) => Boolean(e.italic)),
      underline: shared(els, (e) => Boolean(e.underline)),
      size: shared(els, (e) => Math.round((e.fontSizePt || 18) * HALF_PT)),
      color: shared(els, color),
    };
  }

  // The element patch of one dialog patch (`null` clears a property).
  function elementPatch(patch) {
    const out = {};
    if ("font" in patch) out.font = patch.font || "";
    if ("eastfont" in patch) out.eastFont = patch.eastfont || "";
    if ("bold" in patch) out.bold = patch.bold === true;
    if ("italic" in patch) out.italic = patch.italic === true;
    if ("underline" in patch) out.underline = patch.underline === true;
    if (Number.isInteger(patch.size)) out.fontSizePt = patch.size / HALF_PT;
    if ("color" in patch) out.color = patch.color || "";
    return out;
  }

  function createSlideFont(deps, canvas) {
    const { document, pushUndoSnapshot } = deps;
    const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;

    function selectedTexts() {
      const ids = canvas.getSelectedIds();
      return canvas.getElements().filter((e) => ids.includes(e.id) && TEXT_KINDS.has(e.kind));
    }

    function captureSelectionRange(el) {
      if (Array.isArray(el._eoRunSelection) && el._eoRunSelection.length === 2 && el._eoRunSelection[1] > el._eoRunSelection[0]) {
        return el._eoRunSelection;
      }
      try {
        const sel = host.getSelection?.();
        if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null;
        const card = document.querySelector(`.slide-el[data-element-id="${el.id}"]`);
        const box = card?.querySelector(".slide-el-textbox, .slide-el-shape-text");
        if (!box || !box.contains?.(sel.anchorNode)) return null;
        const text = String(el.text ?? "");
        const picked = String(sel.toString() || "");
        const at = picked ? text.indexOf(picked) : -1;
        return at >= 0 && picked.length < text.length ? [at, at + picked.length] : null;
      } catch {
        return null;
      }
    }

    // The other text commands (대/소문자 바꾸기, 모든 서식 지우기, PD-445) take the selected text the same way.
    canvas.selectionRangeOf = captureSelectionRange;

    function openDialog() {
      const els = selectedTexts();
      const fb = document.getElementById("status-command-feedback");
      if (els.length === 0) {
        if (fb) fb.textContent = "텍스트 상자나 도형을 먼저 선택하세요";
        return;
      }
      const range = els.length === 1 ? captureSelectionRange(els[0]) : null;
      const runs = {
        getState: () => stateOf(els, codec),
        applyPatch: (patch) => {
          pushUndoSnapshot(false);
          const parity = host.__EASYOFFICE_SLIDE_PARITY__;
          els.forEach((el) => {
            const own = elementPatch(patch);
            // "자동" is the default color of the kind.
            if (own.color === "") own.color = DEFAULT_COLOR[el.kind];
            if (range && parity?.applyRunPatchToElement) {
              const rich = parity.applyRunPatchToElement(el, own, range[0], range[1]);
              if (rich) {
                delete el._eoRunSelection;
                canvas.updateElement(el.id, rich, { recordUndo: false });
                return;
              }
            }
            canvas.updateElement(el.id, own, { recordUndo: false });
          });
          return { changed: true };
        },
      };
      host.__EASYOFFICE_DOC_FONT_DIALOG__.open(runs, document, { limited: true });
    }

    // ---- 글꼴 크기 크게·작게, 취소선, 문자 간격 (PD-443) --------------------------------------------------------------------

    const say = (text) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = text;
    };

    // Applies one change to the selected text objects, as one undo step: to the selected text of a single object (`runPatch` on the
    // runs it covers), else to every selected object whole (`elPatch(el)` on the object, and `runPatch` on every run of one that has
    // runs). `elPatch` and `runPatch` hand back the same keys; the size of a run patch may be a function of the size the run has.
    function formatSelection(label, elPatch, runPatch) {
      const els = selectedTexts();
      if (els.length === 0) return say("텍스트 상자나 도형을 먼저 선택하세요");
      const parity = host.__EASYOFFICE_SLIDE_PARITY__;
      const range = els.length === 1 ? captureSelectionRange(els[0]) : null;
      pushUndoSnapshot(false);
      for (const el of els) {
        const part = range && parity?.applyRunPatchToElement ? parity.applyRunPatchToElement(el, runPatch, range[0], range[1]) : null;
        if (part) {
          delete el._eoRunSelection;
          canvas.updateElement(el.id, part, { recordUndo: false });
          continue;
        }
        const patch = elPatch(el);
        const runs = Array.isArray(el.paragraphs) && el.paragraphs.length > 0 ? parity?.applyRunPatchToElement?.(el, runPatch, 0, String(el.text ?? "").length) : null;
        canvas.updateElement(el.id, { ...patch, ...runs }, { recordUndo: false });
      }
      return say(label);
    }

    // The runs a command looks at to tell what the selection has now: the selected text of one object, else every object.
    function runsOfSelection(els) {
      const parity = host.__EASYOFFICE_SLIDE_PARITY__;
      const range = els.length === 1 ? captureSelectionRange(els[0]) : null;
      return els.flatMap((el) => (parity?.runsInRange?.(el, range?.[0] ?? null, range?.[1] ?? null) ?? []).map((r) => ({ el, run: r })));
    }

    function stepFontSize(dir) {
      const { stepSize } = host.__EASYOFFICE_SLIDE_FONT_STEPS__;
      const els = selectedTexts();
      if (els.length === 0) return say("텍스트 상자나 도형을 먼저 선택하세요");
      const size = (el) => el.fontSizePt || 18;
      const next = els.length === 1 && captureSelectionRange(els[0]) ? null : els.map((el) => stepSize(size(el), dir));
      if (next && next.every((n, i) => n === size(els[i]))) return say(dir > 0 ? "더 키울 수 없습니다" : "더 줄일 수 없습니다");
      return formatSelection("글꼴 크기 " + (dir > 0 ? "크게" : "작게"), (el) => ({ fontSizePt: stepSize(size(el), dir) }), { fontSizePt: (now) => stepSize(now, dir) });
    }

    // 취소선 turns on unless everything selected has it already.
    function toggleStrike() {
      const els = selectedTexts();
      if (els.length === 0) return say("텍스트 상자나 도형을 먼저 선택하세요");
      const on = !runsOfSelection(els).every(({ el, run }) => (run.strike ?? el.strike) === true);
      return formatSelection("취소선: " + (on ? "켬" : "끔"), () => ({ strike: on }), { strike: on });
    }

    function setSpacing(cpt) {
      const spc = Math.round(cpt);
      return formatSelection("문자 간격: " + (spc / 100) + "pt", () => ({ spc }), { spc });
    }

    // 문자 간격 > 기타 간격…: the 간격 (표준·넓게·좁게) and 값 (pt) boxes of the font dialog's 고급 tab, in a dialog of their own.
    const DIALOG = "slide-spacing-dialog";
    const TWIPS_TO_CPT = 5; // a twip is a twentieth of a point, `spc` a hundredth
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__?.(document);
    const fontDialog = () => host.__EASYOFFICE_DOC_FONT_DIALOG__;

    function openSpacingDialog() {
      const els = selectedTexts();
      if (els.length === 0 || !kit) return say("텍스트 상자나 도형을 먼저 선택하세요");
      const first = runsOfSelection(els).map(({ el, run }) => run.spc ?? el.spc ?? 0);
      const shown = fontDialog().spacingShown(first.every((v) => v === first[0]) ? Math.round((first[0] ?? 0) / TWIPS_TO_CPT) : 0);
      kit.note("slide-spacing-status", "");
      kit.setSelect("slide-spacing-kind", shown.kind);
      kit.setVal("slide-spacing-value", shown.value);
      kit.openDialog(DIALOG);
      document.getElementById("btn-slide-spacing-ok")?.focus?.();
    }

    function applySpacingDialog() {
      const twips = fontDialog().spacingTwips(kit.val("slide-spacing-kind"), kit.val("slide-spacing-value"));
      if (twips === null) return kit.note("slide-spacing-status", "값이 범위를 벗어났습니다");
      kit.closeDialog(DIALOG);
      setSpacing(twips * TWIPS_TO_CPT);
    }

    const ACTS = {
      "font-dialog": openDialog,
      "font-grow": () => stepFontSize(1),
      "font-shrink": () => stepFontSize(-1),
      "font-strike": toggleStrike,
      "char-spacing-dialog": openSpacingDialog,
    };

    // `char-spacing:<preset>` sets one of the 문자 간격 presets (`slide-font-steps.js`).
    const SPACING_PREFIX = "char-spacing:";

    function run(act) {
      const presets = host.__EASYOFFICE_SLIDE_FONT_STEPS__.SPACING_PRESETS;
      const preset = act.startsWith(SPACING_PREFIX) ? act.slice(SPACING_PREFIX.length) : "";
      if (Object.hasOwn(ACTS, act)) ACTS[act]();
      else if (Object.hasOwn(presets, preset)) setSpacing(presets[preset]);
      else return false;
      return true;
    }

    function bind() {
      document.getElementById("btn-slide-spacing-ok")?.addEventListener("click", applySpacingDialog);
      document.getElementById(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit?.closeDialog(DIALOG)));
    }

    return {
      run, bind, openDialog,
      closeAll: () => { document.getElementById("doc-font-dialog")?.close?.(); kit?.closeDialog(DIALOG); },
    };
  }

  host.__EASYOFFICE_CREATE_SLIDE_FONT__ = createSlideFont;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
