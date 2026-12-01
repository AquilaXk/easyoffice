// Clean-room slide show auto-advance timer controller (`ECMA-376-1` §§19.2.1.27, 19.5 `advTm`/`loop`/`useTimings`,
// `PD-398` / `PD-415`): computes bounded per-slide wait intervals and cyclic non-hidden slide advancement.

(function (host) {
  "use strict";

  const MAX_WAIT_MS = 86_400_000;
  // Floor non-zero waits at 100 ms so a 0 ms looping single slide yields to the event loop between frames.
  const MIN_WAIT_MS = 100;

  // Bounded auto-advance delay for `slide`, or `0` when disabled (manual mode, unset timing, or end without loop).
  function waitFor(slide, { manual, loop, isLast }) {
    const raw = slide?.advanceAfterMs;
    const ms = Number(raw);
    if (manual || raw === null || raw === "" || raw === undefined || !Number.isFinite(ms) || ms < 0) return 0;
    if (isLast && !loop) return 0;
    return Math.max(MIN_WAIT_MS, Math.min(ms, MAX_WAIT_MS));
  }

  // Next visible slide index after `idx`, wrapping to the first visible slide when `loop` is enabled, or `-1`.
  function nextIndex(idx, count, loop, nextShown) {
    const next = nextShown(idx + 1);
    if (next < count) return next;
    if (!loop) return -1;
    const first = nextShown(0);
    return first < count ? first : -1;
  }

  function createShowTiming(env = host) {
    let timer = null;
    const cancel = () => {
      if (timer !== null) env.clearTimeout?.(timer);
      timer = null;
    };
    function cue(slide, state, fire) {
      cancel();
      const ms = waitFor(slide, state);
      if (ms <= 0) return false;
      timer = env.setTimeout?.(() => {
        timer = null;
        fire();
      }, ms) ?? null;
      return timer !== null;
    }
    return { cue, cancel, isCued: () => timer !== null };
  }

  host.__EASYOFFICE_SHOW_TIMING__ = { waitFor, nextIndex };
  host.__EASYOFFICE_CREATE_SHOW_TIMING__ = createShowTiming;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
