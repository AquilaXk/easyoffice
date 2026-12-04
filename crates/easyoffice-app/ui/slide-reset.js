(function (host) {
  "use strict";

  // 홈 > 글꼴 > 모든 서식 지우기 and 홈 > 슬라이드 > 다시 설정 of the slide editor (PD-445).
  // 모든 서식 지우기 puts the character format of the selected text (one object's selected text, else every selected text box and
  // shape) back to what a placeholder or the master gives: the typeface, size, color, bold, italic, underline, strikethrough,
  // character spacing and WordArt of the text. The paragraph (alignment, bullets, outline level) and the object's fill, line and
  // shadow stay. 다시 설정 does that for the placeholders of the slide (the text boxes that have a role) and puts them back at the
  // place and size their layout gives, and takes the title and body areas back to the master's look (`titleStyle`, columns, padding).
  // Reuse (구현 원칙 3단계): (1) no library; (2) the run edits are `slide-parity-ui.js` (`applyRunPatchToElement`), the master defaults
  // (title 44 pt, body 28 pt) are the ones its master dialog keeps, the placeholder boxes are the numbers of the file engine
  // (`pptx_master.rs`, `pptx_placeholder_boxes`, 16:9 reference in EMU); (3) nothing else is new.
  const TEXT_KINDS = new Set(["textbox", "shape"]);
  const DEFAULT_COLOR = Object.freeze({ textbox: "1F2937", shape: "FFFFFF" });
  const DEFAULT_PT = Object.freeze({ textbox: 18, shape: 16 });
  const MASTER_TITLE_PT = 44;
  const MASTER_BODY_PT = 28;
  const MSG_SELECT = "텍스트 상자나 도형을 먼저 선택하세요";
  // The 16:9 reference page of the layouts (EMU) and the placeholder boxes on it: `[x, y, w, h]`.
  const REF_W = 12192000;
  const REF_H = 6858000;
  const TITLE_AND_CONTENT = { title: [838200, 365125, 10515600, 1325563], body: [838200, 1825625, 10515600, 4381500] };
  const CAPTION_TITLE = [839788, 457200, 3932237, 1600200];
  const LAYOUT_BOXES = Object.freeze({
    titleSlide: { title: [1524000, 1562100, 9144000, 2209800], body: [1524000, 3962400, 9144000, 1371600] },
    sectionHeader: { title: [838200, 1981200, 10515600, 1325563], body: [838200, 3429000, 10515600, 1600200] },
    titleAndContent: TITLE_AND_CONTENT,
    blank: TITLE_AND_CONTENT,
    twoColumn: { ...TITLE_AND_CONTENT, body: [838200, 1825625, 5167313, 4381500], body2: [6186487, 1825625, 5167313, 4381500] },
    comparison: { title: [839788, 365125, 10515600, 1325563], body: [839788, 2505075, 5157787, 3684588], body2: [6172200, 2505075, 5183188, 3684588] },
    titleOnly: TITLE_AND_CONTENT,
    contentWithCaption: { title: CAPTION_TITLE, body: [5183188, 987425, 6172200, 4873625] },
    pictureWithCaption: { title: CAPTION_TITLE, body: [839788, 2057400, 3932237, 3811588] },
  });
  const round2 = (v) => Math.round(v * 100) / 100;

  // The size and color a placeholder or master gives the text of `el`.
  function textDefaults(el, master) {
    const role = el.kind === "textbox" ? el.role : null;
    const fallback = { size: DEFAULT_PT[el.kind] ?? 18, color: DEFAULT_COLOR[el.kind] ?? "1F2937" };
    if (role === "title") return { size: master?.titleSizePt ?? MASTER_TITLE_PT, color: master?.titleColor || fallback.color };
    if (role === "body" || role === "subtitle") return { size: master?.bodySizePt ?? MASTER_BODY_PT, color: master?.bodyColor || fallback.color };
    return fallback;
  }

  // The character format a run or an object goes back to.
  function clearedFormat(el, master) {
    const d = textDefaults(el, master);
    return { bold: false, italic: false, underline: false, strike: false, spc: 0, font: "", eastFont: "", color: d.color, fontSizePt: d.size };
  }

  // Whether a paragraph carries anything besides the character formats of its runs.
  const hasParagraphLook = (p, el) => (p.level || 0) > 0 || Boolean(p.para) || (p.align && p.align !== (el.align || "left"));

  // The element patch that clears the whole character format of `el`: the runs go back to plain text.
  function clearAllPatch(el, master) {
    const patch = { ...clearedFormat(el, master), wordArt: null };
    if (Array.isArray(el.paragraphs) && el.paragraphs.length > 0) {
      const paras = el.paragraphs.map((p) => ({ ...structuredClone(p), runs: (p.runs || []).map((r) => ({ text: r.text })) }));
      patch.paragraphs = paras.some((p) => hasParagraphLook(p, el)) ? paras : undefined;
    }
    return patch;
  }

  // The place and size of a placeholder of the slide in `layout`, in points on a stage `w` by `h`; null for a role that has none.
  function placeholderRect(layout, role, nth, stage) {
    const boxes = LAYOUT_BOXES[layout] || TITLE_AND_CONTENT;
    const box = role === "title" ? boxes.title : nth > 0 && boxes.body2 ? boxes.body2 : boxes.body;
    if (!box) return null;
    return { x: round2((box[0] / REF_W) * stage.w), y: round2((box[1] / REF_H) * stage.h), w: round2((box[2] / REF_W) * stage.w), h: round2((box[3] / REF_H) * stage.h) };
  }

  function createSlideReset(deps, canvas) {
    const { document, slideDeckState: deck, getActiveSlideIndex, getPanels, pushUndoSnapshot, noteActivity } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const master = () => deck[0]?.masterDefaults;

    function clearFormat() {
      const ids = canvas.getSelectedIds();
      const els = canvas.getElements().filter((e) => ids.includes(e.id) && TEXT_KINDS.has(e.kind));
      if (els.length === 0) return say(MSG_SELECT);
      const parity = host.__EASYOFFICE_SLIDE_PARITY__;
      const range = els.length === 1 ? canvas.selectionRangeOf?.(els[0]) ?? null : null;
      pushUndoSnapshot(false);
      for (const el of els) {
        delete el._eoRunSelection;
        const patch = range ? parity.applyRunPatchToElement(el, clearedFormat(el, master()), range[0], range[1]) : clearAllPatch(el, master());
        if (patch) canvas.updateElement(el.id, patch, { recordUndo: false });
      }
      noteActivity?.();
      return say("모든 서식 지우기 완료");
    }

    const isPlaceholder = (el) => el.kind === "textbox" && ["title", "subtitle", "body"].includes(el.role);

    // 다시 설정: the placeholders of the slide and its title and body areas, as one undo step.
    function resetSlide() {
      const slide = deck[getActiveSlideIndex()];
      if (!slide) return null;
      getPanels().syncActiveSlideDomStylesToDeck();
      const stage = canvas.stageSize();
      const holders = canvas.getElements().filter(isPlaceholder);
      const areaChanged = Object.values(slide.titleStyle || {}).some(Boolean) || Boolean(slide.lowerColumnCount) || Boolean(slide.stagePadding);
      if (holders.length === 0 && !areaChanged) return say("다시 설정할 서식이 없습니다");
      pushUndoSnapshot(false);
      slide.titleStyle = { fontWeight: "", fontStyle: "", textDecoration: "", color: "", fontSize: "" };
      slide.lowerColumnCount = "";
      slide.stagePadding = "";
      let bodies = 0;
      for (const el of holders) {
        const rect = placeholderRect(slide.layout, el.role, el.role === "title" ? 0 : bodies, stage);
        if (el.role !== "title") bodies += 1;
        canvas.updateElement(el.id, { ...clearAllPatch(el, master()), ...(rect || {}) }, { recordUndo: false });
      }
      getPanels().renderSlideDeck(getActiveSlideIndex());
      noteActivity?.();
      return say("슬라이드 다시 설정 완료");
    }

    function run(act) {
      if (act === "format-clear") clearFormat();
      else if (act === "slide-reset") resetSlide();
      else return false;
      return true;
    }

    return { run, bind() {}, closeAll() {} };
  }

  host.__EASYOFFICE_SLIDE_RESET_RULES__ = { LAYOUT_BOXES, textDefaults, clearedFormat, clearAllPatch, placeholderRect };
  host.__EASYOFFICE_CREATE_SLIDE_RESET__ = createSlideReset;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
