(function (host) {
  "use strict";

  // 레이아웃 > 단 (하나, 둘, 셋, 왼쪽, 오른쪽, 기타 단…) and 단 나누기 (`ECMA-376-1` §17.6.4 `w:cols`, W3C CSS Multi-column Layout,
  // `PD-401` / `PD-415`): renders multi-column layout via CSS `column-count`, `column-gap`, and `column-rule`, storing asymmetric
  // two-column preset metadata (`narrow`) in `eoWordMeta.columns` and column breaks in `data-eo-col-break`.

  const TWIPS_PER_MM = 1440 / 25.4;
  const TWIPS_PER_PX = 15;
  const MAX_COLUMNS = 12;
  const MAX_GAP_TWIPS = 5000;
  const DEFAULT_GAP = 720;
  const RULE = "1px solid #000000";
  const PRESETS = {
    "layout-columns-1": { count: 1, narrow: "none" },
    "layout-columns-2": { count: 2, narrow: "none" },
    "layout-columns-3": { count: 3, narrow: "none" },
    "layout-columns-left": { count: 2, narrow: "first" },
    "layout-columns-right": { count: 2, narrow: "last" },
  };
  const meta = () => host.__EASYOFFICE_SAVE_DOC_META__;
  const feedback = (env, text) => {
    const el = env.document.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  };

  const columnsOf = (editor) => meta().readWordMeta(editor.dataset.eoWordMeta).columns ?? { gap: DEFAULT_GAP, sep: false, narrow: "none" };

  // Draws the document's columns (including asymmetric left/right narrow column visual widths and per-section columns; PD-429).
  function sync(editor) {
    if (!editor) return;
    const count = Number.parseInt(editor.style.columnCount || "1", 10) || 1;
    const { gap, sep, narrow, w1Mm, w2Mm } = columnsOf(editor);
    editor.style.columnGap = count > 1 ? Math.round(gap / TWIPS_PER_PX) + "px" : "";
    editor.style.columnRule = count > 1 && sep ? RULE : "";
    if (count === 2 && (narrow === "first" || narrow === "last")) {
      editor.dataset.eoColNarrow = narrow;
      const a = Number.isFinite(w1Mm) && w1Mm > 0 ? w1Mm : narrow === "first" ? 50 : 100;
      const b = Number.isFinite(w2Mm) && w2Mm > 0 ? w2Mm : narrow === "first" ? 100 : 50;
      editor.style.setProperty("--col-w1", a + "fr");
      editor.style.setProperty("--col-w2", b + "fr");
    } else {
      delete editor.dataset.eoColNarrow;
      editor.style.removeProperty("--col-w1");
      editor.style.removeProperty("--col-w2");
    }
  }

  // Finds top-level blocks in the section surrounding the active block (between `data-eo-section-break` markers).
  function sectionBlocksOf(editor, activeBlock) {
    const kids = Array.from(editor.children || []).filter((el) => {
      const ds = el.dataset || {};
      return !ds.eoHf && !ds.eoNotes && !ds.eoComments && el.tagName !== "FOOTER";
    });
    if (kids.length === 0) return [];
    let idx = activeBlock ? kids.indexOf(activeBlock) : 0;
    if (idx < 0) idx = 0;
    let start = idx;
    while (start > 0 && !kids[start - 1].dataset?.eoSectionBreak) start -= 1;
    let end = idx;
    while (end < kids.length - 1 && !kids[end].dataset?.eoSectionBreak) end += 1;
    return kids.slice(start, end + 1);
  }

  function setColumns(env, { count, gap, sep, narrow, w1Mm, w2Mm, applyTo = "whole" }) {
    const root = env.editor;
    if (applyTo === "section") {
      const range = env.runs.currentRange?.();
      const active = range && host.__EASYOFFICE_DOC_RUNS__?.blocksInRange?.(root, range)?.[0];
      const blocks = sectionBlocksOf(root, active);
      if (blocks.length === 0) return false;
      const secNarrow = count === 2 && (narrow === "first" || narrow === "last") ? narrow : "none";
      const colsAttr = `${count},${secNarrow === "none" ? 1 : 0},${gap}`;
      const lookAttr = sep || secNarrow !== "none" ? `${sep ? 1 : 0},${secNarrow}` : "";
      env.runs.withUndo(() => {
        for (const el of blocks) {
          if (count > 1) {
            el.dataset.eoCols = colsAttr;
            if (lookAttr) el.dataset.eoColLook = lookAttr;
            else delete el.dataset.eoColLook;
          } else {
            delete el.dataset.eoCols;
            delete el.dataset.eoColLook;
          }
        }
        return { changed: true };
      });
      return true;
    }
    const settings = meta().readWordMeta(root.dataset.eoWordMeta);
    const cols = {
      gap,
      sep,
      narrow: count === 2 ? narrow : "none",
      ...(count === 2 && narrow !== "none" && w1Mm > 0 && w2Mm > 0 ? { w1Mm, w2Mm } : {}),
    };
    const now = columnsOf(root);
    const same = Number.parseInt(root.style.columnCount || "1", 10) === count && now.gap === cols.gap && now.sep === cols.sep && now.narrow === cols.narrow && now.w1Mm === cols.w1Mm && now.w2Mm === cols.w2Mm;
    if (same && !root.querySelector("[data-eo-cols]")) return false;
    env.runs.withUndo(() => {
      settings.columns = cols;
      const packed = meta().packWordMeta(settings);
      if (packed) root.dataset.eoWordMeta = packed;
      else delete root.dataset.eoWordMeta;
      root.style.columnCount = count > 1 ? String(count) : "";
      // The columns the file gave to single paragraphs give way to the document's.
      for (const el of root.querySelectorAll("[data-eo-cols], [data-eo-cols-look], [data-eo-col-look]")) {
        delete el.dataset.eoCols;
        delete el.dataset.eoColLook;
        delete el.dataset.eoColsLook;
      }
      sync(root);
      return { changed: true };
    });
    return true;
  }

  function openDialog(env, kit) {
    const root = env.editor;
    const count = Math.max(1, Number.parseInt(root.style.columnCount || "1", 10) || 1);
    const { gap, sep, narrow, w1Mm, w2Mm } = columnsOf(root);
    kit.setVal("doc-col-count", String(count));
    kit.setChecked("doc-col-sep", sep);
    kit.setVal("doc-col-gap", (gap / TWIPS_PER_MM).toFixed(1));
    kit.setSelect("doc-col-narrow", narrow);
    kit.setVal("doc-col-w1", String(w1Mm || (narrow === "first" ? 50 : narrow === "last" ? 100 : 75)));
    kit.setVal("doc-col-w2", String(w2Mm || (narrow === "first" ? 100 : narrow === "last" ? 50 : 75)));
    kit.setSelect("doc-col-apply-to", "whole");
    kit.note("doc-col-status", "");
    kit.openDialog("doc-columns-dialog");
  }

  function applyDialog(env, kit) {
    const count = Math.round(Number(kit.val("doc-col-count")));
    const gap = Math.round(Number(kit.val("doc-col-gap")) * TWIPS_PER_MM);
    if (!(count >= 1 && count <= MAX_COLUMNS)) return kit.note("doc-col-status", "단 개수는 1에서 " + MAX_COLUMNS + " 사이여야 합니다");
    if (!(gap >= 0 && gap <= MAX_GAP_TWIPS)) return kit.note("doc-col-status", "간격은 0에서 " + (MAX_GAP_TWIPS / TWIPS_PER_MM).toFixed(0) + "mm 사이여야 합니다");
    const narrow = count === 2 ? kit.val("doc-col-narrow") : "none";
    const w1Mm = Number(kit.val("doc-col-w1"));
    const w2Mm = Number(kit.val("doc-col-w2"));
    if (count === 2 && narrow !== "none" && (!(w1Mm >= 10 && w1Mm <= 400) || !(w2Mm >= 10 && w2Mm <= 400))) {
      return kit.note("doc-col-status", "단 너비는 10에서 400mm 사이여야 합니다");
    }
    const applyTo = kit.val("doc-col-apply-to") === "section" ? "section" : "whole";
    setColumns(env, { count, gap, sep: kit.checked("doc-col-sep"), narrow, w1Mm, w2Mm, applyTo });
    kit.closeDialog("doc-columns-dialog");
    feedback(env, count > 1 ? "단 " + count + "개 적용 완료" : "한 단으로 되돌렸습니다");
  }

  // 단 나누기: the paragraph at the caret starts in the next column.
  function columnBreak(env) {
    const range = env.runs.currentRange();
    const block = range && host.__EASYOFFICE_DOC_RUNS__.blocksInRange(env.editor, range)[0];
    if (!block || block.parentNode !== env.editor) return feedback(env, "단 나누기를 넣을 문단 안에 커서를 놓으세요");
    const on = block.dataset.eoColBreak !== "1";
    env.runs.withUndo(() => {
      if (on) block.dataset.eoColBreak = "1";
      else delete block.dataset.eoColBreak;
      return { changed: true };
    });
    feedback(env, on ? "단 나누기 삽입 완료" : "단 나누기를 지웠습니다");
  }

  function install(env0) {
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env0.document);
    let env = env0;
    env0.document.getElementById("btn-doc-col-ok")?.addEventListener("click", () => applyDialog(env, kit));
    const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
    for (const [cmd, preset] of Object.entries(PRESETS)) {
      commands.register(cmd, (e) => {
        env = e;
        const { gap, sep } = columnsOf(e.editor);
        if (setColumns(e, { count: preset.count, gap, sep: preset.count === 1 ? false : sep, narrow: preset.narrow })) {
          feedback(e, preset.count > 1 ? "단 " + preset.count + "개 적용 완료" : "한 단으로 되돌렸습니다");
        }
      });
    }
    // The ribbon's 단 command (`doc-effect` in `ribbon-history.js`) and the menu's 기타 단… open the dialog through `open`.
    commands.register("layout-columns-dialog", (e) => ((env = e), openDialog(e, kit)));
    commands.register("layout-column-break", columnBreak);
  }

  const installed = { done: false };
  for (const cmd of [...Object.keys(PRESETS), "layout-columns-dialog", "layout-column-break"]) {
    host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register(cmd, (env) => {
      if (!installed.done) {
        installed.done = true;
        install(env);
      }
      host.__EASYOFFICE_DOC_WORD_COMMANDS__.run(cmd, env);
    });
  }

  // Opens the 단 dialog for `env` (`{ document, editor, runs }`): the ribbon command and the menu's 기타 단… call it.
  const open = (env) => host.__EASYOFFICE_DOC_WORD_COMMANDS__.run("layout-columns-dialog", { module: "DOC", ...env });
  host.__EASYOFFICE_DOC_WORD_COLUMNS__ = { sync, open, columnsOf, setColumns, PRESETS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
