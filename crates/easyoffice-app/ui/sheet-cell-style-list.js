// 참조 구현 (reference implementation): openpyxl 3.1.5 (MIT; see `THIRD_PARTY_NOTICES.md`), `openpyxl/styles/named_styles.py` 31-70 (`NamedStyle`: a
// name, a `builtinId`, one style) and 191-282 (`_NamedCellStyle`): a workbook keeps one list of named styles and a cell format points at its style.
// The groups a style carries (`parts`) are the `apply*` flags of `cellStyleXfs` (ECMA-376 18.8.9), the 스타일 포함(예제별) checks of the program.

(function (host) {
  "use strict";

  // The workbook's named cell styles (PD-404), in the shape of the save payload's `cellStyles`:
  // `{ name, builtin?, parts, style: { bold, ..., nf: "<code>", font: "<name>", ha, va, wrap, rot, bd, fill, fc, unlocked, ... } }`.
  // A cell's style object names its style by `cellStyle` (the name); the save turns it into `cs`, the 1-based place in this list.
  const PARTS = Object.freeze({ number: 1, alignment: 2, font: 4, border: 8, fill: 16, protection: 32 });
  const ALL_PARTS = 63;
  // The editor style keys of each group.
  const PART_KEYS = Object.freeze({
    number: ["numFmt"],
    alignment: ["textAlign", "verticalAlign", "wrap", "textRotation"],
    font: ["fontWeight", "fontStyle", "textDecoration", "fontSize", "fontFamily", "fontColor"],
    border: ["border"],
    fill: ["fill"],
    protection: ["unlocked", "locked", "hideFormula"],
  });
  const MAX_STYLES = 1000;
  const MAX_NAME_CHARS = 255;
  const RESERVED = new Set(["normal", "표준"]);
  let list = [];

  const codec = () => host.__EASYOFFICE_SHEET_STYLE_CODEC__;
  const keyOf = (name) => String(name).toLowerCase();
  const indexOf = (name) => list.findIndex((e) => keyOf(e.name) === keyOf(name));

  // A name a style can have, or "" (trimmed, 1 to 255 characters, no control character, not the standard style's; `& < > "` are text
  // of a name, the file and the payload escape them and the list draws it as text).
  function cleanName(raw) {
    const name = String(raw ?? "");
    const ok = name.length > 0 && name === name.trim() && [...name].length <= MAX_NAME_CHARS
      && !/[\u0000-\u001f\u007f-\u009f]/.test(name) && !RESERVED.has(keyOf(name));
    return ok ? name : "";
  }

  function sanitize(entries) {
    const out = [];
    const seen = new Set();
    for (const e of Array.isArray(entries) ? entries : []) {
      const name = cleanName(e?.name);
      if (!name || seen.has(keyOf(name)) || out.length >= MAX_STYLES) continue;
      seen.add(keyOf(name));
      const entry = { name, parts: Number.isInteger(e.parts) && e.parts >= 0 && e.parts <= ALL_PARTS ? e.parts : ALL_PARTS, style: e.style && typeof e.style === "object" ? { ...e.style } : {} };
      // 8 and 9 are the hyperlink styles, which the links of a sheet keep; the list does not hold them.
      if (Number.isInteger(e.builtin) && e.builtin > 0 && e.builtin <= 53 && e.builtin !== 8 && e.builtin !== 9) entry.builtin = e.builtin;
      out.push(entry);
    }
    return out;
  }

  // The list of an opened file (`res.cellStyles`); a new workbook has none.
  function hydrate(res) {
    list = sanitize(res?.cellStyles);
  }

  const payloadField = () => (list.length > 0 ? { cellStyles: list.map((e) => ({ ...e, style: { ...e.style } })) } : {});
  const get = (name) => list[indexOf(name)] || null;
  const names = () => list.map((e) => e.name);
  // The 1-based place of a style in the list (the cell's `cs`); 0 when the list has none of that name.
  const refOf = (name) => (name ? indexOf(name) + 1 : 0);
  const nameAt = (cs) => list[cs - 1]?.name || "";

  // The wire style of an editor style object: what the payload's `style` holds, with the format code and the font as text.
  function toWire(style) {
    const wire = codec()?.styleToPayload(style, null, null) ?? {};
    if (style?.numFmt) wire.nf = style.numFmt;
    return wire;
  }

  // The editor style object of a wire style (the format code is text there).
  function fromWire(wire) {
    const { nf, ...rest } = wire || {};
    return codec()?.styleFromPayload(nf ? { ...rest, nf: 1 } : rest, nf ? [nf] : [], null) ?? {};
  }

  // Adds a style or replaces the one of the same name; `{ ok: false, error }` when the list is full or the name cannot be used.
  function define(entry) {
    const name = cleanName(entry?.name);
    if (!name) return { ok: false, error: "스타일 이름이 올바르지 않습니다. 앞뒤 공백, 줄바꿈, 표준은 쓸 수 없습니다." };
    const at = indexOf(name);
    if (at < 0 && list.length >= MAX_STYLES) return { ok: false, error: "셀 스타일은 " + MAX_STYLES + "개까지 만들 수 있습니다." };
    const next = { name, parts: entry.parts & ALL_PARTS, style: entry.style || {} };
    if (entry.builtin) next.builtin = entry.builtin;
    if (at < 0) list.push(next);
    else list[at] = next;
    return { ok: true };
  }

  function remove(name) {
    const at = indexOf(name);
    if (at >= 0) list.splice(at, 1);
    return at >= 0;
  }

  // What applying `entry` writes over a cell: each key of the groups the style carries, the style's value or the empty one.
  function keysOf(entry) {
    const style = fromWire(entry.style);
    const keys = {};
    for (const [part, bit] of Object.entries(PARTS)) {
      if ((entry.parts & bit) === 0) continue;
      for (const key of PART_KEYS[part]) keys[key] = style[key] ?? (key === "border" ? null : "");
    }
    return keys;
  }

  const partsOfKeys = (keys) => Object.entries(PART_KEYS).reduce((bits, [part, group]) => (group.some((k) => k in keys) ? bits | PARTS[part] : bits), 0);

  host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__ = Object.freeze({
    PARTS, ALL_PARTS, PART_KEYS, MAX_STYLES, cleanName, hydrate, payloadField, get, names, refOf, nameAt, toWire, fromWire, define, remove, keysOf, partsOfKeys,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
