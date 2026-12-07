(function (host) {
  "use strict";

  // The equation page of the word processor window (PD-405), the document of a frame the shell sandboxes like the editor's
  // (`allow-scripts` only, so an opaque origin: no parent DOM, no app commands). It holds the input field of the MIT-licensed
  // library vendored under `vendor/` and nothing else, and it is the only page whose policy allows an inline style (the library
  // puts a style sheet of its own into the page; `hwp_bundle::MATH_EDITOR_CSP`). The shell talks to it over one message port:
  //  - the shell posts `{ type: "eo-math-connect", version: 1 }` to this window with the port; it is taken once, from the parent
  //    window, from the origin the URL names (`?origin=`), and the page answers `{ type: "ready" }` on the port;
  //  - the shell sends `{ type: "set", latex }` (the field takes the source) and `{ type: "focus" }`, and asks
  //    `{ type: "get", id }`, which is answered `{ type: "value", id, latex, mathml }` (the MathML is the library's own conversion
  //    of the LaTeX); `{ type: "error", id, message }` says the field could not answer.
  // Only strings of at most `MAX_CHARS` characters cross the port in either direction. Reuse (구현 원칙 3단계): (1) the library is
  // the input field, used as published; (2) the handshake follows the editor frame's (`hwp-host.js`: sandbox, transferred
  // port); (3) the message set is new.

  const MAX_CHARS = 262144;
  const ORIGIN = /^[a-z][a-z0-9+.-]*:\/\/[A-Za-z0-9.\-:[\]]+$/;
  const MATH_FONTS = Object.freeze(["katex", "cambria", "latin-modern", "stix"]);
  const lib = host.MathLive;
  const parentOrigin = new URLSearchParams(host.location.search).get("origin") ?? "";
  if (!lib?.MathfieldElement || !ORIGIN.test(parentOrigin)) return;

  // The vendored equation library installs a configurable getter on `window.mathVirtualKeyboard` in
  // subframes that calls `window.top.postMessage(..., window.origin)` — throwing SyntaxError in WebKit
  // when `window.origin` is `"null"` (sandbox="allow-scripts"), even inside `math-virtual-keyboard-policy="sandboxed"`
  // because `Lo()` reads `window.mathVirtualKeyboard !== t` before replacing it. Deleting the proxy
  // getter first lets `"sandboxed"` install the local in-frame keyboard cleanly with zero cross-frame postMessage.
  delete host.mathVirtualKeyboard;
  // Absolute origin URL skips the library's relative-path HEAD probe (`ks`) while staying inside the app origin CSP.
  lib.MathfieldElement.fontsDirectory = `${parentOrigin}/vendor/mathlive/fonts`;
  lib.MathfieldElement.soundsDirectory = null;
  const field = new lib.MathfieldElement();
  field.setAttribute("math-virtual-keyboard-policy", "sandboxed");
  field.setAttribute("aria-label", "수식");
  field.setAttribute("data-eo-math-font", "katex");
  // The menu can be emptied only once the field is mounted (the library says so when it is not).
  const quiet = () => {
    try {
      field.menuItems = [];
    } catch {
      // Not mounted yet; the `mount` event comes back here.
    }
  };
  field.addEventListener("mount", quiet, { once: true });
  host.document.body.appendChild(field);
  quiet();

  const text = (value) => (typeof value === "string" && value.length <= MAX_CHARS ? value : null);

  function answer(port, data) {
    const id = Number.isSafeInteger(data.id) ? data.id : 0;
    const latex = text(field.value);
    if (latex === null) return port.postMessage({ type: "error", id, message: "too long" });
    try {
      const mathml = text(lib.convertLatexToMathMl(latex));
      if (mathml === null) return port.postMessage({ type: "error", id, message: "too long" });
      port.postMessage({ type: "value", id, latex, mathml });
    } catch {
      port.postMessage({ type: "error", id, message: "not convertible" });
    }
  }

  let activePort = null;
  field.addEventListener("keydown", (ev) => {
    if (!activePort) return;
    if (ev.key === "Enter" && !ev.shiftKey && !ev.ctrlKey && !ev.metaKey && !ev.altKey && !ev.isComposing) {
      ev.preventDefault();
      activePort.postMessage({ type: "commit" });
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      activePort.postMessage({ type: "cancel" });
    }
  });

  function onPort(port, ev) {
    const data = ev.data;
    if (data?.type === "set" && text(data.latex) !== null) {
      field.value = data.latex;
      if (typeof data.font === "string" && MATH_FONTS.includes(data.font)) {
        field.setAttribute("data-eo-math-font", data.font);
      }
      field.focus();
    } else if (data?.type === "setFont" && typeof data.font === "string" && MATH_FONTS.includes(data.font)) {
      field.setAttribute("data-eo-math-font", data.font);
    } else if (data?.type === "focus") field.focus();
    else if (data?.type === "get") answer(port, data);
  }

  let connected = false;
  host.addEventListener("message", (ev) => {
    const data = ev.data;
    if (connected || ev.source !== host.parent || ev.origin !== parentOrigin) return;
    if (data?.type !== "eo-math-connect" || data.version !== 1 || ev.ports.length !== 1) return;
    connected = true;
    const port = ev.ports[0];
    activePort = port;
    port.onmessage = (message) => onPort(port, message);
    port.postMessage({ type: "ready" });
  });
})(globalThis);
