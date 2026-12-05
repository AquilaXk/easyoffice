(function (host) {
  "use strict";

  // The zoom a window may take and the steps of its zoom buttons. A document, slide or PDF window zooms
  // from 50 to 200 percent by the steps of the shell's status bar; a sheet window from 10 to 400 percent
  // (the range a sheet view of a file may carry, PD-208) by 10 percent per press, the step of the
  // spreadsheet program's zoom buttons.

  const SHEET = { min: 10, max: 400 };
  const BOARD = { min: 25, max: 400, steps: [25, 33, 50, 67, 75, 90, 100, 125, 150, 200, 300, 400] };
  const OTHER = { min: 50, max: 200, steps: [75, 90, 100, 125, 150] };

  const rangeOf = (module) => (module === "SHEET" ? SHEET : module === "BOARD" ? BOARD : OTHER);

  // The zoom `delta` button presses from `current`.
  function step(module, current, delta) {
    const range = rangeOf(module);
    const cur = Math.round(Number(current) || 100);
    if (module === "SHEET") return Math.max(range.min, Math.min(range.max, Math.round(cur / 10) * 10 + delta * 10));
    if (module === "BOARD") {
      if (delta > 0) return range.steps.find((z) => z > cur) ?? range.max;
      if (delta < 0) {
        for (let i = range.steps.length - 1; i >= 0; i -= 1) {
          if (range.steps[i] < cur) return range.steps[i];
        }
        return range.min;
      }
      return Math.max(range.min, Math.min(range.max, cur));
    }
    const at = range.steps.indexOf(cur);
    return range.steps[Math.max(0, Math.min(range.steps.length - 1, (at < 0 ? 2 : at) + delta))];
  }

  // The status bar's slider takes the range of the window.
  function syncSlider(slider, module) {
    const range = rangeOf(module);
    if (!slider) return;
    slider.min = String(range.min);
    slider.max = String(range.max);
  }

  // What the zoom of the canvas stage (`.canvas-stage` takes CSS `zoom`) does to the numbers the page reads. The pointer
  // (`clientX`) is in screen px and so is the box of a zoomed element in an engine that follows the standardized `zoom`
  // (Chromium 128+, WebKit 26.4+). Before it, WebKit answers `getBoundingClientRect` in the unzoomed units of the element
  // (PD-456). `screenRect` is the box in screen px on both; `toLayout` turns a distance the pointer moved into the px of the
  // layout the stage holds (a column width, a position of an object).
  const STAGE = ".canvas-stage";
  let rectInScreenUnits = null;

  // True when `getBoundingClientRect` of a zoomed element answers in screen px; asked once with a 10px box at `zoom: 2`.
  function reportsScreenUnits() {
    if (rectInScreenUnits !== null) return rectInScreenUnits;
    const probe = host.document.createElement("div");
    Object.assign(probe.style, { position: "absolute", left: "-100px", top: "0", width: "10px", height: "10px", zoom: "2", visibility: "hidden" });
    host.document.body.appendChild(probe);
    const width = probe.getBoundingClientRect().width;
    probe.remove();
    rectInScreenUnits = width !== 10;
    return rectInScreenUnits;
  }

  // The zoom of the stage as a factor (150% is 1.5); 1 without a stage or a zoom.
  function scale() {
    const percent = Number.parseFloat(host.document?.querySelector(STAGE)?.style?.zoom);
    return percent > 0 ? percent / 100 : 1;
  }

  const toLayout = (screenPx) => screenPx / scale();

  // The box of `el` in screen px, like the pointer: what `getBoundingClientRect` says where the engine follows the standard,
  // that box times the zoom of the stage where it does not.
  function screenRect(el) {
    const rect = el.getBoundingClientRect();
    const k = el.closest?.(STAGE) && !reportsScreenUnits() ? scale() : 1;
    if (k === 1) return rect;
    const [left, top, width, height] = [rect.left * k, rect.top * k, rect.width * k, rect.height * k];
    return { left, top, width, height, x: left, y: top, right: left + width, bottom: top + height };
  }

  // `100vh` in px, for a length inside the stage that must not depend on how the engine zooms `vh` (`.slide-stage`).
  const syncViewportHeight = () => host.document?.documentElement?.style?.setProperty("--window-height", (host.innerHeight || 0) + "px");
  if (host.innerHeight > 0) {
    syncViewportHeight();
    host.addEventListener?.("resize", syncViewportHeight);
  }

  host.__EASYOFFICE_ZOOM__ = Object.assign(host.__EASYOFFICE_ZOOM__ || {}, { scale, toLayout, screenRect });
  host.__EASYOFFICE_ZOOM_RANGE__ = { rangeOf, step, syncSlider, SHEET_MIN: SHEET.min, SHEET_MAX: SHEET.max };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
