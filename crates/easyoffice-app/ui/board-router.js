// EasyOffice 보드 연결선 라우터 — Hanan 직교 가시성 격자(4진 최소 힙 A*)·해석적 3차 Hermite 제어점·모서리 원호 보간·그래프 위상 분석 (PD-260).

(function (host) {
  "use strict";

  const STUB = 18;
  const PAD = 14;
  const TURN_PENALTY = 28;
  const MAX_GRID_AXIS = 48;
  const CORRIDOR_MARGIN = 180;
  const MAX_CORRIDOR_OBSTACLES = 16;
  const MAX_ASTAR_POPS = 12000;
  const DEFAULT_CURVATURE = 0.25;
  const DEFAULT_BEND_RADIUS = 5;
  const EPS = 0.01;
  const DEDUP_THRESHOLD = 0.05;

  // 방향 인덱스: 0=위(UP), 1=오른쪽(RIGHT), 2=아래(DOWN), 3=왼쪽(LEFT). 반대 방향은 (dir ^ 2).
  const DIR_UP = 0;
  const DIR_RIGHT = 1;
  const DIR_DOWN = 2;
  const DIR_LEFT = 3;
  const STEP_DX = [0, 1, 0, -1];
  const STEP_DY = [-1, 0, 1, 0];

  const VALID_PORTS = new Set(["top", "right", "bottom", "left"]);
  const PORT_VECTORS = Object.freeze({
    top: Object.freeze({ nx: 0, ny: -1, dir: DIR_UP }),
    right: Object.freeze({ nx: 1, ny: 0, dir: DIR_RIGHT }),
    bottom: Object.freeze({ nx: 0, ny: 1, dir: DIR_DOWN }),
    left: Object.freeze({ nx: -1, ny: 0, dir: DIR_LEFT }),
  });

  const round2 = (v) => Math.round((Number(v) || 0) * 100) / 100;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const ascNum = (a, b) => a - b;
  const manhattan = (ax, ay, bx, by) => Math.abs(ax - bx) + Math.abs(ay - by);

  function rectOf(node) {
    const x = Number(node?.x) || 0, y = Number(node?.y) || 0;
    const w = Math.max(1, Number(node?.w) || 1), h = Math.max(1, Number(node?.h) || 1);
    return { id: String(node?.id ?? ""), x, y, w, h, x0: x, y0: y, x1: x + w, y1: y + h, cx: x + w * 0.5, cy: y + h * 0.5 };
  }

  function portAnchor(node, port) {
    const b = rectOf(node);
    const key = VALID_PORTS.has(port) ? port : "right";
    const vec = PORT_VECTORS[key];
    if (key === "top") return { x: round2(b.cx), y: round2(b.y0), nx: vec.nx, ny: vec.ny, dir: vec.dir, port: key };
    if (key === "bottom") return { x: round2(b.cx), y: round2(b.y1), nx: vec.nx, ny: vec.ny, dir: vec.dir, port: key };
    if (key === "left") return { x: round2(b.x0), y: round2(b.cy), nx: vec.nx, ny: vec.ny, dir: vec.dir, port: key };
    return { x: round2(b.x1), y: round2(b.cy), nx: vec.nx, ny: vec.ny, dir: vec.dir, port: key };
  }

  function pickFacingPort(anchor, targetRect) {
    const refX = anchor.x + anchor.nx * STUB, refY = anchor.y + anchor.ny * STUB;
    let chosen = "left", minCost = Infinity;
    for (const key of ["top", "right", "bottom", "left"]) {
      const cand = portAnchor(targetRect, key);
      const dx = refX - cand.x, dy = refY - cand.y;
      const dot = cand.nx * dx + cand.ny * dy;
      const cost = Math.abs(dx) + Math.abs(dy) + (dot >= 0 ? 0 : 120);
      if (cost < minCost) { minCost = cost; chosen = key; }
    }
    return chosen;
  }

  function resolveAnchorPorts(fromNode, toNode, fromPort = "auto", toPort = "auto") {
    const a = rectOf(fromNode), b = rectOf(toNode);
    let fp = VALID_PORTS.has(fromPort) ? fromPort : "auto";
    let tp = VALID_PORTS.has(toPort) ? toPort : "auto";
    if (fp === "auto" && tp === "auto") {
      const dx = b.cx - a.cx, dy = b.cy - a.cy;
      if (Math.abs(dx) - (a.w + b.w) * 0.5 >= Math.abs(dy) - (a.h + b.h) * 0.5) {
        fp = dx >= 0 ? "right" : "left"; tp = dx >= 0 ? "left" : "right";
      } else {
        fp = dy >= 0 ? "bottom" : "top"; tp = dy >= 0 ? "top" : "bottom";
      }
    } else if (fp === "auto") fp = pickFacingPort(portAnchor(b, tp), a);
    else if (tp === "auto") tp = pickFacingPort(portAnchor(a, fp), b);
    return { fromPort: fp, toPort: tp, from: portAnchor(a, fp), to: portAnchor(b, tp) };
  }

  // 캐시 친화적 4진 최소 힙 (부모 (i-1)>>2, 자식 4*i+1..4) + O(log_4 N) decrease-key
  class QuaternaryMinHeap {
    constructor(capacityHint) {
      this.keys = new Float64Array(capacityHint);
      this.slots = new Int32Array(Math.min(capacityHint, 1024));
      this.pos = new Int32Array(capacityHint).fill(-1);
      this.count = 0;
    }
    size() { return this.count; }
    insert(id, key) {
      this.keys[id] = key;
      if (this.count >= this.slots.length) {
        const grown = new Int32Array(this.slots.length * 2);
        grown.set(this.slots);
        this.slots = grown;
      }
      const idx = this.count++;
      this.slots[idx] = id;
      this.pos[id] = idx;
      this.siftUp(idx);
    }
    decreaseKey(id, key) {
      this.keys[id] = key;
      const idx = this.pos[id];
      if (idx >= 0) this.siftUp(idx);
      else this.insert(id, key);
    }
    extractMin() {
      if (this.count === 0) return -1;
      const minId = this.slots[0];
      this.pos[minId] = -1;
      const tail = --this.count;
      if (tail > 0) {
        const swapId = this.slots[tail];
        this.slots[0] = swapId;
        this.pos[swapId] = 0;
        this.siftDown(0);
      }
      return minId;
    }
    siftUp(idx) {
      const id = this.slots[idx], k = this.keys[id];
      let i = idx;
      while (i > 0) {
        const p = (i - 1) >> 2, pid = this.slots[p];
        if (k >= this.keys[pid]) break;
        this.slots[i] = pid; this.pos[pid] = i; i = p;
      }
      this.slots[i] = id; this.pos[id] = i;
    }
    siftDown(idx) {
      const n = this.count, id = this.slots[idx], k = this.keys[id];
      let i = idx;
      for (;;) {
        const firstChild = (i << 2) + 1;
        if (firstChild >= n) break;
        const lastChild = Math.min(n, firstChild + 4);
        let bestIdx = -1, bestKey = k;
        for (let c = firstChild; c < lastChild; c += 1) {
          const ck = this.keys[this.slots[c]];
          if (ck < bestKey) { bestKey = ck; bestIdx = c; }
        }
        if (bestIdx < 0) break;
        const cid = this.slots[bestIdx];
        this.slots[i] = cid; this.pos[cid] = i; i = bestIdx;
      }
      this.slots[i] = id; this.pos[id] = i;
    }
  }

  // 벡터 투영 기반 허용 직교 휴리스틱 (방향·진입축 일치 여부에 따른 최소 필요 회전 수)
  function orthoTurnLowerBound(dx, dy, curDir, targetDir) {
    if (Math.abs(dx) < EPS && Math.abs(dy) < EPS) return curDir === targetDir ? 0 : 2;
    const vx = STEP_DX[curDir], vy = STEP_DY[curDir];
    const forward = dx * vx + dy * vy;
    const side = Math.abs(dx * vy - dy * vx);
    if (forward > EPS && side < EPS) return curDir === targetDir ? 0 : 1;
    if ((curDir ^ targetDir) === 2) return 2;
    if (curDir === targetDir) return forward >= -EPS ? 2 : 4;
    const tx = STEP_DX[targetDir], ty = STEP_DY[targetDir];
    const alignedGoal = dx * tx + dy * ty > EPS;
    return forward >= -EPS && alignedGoal ? 1 : 3;
  }

  const strictlyInside = (x, y, box) => x > box.x0 + EPS && x < box.x1 - EPS && y > box.y0 + EPS && y < box.y1 - EPS;

  function segHitsBoxStrict(ax, ay, bx, by, box) {
    if (Math.abs(ax - bx) < EPS) {
      return ax > box.x0 + EPS && ax < box.x1 - EPS && Math.min(Math.max(ay, by), box.y1) - Math.max(Math.min(ay, by), box.y0) > EPS;
    }
    if (Math.abs(ay - by) < EPS) {
      return ay > box.y0 + EPS && ay < box.y1 - EPS && Math.min(Math.max(ax, bx), box.x1) - Math.max(Math.min(ax, bx), box.x0) > EPS;
    }
    return false;
  }

  function findFirstBlockedBox(points, boxes) {
    for (let i = 0; i < points.length - 1; i += 1) {
      const p = points[i], q = points[i + 1];
      for (let b = 0; b < boxes.length; b += 1) {
        if (segHitsBoxStrict(p.x, p.y, q.x, q.y, boxes[b])) return boxes[b];
      }
    }
    return null;
  }

  function compressAxisCoords(values, pinned, maxCount) {
    const sorted = values.filter(Number.isFinite).sort(ascNum);
    const uniq = [];
    for (let i = 0; i < sorted.length; i += 1) {
      const v = round2(sorted[i]);
      if (uniq.length === 0 || Math.abs(v - uniq[uniq.length - 1]) > DEDUP_THRESHOLD) uniq.push(v);
    }
    if (uniq.length <= maxCount) return uniq;
    const must = new Set([uniq[0], uniq[uniq.length - 1]]);
    for (const p of pinned) {
      if (!Number.isFinite(p)) continue;
      let best = uniq[0], bestD = Infinity;
      for (let i = 0; i < uniq.length; i += 1) {
        const d = Math.abs(uniq[i] - p);
        if (d < bestD) { bestD = d; best = uniq[i]; }
      }
      must.add(best);
    }
    const extra = uniq.filter((v) => !must.has(v));
    const room = Math.max(0, maxCount - must.size);
    const out = Array.from(must);
    if (room > 0 && extra.length > 0) {
      const stride = extra.length / room;
      for (let k = 0; k < room; k += 1) out.push(extra[Math.min(extra.length - 1, Math.floor(k * stride))]);
    }
    return out.sort(ascNum);
  }

  function pointToSegSq(px, py, ax, ay, bx, by) {
    const dx = bx - ax, dy = by - ay, lenSq = dx * dx + dy * dy;
    if (lenSq <= EPS) return (px - ax) * (px - ax) + (py - ay) * (py - ay);
    const t = clamp(((px - ax) * dx + (py - ay) * dy) / lenSq, 0, 1);
    const rx = ax + t * dx - px, ry = ay + t * dy - py;
    return rx * rx + ry * ry;
  }

  function pickCorridorObstacles(allBoxes, s1, e1, forcedIds) {
    const minX = Math.min(s1.x, e1.x) - CORRIDOR_MARGIN, maxX = Math.max(s1.x, e1.x) + CORRIDOR_MARGIN;
    const minY = Math.min(s1.y, e1.y) - CORRIDOR_MARGIN, maxY = Math.max(s1.y, e1.y) + CORRIDOR_MARGIN;
    const list = [];
    for (let i = 0; i < allBoxes.length; i += 1) {
      const b = allBoxes[i], forced = forcedIds.has(b.id);
      if (!forced && (b.x1 < minX || b.x0 > maxX || b.y1 < minY || b.y0 > maxY)) continue;
      list.push({ b, score: forced ? -1 : pointToSegSq(b.cx, b.cy, s1.x, s1.y, e1.x, e1.y) });
    }
    list.sort((u, v) => u.score - v.score);
    return list.slice(0, Math.max(MAX_CORRIDOR_OBSTACLES, forcedIds.size + 4)).map((it) => it.b);
  }

  function nearestAxisIdx(arr, val) {
    let lo = 0, hi = arr.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1, d = arr[mid] - val;
      if (Math.abs(d) <= 0.06) return mid;
      if (d < 0) lo = mid + 1; else hi = mid - 1;
    }
    let best = 0, bestD = Infinity;
    for (let i = 0; i < arr.length; i += 1) {
      const d = Math.abs(arr[i] - val);
      if (d < bestD) { bestD = d; best = i; }
    }
    return best;
  }

  function buildVisibilityEdgeMask(xs, ys, blockers) {
    const nx = xs.length, ny = ys.length, mask = new Uint8Array(nx * ny);
    for (let iy = 0; iy < ny; iy += 1) {
      const y = ys[iy];
      for (let ix = 0; ix < nx; ix += 1) {
        const cell = iy * nx + ix;
        if (ix + 1 < nx) {
          const xA = xs[ix], xB = xs[ix + 1], mx = (xA + xB) * 0.5;
          for (let k = 0; k < blockers.length; k += 1) {
            const box = blockers[k];
            if (strictlyInside(mx, y, box) || (y > box.y0 + EPS && y < box.y1 - EPS && Math.min(xB, box.x1) - Math.max(xA, box.x0) > EPS)) {
              mask[cell] |= 1; break;
            }
          }
        }
        if (iy + 1 < ny) {
          const x = xs[ix], yA = ys[iy], yB = ys[iy + 1], my = (yA + yB) * 0.5;
          for (let k = 0; k < blockers.length; k += 1) {
            const box = blockers[k];
            if (strictlyInside(x, my, box) || (x > box.x0 + EPS && x < box.x1 - EPS && Math.min(yB, box.y1) - Math.max(yA, box.y0) > EPS)) {
              mask[cell] |= 2; break;
            }
          }
        }
      }
    }
    return mask;
  }

  function searchHananGrid(xs, ys, blockers, fromPt, s1, e1, toPt, turnPenalty) {
    const nx = xs.length, ny = ys.length;
    const sIx = nearestAxisIdx(xs, s1.x), sIy = nearestAxisIdx(ys, s1.y);
    const eIx = nearestAxisIdx(xs, e1.x), eIy = nearestAxisIdx(ys, e1.y);
    const sx = xs[sIx], sy = ys[sIy], gx = xs[eIx], gy = ys[eIy];
    const edgeMask = buildVisibilityEdgeMask(xs, ys, blockers);

    const startDir = fromPt.dir;
    const goalEntryDir = toPt.dir ^ 2;
    const bendCost = Math.max(turnPenalty, manhattan(sx, sy, gx, gy) * 0.25);

    const totalStates = nx * ny * 4;
    const gScore = new Float64Array(totalStates).fill(Infinity);
    const prev = new Int32Array(totalStates).fill(-1);
    const seen = new Uint8Array(totalStates);
    const done = new Uint8Array(totalStates);
    const pq = new QuaternaryMinHeap(totalStates);

    const startCell = sIy * nx + sIx, goalCell = eIy * nx + eIx;
    const startState = (startCell << 2) | startDir;
    gScore[startState] = 0;
    seen[startState] = 1;
    pq.insert(startState, manhattan(sx, sy, gx, gy) + orthoTurnLowerBound(gx - sx, gy - sy, startDir, goalEntryDir) * bendCost * 0.5);

    let bestState = -1, bestCost = Infinity, pops = 0;
    while (pq.size() > 0 && pops < MAX_ASTAR_POPS) {
      const u = pq.extractMin();
      if (u < 0 || done[u]) continue;
      done[u] = 1;
      pops += 1;

      const uDir = u & 3, cell = u >> 2, iy = (cell / nx) | 0, ix = cell - iy * nx, ug = gScore[u];
      if (ug >= bestCost) break;

      if (cell === goalCell) {
        if (uDir === toPt.dir) {
          // If startCell === goalCell with an aligned outward port, fall through once to expand a U-turn detour.
          if (ug > 0) continue;
        } else {
          const finishCost = ug + (uDir === goalEntryDir ? 0 : bendCost);
          if (finishCost < bestCost) { bestCost = finishCost; bestState = u; }
          continue;
        }
      }

      const oppDir = uDir ^ 2;
      for (let d = 0; d < 4; d += 1) {
        if (d === oppDir) continue;
        const nix = ix + STEP_DX[d], niy = iy + STEP_DY[d];
        if (nix < 0 || nix >= nx || niy < 0 || niy >= ny) continue;
        if (d === DIR_RIGHT && (edgeMask[cell] & 1)) continue;
        if (d === DIR_LEFT && (edgeMask[iy * nx + nix] & 1)) continue;
        if (d === DIR_DOWN && (edgeMask[cell] & 2)) continue;
        if (d === DIR_UP && (edgeMask[niy * nx + ix] & 2)) continue;

        const nCell = niy * nx + nix;
        if (nCell === startCell && d === (startDir ^ 2)) continue;
        const v = (nCell << 2) | d;
        if (done[v]) continue;

        const nxp = xs[nix], nyp = ys[niy];
        const ng = ug + manhattan(nxp, nyp, xs[ix], ys[iy]) + (uDir === d ? 0 : bendCost);
        if (!seen[v] || ng < gScore[v]) {
          gScore[v] = ng;
          prev[v] = u;
          const h = manhattan(nxp, nyp, gx, gy) + orthoTurnLowerBound(gx - nxp, gy - nyp, d, goalEntryDir) * bendCost * 0.5;
          if (!seen[v]) { seen[v] = 1; pq.insert(v, ng + h); }
          else pq.decreaseKey(v, ng + h);
        }
      }
    }

    if (bestState < 0) return null;
    const rev = [];
    for (let cur = bestState; cur >= 0; cur = prev[cur]) {
      const c = cur >> 2, iy = (c / nx) | 0, ix = c - iy * nx;
      rev.push({ x: xs[ix], y: ys[iy] });
    }
    rev.reverse();
    return rev;
  }

  function simplifyOrthoPolyline(raw) {
    const clean = [];
    for (let i = 0; i < raw.length; i += 1) {
      const p = { x: round2(raw[i].x), y: round2(raw[i].y) };
      if (clean.length === 0) { clean.push(p); continue; }
      const back = clean[clean.length - 1];
      if (Math.hypot(p.x - back.x, p.y - back.y) <= DEDUP_THRESHOLD && i < raw.length - 1) continue;
      clean.push(p);
    }
    if (clean.length <= 2) return clean;
    const out = [clean[0]];
    for (let i = 1; i < clean.length - 1; i += 1) {
      const prevPt = out[out.length - 1], curPt = clean[i], nextPt = clean[i + 1];
      const sameX = Math.abs(prevPt.x - curPt.x) < DEDUP_THRESHOLD && Math.abs(curPt.x - nextPt.x) < DEDUP_THRESHOLD;
      const sameY = Math.abs(prevPt.y - curPt.y) < DEDUP_THRESHOLD && Math.abs(curPt.y - nextPt.y) < DEDUP_THRESHOLD;
      if (!sameX && !sameY) out.push(curPt);
    }
    out.push(clean[clean.length - 1]);
    return out;
  }

  // 해석적 단위 탄젠트 벡터를 이용한 모서리 이차 원호(Quadratic Q) 굽힘 생성
  function roundCornerArc(a, b, c, radius) {
    const dx1 = a.x - b.x, dy1 = a.y - b.y, len1 = Math.hypot(dx1, dy1);
    const dx2 = c.x - b.x, dy2 = c.y - b.y, len2 = Math.hypot(dx2, dy2);
    const r = round2(Math.min(len1 * 0.5, len2 * 0.5, radius));
    const cross = Math.abs(dx1 * dy2 - dy1 * dx2);
    if (r <= 0.05 || cross <= DEDUP_THRESHOLD * (len1 + len2)) return ` L ${round2(b.x)} ${round2(b.y)}`;
    const ux1 = dx1 / len1, uy1 = dy1 / len1;
    const ux2 = dx2 / len2, uy2 = dy2 / len2;
    const pInX = round2(b.x + ux1 * r), pInY = round2(b.y + uy1 * r);
    const pOutX = round2(b.x + ux2 * r), pOutY = round2(b.y + uy2 * r);
    return ` L ${pInX} ${pInY} Q ${round2(b.x)} ${round2(b.y)} ${pOutX} ${pOutY}`;
  }

  function buildSmoothStepPathD(points, borderRadius = DEFAULT_BEND_RADIUS) {
    if (!points.length) return "";
    let d = `M ${round2(points[0].x)} ${round2(points[0].y)}`;
    for (let i = 1; i < points.length - 1; i += 1) d += roundCornerArc(points[i - 1], points[i], points[i + 1], borderRadius);
    if (points.length > 1) d += ` L ${round2(points[points.length - 1].x)} ${round2(points[points.length - 1].y)}`;
    return d;
  }

  function tryDirectOrtho(fromPt, s1, e1, toPt, aBox, bBox) {
    const pts = [{ x: fromPt.x, y: fromPt.y }, s1];
    const hFrom = Math.abs(fromPt.nx) >= 0.5, hTo = Math.abs(toPt.nx) >= 0.5;
    if (hFrom !== hTo) {
      const pivot = hFrom ? { x: e1.x, y: s1.y } : { x: s1.x, y: e1.y };
      const aheadA = (pivot.x - fromPt.x) * fromPt.nx + (pivot.y - fromPt.y) * fromPt.ny;
      const aheadB = (pivot.x - toPt.x) * toPt.nx + (pivot.y - toPt.y) * toPt.ny;
      if (aheadA > 2 && aheadB > 2) pts.push(pivot);
      else { const mx = round2((s1.x + e1.x) * 0.5); pts.push({ x: mx, y: s1.y }, { x: mx, y: e1.y }); }
    } else if (hFrom) {
      const mx = round2((s1.x + e1.x) * 0.5); pts.push({ x: mx, y: s1.y }, { x: mx, y: e1.y });
    } else {
      const my = round2((s1.y + e1.y) * 0.5); pts.push({ x: s1.x, y: my }, { x: e1.x, y: my });
    }
    pts.push(e1, { x: toPt.x, y: toPt.y });
    const clean = simplifyOrthoPolyline(pts);
    for (let i = 0; i < clean.length - 1; i += 1) {
      const p = clean[i], q = clean[i + 1];
      if (i > 0 && segHitsBoxStrict(p.x, p.y, q.x, q.y, aBox)) return { pts: clean, selfHit: true };
      if (i < clean.length - 2 && segHitsBoxStrict(p.x, p.y, q.x, q.y, bBox)) return { pts: clean, selfHit: true };
    }
    return { pts: clean, selfHit: false };
  }

  function formatOrthoOutput(points, fromPort, toPort, fromPt, toPt, obstacles, cornerRadius) {
    let totalLength = 0, longest = -1;
    let labelPos = { x: round2((fromPt.x + toPt.x) * 0.5), y: round2((fromPt.y + toPt.y) * 0.5) };
    for (let i = 0; i < points.length - 1; i += 1) {
      const a = points[i], b = points[i + 1], segLen = manhattan(a.x, a.y, b.x, b.y);
      totalLength += segLen;
      if (segLen > longest) { longest = segLen; labelPos = { x: round2((a.x + b.x) * 0.5), y: round2((a.y + b.y) * 0.5) }; }
    }
    const sharpPathD = points.map((p, idx) => (idx === 0 ? "M " : "L ") + round2(p.x) + " " + round2(p.y)).join(" ");
    const smoothPathD = buildSmoothStepPathD(points, cornerRadius > 0 ? cornerRadius : DEFAULT_BEND_RADIUS);
    return {
      routing: "orthogonal",
      fromPort, toPort, from: fromPt, to: toPt, points,
      pathD: cornerRadius > 0 ? smoothPathD : sharpPathD,
      smoothPathD,
      bendCount: Math.max(0, points.length - 2),
      intersectsObstacle: findFirstBlockedBox(points, obstacles) !== null,
      labelPos,
      totalLength: round2(totalLength),
    };
  }

  function buildHananAxes(s1, e1, fromPt, toPt, aBox, bBox, corridor, pad, maxAxis) {
    const xs = [fromPt.x, s1.x, (s1.x + e1.x) * 0.5, e1.x, toPt.x, aBox.x0 - pad, aBox.x1 + pad, bBox.x0 - pad, bBox.x1 + pad];
    const ys = [fromPt.y, s1.y, (s1.y + e1.y) * 0.5, e1.y, toPt.y, aBox.y0 - pad, aBox.y1 + pad, bBox.y0 - pad, bBox.y1 + pad];
    let minX = Math.min(fromPt.x, s1.x, e1.x, toPt.x, aBox.x0, bBox.x0), maxX = Math.max(fromPt.x, s1.x, e1.x, toPt.x, aBox.x1, bBox.x1);
    let minY = Math.min(fromPt.y, s1.y, e1.y, toPt.y, aBox.y0, bBox.y0), maxY = Math.max(fromPt.y, s1.y, e1.y, toPt.y, aBox.y1, bBox.y1);
    for (let i = 0; i < corridor.length; i += 1) {
      const b = corridor[i], lx = b.x0 - pad, rx = b.x1 + pad, ty = b.y0 - pad, by = b.y1 + pad;
      xs.push(lx, rx); ys.push(ty, by);
      if (lx < minX) minX = lx; if (rx > maxX) maxX = rx;
      if (ty < minY) minY = ty; if (by > maxY) maxY = by;
    }
    const outer = pad * 2;
    xs.push(minX - outer, maxX + outer); ys.push(minY - outer, maxY + outer);
    return {
      xs: compressAxisCoords(xs, [s1.x, e1.x, minX - outer, maxX + outer], maxAxis),
      ys: compressAxisCoords(ys, [s1.y, e1.y, minY - outer, maxY + outer], maxAxis),
    };
  }

  function routeOrthogonal(fromNode, toNode, options = {}) {
    const stubPref = Number.isFinite(Number(options.stub)) ? Number(options.stub) : STUB;
    const pad = Number.isFinite(Number(options.pad)) ? Number(options.pad) : PAD;
    const turnPenalty = Number.isFinite(Number(options.turnPenalty)) ? Number(options.turnPenalty) : TURN_PENALTY;
    const cornerRadius = Number.isFinite(Number(options.cornerRadius)) ? Number(options.cornerRadius) : 0;
    const maxAxis = clamp(Math.trunc(Number(options.maxAxis) || MAX_GRID_AXIS), 12, MAX_GRID_AXIS);
    const { fromPort, toPort, from, to } = resolveAnchorPorts(fromNode, toNode, options.fromPort, options.toPort);

    const aBox = rectOf(fromNode), bBox = rectOf(toNode);
    const span = Math.hypot(to.x - from.x, to.y - from.y);
    const stub = span < stubPref * 2.2 ? Math.max(4, round2(span * 0.35)) : stubPref;
    const s1 = { x: round2(from.x + from.nx * stub), y: round2(from.y + from.ny * stub) };
    const e1 = { x: round2(to.x + to.nx * stub), y: round2(to.y + to.ny * stub) };

    const rawList = Array.isArray(options.obstacles) ? options.obstacles : [];
    const thirdParty = [];
    for (let i = 0; i < rawList.length; i += 1) {
      const b = rectOf(rawList[i]);
      if (b.id && (b.id === aBox.id || b.id === bBox.id)) continue;
      if (Math.abs(b.x0 - aBox.x0) < EPS && Math.abs(b.y0 - aBox.y0) < EPS && Math.abs(b.w - aBox.w) < EPS) continue;
      if (Math.abs(b.x0 - bBox.x0) < EPS && Math.abs(b.y0 - bBox.y0) < EPS && Math.abs(b.w - bBox.w) < EPS) continue;
      thirdParty.push(b);
    }

    const direct = tryDirectOrtho(from, s1, e1, to, aBox, bBox);
    const directBlocked = findFirstBlockedBox(direct.pts, thirdParty) !== null;
    if (!directBlocked && !direct.selfHit) {
      const res = formatOrthoOutput(direct.pts, fromPort, toPort, from, to, thirdParty, cornerRadius);
      res.avoidedObstacles = false;
      return res;
    }

    const forcedIds = new Set();
    let bestPts = null;
    for (let pass = 0; pass < 2; pass += 1) {
      const corridor = pickCorridorObstacles(thirdParty, s1, e1, forcedIds);
      const padded = corridor.map((b) => {
        const inf = { id: b.id, x0: b.x0 - pad, y0: b.y0 - pad, x1: b.x1 + pad, y1: b.y1 + pad };
        return strictlyInside(s1.x, s1.y, inf) || strictlyInside(e1.x, e1.y, inf) ? b : inf;
      });
      const { xs, ys } = buildHananAxes(s1, e1, from, to, aBox, bBox, corridor, pad, maxAxis);
      let found = searchHananGrid(xs, ys, [aBox, bBox, ...padded], from, s1, e1, to, turnPenalty);
      if (!found) found = searchHananGrid(xs, ys, [aBox, bBox, ...corridor], from, s1, e1, to, turnPenalty);
      if (!found) break;
      const candidate = simplifyOrthoPolyline([{ x: from.x, y: from.y }, s1, ...found, e1, { x: to.x, y: to.y }]);
      const hit = findFirstBlockedBox(candidate, thirdParty);
      bestPts = candidate;
      if (!hit || forcedIds.has(hit.id)) break;
      forcedIds.add(hit.id);
    }

    if (!bestPts) bestPts = direct.pts;
    const out = formatOrthoOutput(bestPts, fromPort, toPort, from, to, thirdParty, cornerRadius);
    out.avoidedObstacles = directBlocked && !out.intersectsObstacle;
    return out;
  }

  // 포트 외향 법선 투영 + 3차 Hermite 탄젠트 스케일링 + De Casteljau 중점(t=0.5) 계산
  function hermiteControlPoint(anchor, other, tension) {
    const proj = (other.x - anchor.x) * anchor.nx + (other.y - anchor.y) * anchor.ny;
    const len = clamp(proj >= 0 ? 0.5 * proj : Math.sqrt(-proj) * tension * 25, 24, 240);
    return { x: round2(anchor.x + anchor.nx * len), y: round2(anchor.y + anchor.ny * len) };
  }

  function routeCurved(fromNode, toNode, options = {}) {
    const { fromPort, toPort, from, to } = resolveAnchorPorts(fromNode, toNode, options.fromPort, options.toPort);
    const tension = Number.isFinite(Number(options.curvature)) ? clamp(Number(options.curvature), 0.05, 1) : DEFAULT_CURVATURE;
    const c1 = hermiteControlPoint(from, to, tension);
    const c2 = hermiteControlPoint(to, from, tension);
    const pathD = `M ${round2(from.x)} ${round2(from.y)} C ${c1.x} ${c1.y}, ${c2.x} ${c2.y}, ${round2(to.x)} ${round2(to.y)}`;
    const labelPos = {
      x: round2(0.125 * from.x + 0.375 * c1.x + 0.375 * c2.x + 0.125 * to.x),
      y: round2(0.125 * from.y + 0.375 * c1.y + 0.375 * c2.y + 0.125 * to.y),
    };
    return { routing: "curved", fromPort, toPort, from, to, points: [{ x: from.x, y: from.y }, { x: to.x, y: to.y }], controlPoints: [c1, c2], pathD, labelPos };
  }

  function routeConnector(conn, nodeById, allNodes, options = {}) {
    const fromNode = nodeById instanceof Map ? nodeById.get(conn.fromId) : nodeById?.[conn.fromId];
    const toNode = nodeById instanceof Map ? nodeById.get(conn.toId) : nodeById?.[conn.toId];
    if (!fromNode || !toNode) return null;
    const opts = { ...options, obstacles: allNodes, fromPort: conn.fromPort || "auto", toPort: conn.toPort || "auto" };
    return conn.routing === "curved" ? routeCurved(fromNode, toNode, opts) : routeOrthogonal(fromNode, toNode, opts);
  }

  const nodeDisplayLabel = (node) => String(node?.text || node?.title || "").trim() || String(node?.id || "");

  function analyzeBoard(state) {
    const nodes = Array.isArray(state?.nodes) ? state.nodes : [];
    const connectors = Array.isArray(state?.connectors) ? state.connectors : [];
    const n = nodes.length, idToIdx = new Map();
    let shapeCount = 0, textCount = 0, imageCount = 0, chartCount = 0;
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;

    for (let i = 0; i < n; i += 1) {
      const node = nodes[i];
      idToIdx.set(String(node.id), i);
      if (node.kind === "shape") shapeCount += 1;
      else if (node.kind === "text" || node.kind === "textbox") textCount += 1;
      else if (node.kind === "image") imageCount += 1;
      else if (node.kind === "chart") chartCount += 1;
      const x0 = Number(node.x) || 0, y0 = Number(node.y) || 0;
      const x1 = x0 + Math.max(0, Number(node.w) || 0), y1 = y0 + Math.max(0, Number(node.h) || 0);
      if (x0 < minX) minX = x0; if (y0 < minY) minY = y0;
      if (x1 > maxX) maxX = x1; if (y1 > maxY) maxY = y1;
    }

    const bounds = n === 0
      ? { minX: 0, minY: 0, maxX: 0, maxY: 0, width: 0, height: 0 }
      : { minX: round2(minX), minY: round2(minY), maxX: round2(maxX), maxY: round2(maxY), width: round2(maxX - minX), height: round2(maxY - minY) };

    const inDeg = new Uint32Array(n), outDeg = new Uint32Array(n);
    const outAdj = Array.from({ length: n }, () => []), undirAdj = Array.from({ length: n }, () => []);
    let connectorCount = 0, orthogonalConnectorCount = 0, curvedConnectorCount = 0, hasCycle = false;

    for (let i = 0; i < connectors.length; i += 1) {
      const c = connectors[i];
      const u = idToIdx.get(String(c?.fromId ?? "")), v = idToIdx.get(String(c?.toId ?? ""));
      if (u === undefined || v === undefined) continue;
      connectorCount += 1;
      if (c.routing === "curved") curvedConnectorCount += 1; else orthogonalConnectorCount += 1;
      outDeg[u] += 1; inDeg[v] += 1; outAdj[u].push(v); undirAdj[u].push(v);
      if (u !== v) undirAdj[v].push(u); else hasCycle = true;
    }

    if (!hasCycle && n > 0) {
      const color = new Uint8Array(n), stackN = new Int32Array(n), stackI = new Int32Array(n);
      for (let s = 0; s < n && !hasCycle; s += 1) {
        if (color[s] !== 0) continue;
        let sp = 0; stackN[0] = s; stackI[0] = 0; color[s] = 1;
        while (sp >= 0) {
          const u = stackN[sp], adj = outAdj[u], k = stackI[sp];
          if (k < adj.length) {
            stackI[sp] = k + 1;
            const v = adj[k];
            if (color[v] === 1) { hasCycle = true; break; }
            if (color[v] === 0) { color[v] = 1; sp += 1; stackN[sp] = v; stackI[sp] = 0; }
          } else { color[u] = 2; sp -= 1; }
        }
      }
    }

    let connectedComponents = 0;
    if (n > 0) {
      const seen = new Uint8Array(n), q = new Int32Array(n);
      for (let s = 0; s < n; s += 1) {
        if (seen[s]) continue;
        connectedComponents += 1; seen[s] = 1;
        let head = 0, tail = 0; q[tail++] = s;
        while (head < tail) {
          const adj = undirAdj[q[head++]];
          for (let j = 0; j < adj.length; j += 1) {
            const v = adj[j];
            if (!seen[v]) { seen[v] = 1; q[tail++] = v; }
          }
        }
      }
    }

    const startNodes = [], endNodes = [], isolatedNodes = [];
    let topHub = null;
    for (let i = 0; i < n; i += 1) {
      const degIn = inDeg[i], degOut = outDeg[i], deg = degIn + degOut;
      const entry = { id: String(nodes[i].id), label: nodeDisplayLabel(nodes[i]) };
      if (degIn === 0 && degOut > 0) startNodes.push(entry);
      else if (degOut === 0 && degIn > 0) endNodes.push(entry);
      else if (deg === 0) isolatedNodes.push(entry);
      if (deg > 0 && (!topHub || deg > topHub.degree)) topHub = { id: entry.id, label: entry.label, degree: deg, inDegree: degIn, outDegree: degOut };
    }

    return {
      totalNodes: n, shapeCount, textCount, imageCount, chartCount,
      connectorCount, orthogonalConnectorCount, curvedConnectorCount,
      connectedComponents, startNodes, endNodes, isolatedNodes, hasCycle, topHub, bounds,
    };
  }

  host.__EASYOFFICE_BOARD_ROUTER__ = {
    STUB, PAD, TURN_PENALTY, MAX_GRID_AXIS,
    resolveAnchorPorts, routeOrthogonal, routeCurved, routeConnector, buildSmoothStepPathD, analyzeBoard,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
