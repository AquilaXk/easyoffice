(function (host) {
  "use strict";

  // 레이아웃 > 하이픈 넣기 (`없음`, `자동`, `하이픈 넣기 옵션…`, `PD-421`).
  // Stores document hyphenation settings in `#doc-editor[data-eo-word-meta]` (`eoWordMeta.hyphenation`)
  // and applies CSS `hyphens: auto` / `hyphenate-limit-lines` for live WebKit screen and print layout.

  const TWIPS_PER_MM = 1440 / 25.4;
  const DEFAULT_ZONE_TWIPS = 360;
  const MAX_ZONE_TWIPS = 14400;
  const MAX_LIMIT = 32767;

  const meta = () => host.__EASYOFFICE_SAVE_DOC_META__;
  const feedback = (env, text) => {
    const el = env.document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  function sync(editor) {
    if (!editor) return;
    const h = meta()?.readWordMeta(editor.dataset.eoWordMeta).hyphenation;
    if (h?.auto) {
      editor.dataset.eoHyphenation = "auto";
      if (Number.isInteger(h.limit) && h.limit > 0) {
        editor.style.setProperty("-webkit-hyphenate-limit-lines", String(h.limit));
        editor.style.setProperty("hyphenate-limit-lines", String(h.limit));
      } else {
        editor.style.removeProperty("-webkit-hyphenate-limit-lines");
        editor.style.removeProperty("hyphenate-limit-lines");
      }
    } else {
      delete editor.dataset.eoHyphenation;
      editor.style.removeProperty("-webkit-hyphenate-limit-lines");
      editor.style.removeProperty("hyphenate-limit-lines");
    }
  }

  function applyHyphenation(env, nextValue) {
    const root = env.editor;
    const before = root.dataset.eoWordMeta || "";
    const settings = meta().readWordMeta(before);
    if (nextValue?.auto) {
      settings.hyphenation = nextValue;
    } else {
      delete settings.hyphenation;
    }
    const after = meta().packWordMeta(settings);
    if (after === before) {
      sync(root);
      return false;
    }
    env.runs.withUndo(() => {
      if (after) root.dataset.eoWordMeta = after;
      else delete root.dataset.eoWordMeta;
      sync(root);
      return { changed: true };
    });
    host.__EASYOFFICE_DOC_PAGES__?.schedule?.();
    return true;
  }

  function openOptions(env, kit) {
    const h = meta().readWordMeta(env.editor.dataset.eoWordMeta).hyphenation;
    kit.setChecked("doc-hy-auto", Boolean(h?.auto));
    kit.setChecked("doc-hy-caps", h ? h.caps !== false : true);
    const zoneTwips = h?.zoneTwips ?? DEFAULT_ZONE_TWIPS;
    kit.setVal("doc-hy-zone", (zoneTwips / TWIPS_PER_MM).toFixed(1));
    kit.setVal("doc-hy-limit", String(h?.limit ?? 0));
    kit.note("doc-hy-status", "");
    kit.openDialog("doc-hyphenation-dialog");
  }

  function submitOptions(env, kit) {
    const auto = kit.checked("doc-hy-auto");
    if (!auto) {
      applyHyphenation(env, null);
      kit.closeDialog("doc-hyphenation-dialog");
      feedback(env, "하이픈 넣기를 껐습니다");
      return;
    }
    const caps = kit.checked("doc-hy-caps");
    const zoneMm = Number(kit.val("doc-hy-zone"));
    const zoneTwips = Math.round(zoneMm * TWIPS_PER_MM);
    const limitRaw = Number(kit.val("doc-hy-limit") || 0);
    const limit = Math.round(limitRaw);
    if (!Number.isFinite(zoneMm) || zoneTwips < 1 || zoneTwips > MAX_ZONE_TWIPS) {
      kit.note("doc-hy-status", "하이픈 넣기 구역은 0.1~254mm 사이여야 합니다.");
      return;
    }
    if (!Number.isFinite(limitRaw) || limit < 0 || limit > MAX_LIMIT) {
      kit.note("doc-hy-status", "연속 하이픈 제한은 0~32767 사이여야 합니다.");
      return;
    }
    const next = { auto: true, caps, zoneTwips };
    if (limit > 0) next.limit = limit;
    applyHyphenation(env, next);
    kit.closeDialog("doc-hyphenation-dialog");
    feedback(env, "하이픈 넣기 옵션 적용 완료");
  }

  function install(env0) {
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env0.document);
    let env = env0;
    env0.document.getElementById("btn-doc-hy-ok")?.addEventListener("click", () => submitOptions(env, kit));
    const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
    commands.register("layout-hyphen-none", (e) => {
      env = e;
      applyHyphenation(e, null);
      feedback(e, "하이픈 넣기를 껐습니다");
    });
    commands.register("layout-hyphen-auto", (e) => {
      env = e;
      const cur = meta().readWordMeta(e.editor.dataset.eoWordMeta).hyphenation;
      const next = {
        auto: true,
        caps: cur ? cur.caps !== false : true,
        ...(cur?.zoneTwips ? { zoneTwips: cur.zoneTwips } : {}),
        ...(cur?.limit ? { limit: cur.limit } : {}),
      };
      applyHyphenation(e, next);
      feedback(e, "자동 하이픈 넣기 적용 완료");
    });
    commands.register("layout-hyphen-options", (e) => {
      env = e;
      openOptions(e, kit);
    });
  }

  const installed = { done: false };
  for (const cmd of ["layout-hyphen-none", "layout-hyphen-auto", "layout-hyphen-options"]) {
    host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register(cmd, (env) => {
      if (!installed.done) {
        installed.done = true;
        install(env);
      }
      host.__EASYOFFICE_DOC_WORD_COMMANDS__.run(cmd, env);
    });
  }

  host.__EASYOFFICE_DOC_HYPHENATION__ = { sync, applyHyphenation };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
