(function (host) {
  "use strict";

  // The keyframes of the animation effects of PD-455 in the slide show and in the animation preview: 도형, 바퀴, 분할, 올라오기 (entrance
  // and exit), 펄스, 색 윤곽선 and 흔들기 (emphasis). The browser cannot interpolate a mask or a wheel, so a reveal is a run of STEPS
  // keyframes, each one the mask (or the clip) of one moment; the slide show (`slide-show-anim.js`) plays them like any other keyframes.
  // An exit plays the entrance backwards. The options are the file engine's (`option`: the shape 0 원, 1 상자, 2 마름모, 3 더하기; the
  // spokes of a wheel; the way a split opens 0 가로 안쪽, 1 가로 바깥쪽, 2 세로 안쪽, 3 세로 바깥쪽).
  // Reuse (구현 원칙 3단계): (1) the Web Animations keyframes the show already plays; (2) the show's `pair` and `settle` rules; (3) the
  // mask and clip shapes are written here.
  const STEPS = 16;
  const PLUS_REACH = 250;
  const ACCENT = "#ED7D31";

  const pct = (v) => Math.round(v * 100) / 100 + "%";

  // The shapes of a hole in the box, `h` from 1 (the hole is the whole box) to 0 (no hole): a clip with an even-odd hole, or a mask.
  const SHAPES = [
    (h) => ({ maskImage: `radial-gradient(circle farthest-corner at 50% 50%, transparent ${pct(h * 100)}, #000 ${pct(h * 100)})` }),
    (h) => {
      const a = pct(50 * (1 - h)), b = pct(100 - 50 * (1 - h));
      return { clipPath: `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${a} ${a}, ${b} ${a}, ${b} ${b}, ${a} ${b}, ${a} ${a})` };
    },
    (h) => {
      const d = h * 100;
      return { clipPath: `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, 50% ${pct(50 - d)}, ${pct(50 + d)} 50%, 50% ${pct(50 + d)}, ${pct(50 - d)} 50%, 50% ${pct(50 - d)})` };
    },
    (h) => {
      const w = h * 100, lo = pct(50 - w), hi = pct(50 + w), far = pct(PLUS_REACH), near = pct(-PLUS_REACH);
      const hole = [[lo, near], [hi, near], [hi, lo], [far, lo], [far, hi], [hi, hi], [hi, far], [lo, far], [lo, hi], [near, hi], [near, lo], [lo, lo], [lo, near]];
      return { clipPath: `polygon(evenodd, 0 0, 100% 0, 100% 100%, 0 100%, 0 0, ${hole.map(([x, y]) => `${x} ${y}`).join(", ")})` };
    },
  ];

  // A wheel of `spokes` blades: the visible part of each of the equal sectors grows from nothing to the whole sector.
  const wheel = (spokes, t) => {
    const sector = 360 / spokes;
    return { maskImage: `repeating-conic-gradient(from 0deg at 50% 50%, #000 0deg ${Math.round(sector * t * 100) / 100}deg, transparent 0deg ${sector}deg)` };
  };

  // A split: the visible strips of the box at moment `t`; vertical ones are columns, horizontal ones rows.
  const split = (option, t) => {
    const toward = option === 2 || option === 0 ? "in" : "out";
    const axis = option >= 2 ? "to right" : "to bottom";
    const edge = pct(50 * t), rest = pct(100 - 50 * t), middleLo = pct(50 - 50 * t), middleHi = pct(50 + 50 * t);
    const image = toward === "in"
      ? `linear-gradient(${axis}, #000 ${edge}, transparent ${edge}, transparent ${rest}, #000 ${rest})`
      : `linear-gradient(${axis}, transparent ${middleLo}, #000 ${middleLo}, #000 ${middleHi}, transparent ${middleHi})`;
    return { maskImage: image };
  };

  // Each step's mask is also given with the engine's prefix, which older WebKit builds still need.
  const masked = (style) => (style.maskImage ? { ...style, webkitMaskImage: style.maskImage } : style);

  function steps(styleAt, base, entering) {
    const frames = Array.from({ length: STEPS + 1 }, (_, i) => ({
      ...masked(styleAt(i / STEPS)),
      transform: base,
      visibility: "visible",
      offset: i / STEPS,
    }));
    return entering ? frames : leaving(frames.reverse().map((f, i) => ({ ...f, offset: i / STEPS })));
  }

  // The last keyframe of an exit hides the object: a keyframe that said `visible` would hold it shown after the effect has played.
  const leaving = (frames) => [...frames.slice(0, -1), { ...frames.at(-1), visibility: "hidden" }];

  // The keyframes of the effect of `a` on a card whose base transform is `base` and whose box is `cr`; null for an effect this
  // module does not play.
  function keyframes(a, base, cr) {
    const entering = a.class === "entrance";
    switch (a.effect) {
      case "shape": {
        const make = SHAPES[a.option] ?? SHAPES[0];
        return steps((t) => make(1 - t), base, entering);
      }
      case "wheel":
        return steps((t) => wheel(Number.isInteger(a.option) && a.option > 0 ? a.option : 4, t), base, entering);
      case "split":
        return steps((t) => split(a.option, t), base, entering);
      case "float": {
        const rise = `translateY(${Math.round(cr.height * 0.25)}px)`;
        const hidden = { transform: `${rise} ${base}`, opacity: 0, visibility: "visible" };
        const shown = { transform: base, opacity: 1, visibility: "visible" };
        return entering ? [hidden, shown] : leaving([shown, hidden]);
      }
      case "pulse":
        return [{ transform: base }, { transform: `${base} scale(1.05)` }, { transform: base }];
      case "teeter":
        return [{ transform: base }, { transform: `${base} rotate(3deg)` }, { transform: `${base} rotate(-3deg)` }, { transform: base }];
      case "lineColor":
        return [{ outline: "0 solid transparent" }, { outline: `3px solid ${ACCENT}` }, { outline: "0 solid transparent" }];
      default:
        return null;
    }
  }

  host.__EASYOFFICE_SLIDE_SHOW_EFFECTS__ = { keyframes, STEPS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
