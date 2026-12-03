(function (host) {
  "use strict";

  // 삽입 > 수식 of the word processor window (PD-405): a dialog that holds a frame with the equation input field of the
  // MIT-licensed library vendored as `vendor/mathlive/mathlive.min.js` (version, size and hash pinned in `PROVENANCE.json` and
  // `THIRD_PARTY_NOTICES.md`). The field lives in its own page (`math-editor.html`, `math-editor.js`) because the library puts a
  // style sheet into the page it runs in: that page is the only one whose policy allows an inline style, and the frame is
  // sandboxed like the editor's (`allow-scripts` only: an opaque origin with no access to this window, its DOM or its app
  // commands). The two talk over one message port transferred in the handshake (`hwp-host.js` does the same with the editor);
  // only the LaTeX source and the library's MathML of it, as bounded strings, come back. The frame is made when the dialog is
  // first opened, so a window that never inserts an equation never loads the 830 KB. The MathML becomes the OMML the file keeps
  // (`doc-math-convert.js`), as `span.eo-math[data-eo-omml]`, which `doc-word-math.js` draws and the save payload sends as
  // `m:oMath`. An equation of the document is changed again through its OMML turned into LaTeX; one with an element that has no
  // LaTeX is not opened, and the document keeps it as it is. Equations go in the body only: the engine does not keep one in a
  // table cell or a text box. Reuse (구현 원칙 3단계): (1) the field library is the maintained MIT input field; the converters are
  // in `doc-math-convert.js`; (2) the dialog kit, the undo wrapper, the draw of `doc-word-math.js` and the sandboxed-frame
  // handshake of the editor are reused; (3) the message set, the dialog flow and the insertion are new.

  const FRAME_SRC = "./math-editor.html";
  const FRAME_ID = "doc-math-frame";
  const FRAME_SANDBOX = "allow-scripts";
  // An opaque origin can only be addressed with "*"; the target is `contentWindow` of the frame made here, and the handshake
  // carries a protocol version only.
  const OPAQUE_TARGET_ORIGIN = "*";
  const PROTOCOL_VERSION = 1;
  const MAX_EQUATIONS = 2000;
  const MAX_CHARS = 262144;
  const CONNECT_TIMEOUT_MS = 20000;
  const ASK_TIMEOUT_MS = 5000;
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

  // ---- the frame and its port, made once

  const line = { frame: null, port: null, ready: null, seq: 0, pending: new Map() };

  const settle = (id, result) => {
    const waiting = line.pending.get(id);
    if (!waiting) return;
    line.pending.delete(id);
    host.clearTimeout(waiting.timer);
    waiting.done(result);
  };

  // What the frame says over the port: only the shapes below, with strings inside the bound, are taken.
  function onPortMessage(data) {
    if (data?.type === "value" && Number.isSafeInteger(data.id)) {
      const ok = typeof data.latex === "string" && typeof data.mathml === "string" && data.latex.length <= MAX_CHARS && data.mathml.length <= MAX_CHARS;
      settle(data.id, ok ? { latex: data.latex, mathml: data.mathml } : null);
    } else if (data?.type === "error" && Number.isSafeInteger(data.id)) settle(data.id, null);
  }

  function dropLine() {
    line.frame?.remove?.();
    line.port?.close?.();
    line.channel?.port1?.close?.();
    for (const id of Array.from(line.pending.keys())) settle(id, null);
    Object.assign(line, { frame: null, port: null, ready: null, channel: null });
  }

  // The frame, loaded and connected; rejects when it does not come up (the frame is then removed, so the next try starts again).
  function connect(document) {
    if (line.ready) return line.ready;
    const MessageChannelCtor = host.MessageChannel;
    if (typeof MessageChannelCtor !== "function") return Promise.reject(new Error("no MessageChannel"));
    const frame = document.createElement("iframe");
    frame.id = FRAME_ID;
    frame.className = "doc-math-frame";
    frame.title = "수식 입력";
    frame.setAttribute("sandbox", FRAME_SANDBOX);
    frame.setAttribute("src", FRAME_SRC + "?origin=" + encodeURIComponent(host.location?.origin ?? ""));
    const channel = new MessageChannelCtor();
    line.frame = frame;
    line.channel = channel;
    line.ready = new Promise((resolve, reject) => {
      const timer = host.setTimeout(() => reject(new Error("timeout")), CONNECT_TIMEOUT_MS);
      const fail = (message) => {
        host.clearTimeout(timer);
        reject(new Error(message));
      };
      channel.port1.onmessage = (ev) => {
        if (ev.data?.type === "ready" && !line.port) {
          host.clearTimeout(timer);
          line.port = channel.port1;
          resolve(line.port);
        } else onPortMessage(ev.data);
      };
      frame.addEventListener("load", () => {
        const target = frame.contentWindow;
        if (!target) return fail("no window");
        // nosemgrep: wildcard-postmessage-configuration 불투명 출처 프레임은 "*"로만 지정할 수 있다. 수신처는 이 파일이 만든 프레임의 contentWindow이고 본문은 프로토콜 버전뿐이다
        target.postMessage({ type: "eo-math-connect", version: PROTOCOL_VERSION }, OPAQUE_TARGET_ORIGIN, [channel.port2]);
      }, { once: true });
      frame.addEventListener("error", () => fail("not loaded"), { once: true });
    });
    line.ready.catch(dropLine);
    document.getElementById("doc-math-host").appendChild(frame);
    return line.ready;
  }

  // The field's LaTeX and the library's MathML of it, or null when the frame does not answer in time or answers out of bounds.
  function ask(port) {
    line.seq += 1;
    const id = line.seq;
    return new Promise((resolve) => {
      const timer = host.setTimeout(() => settle(id, null), ASK_TIMEOUT_MS);
      line.pending.set(id, { timer, done: resolve });
      port.postMessage({ type: "get", id });
    });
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

  const dialogState = { env: null, target: null, point: null, kit: null, sink: null };

  // The same dialog for the slide editor (PD-408): `sink(made)` takes `{ omml, text, changed }` of the equation instead of the
  // document, which the dialog then does not touch.
  async function openFor(document, latex, sink) {
    ensureInstalled({ document });
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document));
    let port;
    try {
      port = await connect(document);
    } catch {
      return feedback(document, MSG_NO_LIBRARY);
    }
    port.postMessage({ type: "set", latex });
    Object.assign(dialogState, { env: { document }, target: null, point: null, sink });
    kit.note("doc-math-status", "");
    const ok = document.getElementById("btn-doc-math-ok");
    if (ok) ok.textContent = latex ? "확인" : "삽입(I)";
    kit.openDialog("doc-math-dialog");
    line.frame?.focus?.();
    port.postMessage({ type: "focus" });
    return true;
  }

  async function openEquation(env, target) {
    dialogState.sink = null;
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env.document));
    const range = env.runs.currentRange();
    if (!target && !bodyBlock(env, range)) return feedback(env.document, MSG_BODY_ONLY);
    let latex = "";
    if (target) {
      latex = host.__EASYOFFICE_DOC_MATH_CONVERT__.ommlToLatex(String(target.dataset.eoOmml ?? ""));
      if (latex === null) return feedback(env.document, MSG_NO_EDIT);
    }
    let port;
    try {
      port = await connect(env.document);
    } catch {
      return feedback(env.document, MSG_NO_LIBRARY);
    }
    port.postMessage({ type: "set", latex });
    Object.assign(dialogState, { env, target, point: range ? { container: range.endContainer, offset: range.endOffset } : null });
    kit.note("doc-math-status", "");
    const ok = env.document.getElementById("btn-doc-math-ok");
    if (ok) ok.textContent = target ? "확인" : "삽입(I)";
    kit.openDialog("doc-math-dialog");
    line.frame?.focus?.();
    port.postMessage({ type: "focus" });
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

  function insertSpan(span, point) {
    const { container: at, offset } = point;
    if (at.nodeType === 3) at.parentNode.insertBefore(span, offset > 0 ? at.splitText(offset) : at);
    else at.insertBefore(span, at.childNodes[offset] ?? null);
  }

  async function applyEquation(kit) {
    const { env, target, point } = dialogState;
    if (!line.port) return kit.note("doc-math-status", MSG_NO_LIBRARY);
    const answered = await ask(line.port);
    if (!answered) return kit.note("doc-math-status", MSG_REFUSED);
    if (!answered.latex.trim()) return kit.note("doc-math-status", MSG_EMPTY);
    const made = host.__EASYOFFICE_DOC_MATH_CONVERT__.mathmlToOmml(answered.mathml);
    if (!made) return kit.note("doc-math-status", MSG_REFUSED);
    if (dialogState.sink) {
      const sink = dialogState.sink;
      dialogState.sink = null;
      kit.closeDialog("doc-math-dialog");
      sink(made);
      return;
    }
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
        insertSpan(makeSpan(env.document, made), point);
      }
      host.__EASYOFFICE_DOC_WORD_MATH__?.hydrate(env.editor);
      return { changed: true };
    });
    feedback(env.document, made.changed ? MSG_CHANGED : target ? "수식 변경 완료" : "수식 삽입 완료");
  }

  function install(env0) {
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env0.document));
    env0.document.getElementById("btn-doc-math-ok")?.addEventListener("click", () => void applyEquation(kit));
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
      void openEquation(env, span);
    });
  };
  if (host.document?.readyState === "loading") host.document.addEventListener("DOMContentLoaded", start);
  else start();

  host.__EASYOFFICE_DOC_MATH_EDIT__ = { selectedEquation, openEquation, openFor, applyEquation, onPortMessage, MAX_EQUATIONS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
