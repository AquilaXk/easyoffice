(function (host) {
  "use strict";

  // 접근성 검사 (PD-463): the window of the document, sheet and slide apps (도구 ▸ 접근성 검사, next to 문서 검사). It lists the
  // findings by class (오류, 경고, 팁); a click on a finding goes to the object and shows 추가 정보 (the official reason and the
  // recommended action) and the quick fix of the rule, when the app has a dialog for it. The window stays open while the document is
  // edited (it is not modal) and checks again `RECHECK_MS` after the last change. Reuse (구현 원칙 3단계): the rules are
  // `a11y-check-core.js`; the window is the shell's own dialog, list rows and badges of 문서 검사 (`layout-lint-ui.js`).

  const DIALOG = "a11y-check-dialog";
  const RECHECK_MS = 300;
  const MODULES = Object.freeze({ DOC: "__EASYOFFICE_A11Y_DOC__", SLIDE: "__EASYOFFICE_A11Y_SLIDE__", SHEET: "__EASYOFFICE_SHEET_A11Y__" });
  // The elements whose change makes the finding list stale, by app.
  const WATCHED = Object.freeze({
    DOC: ["#doc-editor"],
    SLIDE: ["#slide-canvas-layer", "#slide-title-zone", "#slide-thumb-list"],
    SHEET: ["#sheet-grid", "#sheet-viewport", "#sheet-tab-bar"],
  });
  const NO_FINDINGS = "문제가 발견되지 않았습니다.";
  const UNSUPPORTED = "접근성 검사는 문서·시트·슬라이드 창에서 사용할 수 있습니다.";

  const doc = host.document;
  if (!doc) return;
  const $ = (id) => doc.getElementById(id);
  const core = () => host.__EASYOFFICE_A11Y_CORE__;

  let bound = false;
  let report = null;
  let selected = -1;
  let timer = null;
  let observer = null;
  let moduleCode = "";

  function activeModule() {
    return host.__EASYOFFICE_OFFICE_PRINT__?.getActiveModule?.() || $("app")?.dataset?.module || "DOC";
  }

  const env = () => ({ document: doc, host, editor: $("doc-editor") });

  // The source of the app: `collect(collector)`, `jump(finding)` and `fixOf(finding)`, all bound to this window's environment.
  function sourceOf(code) {
    const api = host[MODULES[code]];
    if (!api) return null;
    if (code === "SHEET") return api;
    const e = env();
    return {
      collect: (collector) => api.collect(collector, e.editor),
      jump: (finding) => api.jump(finding, e),
      fixOf: (finding) => api.fixOf(finding, e),
    };
  }

  function runCheck() {
    const source = sourceOf(moduleCode);
    if (!source) return null;
    const collector = core().createCollector();
    source.collect(collector);
    return core().buildReport(collector);
  }

  function summaryText(r) {
    if (r.total === 0) return NO_FINDINGS;
    const { SEVERITY, SEVERITY_ORDER } = core();
    const parts = SEVERITY_ORDER.map((s) => `${SEVERITY[s]} ${r.counts[s]}`).join(" · ");
    return `검사 결과 ${r.total}건${r.truncated ? "(일부만 표시)" : ""} · ${parts}`;
  }

  function rowOf(item, index) {
    const rule = core().RULES[item.rule];
    const li = doc.createElement("li");
    li.className = "doc-inspect-item";
    li.dataset.rule = item.rule;
    const row = doc.createElement("button");
    row.type = "button";
    row.className = "a11y-check-row";
    row.setAttribute("aria-pressed", String(index === selected));
    const badge = doc.createElement("span");
    badge.className = "doc-inspect-badge";
    badge.dataset.kind = item.severity;
    badge.textContent = core().SEVERITY[item.severity];
    const desc = doc.createElement("span");
    desc.className = "doc-inspect-desc";
    desc.textContent = `${item.where}: ${rule.name}`;
    row.appendChild(badge);
    row.appendChild(desc);
    row.addEventListener("click", () => select(index));
    li.appendChild(row);
    return li;
  }

  function renderDetail() {
    const box = $("a11y-check-detail");
    const fixBtn = $("btn-a11y-check-fix");
    const item = report?.items[selected];
    box.replaceChildren();
    fixBtn.hidden = true;
    if (!item) return;
    const rule = core().RULES[item.rule];
    for (const [head, text] of [[core().WHY_HEADING, rule.why], [core().HOW_HEADING, rule.how]]) {
      const h = doc.createElement("div");
      h.className = "a11y-check-detail-head";
      h.textContent = head;
      const p = doc.createElement("div");
      p.className = "a11y-check-detail-text";
      p.textContent = text;
      box.appendChild(h);
      box.appendChild(p);
    }
    const fix = sourceOf(moduleCode)?.fixOf(item);
    if (fix) {
      fixBtn.textContent = fix.label;
      fixBtn.hidden = false;
    }
  }

  function render() {
    $("a11y-check-summary").textContent = summaryText(report);
    $("a11y-check-list").replaceChildren(...report.items.map(rowOf));
    renderDetail();
  }

  function select(index) {
    selected = index;
    $("a11y-check-list").querySelectorAll(".a11y-check-row").forEach((row, i) => row.setAttribute("aria-pressed", String(i === index)));
    renderDetail();
    void sourceOf(moduleCode)?.jump(report.items[index]);
  }

  // Checks again and keeps the selection when the same finding is still there.
  function refresh() {
    timer = null;
    const previous = report?.items[selected];
    const next = runCheck();
    if (!next) return;
    report = next;
    selected = previous ? report.items.findIndex((i) => i.rule === previous.rule && i.where === previous.where) : -1;
    render();
  }

  function schedule() {
    if (timer !== null) host.clearTimeout(timer);
    timer = host.setTimeout(refresh, RECHECK_MS);
  }

  function watch() {
    unwatch();
    const MO = doc.defaultView?.MutationObserver;
    if (!MO) return;
    observer = new MO(schedule);
    for (const selector of WATCHED[moduleCode] ?? []) {
      const el = doc.querySelector(selector);
      if (el) observer.observe(el, { subtree: true, childList: true, characterData: true, attributes: true });
    }
  }

  function unwatch() {
    observer?.disconnect();
    observer = null;
    if (timer !== null) host.clearTimeout(timer);
    timer = null;
  }

  function open() {
    moduleCode = activeModule();
    if (!MODULES[moduleCode]) {
      host.__EASYOFFICE_OFFICE_PRINT__?.notify?.(UNSUPPORTED);
      return null;
    }
    const dialog = $(DIALOG);
    report = runCheck();
    if (!dialog || !report) return null;
    selected = -1;
    render();
    if (!dialog.open) {
      if (typeof dialog.show === "function") dialog.show();
      else dialog.open = true;
    }
    watch();
    return report;
  }

  function close() {
    const dialog = $(DIALOG);
    unwatch();
    if (!dialog?.open) return;
    if (typeof dialog.close === "function") dialog.close();
    else dialog.open = false;
  }

  function bind() {
    const dialog = $(DIALOG);
    if (bound || !dialog) return;
    bound = true;
    for (const item of doc.querySelectorAll('.md-item[data-verify-act="a11y-check"]')) {
      item.addEventListener("click", () => {
        host.__EASYOFFICE_CLOSE_MENUS__?.(doc);
        open();
      });
    }
    for (const closeEl of dialog.querySelectorAll("[data-dialog-close]")) closeEl.addEventListener("click", close);
    dialog.addEventListener("close", unwatch);
    $("btn-a11y-check-fix")?.addEventListener("click", () => {
      const item = report?.items[selected];
      void sourceOf(moduleCode)?.fixOf(item)?.run();
    });
    host.__EASYOFFICE_SHEET_LAYOUT__?.onChange(() => {
      if (dialog.open && moduleCode === "SHEET") schedule();
    });
  }

  host.__EASYOFFICE_A11Y_CHECK__ = Object.freeze({ open, close, recheck: refresh });

  bind();
  doc.addEventListener("DOMContentLoaded", bind);
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
