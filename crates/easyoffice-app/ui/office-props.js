(function (host) {
  "use strict";

  // Shared core document properties controller for SHEET and SLIDE windows (PD-417).
  // Reuses `#doc-properties-dialog` (shared with DOC via `dataset.eoOwner`), keeping
  // control-char stripping and 1,024-byte UTF-8 truncation aligned with Rust `CoreProperties::bounded`.

  const KEYS = ["title", "subject", "author", "keywords", "comments"];
  const MAX_BYTES = 1024;
  const encoder = typeof TextEncoder === "function" ? new TextEncoder() : null;

  function clampUtf8(str, maxBytes) {
    if (!encoder) return str.slice(0, maxBytes);
    if (encoder.encode(str).length <= maxBytes) return str;
    let lo = 0;
    let hi = str.length;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      const isHi = mid > 0 && str.charCodeAt(mid - 1) >= 0xd800 && str.charCodeAt(mid - 1) <= 0xdbff;
      const probe = isHi ? (mid - 1 === lo ? mid + 1 : mid - 1) : mid;
      if (probe <= hi && encoder.encode(str.slice(0, probe)).length <= maxBytes) lo = probe;
      else hi = mid - 1;
    }
    if (lo > 0 && str.charCodeAt(lo - 1) >= 0xd800 && str.charCodeAt(lo - 1) <= 0xdbff) lo -= 1;
    return str.slice(0, lo);
  }

  function cleanValue(raw, keepNewline) {
    if (typeof raw !== "string") return "";
    let out = "";
    for (let i = 0; i < raw.length; i += 1) {
      const code = raw.charCodeAt(i);
      if (code < 0x20 || code === 0x7f) {
        if (keepNewline && code === 0x0a) out += "\n";
        continue;
      }
      out += raw[i];
    }
    return clampUtf8(out.trim(), MAX_BYTES);
  }

  function normalize(raw) {
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
    const out = {};
    let any = false;
    for (const key of KEYS) {
      const cleaned = cleanValue(raw[key], key === "comments");
      if (cleaned) {
        out[key] = cleaned;
        any = true;
      }
    }
    return any ? out : null;
  }

  function same(a, b) {
    for (const key of KEYS) {
      if ((a?.[key] || "") !== (b?.[key] || "")) return false;
    }
    return true;
  }

  let sheetProps = null;

  const getSheet = () => (sheetProps ? { ...sheetProps } : null);
  const setSheet = (raw) => {
    sheetProps = normalize(raw);
  };
  const restoreSheet = (raw) => {
    sheetProps = normalize(raw);
  };
  const sheetSaveField = () => (sheetProps ? { properties: { ...sheetProps } } : {});

  const fileTitle = (doc) =>
    String(doc.getElementById("status-doc-filename")?.textContent ?? "")
      .split(" — ")[0]
      .replace(/\.[^.]+$/, "")
      .trim();

  const feedback = (doc, text) => {
    const el = doc.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  let activeEnv = null;
  let bound = false;

  function bindDialog(doc) {
    if (bound) return;
    bound = true;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    const dlg = doc.getElementById("doc-properties-dialog");
    doc.getElementById("btn-doc-prop-ok")?.addEventListener("click", () => {
      const owner = dlg?.dataset?.eoOwner;
      if (owner !== "sheet" && owner !== "slide") return;
      if (!activeEnv) return;
      const env = activeEnv;
      const raw = {};
      for (const key of KEYS) raw[key] = kit.val("doc-prop-" + key);
      const cur = owner === "sheet" ? getSheet() : normalize(env.slideDeckState?.[0]?.properties);
      if (raw.title.trim() === fileTitle(doc) && !cur?.title) raw.title = "";
      const next = normalize(raw);
      const changed = !same(cur, next);
      if (changed) {
        const pre = typeof env.captureWorkspaceSnapshot === "function" ? env.captureWorkspaceSnapshot(false) : null;
        if (owner === "sheet") {
          setSheet(next);
        } else if (Array.isArray(env.slideDeckState)) {
          for (const slide of env.slideDeckState) {
            if (next) slide.properties = { ...next };
            else delete slide.properties;
          }
        }
        if (pre && typeof env.commitDeferredUndoSnapshot === "function") env.commitDeferredUndoSnapshot(pre);
      }
      kit.closeDialog("doc-properties-dialog");
      feedback(doc, changed ? "문서 속성 적용 완료" : "문서 속성이 그대로입니다");
    });
    dlg?.querySelectorAll("[data-dialog-close]")?.forEach((btn) =>
      btn.addEventListener("click", () => {
        if (dlg.dataset.eoOwner === "sheet" || dlg.dataset.eoOwner === "slide") {
          kit.closeDialog("doc-properties-dialog");
        }
      })
    );
  }

  function openForModule(env) {
    const mod = env?.module;
    if (mod !== "SHEET" && mod !== "SLIDE") return false;
    const doc = env.document;
    bindDialog(doc);
    activeEnv = env;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    const cur = mod === "SHEET" ? getSheet() : normalize(env.slideDeckState?.[0]?.properties);
    const initialTitle = cur?.title || fileTitle(doc);
    for (const key of KEYS) {
      kit.setVal("doc-prop-" + key, key === "title" ? initialTitle : cur?.[key] ?? "");
    }
    const dlg = doc.getElementById("doc-properties-dialog");
    if (dlg) dlg.dataset.eoOwner = mod.toLowerCase();
    kit.openDialog("doc-properties-dialog");
    return true;
  }

  host.__EASYOFFICE_OFFICE_PROPS__ = {
    KEYS,
    MAX_BYTES,
    normalize,
    same,
    getSheet,
    setSheet,
    restoreSheet,
    sheetSaveField,
    openForModule,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
