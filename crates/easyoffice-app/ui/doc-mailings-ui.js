(function (host) {
  "use strict";

  // Document Mailings tools (`편지 ▸ 만들기 ▸ 봉투·레이블`, `필드 작성 및 삽입 ▸ 주소 블록·인사말·규칙·필드 일치`, `PD-471`).
  // Integrates with `doc-mailmerge-data.js` (`evalMailRules`, `shouldSkipRecord`) and `#doc-mailmerge-dialog`.

  const ENVELOPE_SIZES = Object.freeze([
    { id: "dl", name: "DL (110×220mm)", widthMm: 220, heightMm: 110 },
    { id: "c5", name: "C5 (162×229mm)", widthMm: 229, heightMm: 162 },
    { id: "b5", name: "B5 (176×250mm)", widthMm: 250, heightMm: 176 },
    { id: "com10", name: "표준 봉투 #10 (105×241mm)", widthMm: 241, heightMm: 105 },
    { id: "kr3", name: "장3호 (120×235mm)", widthMm: 235, heightMm: 120 },
  ]);

  const LABEL_PRESETS = Object.freeze([
    { id: "2x5", name: "폼텍 10칸 (2×5)", rows: 5, cols: 2 },
    { id: "2x7", name: "폼텍 14칸 (2×7)", rows: 7, cols: 2 },
    { id: "3x7", name: "Avery 21칸 (3×7)", rows: 7, cols: 3 },
    { id: "3x8", name: "폼텍 24칸 (3×8)", rows: 8, cols: 3 },
  ]);

  const feedback = (document, text) => {
    const el = document?.getElementById?.("status-command-feedback");
    if (el) el.textContent = text;
  };

  function insertTextBlock(env, lines) {
    const editor = env.editor;
    const document = env.document;
    if (!editor) return false;
    const clean = lines.map((l) => String(l ?? "")).filter((l) => l !== "");
    if (clean.length === 0) return false;
    env.runs.withUndo(() => {
      const range = env.runs.currentRange?.();
      const blocks = range ? host.__EASYOFFICE_DOC_RUNS__?.blocksInRange?.(editor, range) : [];
      const anchor = blocks?.[blocks.length - 1] || null;
      let cursor = anchor && anchor.parentNode === editor ? anchor : null;
      for (const text of clean) {
        const p = document.createElement("p");
        p.textContent = text;
        if (cursor) {
          editor.insertBefore(p, cursor.nextSibling);
          cursor = p;
        } else {
          editor.appendChild(p);
        }
      }
      return { changed: true };
    });
    return true;
  }

  function insertEnvelope(env, toText, fromText, sizeId) {
    const editor = env.editor;
    const document = env.document;
    if (!editor) return false;
    const preset = ENVELOPE_SIZES.find((s) => s.id === sizeId) || ENVELOPE_SIZES[0];
    env.runs.withUndo(() => {
      const box = document.createElement("div");
      box.className = "eo-envelope-block";
      box.dataset.eoEnvelopeSize = preset.id;
      if (fromText.trim()) {
        const fromP = document.createElement("p");
        fromP.className = "eo-envelope-from";
        fromP.textContent = fromText.trim();
        box.appendChild(fromP);
      }
      const toP = document.createElement("p");
      toP.className = "eo-envelope-to";
      toP.textContent = toText.trim() || "{{성명}}";
      box.appendChild(toP);
      const firstBody = editor.firstElementChild;
      if (firstBody) {
        firstBody.dataset.eoBreak = "page";
        editor.insertBefore(box, firstBody);
      } else {
        editor.appendChild(box);
      }
      return { changed: true };
    });
    feedback(document, "봉투 추가 완료 (" + preset.name + ")");
    return true;
  }

  function insertLabels(env, text, presetId) {
    const editor = env.editor;
    const document = env.document;
    if (!editor) return false;
    const preset = LABEL_PRESETS.find((p) => p.id === presetId) || LABEL_PRESETS[0];
    const body = text.trim() || "{{성명}}";
    env.runs.withUndo(() => {
      const table = document.createElement("table");
      table.className = "eo-label-sheet";
      table.dataset.eoLabelPreset = preset.id;
      const tbody = document.createElement("tbody");
      for (let r = 0; r < preset.rows; r += 1) {
        const tr = document.createElement("tr");
        for (let c = 0; c < preset.cols; c += 1) {
          const td = document.createElement("td");
          const p = document.createElement("p");
          p.textContent = body;
          td.appendChild(p);
          tr.appendChild(td);
        }
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      editor.appendChild(table);
      return { changed: true };
    });
    feedback(document, "레이블 삽입 완료 (" + preset.name + ")");
    return true;
  }

  function fillOptions(document, id, items) {
    const sel = document.getElementById(id);
    if (!sel || sel.children.length > 0) return;
    for (const item of items) {
      const opt = document.createElement("option");
      opt.value = item.id;
      opt.textContent = item.name;
      sel.appendChild(opt);
    }
  }

  // ---- 봉투 및 레이블 대화상자 (`#doc-envelope-label-dialog`)

  function installEnvelopeLabelDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;
    let activeTab = "envelope";

    fillOptions(document, "doc-env-size", ENVELOPE_SIZES);
    fillOptions(document, "doc-lbl-preset", LABEL_PRESETS);

    const switchTab = (tab) => {
      activeTab = tab === "label" ? "label" : "envelope";
      for (const btn of document.querySelectorAll("#doc-envelope-label-dialog .dialog-tab")) {
        const on = btn.dataset.tab === activeTab;
        btn.classList.toggle("active", on);
        btn.setAttribute("aria-selected", on ? "true" : "false");
      }
      const envPane = document.getElementById("doc-env-pane");
      const lblPane = document.getElementById("doc-lbl-pane");
      if (envPane) envPane.hidden = activeTab !== "envelope";
      if (lblPane) lblPane.hidden = activeTab !== "label";
    };

    for (const btn of document.querySelectorAll("#doc-envelope-label-dialog .dialog-tab")) {
      btn.addEventListener("click", () => switchTab(btn.dataset.tab));
    }

    document.getElementById("btn-doc-env-lbl-ok")?.addEventListener("click", () => {
      if (activeTab === "envelope") {
        insertEnvelope(env, kit.val("doc-env-to"), kit.val("doc-env-from"), kit.val("doc-env-size"));
      } else {
        insertLabels(env, kit.val("doc-lbl-text"), kit.val("doc-lbl-preset"));
      }
      kit.closeDialog("doc-envelope-label-dialog");
    });

    return (e, initialTab) => {
      env = e;
      switchTab(initialTab || "envelope");
      kit.openDialog("doc-envelope-label-dialog");
    };
  }

  // ---- 주소 블록 · 필드 일치 (`#doc-address-block-dialog`)

  function installAddressBlockDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;

    const buildLines = () => {
      const lines = [];
      const fName = kit.val("doc-addr-map-name").trim() || "성명";
      const fOrg = kit.val("doc-addr-map-org").trim() || "기관명";
      const fAddr = kit.val("doc-addr-map-addr").trim() || "주소";
      const fZip = kit.val("doc-addr-map-zip").trim() || "우편번호";
      if (kit.checked("doc-addr-inc-name")) lines.push("{{" + fName + "}}");
      if (kit.checked("doc-addr-inc-org")) lines.push("{{" + fOrg + "}}");
      if (kit.checked("doc-addr-inc-addr")) lines.push("{{" + fAddr + "}} ({{" + fZip + "}})");
      return lines;
    };

    const syncPreview = () => {
      const prev = document.getElementById("doc-addr-preview");
      if (prev) prev.textContent = buildLines().join(" / ");
    };

    for (const id of [
      "doc-addr-inc-name", "doc-addr-inc-org", "doc-addr-inc-addr",
      "doc-addr-map-name", "doc-addr-map-org", "doc-addr-map-addr", "doc-addr-map-zip",
    ]) {
      document.getElementById(id)?.addEventListener("input", syncPreview);
      document.getElementById(id)?.addEventListener("change", syncPreview);
    }

    document.getElementById("btn-doc-addr-ok")?.addEventListener("click", () => {
      const lines = buildLines();
      if (lines.length === 0) {
        kit.note("doc-addr-status", "포함할 항목을 하나 이상 선택합니다");
        return;
      }
      insertTextBlock(env, lines);
      kit.closeDialog("doc-address-block-dialog");
      feedback(document, "주소 블록 삽입 완료");
    });

    return (e) => {
      env = e;
      kit.setChecked("doc-addr-inc-name", true);
      kit.setChecked("doc-addr-inc-org", true);
      kit.setChecked("doc-addr-inc-addr", true);
      if (!kit.val("doc-addr-map-name")) kit.setVal("doc-addr-map-name", "성명");
      if (!kit.val("doc-addr-map-org")) kit.setVal("doc-addr-map-org", "기관명");
      if (!kit.val("doc-addr-map-addr")) kit.setVal("doc-addr-map-addr", "주소");
      if (!kit.val("doc-addr-map-zip")) kit.setVal("doc-addr-map-zip", "우편번호");
      kit.note("doc-addr-status", "");
      syncPreview();
      kit.openDialog("doc-address-block-dialog");
    };
  }

  // ---- 인사말 (`#doc-greeting-dialog`)

  function installGreetingDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;

    document.getElementById("btn-doc-greeting-ok")?.addEventListener("click", () => {
      const pre = kit.val("doc-greet-prefix");
      const fld = kit.val("doc-greet-field").trim() || "성명";
      const suf = kit.val("doc-greet-suffix");
      const fallback = kit.val("doc-greet-fallback").trim() || "고객님께,";
      const token = `{{GREETING:${pre}|${fld}|${suf}|${fallback}}}`;
      insertTextBlock(env, [token]);
      kit.closeDialog("doc-greeting-dialog");
      feedback(document, "인사말 삽입 완료");
    });

    return (e) => {
      env = e;
      if (!kit.val("doc-greet-field")) kit.setVal("doc-greet-field", "성명");
      if (!kit.val("doc-greet-fallback")) kit.setVal("doc-greet-fallback", "고객님께,");
      kit.openDialog("doc-greeting-dialog");
    };
  }

  // ---- 규칙 (`#doc-mail-rules-dialog`)

  function installRulesDialog(env0) {
    const document = env0.document;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(document);
    let env = env0;

    document.getElementById("btn-doc-mail-rule-ok")?.addEventListener("click", () => {
      const kind = kit.val("doc-rule-kind") || "if";
      const fld = kit.val("doc-rule-field").trim() || "성명";
      const op = kit.val("doc-rule-op") || "==";
      const cmp = kit.val("doc-rule-compare");
      const tTxt = kit.val("doc-rule-true");
      const fTxt = kit.val("doc-rule-false");
      let token = "{{NEXT}}";
      if (kind === "if") token = `{{IF:${fld}|${op}|${cmp}|${tTxt}|${fTxt}}}`;
      else if (kind === "skipif") token = `{{SKIPIF:${fld}|${op}|${cmp}}}`;
      insertTextBlock(env, [token]);
      kit.closeDialog("doc-mail-rules-dialog");
      feedback(document, "병합 규칙 삽입 완료");
    });

    return (e) => {
      env = e;
      if (!kit.val("doc-rule-field")) kit.setVal("doc-rule-field", "성명");
      kit.openDialog("doc-mail-rules-dialog");
    };
  }

  let openEnvLbl = null;
  let openAddr = null;
  let openGreet = null;
  let openRules = null;

  const commands = host.__EASYOFFICE_DOC_WORD_COMMANDS__;
  commands?.register("doc-envelopes", (env) => {
    openEnvLbl ??= installEnvelopeLabelDialog(env);
    openEnvLbl(env, "envelope");
  });
  commands?.register("doc-labels", (env) => {
    openEnvLbl ??= installEnvelopeLabelDialog(env);
    openEnvLbl(env, "label");
  });
  commands?.register("doc-address-block", (env) => {
    openAddr ??= installAddressBlockDialog(env);
    openAddr(env);
  });
  commands?.register("doc-greeting-line", (env) => {
    openGreet ??= installGreetingDialog(env);
    openGreet(env);
  });
  commands?.register("doc-mail-rules", (env) => {
    openRules ??= installRulesDialog(env);
    openRules(env);
  });

  host.__EASYOFFICE_DOC_MAILINGS__ = { ENVELOPE_SIZES, LABEL_PRESETS };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
