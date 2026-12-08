(function (host) {
  "use strict";

  // Clean-room numeric spin-button field wrapper (PD-377, PD-475): wraps `<input type="number">`
  // inside `.eo-stepper` with an end-aligned stacked up/down button column (`.eo-stepper-buttons`),
  // replacing inconsistent browser spin controls while keeping native arrow keys, `min`/`max`
  // clamping, decimal-safe stepping, disabled synchronization, and `input`/`change` events.

  const ENHANCED = new WeakSet();
  const STEP_BUTTONS = Object.freeze([
    { direction: 1, chevron: "up", verb: "크게" },
    { direction: -1, chevron: "down", verb: "작게" },
  ]);

  function makeNode(document, tag, className) {
    const el = document.createElement(tag);
    if (className) el.className = className;
    return el;
  }

  function readNumericAttr(input, attr, fallback) {
    const raw = input.getAttribute(attr);
    if (raw === null || raw === "") return fallback;
    const parsed = Number(raw);
    return Number.isFinite(parsed) ? parsed : fallback;
  }

  function decimalPlaces(raw) {
    const text = String(raw);
    const dot = text.indexOf(".");
    return dot < 0 ? 0 : text.length - dot - 1;
  }

  function emitFieldEvents(input) {
    const EventCtor = host.Event;
    for (const type of ["input", "change"]) {
      const ev = typeof EventCtor === "function"
        ? new EventCtor(type, { bubbles: true })
        : { type, bubbles: true, target: input };
      input.dispatchEvent(ev);
    }
  }

  function stepField(input, direction) {
    if (input.disabled || input.readOnly) return false;
    const rawStep = readNumericAttr(input, "step", 1);
    const step = rawStep > 0 ? rawStep : 1;
    const min = readNumericAttr(input, "min", Number.NEGATIVE_INFINITY);
    const max = readNumericAttr(input, "max", Number.POSITIVE_INFINITY);
    const current = input.value === "" ? Number.NaN : Number(input.value);
    const origin = Number.isFinite(current)
      ? current
      : (Number.isFinite(min) ? min - direction * step : -direction * step);
    const precision = Math.min(20, Math.max(decimalPlaces(input.getAttribute("step") || "1"), decimalPlaces(input.value)));
    const clamped = Math.min(max, Math.max(min, origin + direction * step));
    const next = Number(clamped.toFixed(precision));
    if (!Number.isFinite(next) || (Number.isFinite(current) && next === current)) return false;
    input.value = String(next);
    emitFieldEvents(input);
    return true;
  }

  function resolveFieldLabel(document, input) {
    const explicit = input.getAttribute("aria-label");
    if (explicit) return explicit;
    if (input.id) {
      const label = document.querySelector(`label[for="${input.id}"]`);
      const text = (label?.textContent || "").trim();
      if (text) return text;
    }
    return input.title || "";
  }

  function bindDisabledMirror(input, sync) {
    const protoDesc = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(input), "disabled");
    if (protoDesc?.get && protoDesc?.set) {
      Object.defineProperty(input, "disabled", {
        configurable: true,
        get() {
          return protoDesc.get.call(input);
        },
        set(value) {
          protoDesc.set.call(input, value);
          sync();
        },
      });
    }
    if (typeof host.MutationObserver === "function") {
      new host.MutationObserver(sync).observe(input, { attributes: true, attributeFilter: ["disabled"] });
    }
  }

  function wrapNumberInput(document, input) {
    if (ENHANCED.has(input) || input.closest?.(".eo-stepper") || input.dataset?.nativeNumber === "true") return;
    ENHANCED.add(input);

    const frame = makeNode(document, "span", `eo-stepper ${input.className}`.trim());
    input.parentNode.insertBefore(frame, input);
    frame.appendChild(input);
    input.classList.add("eo-stepper-input");

    const label = resolveFieldLabel(document, input);
    const column = makeNode(document, "span", "eo-stepper-buttons");
    const buttons = STEP_BUTTONS.map(({ direction, chevron, verb }) => {
      const btn = makeNode(document, "button", "eo-stepper-button");
      btn.type = "button";
      btn.tabIndex = -1;
      btn.setAttribute("aria-label", `${label} ${verb}`.trim());
      const glyph = makeNode(document, "span", `eo-chevron eo-chevron-${chevron}`);
      glyph.setAttribute("aria-hidden", "true");
      btn.appendChild(glyph);
      btn.addEventListener("mousedown", (ev) => {
        ev.preventDefault?.();
        input.focus?.();
      });
      btn.addEventListener("click", () => stepField(input, direction));
      column.appendChild(btn);
      return btn;
    });
    frame.appendChild(column);

    const syncDisabled = () => {
      const off = Boolean(input.disabled);
      frame.classList.toggle("disabled", off);
      for (const btn of buttons) btn.disabled = off;
    };
    bindDisabledMirror(input, syncDisabled);
    syncDisabled();
  }

  function enhanceNumberFields(document, scope) {
    const targets = Array.from((scope || document).querySelectorAll('input[type="number"]'));
    for (const input of targets) wrapNumberInput(document, input);
  }

  host.__EASYOFFICE_NUMBER_STEPPER__ = { enhanceNumberFields, stepField };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
