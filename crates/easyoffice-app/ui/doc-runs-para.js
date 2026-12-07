(function (host) {
  "use strict";

  // Paragraph, list, style, and ruler controls extracted from `doc-runs-ui.js`.

  const INDENT_LIMITS = { paddingLeft: [0, 192], textIndent: [-96, 192], paddingRight: [0, 192] };
  const RULER_PINS = {
    "ruler-pin-first-indent": "textIndent",
    "ruler-pin-left-margin": "paddingLeft",
    "ruler-pin-right-margin": "paddingRight",
  };
  const INDENT_STEP_PX = 4;
  const ALIGN_CSS = { left: "left", center: "center", right: "right", justify: "justify", distribute: "justify", divide: "justify" };
  const ALIGN_BUTTON_MODES = Object.keys(ALIGN_CSS);
  const APPROXIMATED_ALIGN_LABEL = { distribute: "배분", divide: "나눔" };
  const MIN_LINE_PERCENT = 5;
  const MAX_LINE_PERCENT = 500;
  const DEFAULT_LINE_PERCENT = 108;
  const HWP_LINE_PERCENT = 160;
  const NON_PARAGRAPH_TAGS = new Set(["TD", "TH", "CAPTION"]);
  const HEADING_TAG_RE = /^H[1-6]$/;
  const STYLE_HEADING_RE = /^(?:개요|제목|머리말)\s+([1-6])$/;
  const PLAIN_STYLES = new Set(["바탕글", "표준", "본문"]);
  const PAGES_EXPLICIT_STYLES = { 제목: 1, 부제: 2, 부제목: 2, 머리말: 1 };
  const DOC_STYLE_OPTIONS = {
    doc: ["표준", "제목 1", "제목 2", "제목 3", "제목 4", "제목 5", "제목 6"],
    hwp: ["바탕글", "개요 1", "개요 2", "개요 3", "개요 4", "개요 5", "개요 6"],
    pages: ["본문", "제목", "부제", "머리말", "머리말 2", "머리말 3"],
  };
  const LIST_TAGS = { ordered: "OL", bullet: "UL", task: "UL" };
  const LIST_TAG_NAMES = new Set(Object.values(LIST_TAGS));
  const LIST_BUTTON_CMDS = { ordered: "para-numbering", bullet: "para-bullet", task: "para-checklist" };
  const CARRIED_STYLE_PROPS = [
    "paddingLeft", "paddingRight", "textIndent", "marginTop", "marginBottom", "lineHeight", "textAlign",
    "fontWeight", "fontStyle", "textDecoration", "fontSize", "fontFamily", "color", "backgroundColor",
  ];
  const CARRIED_ATTRS = ["class", "id", "lang"];
  const TWIPS_DATA_KEYS = {
    paddingLeft: "eoLeftTwips",
    paddingRight: "eoRightTwips",
    textIndent: "eoFirstLineTwips",
  };
  const PX_PER_MM = 96 / 25.4;
  const MIN_LABEL_SPACING_PX = 30;
  const MIN_TICK_SPACING_PX = 3.5;
  const MIN_LABEL_STEP_MM = 10;

  function readPx(blk, prop) {
    return Number.parseInt(blk.style[prop] || "0", 10) || 0;
  }

  function writePx(blk, prop, px) {
    const [lo, hi] = INDENT_LIMITS[prop];
    const next = Math.max(lo, Math.min(hi, Math.round(px)));
    blk.style[prop] = next ? next + "px" : "";
    const key = TWIPS_DATA_KEYS[prop];
    if (key && blk.dataset) delete blk.dataset[key];
    return next;
  }

  function niceStepCeil(value) {
    const safeValue = Number.isFinite(value) && value > 0 ? value : 1;
    const power = 10 ** Math.floor(Math.log10(safeValue));
    const normalized = safeValue / power;
    if (normalized <= 1) return power;
    return normalized <= 2 ? 2 * power : normalized <= 5 ? 5 * power : 10 * power;
  }

  function resolveRulerScale(zoom) {
    const pixelsPerMm = PX_PER_MM * (Number.isFinite(zoom) && zoom > 0 ? zoom : 1);
    return {
      labelStepMm: niceStepCeil(Math.max(MIN_LABEL_STEP_MM, MIN_LABEL_SPACING_PX / pixelsPerMm)),
      tickStepMm: niceStepCeil(MIN_TICK_SPACING_PX / pixelsPerMm),
    };
  }

  function retag(el, tag) {
    const next = el.ownerDocument.createElement(tag);
    CARRIED_STYLE_PROPS.forEach((prop) => {
      if (el.style[prop]) next.style[prop] = el.style[prop];
    });
    Object.keys(el.dataset).forEach((key) => { next.dataset[key] = el.dataset[key]; });
    CARRIED_ATTRS.forEach((name) => {
      const value = el.getAttribute(name);
      if (value) next.setAttribute(name, value);
    });
    while (el.firstChild) next.appendChild(el.firstChild);
    el.parentNode.insertBefore(next, el);
    el.parentNode.removeChild(el);
    return next;
  }

  function hasElementChild(node) {
    return Array.from(node.childNodes).some((n) => n.nodeType === 1);
  }

  function isListItem(block) {
    return block.tagName === "LI" && LIST_TAG_NAMES.has(block.parentNode?.tagName);
  }

  function listKindOf(block) {
    if (!isListItem(block)) return null;
    if (block.parentNode.tagName === "OL") return "ordered";
    return block.parentNode.dataset?.eoList === "task" ? "task" : "bullet";
  }

  function sameListContainer(el, kind) {
    if (!el || el.nodeType !== 1 || el.tagName !== LIST_TAGS[kind]) return false;
    if (kind === "ordered") return true;
    return (el.dataset?.eoList === "task") === (kind === "task");
  }

  function itemToParagraph(li) {
    if (!isListItem(li)) {
      const plain = retag(li, "p");
      delete plain.dataset.eoListLevel;
      delete plain.dataset.eoListNum;
      delete plain.dataset.eoChecked;
      return plain;
    }
    const list = li.parentNode;
    const para = retag(li, "p");
    delete para.dataset.eoListLevel;
    delete para.dataset.eoListNum;
    delete para.dataset.eoChecked;
    const tail = [];
    for (let n = para.nextSibling; n; n = n.nextSibling) tail.push(n);
    const holder = list.parentNode;
    holder.insertBefore(para, list.nextSibling);
    if (tail.some((n) => n.nodeType === 1)) {
      const rest = list.cloneNode(false);
      tail.forEach((n) => rest.appendChild(n));
      holder.insertBefore(rest, para.nextSibling);
    }
    if (!hasElementChild(list)) holder.removeChild(list);
    return para;
  }

  function paragraphToItem(block, kind) {
    const listTag = LIST_TAGS[kind];
    const item = retag(block, "li");
    if (kind === "task") {
      item.dataset.eoChecked = item.dataset.eoChecked === "true" ? "true" : "false";
    } else {
      delete item.dataset.eoChecked;
    }
    const holder = item.parentNode;
    const prev = item.previousSibling;
    let list = sameListContainer(prev, kind) ? prev : null;
    if (!list) {
      list = item.ownerDocument.createElement(listTag);
      if (kind === "task") {
        list.className = "eo-task-list";
        list.dataset.eoList = "task";
      }
      holder.insertBefore(list, item);
    }
    list.appendChild(item);
    const next = list.nextSibling;
    if (sameListContainer(next, kind)) {
      while (next.firstChild) list.appendChild(next.firstChild);
      holder.removeChild(next);
    }
    return item;
  }

  function isItemOf(block, kind) {
    return listKindOf(block) === kind;
  }

  function createDocRunsPara(ctx) {
    const {
      document,
      byId,
      editor,
      getActiveModule,
      isDocModule,
      currentRange,
      setSelection,
      targetBlocks,
      setFeedback,
      setPressed,
      withUndo,
      onMutated,
      refocusEditor,
      syncToolbar,
      captureWorkspaceSnapshot,
      commitDeferredUndoSnapshot,
      docRestricted,
    } = ctx;

    const defaultLinePercent = () => (getActiveModule() === "HWP" ? HWP_LINE_PERCENT : DEFAULT_LINE_PERCENT);
    const lineSpacingKinds = () => host.__EASYOFFICE_DOC_LINE_SPACING__;

    function shiftIndent(deltaPx, options = {}) {
      const blocks = targetBlocks();
      if (blocks.length === 0) return { changed: false, blocks: 0 };
      const exec = () => {
        blocks.forEach((b) => writePx(b, "paddingLeft", readPx(b, "paddingLeft") + deltaPx));
        return { changed: true };
      };
      if (options.undo === false) exec();
      else withUndo(exec);
      syncRuler();
      return { changed: true, blocks: blocks.length };
    }

    function setBlockIndent(prop, px, blocks) {
      const targets = blocks || targetBlocks();
      targets.forEach((b) => writePx(b, prop, px));
      return targets.length;
    }

    function paragraphTargets() {
      return targetBlocks().filter((b) => !NON_PARAGRAPH_TAGS.has((b.tagName || "").toUpperCase()));
    }

    function alignmentTargets() {
      return targetBlocks().filter((b) => (b.tagName || "").toUpperCase() !== "CAPTION");
    }

    function runOnParagraphs(exec, hint, pick = paragraphTargets, options = {}) {
      if (!isDocModule()) return { changed: false, blocks: 0 };
      const blocks = pick();
      if (blocks.length === 0) {
        setFeedback(hint);
        return { changed: false, blocks: 0 };
      }
      const range = currentRange();
      const run = () => ({ changed: exec(blocks, range) !== false });
      const res = options.undo === false ? run() : withUndo(run);
      refocusEditor(editor());
      syncToolbar();
      return { changed: res.changed, blocks: blocks.length };
    }

    function restoreSelection(range, replaced) {
      if (!range) return;
      const map = (node) => replaced.get(node) || node;
      setSelection({
        startContainer: map(range.startContainer), startOffset: range.startOffset,
        endContainer: map(range.endContainer), endOffset: range.endOffset, collapsed: range.collapsed,
      });
    }

    function setAlign(mode) {
      const css = ALIGN_CSS[mode];
      if (!css) return { changed: false, blocks: 0 };
      const mark = APPROXIMATED_ALIGN_LABEL[mode] ? mode : undefined;
      const res = runOnParagraphs((blocks) => {
        const stale = blocks.filter((b) => b.style.textAlign !== css || b.dataset.eoAlign !== mark);
        stale.forEach((b) => {
          b.style.textAlign = css;
          if (mark) b.dataset.eoAlign = mark;
          else delete b.dataset.eoAlign;
        });
        return stale.length > 0;
      }, "정렬할 문단을 먼저 선택하세요", alignmentTargets);
      if (res.changed && APPROXIMATED_ALIGN_LABEL[mode]) setFeedback(APPROXIMATED_ALIGN_LABEL[mode] + " 정렬은 저장할 때 양쪽 정렬로 기록됩니다");
      return res;
    }

    function showLineSpacing(percent, special) {
      const select = byId("doc-linespacing-select");
      if (!select) return;
      lineSpacingKinds().showInSelect(select, percent, special);
      host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(select);
    }

    function setLineSpacing(percent) {
      const clamped = Math.max(MIN_LINE_PERCENT, Math.min(MAX_LINE_PERCENT, Number.isFinite(percent) ? Math.round(percent) : defaultLinePercent()));
      const value = (clamped / 100).toFixed(2);
      const res = runOnParagraphs((blocks) => {
        const stale = blocks.filter((b) => b.style.lineHeight !== value);
        stale.forEach((b) => {
          b.style.lineHeight = value;
          delete b.dataset.eoLineSpacing;
          lineSpacingKinds().clearSpecial(b);
        });
        return stale.length > 0;
      }, "줄 간격을 적용할 문단을 먼저 선택하세요", alignmentTargets);
      if (res.blocks === 0) showLineSpacing(lineSpacingOf(null));
      return res;
    }

    function setLineSpacingRule(kind, value) {
      if (kind === "multiple") return setLineSpacing(value);
      const res = runOnParagraphs((blocks) => blocks.filter((b) => lineSpacingKinds().writeSpecial(b, kind, value)).length > 0, "줄 간격을 적용할 문단을 먼저 선택하세요", alignmentTargets);
      if (res.blocks === 0) showLineSpacing(lineSpacingOf(null));
      return res;
    }

    function setSpacing(which, rawPt) {
      const helper = host.__EASYOFFICE_DOC_TABLE_RUNS__;
      if (!helper) return { changed: false, blocks: 0 };
      const pt = Number(rawPt);
      if (!Number.isFinite(pt)) return { changed: false, blocks: 0 };
      const clamped = Math.max(0, Math.min(helper.MAX_PARA_SPACING_PT, pt));
      return runOnParagraphs((blocks) => {
        let any = false;
        blocks.forEach((b) => {
          if (helper.writeSpacingPt(b, which, clamped)) any = true;
        });
        return any;
      }, "단락 간격을 적용할 문단을 먼저 선택하세요", paragraphTargets);
    }

    function toggleList(kind) {
      if (!LIST_TAGS[kind]) return { changed: false, blocks: 0 };
      const pick = () => paragraphTargets().filter((b) => b.tagName === "P" || b.tagName === "LI");
      return runOnParagraphs((blocks, range) => {
        const replaced = new Map();
        const off = blocks.every((b) => isItemOf(b, kind));
        blocks.forEach((b) => {
          if (off) replaced.set(b, itemToParagraph(b));
          else if (isItemOf(b, kind)) return;
          else replaced.set(b, paragraphToItem(isListItem(b) ? itemToParagraph(b) : b, kind));
        });
        restoreSelection(range, replaced);
      }, "번호·글머리표·체크리스트를 적용할 문단을 먼저 선택하세요", pick);
    }

    function toggleTaskChecked(explicitItems) {
      const pick = Array.isArray(explicitItems)
        ? () => explicitItems.filter((b) => isItemOf(b, "task"))
        : () => paragraphTargets().filter((b) => isItemOf(b, "task"));
      return runOnParagraphs((items) => {
        const nextChecked = !items.every((li) => li.dataset.eoChecked === "true");
        items.forEach((li) => {
          li.dataset.eoChecked = nextChecked ? "true" : "false";
        });
        return items.length > 0;
      }, "체크 상태를 바꿀 체크리스트 항목을 먼저 선택하세요", pick);
    }

    function shiftListLevel(delta) {
      const step = Math.trunc(Number(delta)) || 0;
      if (step === 0) return { changed: false, blocks: 0 };
      const pick = () => paragraphTargets().filter((b) => isListItem(b));
      return runOnParagraphs((blocks) => {
        let changed = false;
        blocks.forEach((li) => {
          const cur = Math.max(0, Math.min(8, Number.parseInt(li.dataset.eoListLevel || "0", 10) || 0));
          const next = Math.max(0, Math.min(8, cur + step));
          if (next === cur) return;
          changed = true;
          if (next > 0) li.dataset.eoListLevel = String(next);
          else delete li.dataset.eoListLevel;
        });
        return changed;
      }, "단계를 변경할 목록 항목을 먼저 선택하세요", pick);
    }

    function docFlavorOf(modOverride, flavorOverride) {
      const mod = modOverride ?? document.getElementById("app")?.dataset?.module;
      if (mod === "HWP") return "hwp";
      const fl = flavorOverride ?? editor()?.dataset?.eoDocFlavor;
      return fl === "pages" ? "pages" : "doc";
    }

    function syncStyleOptions(modOverride, flavorOverride) {
      const select = byId("doc-style-select");
      if (!select) return;
      const list = DOC_STYLE_OPTIONS[docFlavorOf(modOverride, flavorOverride)] || DOC_STYLE_OPTIONS.doc;
      const curList = Array.from(select.querySelectorAll("option")).map((o) => o.value);
      if (curList.length !== list.length || curList.some((v, i) => v !== list[i])) {
        select.replaceChildren();
        for (const name of list) {
          const opt = document.createElement("option");
          opt.value = name;
          opt.textContent = name;
          select.appendChild(opt);
        }
      }
      select.value = styleNameOf(null, modOverride, flavorOverride);
      host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(select);
    }

    function setStyle(name, options = {}) {
      const explicitLevel = PAGES_EXPLICIT_STYLES[name];
      const level = explicitLevel || Number(STYLE_HEADING_RE.exec(name)?.[1] || 0);
      if (!level && !PLAIN_STYLES.has(name)) return { changed: false, blocks: 0 };
      const tag = level ? "h" + level : "p";
      const pick = () => paragraphTargets().filter((b) => b.tagName === "P" || HEADING_TAG_RE.test(b.tagName));
      const res = runOnParagraphs((blocks, range) => {
        const replaced = new Map();
        const roleChanged = !level && editor().dataset.styleRole !== name;
        if (!level) editor().dataset.styleRole = name;
        let metaChanged = false;
        blocks.forEach((b) => {
          const target = b.tagName.toLowerCase() !== tag ? retag(b, tag) : b;
          if (target !== b) replaced.set(b, target);
          if (explicitLevel) {
            if (target.dataset.eoPagesStyle !== name) { target.dataset.eoPagesStyle = name; metaChanged = true; }
          } else if (target.dataset?.eoPagesStyle) {
            delete target.dataset.eoPagesStyle;
            metaChanged = true;
          }
        });
        restoreSelection(range, replaced);
        return replaced.size > 0 || roleChanged || metaChanged;
      }, "스타일을 적용할 문단을 먼저 선택하세요", pick, options);
      if (res.blocks === 0) {
        const select = byId("doc-style-select");
        if (select) { select.value = styleNameOf(null); host.__EASYOFFICE_CUSTOM_SELECT__?.syncCustomSelect?.(select); }
      }
      return res;
    }

    function lineSpacingOf(block) {
      if (lineSpacingKinds().specialOf(block)) return defaultLinePercent();
      const raw = Number.parseFloat(block?.style?.lineHeight || editor()?.style?.lineHeight || "");
      return Number.isFinite(raw) && raw > 0 ? Math.round(raw * 100) : defaultLinePercent();
    }

    function lineSpecOf(block) {
      const special = lineSpacingKinds().specialOf(block);
      return special ? { kind: special.kind, value: special.twips } : { kind: "multiple", value: lineSpacingOf(block) };
    }

    function styleNameOf(block, modOverride, flavorOverride) {
      const flavor = docFlavorOf(modOverride, flavorOverride);
      const level = HEADING_TAG_RE.test(block?.tagName || "") ? Number(block.tagName[1]) : 0;
      if (level >= 1 && level <= 6) {
        if (flavor === "hwp") return "개요 " + level;
        if (flavor === "pages") {
          if (level === 1 && block?.dataset?.eoPagesStyle === "제목") return "제목";
          if (level === 2 && (block?.dataset?.eoPagesStyle === "부제" || block?.dataset?.eoPagesStyle === "부제목")) return "부제";
          return level <= 1 ? "머리말" : level <= 3 ? "머리말 " + level : "머리말 3";
        }
        return "제목 " + level;
      }
      const fallback = flavor === "hwp" ? "바탕글" : flavor === "pages" ? "본문" : "표준";
      const role = editor()?.dataset?.styleRole;
      if (flavor === "hwp") return role === "바탕글" ? role : fallback;
      if (flavor === "pages") return role === "본문" ? role : fallback;
      return role === "표준" ? role : fallback;
    }

    function alignModeOf(block) {
      const mode = block?.dataset?.eoAlign;
      if (APPROXIMATED_ALIGN_LABEL[mode]) return mode;
      const def = docFlavorOf() === "hwp" ? "justify" : "left";
      const css = (block?.style?.textAlign || editor()?.style?.textAlign || def).trim().toLowerCase();
      return ALIGN_BUTTON_MODES.includes(css) ? css : def;
    }

    function syncParagraphControls(blk) {
      if (!blk) return;
      const mode = alignModeOf(blk);
      ALIGN_BUTTON_MODES.forEach((m) => setPressed("btn-align-" + m, m === mode));
      const activeList = listKindOf(blk);
      Object.entries(LIST_BUTTON_CMDS).forEach(([kind, cmd]) => {
        const btn = document.querySelector('#icon-toolbar .tb-btn[data-studio-cmd="' + cmd + '"]');
        if (!btn) return;
        const on = kind === activeList;
        btn.setAttribute("aria-pressed", on ? "true" : "false");
        btn.classList.toggle("active", on);
      });
      showLineSpacing(lineSpacingOf(blk), lineSpacingKinds().specialOf(blk));
      const helper = host.__EASYOFFICE_DOC_TABLE_RUNS__;
      if (helper) {
        const beforeEl = byId("doc-space-before-input");
        if (beforeEl && document.activeElement !== beforeEl) beforeEl.value = String(helper.readSpacingPt(blk, "before"));
        const afterEl = byId("doc-space-after-input");
        if (afterEl && document.activeElement !== afterEl) afterEl.value = String(helper.readSpacingPt(blk, "after"));
      }
      const style = byId("doc-style-select");
      const name = styleNameOf(blk);
      if (style) style.value = name;
      const badge = byId("doc-style-role-badge");
      if (badge) badge.textContent = name;
    }

    let lastRulerKey = "";

    function currentZoomRatio(overrideZoom) {
      if (Number.isFinite(overrideZoom) && overrideZoom > 0) return overrideZoom;
      const stageZoom = Number.parseFloat(document.querySelector(".canvas-stage")?.style?.zoom || "100");
      return Number.isFinite(stageZoom) && stageZoom > 0 ? stageZoom / 100 : 1;
    }

    function syncRuler(overrideZoom, firstBlock) {
      const zoomRatio = currentZoomRatio(overrideZoom);
      const scale = resolveRulerScale(zoomRatio);
      const isHwp = docFlavorOf() === "hwp";
      const rulerKey = scale.labelStepMm + (isHwp ? ":mm" : ":cm");
      if (rulerKey !== lastRulerKey) {
        lastRulerKey = rulerKey;
        const unitEl = byId("ruler-corner");
        if (unitEl) unitEl.textContent = isHwp ? "mm" : "cm";
        const step = isHwp ? scale.labelStepMm : scale.labelStepMm / 10;
        const hTrack = document.querySelector("#h-ruler .ruler-track");
        if (hTrack) {
          const labels = [];
          for (let i = 1; i <= 40; i += 1) labels.push(String(i * step));
          hTrack.textContent = labels.join(" · · · ");
        }
        const vRuler = byId("v-ruler");
        if (vRuler) {
          const spans = vRuler.querySelectorAll("span");
          for (let i = 0; i < spans.length; i += 1) {
            spans[i].textContent = String((i + 1) * step);
          }
        }
      }
      const blk = firstBlock || targetBlocks()[0];
      Object.entries(RULER_PINS).forEach(([id, prop]) => {
        const pin = byId(id);
        if (!pin) return;
        const left = blk ? readPx(blk, "paddingLeft") : 0;
        const px = blk ? readPx(blk, prop) : 0;
        let shift = px;
        if (prop === "textIndent") shift = left + px;
        if (prop === "paddingRight") shift = -px;
        pin.style.transform = shift ? "translateX(" + shift + "px)" : "";
        pin.dataset.indentPx = String(px);
      });
    }

    function bindRulerPin(pin, prop) {
      let drag = null;
      pin.addEventListener("pointerdown", (ev) => {
        const blocks = docRestricted() ? [] : targetBlocks();
        if (blocks.length === 0) return;
        ev.preventDefault?.();
        pin.setPointerCapture?.(ev.pointerId);
        const pre = typeof captureWorkspaceSnapshot === "function" ? captureWorkspaceSnapshot(false) : null;
        drag = { startX: ev.clientX, blocks, pre, base: blocks.map((b) => readPx(b, prop)), moved: false };
      });
      pin.addEventListener("pointermove", (ev) => {
        if (!drag) return;
        const zoomRatio = currentZoomRatio();
        const delta = Math.round((ev.clientX - drag.startX) / (INDENT_STEP_PX * zoomRatio)) * INDENT_STEP_PX;
        if (delta !== 0) drag.moved = true;
        const sign = prop === "paddingRight" ? -1 : 1;
        drag.blocks.forEach((b, i) => writePx(b, prop, drag.base[i] + sign * delta));
        syncRuler();
      });
      const finish = () => {
        if (!drag) return;
        const done = drag;
        drag = null;
        if (!done.moved) return;
        onMutated();
        if (done.pre && typeof commitDeferredUndoSnapshot === "function") commitDeferredUndoSnapshot(done.pre);
      };
      pin.addEventListener("pointerup", finish);
      pin.addEventListener("pointercancel", finish);
    }

    return {
      RULER_PINS,
      paragraphTargets,
      shiftIndent,
      setBlockIndent,
      setAlign,
      setLineSpacing,
      setLineSpacingRule,
      lineSpecOf,
      showLineSpacing,
      setSpacing,
      toggleList,
      toggleTaskChecked,
      shiftListLevel,
      setStyle,
      styleNameOf,
      syncStyleOptions,
      syncParagraphControls,
      syncRuler,
      bindRulerPin,
    };
  }

  host.__EASYOFFICE_DOC_RUNS_PARA__ = {
    RULER_PINS,
    isListItem,
    isItemOf,
    niceStepCeil,
    resolveRulerScale,
    createDocRunsPara,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
