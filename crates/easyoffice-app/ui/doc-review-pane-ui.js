(function (host) {
  "use strict";

  // Document Reviewing Pane (`검토 창`), Markup Display modes (`모든 변경 내용` · `단순 변경 내용` ·
  // `변경 내용 없음` · `원본`), and Restrict Editing (`편집 제한…`, `#doc-restrict-dialog`, `PD-471`).
  // Passwords are never stored in plaintext: SHA-256 over salt + password is stored when Web Crypto is available.

  const MARKUP_MODES = Object.freeze({
    all: "모든 변경 내용",
    simple: "단순 변경 내용",
    none: "변경 내용 없음",
    original: "원본",
  });

  const EDIT_LABELS = Object.freeze({
    readOnly: "변경 내용 없음(읽기 전용)",
    comments: "메모",
    trackedChanges: "변경 내용 추적",
    forms: "양식 채우기",
  });

  const metaApi = () => host.__EASYOFFICE_SAVE_DOC_META__;

  const feedback = (document, text) => {
    const el = document?.getElementById?.("status-command-feedback");
    if (el) el.textContent = text;
  };

  function toHex(bytes) {
    return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  }

  function randomSaltHex() {
    const buf = new Uint8Array(16);
    if (host.crypto?.getRandomValues) {
      host.crypto.getRandomValues(buf);
    } else {
      for (let i = 0; i < buf.length; i += 1) buf[i] = ((i * 73 + 19) ^ (Date.now() & 0xff)) & 0xff;
    }
    return toHex(buf);
  }

  async function hashPassword(password, saltHex) {
    const data = new TextEncoder().encode(String(saltHex) + ":" + String(password));
    if (host.crypto?.subtle?.digest) {
      const digest = await host.crypto.subtle.digest("SHA-256", data);
      return toHex(new Uint8Array(digest));
    }
    // Deterministic fallback for headless environments without Web Crypto subtle.
    let h1 = 0x811c9dc5;
    let h2 = 0x01000193;
    for (let i = 0; i < data.length; i += 1) {
      h1 = Math.imul(h1 ^ data[i], 0x01000193) >>> 0;
      h2 = Math.imul(h2 ^ (data[i] + i), 0x85ebca6b) >>> 0;
    }
    return (h1.toString(16).padStart(8, "0") + h2.toString(16).padStart(8, "0")).repeat(4);
  }

  // ---- Reviewing Pane + Markup Mode

  function updateReviewPaneSummary(document, editor) {
    const pane = document.getElementById("doc-review-pane");
    const summary = document.getElementById("doc-review-summary");
    if (!pane || !editor) return;
    const insCount = editor.querySelectorAll("ins[data-eo-rev-id]").length;
    const delCount = editor.querySelectorAll("del[data-eo-rev-id]").length;
    const commentCount = editor.querySelectorAll("[data-eo-comments] > article[data-eo-comment-id]").length;
    if (summary) summary.textContent = `삽입 ${insCount} · 삭제 ${delCount} · 메모 ${commentCount}`;
  }

  function toggleReviewPane(env, orient) {
    const document = env.document;
    const pane = document.getElementById("doc-review-pane");
    const list = document.getElementById("doc-review-list");
    if (!pane) return;
    const nextOrient = orient === "horizontal" ? "horizontal" : "vertical";
    const sameOrient = (pane.dataset.eoReviewOrient || "vertical") === nextOrient;
    const nextOpen = pane.hidden || !sameOrient;
    pane.dataset.eoReviewOrient = nextOrient;
    if (nextOpen) pane.dataset.eoReviewPinned = "1";
    else delete pane.dataset.eoReviewPinned;
    pane.hidden = !nextOpen;
    if (nextOpen) {
      host.__EASYOFFICE_DOC_NOTES_API__?.syncAll?.();
      updateReviewPaneSummary(document, env.editor);
      if (list && list.children.length === 0) {
        const empty = document.createElement("p");
        empty.className = "doc-review-text";
        empty.textContent = "검토 항목 0건";
        list.replaceChildren(empty);
      }
    }
    for (const item of document.querySelectorAll('.md-item[data-studio-menu-cmd="doc-review-pane-toggle"]')) {
      item.setAttribute("aria-checked", nextOpen ? "true" : "false");
    }
    feedback(document, nextOpen ? (nextOrient === "horizontal" ? "검토 창(가로)" : "검토 창(세로)") : "검토 창 닫기");
  }

  function setMarkupMode(env, mode) {
    if (!Object.hasOwn(MARKUP_MODES, mode) || !env.editor) return;
    env.editor.dataset.eoMarkupMode = mode;
    for (const k of Object.keys(MARKUP_MODES)) {
      for (const item of env.document.querySelectorAll(`.md-item[data-studio-menu-cmd="doc-markup-${k}"]`)) {
        item.setAttribute("aria-checked", k === mode ? "true" : "false");
      }
    }
    feedback(env.document, "변경 내용 표시: " + MARKUP_MODES[mode]);
  }

  // ---- Restrict Editing (`편집 제한…`)

  function syncEditableDescendants(editor, mode) {
    const nodes = editor.querySelectorAll?.('[contenteditable], [data-eo-protection-prev-editable], .eo-form-ctrl[data-eo-form="text"]') || [];
    const restore = !mode || mode === "trackedChanges";
    for (const el of nodes) {
      const ce = el.getAttribute?.("contenteditable");
      const isEditableAttr = ce === "" || ce === "true" || ce === "plaintext-only";
      const hadPrev = el.dataset.eoProtectionPrevEditable !== undefined;
      const allowForms = mode === "forms" && el.classList?.contains?.("eo-form-ctrl") && el.dataset?.eoForm === "text";
      if (!isEditableAttr && !hadPrev && !allowForms) continue;
      if (restore || allowForms) {
        if (hadPrev) {
          el.setAttribute("contenteditable", el.dataset.eoProtectionPrevEditable);
          delete el.dataset.eoProtectionPrevEditable;
        } else if (allowForms) {
          el.setAttribute("contenteditable", "true");
        }
      } else {
        if (!hadPrev) {
          el.dataset.eoProtectionPrevEditable = ce || "true";
        }
        el.setAttribute("contenteditable", "false");
      }
    }
  }

  function applyProtectionToEditor(document, editor, prot) {
    if (!editor) return;
    const active = Boolean(prot && prot.enforcement);
    const badge = document.getElementById("status-doc-protection");
    if (!active) {
      delete editor.dataset.eoProtection;
      if (editor.dataset.eoProtectionPrevEditable !== undefined) {
        editor.setAttribute("contenteditable", editor.dataset.eoProtectionPrevEditable);
        delete editor.dataset.eoProtectionPrevEditable;
      } else {
        editor.setAttribute("contenteditable", "true");
      }
      syncEditableDescendants(editor, null);
      if (badge) {
        badge.textContent = "";
        badge.hidden = true;
      }
      return;
    }
    const blocking = prot.edit === "readOnly" || prot.edit === "comments" || prot.edit === "forms";
    if (blocking) host.__EASYOFFICE_DOC_PAGE_FRAME__?.endEdit?.();
    editor.dataset.eoProtection = prot.edit;
    if (editor.dataset.eoProtectionPrevEditable === undefined) {
      editor.dataset.eoProtectionPrevEditable = editor.getAttribute("contenteditable") || "true";
    }
    if (blocking) {
      editor.setAttribute("contenteditable", "false");
    } else if (prot.edit === "trackedChanges") {
      editor.setAttribute("contenteditable", "true");
      editor.dataset.eoTrackChanges = "true";
    }
    syncEditableDescendants(editor, prot.edit);
    if (badge) {
      badge.textContent = "편집 제한: " + (EDIT_LABELS[prot.edit] || prot.edit);
      badge.hidden = false;
    }
  }

  function isEditingBlocked(editor) {
    const mode = editor?.dataset?.eoProtection;
    return mode === "readOnly" || mode === "comments" || mode === "forms";
  }

  function guardEditing(document, editor) {
    const ed = editor || document?.getElementById?.("doc-editor");
    if (!isEditingBlocked(ed)) return false;
    feedback(document, "편집 제한이 적용된 문서입니다");
    return true;
  }

  function isTrackChangesLocked(editor) {
    return editor?.dataset?.eoProtection === "trackedChanges";
  }

  function isUndoBlocked(document, target, docTabStore) {
    const shell = document?.getElementById?.("app") || document?.querySelector?.(".app-shell");
    const activeMod = shell?.dataset?.module;
    if (activeMod && activeMod !== "DOC") {
      if (target?.activeModule !== "DOC") return false;
      const prot = readActiveDocProtection(document, docTabStore, activeMod);
      return Boolean(prot?.enforcement && (prot.edit === "readOnly" || prot.edit === "comments" || prot.edit === "forms"));
    }
    const editor = document?.getElementById?.("doc-editor");
    if (!isEditingBlocked(editor)) return false;
    return !target || target.scope !== "sheet";
  }

  function readActiveDocProtection(document, docTabStore, activeModule) {
    const M = metaApi();
    if (!M?.readWordMeta) return null;
    const raw = activeModule === "DOC"
      ? document?.getElementById?.("doc-editor")?.dataset?.eoWordMeta
      : docTabStore?.DOC?.layoutStyle?.eoWordMeta;
    return M.readWordMeta(raw)?.docProtection || null;
  }

  function applyProtectionToDocTab(docTab, prot) {
    if (!docTab) return;
    const M = metaApi();
    if (!M?.readWordMeta || !M?.packWordMeta) return;
    if (!docTab.layoutStyle) docTab.layoutStyle = {};
    const wm = M.readWordMeta(docTab.layoutStyle.eoWordMeta);
    if (prot) wm.docProtection = structuredClone(prot);
    else delete wm.docProtection;
    const packed = M.packWordMeta(wm);
    if (packed) docTab.layoutStyle.eoWordMeta = packed;
    else delete docTab.layoutStyle.eoWordMeta;
    if (prot?.enforcement && prot.edit === "trackedChanges") {
      docTab.layoutStyle.eoTrackChanges = "true";
    }
  }

  function readProtection(editor) {
    return metaApi()?.readWordMeta?.(editor?.dataset?.eoWordMeta)?.docProtection || null;
  }

  function writeProtection(env, prot) {
    const editor = env.editor;
    const M = metaApi();
    const cur = M.readWordMeta(editor.dataset.eoWordMeta);
    if (prot) cur.docProtection = prot;
    else delete cur.docProtection;
    const packed = M.packWordMeta(cur);
    if (packed) editor.dataset.eoWordMeta = packed;
    else delete editor.dataset.eoWordMeta;
    applyProtectionToEditor(env.document, editor, prot);
    env.runs?.onMutated?.();
  }

  function installRestrictDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;

    const syncDialogState = () => {
      const cur = readProtection(env.editor);
      const enforcing = Boolean(cur && cur.enforcement);
      kit.setChecked("doc-restrict-enable", enforcing || Boolean(cur));
      kit.setSelect("doc-restrict-edit", cur?.edit || "readOnly");
      kit.setVal("doc-restrict-pass", "");
      const startBtn = document.getElementById("btn-doc-restrict-start");
      const stopBtn = document.getElementById("btn-doc-restrict-stop");
      if (startBtn) startBtn.hidden = enforcing;
      if (stopBtn) stopBtn.hidden = !enforcing;
      kit.note("doc-restrict-status", enforcing ? "보호 적용 중: " + (EDIT_LABELS[cur.edit] || cur.edit) : "");
    };

    document.getElementById("btn-doc-restrict-start")?.addEventListener("click", async () => {
      if (!kit.checked("doc-restrict-enable")) {
        kit.note("doc-restrict-status", "편집 제한 유형을 선택합니다");
        return;
      }
      const edit = kit.val("doc-restrict-edit") || "readOnly";
      const pass = kit.val("doc-restrict-pass");
      const prot = { edit, enforcement: true };
      if (pass) {
        const salt = randomSaltHex();
        prot.salt = salt;
        prot.passwordHash = await hashPassword(pass, salt);
      }
      writeProtection(env, prot);
      kit.closeDialog("doc-restrict-dialog");
      feedback(document, "편집 제한 적용: " + (EDIT_LABELS[edit] || edit));
    });

    document.getElementById("btn-doc-restrict-stop")?.addEventListener("click", async () => {
      const cur = readProtection(env.editor);
      if (cur?.passwordHash) {
        const entered = kit.val("doc-restrict-pass");
        const hashed = await hashPassword(entered, cur.salt || "");
        if (hashed !== cur.passwordHash) {
          kit.note("doc-restrict-status", "암호가 일치하지 않습니다");
          return;
        }
      }
      writeProtection(env, null);
      kit.closeDialog("doc-restrict-dialog");
      feedback(document, "편집 제한 중지");
    });

    return (e) => {
      env = e;
      syncDialogState();
      kit.openDialog("doc-restrict-dialog");
    };
  }

  let openRestrict = null;
  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  commands?.register("doc-review-pane-toggle", (env) => toggleReviewPane(env, "vertical"));
  commands?.register("doc-review-pane-horizontal", (env) => toggleReviewPane(env, "horizontal"));
  for (const mode of Object.keys(MARKUP_MODES)) {
    commands?.register("doc-markup-" + mode, (env) => setMarkupMode(env, mode));
  }
  commands?.register("doc-restrict-editing", (env) => {
    openRestrict ??= installRestrictDialog(env);
    openRestrict(env);
  });

  host.__EASYOFFICE_DOC_REVIEW_PANE__ = {
    MARKUP_MODES,
    EDIT_LABELS,
    applyProtectionToEditor,
    updateReviewPaneSummary,
    setMarkupMode,
    isEditingBlocked,
    guardEditing,
    isTrackChangesLocked,
    isUndoBlocked,
    readActiveDocProtection,
    applyProtectionToDocTab,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
