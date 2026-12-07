(function (host) {
  "use strict";

  // 접근성 검사 (PD-463, PD-472) of the document window: one selector pass over the editor's DOM. The rules it can decide:
  // 대체 텍스트 (pictures, shapes, charts), 콘텐츠 컨트롤 제목, 표 머리글, 표 구조(병합·중첩), 텍스트와 배경의 대비
  // (inline text color against the nearest inline background or the page color), 제목 스타일.

  const core = () => host.__EASYOFFICE_A11Y_CORE__;
  const SELECTOR = "img, figure.eo-doc-shape, figure.eo-doc-chart, .eo-form-ctrl, table, h1, h2, h3, h4, h5, h6, [style*='color']";
  const SKIPPED = "[data-eo-hf], [data-eo-notes], [data-eo-comments], [hidden], .doc-table-toolbar, .doc-page-layer";
  const DEFAULT_SIZE_PT = 11;
  const HEADING = /^H[1-6]$/;
  const MERGED = "[colspan]:not([colspan='1']), [rowspan]:not([rowspan='1'])";
  const SAMPLE_CHARS = 20;

  const isBold = (el) => el.tagName === "B" || el.tagName === "STRONG" || core().isBoldWeight(el.style.fontWeight);

  // The background a text sits on: the nearest inline `background-color` up to the editor, else the page color (white by default).
  // `null` when a background is a color the check cannot read (a name, a gradient): that text is not judged.
  function backgroundOf(el, editor) {
    for (let node = el; node && node !== editor; node = node.parentElement) {
      const bg = node.style?.backgroundColor;
      if (!bg || bg === "transparent") continue;
      return core().parseColor(bg) ? bg : null;
    }
    return editor.style?.getPropertyValue("--doc-page-color") || "#ffffff";
  }

  const hasHeaderRow = (table) =>
    Boolean(table.dataset.eoHeaderRows) || Array.from(table.querySelector("tr")?.cells ?? []).every((c) => c.tagName === "TH");

  // Fills `collector` with the findings of the open document. `target` of a finding is its element.
  function collect(collector, editor) {
    const { LIMITS, HEADING_MIN_BLOCKS } = core();
    const nodes = editor.querySelectorAll(SELECTOR);
    let pictures = 0;
    let shapes = 0;
    let charts = 0;
    let controls = 0;
    let tables = 0;
    let headings = 0;
    for (let i = 0; i < nodes.length && i < LIMITS.docNodes; i += 1) {
      const el = nodes[i];
      if (el.closest(SKIPPED)) continue;
      const tag = el.tagName;
      if (tag === "IMG") {
        pictures += 1;
        if (core().altProblem(el.getAttribute("alt")) && !collector.add({ rule: "altText", where: `그림 ${pictures}`, target: el })) return;
      } else if (tag === "FIGURE" && el.classList?.contains?.("eo-doc-shape")) {
        shapes += 1;
        const alt = el.dataset?.eoAlt ?? el.getAttribute("aria-label") ?? "";
        if (core().altProblem(alt) && !collector.add({ rule: "altText", where: `도형 ${shapes}`, target: el })) return;
      } else if (tag === "FIGURE" && el.classList?.contains?.("eo-doc-chart")) {
        charts += 1;
        const alt = el.dataset?.eoAlt ?? el.getAttribute("aria-label") ?? "";
        if (core().altProblem(alt) && !collector.add({ rule: "altText", where: `차트 ${charts}`, target: el })) return;
      } else if (el.classList?.contains?.("eo-form-ctrl")) {
        controls += 1;
        if (core().isMissingControlTitle(el.dataset?.eoFormName) && !collector.add({ rule: "contentControlTitle", where: `콘텐츠 컨트롤 ${controls}`, target: el })) return;
      } else if (tag === "TABLE") {
        tables += 1;
        const where = `표 ${tables}`;
        if (!hasHeaderRow(el) && !collector.add({ rule: "tableHeader", where, target: el })) return;
        const complex = el.querySelector(MERGED) || el.parentElement?.closest("table");
        if (complex && !collector.add({ rule: "simpleTable", where, target: el })) return;
      } else if (HEADING.test(tag)) {
        headings += 1;
      } else if (!collectContrast(collector, el, editor)) {
        return;
      }
    }
    if (headings === 0 && textBlocks(editor) >= HEADING_MIN_BLOCKS) {
      collector.add({ rule: "headingStyle", where: "문서", target: editor });
    }
  }

  // False when the collector is full.
  function collectContrast(collector, el, editor) {
    const fg = el.style?.color;
    const text = (el.textContent || "").trim();
    if (!fg || !text) return true;
    const bg = backgroundOf(el, editor);
    if (!bg || !core().lowContrast(fg, bg, core().cssSizePt(el.style.fontSize, DEFAULT_SIZE_PT), isBold(el))) return true;
    const ratio = core().contrastRatio(core().parseColor(fg), core().parseColor(bg)).toFixed(1);
    return collector.add({ rule: "contrast", where: `“${text.slice(0, SAMPLE_CHARS)}” (대비 ${ratio}:1)`, target: el });
  }

  function textBlocks(editor) {
    let count = 0;
    for (const child of editor.children) {
      if (!child.matches(SKIPPED) && (child.textContent || "").trim()) count += 1;
    }
    return count;
  }

  function setSelection(env, range) {
    const selection = env.host.getSelection?.();
    selection?.removeAllRanges();
    selection?.addRange(range);
  }

  // Puts the caret on the finding's element and scrolls it into view.
  function jump(finding, env) {
    const el = finding.target;
    if (!el || !env.editor.contains(el)) return false;
    const range = env.document.createRange();
    if (el.tagName === "IMG" || el.tagName === "TABLE" || el.tagName === "FIGURE" || el.classList?.contains?.("eo-form-ctrl")) {
      const at = Array.prototype.indexOf.call(el.parentNode.childNodes, el);
      range.setStart(el.parentNode, at);
      range.setEnd(el.parentNode, at + 1);
    } else {
      range.setStart(el, 0);
      range.setEnd(el, el.childNodes.length);
    }
    setSelection(env, range);
    el.scrollIntoView?.({ block: "center" });
    env.editor.focus?.();
    return true;
  }

  // The quick fix of a finding as `{ label, run }`, or null.
  function fixOf(finding, env) {
    if (finding.rule === "altText") {
      const el = finding.target;
      if (el?.tagName === "IMG") {
        const imgApi = env.host.__EASYOFFICE_DOC_IMAGE_API__;
        if (!imgApi?.openSizeDialog) return null;
        return {
          label: "대체 텍스트 추가",
          run() {
            jump(finding, env);
            return Boolean(imgApi.openSizeDialog(el));
          },
        };
      }
      if (el?.tagName === "FIGURE") {
        return {
          label: "대체 텍스트 추가",
          run() {
            if (!jump(finding, env)) return false;
            el.dispatchEvent(new env.document.defaultView.MouseEvent("dblclick", { bubbles: true, cancelable: true }));
            return true;
          },
        };
      }
      return null;
    }
    if (finding.rule === "contentControlTitle") {
      return {
        label: "제목 추가",
        run() {
          if (!jump(finding, env)) return false;
          const fc = env.host.__EASYOFFICE_DOC_FORM_CONTROLS__;
          if (fc?.openDialog) return Boolean(fc.openDialog({ document: env.document, runs: env.host.__EASYOFFICE_DOC_RUNS__ }, finding.target));
          finding.target.dispatchEvent(new env.document.defaultView.MouseEvent("dblclick", { bubbles: true, cancelable: true }));
          return true;
        },
      };
    }
    if (finding.rule !== "tableHeader") return null;
    return {
      label: "머리글 행 반복",
      run() {
        const cell = finding.target.querySelector("td, th");
        if (!cell) return false;
        const range = env.document.createRange();
        range.setStart(cell, 0);
        range.setEnd(cell, 0);
        setSelection(env, range);
        env.document.querySelector('[data-studio-menu-cmd="table-header-repeat"]')?.click();
        return true;
      },
    };
  }

  host.__EASYOFFICE_A11Y_DOC__ = Object.freeze({ collect, jump, fixOf });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
