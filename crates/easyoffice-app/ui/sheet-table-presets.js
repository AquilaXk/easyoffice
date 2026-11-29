// Built-in ECMA-376 Part 1 Annex G spreadsheet table style definitions (PD-231).
// Generates all 60 standard styles (`TableStyleLight1..21`, `TableStyleMedium1..28`, `TableStyleDark1..11`)
// directly from Annex G theme slots (`t0` light1, `t1` dark1, `t4..t9` accents 1..6) and tint specifications.

(function (host) {
  "use strict";

  const THEME_FAMILY = ["t1", "t4", "t5", "t6", "t7", "t8", "t9"];
  const box4 = (edge) => ({ t: edge, b: edge, l: edge, r: edge });
  const all6 = (edge) => ({ t: edge, b: edge, l: edge, r: edge, h: edge, v: edge });

  const PRESETS = Object.create(null);

  // Dark 1..7 (ECMA-376 Annex G)
  PRESETS.TableStyleDark1 = {
    w: { c: "t0", f: "t1:0.45" },
    h: { b: 1, c: "t0", f: "t1", bd: { b: "medium:t0" } },
    t: { b: 1, c: "t0", f: "t1:0.15", bd: { t: "medium:t0" } },
    fc: { b: 1, c: "t0", f: "t1:0.25", bd: { r: "medium:t0" } },
    lc: { b: 1, c: "t0", f: "t1:0.25", bd: { l: "medium:t0" } },
    r1: { f: "t1:0.25" },
    c1: { f: "t1:0.25" },
  };
  for (let i = 1; i < THEME_FAMILY.length; i += 1) {
    const a = THEME_FAMILY[i];
    PRESETS["TableStyleDark" + (i + 1)] = {
      w: { c: "t0", f: a },
      h: { b: 1, c: "t0", f: "t1", bd: { b: "medium:t0" } },
      t: { b: 1, c: "t0", f: a + ":-0.5", bd: { t: "medium:t0" } },
      fc: { b: 1, c: "t0", f: a + ":-0.25", bd: { r: "medium:t0" } },
      lc: { b: 1, c: "t0", f: a + ":-0.25", bd: { l: "medium:t0" } },
      r1: { f: a + ":-0.25" },
      c1: { f: a + ":-0.25" },
    };
  }

  // Dark 8..11
  [
    ["t0:-0.15", "t1", "t0:-0.35"],
    ["t4:0.8", "t5", "t4:0.6"],
    ["t6:0.8", "t7", "t6:0.6"],
    ["t8:0.8", "t9", "t8:0.6"],
  ].forEach(([wholeFill, headerFill, stripeFill], idx) => {
    PRESETS["TableStyleDark" + (8 + idx)] = {
      w: { f: wholeFill },
      h: { c: "t0", f: headerFill },
      t: { b: 1, c: "t1", bd: { t: "double:t1" } },
      fc: { b: 1, c: "t1" },
      lc: { b: 1, c: "t1" },
      r1: { f: stripeFill },
      c1: { f: stripeFill },
    };
  });

  // Light 1..21
  THEME_FAMILY.forEach((theme, idx) => {
    const ink = idx === 0 ? "t1" : theme + ":-0.25";
    const stripe = idx === 0 ? "t0:-0.15" : theme + ":0.8";
    const thin = "thin:" + theme;
    PRESETS["TableStyleLight" + (idx + 1)] = {
      w: { c: ink, bd: { t: thin, b: thin } },
      h: { b: 1, c: ink, bd: { b: thin } },
      t: { b: 1, c: ink, bd: { t: thin } },
      fc: { b: 1, c: ink },
      lc: { b: 1, c: ink },
      r1: { f: stripe },
      c1: { f: stripe },
    };
    PRESETS["TableStyleLight" + (8 + idx)] = {
      w: { c: "t1", bd: box4(thin) },
      h: { b: 1, c: "t0", f: theme },
      t: { b: 1, c: "t1", bd: { t: "double:" + theme } },
      fc: { b: 1, c: "t1" },
      lc: { b: 1, c: "t1" },
      r1: { bd: { t: thin } },
      r2: { bd: { t: thin } },
      c1: { bd: { l: thin } },
      c2: { bd: { l: thin } },
    };
    PRESETS["TableStyleLight" + (15 + idx)] = {
      w: { c: "t1", bd: all6(thin) },
      h: { b: 1, c: "t1", bd: { b: "medium:" + theme } },
      t: { b: 1, c: "t1", bd: { t: "double:" + theme } },
      fc: { b: 1, c: "t1" },
      lc: { b: 1, c: "t1" },
      r1: { f: stripe },
      c1: { f: stripe },
    };
  });

  // Medium 1..28
  THEME_FAMILY.forEach((theme, idx) => {
    const bandColor = idx === 0 ? "t1" : theme + ":0.4";
    const bandThin = "thin:" + bandColor;
    const stripeLight = idx === 0 ? "t0:-0.15" : theme + ":0.8";
    const wholeDark = idx === 0 ? "t0:-0.15" : theme + ":0.8";
    const stripeDark = idx === 0 ? "t0:-0.35" : theme + ":0.6";

    PRESETS["TableStyleMedium" + (idx + 1)] = {
      w: { c: "t1", bd: { t: bandThin, b: bandThin, l: bandThin, r: bandThin, h: bandThin } },
      h: { b: 1, c: "t0", f: theme },
      t: { b: 1, c: "t1", bd: { t: "double:" + theme } },
      fc: { b: 1, c: "t1" },
      lc: { b: 1, c: "t1" },
      r1: { f: stripeLight },
      c1: { f: stripeLight },
    };

    PRESETS["TableStyleMedium" + (8 + idx)] = {
      w: { c: "t1", f: wholeDark, bd: { h: "thin:t0", v: "thin:t0" } },
      h: { b: 1, c: "t0", f: theme, bd: { b: "thick:t0" } },
      t: { b: 1, c: "t0", f: theme, bd: { t: "thick:t0" } },
      fc: { b: 1, c: "t0", f: theme },
      lc: { b: 1, c: "t0", f: theme },
      r1: { f: stripeDark },
      c1: { f: stripeDark },
    };

    const medDarkWholeBorder =
      idx === 0
        ? { t: "medium:t1", b: "medium:t1", l: "thin:t1", r: "thin:t1", h: "thin:t1", v: "thin:t1" }
        : { t: "medium:t1", b: "medium:t1" };
    PRESETS["TableStyleMedium" + (15 + idx)] = {
      w: { c: "t1", bd: medDarkWholeBorder },
      h: { b: 1, c: "t0", f: theme, bd: { b: "medium:t1" } },
      t: { bd: { t: "double:t1" } },
      fc: { b: 1, c: "t0", f: theme },
      lc: { b: 1, c: "t0", f: theme },
      r1: { f: "t0:-0.15" },
      c1: { f: "t0:-0.15" },
    };

    PRESETS["TableStyleMedium" + (22 + idx)] = {
      w: { c: "t1", f: wholeDark, bd: all6(bandThin) },
      h: { b: 1, c: "t1" },
      t: { b: 1, c: "t1", bd: { t: "medium:" + theme } },
      fc: { b: 1, c: "t1" },
      lc: { b: 1, c: "t1" },
      r1: { f: stripeDark },
      c1: { f: stripeDark },
    };
  });

  host.__EASYOFFICE_SHEET_TABLE_PRESETS__ = PRESETS;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
