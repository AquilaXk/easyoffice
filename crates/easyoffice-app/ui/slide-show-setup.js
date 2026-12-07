(function (host) {
  "use strict";

  // 슬라이드 쇼 > 쇼 설정 and 화면 전환 of the slide editor (`ECMA-376-1` §§19.2.1.27, 19.5, `PD-398` / `PD-415`).
  // 쇼 설정 stores deck-wide show controls (`showLoop`, `manualAdvance`), while 화면 전환 stores per-slide
  // transition effects, directional sides, click advance (`noClickAdvance` off), and auto-advance timing (`advanceAfterMs`).
  // The show drives playback via `slide-show-timing.js` and the transition rules in `styles.css`.
  const AXIS_EFFECTS = new Set(["split", "randomBar", "doors", "window"]);
  const LR_ONLY_EFFECTS = new Set(["flip", "gallery"]);
  const NO_DIRECTION = new Set(["none", "fade", "zoom", "ripple", "honeycomb", "flash"]);
  const MAX_SECONDS = 86400;
  const MAX_TRANSITION_MS = 60000; // the file engine's limit for the run time of a transition (PD-443)
  const SHOW_DIALOG = "slide-show-dialog";
  const TRANS_DIALOG = "slide-trans-dialog";

  function createSlideShowSetup(deps, canvas) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity } = deps;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
    const $ = (id) => document.getElementById(id);
    const slide = () => deck[getActiveSlideIndex()];

    // ---- 쇼 설정 -----------------------------------------------------------------------------------

    function openShowSetup() {
      const first = deck[0] || {};
      kit.note("slide-show-status", "");
      kit.setChecked("slide-show-loop", first.showLoop === true);
      kit.setChecked("slide-show-manual", first.manualAdvance === true);
      kit.setChecked("slide-show-timed", first.manualAdvance !== true);
      kit.openDialog(SHOW_DIALOG);
      $("btn-slide-show-ok")?.focus?.();
    }

    function applyShowSetup() {
      const loop = kit.checked("slide-show-loop");
      const manual = kit.checked("slide-show-manual");
      kit.closeDialog(SHOW_DIALOG);
      pushUndoSnapshot(false);
      for (const s of deck) {
        s.showLoop = loop || undefined;
        s.manualAdvance = manual || undefined;
      }
      noteActivity();
    }

    // ---- 화면 전환 ---------------------------------------------------------------------------------

    // The side controls follow the effect: none for an effect without a side, a direction list, or the axis of a split.
    function syncDirection() {
      const effect = kit.val("slide-trans-effect");
      const axis = AXIS_EFFECTS.has(effect);
      const lrOnly = LR_ONLY_EFFECTS.has(effect);
      // A select is drawn as a `.custom-select` wrapper, so the wrapper is what is shown or hidden.
      const show = (id, on) => {
        const el = $(id);
        if (!el) return;
        el.hidden = !on;
        const wrap = el.parentElement?.classList?.contains("custom-select") ? el.parentElement : el;
        wrap.style.display = on ? "" : "none";
        el.disabled = NO_DIRECTION.has(effect);
      };
      show("slide-trans-dir", !axis);
      show("slide-trans-axis", axis);
      const dirEl = $("slide-trans-dir");
      if (dirEl) {
        const wrap = dirEl.parentElement?.classList?.contains("custom-select") ? dirEl.parentElement : null;
        for (const v of ["top", "bottom"]) {
          const opt = dirEl.querySelector(`option[value="${v}"]`);
          if (opt) opt.disabled = lrOnly;
          const row = wrap?.querySelector(`.custom-select-option[data-value="${v}"]`);
          if (row) row.disabled = lrOnly;
        }
        if (lrOnly && (dirEl.value === "top" || dirEl.value === "bottom")) {
          kit.setSelect("slide-trans-dir", "left");
        }
      }
    }

    // ---- 전환 ▸ 타이밍: 소리와 기간 (PD-443) -----------------------------------------------------------------------------------

    // The sound the dialog will set: `{ name, mediaId }` (a clip of `slide-media.js`) or null for none.
    let sound = null;
    const media = () => host.__EASYOFFICE_SLIDE_MEDIA__;

    // 소리 lists 없음, the sound the slide has (by its name) and [다른 소리...] (a file of the audio formats of the deck's clips).
    function syncSoundList() {
      const list = $("slide-trans-sound");
      if (!list) return;
      list.querySelector("option[data-current]")?.remove();
      if (sound) {
        const current = document.createElement("option");
        current.value = "current";
        current.dataset.current = "";
        current.textContent = sound.name;
        list.insertBefore(current, list.querySelector('option[value="other"]'));
      }
      kit.setSelect("slide-trans-sound", sound ? "current" : "none");
    }

    function onSoundChosen() {
      const choice = kit.val("slide-trans-sound");
      if (choice === "none") sound = null;
      if (choice === "other") {
        syncSoundList();
        $("slide-trans-sound-file")?.click?.();
      }
    }

    async function onSoundFile(file) {
      const taken = await media()?.registerAudioFile(file, deck);
      if (!taken || taken.error) return kit.note("slide-trans-status", taken?.error || "소리를 넣지 못했습니다.");
      sound = { name: taken.name, mediaId: taken.id };
      kit.note("slide-trans-status", "");
      return syncSoundList();
    }

    // The run time in the box as milliseconds (blank is the show's own), or null for a value outside 0~60 seconds.
    function durationMs() {
      const text = String(kit.val("slide-trans-duration")).trim();
      if (text === "") return undefined;
      const ms = Math.round(Number(text) * 1000);
      return Number.isFinite(ms) && ms >= 0 && ms <= MAX_TRANSITION_MS ? ms : null;
    }

    function openTransition() {
      const s = slide();
      if (!s) return;
      sound = s.transitionSound ? { ...s.transitionSound } : null;
      syncSoundList();
      kit.setVal("slide-trans-duration", Number.isFinite(s.transitionMs) ? String(s.transitionMs / 1000) : "");
      kit.note("slide-trans-status", "");
      kit.setSelect("slide-trans-effect", s.transition || "none");
      kit.setSelect("slide-trans-dir", s.transitionDir || "left");
      kit.setSelect("slide-trans-axis", s.transitionDir === "top" || s.transitionDir === "bottom" ? "top" : "left");
      kit.setChecked("slide-trans-click", s.noClickAdvance !== true);
      kit.setChecked("slide-trans-timed", Number.isFinite(s.advanceAfterMs));
      kit.setVal("slide-trans-seconds", String((Number.isFinite(s.advanceAfterMs) ? s.advanceAfterMs : 5000) / 1000));
      syncDirection();
      kit.openDialog(TRANS_DIALOG);
      $("btn-slide-trans-ok")?.focus?.();
    }

    // The fields the dialog sets, as they go on a slide.
    function transitionFields() {
      const effect = kit.val("slide-trans-effect");
      const seconds = Math.min(MAX_SECONDS, Math.max(0, Number(kit.val("slide-trans-seconds")) || 0));
      let dir = AXIS_EFFECTS.has(effect) ? kit.val("slide-trans-axis") : kit.val("slide-trans-dir");
      if (LR_ONLY_EFFECTS.has(effect) && dir !== "right") dir = "left";
      return {
        transition: codec.normalizeTransition(effect),
        transitionDir: NO_DIRECTION.has(effect) ? undefined : dir,
        noClickAdvance: kit.checked("slide-trans-click") ? undefined : true,
        advanceAfterMs: kit.checked("slide-trans-timed") ? Math.round(seconds * 1000) : undefined,
        transitionMs: durationMs(),
      };
    }

    function applyTransition(all) {
      if (durationMs() === null) return kit.note("slide-trans-status", "기간은 0~" + MAX_TRANSITION_MS / 1000 + "초여야 합니다.");
      const fields = transitionFields();
      kit.closeDialog(TRANS_DIALOG);
      pushUndoSnapshot(false);
      // Every slide gets its own copy of the sound (a slide changed later must not change the others).
      for (const s of all ? deck : [slide()]) if (s) Object.assign(s, fields, { transitionSound: sound ? { ...sound } : undefined });
      getPanels().renderSlideDeck(getActiveSlideIndex());
      noteActivity();
    }

    const ACTS = { "show-setup": openShowSetup, "transition-dialog": openTransition };

    function run(act) {
      if (!Object.hasOwn(ACTS, act)) return false;
      ACTS[act]();
      return true;
    }

    function bind() {
      $("btn-slide-show-ok")?.addEventListener("click", applyShowSetup);
      $("btn-slide-trans-ok")?.addEventListener("click", () => applyTransition(false));
      $("btn-slide-trans-all")?.addEventListener("click", () => applyTransition(true));
      $("slide-trans-effect")?.addEventListener("change", syncDirection);
      $("slide-trans-sound")?.addEventListener("change", onSoundChosen);
      const file = $("slide-trans-sound-file");
      file?.addEventListener("change", () => {
        const picked = file.files?.[0];
        file.value = "";
        if (picked) void Promise.resolve(onSoundFile(picked)).catch(() => kit.note("slide-trans-status", "소리를 넣지 못했습니다."));
      });
      for (const id of [SHOW_DIALOG, TRANS_DIALOG]) {
        $(id)?.querySelectorAll?.("[data-dialog-close]").forEach((btn) => btn.addEventListener("click", () => kit.closeDialog(id)));
      }
    }

    return { bind, run, closeAll: () => [SHOW_DIALOG, TRANS_DIALOG].forEach((id) => kit.closeDialog(id)), canvas };
  }

  host.__EASYOFFICE_CREATE_SLIDE_SHOW_SETUP__ = createSlideShowSetup;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
