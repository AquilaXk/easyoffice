(function (host) {
  "use strict";

  // 전환 ▸ 미리 보기 and 애니메이션 ▸ 미리 보기 of the slide editor (PD-443): the slide on the stage is drawn once the way the slide show
  // draws it, over the stage, and taken away when it has played. Nothing is written: the frame is `buildSlideFrame`'s (the show's
  // and the slide sorter's), the transition is the show's CSS animation (`styles.css`, with the slide's run time and side), the
  // transition sound is the show's (`slide-media.js`), and the animations are the show's click steps played one after the other by
  // `slide-show-anim.js`. The transition comes in over the slide before it (the first slide over a blank page).
  const HOLD_MS = 400; // how long the finished slide stays before the preview goes
  const DEFAULT_TRANSITION_MS = 400; // the show's run time for a slide with none (`styles.css`)
  const MAX_PREVIEW_MS = 120000; // an animation that runs longer is cut

  function createSlidePreview(deps, canvas, ops) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels } = deps;
    const $ = (id) => document.getElementById(id);
    let layer = null;
    let timer = null;
    let anim = null;
    let sound = null;

    function stop() {
      if (timer !== null) host.clearTimeout(timer);
      timer = null;
      host.__EASYOFFICE_SLIDE_MEDIA__?.stopSound(sound);
      sound = null;
      anim?.stopPreview();
      anim = null;
      layer?.remove();
      layer = null;
    }

    // The layer over the stage with the frame of the slide being edited (and, for a transition, the slide before it under it).
    function open(withTransition) {
      const idx = getActiveSlideIndex();
      const slide = deck[idx];
      const stage = $("slide-stage-box");
      if (!slide || !stage) return null;
      stop();
      getPanels().syncActiveSlideDomStylesToDeck?.();
      layer = document.createElement("div");
      layer.className = "slide-preview-layer";
      layer.setAttribute("role", "img");
      layer.setAttribute("aria-label", withTransition ? "전환 미리 보기" : "애니메이션 미리 보기");
      if (withTransition && idx > 0) layer.appendChild(ops.buildFrame(deck[idx - 1], idx - 1));
      const frame = ops.buildFrame(slide, idx);
      ops.paintTransition(frame, slide, { effect: withTransition });
      layer.appendChild(frame);
      // A click on the preview ends it.
      layer.addEventListener("click", stop);
      stage.appendChild(layer);
      return { slide, frame };
    }

    function finishAfter(ms) {
      timer = host.setTimeout(stop, Math.min(MAX_PREVIEW_MS, ms) + HOLD_MS);
    }

    function previewTransition() {
      const shown = open(true);
      if (!shown) return;
      sound = host.__EASYOFFICE_SLIDE_MEDIA__?.playSound(shown.slide.transitionSound) ?? null;
      finishAfter(Number.isFinite(shown.slide.transitionMs) ? shown.slide.transitionMs : DEFAULT_TRANSITION_MS);
    }

    function previewAnimations() {
      const shown = open(false);
      if (!shown) return;
      if (!(shown.slide.anims || []).length) {
        const fb = $("status-command-feedback");
        if (fb) fb.textContent = "이 슬라이드에는 애니메이션이 없습니다";
        finishAfter(0);
        return;
      }
      anim = host.__EASYOFFICE_CREATE_SHOW_ANIM__();
      anim.start(shown.frame, shown.slide, { complete: false });
      // An animation that never ends (a long chain) is cut at the limit; the end of the last step takes the preview away sooner.
      timer = host.setTimeout(stop, MAX_PREVIEW_MS);
      anim.playAll(() => {
        host.clearTimeout(timer);
        finishAfter(0);
      });
    }

    const ACTS = { "transition-preview": previewTransition, "anim-preview": previewAnimations };

    function run(act) {
      if (!Object.hasOwn(ACTS, act)) return false;
      ACTS[act]();
      return true;
    }

    return { run, bind() {}, closeAll: stop, isPlaying: () => layer !== null };
  }

  host.__EASYOFFICE_CREATE_SLIDE_PREVIEW__ = createSlidePreview;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
