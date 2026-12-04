(function (host) {
  "use strict";

  // 글꼴 크기 크게·작게 (홈 > 글꼴, Ctrl+Shift+> / Ctrl+Shift+<) of the slide editor (PD-443): the standard size list of the office
  // programs' size box. Source: 직접(표준 크기 목록): the sizes are plain data, no code of another project is used. A size between two
  // steps goes to the next step in the direction (13 grows to 14 and shrinks to 12); at the first or last step it stays. The slide
  // canvas keeps a text size within 8~96 pt (`slide-canvas.js`), which are the first and the last step, so no rule is needed past them.
  // 문자 간격 presets are in hundredths of a point (`a:rPr spc`): the office programs' 매우 좁게 -3 pt, 좁게 -1.5 pt, 표준 0,
  // 넓게 3 pt and 매우 넓게 6 pt.
  const SIZE_STEPS = Object.freeze([8, 9, 10, 10.5, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 44, 48, 54, 60, 66, 72, 80, 88, 96]);
  const SPACING_PRESETS = Object.freeze({ "very-tight": -300, tight: -150, normal: 0, loose: 300, "very-loose": 600 });

  // The size one step bigger (`dir` 1) or smaller (`dir` -1) than `pt`.
  function stepSize(pt, dir) {
    const size = Number(pt);
    if (!Number.isFinite(size)) return SIZE_STEPS[0];
    if (dir > 0) return SIZE_STEPS.find((s) => s > size) ?? SIZE_STEPS[SIZE_STEPS.length - 1];
    for (let i = SIZE_STEPS.length - 1; i >= 0; i -= 1) if (SIZE_STEPS[i] < size) return SIZE_STEPS[i];
    return SIZE_STEPS[0];
  }

  host.__EASYOFFICE_SLIDE_FONT_STEPS__ = { SIZE_STEPS, SPACING_PRESETS, stepSize };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
