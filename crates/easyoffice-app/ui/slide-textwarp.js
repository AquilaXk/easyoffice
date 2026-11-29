// 참조 구현 (reference implementation): ECMA-376 Part 1 (5th edition, December 2016) 20.1.9.11 `gd` (the guide formula operators:
// `*/`, `+-`, `+/`, `?:`, `abs`, `at2`, `cat2`, `cos`, `max`, `min`, `mod`, `pin`, `sat2`, `sin`, `sqrt`, `tan`, `val`), 20.1.9.15
// `path` and 20.1.9.2 `arcTo` of `presetTextWarpDefinitions.xml` (table in `slide-textwarp-data.js`). See `THIRD_PARTY_NOTICES.md`.

(function (host) {
  "use strict";

  // The geometry of a WordArt text warp (PD-407). The guide formulas and the path lists are the specification's, evaluated as it
  // writes them: the built-in guides (`wd2`, `cd2`, ...), the adjust values, then every `gd` in order. The path commands become an
  // SVG path (`d`) and a polyline, and the text of each line is laid on the curve that lies between the boundary paths of the
  // preset (one path: the baseline; two or more: the lines sit at equal steps between the first and the last).
  // Reuse (구현 원칙 3단계): (1) no maintained library draws the preset text warps in a browser; (2) SVG `textPath` sets the
  // glyphs along a curve, so nothing else is needed for that; (3) the formulas and paths are the specification's data; the one
  // thing not in the specification is how a text of several lines is set between the boundaries, which is the equal-step rule above
  // (the presentation program warps the glyph outlines of the whole block; this editor sets each line on one curve).
  const ANGLE_UNIT = 60000;
  const RAD = Math.PI / (180 * ANGLE_UNIT);
  const MAX_ADJ = 21600000;
  const SAMPLES = 48;
  const MIN_BOX = 1;
  const MAX_BOX = 100000;
  const BASELINE_DROP = 0.35;
  const LINE_FACTOR = 1.2;
  const SVG_NS = "http://www.w3.org/2000/svg";
  const XLINK_NS = "http://www.w3.org/1999/xlink";
  const NUMBER = /^-?\d+(?:\.\d+)?$/;
  let uid = 0;

  const presets = () => host.__EASYOFFICE_TEXTWARP_DATA__ ?? {};
  const names = () => Object.keys(presets());

  // The built-in guides of a shape of `w` x `h` (ECMA-376 20.1.9.11: the ones the preset definitions use).
  function builtins(w, h) {
    const ss = Math.min(w, h);
    return {
      w, h, l: 0, t: 0, r: w, b: h, hc: w / 2, vc: h / 2, ss, ls: Math.max(w, h),
      wd2: w / 2, wd3: w / 3, wd4: w / 4, wd5: w / 5, wd6: w / 6, wd8: w / 8, wd10: w / 10, wd32: w / 32,
      hd2: h / 2, hd3: h / 3, hd4: h / 4, hd5: h / 5, hd6: h / 6, hd8: h / 8,
      ssd2: ss / 2, ssd4: ss / 4, ssd6: ss / 6, ssd8: ss / 8, ssd16: ss / 16, ssd32: ss / 32,
      cd2: 10800000, cd4: 5400000, cd8: 2700000, "3cd4": 16200000, "3cd8": 8100000, "5cd8": 13500000, "7cd8": 18900000,
    };
  }

  const finite = (v) => (Number.isFinite(v) ? v : 0);

  // One guide formula (`op arg arg arg`); a missing name reads as 0, a division by 0 as 0.
  function formula(text, env) {
    const [op, ...args] = String(text).trim().split(/\s+/);
    const v = (a) => (a === undefined ? 0 : NUMBER.test(a) ? Number(a) : finite(env[a]));
    const [x, y, z] = [v(args[0]), v(args[1]), v(args[2])];
    switch (op) {
      case "*/": return z === 0 ? 0 : (x * y) / z;
      case "+-": return x + y - z;
      case "+/": return z === 0 ? 0 : (x + y) / z;
      case "?:": return x > 0 ? y : z;
      case "abs": return Math.abs(x);
      case "at2": return Math.atan2(y, x) / RAD;
      case "cat2": return x * Math.cos(Math.atan2(z, y));
      case "cos": return x * Math.cos(y * RAD);
      case "max": return Math.max(x, y);
      case "min": return Math.min(x, y);
      case "mod": return Math.sqrt(x * x + y * y + z * z);
      case "pin": return y < x ? x : y > z ? z : y;
      case "sat2": return x * Math.sin(Math.atan2(z, y));
      case "sin": return x * Math.sin(y * RAD);
      case "sqrt": return Math.sqrt(Math.max(0, x));
      case "tan": return x * Math.tan(y * RAD);
      case "val": return x;
      default: return 0;
    }
  }

  // The guides of preset `name` for a box of `w` x `h`; `adj` overrides the adjust values by name (bounded as the engine's
  // `TextWarp::checked`). Null for a preset that is not in the table or a box outside the bounds.
  function evaluate(name, w, h, adj = {}) {
    const spec = Object.hasOwn(presets(), name) ? presets()[name] : null;
    if (!spec || !(w >= MIN_BOX && w <= MAX_BOX && h >= MIN_BOX && h <= MAX_BOX)) return null;
    const env = builtins(w, h);
    for (const [key, fmla] of spec.adj) {
      const given = Object.hasOwn(adj, key) ? Number(adj[key]) : NaN;
      env[key] = Number.isFinite(given) && Math.abs(given) <= MAX_ADJ ? given : formula(fmla, env);
    }
    for (const [key, fmla] of spec.gd) env[key] = formula(fmla, env);
    return { spec, env };
  }

  const point = (env, a, b) => [finite(NUMBER.test(a) ? Number(a) : env[a]), finite(NUMBER.test(b) ? Number(b) : env[b])];
  const num = (env, a) => finite(NUMBER.test(a) ? Number(a) : env[a]);
  const fix = (n) => Math.round(n * 100) / 100;

  // The arc of `arcTo` from the current point: the angles are the visual ones of the ellipse, the SVG arc wants the parametric ones.
  function arc(env, cur, c) {
    const [wR, hR, st, sw] = [num(env, c[1]), num(env, c[2]), num(env, c[3]) * RAD, num(env, c[4]) * RAD];
    if (!(wR > 0 && hR > 0)) return { d: "", pts: [cur], end: cur };
    const param = (a) => Math.atan2(wR * Math.sin(a), hR * Math.cos(a));
    const t1 = param(st);
    let sweep = param(st + sw) - t1;
    sweep += 2 * Math.PI * Math.round((sw - sweep) / (2 * Math.PI));
    const centre = [cur[0] - wR * Math.cos(t1), cur[1] - hR * Math.sin(t1)];
    const at = (t) => [centre[0] + wR * Math.cos(t), centre[1] + hR * Math.sin(t)];
    const pts = [];
    const steps = Math.max(2, Math.ceil(Math.abs(sweep) / (Math.PI / 32)));
    for (let i = 1; i <= steps; i += 1) pts.push(at(t1 + (sweep * i) / steps));
    const end = pts.at(-1);
    // An arc of a whole turn has the same start and end point, so it goes in two halves.
    const half = (t, e) => `A${fix(wR)} ${fix(hR)} 0 ${Math.abs(sweep / 2) > Math.PI ? 1 : 0} ${sweep > 0 ? 1 : 0} ${fix(e[0])} ${fix(e[1])}`;
    const mid = at(t1 + sweep / 2);
    const closes = Math.abs(sweep) > Math.PI && Math.hypot(end[0] - cur[0], end[1] - cur[1]) < 0.5;
    const d = closes ?`${half(0, mid)}${half(0, end)}` : `A${fix(wR)} ${fix(hR)} 0 ${Math.abs(sweep) > Math.PI ? 1 : 0} ${sweep > 0 ? 1 : 0} ${fix(end[0])} ${fix(end[1])}`;
    return { d, pts, end };
  }

  function bezier(points, steps) {
    const out = [];
    for (let i = 1; i <= steps; i += 1) {
      const u = i / steps;
      let p = points;
      while (p.length > 1) p = p.slice(1).map((q, k) => [p[k][0] + (q[0] - p[k][0]) * u, p[k][1] + (q[1] - p[k][1]) * u]);
      out.push(p[0]);
    }
    return out;
  }

  // One path of a preset as an SVG path (`d`) and the polyline of its points.
  function flatten(cmds, env) {
    let d = "", cur = [0, 0], start = [0, 0];
    const pts = [];
    for (const c of cmds) {
      switch (c[0]) {
        case "M": cur = start = point(env, c[1], c[2]); d += `M${fix(cur[0])} ${fix(cur[1])}`; pts.push(cur); break;
        case "L": cur = point(env, c[1], c[2]); d += `L${fix(cur[0])} ${fix(cur[1])}`; pts.push(cur); break;
        case "C": {
          const q = [point(env, c[1], c[2]), point(env, c[3], c[4]), point(env, c[5], c[6])];
          d += `C${q.map((p) => `${fix(p[0])} ${fix(p[1])}`).join(" ")}`;
          pts.push(...bezier([cur, ...q], 16));
          cur = q[2];
          break;
        }
        case "Q": {
          const q = [point(env, c[1], c[2]), point(env, c[3], c[4])];
          d += `Q${q.map((p) => `${fix(p[0])} ${fix(p[1])}`).join(" ")}`;
          pts.push(...bezier([cur, ...q], 12));
          cur = q[1];
          break;
        }
        case "A": {
          const a = arc(env, cur, c);
          d += a.d;
          pts.push(...a.pts);
          cur = a.end;
          break;
        }
        default: d += "Z"; cur = start; pts.push(start);
      }
    }
    return { d, pts };
  }

  // The point at fraction `u` (0..1) of a polyline's length.
  function curveOf(pts) {
    const len = [0];
    for (let i = 1; i < pts.length; i += 1) len.push(len[i - 1] + Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]));
    const total = len.at(-1) || 1;
    return (u) => {
      const target = Math.max(0, Math.min(1, u)) * total;
      let i = 1;
      while (i < pts.length - 1 && len[i] < target) i += 1;
      const span = len[i] - len[i - 1] || 1;
      const f = Math.max(0, Math.min(1, (target - len[i - 1]) / span));
      return pts.length < 2 ? pts[0] : [pts[i - 1][0] + (pts[i][0] - pts[i - 1][0]) * f, pts[i - 1][1] + (pts[i][1] - pts[i - 1][1]) * f];
    };
  }

  // The SVG path of the baseline of each of `lines` lines of `fontPx`-high text in a `w` x `h` box warped to `preset`; null when the
  // preset is unknown or has no path. A baseline sits `BASELINE_DROP` of the font size under the middle of its band, so the glyphs
  // are centred in it.
  function baselines(preset, w, h, adj, lines, fontPx) {
    const ev = evaluate(preset, w, h, adj);
    const paths = ev?.spec.paths.map((cmds) => flatten(cmds, ev.env)).filter((p) => p.pts.length > 1);
    if (!paths?.length) return null;
    const curves = paths.map((p) => curveOf(p.pts));
    const out = [];
    for (let k = 0; k < lines; k += 1) {
      const pts = [];
      const s = paths.length === 1 ? 0 : ((k + 0.5) / lines) * (paths.length - 1);
      const i = Math.min(paths.length - 2, Math.floor(s));
      const f = s - i;
      for (let j = 0; j < SAMPLES; j += 1) {
        const u = j / (SAMPLES - 1);
        const a = curves[Math.max(0, i)](u);
        const b = paths.length === 1 ? a : curves[i + 1](u);
        pts.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
      }
      const shift = paths.length === 1 ? (k - (lines - 1) / 2) * fontPx * LINE_FACTOR : 0;
      const d = pts.map((p, j) => {
        const n = pts[Math.min(pts.length - 1, j + 1)], o = pts[Math.max(0, j - 1)];
        const len = Math.hypot(n[0] - o[0], n[1] - o[1]) || 1;
        const x = p[0] - ((n[1] - o[1]) / len) * fontPx * BASELINE_DROP;
        const y = p[1] + ((n[0] - o[0]) / len) * fontPx * BASELINE_DROP + shift;
        return `${j === 0 ? "M" : "L"}${fix(x)} ${fix(y)}`;
      }).join("");
      out.push(d);
    }
    out.anchor = anchorOf(paths[0].pts);
    return out;
  }

  // Where along a baseline the text is centred: the middle of an open path, the top of a path that closes on itself (a circle starts
  // at the side its angle gives, and its text sits on the top).
  function anchorOf(pts) {
    let total = 0, along = 0, top = 0, topAt = 0;
    for (let i = 1; i < pts.length; i += 1) {
      total += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
      if (pts[i][1] < pts[top][1] - 1e-9) {
        top = i;
        topAt = total;
      }
    }
    along = Math.hypot(pts[0][0] - pts.at(-1)[0], pts[0][1] - pts.at(-1)[1]);
    return total > 0 && along < total * 0.01 ? topAt / total : 0.5;
  }

  const svg = (document, name, attrs = {}) => {
    const node = document.createElementNS(SVG_NS, name);
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
    return node;
  };

  // The `svg` of `text` (a line per `\n`) warped to `preset` in a `w` x `h` box (the units of the slide, points); the text takes the
  // color and the typeface of the element it sits in (`currentColor`, `inherit`). Null when the preset gives no path.
  function build(document, { preset, adj, w, h, text, fontPt }) {
    const lines = String(text ?? "").split("\n");
    const paths = baselines(preset, w, h, adj, lines.length, fontPt);
    if (!paths) return null;
    const root = svg(document, "svg", { viewBox: `0 0 ${fix(w)} ${fix(h)}`, class: "slide-warp", "aria-hidden": "true", preserveAspectRatio: "none" });
    const defs = svg(document, "defs");
    root.appendChild(defs);
    uid += 1;
    lines.forEach((line, k) => {
      const id = `eo-warp-${uid}-${k}`;
      defs.appendChild(svg(document, "path", { id, d: paths[k] }));
      const t = svg(document, "text", { "font-size": fontPt, fill: "currentColor", "text-anchor": "middle" });
      const run = svg(document, "textPath", { href: "#" + id, startOffset: Math.round(paths.anchor * 1000) / 10 + "%" });
      run.setAttributeNS(XLINK_NS, "xlink:href", "#" + id);
      run.textContent = line;
      t.appendChild(run);
      root.appendChild(t);
    });
    return root;
  }

  host.__EASYOFFICE_SLIDE_TEXTWARP__ = { names, evaluate, formula, builtins, flatten, baselines, build, arc, MAX_ADJ };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
