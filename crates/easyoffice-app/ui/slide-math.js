(function (host) {
  "use strict";

  // 삽입 > 수식 of the slide editor (PD-408). An equation is a text box that holds OMML (`math` on the element, the wire form's
  // name): the dialog is the one of the word processor window (PD-405: the input field in its sandboxed frame, `doc-math-edit.js`),
  // which gives LaTeX and MathML; the MathML becomes the OMML the file keeps (`doc-math-convert.js`) and `doc-word-math.js` draws it
  // back as MathML. A PPTX keeps it as `a14:m` in `mc:AlternateContent` with the picture a reader without equations shows
  // (`mc:Fallback`); that picture travels with the element as `math.imageId` (a registered picture) and goes to the save as an
  // `imageRef` of the deck's picture table, so a save writes back the picture the file came with.
  // Reuse (구현 원칙 3단계): (1) the field library, the converters, the frame and the MathML drawing are the word processor window's;
  // (2) the dialog and the canvas of the slide editor are used as they are; (3) the sink that lets the dialog hand its result to
  // the slide, the picture hand-over and the element handling are written here. The OMML is bounded as the engine bounds it
  // (32 KiB, 2,000 elements, depth 24: `withinBounds`).
  const MAX_OMML_CHARS = 32768;
  const MAX_ID_CHARS = 64;
  const MAX_PICTURE_BYTES = 16 * 1048576;
  const BOX = Object.freeze({ w: 320, h: 80, fontSizePt: 28 });
  const MSG_NO_EDIT = "이 수식은 편집할 수 없습니다";
  const MSG_NO_TOOL = "수식 입력 도구를 불러오지 못했습니다";

  const convert = () => host.__EASYOFFICE_DOC_MATH_CONVERT__;

  // The wire form of `raw.math`: the OMML of one equation within the bounds, and the picture it falls back to by its id.
  function normalize(raw) {
    const omml = raw?.omml;
    if (typeof omml !== "string" || !omml.startsWith("<m:oMath") || omml.length > MAX_OMML_CHARS) return null;
    // Without the converter the bounds cannot be checked, so nothing is kept.
    if (!convert()?.withinBounds(omml)) return null;
    const out = { omml };
    if (typeof raw.imageId === "string" && raw.imageId !== "" && raw.imageId.length <= MAX_ID_CHARS) out.imageId = raw.imageId;
    return out;
  }

  // The element's text as MathML (the box then holds nothing else); false when the equation cannot be drawn.
  function paint(document, node, el) {
    const math = host.__EASYOFFICE_DOC_WORD_MATH__?.toMathML(document, el.math?.omml);
    if (!math) return false;
    node.replaceChildren(math);
    node.classList.add("slide-math");
    return true;
  }

  // The pictures equations fall back to, between the deck payload and the registry of pictures.
  function wirePayload(payload) {
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const table = new Map();
    for (const slide of payload.slides) {
      for (const el of slide.elements) {
        const id = el.math?.imageId;
        if (id === undefined) continue;
        const data = utils?.getDocImage?.(id)?.base64;
        if (!data) {
          delete el.math.imageId;
          continue;
        }
        if (!table.has(id)) table.set(id, { id: "mfb-" + (table.size + 1), mime: "image/png", dataBase64: data });
        el.math = { omml: el.math.omml, imageRef: table.get(id).id };
      }
    }
    if (table.size > 0) payload.images = [...(payload.images || []), ...table.values()];
    return payload;
  }

  function hydrate(res, slides) {
    const wanted = (res?.slides || []).some((s) => (s?.elements || []).some((e) => typeof e?.math?.imageRef === "string"));
    if (!wanted) return slides;
    const ext = host.__EASYOFFICE_SLIDE_EXT__, codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
    const pictures = ext.registerPictures(res.images, codec.parseImageHeader, MAX_PICTURE_BYTES);
    (res.slides || []).forEach((raw, i) => {
      for (const rawEl of raw?.elements || []) {
        const pic = typeof rawEl?.math?.imageRef === "string" ? pictures.get(rawEl.math.imageRef) : null;
        const el = pic ? (slides[i]?.elements || []).find((x) => x.id === String(rawEl.id).trim().slice(0, 64)) : null;
        if (el?.math) el.math.imageId = pic.imageId;
      }
    });
    return slides;
  }

  const codec = host.__EASYOFFICE_SLIDE_CANVAS_CODEC__;
  if (codec) {
    const serialize = codec.serializeDeckPayload, open = codec.hydrateDecodedDeck;
    codec.serializeDeckPayload = (...args) => wirePayload(serialize(...args));
    codec.hydrateDecodedDeck = (res, createEmpty) => hydrate(res, open(res, createEmpty));
  }

  function createSlideMath(deps, canvas) {
    const { document } = deps;
    const say = (msg) => {
      const fb = document.getElementById("status-command-feedback");
      if (fb) fb.textContent = msg;
    };
    const editor = () => host.__EASYOFFICE_DOC_MATH_EDIT__;

    function insert() {
      const edit = editor();
      if (!edit?.openFor) return say(MSG_NO_TOOL);
      return edit.openFor(document, "", (made) => {
        const stagger = (canvas.getElements().length % 4) * 18;
        canvas.addElement({ kind: "textbox", x: 100 + stagger, y: 130 + stagger, ...BOX, text: made.text, math: { omml: made.omml } });
        say("수식 삽입 완료");
      });
    }

    // The equation `el` holds, opened to change: its OMML as LaTeX; one with an element that has no LaTeX is not opened.
    function change(el) {
      const edit = editor(), latex = el?.math ? convert()?.ommlToLatex(el.math.omml) : null;
      if (!edit?.openFor) return say(MSG_NO_TOOL);
      if (latex === null || latex === undefined) return say(MSG_NO_EDIT);
      return edit.openFor(document, latex, (made) => {
        canvas.updateElement(el.id, { text: made.text, math: { omml: made.omml, imageId: undefined } });
        say("수식 변경 완료");
      });
    }

    function run(act) {
      if (act !== "insert-equation") return false;
      insert();
      return true;
    }

    return { bind() {}, run, change, closeAll() {} };
  }

  host.__EASYOFFICE_SLIDE_MATH__ = { normalize, paint, wirePayload, hydrate, change: null };
  host.__EASYOFFICE_CREATE_SLIDE_MATH__ = (deps, canvas) => {
    const tool = createSlideMath(deps, canvas);
    host.__EASYOFFICE_SLIDE_MATH__.change = tool.change;
    return tool;
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
