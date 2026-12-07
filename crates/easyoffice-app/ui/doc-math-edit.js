(function (host) {
  "use strict";

  // 삽입 > 수식 of the word processor window (PD-405 / PD-474):
  // - In DOC mode: in-place equation panel (`#doc-math-inline-panel`) anchored at the caret or
  //   selected `.eo-math` span, `Alt+=` shortcut, selectable math field font (`#doc-math-font`),
  //   equation gallery presets (`#doc-math-gallery`), and Ink Equation (`#doc-math-ink-dialog`).
  // - In SLIDE/SHEET (`openFor`): modal `#doc-math-dialog` hosting the same sandboxed MathLive frame.
  // The sandboxed frame (`math-editor.html`, `allow-scripts` only) communicates over one transferred
  // MessagePort with strict string length bounds (`MAX_CHARS`).

  const FRAME_SRC = "./math-editor.html";
  const FRAME_ID = "doc-math-frame";
  const FRAME_SANDBOX = "allow-scripts";
  const OPAQUE_TARGET_ORIGIN = "*";
  const PROTOCOL_VERSION = 1;
  const MAX_EQUATIONS = 2000;
  const MAX_CHARS = 262144;
  const MAX_INK_STROKES = 200;
  const MAX_INK_POINTS = 2000;
  const CONNECT_TIMEOUT_MS = 20000;
  const ASK_TIMEOUT_MS = 5000;
  const MATH_FONTS = Object.freeze(["katex", "cambria", "latin-modern", "stix"]);
  const MSG_NO_LIBRARY = "수식 입력 도구를 불러오지 못했습니다";
  const MSG_NO_EDIT = "이 수식은 편집할 수 없습니다";
  const MSG_BODY_ONLY = "수식은 본문 문단에만 넣을 수 있습니다";
  const MSG_EMPTY = "수식을 입력하세요";
  const MSG_REFUSED = "수식이 너무 크거나 변환할 수 없습니다";
  const MSG_CHANGED = "일부는 지원하지 않는 형태라 내용만 넣었습니다";

  const EQUATION_PRESETS = Object.freeze({
    "circle-area": {
      label: "원의 넓이",
      mathml: "<math><mi>A</mi><mo>=</mo><mi>π</mi><msup><mi>r</mi><mn>2</mn></msup></math>",
    },
    binomial: {
      label: "이항 정리",
      mathml: "<math><msup><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mi>a</mi><mo>)</mo></mrow><mi>n</mi></msup><mo>=</mo><munderover><mo>∑</mo><mrow><mi>k</mi><mo>=</mo><mn>0</mn></mrow><mi>n</mi></munderover><mrow><mo>(</mo><mfrac><mi>n</mi><mi>k</mi></mfrac><mo>)</mo></mrow><msup><mi>x</mi><mi>k</mi></msup><msup><mi>a</mi><mrow><mi>n</mi><mo>-</mo><mi>k</mi></mrow></msup></math>",
    },
    quadratic: {
      label: "이차 공식",
      mathml: "<math><mi>x</mi><mo>=</mo><mfrac><mrow><mo>-</mo><mi>b</mi><mo>±</mo><msqrt><msup><mi>b</mi><mn>2</mn></msup><mo>-</mo><mn>4</mn><mi>a</mi><mi>c</mi></msqrt></mrow><mrow><mn>2</mn><mi>a</mi></mrow></mfrac></math>",
    },
    pythagorean: {
      label: "피타고라스 정리",
      mathml: "<math><msup><mi>a</mi><mn>2</mn></msup><mo>+</mo><msup><mi>b</mi><mn>2</mn></msup><mo>=</mo><msup><mi>c</mi><mn>2</mn></msup></math>",
    },
    fourier: {
      label: "푸리에 급수",
      mathml: "<math><mi>f</mi><mrow><mo>(</mo><mi>x</mi><mo>)</mo></mrow><mo>=</mo><msub><mi>a</mi><mn>0</mn></msub><mo>+</mo><munderover><mo>∑</mo><mrow><mi>n</mi><mo>=</mo><mn>1</mn></mrow><mi>∞</mi></munderover><mrow><mo>(</mo><msub><mi>a</mi><mi>n</mi></msub><mo>cos</mo><mfrac><mrow><mi>n</mi><mi>π</mi><mi>x</mi></mrow><mi>L</mi></mfrac><mo>+</mo><msub><mi>b</mi><mi>n</mi></msub><mo>sin</mo><mfrac><mrow><mi>n</mi><mi>π</mi><mi>x</mi></mrow><mi>L</mi></mfrac><mo>)</mo></mrow></math>",
    },
    taylor: {
      label: "테일러 급수",
      mathml: "<math><msup><mi>e</mi><mi>x</mi></msup><mo>=</mo><mn>1</mn><mo>+</mo><mfrac><mi>x</mi><mrow><mn>1</mn><mo>!</mo></mrow></mfrac><mo>+</mo><mfrac><msup><mi>x</mi><mn>2</mn></msup><mrow><mn>2</mn><mo>!</mo></mrow></mfrac><mo>+</mo><mfrac><msup><mi>x</mi><mn>3</mn></msup><mrow><mn>3</mn><mo>!</mo></mrow></mfrac></math>",
    },
  });

  const feedback = (document, text) => {
    const el = document?.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  // ---- the sandboxed frame and its port

  const line = { frame: null, hostId: "", port: null, ready: null, seq: 0, pending: new Map() };

  const settle = (id, result) => {
    const waiting = line.pending.get(id);
    if (!waiting) return;
    line.pending.delete(id);
    host.clearTimeout(waiting.timer);
    waiting.done(result);
  };

  const dialogState = { env: null, target: null, point: null, kit: null, sink: null, mode: "dialog", font: "katex", openSeq: 0 };
  const layoutPx = (px) => host.__EASYOFFICE_ZOOM__?.toLayout(px) ?? px;
  const screenRect = (el) => host.__EASYOFFICE_ZOOM__?.screenRect(el) ?? el?.getBoundingClientRect?.() ?? null;
  const isEditBlocked = (env) => Boolean(host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(env?.document, env?.editor));

  function onPortMessage(data) {
    if (data?.type === "value" && Number.isSafeInteger(data.id)) {
      const ok = typeof data.latex === "string" && typeof data.mathml === "string" && data.latex.length <= MAX_CHARS && data.mathml.length <= MAX_CHARS;
      settle(data.id, ok ? { latex: data.latex, mathml: data.mathml } : null);
    } else if (data?.type === "error" && Number.isSafeInteger(data.id)) {
      settle(data.id, null);
    } else if (data?.type === "commit" && dialogState.kit) {
      void applyEquation(dialogState.kit);
    } else if (data?.type === "cancel") {
      if (dialogState.mode === "inline") closeInline(dialogState.env?.document);
      else dialogState.kit?.closeDialog?.("doc-math-dialog");
    }
  }

  function dropLine() {
    line.frame?.remove?.();
    line.port?.close?.();
    line.channel?.port1?.close?.();
    for (const id of Array.from(line.pending.keys())) settle(id, null);
    Object.assign(line, { frame: null, hostId: "", port: null, ready: null, channel: null });
  }

  function connect(document, hostId = "doc-math-host") {
    if (line.ready && line.hostId === hostId) return line.ready;
    if (line.frame && line.hostId !== hostId) dropLine();
    const hostEl = document.getElementById(hostId);
    if (!hostEl) return Promise.reject(new Error("no host"));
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
    line.hostId = hostId;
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
    hostEl.appendChild(frame);
    return line.ready;
  }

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

  function makeSpan(document, { omml, text }, font = "katex") {
    const span = document.createElement("span");
    span.className = "eo-math";
    span.setAttribute("contenteditable", "false");
    span.dataset.eoOmml = omml;
    span.dataset.eoMathText = text;
    if (font && font !== "katex" && MATH_FONTS.includes(font)) span.dataset.eoMathFont = font;
    return span;
  }

  function insertSpan(span, point) {
    const { container: at, offset } = point;
    const raw = Number.isInteger(offset) ? offset : 0;
    if (at.nodeType === 3) {
      const len = String(at.nodeValue ?? at.data ?? "").length;
      const clamped = Math.max(0, Math.min(raw, len));
      if (clamped === 0) at.parentNode.insertBefore(span, at);
      else if (clamped >= len) at.parentNode.insertBefore(span, at.nextSibling ?? null);
      else at.parentNode.insertBefore(span, at.splitText(clamped));
    } else {
      const count = at.childNodes?.length ?? 0;
      const clamped = Math.max(0, Math.min(raw, count));
      at.insertBefore(span, at.childNodes[clamped] ?? null);
    }
  }

  function statusId() {
    return dialogState.mode === "inline" ? "doc-math-inline-status" : "doc-math-status";
  }

  function closeInline(document) {
    dialogState.openSeq += 1;
    if (dialogState.target?.classList) dialogState.target.classList.remove("eo-math-editing");
    const panel = document?.getElementById("doc-math-inline-panel");
    if (panel) {
      panel.hidden = true;
      delete panel.dataset.eoMathReady;
    }
    if (dialogState.mode === "inline") {
      dialogState.target = null;
      dialogState.point = null;
    }
  }

  function anchorInlinePanel(document, editor, target, range) {
    const panel = document.getElementById("doc-math-inline-panel");
    const container = panel?.parentElement;
    if (!panel || !container) return;
    let top = 16;
    let left = 16;
    const cRect = screenRect(container);
    const anchorEl = range?.startContainer?.nodeType === 1 ? range.startContainer : range?.startContainer?.parentElement;
    let refRect = target ? screenRect(target) : null;
    if (!refRect && range) {
      const sel = document.defaultView?.getSelection?.() ?? host.getSelection?.();
      const domRange = sel?.rangeCount > 0 ? sel.getRangeAt(0) : null;
      const rawRangeRect = (domRange && editor?.contains?.(domRange.startContainer) ? domRange : range)?.getBoundingClientRect?.();
      if (rawRangeRect && (rawRangeRect.height > 0 || rawRangeRect.top > 0)) {
        const rawCon = container.getBoundingClientRect?.();
        const k = cRect && rawCon && rawCon.width > 0 ? cRect.width / rawCon.width : 1;
        refRect = k === 1
          ? rawRangeRect
          : {
              left: rawRangeRect.left * k,
              top: rawRangeRect.top * k,
              bottom: rawRangeRect.bottom * k,
              height: rawRangeRect.height * k,
            };
      }
    }
    if (!refRect && anchorEl) refRect = screenRect(anchorEl);
    if (cRect && refRect && (refRect.height > 0 || refRect.top > 0)) {
      const conW = layoutPx(cRect.width) || container.clientWidth || 600;
      top = Math.max(8, Math.round(layoutPx(refRect.bottom - cRect.top) + (container.scrollTop || 0) + 6));
      left = Math.max(12, Math.min(Math.max(12, Math.round(conW - 472)), Math.round(layoutPx(refRect.left - cRect.left) + (container.scrollLeft || 0))));
    } else if (editor && cRect) {
      const eRect = screenRect(editor);
      if (eRect) left = Math.max(12, Math.round(layoutPx(eRect.left - cRect.left) + 12));
    }
    panel.style.top = top + "px";
    panel.style.left = left + "px";
    const viewTop = container.scrollTop || 0;
    const viewH = container.clientHeight || 0;
    if (viewH > 0 && (top < viewTop + 8 || top + 140 > viewTop + viewH)) {
      container.scrollTop = Math.max(0, top - 24);
    }
  }

  // ---- SLIDE / SHEET modal dialog (`openFor`)

  async function openFor(document, latex, sink) {
    ensureInstalled({ document });
    closeInline(document);
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document));
    let port;
    try {
      port = await connect(document, "doc-math-host");
    } catch {
      return feedback(document, MSG_NO_LIBRARY);
    }
    port.postMessage({ type: "set", latex, font: "katex" });
    Object.assign(dialogState, { env: { document }, target: null, point: null, sink, mode: "dialog", font: "katex" });
    kit.note("doc-math-status", "");
    const ok = document.getElementById("btn-doc-math-ok");
    if (ok) ok.textContent = latex ? "확인" : "삽입(I)";
    kit.openDialog("doc-math-dialog");
    line.frame?.focus?.();
    port.postMessage({ type: "focus" });
    return true;
  }

  // ---- DOC in-place equation editing (`openEquation`)

  async function openEquation(env, target) {
    ensureInstalled(env);
    if (isEditBlocked(env)) return false;
    dialogState.sink = null;
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env.document));
    const range = env.runs.currentRange();
    if (!target && !bodyBlock(env, range)) return feedback(env.document, MSG_BODY_ONLY);
    let latex = "";
    if (target) {
      latex = host.__EASYOFFICE_DOC_MATH_CONVERT__.ommlToLatex(String(target.dataset.eoOmml ?? ""));
      if (latex === null) return feedback(env.document, MSG_NO_EDIT);
    }
    const seq = (dialogState.openSeq += 1);
    const inlinePanel = env.document.getElementById("doc-math-inline-panel");
    const useInline = Boolean(inlinePanel && env.document.getElementById("doc-math-inline-host"));
    const hostId = useInline ? "doc-math-inline-host" : "doc-math-host";
    const font = MATH_FONTS.includes(target?.dataset?.eoMathFont) ? target.dataset.eoMathFont : "katex";
    if (useInline) {
      kit.note("doc-math-inline-status", "");
      const fontSel = env.document.getElementById("doc-math-font");
      if (fontSel) fontSel.value = font;
      delete inlinePanel.dataset.eoMathReady;
      anchorInlinePanel(env.document, env.editor, target, range);
      inlinePanel.hidden = false;
      const okBtn = env.document.getElementById("btn-doc-math-inline-ok");
      if (okBtn) okBtn.textContent = target ? "적용" : "삽입";
    }
    let port;
    try {
      port = await connect(env.document, hostId);
    } catch {
      if (useInline && dialogState.openSeq === seq) inlinePanel.hidden = true;
      return feedback(env.document, MSG_NO_LIBRARY);
    }
    if (dialogState.openSeq !== seq) return false;
    if (dialogState.target && dialogState.target !== target) {
      dialogState.target.classList?.remove("eo-math-editing");
    }
    const activeFont = useInline && MATH_FONTS.includes(env.document.getElementById("doc-math-font")?.value)
      ? env.document.getElementById("doc-math-font").value
      : font;
    port.postMessage({ type: "set", latex, font: activeFont });
    Object.assign(dialogState, {
      env,
      target,
      point: range ? { container: range.endContainer, offset: range.endOffset } : null,
      mode: useInline ? "inline" : "dialog",
      font: activeFont,
    });
    if (useInline) {
      target?.classList?.add("eo-math-editing");
      anchorInlinePanel(env.document, env.editor, target, range);
      inlinePanel.dataset.eoMathReady = "1";
    } else {
      kit.note("doc-math-status", "");
      const ok = env.document.getElementById("btn-doc-math-ok");
      if (ok) ok.textContent = target ? "확인" : "삽입(I)";
      kit.openDialog("doc-math-dialog");
    }
    line.frame?.focus?.({ preventScroll: true });
    port.postMessage({ type: "focus" });
    return true;
  }

  function commitEquationResult(env, made, target, point, font) {
    if (isEditBlocked(env)) {
      return "이 문서는 편집이 제한되어 있습니다";
    }
    if (target && !env.editor.contains(target)) {
      return MSG_BODY_ONLY;
    }
    if (!target && env.editor.querySelectorAll(".eo-math").length >= MAX_EQUATIONS) {
      return "수식은 문서에 " + MAX_EQUATIONS + "개까지 넣을 수 있습니다";
    }
    if (!target && !(point && env.editor.contains(point.container) && bodyBlock(env, { startContainer: point.container, startOffset: point.offset, endContainer: point.container, endOffset: point.offset }))) {
      return MSG_BODY_ONLY;
    }
    env.runs.withUndo(() => {
      if (target) {
        target.dataset.eoOmml = made.omml;
        target.dataset.eoMathText = made.text;
        if (font && font !== "katex" && MATH_FONTS.includes(font)) target.dataset.eoMathFont = font;
        else delete target.dataset.eoMathFont;
        target.replaceChildren();
      } else {
        insertSpan(makeSpan(env.document, made, font), point);
      }
      host.__EASYOFFICE_DOC_WORD_MATH__?.hydrate(env.editor);
      return { changed: true };
    });
    feedback(env.document, made.changed ? MSG_CHANGED : target ? "수식 변경 완료" : "수식 삽입 완료");
    return null;
  }

  async function applyEquation(kit) {
    const { env, target, point, mode, font, openSeq: seq } = dialogState;
    const stId = statusId();
    if (!line.port) return kit.note(stId, MSG_NO_LIBRARY);
    const answered = await ask(line.port);
    if (dialogState.openSeq !== seq) return;
    if (!answered) return kit.note(stId, MSG_REFUSED);
    if (!answered.latex.trim()) return kit.note(stId, MSG_EMPTY);
    const made = host.__EASYOFFICE_DOC_MATH_CONVERT__.mathmlToOmml(answered.mathml);
    if (!made) return kit.note(stId, MSG_REFUSED);
    if (dialogState.sink) {
      const sink = dialogState.sink;
      dialogState.sink = null;
      kit.closeDialog("doc-math-dialog");
      sink(made);
      return;
    }
    const err = commitEquationResult(env, made, target, point, font);
    if (err) return kit.note(stId, err);
    if (mode === "inline") closeInline(env.document);
    else kit.closeDialog("doc-math-dialog");
  }

  // ---- Equation gallery presets

  function insertPreset(env, presetId) {
    if (isEditBlocked(env)) return false;
    const preset = EQUATION_PRESETS[presetId];
    if (!preset) return false;
    const range = env.runs.currentRange();
    if (!bodyBlock(env, range)) {
      feedback(env.document, MSG_BODY_ONLY);
      return false;
    }
    const made = host.__EASYOFFICE_DOC_MATH_CONVERT__?.mathmlToOmml(preset.mathml);
    if (!made) {
      feedback(env.document, MSG_REFUSED);
      return false;
    }
    const err = commitEquationResult(env, made, null, { container: range.endContainer, offset: range.endOffset }, "katex");
    if (err) {
      feedback(env.document, err);
      return false;
    }
    feedback(env.document, preset.label + " 삽입 완료");
    return true;
  }

  // ---- Ink Equation (`#doc-math-ink-dialog`): bounded offline stroke recognizer + editable LaTeX

  const inkState = { env: null, point: null, mode: "write", strokes: [], drawing: false, cur: null };

  function strokeBounds(pts) {
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    for (const [x, y] of pts) {
      if (x < minX) minX = x;
      if (y < minY) minY = y;
      if (x > maxX) maxX = x;
      if (y > maxY) maxY = y;
    }
    return { minX, minY, maxX, maxY, w: maxX - minX, h: maxY - minY, cx: (minX + maxX) / 2, cy: (minY + maxY) / 2 };
  }

  function recognizeInkStrokes(strokes) {
    if (!Array.isArray(strokes) || strokes.length === 0) return "";
    const boxes = strokes.filter((s) => Array.isArray(s) && s.length >= 2).map(strokeBounds);
    if (boxes.length === 0) return "";
    const isFlat = (b) => b.w >= 36 && b.h <= Math.max(18, b.w * 0.25);
    const barIdx = boxes.findIndex((b) => isFlat(b) && boxes.some((o) => o !== b && o.cy < b.minY - 4) && boxes.some((o) => o !== b && o.cy > b.maxY + 4));
    if (barIdx >= 0) return "\\frac{a}{b}";
    if (boxes.length === 2) {
      const [a, b] = boxes;
      if (isFlat(a) && isFlat(b) && Math.abs(a.cx - b.cx) < 40 && Math.abs(a.cy - b.cy) >= 6) return "a = b";
      if ((a.w > a.h * 2 && b.h > b.w * 2) || (b.w > b.h * 2 && a.h > a.w * 2)) return "a + b";
      const d1 = a.w > 12 && a.h > 12 && b.w > 12 && b.h > 12 && Math.abs(a.cx - b.cx) < 35;
      if (d1) return "x";
    }
    if (boxes.length === 1) {
      const b = boxes[0];
      if (isFlat(b)) return "-";
      if (b.w >= 40 && b.h >= 24) return "\\sqrt{x}";
      return "x";
    }
    return "x^2 + y^2";
  }

  function escXml(s) {
    return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  const LATEX_SYMBOLS = Object.freeze({
    pi: ["mi", "π"],
    alpha: ["mi", "α"],
    beta: ["mi", "β"],
    gamma: ["mi", "γ"],
    theta: ["mi", "θ"],
    lambda: ["mi", "λ"],
    sigma: ["mi", "σ"],
    omega: ["mi", "ω"],
    infty: ["mi", "∞"],
    pm: ["mo", "±"],
    times: ["mo", "×"],
    cdot: ["mo", "·"],
    div: ["mo", "÷"],
    le: ["mo", "≤"],
    leq: ["mo", "≤"],
    ge: ["mo", "≥"],
    geq: ["mo", "≥"],
    ne: ["mo", "≠"],
    neq: ["mo", "≠"],
    approx: ["mo", "≈"],
    sum: ["mo", "∑"],
    int: ["mo", "∫"],
    sin: ["mi", "sin"],
    cos: ["mi", "cos"],
    tan: ["mi", "tan"],
    log: ["mi", "log"],
    ln: ["mi", "ln"],
    lim: ["mo", "lim"],
  });
  const MAX_LATEX_DEPTH = 24;

  function simpleLatexToMathMl(raw) {
    const src = String(raw || "").trim();
    if (!src || src.length > 1024) return null;
    let overflow = false;
    const renderExpr = (s, depth) => {
      if (depth > MAX_LATEX_DEPTH) {
        overflow = true;
        return "";
      }
      const nodes = [];
      let i = 0;
      const readGroup = () => {
        while (i < s.length && /\s/.test(s[i])) i += 1;
        if (i >= s.length) return "<mrow></mrow>";
        if (s[i] !== "{") {
          if (s[i] === "\\") {
            const m = /^\\([A-Za-z]+)/.exec(s.slice(i));
            if (m && LATEX_SYMBOLS[m[1]]) {
              i += m[0].length;
              const [t, v] = LATEX_SYMBOLS[m[1]];
              return "<" + t + ">" + v + "</" + t + ">";
            }
          }
          const ch = s[i];
          i += 1;
          return renderExpr(ch, depth + 1);
        }
        let brace = 0;
        const start = i + 1;
        for (; i < s.length; i += 1) {
          if (s[i] === "{") brace += 1;
          else if (s[i] === "}") {
            brace -= 1;
            if (brace === 0) {
              const inner = s.slice(start, i);
              i += 1;
              return "<mrow>" + renderExpr(inner, depth + 1) + "</mrow>";
            }
          }
        }
        return "<mrow>" + renderExpr(s.slice(start), depth + 1) + "</mrow>";
      };
      while (i < s.length && !overflow) {
        const ch = s[i];
        if (/\s/.test(ch)) { i += 1; continue; }
        if (s.startsWith("\\frac", i) && !/[A-Za-z]/.test(s[i + 5] || "")) {
          i += 5;
          const num = readGroup();
          const den = readGroup();
          nodes.push("<mfrac>" + num + den + "</mfrac>");
        } else if (s.startsWith("\\sqrt", i) && !/[A-Za-z]/.test(s[i + 5] || "")) {
          i += 5;
          if (s[i] === "[") {
            const close = s.indexOf("]", i + 1);
            if (close > i) {
              const deg = renderExpr(s.slice(i + 1, close), depth + 1);
              i = close + 1;
              nodes.push("<mroot>" + readGroup() + "<mrow>" + deg + "</mrow></mroot>");
              continue;
            }
          }
          nodes.push("<msqrt>" + readGroup() + "</msqrt>");
        } else if (ch === "\\") {
          const m = /^\\([A-Za-z]+)/.exec(s.slice(i));
          if (m) {
            i += m[0].length;
            const sym = LATEX_SYMBOLS[m[1]];
            if (sym) nodes.push("<" + sym[0] + ">" + sym[1] + "</" + sym[0] + ">");
          } else {
            i += 1;
          }
        } else if (ch === "^" || ch === "_") {
          const tag = ch === "^" ? "msup" : "msub";
          i += 1;
          const base = nodes.pop() || "<mi>x</mi>";
          nodes.push("<" + tag + ">" + base + readGroup() + "</" + tag + ">");
        } else if (ch === "{") {
          nodes.push(readGroup());
        } else if (/[0-9]/.test(ch)) {
          let j = i;
          while (j < s.length && /[0-9.]/.test(s[j])) j += 1;
          nodes.push("<mn>" + escXml(s.slice(i, j)) + "</mn>");
          i = j;
        } else if (/[A-Za-z]/.test(ch)) {
          nodes.push("<mi>" + escXml(ch) + "</mi>");
          i += 1;
        } else if (ch !== "}") {
          nodes.push("<mo>" + escXml(ch) + "</mo>");
          i += 1;
        } else {
          i += 1;
        }
      }
      return nodes.join("");
    };
    const body = renderExpr(src, 0);
    return !overflow && body ? "<math>" + body + "</math>" : null;
  }

  function redrawInk(document) {
    const canvas = document.getElementById("doc-math-ink-canvas");
    const ctx = canvas?.getContext?.("2d");
    if (!ctx || !canvas) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.lineWidth = 2.5;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.strokeStyle = host.getComputedStyle?.(canvas)?.color || "#111111";
    for (const stroke of inkState.strokes) {
      if (stroke.length < 2) continue;
      ctx.beginPath();
      ctx.moveTo(stroke[0][0], stroke[0][1]);
      for (let i = 1; i < stroke.length; i += 1) ctx.lineTo(stroke[i][0], stroke[i][1]);
      ctx.stroke();
    }
  }

  function openInkDialog(env) {
    ensureInstalled(env);
    if (isEditBlocked(env)) return false;
    closeInline(env.document);
    const range = env.runs.currentRange();
    if (!bodyBlock(env, range)) return feedback(env.document, MSG_BODY_ONLY);
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env.document));
    inkState.env = env;
    inkState.point = { container: range.endContainer, offset: range.endOffset };
    inkState.strokes = [];
    inkState.mode = "write";
    const input = env.document.getElementById("doc-math-ink-latex");
    if (input) input.value = "";
    env.document.getElementById("btn-doc-ink-write")?.setAttribute("aria-pressed", "true");
    env.document.getElementById("btn-doc-ink-erase")?.setAttribute("aria-pressed", "false");
    kit.note("doc-math-ink-status", "");
    redrawInk(env.document);
    kit.openDialog("doc-math-ink-dialog");
    input?.focus?.();
    return true;
  }

  function applyInkDialog(kit) {
    const { env, point } = inkState;
    if (!env) return;
    const raw = String(env.document.getElementById("doc-math-ink-latex")?.value || "").trim() || recognizeInkStrokes(inkState.strokes);
    if (!raw) return kit.note("doc-math-ink-status", MSG_EMPTY);
    const mathml = simpleLatexToMathMl(raw);
    const made = mathml && host.__EASYOFFICE_DOC_MATH_CONVERT__?.mathmlToOmml(mathml);
    if (!made) return kit.note("doc-math-ink-status", MSG_REFUSED);
    const err = commitEquationResult(env, made, null, point, "katex");
    if (err) return kit.note("doc-math-ink-status", err);
    kit.closeDialog("doc-math-ink-dialog");
    feedback(env.document, "잉크 수식 삽입 완료");
  }

  function closeGallery(document) {
    const menu = document?.getElementById("doc-math-gallery");
    const btn = document?.getElementById("btn-doc-equation-gallery");
    if (menu) menu.hidden = true;
    btn?.setAttribute("aria-expanded", "false");
  }

  function install(env0) {
    const document = env0.document;
    const kit = (dialogState.kit ??= host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document));
    document.getElementById("btn-doc-math-ok")?.addEventListener("click", () => void applyEquation(kit));
    document.getElementById("btn-doc-math-inline-ok")?.addEventListener("click", () => void applyEquation(kit));
    document.getElementById("btn-doc-math-inline-cancel")?.addEventListener("click", () => {
      closeInline(document);
      dialogState.env?.editor?.focus?.();
    });
    document.getElementById("doc-math-font")?.addEventListener("change", (ev) => {
      const next = String(ev.target?.value || "katex");
      if (!MATH_FONTS.includes(next)) return;
      dialogState.font = next;
      if (line.port) line.port.postMessage({ type: "setFont", font: next });
      else line.ready?.then((p) => p.postMessage({ type: "setFont", font: dialogState.font }), () => {});
    });
    document.getElementById("doc-math-inline-panel")?.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        closeInline(document);
        dialogState.env?.editor?.focus?.();
      }
    });

    // Ink Equation canvas & controls
    const canvas = document.getElementById("doc-math-ink-canvas");
    const canvasPt = (ev) => {
      const r = canvas.getBoundingClientRect?.();
      if (!r || !r.width || !r.height) return [ev.offsetX || 0, ev.offsetY || 0];
      return [((ev.clientX - r.left) * canvas.width) / r.width, ((ev.clientY - r.top) * canvas.height) / r.height];
    };
    const syncInkLatex = () => {
      const recognized = recognizeInkStrokes(inkState.strokes);
      const input = document.getElementById("doc-math-ink-latex");
      if (input) input.value = recognized;
    };
    canvas?.addEventListener("pointerdown", (ev) => {
      const pt = canvasPt(ev);
      if (inkState.mode === "erase") {
        inkState.strokes = inkState.strokes.filter((s) => !s.some(([x, y]) => Math.hypot(x - pt[0], y - pt[1]) <= 14));
        redrawInk(document);
        syncInkLatex();
        return;
      }
      if (inkState.strokes.length >= MAX_INK_STROKES) return;
      inkState.drawing = true;
      inkState.cur = [pt];
      inkState.strokes.push(inkState.cur);
    });
    canvas?.addEventListener("pointermove", (ev) => {
      if (!inkState.drawing || !inkState.cur || inkState.cur.length >= MAX_INK_POINTS) return;
      inkState.cur.push(canvasPt(ev));
      redrawInk(document);
    });
    const finishStroke = () => {
      if (!inkState.drawing) return;
      inkState.drawing = false;
      inkState.cur = null;
      redrawInk(document);
      syncInkLatex();
    };
    canvas?.addEventListener("pointerup", finishStroke);
    canvas?.addEventListener("pointerleave", finishStroke);
    document.getElementById("btn-doc-ink-write")?.addEventListener("click", () => {
      inkState.mode = "write";
      document.getElementById("btn-doc-ink-write")?.setAttribute("aria-pressed", "true");
      document.getElementById("btn-doc-ink-erase")?.setAttribute("aria-pressed", "false");
    });
    document.getElementById("btn-doc-ink-erase")?.addEventListener("click", () => {
      inkState.mode = "erase";
      document.getElementById("btn-doc-ink-write")?.setAttribute("aria-pressed", "false");
      document.getElementById("btn-doc-ink-erase")?.setAttribute("aria-pressed", "true");
    });
    document.getElementById("btn-doc-ink-clear")?.addEventListener("click", () => {
      inkState.strokes = [];
      redrawInk(document);
      const input = document.getElementById("doc-math-ink-latex");
      if (input) input.value = "";
    });
    document.getElementById("btn-doc-ink-ok")?.addEventListener("click", () => applyInkDialog(kit));
    document.getElementById("doc-math-ink-latex")?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" && !ev.isComposing) {
        ev.preventDefault();
        applyInkDialog(kit);
      }
    });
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
  commands?.register("insert-equation-ink", (env) => {
    ensureInstalled(env);
    return openInkDialog(env);
  });
  for (const presetId of Object.keys(EQUATION_PRESETS)) {
    commands?.register("insert-equation-preset-" + presetId, (env) => {
      ensureInstalled(env);
      return insertPreset(env, presetId);
    });
  }

  const start = () => {
    const document = host.document;
    const editor = document?.getElementById?.("doc-editor");
    const docEnv = () => {
      const runs = host.__EASYOFFICE_DOC_RUNS_UI__;
      return editor && runs ? { module: "DOC", editor, document, runs } : null;
    };
    const isWordMode = () => {
      const mod = document?.getElementById?.("app")?.dataset?.module;
      return (!mod || mod === "DOC") && editor?.dataset?.eoDocFlavor !== "pages";
    };
    editor?.addEventListener("dblclick", (ev) => {
      const span = equationOf(ev.target);
      const env = docEnv();
      if (!span || !env || !editor.contains(span) || !isWordMode()) return;
      void openEquation(env, span);
    });
    editor?.addEventListener("keydown", (ev) => {
      if (ev.altKey && !ev.ctrlKey && !ev.metaKey && !ev.shiftKey && (ev.key === "=" || ev.code === "Equal")) {
        if (!isWordMode()) return;
        const env = docEnv();
        if (!env) return;
        ev.preventDefault();
        void openEquation(env, selectedEquation(env));
      }
    });
    const galBtn = document?.getElementById?.("btn-doc-equation-gallery");
    const galMenu = document?.getElementById?.("doc-math-gallery");
    galBtn?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      if (!galMenu) return;
      const open = galMenu.hidden;
      if (open) {
        const split = document.getElementById("doc-equation-split") || galBtn;
        const rect = screenRect(split);
        if (rect && rect.height > 0) {
          const vw = host.innerWidth || 1280;
          galMenu.style.top = Math.round(rect.bottom + 2) + "px";
          galMenu.style.left = Math.max(8, Math.min(Math.round(rect.left), vw - 208)) + "px";
        }
      }
      galMenu.hidden = !open;
      galBtn.setAttribute("aria-expanded", String(open));
    });
    galMenu?.addEventListener("click", (ev) => {
      const item = ev.target?.closest?.(".md-item");
      if (!item) return;
      closeGallery(document);
      const env = docEnv();
      if (!env) return;
      if (item.dataset.eqPreset) insertPreset(env, item.dataset.eqPreset);
      else if (item.dataset.eqAction === "insert-equation") void openEquation(env, selectedEquation(env));
      else if (item.dataset.eqAction === "insert-equation-ink") openInkDialog(env);
    });
    document?.addEventListener?.("click", (ev) => {
      if (!galMenu || galMenu.hidden) return;
      if (!ev.target?.closest?.("#doc-equation-split")) closeGallery(document);
    });
    document?.addEventListener?.("keydown", (ev) => {
      if (ev.key === "Escape" && galMenu && !galMenu.hidden) closeGallery(document);
    });
  };
  if (host.document?.readyState === "loading") host.document.addEventListener("DOMContentLoaded", start);
  else start();

  host.__EASYOFFICE_DOC_MATH_EDIT__ = {
    selectedEquation,
    openEquation,
    openFor,
    applyEquation,
    closeInline,
    insertPreset,
    openInkDialog,
    recognizeInkStrokes,
    simpleLatexToMathMl,
    onPortMessage,
    EQUATION_PRESETS,
    MATH_FONTS,
    MAX_EQUATIONS,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
