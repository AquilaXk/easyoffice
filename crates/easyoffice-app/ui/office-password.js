(function (host) {
  "use strict";

  // In-memory open-password manager for DOC, SHEET, SLIDE ([MS-OFFCRYPTO]), and PDF (ISO 32000-2 AES-256).
  // Passwords stay strictly in memory (never written to storage or logs) and travel only in
  // IPC `convert_document_format` / `pdf_edit_save` requests as `openPassword`.
  const MAX_PASSWORD_BYTES = 1024;
  const SUPPORTED_MODULES = new Set(["DOC", "SHEET", "SLIDE", "PDF"]);
  const encoder = typeof TextEncoder === "function" ? new TextEncoder() : null;
  const passwords = Object.create(null);

  const utf8Bytes = (s) => (encoder ? encoder.encode(s).length : s.length * 3);
  const normalizeMod = (mod) => (SUPPORTED_MODULES.has(mod) ? mod : "");

  function getForModule(mod) {
    const key = normalizeMod(mod);
    return key ? passwords[key] || "" : "";
  }

  function setForModule(mod, pw) {
    const key = normalizeMod(mod);
    if (!key) return;
    if (typeof pw === "string" && pw.length > 0 && utf8Bytes(pw) <= MAX_PASSWORD_BYTES) {
      passwords[key] = pw;
    } else {
      delete passwords[key];
    }
  }

  function clearForModule(mod) {
    const key = normalizeMod(mod);
    if (key) delete passwords[key];
  }

  function feedback(doc, text) {
    const el = doc.getElementById("status-command-feedback");
    if (el) el.textContent = text;
  }

  let activeEncryptEnv = null;
  let boundEncrypt = false;
  let boundOpen = false;
  let pendingOpenResolve = null;

  function clearInputs(doc, ids) {
    for (const id of ids) {
      const el = doc.getElementById(id);
      if (el) el.value = "";
    }
  }

  function bindEncryptDialog(doc) {
    if (boundEncrypt) return;
    boundEncrypt = true;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    const dlg = doc.getElementById("office-password-dialog");
    const closeAndWipe = () => {
      clearInputs(doc, ["office-pwd-input", "office-pwd-confirm"]);
      kit.note("office-pwd-status", "");
      kit.closeDialog("office-password-dialog");
      activeEncryptEnv = null;
    };
    const apply = () => {
      if (!activeEncryptEnv) return;
      const mod = activeEncryptEnv.module;
      const pw = String(doc.getElementById("office-pwd-input")?.value ?? "");
      const confirmPw = String(doc.getElementById("office-pwd-confirm")?.value ?? "");
      if (!pw) {
        kit.note("office-pwd-status", "암호를 입력하세요.");
        return;
      }
      if (utf8Bytes(pw) > MAX_PASSWORD_BYTES) {
        kit.note("office-pwd-status", "암호 길이가 허용 한도를 초과했습니다.");
        return;
      }
      if (pw !== confirmPw) {
        kit.note("office-pwd-status", "암호가 일치하지 않습니다.");
        return;
      }
      setForModule(mod, pw);
      closeAndWipe();
      feedback(doc, "열기 암호 설정 완료");
    };
    doc.getElementById("btn-office-pwd-ok")?.addEventListener("click", apply);
    doc.getElementById("btn-office-pwd-clear")?.addEventListener("click", () => {
      if (!activeEncryptEnv) return;
      clearForModule(activeEncryptEnv.module);
      closeAndWipe();
      feedback(doc, "열기 암호 해제 완료");
    });
    const onEnter = (ev) => {
      if (ev.key === "Enter" && !ev.isComposing) {
        ev.preventDefault();
        apply();
      }
    };
    doc.getElementById("office-pwd-input")?.addEventListener("keydown", onEnter);
    doc.getElementById("office-pwd-confirm")?.addEventListener("keydown", onEnter);
    dlg?.querySelectorAll("[data-dialog-close]")?.forEach((btn) => btn.addEventListener("click", closeAndWipe));
    dlg?.addEventListener("close", () => {
      clearInputs(doc, ["office-pwd-input", "office-pwd-confirm"]);
      activeEncryptEnv = null;
    });
  }

  function openEncryptDialog(env) {
    const doc = env?.document;
    if (!doc) return false;
    const mod = normalizeMod(env.module);
    if (!mod) return false;
    if (mod === "DOC" && env.editor?.dataset?.eoDocFlavor === "pages") return false;
    bindEncryptDialog(doc);
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    activeEncryptEnv = env;
    clearInputs(doc, ["office-pwd-input", "office-pwd-confirm"]);
    const hasExisting = Boolean(getForModule(mod));
    const clearBtn = doc.getElementById("btn-office-pwd-clear");
    if (clearBtn) clearBtn.hidden = !hasExisting;
    kit.note("office-pwd-status", hasExisting ? "암호 설정됨" : "");
    kit.openDialog("office-password-dialog");
    doc.getElementById("office-pwd-input")?.focus?.();
    return true;
  }

  function finishOpenPrompt(doc, value) {
    const resolve = pendingOpenResolve;
    pendingOpenResolve = null;
    clearInputs(doc, ["office-open-pwd-input"]);
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    kit.note("office-open-pwd-status", "");
    kit.closeDialog("office-open-password-dialog");
    resolve?.(value);
  }

  function bindOpenDialog(doc) {
    if (boundOpen) return;
    boundOpen = true;
    const dlg = doc.getElementById("office-open-password-dialog");
    const submit = () => {
      if (!pendingOpenResolve) return;
      const pw = String(doc.getElementById("office-open-pwd-input")?.value ?? "");
      if (!pw) {
        const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
        kit.note("office-open-pwd-status", "암호를 입력하세요.");
        return;
      }
      finishOpenPrompt(doc, pw);
    };
    doc.getElementById("btn-office-open-pwd-ok")?.addEventListener("click", submit);
    doc.getElementById("office-open-pwd-input")?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" && !ev.isComposing) {
        ev.preventDefault();
        submit();
      }
    });
    dlg?.querySelectorAll("[data-dialog-close]")?.forEach((btn) =>
      btn.addEventListener("click", () => finishOpenPrompt(doc, null))
    );
    dlg?.addEventListener("close", () => {
      if (pendingOpenResolve) {
        const resolve = pendingOpenResolve;
        pendingOpenResolve = null;
        clearInputs(doc, ["office-open-pwd-input"]);
        resolve(null);
      }
    });
  }

  function promptOpenPassword(doc, statusMsg) {
    const dlg = doc?.getElementById?.("office-open-password-dialog");
    if (!dlg) return Promise.resolve(null);
    bindOpenDialog(doc);
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    clearInputs(doc, ["office-open-pwd-input"]);
    kit.note("office-open-pwd-status", statusMsg || "");
    kit.openDialog("office-open-password-dialog");
    doc.getElementById("office-open-pwd-input")?.focus?.();
    return new Promise((resolve) => {
      pendingOpenResolve = resolve;
    });
  }

  async function decodeWithPassword(doc, invokeIpc, baseRequest, options) {
    const req = { ...baseRequest };
    let usedPassword = typeof options?.openPassword === "string" && options.openPassword ? options.openPassword : "";
    if (usedPassword) req.openPassword = usedPassword;
    let res = await invokeIpc("convert_document_format", JSON.stringify(req));
    while (res?.status === "PASSWORD_REQUIRED" || res?.status === "WRONG_PASSWORD") {
      const promptFn = typeof options?.promptPassword === "function"
        ? options.promptPassword
        : (msg) => promptOpenPassword(doc, msg);
      const pw = await promptFn(res.status === "WRONG_PASSWORD" ? (res.message || "암호가 올바르지 않습니다.") : "");
      if (pw === null || pw === undefined || pw === "") {
        return { res: { status: "CANCELLED" }, usedPassword: "" };
      }
      usedPassword = String(pw);
      res = await invokeIpc("convert_document_format", JSON.stringify({ ...baseRequest, openPassword: usedPassword }));
    }
    return { res, usedPassword };
  }

  host.__EASYOFFICE_OFFICE_PASSWORD__ = {
    MAX_PASSWORD_BYTES,
    getForModule,
    setForModule,
    clearForModule,
    openEncryptDialog,
    promptOpenPassword,
    decodeWithPassword,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
