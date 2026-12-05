(function (host) {
  "use strict";

  // 이동 경로 of the slide editor's animations (PD-408): the effects of the "이동 경로" menu (a line down, up, left or right, a circle,
  // a square, a triangle, and a custom path drawn on the slide by clicking its points) and the sampling of a path for the show.
  // A path is the text of `p:animMotion` (ECMA-376 Part 1 19.5.80: `M x y`, `L x y`, `C x1 y1 x2 y2 x y`, `Z`, `E`) in fractions of the
  // slide size, relative to the object's own place: the object is moved by the offset the path gives at each moment.
  // Reuse (구현 원칙 3단계): (1) no maintained library records a path drawn on a slide; (2) the animation list of `slide-anim.js`, the
  // canvas' selection and the file engine's path text are used as they are; (3) the presets, the drawing and the sampling are written
  // here (a cubic segment is sampled by its Bernstein form, the same curve the file formats name).
  const LINE = 0.25;
  const CURVE_STEPS = 16;
  const DRAW_MIN_POINTS = 2;
  const MAX_DRAWN_POINTS = 64;
  const DEFAULT_MS = 2000;
  const KAPPA = 0.5523;
  const RADIUS_X = 0.08;
  const RADIUS_Y = (RADIUS_X * 16) / 9;
  const f = (v) => String(Math.round(v * 1e6) / 1e6 + 0);

  const circle = () => {
    const [rx, ry, k] = [RADIUS_X, RADIUS_Y, KAPPA];
    const p = (...v) => v.map(f).join(" ");
    return `M 0 0 C ${p(k * rx, 0, rx, ry - k * ry, rx, ry)} C ${p(rx, ry + k * ry, k * rx, 2 * ry, 0, 2 * ry)} C ${p(-k * rx, 2 * ry, -rx, ry + k * ry, -rx, ry)} C ${p(-rx, ry - k * ry, -k * rx, 0, 0, 0)} Z E`;
  };
  const PRESETS = Object.freeze({
    down: `M 0 0 L 0 ${LINE} E`,
    up: `M 0 0 L 0 ${-LINE} E`,
    left: `M 0 0 L ${-LINE} 0 E`,
    right: `M 0 0 L ${LINE} 0 E`,
    circle: circle(),
    square: `M 0 0 L ${RADIUS_X * 2} 0 L ${RADIUS_X * 2} ${RADIUS_Y * 2} L 0 ${RADIUS_Y * 2} L 0 0 Z E`,
    triangle: `M 0 0 L ${RADIUS_X} ${RADIUS_Y * 2} L ${-RADIUS_X} ${RADIUS_Y * 2} L 0 0 Z E`,
  });
  const LABELS = Object.freeze({
    down: "선: 아래로", up: "선: 위로", left: "선: 왼쪽", right: "선: 오른쪽", circle: "도형: 원", square: "도형: 사각형", triangle: "도형: 삼각형", custom: "사용자 지정 경로",
  });

  // The points of a path text as an offset polyline `[[x, y], ...]` (fractions); a cubic segment is sampled in `CURVE_STEPS` steps.
  function sample(path) {
    const tokens = String(path ?? "").trim().split(/\s+/);
    const points = [];
    let i = 0, cur = [0, 0], start = [0, 0];
    const num = (k) => Number(tokens[i + k]);
    while (i < tokens.length) {
      const cmd = tokens[i];
      if (cmd === "M" || cmd === "L") {
        cur = [num(1), num(2)];
        if (cmd === "M") start = cur;
        points.push(cur);
        i += 3;
      } else if (cmd === "C") {
        const [p1, p2, p3] = [[num(1), num(2)], [num(3), num(4)], [num(5), num(6)]];
        for (let s = 1; s <= CURVE_STEPS; s += 1) {
          const t = s / CURVE_STEPS, u = 1 - t;
          points.push([0, 1].map((a) => u * u * u * cur[a] + 3 * u * u * t * p1[a] + 3 * u * t * t * p2[a] + t * t * t * p3[a]));
        }
        cur = p3;
        i += 7;
      } else if (cmd === "Z") {
        points.push(start);
        cur = start;
        i += 1;
      } else break;
    }
    return points.filter((p) => p.every(Number.isFinite));
  }

  function createSlideAnimPath(deps, canvas) {
    const { document, pushUndoSnapshot, noteActivity } = deps;
    const ext = () => host.__EASYOFFICE_SLIDE_EXT__;
    const groupApi = () => host.__EASYOFFICE_SLIDE_GROUP__;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    let drawing = null;

    // Adds a motion path effect to each object selected (one per object or group).
    function add(path, label) {
      const slide = canvas.currentSlide();
      const ids = canvas.getSelectedIds();
      if (!slide || ids.length === 0) return say("개체를 먼저 선택하세요");
      const canonical = ext().canonicalPath(path);
      if (!canonical) return say("이동 경로를 만들 수 없습니다");
      pushUndoSnapshot(false);
      const targets = [...new Set(ids.map((id) => groupApi().topOf(slide, id)))];
      slide.anims = [...(slide.anims || []), ...targets.map((target) => ({ target, class: "path", effect: "motionPath", start: "onClick", durationMs: DEFAULT_MS, delayMs: 0, direction: "bottom", path: canonical }))];
      noteActivity();
      return say("애니메이션 추가: 이동 경로 " + label);
    }

    // ---- 사용자 지정 경로 -------------------------------------------------------------------------

    function stopDrawing() {
      drawing?.overlay.remove();
      drawing = null;
    }

    function paintDrawing() {
      const line = drawing.overlay.querySelector("polyline");
      line?.setAttribute("points", drawing.points.map((p) => p.join(",")).join(" "));
    }

    function finishDrawing() {
      const { points, center, size } = drawing;
      stopDrawing();
      if (points.length < DRAW_MIN_POINTS) return say("이동 경로를 취소했습니다");
      const rel = points.map(([x, y]) => [(x - center[0]) / size.w, (y - center[1]) / size.h]);
      const path = "M 0 0 " + rel.map(([x, y]) => `L ${f(x)} ${f(y)}`).join(" ") + " E";
      return add(path, LABELS.custom);
    }

    // The slide's own area takes the clicks: each is a point, a double click or Enter ends the path, Esc leaves it.
    function startDrawing() {
      const stage = document.getElementById("slide-stage-box");
      const el = canvas.getSelectedElement();
      if (!stage || !el) return say("개체를 먼저 선택하세요");
      stopDrawing();
      const size = canvas.stageSize();
      const overlay = document.createElement("div");
      overlay.className = "slide-path-draw";
      overlay.tabIndex = 0;
      const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.setAttribute("viewBox", `0 0 ${size.w} ${size.h}`);
      svg.setAttribute("preserveAspectRatio", "none");
      svg.appendChild(document.createElementNS("http://www.w3.org/2000/svg", "polyline"));
      overlay.appendChild(svg);
      stage.appendChild(overlay);
      const center = [el.x + el.w / 2, el.y + el.h / 2];
      drawing = { overlay, points: [center], center, size };
      paintDrawing();
      overlay.focus();
      overlay.addEventListener("click", (ev) => {
        if (ev.detail > 1 || drawing.points.length > MAX_DRAWN_POINTS) return;
        const r = host.__EASYOFFICE_ZOOM__?.screenRect(overlay) ?? overlay.getBoundingClientRect();
        drawing.points.push([((ev.clientX - r.left) / (r.width || 1)) * size.w, ((ev.clientY - r.top) / (r.height || 1)) * size.h]);
        paintDrawing();
      });
      overlay.addEventListener("dblclick", () => finishDrawing());
      overlay.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") finishDrawing();
        else if (ev.key === "Escape") stopDrawing();
        else return;
        ev.preventDefault();
        ev.stopPropagation();
      });
      say("경로의 점을 차례로 누르세요. 두 번 누르거나 Enter를 누르면 끝납니다");
    }

    function run(act) {
      const m = /^anim-path:(\w+)$/.exec(act);
      if (!m || !Object.hasOwn(LABELS, m[1])) return false;
      if (m[1] === "custom") startDrawing();
      else add(PRESETS[m[1]], LABELS[m[1]]);
      return true;
    }

    return { bind() {}, run, closeAll: stopDrawing, onRender: () => {} };
  }

  host.__EASYOFFICE_SLIDE_ANIM_PATH__ = { PRESETS, LABELS, sample };
  host.__EASYOFFICE_CREATE_SLIDE_ANIM_PATH__ = createSlideAnimPath;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
