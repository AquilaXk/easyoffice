(function (host) {
  "use strict";

  // 홈 > 글꼴 > 대/소문자 바꾸기 of the slide editor (PD-445): 문장 대/소문자, 소문자로, 대문자로, 각 단어의 첫 글자를 대문자로,
  // 대/소문자 전환 on the selected text of one object, or on the whole text of every selected text box and shape. Only the characters
  // change; the runs of a rich text keep their formats.
  // Reuse (구현 원칙 3단계): (1) the rules are `text-case-core.js`, the word processor window's code (`doc-text-case.js`, PD-440) moved to
  // a module both windows load; (2) the selected text of an object is the font tool's (`canvas.selectionRangeOf`) and the runs of
  // an object are `slide-parity-ui.js`'s paragraphs; (3) only the walk over runs is new.
  const TEXT_KINDS = new Set(["textbox", "shape"]);
  const PREFIX = "text-case:";
  const MSG_SELECT = "텍스트 상자나 도형을 먼저 선택하세요";
  const LABELS = Object.freeze({ sentence: "문장 대/소문자", lower: "소문자로", upper: "대문자로", title: "각 단어의 첫 글자를 대문자로", toggle: "대/소문자 전환" });

  // The paragraphs of `el` with the characters of `[from, to)` (the whole text when `from` is null) changed to `mode`; null when no
  // character changes. A new paragraph starts a new sentence and a new word.
  function convertParagraphs(paras, mode, from, to, lang) {
    const core = host.__EASYOFFICE_TEXT_CASE_CORE__;
    let changed = false, cursor = 0;
    for (const para of paras) {
      const state = core.freshState();
      for (const run of para.runs) {
        const start = cursor;
        cursor += run.text.length;
        const lo = from === null ? 0 : Math.max(from - start, 0);
        const hi = from === null ? run.text.length : Math.min(to - start, run.text.length);
        if (hi <= lo) continue;
        const next = run.text.slice(0, lo) + core.convert(mode, run.text.slice(lo, hi), state, lang) + run.text.slice(hi);
        if (next !== run.text) {
          run.text = next;
          changed = true;
        }
      }
      cursor += 1; // the line break between paragraphs
    }
    return changed ? paras : null;
  }

  // The element patch that puts `el` in `mode` (on the range when it has one), or null when the text stays.
  function patchFor(el, mode, range, lang) {
    const parity = host.__EASYOFFICE_SLIDE_PARITY__;
    const rich = Array.isArray(el.paragraphs) && el.paragraphs.length > 0;
    const paras = convertParagraphs(parity.elementToParagraphs(el), mode, range ? range[0] : null, range ? range[1] : null, lang);
    if (!paras) return null;
    const text = paras.map((p) => p.runs.map((r) => r.text).join("")).join("\n");
    return rich ? { paragraphs: paras, text } : { text };
  }

  function createSlideTextCase(deps, canvas) {
    const { document, pushUndoSnapshot, noteActivity } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };

    function changeCase(mode) {
      const ids = canvas.getSelectedIds();
      const els = canvas.getElements().filter((e) => ids.includes(e.id) && TEXT_KINDS.has(e.kind));
      if (els.length === 0) return say(MSG_SELECT);
      const range = els.length === 1 ? canvas.selectionRangeOf?.(els[0]) ?? null : null;
      const lang = document.documentElement?.lang || undefined;
      const patches = els.map((el) => [el, patchFor(el, mode, range, lang)]).filter(([, p]) => p);
      if (patches.length === 0) return say("바꿀 글자가 없습니다");
      pushUndoSnapshot(false);
      for (const [el, patch] of patches) {
        delete el._eoRunSelection;
        canvas.updateElement(el.id, patch, { recordUndo: false });
      }
      noteActivity?.();
      return say("대/소문자 바꾸기: " + LABELS[mode]);
    }

    function run(act) {
      const mode = act.startsWith(PREFIX) ? act.slice(PREFIX.length) : "";
      if (!host.__EASYOFFICE_TEXT_CASE_CORE__.MODE_NAMES.includes(mode)) return false;
      changeCase(mode);
      return true;
    }

    return { run, bind() {}, closeAll() {} };
  }

  host.__EASYOFFICE_SLIDE_TEXT_CASE__ = { convertParagraphs, patchFor, LABELS };
  host.__EASYOFFICE_CREATE_SLIDE_TEXT_CASE__ = createSlideTextCase;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
