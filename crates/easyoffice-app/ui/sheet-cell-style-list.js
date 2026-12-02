// Clean-room workbook named cell style registry (`ECMA-376-1` §§18.8.7 `cellStyles`, 18.8.9 `cellStyleXfs`,
// `PD-404` / `PD-415`): manages workbook style definitions, 1-based `cs` indices, `apply*` component masks,
// and an O(1) lowercase name lookup index preserving exact list order.
(function (host) {
  "use strict";

  const PARTS = Object.freeze({ number: 1, alignment: 2, font: 4, border: 8, fill: 16, protection: 32 });
  const ALL_PARTS = 63;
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
  const byKey = new Map();

  const codec = () => host.__EASYOFFICE_SHEET_STYLE_CODEC__;
  const keyOf = (name) => String(name).toLowerCase();
  const indexOf = (name) => byKey.get(keyOf(name)) ?? -1;

  function rebuildIndex() {
    byKey.clear();
    for (let i = 0; i < list.length; i += 1) byKey.set(keyOf(list[i].name), i);
  }

  function cleanName(raw) {
    const name = String(raw ?? "");
    const ok =
      name.length > 0 &&
      name === name.trim() &&
      [...name].length <= MAX_NAME_CHARS &&
      !/[\u0000-\u001f\u007f-\u009f]/.test(name) &&
      !RESERVED.has(keyOf(name));
    return ok ? name : "";
  }

  function sanitize(entries) {
    const out = [];
    const seen = new Set();
    for (const e of Array.isArray(entries) ? entries : []) {
      const name = cleanName(e?.name);
      const k = name ? keyOf(name) : "";
      if (!name || seen.has(k) || out.length >= MAX_STYLES) continue;
      seen.add(k);
      const entry = {
        name,
        parts: Number.isInteger(e.parts) && e.parts >= 0 && e.parts <= ALL_PARTS ? e.parts : ALL_PARTS,
        style: e.style && typeof e.style === "object" ? { ...e.style } : {},
      };
      // Builtin IDs 8 and 9 are reserved for Hyperlink styles and kept separate from named cell styles.
      if (Number.isInteger(e.builtin) && e.builtin > 0 && e.builtin <= 53 && e.builtin !== 8 && e.builtin !== 9) {
        entry.builtin = e.builtin;
      }
      out.push(entry);
    }
    return out;
  }

  function hydrate(res) {
    list = sanitize(res?.cellStyles);
    rebuildIndex();
  }

  const payloadField = () => (list.length > 0 ? { cellStyles: list.map((e) => ({ ...e, style: { ...e.style } })) } : {});
  const get = (name) => list[indexOf(name)] || null;
  const names = () => list.map((e) => e.name);
  const refOf = (name) => (name ? indexOf(name) + 1 : 0);
  const nameAt = (cs) => list[cs - 1]?.name || "";

  function toWire(style) {
    const wire = codec()?.styleToPayload(style, null, null) ?? {};
    if (style?.numFmt) wire.nf = style.numFmt;
    return wire;
  }

  function fromWire(wire) {
    const { nf, ...rest } = wire || {};
    return codec()?.styleFromPayload(nf ? { ...rest, nf: 1 } : rest, nf ? [nf] : [], null) ?? {};
  }

  function define(entry) {
    const name = cleanName(entry?.name);
    if (!name) return { ok: false, error: "스타일 이름이 올바르지 않습니다. 앞뒤 공백, 줄바꿈, 표준은 쓸 수 없습니다." };
    const k = keyOf(name);
    const at = byKey.get(k) ?? -1;
    if (at < 0 && list.length >= MAX_STYLES) return { ok: false, error: "셀 스타일은 " + MAX_STYLES + "개까지 만들 수 있습니다." };
    const next = { name, parts: entry.parts & ALL_PARTS, style: entry.style || {} };
    if (entry.builtin) next.builtin = entry.builtin;
    if (at < 0) {
      byKey.set(k, list.length);
      list.push(next);
    } else {
      list[at] = next;
    }
    return { ok: true };
  }

  function remove(name) {
    const k = keyOf(name);
    const at = byKey.get(k) ?? -1;
    if (at < 0) return false;
    list.splice(at, 1);
    byKey.delete(k);
    for (let i = at; i < list.length; i += 1) byKey.set(keyOf(list[i].name), i);
    return true;
  }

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

  function mergeEntries(entries, { overwrite = false } = {}) {
    const clean = sanitize(entries);
    let added = 0;
    for (const entry of clean) {
      const k = keyOf(entry.name);
      const exists = byKey.has(k);
      if (exists && !overwrite) continue;
      if (!exists && list.length >= MAX_STYLES) break;
      const res = define(entry);
      if (res.ok) added += 1;
    }
    return added;
  }

  host.__EASYOFFICE_SHEET_CELL_STYLE_LIST__ = Object.freeze({
    PARTS, ALL_PARTS, PART_KEYS, MAX_STYLES, cleanName, hydrate, payloadField, get, names, refOf, nameAt, toWire, fromWire, define, remove, keysOf, partsOfKeys, mergeEntries,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
