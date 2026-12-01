// Clean-room 1D Goal Seek root finder (PD-400 / PD-415):
// solves `evaluate(x) - goal = 0` with guarded secant + bracketed Dekker-Brent fallback,
// strict `MAX_ITERATIONS` (100), residual `TOLERANCE` (0.001), step damping, and non-finite fail-closed abort.
(function (host) {
  "use strict";

  const MAX_ITERATIONS = 100;
  const TOLERANCE = 0.001;
  const FLAT_SLOPE_EPS = 1e-12;
  const STALL_LIMIT = 6;
  const MESSAGES = {
    formula: "수식 셀이 올바르지 않습니다",
    noFormula: "수식 셀에는 수식이 있어야 합니다",
    goal: "찾는 값이 올바르지 않습니다",
    changing: "값을 바꿀 셀이 올바르지 않습니다",
    hasFormula: "값을 바꿀 셀에는 수식이 없어야 합니다",
    same: "수식 셀과 값을 바꿀 셀이 같습니다",
    text: "값을 바꿀 셀의 값이 숫자가 아닙니다",
    engine: "계산하지 못했습니다",
    protectedCell: "보호된 칸은 바꿀 수 없습니다",
  };

  function clampStep(from, to, maxStep) {
    if (!Number.isFinite(maxStep) || maxStep <= 0) return to;
    const delta = to - from;
    return Math.abs(delta) > maxStep ? from + Math.sign(delta) * maxStep : to;
  }

  function dampStep(from, rawTo, maxStep) {
    const cap = Number.isFinite(maxStep) ? maxStep : Math.max(100, 16 * (Math.abs(from) + 1));
    return clampStep(from, rawTo, cap);
  }

  /**
   * Finds `x` such that `|evaluate(x) - goal| <= tolerance`.
   * Evaluates at most `maxIterations + 1` points (`<= 2 * maxIterations + 1`).
   * Aborts fail-closed (`found: false, value: null`) on any non-finite or `null` sample.
   */
  async function seek({ evaluate, start, goal, tolerance = TOLERANCE, maxIterations = MAX_ITERATIONS, maxStep = Infinity }) {
    const validMaxStep = maxStep === Infinity || (Number.isFinite(maxStep) && maxStep > 0);
    if (!Number.isFinite(start) || !Number.isFinite(goal) || !Number.isFinite(tolerance) || tolerance < 0 || !Number.isInteger(maxIterations) || maxIterations < 0 || !validMaxStep) {
      return { found: false, x: start, value: null, iterations: 0 };
    }
    const f0 = await evaluate(start);
    if (f0 === null || !Number.isFinite(f0)) return { found: false, x: start, value: null, iterations: 0 };
    const y0 = f0 - goal;
    if (Math.abs(y0) <= tolerance) return { found: true, x: start, value: f0, iterations: 0 };
    if (maxIterations === 0) return { found: false, x: start, value: f0, iterations: 0 };

    // Initial damped probe to form a finite-difference chord.
    const probeScale = Math.max(1e-4, 0.05 * (Math.abs(start) + 1));
    const initDelta = Math.abs(y0) > 1e-6 ? Math.sign(y0) * Math.min(probeScale, Math.abs(y0)) : probeScale;
    let xPrev = start;
    let yPrev = y0;
    let bestX = start;
    let bestF = f0;
    let bestAbsY = Math.abs(y0);

    let xCurr = clampStep(xPrev, xPrev + initDelta, maxStep);
    if (xCurr === xPrev) xCurr = clampStep(xPrev, xPrev - initDelta, maxStep);
    let fCurr = await evaluate(xCurr);
    if (fCurr === null || !Number.isFinite(fCurr)) return { found: false, x: bestX, value: null, iterations: 1 };
    let yCurr = fCurr - goal;
    if (Math.abs(yCurr) <= tolerance) return { found: true, x: xCurr, value: fCurr, iterations: 1 };
    if (Math.abs(yCurr) < bestAbsY) {
      bestX = xCurr; bestF = fCurr; bestAbsY = Math.abs(yCurr);
    }

    // Track bracket `[a, fa]` and `[b, fb]` once opposite residual signs appear (`fa * fb < 0`, `|fb| <= |fa|`).
    let hasBracket = (yPrev > 0 && yCurr < 0) || (yPrev < 0 && yCurr > 0);
    let a = Math.abs(yPrev) >= Math.abs(yCurr) ? xPrev : xCurr;
    let ya = Math.abs(yPrev) >= Math.abs(yCurr) ? yPrev : yCurr;
    let b = a === xPrev ? xCurr : xPrev;
    let yb = a === xPrev ? yCurr : yPrev;
    let c = a;
    let yc = ya;
    let d = b - a;
    let e = d;
    let stallCount = 0;

    for (let iter = 1; iter < maxIterations; iter += 1) {
      let nextX;
      if (hasBracket) {
        // Dekker-Brent inverse quadratic / secant interpolation with bisection safeguard inside `[a, b]`.
        if (Math.abs(ya) < Math.abs(yb)) {
          c = b; yc = yb; b = a; yb = ya; a = c; ya = yc;
        }
        const m = 0.5 * (a - b);
        if (Math.abs(m) <= Number.EPSILON * Math.max(1, Math.abs(b))) {
          return { found: Math.abs(yb) <= tolerance, x: b, value: yb + goal, iterations: iter };
        }
        if (Math.abs(e) > 1e-12 && Math.abs(yc) > Math.abs(yb)) {
          let p, q;
          const s = yb / yc;
          if (a === c) {
            p = 2 * m * s;
            q = 1 - s;
          } else {
            const q0 = yc / ya;
            const r = yb / ya;
            p = s * (2 * m * q0 * (q0 - r) - (b - c) * (r - 1));
            q = (q0 - 1) * (r - 1) * (s - 1);
          }
          if (p > 0) q = -q;
          p = Math.abs(p);
          const minBound = Math.min(3 * m * q - Math.abs(1e-12 * q), Math.abs(e * q));
          if (q !== 0 && 2 * p < minBound) {
            e = d; d = p / q;
          } else {
            d = m; e = m;
          }
        } else {
          d = m; e = m;
        }
        c = b; yc = yb;
        nextX = clampStep(b, b + d, maxStep);
        if (nextX === b) nextX = clampStep(b, b + m, maxStep);
      } else {
        // Guarded 1D secant step with trust-region damping.
        const dx = xCurr - xPrev;
        const dy = yCurr - yPrev;
        const slope = dx !== 0 ? dy / dx : 0;
        if (!Number.isFinite(slope)) return { found: false, x: bestX, value: null, iterations: iter };
        if (Math.abs(slope) <= FLAT_SLOPE_EPS) {
          if (stallCount >= STALL_LIMIT) {
            return { found: false, x: bestX, value: bestF, iterations: iter };
          }
          const dir = (stallCount & 1) === 0 ? 1 : -1;
          const scale = Math.pow(2, Math.min(stallCount, 12));
          const nudge = dir * Math.max(1e-2, 0.25 * (Math.abs(bestX) + 1)) * scale;
          nextX = clampStep(bestX, bestX + nudge, maxStep);
        } else {
          const secantTo = xCurr - yCurr / slope;
          nextX = dampStep(xCurr, secantTo, maxStep);
        }
      }

      if (!Number.isFinite(nextX)) return { found: false, x: bestX, value: null, iterations: iter };
      const fNext = await evaluate(nextX);
      if (fNext === null || !Number.isFinite(fNext)) return { found: false, x: bestX, value: null, iterations: iter + 1 };
      const yNext = fNext - goal;
      if (Math.abs(yNext) <= tolerance) return { found: true, x: nextX, value: fNext, iterations: iter + 1 };

      if (Math.abs(yNext) < bestAbsY) {
        bestX = nextX; bestF = fNext; bestAbsY = Math.abs(yNext);
        stallCount = 0;
      } else {
        stallCount += 1;
      }

      if (hasBracket) {
        if ((yb > 0 && yNext > 0) || (yb < 0 && yNext < 0)) {
          b = nextX; yb = yNext;
        } else {
          a = b; ya = yb; b = nextX; yb = yNext;
        }
        if ((ya > 0 && yb > 0) || (ya < 0 && yb < 0)) {
          hasBracket = false;
        }
      } else {
        if ((yCurr > 0 && yNext < 0) || (yCurr < 0 && yNext > 0)) {
          hasBracket = true;
          a = xCurr; ya = yCurr; b = nextX; yb = yNext; c = a; yc = ya; d = b - a; e = d;
        } else if ((y0 > 0 && yNext < 0) || (y0 < 0 && yNext > 0)) {
          hasBracket = true;
          a = start; ya = y0; b = nextX; yb = yNext; c = a; yc = ya; d = b - a; e = d;
        }
        xPrev = xCurr; yPrev = yCurr;
        xCurr = nextX; yCurr = yNext;
        if (!hasBracket && stallCount >= STALL_LIMIT && maxStep === Infinity) {
          return { found: false, x: bestX, value: bestF, iterations: iter + 1 };
        }
      }
    }
    return { found: false, x: bestX, value: bestF, iterations: maxIterations };
  }

  function createSheetGoalSeek(deps) {
    const { document, kit, say, sheetDataStore, getActiveSheetName, getRange, snapshotDomSheetCells, commitIfEditing, applyCellEdits, sheetStoreHelpers } = deps;
    const names = host.__EASYOFFICE_SHEET_NAMES__;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;
    const $ = (id) => document.getElementById(id);
    let bound = false;
    let pending = null;

    function cellOf(text) {
      const raw = String(text ?? "").trim();
      const bang = raw.lastIndexOf("!");
      if (bang >= 0 && names.fold(raw.slice(0, bang).replace(/^'|'$/g, "").replaceAll("''", "'")) !== names.fold(getActiveSheetName())) return null;
      const at = names.parseAddress(bang >= 0 ? raw.slice(bang + 1) : raw);
      return at && at.r1 === at.r2 && at.c1 === at.c2 ? { ref: refsApi.refOf(at.r1, at.c1), row: at.r1, col: at.c1 } : null;
    }

    function evaluator(map, formulaRef, changingRef) {
      const sheet = getActiveSheetName();
      return async (x) => {
        const copy = { ...map, [changingRef]: { ...(map[changingRef] || {}), value: String(x), formula: "" } };
        const live = await sheetStoreHelpers.evaluateLiveFormulaTargets({ ...sheetDataStore, [sheet]: copy }, sheet);
        if (!live) return null;
        const at = live.formulaTargets.findIndex((target) => target.sheet === sheet && target.cell === formulaRef);
        if (at < 0) return null;
        const raw = sheetStoreHelpers.extractEvaluatedTargetValue(live.rpcRes, live.targetValues, live.batchValues, live.formulaTargets[at], at, live.formulaTargets.length);
        const trimmed = String(raw ?? "").trim();
        if (raw === undefined || raw === null || trimmed === "") return null;
        const num = Number(trimmed);
        return Number.isFinite(num) ? num : null;
      };
    }

    const fail = (key) => {
      kit.note("sheet-goalseek-status", MESSAGES[key]);
      return false;
    };

    function open() {
      commitIfEditing();
      bound ||= bind();
      const at = getRange();
      kit.setVal("sheet-goalseek-formula", refsApi.refOf(at.r1, at.c1));
      kit.setVal("sheet-goalseek-goal", "");
      kit.setVal("sheet-goalseek-changing", "");
      kit.note("sheet-goalseek-status", "");
      kit.openDialog("sheet-goalseek-dialog");
      return true;
    }

    function bind() {
      $("btn-sheet-goalseek-ok")?.addEventListener("click", () => void run());
      $("btn-sheet-goalseek-accept")?.addEventListener("click", () => void accept());
      $("sheet-goalseek-result-dialog")?.addEventListener("close", () => {
        pending = null;
      });
      return true;
    }

    async function run() {
      const formula = cellOf(kit.val("sheet-goalseek-formula"));
      if (!formula) return fail("formula");
      const changing = cellOf(kit.val("sheet-goalseek-changing"));
      if (!changing) return fail("changing");
      const goalText = kit.val("sheet-goalseek-goal").trim();
      const goal = Number(goalText.replaceAll(",", ""));
      if (goalText === "" || !Number.isFinite(goal)) return fail("goal");
      if (formula.ref === changing.ref) return fail("same");
      const map = snapshotDomSheetCells();
      if (!map[formula.ref]?.formula) return fail("noFormula");
      if (map[changing.ref]?.formula) return fail("hasFormula");
      const startText = String(map[changing.ref]?.value ?? "").trim();
      const start = startText === "" ? 0 : Number(startText.replaceAll(",", ""));
      if (!Number.isFinite(start)) return fail("text");
      kit.note("sheet-goalseek-status", "계산 중…");
      const answer = await seek({ evaluate: evaluator(map, formula.ref, changing.ref), start, goal });
      if (answer.value === null) return fail("engine");
      kit.closeDialog("sheet-goalseek-dialog");
      pending = { changing: changing.ref, x: answer.x, found: answer.found };
      $("sheet-goalseek-result-text").textContent = answer.found
        ? "셀 " + formula.ref + " 값 찾기에서 해답을 찾았습니다."
        : "셀 " + formula.ref + " 값 찾기에서 해답을 찾지 못했을 수 있습니다.";
      $("sheet-goalseek-result-goal").textContent = "목표값: " + goalText;
      $("sheet-goalseek-result-value").textContent = "현재값: " + String(answer.value);
      $("btn-sheet-goalseek-accept").disabled = false;
      kit.openDialog("sheet-goalseek-result-dialog");
      return true;
    }

    async function accept() {
      const answer = pending;
      kit.closeDialog("sheet-goalseek-result-dialog");
      if (!answer) return false;
      const done = await applyCellEdits([{ ref: answer.changing, value: String(answer.x), formula: "" }], "목표값 찾기");
      say(done ? "목표값 찾기: " + answer.changing + " = " + answer.x : MESSAGES.protectedCell);
      return done;
    }

    return { open, actions: { "goal-seek": () => Promise.resolve(open()) } };
  }

  host.__EASYOFFICE_SHEET_GOAL_SEEK__ = { MAX_ITERATIONS, TOLERANCE, MESSAGES, seek };
  host.__EASYOFFICE_CREATE_SHEET_GOAL_SEEK__ = createSheetGoalSeek;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
