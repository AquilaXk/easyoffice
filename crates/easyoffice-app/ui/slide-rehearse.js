(function (host) {
  "use strict";

  // 슬라이드 쇼 > 예행 연습 of the slide editor (PD-407): the show runs by hand while a bar (녹화: 다음, 일시 중지, the time of the slide,
  // 반복, the total) keeps the time each slide stays on the screen. When the show ends the dialog asks whether to keep the new times;
  // 예 sets the wait of each slide that was shown (`advanceAfterMs`, the `advTm` of `p:transition`, the path 쇼 설정 and 화면 전환
  // already use) and turns the show to the set times, 아니요 leaves the deck as it was. A slide that was not shown keeps its wait.
  // Reuse (구현 원칙 3단계): (1) a timer library adds nothing to a stopwatch; (2) the studio's show (`startShow`, the hooks it calls
  // on each slide and at its end), the dialog kit and the deck's wait fields are used as they are; (3) the stopwatch and the bar
  // are written here.
  const TICK_MS = 250;
  const MAX_WAIT_MS = 86_400_000;
  const MIN_WAIT_MS = 100;

  const pad = (n) => String(n).padStart(2, "0");
  // `h:mm:ss` of a time in milliseconds.
  const clock = (ms) => {
    const s = Math.floor(Math.max(0, ms) / 1000);
    return `${Math.floor(s / 3600)}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
  };
  // The wait a recorded time becomes: the whole time in milliseconds, at least what the show's timer takes, at most a day.
  const waitOf = (ms) => Math.min(MAX_WAIT_MS, Math.max(MIN_WAIT_MS, Math.round(ms)));

  function createSlideRehearse(deps, canvas, ops) {
    const { document, slideDeckState: deck, pushUndoSnapshot, noteActivity, getPanels, getActiveSlideIndex } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const $ = (id) => document.getElementById(id);
    const now = deps.now ?? (() => Date.now());
    const DIALOG = "slide-rehearse-dialog";
    // `times` holds the milliseconds of every slide shown, by its index; `since` is when the running slide last started counting.
    const state = { active: false, index: -1, since: 0, banked: 0, paused: false, times: new Map(), timer: null, pending: null };

    const slideMs = () => state.banked + (state.paused ? 0 : now() - state.since);
    const totalMs = () => [...state.times].reduce((sum, [i, ms]) => sum + (i === state.index ? 0 : ms), 0) + (state.index >= 0 ? slideMs() : 0);

    function paint() {
      const slide = $("slide-rehearse-slide"), total = $("slide-rehearse-total");
      if (slide) slide.textContent = clock(slideMs());
      if (total) total.textContent = clock(totalMs());
    }

    function bank() {
      if (state.index >= 0) state.times.set(state.index, slideMs());
    }

    function startTicker() {
      stopTicker();
      state.timer = host.setInterval?.(paint, TICK_MS) ?? null;
    }

    function stopTicker() {
      if (state.timer !== null) host.clearInterval?.(state.timer);
      state.timer = null;
    }

    function begin() {
      Object.assign(state, { active: true, index: -1, since: now(), banked: 0, paused: false, times: new Map() });
      const bar = $("slide-rehearse-bar");
      if (bar) bar.hidden = false;
      $("btn-slide-rehearse-pause")?.setAttribute("aria-pressed", "false");
      startTicker();
    }

    // A slide is shown: the one before it keeps the time it had; a slide shown again starts from nothing.
    function onSlide(index) {
      bank();
      Object.assign(state, { index, since: now(), banked: 0, paused: false });
      state.times.delete(index);
      $("btn-slide-rehearse-pause")?.setAttribute("aria-pressed", "false");
      paint();
    }

    function togglePause() {
      if (!state.active) return;
      if (state.paused) state.since = now();
      else state.banked = slideMs();
      state.paused = !state.paused;
      $("btn-slide-rehearse-pause")?.setAttribute("aria-pressed", String(state.paused));
    }

    function repeat() {
      Object.assign(state, { banked: 0, since: now(), paused: false });
      $("btn-slide-rehearse-pause")?.setAttribute("aria-pressed", "false");
      paint();
    }

    // The show ended: the bar goes and, when a slide was timed, the dialog asks about the times.
    function end() {
      if (!state.active) return;
      bank();
      stopTicker();
      state.active = false;
      const bar = $("slide-rehearse-bar");
      if (bar) bar.hidden = true;
      const timed = new Map(state.times);
      if (timed.size === 0) return;
      state.pending = timed;
      const sum = [...timed.values()].reduce((a, b) => a + b, 0);
      kit.note("slide-rehearse-message", `슬라이드 쇼 총 시간은 ${clock(sum)}입니다. 새 슬라이드 시간을 저장하시겠습니까?`);
      kit.openDialog(DIALOG);
      $("btn-slide-rehearse-yes")?.focus?.();
    }

    function save() {
      const timed = state.pending;
      state.pending = null;
      kit.closeDialog(DIALOG);
      if (!timed) return;
      pushUndoSnapshot(false);
      for (const [index, ms] of timed) if (deck[index]) deck[index].advanceAfterMs = waitOf(ms);
      for (const slide of deck) slide.manualAdvance = undefined;
      getPanels().renderSlideDeck(Math.min(getActiveSlideIndex(), deck.length - 1));
      noteActivity();
    }

    function discard() {
      state.pending = null;
      kit.closeDialog(DIALOG);
    }

    function bind() {
      $("btn-slide-rehearse-pause")?.addEventListener("click", togglePause);
      $("btn-slide-rehearse-repeat")?.addEventListener("click", repeat);
      $("btn-slide-rehearse-next")?.addEventListener("click", () => host.__EASYOFFICE_SLIDE_SHOW_NEXT__?.());
      $("btn-slide-rehearse-yes")?.addEventListener("click", save);
      $("btn-slide-rehearse-no")?.addEventListener("click", discard);
      $(DIALOG)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", discard));
    }

    // The studio tells the tool what the show does: it starts (`start`, with its options), shows a slide, or ends.
    function onShow(event, index) {
      if (event === "slide" && state.active) onSlide(index);
      else if (event === "end") end();
    }

    function run(act) {
      if (act !== "rehearse") return false;
      ops.startShow(false, { rehearse: true, onStart: begin });
      return true;
    }

    return { bind, run, onShow, isRehearsing: () => state.active, closeAll: () => { stopTicker(); discard(); } };
  }

  host.__EASYOFFICE_SLIDE_REHEARSE_MATH__ = { clock, waitOf };
  host.__EASYOFFICE_CREATE_SLIDE_REHEARSE__ = createSlideRehearse;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
