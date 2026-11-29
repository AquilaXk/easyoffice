(function (host) {
  "use strict";

  // 삽입 > 수식 of the word processor window (PD-405): a dialog with the equation input field of the MIT-licensed field library
  // MathLive 0.111.4 (`vendor/mathlive/mathlive.min.js`, the browser build as the package publishes it, pinned in `PROVENANCE.json`
  // and `THIRD_PARTY_NOTICES.md`). The page loads the script when the dialog is first opened, so a window that never inserts an
  // equation never reads its 830 KB. The field keeps the equation as LaTeX; its MathML (`convertLatexToMathMl` of the library)
  // becomes the OMML the file keeps (`doc-math-convert.js`), as `span.eo-math[data-eo-omml]`, which `doc-word-math.js` draws and the
  // save payload sends as `m:oMath`. An equation of the document is changed again through its OMML turned into LaTeX; one with an
  // element that has no LaTeX is not opened, and the document keeps it as it is. The field has no sounds, no fonts of its own
  // (the system's math font draws it), no virtual keyboard and no menu of its own. Equations go in the body only: the engine does
  // not keep one in a table cell or a text box. Reuse (구현 원칙 3단계): (1) the field library is the maintained MIT input field the
  // lead named; the converters are in `doc-math-convert.js`; (2) the dialog kit, the undo wrapper and the draw of `doc-word-math.js`
  // are reused; (3) the load, the dialog flow and the insertion are new.

  const SCRIPT = "./vendor/mathlive/mathlive.min.js";
  const MAX_EQUATIONS = 2000;
  const FIELD_ID = "doc-math-field";
  const MSG_NO_LIBRARY = "수식 입력 도구를 불러오지 못했습니다";
  const MSG_NO_EDIT = "이 수식은 편집할 수 없습니다";
  const MSG_BODY_ONLY = "수식은 본문 문단에만 넣을 수 있습니다";
  const MSG_EMPTY = "수식을 입력하세요";
  const MSG_REFUSED = "수식이 너무 크거나 변환할 수 없습니다";
  const MSG_CHANGED = "일부는 지원하지 않는 형태라 내용만 넣었습니다";

  const feedback = (document, text) => {
    const el = document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // ---- the library, loaded once

  let loading = null;
  function loadLibrary(document) {
    if (host.MathLive?.MathfieldElement) return Promise.resolve(host.MathLive);
    loading ??= new Promise((resolve, reject) => {
      const script = document.createElement("script");
      script.src = SCRIPT;
      script.onload = () => (host.MathLive?.MathfieldElement ? resolve(host.MathLive) : reject(new Error("MathLive missing")));
      script.onerror = () => reject(new Error("MathLive not loaded"));
      document.head.appendChild(script);
    }).catch((err) => {
      loading = null;
      throw err;
    });
    return loading;
  }

  // The one field of the dialog: no sounds and no fonts of the library, no virtual keyboard and no menu.
  function ensureField(document, lib) {
    let field = document.getElementById(FIELD_ID);
    if (field) return field;
    lib.MathfieldElement.fontsDirectory = null;
    lib.MathfieldElement.soundsDirectory = null;
    field = new lib.MathfieldElement();
    field.id = FIELD_ID;
    field.setAttribute("math-virtual-keyboard-policy", "manual");
    field.setAttribute("aria-label", "수식");
    // The menu can be emptied only once the field is mounted (the library says so when it is not).
    const quiet = () => {
      try {
        field.menuItems = [];
      } catch {
        // The field is not mounted yet; its `mount` event comes back here.
      }
    };
    field.addEventListener?.("mount", quiet, { once: true });
    document.getElementById("doc-math-host").appendChild(field);
    quiet();
    return field;
  }

  // ---- where an equation is

  const equationOf = (node) => (node?.nodeType === 1 ? node : node?.parentNode)?.closest?.(".eo-math") ?? null;

  // The equation the selection is on: the one selected as a whole, or the one the caret is in or touches.
  function selectedEquation(env) {
    const range = env.runs.currentRange();
    if (!range) return null;
    const { startContainer: at, startOffset: offset } = range;
    const inside = equationOf(at);
    if (inside) return inside;
    if (at.nodeType === 1) {
      const next = at.childNodes[offset];
      if (next?.classList?.contains("eo-math") && (range.collapsed || (range.endContainer === at && range.endOffset === offset + 1))) return next;
    }
    return null;
  }

  const bodyBlock = (env, range) => {
    const block = range && host.__EASYOFFICE_DOC_RUNS__.blocksInRange(env.editor, range)[0];
    const node = range?.startContainer;
    const outside = (node?.nodeType === 1 ? node : node?.parentNode)?.closest?.("table, .eo-textbox, [data-eo-hf], [data-eo-notes], [data-eo-comments]");
    return block && !outside && /^(P|H[1-6])$/.test(block.tagName) ? block : null;
  };

  // ---- the dialog

  const dialogState = { env: null, target: null, point: null, kit: null };

  async function openEquation(env, target) {
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env.document));
    const range = env.runs.currentRange();
    if (!target && !bodyBlock(env, range)) return feedback(env.document, MSG_BODY_ONLY);
    let latex = "";
    if (target) {
      latex = host.__EASYOFFICE_DOC_MATH_CONVERT__.ommlToLatex(String(target.dataset.eoOmml ?? ""));
      if (latex === null) return feedback(env.document, MSG_NO_EDIT);
    }
    let lib;
    try {
      lib = await loadLibrary(env.document);
    } catch {
      return feedback(env.document, MSG_NO_LIBRARY);
    }
    const field = ensureField(env.document, lib);
    field.value = latex;
    Object.assign(dialogState, { env, target, point: range ? { container: range.endContainer, offset: range.endOffset } : null });
    kit.note("doc-math-status", "");
    const ok = env.document.getElementById("btn-doc-math-ok");
    if (ok) ok.textContent = target ? "확인" : "삽입(I)";
    kit.openDialog("doc-math-dialog");
    field.focus?.();
  }

  // The equation span for `omml`: the engine's form, drawn by `doc-word-math.js` once it is in the editor.
  function makeSpan(document, { omml, text }) {
    const span = document.createElement("span");
    span.className = "eo-math";
    span.setAttribute("contenteditable", "false");
    span.dataset.eoOmml = omml;
    span.dataset.eoMathText = text;
    return span;
  }

  function insertSpan(env, span, point) {
    const { container: at, offset } = point;
    if (at.nodeType === 3) at.parentNode.insertBefore(span, offset > 0 ? at.splitText(offset) : at);
    else at.insertBefore(span, at.childNodes[offset] ?? null);
  }

  function applyEquation(kit) {
    const { env, target, point } = dialogState;
    const lib = host.MathLive;
    const field = env.document.getElementById(FIELD_ID);
    const latex = String(field?.value ?? "").trim();
    if (!latex) return kit.note("doc-math-status", MSG_EMPTY);
    const mathml = lib.convertLatexToMathMl(latex);
    const made = mathml ? host.__EASYOFFICE_DOC_MATH_CONVERT__.mathmlToOmml(mathml) : null;
    if (!made) return kit.note("doc-math-status", MSG_REFUSED);
    if (!target && env.editor.querySelectorAll(".eo-math").length >= MAX_EQUATIONS) return kit.note("doc-math-status", "수식은 문서에 " + MAX_EQUATIONS + "개까지 넣을 수 있습니다");
    if (!target && !(point && env.editor.contains(point.container) && bodyBlock(env, { startContainer: point.container, startOffset: point.offset, endContainer: point.container, endOffset: point.offset }))) {
      return kit.note("doc-math-status", MSG_BODY_ONLY);
    }
    kit.closeDialog("doc-math-dialog");
    env.runs.withUndo(() => {
      if (target) {
        target.dataset.eoOmml = made.omml;
        target.dataset.eoMathText = made.text;
        target.replaceChildren();
      } else {
        insertSpan(env, makeSpan(env.document, made), point);
      }
      host.__EASYOFFICE_DOC_WORD_MATH__?.hydrate(env.editor);
      return { changed: true };
    });
    feedback(env.document, made.changed ? MSG_CHANGED : target ? "수식 변경 완료" : "수식 삽입 완료");
  }

  function install(env0) {
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env0.document));
    env0.document.getElementById("btn-doc-math-ok")?.addEventListener("click", () => applyEquation(kit));
  }

  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  let installed = false;
  const ensureInstalled = (env) => {
    if (installed) return;
    installed = true;
    install(env);
  };
  commands?.register("insert-equation", (env) => {
    ensureInstalled(env);
    return openEquation(env, selectedEquation(env));
  });

  // A double click on an equation opens it for change (the Word window only: the Pages window has no equations).
  const start = () => {
    const editor = host.document?.getElementById?.("doc-editor");
    editor?.addEventListener("dblclick", (ev) => {
      const span = equationOf(ev.target);
      const runs = host.__EASYOFFICE_DOC_RUNS_UI__;
      if (!span || !runs || !editor.contains(span) || editor.dataset.eoDocFlavor === "pages") return;
      const env = { module: "DOC", editor, document: host.document, runs };
      ensureInstalled(env);
      openEquation(env, span);
    });
  };
  if (host.document?.readyState === "loading") host.document.addEventListener("DOMContentLoaded", start);
  else start();

  host.__EASYOFFICE_DOC_MATH_EDIT__ = { loadLibrary, selectedEquation, openEquation, applyEquation, MAX_EQUATIONS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
