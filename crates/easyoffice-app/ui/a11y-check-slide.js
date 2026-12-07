(function (host) {
  "use strict";

  // 접근성 검사 (PD-463, PD-472) of the slide window: one pass over the deck. The rules it can decide: 모든 슬라이드에 제목,
  // 슬라이드 제목은 고유, 모든 섹션에 의미 있는 이름, 섹션 이름은 고유, 그림·도형·차트 대체 텍스트, 표 머리글·표 구조(병합),
  // 텍스트와 배경의 대비 (text boxes and shapes against their fill or the slide's solid background), 읽기 순서 (the element
  // order is the reading order; a later element that lies wholly above an earlier one is out of order). Audio and video have
  // no captions to check.

  const core = () => host.__EASYOFFICE_A11Y_CORE__;
  const DEFAULT_TEXT_COLOR = "1F2937";
  const DEFAULT_SHAPE_TEXT_COLOR = "FFFFFF";
  const DEFAULT_BACKGROUND = "FFFFFF";
  const DEFAULT_SIZE_PT = 18;
  const SAMPLE_CHARS = 20;

  const deckOf = () => host.__EASYOFFICE_OFFICE_PRINT__?.slideDeckState || [];

  function backgroundOf(slide) {
    const bg = slide.background;
    if (!bg) return DEFAULT_BACKGROUND;
    return bg.kind === "solid" ? bg.color : null;
  }

  function textFinding(el, slideBg) {
    const text = String(el.text ?? "").trim();
    if (!text || (el.kind !== "textbox" && el.kind !== "shape")) return null;
    const fg = el.color || (el.kind === "shape" ? DEFAULT_SHAPE_TEXT_COLOR : DEFAULT_TEXT_COLOR);
    const bg = el.fill || slideBg;
    if (!bg || !core().lowContrast(fg, bg, Number(el.fontSizePt) || DEFAULT_SIZE_PT, Boolean(el.bold))) return null;
    const ratio = core().contrastRatio(core().parseColor(fg), core().parseColor(bg)).toFixed(1);
    return `“${text.slice(0, SAMPLE_CHARS)}” (대비 ${ratio}:1)`;
  }

  function elementFindings(slide, slideNo, sIdx, collector) {
    const els = (Array.isArray(slide.elements) ? slide.elements : []).slice(0, core().LIMITS.slideElements);
    const slideBg = backgroundOf(slide);
    let tables = 0;
    for (const el of els) {
      if (!el?.id) continue;
      const at = { slide: sIdx, id: el.id };
      const tag = (what) => `슬라이드 ${slideNo} ${what}`;
      const found = [];
      if (el.kind === "image" && core().altProblem(el.alt)) found.push(["altText", tag("그림")]);
      if (el.kind === "shape" && core().altProblem(el.alt)) found.push(["altText", tag("도형")]);
      if (el.kind === "chart" && core().altProblem(el.alt)) found.push(["altText", tag("차트")]);
      if (el.kind === "table") {
        tables += 1;
        if (!el.headerRow) found.push(["tableHeader", tag(`표 ${tables}`)]);
        if (Array.isArray(el.merges) && el.merges.length > 0) found.push(["simpleTable", tag(`표 ${tables}`)]);
      }
      const contrast = textFinding(el, slideBg);
      if (contrast) found.push(["contrast", tag(contrast)]);
      for (const [rule, where] of found) if (!collector.add({ rule, where, target: at })) return false;
    }
    const inversion = core().firstReadingInversion(els.map((el) => ({ y: Number(el.y) || 0, h: Number(el.h) || 0 })));
    return !inversion || collector.add({ rule: "readingOrder", where: `슬라이드 ${slideNo}`, target: { slide: sIdx, id: null } });
  }

  // Fills `collector` with the findings of the deck. `target` is `{ slide, id }` (`id` null for the slide itself).
  function collect(collector) {
    const deck = deckOf().slice(0, core().LIMITS.slides);
    for (let sIdx = 0; sIdx < deck.length; sIdx += 1) {
      const slide = deck[sIdx] || {};
      if (!String(slide.title ?? "").trim() && !collector.add({ rule: "slideTitle", where: `슬라이드 ${sIdx + 1}`, target: { slide: sIdx, id: null } })) return;
      if (!elementFindings(slide, sIdx + 1, sIdx, collector)) return;
    }
    for (const places of core().repeatedTitles(deck.map((s) => s?.title)).values()) {
      for (const sIdx of places) {
        if (!collector.add({ rule: "uniqueTitle", where: `슬라이드 ${sIdx + 1}`, target: { slide: sIdx, id: null } })) return;
      }
    }
    const lists = host.__EASYOFFICE_SLIDE_LISTS__;
    const sections = lists?.sectionRanges ? lists.sectionRanges(deck).slice(0, core().LIMITS.sections) : [];
    for (const sec of sections) {
      if (core().isDefaultSectionName(sec.name)) {
        if (!collector.add({ rule: "sectionName", where: `구역 “${sec.name}” (슬라이드 ${sec.start + 1})`, target: { slide: sec.start, id: null } })) return;
      }
    }
    for (const places of core().repeatedTitles(sections.map((s) => s.name)).values()) {
      for (const idx of places) {
        const sec = sections[idx];
        if (!collector.add({ rule: "uniqueSection", where: `구역 “${sec.name}” (슬라이드 ${sec.start + 1})`, target: { slide: sec.start, id: null } })) return;
      }
    }
  }

  const cardOf = (env, id) => env.document.getElementById("slide-canvas-layer")?.querySelector(`.slide-el[data-element-id="${id}"]`);

  // Opens the slide and selects the element (or the title zone of the slide).
  function jump(finding, env) {
    const { slide, id } = finding.target;
    if (!deckOf()[slide]) return false;
    const thumb = env.document.querySelector(`#slide-thumb-list .slide-thumb[data-slide-idx="${slide}"]`);
    if (thumb && !thumb.classList.contains("active")) thumb.click();
    const canvas = env.host.__EASYOFFICE_SLIDE_CANVAS__;
    if (id) {
      canvas?.selectElement?.(id);
      cardOf(env, id)?.focus?.();
    } else {
      canvas?.clearSelection?.();
      env.document.getElementById("slide-title-zone")?.focus?.();
    }
    return true;
  }

  // 대체 텍스트 goes through the picture's own dialog (double click opens it); 읽기 순서 opens the 선택 창.
  function fixOf(finding, env) {
    const { rule, target } = finding;
    if (rule === "altText") {
      return {
        label: "대체 텍스트 추가",
        run() {
          const card = jump(finding, env) ? cardOf(env, target.id) : null;
          card?.dispatchEvent(new env.document.defaultView.MouseEvent("dblclick", { bubbles: true, cancelable: true }));
          return Boolean(card);
        },
      };
    }
    if (rule === "sectionName" || rule === "uniqueSection") {
      return {
        label: "구역 이름 바꾸기",
        run() {
          if (!jump(finding, env)) return false;
          const item = env.document.querySelector('[data-slide-act="section-rename"]');
          item?.click();
          return Boolean(item);
        },
      };
    }
    if (rule === "readingOrder") {
      return {
        label: "선택 창",
        run() {
          const item = env.document.querySelector('[data-slide-act="select-pane"]');
          item?.click();
          return Boolean(item);
        },
      };
    }
    return null;
  }

  host.__EASYOFFICE_A11Y_SLIDE__ = Object.freeze({ collect, jump, fixOf });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
