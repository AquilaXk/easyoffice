(function (host) {
  "use strict";

  // 삽입 > WordArt of the word processor window (PD-457): a gallery of styles that puts a text box (`doc-text-box.js`) with no outline
  // and no fill into the text, holding a line of text with the style's text effects. The effects are the text effects of a run that the
  // word window already has and the DOCX writer already writes (`doc-text-fx.js`, PD-430: the text fill `w14:textFill`, the outline
  // `w14:textOutline`, the shadow, the reflection and the glow), so the file keeps the object as a text box whose runs carry them.
  // The styles are the gallery of the slide window (`slide-wordart.js` `STYLES`, the values of the reference gallery's items: fill, outline,
  // shadow, reflection, glow), and its preview is the same effects drawn by the same function (`cssOf`); no style is made here.
  // Reuse (구현 원칙): (1) no library does this on the editor's DOM; (2) the slide gallery's styles and drawing, the text box, the run
  // formatter and the dialog kit; (3) the rest is plain DOM work. Not carried: the warp of the text (`textPlain` only), the gradient
  // fill and the selected text turned into WordArt.

  const GALLERY = "doc-wa-gallery";
  const SAMPLE_TEXT = "여기에 텍스트 입력";
  const SIZE_HALF_PT = 80;
  const WIDTH_EMU = 520 * 9525;
  const HEIGHT_EMU = 100 * 9525;
  // The width of the stage a preview is drawn for (the slide gallery's lengths are fractions of its stage).
  const PREVIEW_STAGE = { w: 960 * 6 };
  const QUARTER_POINTS = 4;
  const WA = () => host.__EASYOFFICE_SLIDE_WORDART__;

  // The run format of a style: the text color and fill, the outline, the shadow, the reflection and the glow.
  function runFormat(style) {
    const patch = { size: SIZE_HALF_PT, bold: true, color: style.fill, tfill: style.fill };
    if (style.outline) Object.assign(patch, { toutline: style.outline.color, toutlinew: Math.max(1, Math.round(style.outline.widthPt * QUARTER_POINTS)) });
    if (style.shadow) patch.tshadow = true;
    if (style.reflection) patch.treflect = true;
    if (style.glow) patch.tglow = style.glow.color;
    return patch;
  }

  function paintGallery(document) {
    const grid = document.getElementById("doc-wa-grid");
    if (!grid || grid.children.length > 0) return;
    WA().STYLES.forEach((style, i) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "slide-wa-style";
      button.dataset.style = String(i);
      button.title = style.name;
      button.setAttribute("aria-label", style.name);
      const sample = document.createElement("span");
      sample.className = "slide-wa-sample";
      sample.textContent = "가나다";
      sample.style.color = "#" + style.fill;
      const css = WA().cssOf(style, PREVIEW_STAGE);
      if (css.stroke) sample.style.webkitTextStroke = css.stroke;
      if (css.shadow) sample.style.textShadow = css.shadow;
      button.appendChild(sample);
      grid.appendChild(button);
    });
  }

  // The text box of the style `index` at `range` (the caret when the gallery was opened).
  function insertStyled(env, index, range) {
    const style = WA().STYLES[index];
    if (!style) return false;
    const R = host.__EASYOFFICE_DOC_RUNS__;
    return Boolean(
      host.__EASYOFFICE_DOC_TEXT_BOX__.insertBox(env, {
        range,
        widthEmu: WIDTH_EMU,
        heightEmu: HEIGHT_EMU,
        border: false,
        fill(paragraph) {
          paragraph.replaceChildren(env.document.createTextNode(SAMPLE_TEXT));
          paragraph.style.textAlign = "center";
          const range = env.document.createRange();
          range.setStart(paragraph, 0);
          range.setEnd(paragraph, paragraph.childNodes.length);
          R.applyFormat(env.editor, range, runFormat(style));
        },
      })
    );
  }

  function install(env0) {
    let env = env0;
    let range = null;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(env0.document);
    env0.document.getElementById("doc-wa-grid")?.addEventListener("click", (ev) => {
      const button = ev.target?.closest?.(".slide-wa-style");
      if (!button) return;
      kit.closeDialog(GALLERY);
      if (insertStyled(env, Number(button.dataset.style), range)) {
        const feedback = env.document.getElementById("status-command-feedback");
        if (feedback) feedback.textContent = "WordArt 삽입 완료";
      }
    });
    host.__EASYOFFICE_DOC_WORD_COMMANDS__.register("insert-wordart", (e) => {
      env = e;
      const current = e.runs.currentRange();
      range = current?.cloneRange?.() ?? current;
      paintGallery(e.document);
      kit.openDialog(GALLERY);
      e.document.getElementById("doc-wa-grid")?.firstElementChild?.focus?.();
    });
  }

  let installed = false;
  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register("insert-wordart", (env) => {
    if (!installed) {
      installed = true;
      install(env);
    }
    host.__EASYOFFICE_DOC_WORD_COMMANDS__.run("insert-wordart", env);
  });

  host.__EASYOFFICE_DOC_WORDART__ = { runFormat, insertStyled, SAMPLE_TEXT };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
