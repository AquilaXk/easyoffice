// EasyOffice 코파일럿 오버레이 포인터·가상 캐럿·선택 영역 강조 및 cubic ease-out rAF 보간기 (PD-268).

(function (host) {
  "use strict";

  const SVG_NS = "http://www.w3.org/2000/svg";
  const LABEL = "코파일럿";
  // EasyOffice 고유 포인터 기하: 원점 (0,0) 촉, 14x18 비대칭 꼬리 화살표, 반지름 14 누름 고리
  const POINTER_WIDTH = 14;
  const POINTER_HEIGHT = 18;
  const ARROW_POINTS = "0,0 0,16 4,12 7,17 9,16 6,11 12,9";
  const LABEL_PADDING_X = 6;
  const LABEL_PADDING_Y = 3;
  const INACTIVE_ALPHA = 0.35;
  const DOWN_RING_RADIUS = 14;

  const cubicEaseOut = (t) => 1 - (1 - t) ** 3;

  /** 뷰포트 안에서 포인터가 서는 clamped 좌표와 화면 밖 이탈 여부를 계산한다. */
  function clampPointer(x, y, width, height) {
    const maxX = Math.max(0, width - POINTER_WIDTH);
    const maxY = Math.max(0, height - POINTER_HEIGHT);
    const isOutOfBounds = x < 0 || x > maxX || y < 0 || y > maxY;
    return {
      x: Math.min(Math.max(x, 0), maxX),
      y: Math.min(Math.max(y, 0), maxY),
      isOutOfBounds,
    };
  }

  /** 단일 활성 rAF 트윈 스케줄러. 새 트윈이 시작되거나 취소되면 이전 프레임을 즉시 정리한다. */
  function createTweenRunner({ scheduler, now }) {
    let rafId = null;
    let active = null;

    const clearFrame = () => {
      if (rafId !== null) {
        scheduler.cancelAnimationFrame(rafId);
        rafId = null;
      }
    };

    const tick = () => {
      rafId = null;
      const job = active;
      if (!job) return;
      const curNow = now();
      const elapsed = Math.max(0, curNow - job.startMs);
      const progress = Math.min(1, elapsed / job.duration);
      let alive = false;
      try {
        alive = Boolean(job.step(progress, curNow - job.prevMs));
      } catch (err) {
        if (active === job) { active = null; job.onAbort?.(err); }
        return;
      }
      if (active !== job) return;
      job.prevMs = curNow;
      if (!alive || progress >= 1) {
        active = null;
        job.onFinish?.();
        return;
      }
      rafId = scheduler.requestAnimationFrame(tick);
    };

    return {
      isRunning: () => active !== null,
      cancel() {
        clearFrame();
        const dropped = active;
        active = null;
        dropped?.onCancel?.();
      },
      start(duration, step, { onFinish, onCancel, onAbort } = {}) {
        this.cancel();
        const t0 = now();
        const job = { duration, startMs: t0, prevMs: t0, step, onFinish, onCancel, onAbort };
        active = job;
        let cont = false;
        try {
          cont = Boolean(step(0, 0));
        } catch (err) {
          if (active === job) { active = null; onAbort?.(err); }
          return;
        }
        if (active !== job) return;
        if (!cont || duration <= 0) {
          active = null;
          onFinish?.();
          return;
        }
        rafId = scheduler.requestAnimationFrame(tick);
      },
    };
  }

  function svgElement(document, tag, attrs) {
    const el = document.createElementNS(SVG_NS, tag);
    for (const [name, value] of Object.entries(attrs)) el.setAttribute(name, String(value));
    return el;
  }

  function createCopilotCursor({ document, win = host, now, scheduler, label = LABEL } = {}) {
    const clock = now || (() => (win.performance?.now ? win.performance.now() : Date.now()));
    const frames = scheduler || {
      requestAnimationFrame: (fn) => (win.requestAnimationFrame ? win.requestAnimationFrame(fn) : win.setTimeout(fn, 16)),
      cancelAnimationFrame: (id) => (win.cancelAnimationFrame ? win.cancelAnimationFrame(id) : win.clearTimeout(id)),
    };
    const runner = createTweenRunner({ scheduler: frames, now: clock });

    const layer = document.createElement("div");
    layer.id = "eo-copilot-cursor-layer";
    layer.className = "eo-copilot-cursor-layer eo-copilot-transient";
    layer.setAttribute("aria-hidden", "true");
    layer.hidden = true;
    const selectionLayer = document.createElement("div");
    selectionLayer.className = "eo-copilot-selection-layer";
    const caret = document.createElement("div");
    caret.className = "eo-copilot-text-caret";
    caret.hidden = true;
    const pointer = document.createElement("div");
    pointer.className = "eo-copilot-pointer";
    const arrow = svgElement(document, "svg", { width: POINTER_WIDTH, height: POINTER_HEIGHT, viewBox: `0 0 ${POINTER_WIDTH} ${POINTER_HEIGHT}`, "aria-hidden": "true" });
    arrow.setAttribute("class", "eo-copilot-arrow");
    arrow.appendChild(svgElement(document, "polygon", { class: "eo-copilot-arrow-outline", points: ARROW_POINTS }));
    arrow.appendChild(svgElement(document, "polygon", { class: "eo-copilot-arrow-body", points: ARROW_POINTS }));
    const ring = svgElement(document, "svg", { width: DOWN_RING_RADIUS * 2, height: DOWN_RING_RADIUS * 2, viewBox: `${-DOWN_RING_RADIUS} ${-DOWN_RING_RADIUS} ${DOWN_RING_RADIUS * 2} ${DOWN_RING_RADIUS * 2}`, "aria-hidden": "true" });
    ring.setAttribute("class", "eo-copilot-ring");
    ring.appendChild(svgElement(document, "circle", { class: "eo-copilot-ring-outline", cx: 0, cy: 0, r: DOWN_RING_RADIUS }));
    ring.appendChild(svgElement(document, "circle", { class: "eo-copilot-ring-body", cx: 0, cy: 0, r: DOWN_RING_RADIUS }));
    ring.setAttribute("hidden", "");
    const name = document.createElement("span");
    name.className = "eo-copilot-label";
    name.textContent = label;
    for (const part of [ring, arrow, name]) pointer.appendChild(part);
    for (const part of [selectionLayer, caret, pointer]) layer.appendChild(part);

    let position = { x: 0, y: 0 };
    let installed = false;

    function viewport() {
      const root = document.documentElement;
      return {
        width: Number(win.innerWidth) || root?.clientWidth || 1280,
        height: Number(win.innerHeight) || root?.clientHeight || 800,
      };
    }

    function render() {
      const { width, height } = viewport();
      const placed = clampPointer(position.x, position.y, width, height);
      pointer.style.setProperty("transform", `translate(${placed.x}px, ${placed.y}px)`);
      pointer.classList.toggle("is-off", placed.isOutOfBounds);
      name.hidden = placed.isOutOfBounds;
    }

    function install() {
      if (installed) return;
      installed = true;
      (document.body || document.documentElement).appendChild(layer);
    }

    function setPosition(x, y) {
      position = { x, y };
      render();
    }

    return {
      get element() { return layer; },
      get position() { return { ...position }; },
      get alpha() { return INACTIVE_ALPHA; },
      get timing() { return { now: clock, requestAnimationFrame: frames.requestAnimationFrame, cancelAnimationFrame: frames.cancelAnimationFrame }; },
      show() {
        install();
        layer.hidden = false;
        render();
      },
      hide() {
        runner.cancel();
        layer.hidden = true;
        selectionLayer.replaceChildren();
        caret.hidden = true;
        ring.setAttribute("hidden", "");
      },
      destroy() {
        runner.cancel();
        layer.remove();
        installed = false;
      },
      place: setPosition,
      moveTo(x, y, { duration } = {}) {
        const from = { ...position };
        const distance = Math.hypot(x - from.x, y - from.y);
        const total = duration ?? Math.min(620, Math.max(160, 120 + distance * 0.8));
        if (total <= 0 || distance === 0) {
          runner.cancel();
          setPosition(x, y);
          return Promise.resolve(true);
        }
        return this.animate(total, (eased) => setPosition(from.x + (x - from.x) * eased, from.y + (y - from.y) * eased));
      },
      animate(duration, step) {
        return new Promise((resolve, reject) => {
          runner.start(duration, (progress) => {
            step(cubicEaseOut(progress));
            return progress < 1;
          }, {
            onFinish: () => resolve(true),
            onCancel: () => resolve(false),
            onAbort: (err) => reject(err),
          });
        });
      },
      interrupt: () => runner.cancel(),
      press(down) {
        if (down) ring.removeAttribute("hidden");
        else ring.setAttribute("hidden", "");
      },
      setSelection(rects) {
        if (!Array.isArray(rects) || rects.length === 0) {
          selectionLayer.replaceChildren();
          return;
        }
        const boxes = [];
        for (const r of rects) {
          if (!(r && r.width > 0 && r.height > 0)) continue;
          const el = document.createElement("div");
          el.className = "eo-copilot-selection";
          el.style.setProperty("left", `${r.left}px`);
          el.style.setProperty("top", `${r.top}px`);
          el.style.setProperty("width", `${r.width}px`);
          el.style.setProperty("height", `${r.height}px`);
          boxes.push(el);
        }
        selectionLayer.replaceChildren(...boxes);
      },
      setCaret(rect) {
        if (!rect) {
          caret.hidden = true;
          return;
        }
        caret.hidden = false;
        caret.style.setProperty("left", `${rect.left}px`);
        caret.style.setProperty("top", `${rect.top}px`);
        caret.style.setProperty("height", `${rect.height || 16}px`);
      },
      setIdle(idle) {
        caret.classList.toggle("is-idle", Boolean(idle));
      },
    };
  }

  host.__EASYOFFICE_COPILOT_CURSOR__ = Object.freeze({
    LABEL, POINTER_WIDTH, POINTER_HEIGHT, ARROW_POINTS, LABEL_PADDING_X, LABEL_PADDING_Y, INACTIVE_ALPHA, DOWN_RING_RADIUS,
    cubicEaseOut, clampPointer, createTweenRunner, createCopilotCursor,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
