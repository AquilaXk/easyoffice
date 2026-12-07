(function (host) {
  "use strict";

  // Interactive WordprocessingML inline form controls (`w:ffData`: checkbox, dropdown, text input; PD-426).
  const MAX_OPTIONS = 64;
  const MAX_FIELD_LEN = 1024;
  const KINDS = new Set(["checkbox", "dropdown", "text"]);

  const elSpec = (tag, attrs, data, children) => ({ t: "el", tag, attrs: attrs || {}, data: data || {}, style: {}, children: children || [] });
  const textSpec = (text) => ({ t: "text", v: String(text ?? "") });

  function cleanOptions(raw) {
    return String(raw || "")
      .split(/[\n,|]/)
      .map((s) => s.trim())
      .filter(Boolean)
      .slice(0, MAX_OPTIONS);
  }

  function renderTextForControl(ctrl) {
    if (ctrl.kind === "checkbox") {
      const mark = ctrl.checked ? "☑" : "☐";
      return ctrl.label ? mark + " " + ctrl.label : mark;
    }
    if (ctrl.kind === "dropdown") {
      const opts = Array.isArray(ctrl.options) ? ctrl.options : [];
      const idx = Math.max(0, Math.min(opts.length - 1, Number(ctrl.selected) || 0));
      return opts[idx] || "선택";
    }
    return ctrl.value || ctrl.defaultText || "입력";
  }

  function formControlSpec(run) {
    const fc = run?.formControl;
    if (!fc || !KINDS.has(fc.kind)) return null;
    const data = { eoForm: fc.kind, eoFormName: String(fc.name || "").slice(0, MAX_FIELD_LEN) };
    const attrs = { class: "eo-form-ctrl", contenteditable: fc.kind === "text" ? "true" : "false" };
    if (fc.kind === "checkbox") {
      data.eoFormChecked = fc.checked ? "true" : "false";
      data.eoFormLabel = String(fc.label || "").slice(0, MAX_FIELD_LEN);
    } else if (fc.kind === "dropdown") {
      const opts = Array.isArray(fc.options) ? fc.options.slice(0, MAX_OPTIONS) : ["항목 1"];
      const sel = Math.max(0, Math.min(opts.length - 1, Number(fc.selected) || 0));
      data.eoFormOptions = opts.join("\u001f");
      data.eoFormSelected = String(sel);
    } else {
      data.eoFormDefault = String(fc.defaultText || "").slice(0, MAX_FIELD_LEN);
    }
    return elSpec("span", attrs, data, [textSpec(renderTextForControl(fc))]);
  }

  function readControlFromNode(node) {
    const ds = node?.dataset;
    if (!ds || !KINDS.has(ds.eoForm)) return null;
    const kind = ds.eoForm;
    const name = String(ds.eoFormName || "").slice(0, MAX_FIELD_LEN);
    if (kind === "checkbox") {
      return { kind, name, checked: ds.eoFormChecked === "true", label: String(ds.eoFormLabel || "").slice(0, MAX_FIELD_LEN) };
    }
    if (kind === "dropdown") {
      const options = String(ds.eoFormOptions || "")
        .split("\u001f")
        .filter(Boolean)
        .slice(0, MAX_OPTIONS);
      if (options.length === 0) options.push("항목 1");
      const selected = Math.max(0, Math.min(options.length - 1, Number(ds.eoFormSelected) || 0));
      return { kind, name, options, selected };
    }
    const defaultText = String(ds.eoFormDefault || "").slice(0, MAX_FIELD_LEN);
    const value = String(node.textContent || "").slice(0, MAX_FIELD_LEN);
    return { kind, name, value, defaultText };
  }

  function formControlRun(node) {
    const fc = readControlFromNode(node);
    if (!fc) return null;
    return { text: renderTextForControl(fc), formControl: fc, _keepEmpty: true };
  }

  function applyControlToElement(el, ctrl) {
    el.className = "eo-form-ctrl";
    el.dataset.eoForm = ctrl.kind;
    el.dataset.eoFormName = String(ctrl.name || "").slice(0, MAX_FIELD_LEN);
    el.setAttribute("contenteditable", ctrl.kind === "text" ? "true" : "false");
    delete el.dataset.eoFormChecked;
    delete el.dataset.eoFormLabel;
    delete el.dataset.eoFormOptions;
    delete el.dataset.eoFormSelected;
    delete el.dataset.eoFormDefault;
    if (ctrl.kind === "checkbox") {
      el.dataset.eoFormChecked = ctrl.checked ? "true" : "false";
      el.dataset.eoFormLabel = String(ctrl.label || "").slice(0, MAX_FIELD_LEN);
    } else if (ctrl.kind === "dropdown") {
      const opts = Array.isArray(ctrl.options) && ctrl.options.length > 0 ? ctrl.options.slice(0, MAX_OPTIONS) : ["항목 1"];
      const sel = Math.max(0, Math.min(opts.length - 1, Number(ctrl.selected) || 0));
      el.dataset.eoFormOptions = opts.join("\u001f");
      el.dataset.eoFormSelected = String(sel);
    } else {
      el.dataset.eoFormDefault = String(ctrl.defaultText || "").slice(0, MAX_FIELD_LEN);
    }
    el.textContent = renderTextForControl(ctrl);
  }

  let boundDialog = false;
  let boundEditor = false;
  let editingNode = null;
  let activeEnv = null;

  function syncFieldVisibility(doc) {
    const kind = doc.getElementById("doc-form-kind")?.value || "checkbox";
    const rowLabel = doc.getElementById("doc-form-label-row");
    const rowChecked = doc.getElementById("doc-form-checked-row");
    const rowOpts = doc.getElementById("doc-form-options-row");
    const rowDefault = doc.getElementById("doc-form-default-row");
    if (rowLabel) rowLabel.hidden = kind !== "checkbox";
    if (rowChecked) rowChecked.hidden = kind !== "checkbox";
    if (rowOpts) rowOpts.hidden = kind !== "dropdown";
    if (rowDefault) rowDefault.hidden = kind !== "text";
  }

  function insertNodeAtEditor(doc, env, node) {
    const editor = doc.getElementById("doc-editor");
    if (!editor) return;
    const range = env?.runs?.currentRange?.();
    if (range && editor.contains(range.startContainer) && typeof range.insertNode === "function") {
      range.deleteContents?.();
      range.insertNode(node);
      return;
    }
    let p = editor.querySelector("p");
    if (!p) {
      p = doc.createElement("p");
      editor.appendChild(p);
    }
    if (p.textContent) p.appendChild(doc.createTextNode(" "));
    p.appendChild(node);
  }

  function bindEditorInteractions(doc, env) {
    if (boundEditor) return;
    const editor = doc.getElementById("doc-editor");
    if (!editor) return;
    boundEditor = true;
    editor.addEventListener("click", (ev) => {
      const span = ev.target?.closest?.(".eo-form-ctrl");
      if (!span || !editor.contains(span)) return;
      const ctrl = readControlFromNode(span);
      if (!ctrl || ctrl.kind === "text") return;
      const review = host.__EASYOFFICE_DOC_REVIEW_PANE__;
      if (review?.isEditingBlocked?.(editor) && editor.dataset?.eoProtection !== "forms") {
        ev.preventDefault();
        review.guardEditing?.(doc, editor);
        return;
      }
      ev.preventDefault();
      const mutate = () => {
        if (ctrl.kind === "checkbox") {
          ctrl.checked = !ctrl.checked;
        } else if (ctrl.kind === "dropdown") {
          ctrl.selected = (ctrl.selected + 1) % ctrl.options.length;
        }
        applyControlToElement(span, ctrl);
        return { changed: true };
      };
      if (typeof env?.runs?.withUndo === "function") env.runs.withUndo(mutate);
      else mutate();
    });
    editor.addEventListener("dblclick", (ev) => {
      const span = ev.target?.closest?.(".eo-form-ctrl");
      if (!span || !editor.contains(span)) return;
      ev.preventDefault();
      ev.stopPropagation();
      if (host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(doc, editor)) return;
      openDialog(env, span);
    });
  }

  function bindDialogEvents(doc) {
    if (boundDialog) return;
    boundDialog = true;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    doc.getElementById("doc-form-kind")?.addEventListener("change", () => syncFieldVisibility(doc));
    doc.getElementById("btn-doc-form-ok")?.addEventListener("click", () => {
      if (host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(doc, doc.getElementById("doc-editor"))) {
        editingNode = null;
        kit.closeDialog("doc-form-dialog");
        return;
      }
      const kind = doc.getElementById("doc-form-kind")?.value || "checkbox";
      const name = String(doc.getElementById("doc-form-name")?.value || "").trim().slice(0, MAX_FIELD_LEN);
      let ctrl;
      if (kind === "checkbox") {
        ctrl = {
          kind,
          name: name || "Check1",
          checked: Boolean(doc.getElementById("doc-form-checked")?.checked),
          label: String(doc.getElementById("doc-form-label")?.value || "").trim(),
        };
      } else if (kind === "dropdown") {
        const options = cleanOptions(doc.getElementById("doc-form-options")?.value);
        if (options.length === 0) {
          kit.note("doc-form-status", "목록 항목을 한 개 이상 입력하세요.");
          return;
        }
        ctrl = { kind, name: name || "Dropdown1", options, selected: 0 };
      } else {
        const defaultText = String(doc.getElementById("doc-form-default")?.value || "").trim() || "입력";
        ctrl = { kind: "text", name: name || "Text1", value: defaultText, defaultText };
      }
      const mutate = () => {
        if (editingNode && editingNode.parentNode) {
          applyControlToElement(editingNode, ctrl);
        } else {
          const span = doc.createElement("span");
          applyControlToElement(span, ctrl);
          insertNodeAtEditor(doc, activeEnv, span);
        }
        return { changed: true };
      };
      if (typeof activeEnv?.runs?.withUndo === "function") activeEnv.runs.withUndo(mutate);
      else mutate();
      editingNode = null;
      kit.closeDialog("doc-form-dialog");
      const fb = doc.getElementById("status-command-feedback");
      if (fb) fb.textContent = "양식 컨트롤 적용 완료";
    });
    doc.getElementById("btn-doc-form-delete")?.addEventListener("click", () => {
      if (host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(doc, doc.getElementById("doc-editor"))) {
        editingNode = null;
        kit.closeDialog("doc-form-dialog");
        return;
      }
      if (editingNode && editingNode.parentNode) {
        const target = editingNode;
        const rm = () => {
          target.remove();
          return { changed: true };
        };
        if (typeof activeEnv?.runs?.withUndo === "function") activeEnv.runs.withUndo(rm);
        else rm();
      }
      editingNode = null;
      kit.closeDialog("doc-form-dialog");
    });
    doc.getElementById("doc-form-dialog")?.querySelectorAll("[data-dialog-close]")?.forEach((b) =>
      b.addEventListener("click", () => {
        editingNode = null;
        kit.closeDialog("doc-form-dialog");
      })
    );
  }

  function openDialog(env, targetNode) {
    const doc = env?.document;
    if (!doc) return false;
    if (host.__EASYOFFICE_DOC_REVIEW_PANE__?.guardEditing?.(doc, doc.getElementById("doc-editor"))) return false;
    activeEnv = env;
    bindEditorInteractions(doc, env);
    bindDialogEvents(doc);
    editingNode = targetNode || null;
    const existing = targetNode ? readControlFromNode(targetNode) : null;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    kit.setSelect("doc-form-kind", existing?.kind || "checkbox");
    kit.setVal("doc-form-name", existing?.name || "");
    kit.setVal("doc-form-label", existing?.label ?? "동의함");
    kit.setChecked("doc-form-checked", existing?.checked === true);
    kit.setVal("doc-form-options", existing?.options ? existing.options.join(", ") : "승인, 보류, 반려");
    kit.setVal("doc-form-default", existing?.value || existing?.defaultText || "성명 입력");
    const delBtn = doc.getElementById("btn-doc-form-delete");
    if (delBtn) delBtn.hidden = !existing;
    kit.note("doc-form-status", "");
    syncFieldVisibility(doc);
    kit.openDialog("doc-form-dialog");
    doc.getElementById("btn-doc-form-ok")?.focus?.();
    return true;
  }

  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register?.("insert-form-control", (env) => openDialog(env, null));
  host.__EASYOFFICE_DOC_FORM_CONTROLS__ = {
    formControlSpec,
    formControlRun,
    readControlFromNode,
    applyControlToElement,
    bindEditorInteractions,
    openDialog,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
